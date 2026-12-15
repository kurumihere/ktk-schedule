use super::*;

impl App {
    pub async fn notify_one(&self, id: i64, today: NaiveDate) -> Result<()> {
        let _guard = self.lock_user(id).await;
        // The recipient list may have changed while waiting for the user lock.
        let Some(account) = self
            .storage
            .pending_notification(id, &today.to_string())
            .await?
        else {
            return Ok(());
        };
        let language = self.storage.notification_language(id).await?;
        language.scope(self.notify_localized(&account, today)).await
    }

    async fn notify_localized(&self, account: &Account, today: NaiveDate) -> Result<()> {
        let id = account.id;
        let view = View::own(account, today);
        let loaded = match self.load(account, &view, false).await {
            Ok(loaded) => loaded,
            // Subsequent runs exclude accounts without a session.
            Err(error) if login_required(&error) => {
                self.send(id, tr!(LOGIN_AGAIN)).await?;
                return self.storage.mark_notified(id, &today.to_string()).await;
            }
            Err(error) => return Err(error),
        };
        // A missing or empty day may still be awaiting publication.
        let Some(day) = self.selected_day(&loaded, today) else {
            return Ok(());
        };
        if day.subjects.is_empty() {
            return Ok(());
        }
        let is_personal = view.scope(account) == "personal";
        if !non_school_day_scoped(day, &view, !account.teacher_hash.is_empty(), is_personal) {
            self.show_loaded(account, &view, None, &loaded).await?;
        }
        self.storage.mark_notified(id, &today.to_string()).await
    }

    /// Allow an active notification batch to finish during shutdown.
    pub(super) async fn background(self: Arc<Self>, stop: CancellationToken) {
        let mut ticker = tokio::time::interval(Duration::from_secs(30));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last_attempt = None::<Instant>;
        let mut last_cleanup = Instant::now();
        loop {
            tokio::select! { _ = stop.cancelled() => break, _ = ticker.tick() => () }
            let now = self.now();
            if notification_due(now.time(), self.config.notify_time)
                && last_attempt.is_none_or(|t| t.elapsed() >= Duration::from_secs(300))
            {
                last_attempt = Some(Instant::now());
                match self
                    .storage
                    .notification_ids(&now.date_naive().to_string())
                    .await
                {
                    Ok(ids) => {
                        let task = stream::iter(ids).for_each_concurrent(4, |id| {
                            let app = &self;
                            async move {
                                if let Err(e) = app.notify_one(id, now.date_naive()).await {
                                    tracing::warn!(user_id = id, error = %e, "notification failed");
                                }
                            }
                        });
                        tokio::select! { _ = self.cancel.cancelled() => break, _ = task => () }
                    }
                    Err(e) => tracing::error!(error = %e, "could not read notification recipients"),
                }
            }
            if last_cleanup.elapsed() >= Duration::from_secs(300) {
                self.user_locks
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .retain(|_, lock| lock.strong_count() > 0);
                self.limits
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .retain(|_, r| {
                        r.times
                            .back()
                            .is_some_and(|t| t.elapsed() < Duration::from_secs(360))
                    });
                if let Err(e) = self.storage.prune().await {
                    tracing::warn!(error = %e, "cache cleanup failed");
                }
                last_cleanup = Instant::now();
            }
        }
    }
}

pub fn notification_due(now: chrono::NaiveTime, target: chrono::NaiveTime) -> bool {
    let delta = now.signed_duration_since(target).num_seconds();
    (0..=30 * 60).contains(&delta)
}
