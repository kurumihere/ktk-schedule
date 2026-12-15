use super::keyboard::selected;
use super::*;

pub(super) async fn stats(app: &App, id: i64, message: Option<MessageId>) -> Result<()> {
    if app.config.owner_id > 0 && id == app.config.owner_id {
        let keyboard = Keyboard::new(vec![vec![button(tr!(REFRESH), "stats:refresh")]]);
        app.panel(id, message, &app.stats().await?, keyboard)
            .await?;
    }
    Ok(())
}

fn back(target: &str) -> Vec<Button> {
    vec![button(tr!(BACK), target)]
}

fn notifications(enabled: bool) -> &'static str {
    if enabled {
        tr!(NOTIFY_ENABLED)
    } else {
        tr!(NOTIFY_DISABLED)
    }
}

fn subgroup(a: &Account) -> &'static str {
    if a.show_all {
        tr!(SUB_BOTH)
    } else {
        subgroup_label(&a.subgroup)
    }
}

fn settings(a: &Account, alerts: bool) -> Keyboard {
    let mut rows = vec![vec![button(
        notifications(a.notify),
        if a.notify {
            "menu:notify:off"
        } else {
            "menu:notify:on"
        },
    )]];
    rows.push(vec![button(
        if alerts {
            tr!(ALERTS_ON)
        } else {
            tr!(ALERTS_OFF)
        },
        if alerts {
            "menu:alerts:off"
        } else {
            "menu:alerts:on"
        },
    )]);
    if a.teacher_hash.is_empty() {
        rows.push(vec![button(subgroup(a), "menu:subgroup")]);
    }
    let language = match crate::i18n::current() {
        Language::Ru => "Русский",
        Language::En => "English",
    };
    rows.push(vec![button(
        format!("{} | {language}", tr!(LANGUAGE_BUTTON)),
        "menu:language",
    )]);
    rows.push(vec![button(tr!(LOGOUT_BUTTON), "menu:logout")]);
    rows.push(back("menu:home"));
    Keyboard::new(rows)
}

pub(super) async fn home(app: &App, id: i64, message: Option<MessageId>) -> Result<()> {
    let account = app.storage.account(id).await?;
    let mut text = String::new();
    let mut rows = Vec::new();
    if let Some(a) = account.as_ref()
        && app.storage.has_session(id).await?
    {
        if a.teacher_hash.is_empty() {
            text.push_str(&format!(
                "{} | {}",
                tr!(GROUP_HEADER, group = a.group_id),
                subgroup(a)
            ));
        } else {
            text.push_str(tr!(TEACHER));
        }
        text.push('\n');
        text.push_str(notifications(a.notify));
        rows.push(vec![
            button(tr!(TODAY), "menu:today"),
            button(tr!(TOMORROW), "menu:tomorrow"),
        ]);
        rows.push(vec![button(tr!(OTHER_GROUP), "menu:group")]);
    } else {
        text.push_str(if account.is_some() {
            tr!(LOGIN_AGAIN)
        } else {
            tr!(WELCOME)
        });
        rows.push(vec![button(tr!(LOGIN_BUTTON), "menu:login")]);
    }
    let preferences = if account.is_some() {
        button(tr!(SETTINGS), "menu:settings")
    } else {
        button(tr!(LANGUAGE_BUTTON), "menu:language")
    };
    rows.push(vec![preferences, button(tr!(HELP_BUTTON), "menu:help")]);
    app.panel(id, message, &text, Keyboard::new(rows)).await?;
    Ok(())
}

// The caller holds the user lock. Only the latest confirmation can end a session.
pub(super) async fn open(
    app: &App,
    id: i64,
    message: Option<MessageId>,
    action: &str,
) -> Result<()> {
    if message.is_none() {
        app.pending_groups.invalidate(&id).await;
    }
    if action == "menu:confirm_logout" {
        if let Some(mid) = message
            && app.pending_logout.get(&id).await == Some(mid)
        {
            app.sign_out(id).await?;
            app.panel(
                id,
                message,
                tr!(LOGGED_OUT),
                Keyboard::new(vec![vec![button(tr!(MENU_BUTTON), "menu:home")]]),
            )
            .await?;
            if let Err(error) = commands::reset_commands(app, id).await {
                tracing::warn!(%error, "could not reset the chat command menu");
            }
            return Ok(());
        }
        return home(app, id, message).await;
    }
    app.pending_logout.invalidate(&id).await;
    let (text, rows) = match action {
        "menu:home" => return home(app, id, message).await,
        "menu:help" => {
            let bot = app.bot_username.as_str();
            (
                format!(
                    "{}\n\n{}\n\n{}\n{}",
                    tr!(HELP_BUTTON),
                    tr!(HELP),
                    tr!(INLINE_GUIDE, bot = bot),
                    tr!(INLINE_EXAMPLE, bot = bot)
                ),
                vec![back("menu:home")],
            )
        }
        "menu:login" => (
            format!(
                "{}\n\n{}\n\n{}",
                tr!(LOGIN_GUIDE),
                tr!(LOGIN_DETAILS),
                tr!(LOGIN_EXAMPLE)
            ),
            vec![back("menu:home")],
        ),
        "menu:language" => {
            let target = if app.storage.account(id).await?.is_some() {
                "menu:settings"
            } else {
                "menu:home"
            };
            (
                tr!(LANGUAGE_PROMPT).to_owned(),
                vec![
                    vec![
                        button(
                            selected(crate::i18n::current() == Language::Ru, "Русский"),
                            "language:ru",
                        ),
                        button(
                            selected(crate::i18n::current() == Language::En, "English"),
                            "language:en",
                        ),
                    ],
                    back(target),
                ],
            )
        }
        "menu:logout" => {
            let mid = app
                .panel(
                    id,
                    message,
                    tr!(LOGOUT_QUESTION),
                    Keyboard::new(vec![
                        vec![button(tr!(CONFIRM_LOGOUT), "menu:confirm_logout")],
                        vec![button(tr!(CANCEL), "menu:home")],
                    ]),
                )
                .await?;
            app.pending_logout.insert(id, mid).await;
            return Ok(());
        }
        _ if action.starts_with("language:") => {
            if let Some(lang) = action.strip_prefix("language:").and_then(Language::parse) {
                commands::change_language(app, id, lang, message).await?;
            }
            return Ok(());
        }
        _ => return account_action(app, id, message, action).await,
    };
    app.panel(id, message, &text, Keyboard::new(rows)).await?;
    Ok(())
}

async fn account_action(
    app: &App,
    id: i64,
    message: Option<MessageId>,
    action: &str,
) -> Result<()> {
    let Some(mut a) = app.storage.account(id).await? else {
        return home(app, id, message).await;
    };
    match action {
        "menu:today" | "menu:tomorrow" => {
            let today = app.now().date_naive();
            let date = if action == "menu:tomorrow" {
                shift(today, 1)?
            } else {
                today
            };
            return app.show(&a, &View::own(&a, date), message, false).await;
        }
        "menu:group" => {
            let Some(mid) = message else { return Ok(()) };
            let view = View::own(&a, app.now().date_naive());
            return prompt_group(app, id, mid, view, "menu:home").await;
        }
        "menu:settings" => (),
        "menu:alerts:on" | "menu:alerts:off" => {
            app.storage
                .set_alerts(id, action == "menu:alerts:on")
                .await?;
        }
        "menu:notify:on" | "menu:notify:off" => {
            a.notify = action == "menu:notify:on";
            app.storage.set_notify(id, a.notify).await?;
        }
        "menu:subgroup" if a.teacher_hash.is_empty() => {
            let keyboard = Keyboard::new(vec![
                vec![
                    button(
                        selected(!a.show_all && a.subgroup == "left", tr!(SUB_ONE)),
                        "menu:subgroup:left",
                    ),
                    button(
                        selected(!a.show_all && a.subgroup == "right", tr!(SUB_TWO)),
                        "menu:subgroup:right",
                    ),
                ],
                vec![button(selected(a.show_all, tr!(BOTH)), "menu:subgroup:all")],
                back("menu:settings"),
            ]);
            app.panel(id, message, tr!(CHOOSE_SUBGROUP), keyboard)
                .await?;
            return Ok(());
        }
        "menu:subgroup:left" | "menu:subgroup:right" | "menu:subgroup:all"
            if a.teacher_hash.is_empty() =>
        {
            a.show_all = action.ends_with(":all");
            if !a.show_all {
                a.subgroup = if action.ends_with(":left") {
                    "left"
                } else {
                    "right"
                }
                .into();
            }
            app.storage
                .set_subgroup(id, &a.subgroup, a.show_all)
                .await?;
        }
        _ => return Ok(()),
    }
    let alerts = app.storage.alerts_enabled(id).await?;
    let text = format!("{}\n\n{}", tr!(SETTINGS), tr!(ALERTS_INFO));
    app.panel(id, message, &text, settings(&a, alerts)).await?;
    Ok(())
}

pub(super) async fn prompt_group(
    app: &App,
    id: i64,
    message: MessageId,
    mut view: View,
    back_target: &str,
) -> Result<()> {
    view.screen = Screen::GroupInput;
    app.present(
        id,
        Some(message),
        tr!(GROUP_PROMPT),
        Keyboard::new(vec![back(back_target)]),
        &view,
    )
    .await?;
    app.pending_groups.insert(id, message.0).await;
    Ok(())
}
