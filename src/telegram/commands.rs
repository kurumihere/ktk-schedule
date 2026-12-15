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

// A chat-specific menu takes precedence over the global language menus.
async fn set_menu(
    app: &App,
    scope: BotCommandScope,
    owner: bool,
    selected: Option<Language>,
) -> Result<()> {
    // Update the previous Russian override as well as the fallback and English menus.
    for code in [None, Some(Language::Ru), Some(Language::En)] {
        let language = code.unwrap_or_default();
        let commands = selected.unwrap_or(language).sync_scope(|| menu(owner));
        let mut request = app.bot.set_my_commands(commands).scope(scope.clone());
        if let Some(lang) = code {
            request = request.language_code(lang.code());
        }
        request.await?;
        if selected.is_some() && !owner {
            break;
        }
    }
    Ok(())
}

pub async fn set_commands(app: &App) -> Result<()> {
    set_menu(app, BotCommandScope::AllPrivateChats, false, None).await?;
    let id = app.config.owner_id;
    if id > 0 {
        set_menu(app, chat_scope(id), true, app.storage.language(id).await?).await?;
    }
    Ok(())
}

pub(super) async fn change_language(
    app: &App,
    id: i64,
    lang: Language,
    message: Option<MessageId>,
) -> Result<()> {
    app.storage.set_language(id, lang).await?;
    lang.scope(async {
        if let Some(message) = message {
            menu::home(app, id, Some(message)).await?;
        } else {
            app.send(id, tr!(LANGUAGE_SAVED)).await?;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await?;
    if let Err(error) = set_menu(app, chat_scope(id), id == app.config.owner_id, Some(lang)).await {
        tracing::warn!(%error, "could not update the chat command menu");
    }
    Ok(())
}

pub(super) async fn reset_commands(app: &App, id: i64) -> Result<()> {
    if id == app.config.owner_id {
        set_menu(app, chat_scope(id), true, None).await
    } else {
        app.bot.delete_my_commands().scope(chat_scope(id)).await?;
        Ok(())
    }
}

pub async fn handle_message(app: Arc<App>, message: Message) -> Result<()> {
    let lang = match &message.from {
        Some(user) if private(&message) => language(&app, user).await,
        Some(user) => Language::from_telegram(user.language_code.as_deref()),
        None => Language::default(),
    };
    lang.scope(handle_localized(app, message)).await
}

async fn handle_localized(app: Arc<App>, message: Message) -> Result<()> {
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
                Ok(Err(error)) if login_required(&error) => { let _ = app.send(id, tr!(LOGIN_AGAIN)).await; }
                Ok(Err(error)) => { tracing::warn!(chat_id=id, error=%error, "message handler failed"); let _ = app.send(id, tr!(REQUEST_FAILED)).await; }
                Err(_) => { let _ = app.send(id, tr!(TIMEOUT)).await; }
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
        "/start" | "/menu" | "/help" | "/language" | "/logout" => {
            if !private(message) {
                app.send(id, tr!(PRIVATE_ONLY)).await?;
                return Ok(());
            }
            let action = match cmd {
                "/start" if args == "login" => "menu:login",
                "/help" => "menu:help",
                "/language" => {
                    if let Some(lang) = Language::parse(&args.to_ascii_lowercase()) {
                        return change_language(app, id, lang, None).await;
                    }
                    "menu:language"
                }
                "/logout" => "menu:logout",
                _ => "menu:home",
            };
            menu::open(app, id, None, action).await?;
            // Previously customized menus override the global command list across releases.
            if cmd == "/start"
                && id != app.config.owner_id
                && let Some(lang) = app.storage.language(id).await?
                && let Err(error) = set_menu(app, chat_scope(id), false, Some(lang)).await
            {
                tracing::warn!(%error, "could not refresh the chat command menu");
            }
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
                app.send(id, tr!(PRIVATE_ONLY)).await?;
                return Ok(());
            }
            if app
                .bot
                .delete_message(message.chat.id, message.id)
                .await
                .is_err()
            {
                app.send(id, tr!(LOGIN_CANCELLED)).await?;
                return Ok(());
            }
            if !app.allow(id, true).await {
                app.send(id, tr!(TOO_MANY_LOGINS)).await?;
                return Ok(());
            }
            let args: Vec<_> = args.split_whitespace().collect();
            if args.len() != 2 {
                app.send(id, tr!(LOGIN_USAGE)).await?;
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
        "/schedule" => {
            if !private(message) {
                app.send(id, tr!(PRIVATE_ONLY)).await?;
                return Ok(());
            }
            if !app.allow(id, false).await {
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
                    app.send(id, tr!(DATE_FORMAT)).await?;
                    return Ok(());
                }
            };
            app.pending_groups.invalidate(&id).await;
            app.show_schedule_or_reply(id, &a, &View::own(&a, date))
                .await?;
        }
        "/notify_on" | "/notify_off" => {
            if !private(message) {
                app.send(id, tr!(PRIVATE_ONLY)).await?;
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
                    tr!(NOTIFY_ON)
                } else {
                    tr!(NOTIFY_OFF)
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
                    app.send(id, tr!(GROUP_FORMAT)).await?;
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
                app.show(&a, &view, Some(MessageId(message_id)), false)
                    .await?;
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
                    tr!(ANNOUNCE_HINT)
                } else {
                    tr!(UNKNOWN_COMMAND)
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
        app.send(id, tr!(ANNOUNCE_OFF)).await?;
        return Ok(());
    }
    if !owner(app, message) {
        app.send(id, tr!(NO_ACCESS)).await?;
        return Ok(());
    }
    let reply_id = message.reply_to_message().map(|m| m.id);
    if text.is_empty() && reply_id.is_none() {
        app.send(id, tr!(ANNOUNCE_USAGE)).await?;
        return Ok(());
    }
    let recipients = app.storage.ids().await?;
    if recipients.is_empty() {
        app.send(id, tr!(NO_RECIPIENTS)).await?;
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
