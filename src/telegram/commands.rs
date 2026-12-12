use super::*;

/// The "/" menu: every command in private chats (the only place they work, golden rule 1),
/// plus the owner tools in the owner's chat.
pub async fn set_commands(app: &App) -> Result<()> {
    let commands = |list: &[(&str, &str)]| -> Vec<BotCommand> {
        list.iter()
            .map(|(name, description)| BotCommand::new(*name, *description))
            .collect()
    };
    app.bot
        .set_my_commands(commands(&render::COMMANDS))
        .scope(BotCommandScope::AllPrivateChats)
        .await?;
    if app.config.owner_id > 0 {
        let owner: Vec<_> = render::COMMANDS
            .iter()
            .chain(&render::OWNER_COMMANDS)
            .copied()
            .collect();
        app.bot
            .set_my_commands(commands(&owner))
            .scope(BotCommandScope::Chat {
                chat_id: ChatId(app.config.owner_id).into(),
            })
            .await?;
    }
    Ok(())
}

pub async fn handle_message(app: Arc<App>, message: Message) -> Result<()> {
    let id = message.chat.id.0;
    // A broadcast paces itself through Telegram's limits; only requests get the usual deadline.
    let broadcast = message
        .text()
        .is_some_and(|text| command(text).0.split('@').next() == Some("/announce"));
    let deadline = std::time::Duration::from_secs(if broadcast { 3600 } else { 120 });
    let work = message_inner(&app, &message);
    tokio::select! {
        _ = app.cancel.cancelled() => (),
        result = tokio::time::timeout(deadline, work) => {
            match result {
                Ok(Ok(())) => (),
                Ok(Err(error)) if login_required(&error) => { let _ = app.send(id, render::LOGIN_AGAIN).await; }
                Ok(Err(error)) => { tracing::warn!(chat_id=id, error=%error, "message handler failed"); let _ = app.send(id, render::REQUEST_FAILED).await; }
                Err(_) => { let _ = app.send(id, render::TIMEOUT).await; }
            }
        }
    }
    Ok(())
}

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
        "/start" => {
            app.send(id, render::HELP).await?;
        }
        "/my_id" => {
            app.send(
                id,
                &format!(
                    "Telegram ID: {}",
                    message.from.as_ref().map(|u| u.id.0 as i64).unwrap_or(id)
                ),
            )
            .await?;
        }
        "/login" => {
            if !private(message) {
                app.send(id, render::PRIVATE_ONLY).await?;
                return Ok(());
            }
            if app
                .bot
                .delete_message(message.chat.id, message.id)
                .await
                .is_err()
            {
                app.send(id, render::LOGIN_CANCELLED).await?;
                return Ok(());
            }
            if !app.allow(id, true).await {
                app.send(id, render::TOO_MANY_LOGINS).await?;
                return Ok(());
            }
            let args: Vec<_> = args.split_whitespace().collect();
            if args.len() != 2 {
                app.send(id, render::LOGIN_USAGE).await?;
                return Ok(());
            }
            match app.sign_in(id, args[0], args[1]).await {
                Ok(a) => {
                    app.send(id, &render::signed_in(&a)).await?;
                    // The timetable right away: no extra command needed.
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
        "/logout" => {
            if !private(message) {
                app.send(id, render::PRIVATE_ONLY).await?;
                return Ok(());
            }
            app.sign_out(id).await?;
            app.send(id, render::LOGGED_OUT).await?;
        }
        "/schedule" => {
            if !private(message) {
                app.send(id, render::PRIVATE_ONLY).await?;
                return Ok(());
            }
            if !app.allow(id, false).await {
                return Ok(());
            }
            let Some(a) = account(app, id).await? else {
                return Ok(());
            };
            let date = match parse_date(args, app.now().date_naive()) {
                Ok(d) => d,
                Err(_) => {
                    app.send(id, render::DATE_FORMAT).await?;
                    return Ok(());
                }
            };
            app.pending_groups.invalidate(&id).await;
            app.show_schedule_or_reply(id, &a, &View::own(&a, date))
                .await?;
        }
        "/notify_on" | "/notify_off" => {
            if !private(message) {
                app.send(id, render::PRIVATE_ONLY).await?;
                return Ok(());
            }
            if account(app, id).await?.is_none() {
                return Ok(());
            }
            let enabled = cmd == "/notify_on";
            app.storage.set_notify(id, enabled).await?;
            app.send(
                id,
                if enabled {
                    render::NOTIFY_ON
                } else {
                    render::NOTIFY_OFF
                },
            )
            .await?;
        }
        "/stats" => {
            if owner(app, message) {
                app.send(id, &app.stats().await?).await?;
            }
        }
        "/announce" => announce(app, message, args).await?,
        _ => {
            if private(message)
                && !text.starts_with('/')
                && let Some(message_id) = app.pending_groups.get(&id).await
            {
                let Some(group) = parse_group_id(text) else {
                    app.send(id, render::GROUP_FORMAT).await?;
                    return Ok(());
                };
                if !app.allow(id, false).await {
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
                view.screen = Screen::Schedule;
                app.show(&a, &view, None, false).await?;
                app.pending_groups.invalidate(&id).await;
                return Ok(());
            }
            // In groups the bot only answers its own commands; anything else is chatter.
            if !private(message) {
                return Ok(());
            }
            app.send(
                id,
                if owner(app, message) {
                    render::ANNOUNCE_HINT
                } else {
                    render::UNKNOWN_COMMAND
                },
            )
            .await?;
        }
    }
    Ok(())
}

async fn announce(app: &App, message: &Message, text: &str) -> Result<()> {
    let id = message.chat.id.0;
    if app.config.owner_id == 0 {
        app.send(id, render::ANNOUNCE_OFF).await?;
        return Ok(());
    }
    if !owner(app, message) {
        app.send(id, render::NO_ACCESS).await?;
        return Ok(());
    }
    let reply_id = message.reply_to_message().map(|m| m.id);
    if text.is_empty() && reply_id.is_none() {
        app.send(id, render::ANNOUNCE_USAGE).await?;
        return Ok(());
    }
    let recipients = app.storage.ids().await?;
    if recipients.is_empty() {
        app.send(id, render::NO_RECIPIENTS).await?;
        return Ok(());
    }
    let results = stream::iter(recipients.into_iter().map(|recipient| async move {
        if let Some(reply_id) = reply_id
            && text.is_empty()
        {
            app.bot
                .copy_message(ChatId(recipient), message.chat.id, reply_id)
                .await
                .map(|_| ())
        } else {
            app.bot
                .send_message(ChatId(recipient), render::fit_text(text, 4096))
                .await
                .map(|_| ())
        }
    }))
    .boxed()
    .buffer_unordered(4)
    .collect::<Vec<_>>()
    .await;
    let sent = results.iter().filter(|r| r.is_ok()).count();
    app.send(id, &render::announce_done(sent, results.len() - sent))
        .await?;
    Ok(())
}
