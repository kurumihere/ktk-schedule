use super::*;

pub async fn handle_callback(app: Arc<App>, query: CallbackQuery) -> Result<()> {
    let lang = language(&app, &query.from).await;
    lang.scope(handle_localized(app, query)).await
}

async fn handle_localized(app: Arc<App>, query: CallbackQuery) -> Result<()> {
    let Some(message) = query.message.as_ref() else {
        let _ = app
            .bot
            .answer_callback_query(query.id)
            .text(tr!(STALE_MESSAGE))
            .await;
        return Ok(());
    };
    let id = message.chat().id.0;
    if !message.chat().is_private() || query.from.id.0 as i64 != id {
        app.bot
            .answer_callback_query(query.id)
            .text(tr!(FOREIGN_BUTTONS))
            .show_alert(true)
            .await?;
        return Ok(());
    }
    let _ = app.bot.answer_callback_query(query.id.clone()).await;
    if !app.allow(id, false).await {
        return Ok(());
    }
    let Some(data) = query.data.as_deref() else {
        return Ok(());
    };
    let work = callback_inner(&app, id, message.id(), data);
    tokio::select! {
        _ = app.cancel.cancelled() => (),
        result = tokio::time::timeout(std::time::Duration::from_secs(120), work) => {
            match result {
                Ok(Ok(())) => (),
                Ok(Err(error)) => { tracing::warn!(chat_id=id,error=%error,"callback failed"); let _ = app.send(id, failure(&error)).await; }
                Err(_) => { let _ = app.send(id, tr!(TIMEOUT)).await; }
            }
        }
    }
    Ok(())
}

async fn callback_inner(app: &App, id: i64, message: MessageId, data: &str) -> Result<()> {
    let _guard = app.lock_user(id).await;
    if data == "stats:refresh" {
        return menu::stats(app, id, Some(message)).await;
    }
    let menu_action = data.starts_with("menu:") || data.starts_with("language:");
    // A different message may still be waiting for a group number.
    if (menu_action || data == "schedule:back")
        && app.pending_groups.get(&id).await == Some(message.0)
    {
        app.pending_groups.invalidate(&id).await;
    }
    if menu_action {
        return menu::open(app, id, Some(message), data).await;
    }
    if !data.starts_with("schedule:") {
        return Ok(());
    }
    let Some(a) = account(app, id).await? else {
        return Ok(());
    };
    let Some(mut view) = app.storage.view(id, message.0).await? else {
        app.send(id, tr!(STALE_MESSAGE)).await?;
        return Ok(());
    };
    let mut refresh = false;
    match app
        .apply_schedule_callback(&a, &mut view, data, &mut refresh, 5)
        .await?
    {
        CallbackOutcome::Show => (),
        CallbackOutcome::Done => return Ok(()),
        CallbackOutcome::Unhandled => match data {
            "schedule:group:select" => {
                view.screen = Screen::GroupInput;
                app.present(
                    id,
                    Some(message),
                    tr!(GROUP_PROMPT),
                    Keyboard::new(vec![vec![button(tr!(BACK), "schedule:back")]]),
                    &view,
                )
                .await?;
                app.pending_groups.insert(id, message.0).await;
                return Ok(());
            }
            "schedule:my" => {
                let date = view.date;
                view = View::own(&a, date);
                if a.teacher_hash.is_empty() {
                    view.subgroup = a.personal_subgroup.clone();
                    view.show_all = false;
                    app.storage.set_subgroup(id, &view.subgroup, false).await?;
                }
            }
            "schedule:download" => {
                return download(app, &a, &view).await;
            }
            _ if data.starts_with("schedule:day:") => {
                let index: usize = data.trim_start_matches("schedule:day:").parse()?;
                let loaded = app.load(&a, &view, false).await?;
                let Some(day) = loaded.days.get(index) else {
                    return Ok(());
                };
                view.select_date(
                    day_date(&day.date, app.config.timezone)
                        .ok_or_else(|| anyhow!("invalid schedule date"))?,
                );
                view.screen = Screen::Schedule;
                return app
                    .show_loaded(&a, &view, Some(message), &loaded, false, "")
                    .await;
            }
            _ => return Ok(()),
        },
    }
    if view.screen == Screen::Weeks {
        app.present(
            id,
            Some(message),
            &render::week_label(view.week()),
            week_keyboard(&view, app.config.timezone)?,
            &view,
        )
        .await
    } else {
        app.show(&a, &view, Some(message), refresh).await
    }
}

async fn download(app: &App, a: &Account, view: &View) -> Result<()> {
    let loaded = app.load(a, view, false).await?;
    let Some(session) = loaded.session else {
        app.send(a.id, tr!(FILES_OFFLINE)).await?;
        return Ok(());
    };
    let Some(day) = loaded
        .days
        .iter()
        .find(|d| day_date(&d.date, app.config.timezone) == Some(view.date))
    else {
        return Ok(());
    };
    let is_personal = view.scope(a) == "personal";
    let subjects = visible_subjects_scoped(day, view, !a.teacher_hash.is_empty(), is_personal);
    let assets = session
        .assets(&subjects, !a.teacher_hash.is_empty(), false)
        .await?;
    let ids = limited_file_ids(
        subjects
            .iter()
            .flat_map(|s| s.extra_data.homework.files.iter().copied())
            .chain(assets.submissions.values().copied()),
    )?;
    if ids.is_empty() {
        app.send(a.id, tr!(NO_FILES)).await?;
        return Ok(());
    }
    let caption = |id: i64| {
        assets
            .documents
            .get(&id)
            .map(|d| d.caption.clone())
            .unwrap_or_else(|| format!("file_{id}"))
    };
    let mut list = tr!(FILES_HEADER).to_string();
    for id in &ids {
        list.push_str(&format!("\n• {}", caption(*id)));
    }
    app.send(a.id, &list).await?;
    stream::iter(ids.into_iter().map(|id| {
        let (session, caption) = (&session, &caption);
        async move {
            let work = async {
                let _permit = app.downloads.acquire().await?;
                let (data, name) = session.client.download(id).await?;
                app.bot
                    .send_document(
                        ChatId(a.id),
                        InputFile::file(data.to_path_buf()).file_name(name),
                    )
                    .await?;
                Ok::<_, anyhow::Error>(())
            };
            if let Err(e) = work.await {
                tracing::warn!(document_id=id,error=%e,"file delivery failed");
                let _ = app.send(a.id, &render::file_failed(&caption(id))).await;
            }
        }
    }))
    .boxed()
    .buffer_unordered(3)
    .collect::<Vec<_>>()
    .await;
    Ok(())
}
