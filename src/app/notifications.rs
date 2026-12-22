//! Morning delivery, retry throttling and periodic cache maintenance.

use super::*;

impl App {
    /// Attempt delivery for the given date without waiting for the scheduled time.
    pub async fn notify_one(&self, id: i64, today: NaiveDate) -> Result<()> {
        self.deliver_notification(id, today, false).await
    }

    /// Recheck eligibility under the user lock before loading the timetable.
    ///
    /// Leave unpublished days pending. A published day with no visible lessons
    /// counts as processed even though no message is sent.
    async fn deliver_notification(&self, id: i64, today: NaiveDate, scheduled: bool) -> Result<()> {
        let _guard = self.lock_user(id).await;
        // The recipient list may have changed while waiting for the user lock.
        let Some(account) = self
            .storage
            .pending_notification(id, &today.to_string())
            .await?
        else {
            return Ok(());
        };
        if scheduled {
            let now = self.now();
            if now.date_naive() != today
                || !notification_due(
                    now.time(),
                    account.notification_time(self.config.notify_time),
                )
            {
                return Ok(());
            }
        }
        let account = &account;
        let view = View::own(account, today);
        let loaded = match self.load(account, &view, false).await {
            Ok(loaded) => loaded,
            // Subsequent runs exclude accounts without a session.
            Err(error) if login_required(&error) => {
                self.send(id, crate::messages::LOGIN_AGAIN).await?;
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
        let is_personal = view.scope(account) == ScheduleScope::Student;
        if !non_school_day(day, &view, !account.teacher_hash.is_empty() || is_personal) {
            self.show_loaded(account, &view, None, &loaded).await?;
        }
        self.storage.mark_notified(id, &today.to_string()).await
    }

    /// Allow an active notification batch to finish during shutdown.
    pub(super) async fn background(self: Arc<Self>, stop: CancellationToken) {
        let mut ticker = tokio::time::interval(Duration::from_secs(30));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut attempts = HashMap::<i64, Instant>::new();
        let mut last_cleanup = Instant::now();
        loop {
            tokio::select! { _ = stop.cancelled() => break, _ = ticker.tick() => () }
            let now = self.now();
            attempts.retain(|_, t| t.elapsed() < Duration::from_secs(300));
            match self
                .storage
                .due_notification_ids(
                    &now.date_naive().to_string(),
                    now.time(),
                    self.config.notify_time,
                )
                .await
            {
                Ok(ids) => {
                    let due = ids.into_iter().filter(|id| {
                        if let std::collections::hash_map::Entry::Vacant(entry) =
                            attempts.entry(*id)
                        {
                            entry.insert(Instant::now());
                            true
                        } else {
                            false
                        }
                    });
                    let task = stream::iter(due).for_each_concurrent(4, |id| {
                        let app = &self;
                        async move {
                            if let Err(e) =
                                app.deliver_notification(id, now.date_naive(), true).await
                            {
                                tracing::warn!(user_id = id, error = %e, "notification failed");
                            }
                        }
                    });
                    tokio::select! { _ = self.cancel.cancelled() => break, _ = task => () }
                }
                Err(e) => tracing::error!(error = %e, "could not read notification recipients"),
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

/// Check the inclusive catch-up window on the current local day.
pub fn notification_due(now: chrono::NaiveTime, target: chrono::NaiveTime) -> bool {
    let delta = now.signed_duration_since(target).num_seconds();
    (0..=crate::storage::NOTIFICATION_WINDOW_SECONDS).contains(&delta)
}
