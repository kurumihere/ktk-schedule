use super::*;

impl App {
    pub(super) async fn persist_week(
        &self,
        account: &Account,
        scope: ScheduleScope,
        week: &str,
        cached: &mut CachedWeek,
    ) {
        if cached.dirty {
            let key = account.schedule_key(scope);
            let previous = match self.storage.schedule(account.id, &key, week).await {
                Ok(days) => days.unwrap_or_default(),
                Err(error) => {
                    tracing::warn!(user_id = account.id, %error, "could not read saved schedule");
                    return;
                }
            };
            let snapshot = cached.offline_snapshot(previous);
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
    }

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

    pub async fn load(&self, account: &Account, view: &View, refresh: bool) -> Result<Loaded> {
        self.load_schedule(account, view, refresh, false).await
    }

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
                        && visible(subject, view, false, scope == ScheduleScope::Student)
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

    pub async fn apply_schedule_callback(
        &self,
        account: &Account,
        view: &mut View,
        data: &str,
        refresh: &mut bool,
        week_page_step: i32,
    ) -> Result<CallbackOutcome> {
        let today = self.now().date_naive();
        let teacher = !account.teacher_hash.is_empty();
        match data {
            "schedule:week:select" => {
                view.week_offset = 0;
                view.screen = Screen::Weeks;
            }
            "schedule:week:page:-1" | "schedule:week:page:1" => {
                let delta = if data.ends_with(":-1") {
                    -week_page_step
                } else {
                    week_page_step
                };
                view.week_offset = (view.week_offset + delta).clamp(-520, 520);
                view.screen = Screen::Weeks;
            }
            "schedule:back" => {
                view.screen = Screen::Schedule;
            }
            "schedule:today" | "schedule:week:today" => {
                view.week_offset = 0;
                view.select_date(today);
                view.screen = Screen::Schedule;
            }
            "schedule:refresh" => {
                *refresh = true;
                view.screen = Screen::Schedule;
            }
            "schedule:week:prev" | "schedule:week:next" => {
                let delta = if data.ends_with(":prev") { -7 } else { 7 };
                let date = shift(view.week(), delta)?;
                if !within_reach(date, today) {
                    return Ok(CallbackOutcome::Done);
                }
                view.select_date(date);
                view.screen = Screen::Schedule;
            }
            "schedule:prev" | "schedule:next" => {
                let delta = if data.ends_with(":prev") { -1 } else { 1 };
                let date = shift(view.date, delta)?;
                if !within_reach(date, today) {
                    return Ok(CallbackOutcome::Done);
                }
                view.select_date(date);
                view.screen = Screen::Schedule;
            }
            "schedule:subgroup:left"
            | "schedule:subgroup:right"
            | "schedule:subgroup:all"
            | "schedule:subgroup:personal" => {
                if teacher || (view.group.is_none() && account.group_id.is_none()) {
                    return Ok(CallbackOutcome::Done);
                }
                match data {
                    "schedule:subgroup:left" => view.subgroup = "left".into(),
                    "schedule:subgroup:right" => view.subgroup = "right".into(),
                    "schedule:subgroup:personal" => {
                        if view.group.is_some() {
                            return Ok(CallbackOutcome::Done);
                        }
                        view.subgroup.clone_from(&account.personal_subgroup);
                    }
                    _ => (),
                }
                view.show_all = data.ends_with(":all");
                if view.group.is_none() {
                    self.storage
                        .set_subgroup(account.id, &view.subgroup, view.show_all)
                        .await?;
                }
                view.screen = Screen::Schedule;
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
                view.select_date(date);
                view.week_offset = 0;
                view.screen = Screen::Schedule;
            }
            _ => return Ok(CallbackOutcome::Unhandled),
        }
        Ok(CallbackOutcome::Show)
    }

    pub async fn send(&self, id: i64, text: &str) -> Result<Message> {
        Ok(self
            .bot
            .send_message(ChatId(id), render::fit_text(text, 4096))
            .await?)
    }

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

    pub(super) fn selected_day<'a>(
        &self,
        loaded: &'a Loaded,
        date: NaiveDate,
    ) -> Option<&'a ScheduleDay> {
        loaded
            .days
            .iter()
            .find(|day| day_date(&day.date, self.config.timezone) == Some(date))
    }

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
        let mut text = match self.selected_day(loaded, view.date) {
            Some(day) if !non_school_day_scoped(day, view, teacher, is_personal) => {
                let subjects = visible_subjects_scoped(day, view, teacher, is_personal);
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
            _ if loaded.days.is_empty() && view.date.weekday() != chrono::Weekday::Sun => {
                crate::messages::NO_PAIRS_THIS_WEEK.into()
            }
            _ => render::no_pairs(view.date, now.date_naive() == view.date),
        };
        if let Some(group) = view.group {
            text = format!("{}{text}", render::group_header(group));
        }
        if loaded.stale {
            text = format!("{}\n\n{text}", crate::messages::STALE_SCHEDULE);
        }
        Ok((text, file_count))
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
            Some(day) if !non_school_day_scoped(day, view, false, false) => {
                render::shared_schedule(day, view, refs, now)
            }
            _ if loaded.days.is_empty() && view.date.weekday() != chrono::Weekday::Sun => {
                crate::messages::NO_PAIRS_THIS_WEEK.into()
            }
            _ => render::no_pairs(view.date, now.date_naive() == view.date),
        };
        let mut text = format!("{}{text}", render::shared_header(group, view));
        if loaded.stale {
            text = format!("{}\n\n{text}", crate::messages::STALE_SCHEDULE);
        }
        Ok(text)
    }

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

    pub(crate) async fn panel(
        &self,
        id: i64,
        message: Option<MessageId>,
        text: &str,
        keyboard: InlineKeyboardMarkup,
    ) -> Result<MessageId> {
        let text = render::fit_text(text, 4096);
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
