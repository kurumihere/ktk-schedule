use super::keyboard::selected;
use super::*;

pub(super) async fn stats(app: &App, id: i64, message: Option<MessageId>) -> Result<()> {
    if app.config.owner_id > 0 && id == app.config.owner_id {
        let keyboard = Keyboard::new(vec![vec![button(
            crate::messages::REFRESH,
            "stats:refresh",
        )]]);
        app.panel(id, message, &app.stats().await?, keyboard)
            .await?;
    }
    Ok(())
}

fn back(target: &str) -> Vec<Button> {
    vec![button(crate::messages::BACK, target)]
}

fn notifications(enabled: bool) -> &'static str {
    if enabled {
        "✅ Утреннее расписание включено"
    } else {
        "Утреннее расписание выключено"
    }
}

fn subgroup(a: &Account) -> &'static str {
    if a.show_all {
        crate::messages::SUB_BOTH
    } else {
        subgroup_label(&a.subgroup)
    }
}

fn settings(a: &Account) -> Keyboard {
    let mut rows = vec![vec![button(
        crate::messages::NOTIFICATIONS,
        "menu:notifications",
    )]];
    if a.group_id.is_some() {
        rows.push(vec![button(subgroup(a), "menu:subgroup")]);
    }
    rows.push(vec![button("Выйти из аккаунта", "menu:logout")]);
    rows.push(back("menu:home"));
    Keyboard::new(rows)
}

pub(super) async fn home(app: &App, id: i64, message: Option<MessageId>) -> Result<()> {
    let account = app.storage.menu_account(id).await?;
    let mut text = String::new();
    let mut rows = Vec::new();
    if let Some(state) = account.as_ref().filter(|state| state.signed_in) {
        let a = &state.account;
        if let Some(group) = a.group_id {
            text.push_str(&format!("Группа {group} | {}", subgroup(a)));
        } else if a.teacher_hash.is_empty() {
            text.push_str("Группа не указана");
        } else {
            text.push_str("Преподаватель");
        }
        text.push('\n');
        text.push_str(notifications(a.notify));
        if a.notify {
            text.push_str(&format!(
                " | {}",
                a.notification_time(app.config.notify_time).format("%H:%M")
            ));
        }
        if state.alerts {
            text.push('\n');
            text.push_str("✅ Уведомления об изменениях включены");
        }
        rows.push(vec![
            button(crate::messages::TODAY, "menu:today"),
            button("Завтра", "menu:tomorrow"),
        ]);
        rows.push(vec![button(crate::messages::OTHER_GROUP, "menu:group")]);
    } else {
        text.push_str(if account.is_some() {
            crate::messages::LOGIN_AGAIN
        } else {
            "Для доступа к расписанию войдите в аккаунт колледжа."
        });
        rows.push(vec![button("Войти", "menu:login")]);
    }
    let mut actions = Vec::new();
    if account.is_some() {
        actions.push(button(crate::messages::SETTINGS, "menu:settings"));
    }
    actions.push(button(crate::messages::HELP_BUTTON, "menu:help"));
    rows.push(actions);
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
                crate::messages::LOGGED_OUT,
                Keyboard::new(vec![vec![button(
                    crate::messages::MENU_BUTTON,
                    "menu:home",
                )]]),
            )
            .await?;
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
                    "{}\n\n{}\n\n{}\n\nВ любом чате отправьте расписание через @{bot}.\nНапример, @{bot} 369 1 завтра покажет расписание группы 369 для первой подгруппы на завтра.",
                    crate::messages::HELP_BUTTON,
                    crate::messages::HELP,
                    crate::messages::HELP_NOTIFICATIONS
                ),
                vec![back("menu:home")],
            )
        }
        "menu:login" => (
            "Вход в аккаунт колледжа\n\nОтправьте команду одним сообщением в этом чате. Бот удалит сообщение с паролем перед входом.\n\n/login логин пароль".to_owned(),
            vec![back("menu:home")],
        ),
        "menu:logout" => {
            let mid = app
                .panel(
                    id,
                    message,
                    "Выйти из аккаунта? Бот удалит сохранённую сессию, расписание и настройки.",
                    Keyboard::new(vec![
                        vec![button("Выйти и удалить данные", "menu:confirm_logout")],
                        vec![button("Отмена", "menu:home")],
                    ]),
                )
                .await?;
            app.pending_logout.insert(id, mid).await;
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
        "menu:notifications" | "menu:alerts:on" | "menu:alerts:off" | "menu:notify:on"
        | "menu:notify:off" | "menu:time" => {
            return notification_menu(app, &mut a, message, action).await;
        }
        "menu:subgroup" if a.group_id.is_some() => {
            let mut rows = vec![
                vec![
                    button(
                        selected(
                            !a.show_all && a.subgroup == "left",
                            crate::messages::SUB_ONE,
                        ),
                        "menu:subgroup:left",
                    ),
                    button(
                        selected(
                            !a.show_all && a.subgroup == "right",
                            crate::messages::SUB_TWO,
                        ),
                        "menu:subgroup:right",
                    ),
                ],
                vec![button(
                    selected(a.show_all, crate::messages::BOTH),
                    "menu:subgroup:all",
                )],
            ];
            if a.personal_subgroup.is_empty() && (a.show_all || !a.subgroup.is_empty()) {
                rows.push(vec![button(
                    crate::messages::PERSONAL_SCHEDULE,
                    "menu:subgroup:personal",
                )]);
            }
            rows.push(back("menu:settings"));
            let keyboard = Keyboard::new(rows);
            app.panel(id, message, "Выбор подгруппы", keyboard).await?;
            return Ok(());
        }
        "menu:subgroup:left"
        | "menu:subgroup:right"
        | "menu:subgroup:all"
        | "menu:subgroup:personal"
            if a.group_id.is_some() =>
        {
            a.show_all = action.ends_with(":all");
            match action {
                "menu:subgroup:left" => a.subgroup = "left".into(),
                "menu:subgroup:right" => a.subgroup = "right".into(),
                "menu:subgroup:personal" => a.subgroup.clone_from(&a.personal_subgroup),
                _ => (),
            }
            app.storage
                .set_subgroup(id, &a.subgroup, a.show_all)
                .await?;
        }
        _ if action.starts_with("menu:hour:") || action.starts_with("menu:time:") => {
            return notification_menu(app, &mut a, message, action).await;
        }
        _ => return Ok(()),
    }
    app.panel(id, message, crate::messages::SETTINGS, settings(&a))
        .await?;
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
        crate::messages::GROUP_PROMPT,
        Keyboard::new(vec![back(back_target)]),
        &view,
    )
    .await?;
    app.pending_groups.insert(id, message.0).await;
    Ok(())
}

fn hour_picker(time: chrono::NaiveTime, default: chrono::NaiveTime) -> Keyboard {
    use chrono::Timelike;
    let mut rows = Vec::new();
    for start in (0..24).step_by(6) {
        let hours = (start..start + 6).map(|h| {
            button(
                selected(h == time.hour(), format!("{h:02}")),
                format!("menu:hour:{h}"),
            )
        });
        rows.push(hours.collect());
    }
    rows.push(vec![button(
        format!("По умолчанию | {time}", time = default.format("%H:%M")),
        "menu:time:default",
    )]);
    rows.push(back("menu:notifications"));
    Keyboard::new(rows)
}

fn minute_picker(time: chrono::NaiveTime, hour: u32) -> Keyboard {
    use chrono::Timelike;
    let mut rows = Vec::new();
    for start in (0..60).step_by(15) {
        let minutes = (start..start + 15).step_by(5).map(|minute| {
            let label = format!("{hour:02}:{minute:02}");
            let active = hour == time.hour() && minute == time.minute();
            button(selected(active, &label), format!("menu:time:{label}"))
        });
        rows.push(minutes.collect());
    }
    rows.push(back("menu:time"));
    Keyboard::new(rows)
}

async fn notification_menu(
    app: &App,
    a: &mut Account,
    message: Option<MessageId>,
    action: &str,
) -> Result<()> {
    use chrono::NaiveTime;
    let default = app.config.notify_time;
    let mut time = a.notification_time(default);
    let id = a.id;
    match action {
        "menu:notify:on" | "menu:notify:off" => {
            a.notify = action == "menu:notify:on";
            app.storage.set_notify(id, a.notify).await?;
        }
        "menu:alerts:on" | "menu:alerts:off" => {
            app.storage
                .set_alerts(id, action == "menu:alerts:on")
                .await?;
        }
        "menu:time" => {
            let text = "Выберите час отправки\n\nДля точного времени отправьте /notify_on 07:43";
            app.panel(id, message, text, hour_picker(time, default))
                .await?;
            return Ok(());
        }
        "menu:time:default" => {
            app.storage.set_notification_time(id, None).await?;
            time = default;
        }
        "menu:notifications" => (),
        _ => {
            if let Some(hour) = action
                .strip_prefix("menu:hour:")
                .and_then(|h| h.parse::<u32>().ok())
                .filter(|h| *h < 24)
            {
                app.panel(
                    id,
                    message,
                    "Выберите время отправки",
                    minute_picker(time, hour),
                )
                .await?;
                return Ok(());
            }
            let Some(chosen) = action
                .strip_prefix("menu:time:")
                .and_then(|s| NaiveTime::parse_from_str(s, "%H:%M").ok())
            else {
                return Ok(());
            };
            app.storage.set_notification_time(id, Some(chosen)).await?;
            time = chosen;
        }
    }
    let alerts = app.storage.alerts_enabled(id).await?;
    let rows = vec![
        vec![button(
            notifications(a.notify),
            if a.notify {
                "menu:notify:off"
            } else {
                "menu:notify:on"
            },
        )],
        vec![button(
            format!("Время отправки | {time}", time = time.format("%H:%M")),
            "menu:time",
        )],
        vec![button(
            if alerts {
                "✅ Уведомлять об изменениях"
            } else {
                "Уведомлять об изменениях"
            },
            if alerts {
                "menu:alerts:off"
            } else {
                "menu:alerts:on"
            },
        )],
        back("menu:settings"),
    ];
    let text = format!(
        "{}\n\n{}",
        crate::messages::NOTIFICATIONS,
        "Проверка изменений на сегодня и завтра каждые 15 минут. Первая проверка проходит без уведомления."
    );
    app.panel(id, message, &text, Keyboard::new(rows)).await?;
    Ok(())
}
