use super::*;

impl App {
    /// Persist the site session without storing the password.
    pub async fn sign_in(&self, id: i64, login: &str, password: &str) -> Result<Account> {
        let client = tokio::time::timeout(
            Duration::from_secs(45),
            Workspace::login(&self.site, login, password),
        )
        .await??;
        let group_id = if client.group > 0 {
            client.group
        } else {
            self.config.default_group
        };
        let mut this_week = None;
        let subgroup = match personal_subgroup(&client.subgroup) {
            Some(subgroup) => subgroup,
            None if !client.teacher.is_empty() => &self.config.default_subgroup,
            None => {
                let (detected, week) = self.detect_subgroup(&client, group_id).await;
                this_week = week;
                detected.unwrap_or(&self.config.default_subgroup)
            }
        }
        .to_owned();
        let account = Account {
            id,
            group_id,
            personal_subgroup: subgroup.clone(),
            subgroup,
            show_all: false,
            teacher_hash: client.teacher.clone(),
            notify: false,
            notify_minute: None,
        };
        let record = client.session_record().await;
        let previous = self.current_session_record(id).await;
        // The site may reuse the previous session ID.
        if let Err(error) = self.storage.save_account(&account, &record).await {
            if previous.is_ok_and(|old| old.is_none_or(|old| old.session_id != record.session_id)) {
                self.revoke(id, &record).await;
            }
            return Err(error);
        }
        self.sessions.invalidate(&id).await;
        self.invalidate_user_caches(id).await?;
        if let Ok(Some(old)) = previous
            && old.session_id != record.session_id
        {
            self.revoke(id, &old).await;
        }
        let session = Arc::new(Session::new(client, record.cookie));
        if let Some((week, days)) = this_week
            && account.teacher_hash.is_empty()
            && days.iter().any(|d| !d.subjects.is_empty())
        {
            if let Err(error) = self
                .storage
                .save_schedule(id, "personal", &week.start.to_string(), &days)
                .await
            {
                tracing::warn!(user_id = id, error = %error, "could not persist schedule cache");
            }
            self.schedules
                .insert(
                    (id, session.generation, "personal".into(), week.start),
                    Arc::new(days),
                )
                .await;
        }
        self.sessions.insert(id, session).await;
        Ok(account)
    }

    /// Infer a missing subgroup from personal lessons this week or next.
    async fn detect_subgroup(
        &self,
        client: &Workspace,
        group: i64,
    ) -> (Option<&'static str>, Option<(Week, Vec<ScheduleDay>)>) {
        let today = self.now().date_naive();
        let mut this_week = None;
        let detect = async {
            for offset in [0, 7] {
                let week = shift(today, offset).map(Week::new);
                let Ok(week) = week else { break };
                let result = if offset == 0 {
                    client.schedule(group, week, "personal").await
                } else {
                    client.timetable(group, week, "personal").await
                };
                let Ok(days) = result else { break };
                let detected = infer_subgroup(&days);
                if offset == 0 {
                    this_week = Some((week, days));
                }
                if detected.is_some() {
                    return detected;
                }
            }
            None
        };
        let detected = tokio::time::timeout(Duration::from_secs(20), detect)
            .await
            .ok()
            .flatten();
        (detected, this_week)
    }

    async fn invalidate_user_caches(&self, id: i64) -> Result<()> {
        self.pending_logout.invalidate(&id).await;
        self.pending_groups.invalidate(&id).await;
        self.schedules
            .invalidate_entries_if(move |(user, _, _, _), _| *user == id)
            .map_err(|e| anyhow!("{e}"))?;
        Ok(())
    }

    async fn current_session_record(&self, id: i64) -> Result<Option<SessionRecord>> {
        match self.sessions.get(&id).await {
            Some(session) => Ok(Some(session.client.session_record().await)),
            None => self.storage.session(id).await.inspect_err(|error| {
                tracing::warn!(user_id = id, %error, "could not read previous session");
            }),
        }
    }

    async fn revoke(&self, id: i64, record: &SessionRecord) {
        if record.session_id.is_empty() {
            return;
        }
        let revoke = async {
            Workspace::from_session(&self.site, record)?
                .revoke_session()
                .await
        };
        match tokio::time::timeout(Duration::from_secs(15), revoke).await {
            Ok(Ok(())) => (),
            Ok(Err(error)) => {
                tracing::warn!(user_id = id, error = %error, "could not end the site session")
            }
            Err(_) => tracing::warn!(user_id = id, "ending the site session timed out"),
        }
    }

    /// Restore cached sessions without a new login.
    pub async fn session(&self, account: &Account) -> Result<Arc<Session>> {
        self.sessions
            .try_get_with(account.id, async {
                let record = match self.storage.session(account.id).await {
                    Ok(Some(record)) => record,
                    Ok(None) => return Err(LoginRequired.into()),
                    Err(error) => {
                        tracing::warn!(user_id = account.id, error = %error, "saved session is unreadable");
                        return Err(LoginRequired.into());
                    }
                };
                let client = Workspace::from_session(&self.site, &record).map_err(|error| {
                    tracing::warn!(user_id = account.id, error = %error, "saved session is unusable");
                    LoginRequired
                })?;
                let mut session = Session::new(client, record.cookie);
                if let Ok(Some(refs)) = self.storage.references(account.id).await {
                    session.client.seed_references(refs).await;
                    session.saved_refs = std::sync::Mutex::new(Arc::downgrade(&session.references().await));
                }
                Ok::<_, anyhow::Error>(Arc::new(session))
            })
            .await
            .map_err(unshare)
    }

    pub(super) async fn forget_session(&self, id: i64) {
        tracing::info!(
            user_id = id,
            "site session ended; the user has to sign in again"
        );
        self.sessions.invalidate(&id).await;
        if let Err(error) = self.storage.delete_session(id).await {
            tracing::warn!(user_id = id, error = %error, "could not delete the ended session");
        }
    }

    /// Access to a group can be denied while the personal session remains valid.
    pub(super) async fn session_alive(&self, account: &Account, session: &Session) -> bool {
        let week = Week::new(self.now().date_naive());
        let scope = if account.teacher_hash.is_empty() {
            "personal".to_owned()
        } else {
            format!("teacher:{}", account.teacher_hash)
        };
        let check = session.client.timetable(account.group_id, week, &scope);
        !matches!(
            tokio::time::timeout(Duration::from_secs(20), check).await,
            Ok(Err(error)) if workspace::unauthorized(&error)
        )
    }

    pub(super) async fn persist_cookies(&self, id: i64, session: &Session) {
        let current = session.client.cookie_header();
        if *session
            .saved_cookies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            == current
        {
            return;
        }
        let record = session.client.session_record().await;
        match self.storage.save_session(id, &record).await {
            Ok(()) => {
                *session
                    .saved_cookies
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = current;
            }
            Err(error) => {
                tracing::warn!(user_id = id, error = %error, "could not persist rotated cookies")
            }
        }
    }

    // The caller holds the user lock.
    pub async fn sign_out(&self, id: i64) -> Result<()> {
        let previous = self.current_session_record(id).await;
        self.storage.delete_account(id).await?;
        self.sessions.invalidate(&id).await;
        self.invalidate_user_caches(id).await?;
        if let Ok(Some(record)) = previous {
            self.revoke(id, &record).await;
        }
        Ok(())
    }
}
