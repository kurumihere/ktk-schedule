//! Route bot commands and group-number replies under the chat lock.

use super::*;

fn menu(owner: bool) -> Vec<BotCommand> {
    render::commands(owner)
        .into_iter()
        .map(|(name, description)| BotCommand::new(name, description))
        .collect()
}

fn chat_scope(id: i64) -> BotCommandScope {
    BotCommandScope::Chat {
        chat_id: ChatId(id).into(),
    }
}

async fn set_menu(app: &App, scope: BotCommandScope, owner: bool) -> Result<()> {
    app.bot
        .set_my_commands(menu(owner))
        .scope(scope.clone())
        .await?;
    // Telegram keeps old per-language menus ahead of the default menu.
    for code in ["ru", "en"] {
        app.bot
            .delete_my_commands()
            .scope(scope.clone())
            .language_code(code)
            .await?;
    }
    Ok(())
}

/// Register the private command menu and the owner's additional commands.
pub async fn set_commands(app: &App) -> Result<()> {
    set_menu(app, BotCommandScope::AllPrivateChats, false).await?;
    let id = app.config.owner_id;
    if id > 0 {
        set_menu(app, chat_scope(id), true).await?;
    }
    Ok(())
}

/// Process an incoming message with the shared timeout and error policy.
pub async fn handle_message(app: Arc<App>, message: Message) -> Result<()> {
    let id = message.chat.id.0;
    // Broadcasts may exceed the normal request timeout.
    let broadcast = message
        .text()
        .is_some_and(|text| command(text).0.split('@').next() == Some("/announce"));
    let deadline = std::time::Duration::from_secs(if broadcast { 3600 } else { 120 });
    let work = message_inner(&app, &message);
    run_handler(&app, id, deadline, work, crate::messages::REQUEST_FAILED).await
}

/// Ignore commands addressed to other bots and check the chat before acting on credentials.
async fn message_inner(app: &App, message: &Message) -> Result<()> {
    let id = message.chat.id.0;
    let _guard = app.lock_user(id).await;
    let Some(text) = message.text() else {
        return Ok(());
    };
    let (raw_command, args) = command(text);
    let cmd = if let Some((name, mention)) = raw_command.split_once('@') {
        if !mention.eq_ignore_ascii_case(&app.bot_username) {
            return Ok(());
        }
        name
    } else {
        raw_command
    };
    match cmd {
        "/start" | "/menu" | "/help" | "/logout" => {
            if !private(message) {
                app.send(id, crate::messages::PRIVATE_ONLY).await?;
                return Ok(());
            }
            let action = match cmd {
                "/start" if args == "login" => "menu:login",
                "/help" => "menu:help",
                "/logout" => "menu:logout",
                _ => "menu:home",
            };
            menu::open(app, id, None, action).await?;
            // Previously customized menus override the global command list across releases.
            if cmd == "/start"
                && id != app.config.owner_id
                && let Err(error) = app.bot.delete_my_commands().scope(chat_scope(id)).await
            {
                tracing::warn!(%error, "could not refresh the chat command menu");
            }
        }
        "/my_id" => {
            if owner(app, message) {
                app.send(id, &format!("Telegram ID: {id}")).await?;
            }
        }
        "/login" => {
            if !private(message) {
                app.send(id, crate::messages::PRIVATE_ONLY).await?;
                return Ok(());
            }
            if app
                .bot
                .delete_message(message.chat.id, message.id)
                .await
                .is_err()
            {
                app.send(id, crate::messages::LOGIN_CANCELLED).await?;
                return Ok(());
            }
            if !app.allow(id, true) {
                app.send(id, crate::messages::TOO_MANY_LOGINS).await?;
                return Ok(());
            }
            let args: Vec<_> = args.split_whitespace().collect();
            if args.len() != 2 {
                app.send(id, crate::messages::LOGIN_USAGE).await?;
                return Ok(());
            }
            match app.sign_in(id, args[0], args[1]).await {
                Ok(a) => {
                    app.send(id, &render::signed_in(&a)).await?;
                    app.show_schedule_or_reply(id, &a, &View::own(&a, app.now().date_naive()))
                        .await?;
                }
                Err(error) => {
                    if !error.is::<crate::workspace::CredentialsRejected>() {
                        tracing::warn!(chat_id = id, error = %error, "login failed");
                    }
                    app.send(id, login_failure(&error)).await?;
                }
            }
        }
        "/schedule" => {
            if !private(message) {
                app.send(id, crate::messages::PRIVATE_ONLY).await?;
                return Ok(());
            }
            if !app.allow(id, false) {
                return Ok(());
            }
            let Some(a) = account(app, id).await? else {
                return Ok(());
            };
            let today = app.now().date_naive();
            let date = match parse_day(args, today)
                .map(Ok)
                .unwrap_or_else(|| parse_date(args, today))
            {
                Ok(d) => d,
                Err(_) => {
                    app.send(id, crate::messages::DATE_FORMAT).await?;
                    return Ok(());
                }
            };
            app.pending_groups.invalidate(&id).await;
            app.show_schedule_or_reply(id, &a, &View::own(&a, date))
                .await?;
        }
        "/notify_on" | "/notify_off" => {
            if !private(message) {
                app.send(id, crate::messages::PRIVATE_ONLY).await?;
                return Ok(());
            }
            let Some(a) = account(app, id).await? else {
                return Ok(());
            };
            let enabled = cmd == "/notify_on";
            let chosen = if enabled && !args.is_empty() {
                let Ok(time) = chrono::NaiveTime::parse_from_str(args, "%H:%M") else {
                    app.send(
                        id,
                        "Укажите время в формате ЧЧ:ММ, например /notify_on 07:30",
                    )
                    .await?;
                    return Ok(());
                };
                Some(time)
            } else {
                None
            };
            app.storage.set_notify_at(id, enabled, chosen).await?;
            if enabled {
                let time = chosen.unwrap_or_else(|| a.notification_time(app.config.notify_time));
                app.send(id, &crate::messages::notify_saved(time.format("%H:%M")))
                    .await?;
            } else {
                app.send(id, crate::messages::NOTIFY_OFF).await?;
            }
        }
        "/stats" => {
            if owner(app, message) {
                menu::stats(app, id, None).await?;
            }
        }
        "/announce" => announce(app, message, args).await?,
        _ => {
            if private(message)
                && !text.starts_with('/')
                && let Some(message_id) = app.pending_groups.get(&id).await
            {
                let Some(group) = parse_group_id(text) else {
                    app.send(id, crate::messages::GROUP_FORMAT).await?;
                    return Ok(());
                };
                if !app.allow(id, false) {
                    return Ok(());
                }
                let Some(a) = account(app, id).await? else {
                    return Ok(());
                };
                let mut view = app
                    .storage
                    .view(id, message_id)
                    .await?
                    .unwrap_or_else(|| View::own(&a, app.now().date_naive()));
                view.group = Some(group);
                view.show_all |= view.subgroup.is_empty();
                view.screen = Screen::Schedule;
                app.show(&a, &view, Some(MessageId(message_id)), false)
                    .await?;
                app.pending_groups.invalidate(&id).await;
                return Ok(());
            }
            if !private(message) {
                return Ok(());
            }
            app.send(
                id,
                if owner(app, message) {
                    crate::messages::ANNOUNCE_HINT
                } else {
                    crate::messages::UNKNOWN_COMMAND
                },
            )
            .await?;
        }
    }
    Ok(())
}

/// Copy a replied-to message or send plain text to each account with bounded concurrency.
async fn announce(app: &App, message: &Message, text: &str) -> Result<()> {
    let id = message.chat.id.0;
    if app.config.owner_id == 0 {
        app.send(id, "Рассылка отключена: не задан OWNER_TELEGRAM_ID.")
            .await?;
        return Ok(());
    }
    if !owner(app, message) {
        app.send(id, crate::messages::NO_ACCESS).await?;
        return Ok(());
    }
    let reply_id = message.reply_to_message().map(|m| m.id);
    if text.is_empty() && reply_id.is_none() {
        app.send(id, crate::messages::ANNOUNCE_USAGE).await?;
        return Ok(());
    }
    let recipients = app.storage.ids().await?;
    if recipients.is_empty() {
        app.send(id, crate::messages::NO_RECIPIENTS).await?;
        return Ok(());
    }
    let total = recipients.len();
    let body = render::fit_text(text, render::MESSAGE_LIMIT);
    let text = body.as_str();
    let sent = stream::iter(recipients.into_iter().map(|recipient| async move {
        if let Some(reply_id) = reply_id
            && text.is_empty()
        {
            app.bot
                .copy_message(ChatId(recipient), message.chat.id, reply_id)
                .await
                .map(|_| ())
        } else {
            app.bot
                .send_message(ChatId(recipient), text)
                .await
                .map(|_| ())
        }
    }))
    .boxed()
    .buffer_unordered(4)
    .filter(|result| std::future::ready(result.is_ok()))
    .count()
    .await;
    app.send(id, &render::announce_done(sent, total - sent))
        .await?;
    Ok(())
}
