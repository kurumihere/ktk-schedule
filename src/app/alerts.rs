//! Compare published lessons for today and tomorrow independently of morning delivery.

use super::*;
use crate::storage::Snapshot;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

/// Build a stable list per teaching slot. Sorting hides changes in site response order.
fn lessons(
    day: &ScheduleDay,
    account: &Account,
    view: &View,
    refs: &ReferenceData,
) -> BTreeMap<i64, Vec<String>> {
    let teacher = !account.teacher_hash.is_empty();
    let times = refs
        .presets
        .get(&day.call_preset)
        .map(render::timings)
        .unwrap_or_default();
    let mut result = BTreeMap::<i64, Vec<String>>::new();
    for lesson in visible_subjects(
        day,
        view,
        teacher || view.scope(account) == ScheduleScope::Student,
    ) {
        if !PAIR_NUMBERS.contains(&lesson.pair) {
            continue;
        }
        let mut parts = Vec::new();
        if let Some((start, end)) = times.get(&lesson.pair) {
            parts.push(format!(
                "{:02}:{:02} - {:02}:{:02}",
                start / 60,
                start % 60,
                end / 60,
                end % 60
            ));
        }
        let mut name = lesson.discipline.clone();
        if view.show_all
            && let Some(sub) = personal_subgroup(&lesson.subgroup)
        {
            name.push_str(if sub == "left" { " [1]" } else { " [2]" });
        }
        parts.push(name);
        let who = if teacher {
            &lesson.group
        } else {
            &lesson.teacher
        };
        if !who.is_empty() {
            parts.push(who.clone());
        }
        if lesson.extended_data.remote {
            parts.push("Online".into());
        } else if let Some(room) = refs.halls.get(&lesson.lecture_hall) {
            parts.push(room.display(true));
        } else if lesson.lecture_hall > 0 {
            parts.push(lesson.lecture_hall.to_string());
        }
        result
            .entry(lesson.pair)
            .or_default()
            .push(parts.join(" | "));
    }
    for entries in result.values_mut() {
        entries.sort_unstable();
    }
    result
}

/// Compare dates observed in both snapshots, including removed and added slots.
fn changes(old: &Snapshot, new: &Snapshot) -> Option<String> {
    let mut text = String::new();
    for (date, current) in new {
        let Some(previous) = old.get(date) else {
            continue;
        };
        let pairs: BTreeSet<_> = previous.keys().chain(current.keys()).copied().collect();
        for pair in pairs {
            let before = previous.get(&pair);
            let after = current.get(&pair);
            if before == after {
                continue;
            }
            if text.is_empty() {
                text.push_str("Изменения в расписании");
            }
            write!(text, "\n\n{} | {pair} пара", date.format("%d.%m.%Y")).unwrap();
            for (label, items) in [("Было", before), ("Стало", after)] {
                let value = items
                    .map(|v| v.join(" / "))
                    .unwrap_or_else(|| "Нет занятия".into());
                write!(text, "\n{label}: {value}").unwrap();
            }
        }
    }
    (!text.is_empty()).then_some(text)
}

impl App {
    /// Refresh the subscription baseline and deliver any differences.
    ///
    /// Sunday can require two weekly requests. Missing dates retain their previous
    /// lessons, while an explicitly empty date can remove the last lesson.
    /// If delivery fails, the previous snapshot remains available for retry.
    pub async fn check_changes(&self, id: i64, today: NaiveDate) -> Result<()> {
        let _guard = self.lock_user(id).await;
        let Some(old) = self.storage.alert_snapshot(id).await? else {
            return Ok(());
        };
        let Some(account) = self.storage.account(id).await? else {
            return Ok(());
        };
        let session = self.session(&account).await?;
        let view = View::own(&account, today);
        let scope = view.scope(&account);
        let tomorrow = shift(today, 1)?;
        let mut new = old.clone();
        new.retain(|date, _| *date == today || *date == tomorrow);
        let weeks = BTreeSet::from([week_start(today), week_start(tomorrow)]);
        for start in weeks {
            let Some(permit) = self.circuit.acquire() else {
                return Ok(());
            };
            let result = tokio::time::timeout(
                Duration::from_secs(20),
                session.client.timetable(scope, Week::new(start)),
            )
            .await
            .map_err(anyhow::Error::from)
            .and_then(|r| r);
            permit.finish(result.is_ok() || result.as_ref().is_err_and(workspace::unauthorized));
            let days = match result {
                Err(error) if workspace::unauthorized(&error) => {
                    if !self
                        .session_survives_denial(&account, &session, scope)
                        .await?
                    {
                        self.send(id, crate::messages::LOGIN_AGAIN).await?;
                    }
                    return Ok(());
                }
                other => other?,
            };
            self.persist_cookies(id, &session).await;
            let refs = session.references().await;
            let mut changed = false;
            for day in &days {
                let Some(date) = day_date(&day.date, self.config.timezone) else {
                    continue;
                };
                if (date != today && date != tomorrow) || week_start(date) != start {
                    continue;
                }
                let current = lessons(day, &account, &view, &refs);
                // Ignore empty days until we have seen lessons for that date.
                // Missing dates keep their previous snapshot.
                if current.is_empty() && !old.contains_key(&date) {
                    continue;
                }
                changed |= old.get(&date).is_some_and(|saved| *saved != current);
                new.insert(date, current);
            }
            if changed {
                self.schedules
                    .invalidate(&(id, session.generation, scope, start))
                    .await;
                self.persist_week(
                    &account,
                    scope,
                    &start.to_string(),
                    &mut CachedWeek::new(days),
                )
                .await;
                self.persist_references(id, &session, &refs).await;
            }
        }
        if new == old {
            return Ok(());
        }
        if let Some(message) = changes(&old, &new) {
            // Commit the snapshot only after Telegram accepts the entire report.
            for part in render::message_parts(&message) {
                self.bot.send_message(ChatId(id), part).await?;
            }
        }
        self.storage.save_alert_snapshot(id, &new).await
    }

    /// Poll due subscriptions with at most two concurrent account checks.
    pub(super) async fn watch_changes(self: Arc<Self>, stop: CancellationToken) {
        let mut ticker = tokio::time::interval(Duration::from_secs(30));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! { _ = stop.cancelled() => break, _ = ticker.tick() => () }
            let ids = match self.storage.due_alerts().await {
                Ok(ids) => ids,
                Err(error) => {
                    tracing::warn!(%error, "could not read schedule alert subscriptions");
                    continue;
                }
            };
            let app = &self;
            let batch = stream::iter(ids).for_each_concurrent(2, |id| async move {
                if let Err(error) = app.check_changes(id, app.now().date_naive()).await {
                    tracing::warn!(user_id = id, %error, "schedule change check failed");
                }
            });
            tokio::select! { _ = stop.cancelled() => break, _ = batch => () }
        }
    }
}
