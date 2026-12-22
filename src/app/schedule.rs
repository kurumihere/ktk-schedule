//! Load weeks, apply navigation actions and publish private or shared timetables.

use super::*;

impl Loaded {
    /// Distinguish an unpublished week from a single day off.
    fn no_pairs(&self, date: NaiveDate, today: NaiveDate) -> String {
        if self.days.is_empty() && date.weekday() != chrono::Weekday::Sun {
            crate::messages::NO_PAIRS_THIS_WEEK.into()
        } else {
            render::no_pairs(date, date == today)
        }
    }

    /// Place the offline warning before the optional group heading.
    fn with_header(&self, header: String, mut text: String) -> String {
        if self.stale {
            return format!("{}\n\n{header}{text}", crate::messages::STALE_SCHEDULE);
        }
        text.insert_str(0, &header);
        text
    }
}

impl App {
    /// Save a changed week, carrying forward homework that has yet to be fetched.
    ///
    /// Only the offline copy receives old homework. A failed write leaves the week dirty.
    pub(super) async fn persist_week(
        &self,
        account: &Account,
        scope: ScheduleScope,
        week: &str,
        cached: &mut CachedWeek,
    ) {
        if !cached.dirty {
            return;
        }
        let key = account.schedule_key(scope);
        let mut snapshot = cached.days.clone();
        if cached.needs_saved_homework() {
            match self.storage.schedule(account.id, &key, week).await {
                Ok(Some(previous)) => snapshot = cached.offline_snapshot(previous),
                Ok(None) => (),
                Err(error) => {
                    tracing::warn!(user_id = account.id, %error, "could not read saved schedule");
                    return;
                }
            }
        }
        match self
            .storage
            .save_schedule(account.id, &key, week, &snapshot)
            .await
        {
            Ok(()) => cached.dirty = false,
            Err(error) => {
                tracing::warn!(user_id = account.id, %error, "could not persist schedule cache")
            }
        }
    }

    /// Evict denied group data and check whether personal access still works.
    ///
    /// A personal denial invalidates the session. A denied group must never be
    /// served from the offline cache.
    pub(super) async fn session_survives_denial(
        &self,
        account: &Account,
        session: &Session,
        scope: ScheduleScope,
    ) -> Result<bool> {
        let id = account.id;
        if matches!(scope, ScheduleScope::Group(_)) {
            // Access applies to the whole group, including previously cached weeks.
            self.schedules
                .invalidate_entries_if(move |(user, _, cached, _), _| {
                    *user == id && *cached == scope
                })
                .map_err(|e| anyhow!("{e}"))?;
            self.storage
                .delete_schedules(id, &account.schedule_key(scope))
                .await?;
            if self.session_alive(session).await {
                self.persist_cookies(id, session).await;
                return Ok(true);
            }
        }
        self.forget_session(id).await;
        Ok(false)
    }

    /// Load the selected private day and its visible lesson details.
    pub async fn load(&self, account: &Account, view: &View, refresh: bool) -> Result<Loaded> {
        self.load_schedule(account, view, refresh, false).await
    }

    /// Share a weekly fetch across requests for one session, scope and Monday.
    ///
    /// A refresh bypasses the in-memory week. Temporary failures may fall back to
    /// SQLite. Inline requests omit homework and can cover multiple days.
    pub(crate) async fn load_schedule(
        &self,
        account: &Account,
        view: &View,
        refresh: bool,
        inline: bool,
    ) -> Result<Loaded> {
        let scope = view.scope(account);
        let session = self.session(account).await?;
        let key = (account.id, session.generation, scope, view.week());
        if refresh {
            self.schedules.invalidate(&key).await;
        }
        let week = view.week().to_string();
        let client = &session.client;
        let result = self
            .schedules
            .try_get_with(key, async {
                let requested = Week::new(view.week());
                let permit = self
                    .circuit
                    .acquire()
                    .ok_or_else(|| anyhow!("workspace is temporarily unavailable"))?;
                let result = tokio::time::timeout(
                    Duration::from_secs(45),
                    client.timetable(scope, requested),
                )
                .await
                .map_err(anyhow::Error::from)
                .and_then(|r| r);
                // Authentication failures do not count toward the site failure threshold.
                permit
                    .finish(result.is_ok() || result.as_ref().is_err_and(workspace::unauthorized));
                let days = result?;
                Ok::<_, anyhow::Error>(Arc::new(Mutex::new(CachedWeek::new(days))))
            })
            .await;
        let failure = match result {
            Ok(cached) => {
                let mut cached = cached.lock().await;
                let include = |day: &ScheduleDay, subject: &Subject| {
                    (inline || day_date(&day.date, self.config.timezone) == Some(view.date))
                        && visible(subject, view, scope == ScheduleScope::Student)
                };
                client
                    .lesson_extras(&mut cached, scope, &week, !inline, include)
                    .await;
                self.persist_week(account, scope, &week, &mut cached).await;
                let days = cached.days.clone();
                drop(cached);
                // Empty weeks may still be awaiting publication.
                if days.iter().all(|d| d.subjects.is_empty()) {
                    self.schedules.invalidate(&key).await;
                }
                self.persist_cookies(account.id, &session).await;
                return Ok(Loaded {
                    days,
                    session: Some(session),
                    stale: false,
                });
            }
            Err(error) if workspace::unauthorized(&error) => {
                if !self
                    .session_survives_denial(account, &session, scope)
                    .await?
                {
                    return Err(LoginRequired.into());
                }
                return Err(unshare(error));
            }
            Err(error) => unshare(error),
        };
        if let Some(days) = self
            .storage
            .schedule(account.id, &account.schedule_key(scope), &week)
            .await?
        {
            tracing::warn!(
                user_id = account.id,
                "using saved schedule after workspace failure"
            );
            return Ok(Loaded {
                days: Arc::new(days),
                session: None,
                stale: true,
            });
        }
        Err(failure)
    }

    /// Display a timetable or explain the failure unless Telegram has blocked delivery.
    pub async fn show_schedule_or_reply(
        &self,
        id: i64,
        account: &Account,
        view: &View,
    ) -> Result<()> {
        if let Err(error) = self.show(account, view, None, false).await {
            if telegram::delivery_blocked(&error) {
                return Err(error);
            }
            if !login_required(&error) {
                tracing::warn!(user_id = id, error = %error, "schedule failed");
            }
            self.send(id, failure(&error)).await?;
        }
        Ok(())
    }

    /// Update the selected date, week picker or subgroup for one saved message.
    ///
    /// Only a change to the user's own subgroup updates account preferences.
    /// The returned [CallbackOutcome] tells the caller whether to reload the week.
    pub async fn apply_schedule_callback(
        &self,
        account: &Account,
        view: &mut View,
        data: &str,
    ) -> Result<CallbackOutcome> {
        let today = self.now().date_naive();
        let teacher = !account.teacher_hash.is_empty();
        match data {
            "schedule:week:select" => {
                view.week_offset = 0;
                view.screen = Screen::Weeks;
                return Ok(CallbackOutcome::Show);
            }
            "schedule:week:page:-1" | "schedule:week:page:1" => {
                let delta = if data.ends_with(":-1") {
                    -WEEKS_PER_PAGE
                } else {
                    WEEKS_PER_PAGE
                };
                view.week_offset = (view.week_offset + delta).clamp(-520, 520);
                view.screen = Screen::Weeks;
                return Ok(CallbackOutcome::Show);
            }
            "schedule:back" => {}
            "schedule:today" | "schedule:week:today" => {
                view.week_offset = 0;
                view.date = today;
            }
            "schedule:refresh" => {
                view.screen = Screen::Schedule;
                return Ok(CallbackOutcome::Refresh);
            }
            "schedule:week:prev" | "schedule:week:next" | "schedule:prev" | "schedule:next" => {
                let (base, step) = if data.starts_with("schedule:week:") {
                    (view.week(), 7)
                } else {
                    (view.date, 1)
                };
                let date = shift(base, if data.ends_with(":prev") { -step } else { step })?;
                if !within_reach(date, today) {
                    return Ok(CallbackOutcome::Done);
                }
                view.date = date;
            }
            _ if let Some(choice) = data.strip_prefix("schedule:subgroup:") => {
                if teacher || (view.group.is_none() && account.group_id.is_none()) {
                    return Ok(CallbackOutcome::Done);
                }
                let personal = view
                    .group
                    .is_none()
                    .then_some(account.personal_subgroup.as_str());
                let Some(selection) = subgroup_choice(choice, &view.subgroup, personal) else {
                    return Ok(CallbackOutcome::Done);
                };
                (view.subgroup, view.show_all) = selection;
                if view.group.is_none() {
                    self.storage
                        .set_subgroup(account.id, &view.subgroup, view.show_all)
                        .await?;
                }
            }
            _ if data.starts_with("schedule:week:open:") => {
                let Some(millis) = data
                    .strip_prefix("schedule:week:open:")
                    .and_then(|s| s.parse::<i64>().ok())
                else {
                    return Ok(CallbackOutcome::Done);
                };
                let Some(at) = chrono::DateTime::from_timestamp_millis(millis) else {
                    return Ok(CallbackOutcome::Done);
                };
                let date = week_start(at.with_timezone(&self.config.timezone).date_naive());
                if !within_reach(date, today) {
                    return Ok(CallbackOutcome::Done);
                }
                view.date = date;
                view.week_offset = 0;
            }
            _ => return Ok(CallbackOutcome::Unhandled),
        }
        view.screen = Screen::Schedule;
        Ok(CallbackOutcome::Show)
    }

    /// Send a single plain-text reply, shortening it to Telegram's message limit.
    pub async fn send(&self, id: i64, text: &str) -> Result<Message> {
        Ok(self
            .bot
            .send_message(ChatId(id), render::fit_text(text, render::MESSAGE_LIMIT))
            .await?)
    }

    /// Load the requested week and send or edit its private schedule panel.
    pub async fn show(
        &self,
        account: &Account,
        view: &View,
        message: Option<MessageId>,
        refresh: bool,
    ) -> Result<()> {
        let loaded = self.load(account, view, refresh).await?;
        self.show_loaded(account, view, message, &loaded).await
    }

    /// Preserve cached references when the response is empty.
    pub(super) async fn persist_references(
        &self,
        id: i64,
        session: &Session,
        refs: &Arc<ReferenceData>,
    ) {
        if refs.is_empty()
            || session
                .saved_refs
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .ptr_eq(&Arc::downgrade(refs))
        {
            return;
        }
        match self.storage.save_references(id, refs).await {
            Ok(()) => {
                *session
                    .saved_refs
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Arc::downgrade(refs)
            }
            Err(error) => {
                tracing::warn!(user_id = id, error = %error, "could not persist reference cache")
            }
        }
    }

    /// Use live reference data when available and restore the saved copy for offline rendering.
    pub(crate) async fn load_references(
        &self,
        id: i64,
        session: Option<&Session>,
    ) -> Arc<ReferenceData> {
        match session {
            Some(session) => {
                let refs = session.references().await;
                self.persist_references(id, session, &refs).await;
                refs
            }
            None => self
                .storage
                .references(id)
                .await
                .ok()
                .flatten()
                .map(Arc::new)
                .unwrap_or_default(),
        }
    }

    /// Match a site date to the local calendar day selected by the user.
    pub(crate) fn selected_day<'a>(
        &self,
        loaded: &'a Loaded,
        date: NaiveDate,
    ) -> Option<&'a ScheduleDay> {
        loaded
            .days
            .iter()
            .find(|day| day_date(&day.date, self.config.timezone) == Some(date))
    }

    /// Build the private message and count the files attached to visible lessons.
    pub async fn render_schedule_content(
        &self,
        account: &Account,
        view: &View,
        loaded: &Loaded,
    ) -> Result<(String, usize)> {
        let now = self.now();
        let teacher = !account.teacher_hash.is_empty();
        let is_personal = view.scope(account) == ScheduleScope::Student;
        let mut file_count = 0;
        let text = match self.selected_day(loaded, view.date) {
            Some(day) if !non_school_day(day, view, teacher || is_personal) => {
                let subjects = visible_subjects(day, view, teacher || is_personal);
                let refs = self
                    .load_references(account.id, loaded.session.as_deref())
                    .await;
                let mut assets = Assets::default();
                if !teacher {
                    match lesson_file_ids(&subjects) {
                        Ok(ids) => {
                            file_count = ids.len();
                            if let Some(session) = &loaded.session {
                                for id in ids {
                                    if let Ok(doc) = session.client.document(id) {
                                        assets.documents.insert(id, doc);
                                    }
                                }
                            }
                        }
                        Err(error) => {
                            tracing::warn!(user_id = account.id, %error, "attachments unavailable")
                        }
                    }
                }
                render::schedule(day, view, &refs, &assets, teacher, is_personal, now)
            }
            _ => loaded.no_pairs(view.date, now.date_naive()),
        };
        let header = view.group.map(render::group_header).unwrap_or_default();
        Ok((loaded.with_header(header, text), file_count))
    }

    /// Inline results use group data and exclude private details.
    pub(crate) fn render_shared(
        &self,
        refs: &ReferenceData,
        view: &View,
        loaded: &Loaded,
    ) -> Result<String> {
        let group = view
            .group
            .ok_or_else(|| anyhow!("shared timetables need a group view"))?;
        let now = self.now();
        let text = match self.selected_day(loaded, view.date) {
            Some(day) if !non_school_day(day, view, false) => {
                render::shared_schedule(day, view, refs, now)
            }
            _ => loaded.no_pairs(view.date, now.date_naive()),
        };
        Ok(loaded.with_header(render::shared_header(group, view), text))
    }

    /// Render a previously loaded week without making another timetable request.
    pub async fn show_loaded(
        &self,
        account: &Account,
        view: &View,
        message: Option<MessageId>,
        loaded: &Loaded,
    ) -> Result<()> {
        let (text, file_count) = self.render_schedule_content(account, view, loaded).await?;
        let now = self.now();
        let keyboard = telegram::schedule_keyboard(
            &loaded.days,
            view,
            now.date_naive(),
            self.config.timezone,
            file_count,
            account,
        );
        self.present(account.id, message, &text, keyboard, view)
            .await
    }

    /// Save navigation state under the message ID Telegram actually returned.
    pub async fn present(
        &self,
        id: i64,
        message: Option<MessageId>,
        text: &str,
        keyboard: InlineKeyboardMarkup,
        view: &View,
    ) -> Result<()> {
        let message = self.panel(id, message, text, keyboard).await?;
        self.storage.save_view(id, message.0, view).await
    }

    /// Send a new panel or edit one in place. An unchanged edit is already successful.
    pub(crate) async fn panel(
        &self,
        id: i64,
        message: Option<MessageId>,
        text: &str,
        keyboard: InlineKeyboardMarkup,
    ) -> Result<MessageId> {
        let text = render::fit_text(text, render::MESSAGE_LIMIT);
        let message = if let Some(message) = message {
            match self
                .bot
                .edit_message_text(ChatId(id), message, text)
                .reply_markup(keyboard)
                .await
            {
                Ok(_) => (),
                Err(teloxide::RequestError::Api(teloxide::ApiError::MessageNotModified)) => (),
                Err(e) => return Err(e.into()),
            }
            message
        } else {
            self.bot
                .send_message(ChatId(id), text)
                .reply_markup(keyboard)
                .await?
                .id
        };
        Ok(message)
    }
}
