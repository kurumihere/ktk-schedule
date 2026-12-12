use super::*;

impl App {
    pub async fn load(&self, account: &Account, view: &View, refresh: bool) -> Result<Loaded> {
        let scope = view.scope(account);
        let session = self.session(account).await?;
        let key = (account.id, session.generation, scope.clone(), view.week());
        if refresh {
            self.schedules.invalidate(&key).await;
        }
        if let Some(days) = self.schedules.get(&key).await {
            return Ok(Loaded {
                days,
                session: Some(session),
                stale: false,
            });
        }
        let week = view.week().to_string();
        let client = &session.client;
        let result = self
            .schedules
            .try_get_with(key.clone(), async {
                let group = view.group.unwrap_or(account.group_id);
                let requested = Week::new(view.week(), self.config.timezone)?;
                let permit = self
                    .circuit
                    .acquire()
                    .ok_or_else(|| anyhow!("workspace is temporarily unavailable"))?;
                let result = tokio::time::timeout(
                    Duration::from_secs(45),
                    client.schedule(group, requested, &scope),
                )
                .await
                .map_err(anyhow::Error::from)
                .and_then(|r| r);
                // A refused session is the user's matter, not a sign of an unhealthy site.
                permit
                    .finish(result.is_ok() || result.as_ref().is_err_and(workspace::unauthorized));
                let days = result?;
                if !days.is_empty()
                    && let Err(error) = self
                        .storage
                        .save_schedule(account.id, &scope, &week, &days)
                        .await
                {
                    tracing::warn!(user_id = account.id, error = %error, "could not persist schedule cache");
                }
                Ok::<_, anyhow::Error>(Arc::new(days))
            })
            .await;
        let failure = match result {
            Ok(days) => {
                // Empty timetables can be published moments later; don't freeze them for five minutes.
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
                let personal = scope == "personal" || scope.starts_with("teacher:");
                if personal || !self.session_alive(account, &session).await {
                    self.forget_session(account.id).await;
                    return Err(LoginRequired.into());
                }
                unshare(error)
            }
            Err(error) => unshare(error),
        };
        if let Some(days) = self.storage.schedule(account.id, &scope, &week).await? {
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
                self.pending_groups.invalidate(&account.id).await;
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
            | "schedule:subgroup:set:left"
            | "schedule:subgroup:set:right"
            | "schedule:subgroup:set:all" => {
                if teacher {
                    return Ok(CallbackOutcome::Done);
                }
                view.show_all = data.ends_with(":all");
                if !view.show_all {
                    view.subgroup = if data.ends_with(":right") {
                        "right"
                    } else {
                        "left"
                    }
                    .into();
                }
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
        self.show_loaded(account, view, message, &loaded, refresh, "")
            .await
    }

    /// Reference data survives restarts and outages, but only real and changed data is
    /// worth a write: an empty result must never replace a good cache.
    async fn persist_references(&self, id: i64, session: &Session, refs: &Arc<ReferenceData>) {
        if refs.is_empty()
            || session
                .saved_refs
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
                .is_some_and(|saved| Arc::ptr_eq(saved, refs))
        {
            return;
        }
        match self.storage.save_references(id, refs).await {
            Ok(()) => {
                *session
                    .saved_refs
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(refs.clone())
            }
            Err(error) => {
                tracing::warn!(user_id = id, error = %error, "could not persist reference cache")
            }
        }
    }

    async fn load_references(&self, id: i64, session: Option<&Session>) -> Arc<ReferenceData> {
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
        refresh: bool,
        prefix: &str,
    ) -> Result<(String, usize)> {
        let now = self.now();
        let teacher = !account.teacher_hash.is_empty();
        let is_personal = view.scope(account) == "personal";
        let mut file_count = 0;
        let text = match self.selected_day(loaded, view.date) {
            Some(day) if !non_school_day_scoped(day, view, teacher, is_personal) => {
                let subjects = visible_subjects_scoped(day, view, teacher, is_personal);
                let (refs, assets) = if let Some(session) = loaded.session.as_ref() {
                    let (refs, assets) = tokio::join!(
                        session.references(),
                        session.assets(&subjects, teacher, refresh)
                    );
                    // Attachments are extras: the timetable itself must still be shown.
                    let assets = assets.unwrap_or_else(|error| {
                        tracing::warn!(user_id = account.id, error = %error, "attachments unavailable");
                        Assets::default()
                    });
                    self.persist_references(account.id, session, &refs).await;
                    (refs, assets)
                } else {
                    (
                        self.load_references(account.id, None).await,
                        Assets::default(),
                    )
                };
                if !teacher {
                    // Exactly the files the download button delivers: unique IDs.
                    file_count =
                        subjects
                            .iter()
                            .flat_map(|s| s.extra_data.homework.files.iter().copied())
                            .chain(subjects.iter().filter_map(|s| {
                                assets.submissions.get(&s.extra_data.sheet).copied()
                            }))
                            .filter(|id| *id > 0)
                            .collect::<HashSet<_>>()
                            .len();
                }
                render::schedule(day, view, &refs, &assets, teacher, is_personal, now)
            }
            _ if loaded.days.is_empty() && view.date.weekday() != chrono::Weekday::Sun => {
                tr!(NO_PAIRS_THIS_WEEK).into()
            }
            _ => render::no_pairs(view.date, now.date_naive() == view.date),
        };
        let mut text = format!("{prefix}{text}");
        if let Some(group) = view.group {
            text = format!("{}{text}", render::group_header(group));
        }
        if loaded.stale {
            text = format!("{}\n\n{text}", tr!(STALE_SCHEDULE));
        }
        Ok((text, file_count))
    }

    /// The timetable of `view.group` for a shared chat (inline mode). Callers pass a group
    /// view, so the data comes from the `group:` scope; the text carries no marks and no own files.
    pub async fn render_shared(
        &self,
        account: &Account,
        view: &View,
        loaded: &Loaded,
    ) -> Result<String> {
        let group = view
            .group
            .ok_or_else(|| anyhow!("shared timetables need a group view"))?;
        let now = self.now();
        let text = match self.selected_day(loaded, view.date) {
            Some(day) if !non_school_day_scoped(day, view, false, false) => {
                let refs = self
                    .load_references(account.id, loaded.session.as_deref())
                    .await;
                render::shared_schedule(day, view, &refs, now)
            }
            _ if loaded.days.is_empty() && view.date.weekday() != chrono::Weekday::Sun => {
                tr!(NO_PAIRS_THIS_WEEK).into()
            }
            _ => render::no_pairs(view.date, now.date_naive() == view.date),
        };
        let mut text = format!("{}{text}", render::shared_header(group, view));
        if loaded.stale {
            text = format!("{}\n\n{text}", tr!(STALE_SCHEDULE));
        }
        Ok(text)
    }

    pub async fn show_loaded(
        &self,
        account: &Account,
        view: &View,
        message: Option<MessageId>,
        loaded: &Loaded,
        refresh: bool,
        prefix: &str,
    ) -> Result<()> {
        let (text, file_count) = self
            .render_schedule_content(account, view, loaded, refresh, prefix)
            .await?;
        let now = self.now();
        let teacher = !account.teacher_hash.is_empty();
        let keyboard = telegram::schedule_keyboard(
            &loaded.days,
            view,
            now.date_naive(),
            self.config.timezone,
            file_count,
            teacher,
            view.scope(account) == "personal",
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
