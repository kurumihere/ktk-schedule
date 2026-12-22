//! Validate button ownership before reading or mutating saved message state.

use super::*;

/// Acknowledge a private button press before starting work that may contact KTK.
pub async fn handle_callback(app: Arc<App>, query: CallbackQuery) -> Result<()> {
    let Some(message) = query.message.as_ref() else {
        let _ = app
            .bot
            .answer_callback_query(query.id)
            .text(crate::messages::STALE_MESSAGE)
            .await;
        return Ok(());
    };
    let id = message.chat().id.0;
    if !message.chat().is_private() || query.from.id.0 as i64 != id {
        app.bot
            .answer_callback_query(query.id)
            .text(crate::messages::FOREIGN_BUTTONS)
            .show_alert(true)
            .await?;
        return Ok(());
    }
    let _ = app.bot.answer_callback_query(query.id.clone()).await;
    if !app.allow(id, false) {
        return Ok(());
    }
    let Some(data) = query.data.as_deref() else {
        return Ok(());
    };
    let work = callback_inner(&app, id, message.id(), data);
    run_handler(
        &app,
        id,
        std::time::Duration::from_secs(120),
        work,
        crate::messages::SCHEDULE_FAILED,
    )
    .await
}

/// Restore the originating panel and route its action under the user lock.
async fn callback_inner(app: &App, id: i64, message: MessageId, data: &str) -> Result<()> {
    let _guard = app.lock_user(id).await;
    if data == "stats:refresh" {
        return menu::stats(app, id, Some(message)).await;
    }
    let menu_action = data.starts_with("menu:");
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
        app.send(id, crate::messages::STALE_MESSAGE).await?;
        return Ok(());
    };
    let outcome = app.apply_schedule_callback(&a, &mut view, data).await?;
    match outcome {
        CallbackOutcome::Show | CallbackOutcome::Refresh => (),
        CallbackOutcome::Done => return Ok(()),
        CallbackOutcome::Unhandled => match data {
            "schedule:group:select" => {
                return menu::prompt_group(app, id, message, view, "schedule:back").await;
            }
            "schedule:my" => view = View::own(&a, view.date),
            "schedule:download" => {
                return download(app, &a, &view).await;
            }
            _ if data.starts_with("schedule:day:") => {
                let Some(date) = data
                    .strip_prefix("schedule:day:")
                    .and_then(|value| value.parse::<NaiveDate>().ok())
                    .filter(|date| {
                        within_reach(*date, app.now().date_naive())
                            && week_start(*date) == view.week()
                    })
                else {
                    app.send(id, crate::messages::STALE_MESSAGE).await?;
                    return Ok(());
                };
                view.date = date;
                view.screen = Screen::Schedule;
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
        app.show(
            &a,
            &view,
            Some(message),
            matches!(outcome, CallbackOutcome::Refresh),
        )
        .await
    }
}

/// Resolve visible files through the live session and deliver each one independently.
async fn download(app: &App, a: &Account, view: &View) -> Result<()> {
    let loaded = app.load(a, view, false).await?;
    let Some(session) = &loaded.session else {
        app.send(a.id, crate::messages::FILES_OFFLINE).await?;
        return Ok(());
    };
    let Some(day) = app.selected_day(&loaded, view.date) else {
        return Ok(());
    };
    let is_personal = view.scope(a) == ScheduleScope::Student;
    let subjects = visible_subjects(day, view, !a.teacher_hash.is_empty() || is_personal);
    let ids = lesson_file_ids(&subjects)?;
    if ids.is_empty() {
        app.send(a.id, crate::messages::NO_FILES).await?;
        return Ok(());
    }
    let caption = |id: i64| {
        session
            .client
            .document(id)
            .map(|d| d.caption)
            .unwrap_or_else(|_| format!("file_{id}"))
    };
    let mut list = "Файлы:".to_string();
    list.push('\n');
    for id in &ids {
        render::write_filename(&mut list, &caption(*id));
    }
    app.send(a.id, list.trim_end()).await?;
    stream::iter(ids.into_iter().map(|id| {
        let caption = &caption;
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
    .for_each(|()| std::future::ready(()))
    .await;
    Ok(())
}
