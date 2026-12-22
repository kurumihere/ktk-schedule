//! SQLite account settings, encrypted sessions and offline timetable data.

mod alerts;
pub(crate) use alerts::Snapshot;

use crate::{
    credentials::Cipher,
    model::{ReferenceData, ScheduleDay, ScheduleScope, SessionRecord, View},
};
use anyhow::{Result, ensure};
use chrono::{NaiveTime, Timelike};
use futures::TryStreamExt;
use serde::{Serialize, de::DeserializeOwned};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use std::{path::Path, time::Duration};

/// Account settings are stored separately from site sessions.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Account {
    #[sqlx(rename = "user_id")]
    pub id: i64,
    pub group_id: Option<i64>,
    pub personal_subgroup: String,
    pub subgroup: String,
    pub show_all: bool,
    pub teacher_hash: String,
    pub notify: bool,
    pub notify_minute: Option<i64>,
}

/// Settings and subscription state read together for the home panel.
#[derive(sqlx::FromRow)]
pub(crate) struct MenuAccount {
    #[sqlx(flatten)]
    pub account: Account,
    pub signed_in: bool,
    pub alerts: bool,
}

impl Account {
    /// These keys also bind encrypted weeks to their original scope.
    pub fn schedule_key(&self, scope: ScheduleScope) -> String {
        match scope {
            ScheduleScope::Student => "personal".into(),
            ScheduleScope::Teacher => format!("teacher:{}", self.teacher_hash),
            ScheduleScope::Group(id) => format!("group:{id}"),
        }
    }

    /// Resolve the stored minute of the day, falling back to the configured default.
    pub fn notification_time(&self, default: NaiveTime) -> NaiveTime {
        self.notify_minute
            .and_then(|m| NaiveTime::from_num_seconds_from_midnight_opt((m * 60) as u32, 0))
            .unwrap_or(default)
    }
}

pub(crate) const NOTIFICATION_WINDOW_SECONDS: i64 = 30 * 60;
const MAX_TELEGRAM_ID: i64 = (1 << 52) - 1;

/// A single SQLite connection and the cipher used for account-bound payloads.
pub struct Storage {
    pool: SqlitePool,
    cipher: Cipher,
}

impl Storage {
    /// Create the database if needed and migrate its schema in a transaction.
    ///
    /// Older schemas that stored credentials also require a vacuum after commit.
    pub async fn open(path: &str, cipher: Cipher) -> Result<Self> {
        if path != ":memory:"
            && let Some(parent) = Path::new(path)
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
        {
            tokio::fs::create_dir_all(parent).await?;
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true)
            .pragma("secure_delete", "ON")
            .journal_mode(SqliteJournalMode::Wal)
            // Acknowledge account and delivery changes only after syncing the WAL.
            .synchronous(SqliteSynchronous::Full)
            .busy_timeout(Duration::from_secs(5));
        // A single connection avoids contention between SQLite writers.
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;
        let store = Self { pool, cipher };
        let mut tx = store.pool.begin().await?;
        let had_passwords = store.migrate(&mut tx).await?;
        tx.commit().await?;
        if had_passwords {
            // Reclaim pages containing credentials removed by migration 0005.
            sqlx::query("VACUUM").execute(&store.pool).await?;
        }
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .execute(&store.pool)
            .await?;
        Ok(store)
    }

    /// Install the current schema or finish the original upgrade path.
    ///
    /// Version 12 represents the schema produced by versions 1 through 11.
    /// Keep their checksums on existing databases and record version 12 without
    /// replaying its CREATE statements. Return whether old credentials need vacuuming.
    async fn migrate(&self, conn: &mut sqlx::SqliteConnection) -> Result<bool> {
        use sqlx::migrate::{Migrate, Migrator};
        const BASELINE: i64 = 12;
        let current = sqlx::migrate!();
        conn.ensure_migrations_table("_sqlx_migrations").await?;
        let (first, version): (Option<i64>, Option<i64>) =
            sqlx::query_as("SELECT MIN(version), MAX(version) FROM _sqlx_migrations")
                .fetch_one(&mut *conn)
                .await?;
        let (Some(1), Some(version)) = (first, version) else {
            current.run(conn).await?;
            return Ok(false);
        };

        let legacy = sqlx::migrate!("./migrations/legacy");
        let all = Migrator::with_migrations(legacy.iter().chain(current.iter()).cloned().collect());
        if version < BASELINE {
            all.run_to(BASELINE - 1, &mut *conn).await?;
            if version < 10 {
                self.clear_fallback_groups(conn).await?;
            }
            all.skip(&mut *conn, Some(BASELINE)).await?;
        }
        all.run(conn).await?;
        Ok(version < 5)
    }

    // Before migration 0010 only the encrypted session distinguished a missing
    // group from a real membership in the configured default group.
    async fn clear_fallback_groups(&self, conn: &mut sqlx::SqliteConnection) -> Result<()> {
        let rows: Vec<(i64, String)> = sqlx::query_as(
            "SELECT user_id, data FROM sessions JOIN accounts USING(user_id) WHERE group_id IS NOT NULL",
        ).fetch_all(&mut *conn).await?;
        let mut verified = rows.is_empty();
        for (id, data) in rows {
            let Ok(session) = self.unseal::<SessionRecord>(("sessions", id), &data) else {
                continue;
            };
            verified = true;
            if session.group <= 0 {
                sqlx::query("UPDATE accounts SET group_id = NULL WHERE user_id = ?")
                    .bind(id)
                    .execute(&mut *conn)
                    .await?;
            }
        }
        ensure!(
            verified,
            "cannot verify saved group membership: check CREDENTIALS_SECRET"
        );
        Ok(())
    }

    /// Wait for outstanding database users before closing the pool.
    pub async fn close(&self) {
        self.pool.close().await;
    }

    /// Check a deployment copy for structural damage, orphaned rows and unreadable sessions.
    ///
    /// The live bot uses [Self::check_secret] so a single damaged session cannot
    /// prevent other accounts from starting.
    pub async fn check_database(&self) -> Result<()> {
        let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
            .fetch_one(&self.pool)
            .await?;
        ensure!(integrity == "ok", "SQLite integrity check failed");
        ensure!(
            sqlx::query("PRAGMA foreign_key_check")
                .fetch_optional(&self.pool)
                .await?
                .is_none(),
            "SQLite foreign key check failed"
        );
        let mut rows = sqlx::query_as::<_, (i64, String)>("SELECT user_id, data FROM sessions")
            .fetch(&self.pool);
        while let Some((id, data)) = rows.try_next().await? {
            ensure!(
                self.unseal::<SessionRecord>(("sessions", id), &data)
                    .is_ok(),
                "unreadable saved session: check CREDENTIALS_SECRET and database integrity"
            );
        }
        Ok(())
    }

    /// Check the key against a sample of recent sessions.
    pub async fn check_secret(&self) -> Result<()> {
        let rows: Vec<(i64, String)> =
            sqlx::query_as("SELECT user_id, data FROM sessions WHERE user_id <= ? ORDER BY updated_at DESC LIMIT 16")
                .bind(MAX_TELEGRAM_ID)
                .fetch_all(&self.pool)
                .await?;
        ensure!(
            rows.is_empty()
                || rows
                    .iter()
                    .any(|(id, data)| self.unseal::<SessionRecord>(("sessions", id), data).is_ok()),
            "saved sessions cannot be decrypted: CREDENTIALS_SECRET differs from the one that encrypted them"
        );
        Ok(())
    }

    /// Serialize the row identity separately so moving ciphertext to another row fails authentication.
    fn seal(&self, context: impl Serialize, value: &impl Serialize) -> Result<String> {
        self.cipher.encrypt_cache(
            &serde_json::to_string(&context)?,
            &serde_json::to_string(value)?,
        )
    }

    /// Authenticate the row identity before deserializing its payload.
    fn unseal<T: DeserializeOwned>(&self, context: impl Serialize, data: &str) -> Result<T> {
        let plain = self
            .cipher
            .decrypt_cache(&serde_json::to_string(&context)?, data)?;
        Ok(serde_json::from_str(&plain)?)
    }

    /// Read the home panel without decrypting the session or alert snapshot.
    pub(crate) async fn menu_account(&self, id: i64) -> Result<Option<MenuAccount>> {
        Ok(sqlx::query_as(
            "SELECT a.*, s.user_id IS NOT NULL AS signed_in, c.user_id IS NOT NULL AS alerts
             FROM accounts a LEFT JOIN sessions s USING(user_id)
             LEFT JOIN schedule_alerts c USING(user_id) WHERE a.user_id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Load preferences even if the corresponding site session has expired.
    pub async fn account(&self, id: i64) -> Result<Option<Account>> {
        Ok(sqlx::query_as("SELECT * FROM accounts WHERE user_id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?)
    }

    /// Recheck session, subscription and delivery date after acquiring the user lock.
    pub(crate) async fn pending_notification(
        &self,
        id: i64,
        date: &str,
    ) -> Result<Option<Account>> {
        Ok(sqlx::query_as(
            "SELECT a.* FROM accounts a JOIN sessions USING (user_id)
             WHERE a.user_id = ? AND a.user_id <= ? AND a.notify = 1
               AND a.notified_date IS NOT ?",
        )
        .bind(id)
        .bind(MAX_TELEGRAM_ID)
        .bind(date)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Preserve notification settings and clear account-specific caches on login.
    pub async fn save_account(&self, a: &Account, session: &SessionRecord) -> Result<()> {
        let session = self.seal(("sessions", a.id), session)?;
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO accounts (user_id, group_id, personal_subgroup, subgroup, show_all, teacher_hash, notify) VALUES (?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT(user_id) DO UPDATE SET group_id = excluded.group_id, personal_subgroup = excluded.personal_subgroup, \
             subgroup = excluded.subgroup, show_all = excluded.show_all, teacher_hash = excluded.teacher_hash",
        )
        .bind(a.id)
        .bind(a.group_id)
        .bind(&a.personal_subgroup)
        .bind(&a.subgroup)
        .bind(a.show_all)
        .bind(&a.teacher_hash)
        .bind(a.notify)
        .execute(&mut *tx)
        .await?;
        for statement in [
            "UPDATE schedule_alerts SET snapshot = NULL, checked_at = 0 WHERE user_id = ?",
            "DELETE FROM schedules WHERE user_id = ?",
            "DELETE FROM views WHERE user_id = ?",
            "DELETE FROM reference_cache WHERE user_id = ?",
        ] {
            sqlx::query(statement).bind(a.id).execute(&mut *tx).await?;
        }
        sqlx::query(
            "INSERT INTO sessions (user_id, data) VALUES (?, ?) \
             ON CONFLICT(user_id) DO UPDATE SET data = excluded.data, updated_at = unixepoch()",
        )
        .bind(a.id)
        .bind(session)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Persist the selected filter. The database trigger resets alerts if the filter changes.
    pub async fn set_subgroup(&self, id: i64, subgroup: &str, all: bool) -> Result<()> {
        sqlx::query("UPDATE accounts SET subgroup = ?, show_all = ? WHERE user_id = ?")
            .bind(subgroup)
            .bind(all)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Delete preferences and cascade to every session, cache, view and subscription for this user.
    pub async fn delete_account(&self, id: i64) -> Result<()> {
        sqlx::query("DELETE FROM accounts WHERE user_id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Store local minutes since midnight. Passing `None` restores the bot default.
    pub async fn set_notification_time(&self, id: i64, time: Option<NaiveTime>) -> Result<()> {
        sqlx::query("UPDATE accounts SET notify_minute = ? WHERE user_id = ?")
            .bind(time.map(|t| i64::from(t.num_seconds_from_midnight() / 60)))
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Toggle morning delivery without resetting a previously selected time.
    pub async fn set_notify(&self, id: i64, enabled: bool) -> Result<()> {
        self.set_notify_at(id, enabled, None).await
    }

    /// Apply an optional time change and the subscription flag in a single statement.
    pub(crate) async fn set_notify_at(
        &self,
        id: i64,
        enabled: bool,
        time: Option<NaiveTime>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE accounts SET notify = ?,
            notify_minute = COALESCE(?, notify_minute) WHERE user_id = ?",
        )
        .bind(enabled)
        .bind(time.map(|t| i64::from(t.num_seconds_from_midnight() / 60)))
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// List Telegram recipients in stable order, excluding legacy identifiers.
    pub async fn ids(&self) -> Result<Vec<i64>> {
        Ok(
            sqlx::query_scalar("SELECT user_id FROM accounts WHERE user_id <= ? ORDER BY user_id")
                .bind(MAX_TELEGRAM_ID)
                .fetch_all(&self.pool)
                .await?,
        )
    }

    /// List all accounts still eligible for morning delivery on the given date.
    pub async fn notification_ids(&self, date: &str) -> Result<Vec<i64>> {
        self.notification_window(date, 0, 1439, 0).await
    }

    /// Select eligible local minutes in the catch-up window.
    ///
    /// Round the lower bound up so a partially elapsed minute cannot widen the window.
    pub async fn due_notification_ids(
        &self,
        date: &str,
        now: NaiveTime,
        default: NaiveTime,
    ) -> Result<Vec<i64>> {
        let seconds = i64::from(now.num_seconds_from_midnight());
        let first = (seconds - NOTIFICATION_WINDOW_SECONDS).max(0);
        self.notification_window(
            date,
            (first + 59) / 60,
            seconds / 60,
            i64::from(default.num_seconds_from_midnight() / 60),
        )
        .await
    }

    /// Exclude expired sessions and deliveries already recorded for this local date.
    async fn notification_window(
        &self,
        date: &str,
        first: i64,
        last: i64,
        default: i64,
    ) -> Result<Vec<i64>> {
        Ok(sqlx::query_scalar(
            "SELECT a.user_id FROM accounts a JOIN sessions USING (user_id)
             WHERE a.user_id <= ? AND a.notify = 1 AND a.notified_date IS NOT ?
             AND COALESCE(a.notify_minute, ?) BETWEEN ? AND ? ORDER BY a.user_id",
        )
        .bind(MAX_TELEGRAM_ID)
        .bind(date)
        .bind(default)
        .bind(first)
        .bind(last)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Record a completed morning delivery independently of change alerts.
    pub async fn mark_notified(&self, id: i64, date: &str) -> Result<()> {
        sqlx::query("UPDATE accounts SET notified_date = ? WHERE user_id = ?")
            .bind(date)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Return Telegram account, morning subscription and change subscription counts.
    pub async fn counts(&self) -> Result<(i64, i64, i64)> {
        Ok(sqlx::query_as(
            "SELECT COUNT(*), COALESCE(SUM(a.notify), 0), COUNT(c.user_id)
             FROM accounts a LEFT JOIN schedule_alerts c USING(user_id) WHERE a.user_id <= ?",
        )
        .bind(MAX_TELEGRAM_ID)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Replace one encrypted week without affecting other scopes or dates.
    pub async fn save_schedule(
        &self,
        id: i64,
        scope: &str,
        week: &str,
        days: &[ScheduleDay],
    ) -> Result<()> {
        let data = self.seal(("schedules", id, scope, week), &days)?;
        sqlx::query(
            "INSERT INTO schedules (user_id, scope, week, data) VALUES (?, ?, ?, ?) \
             ON CONFLICT(user_id, scope, week) DO UPDATE SET data = excluded.data, updated_at = unixepoch()",
        )
        .bind(id)
        .bind(scope)
        .bind(week)
        .bind(data)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Remove every cached week for a scope whose access was denied.
    pub(crate) async fn delete_schedules(&self, id: i64, scope: &str) -> Result<()> {
        sqlx::query("DELETE FROM schedules WHERE user_id = ? AND scope = ?")
            .bind(id)
            .bind(scope)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Restore a saved week using the original account, scope and start date.
    pub async fn schedule(
        &self,
        id: i64,
        scope: &str,
        week: &str,
    ) -> Result<Option<Vec<ScheduleDay>>> {
        let data: Option<String> = sqlx::query_scalar(
            "SELECT data FROM schedules WHERE user_id = ? AND scope = ? AND week = ?",
        )
        .bind(id)
        .bind(scope)
        .bind(week)
        .fetch_optional(&self.pool)
        .await?;
        data.map(|data| self.unseal(("schedules", id, scope, week), &data))
            .transpose()
    }

    /// Persist the room, lesson type and bell data required for offline rendering.
    pub async fn save_references(&self, id: i64, refs: &ReferenceData) -> Result<()> {
        let data = self.seal(("references", id), refs)?;
        sqlx::query(
            "INSERT INTO reference_cache (user_id, data) VALUES (?, ?) \
             ON CONFLICT(user_id) DO UPDATE SET data = excluded.data, updated_at = unixepoch()",
        )
        .bind(id)
        .bind(data)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Restore the reference maps owned by this account.
    pub async fn references(&self, id: i64) -> Result<Option<ReferenceData>> {
        let data: Option<String> =
            sqlx::query_scalar("SELECT data FROM reference_cache WHERE user_id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        data.map(|data| self.unseal(("references", id), &data))
            .transpose()
    }

    /// Replace the encrypted site session after cookie rotation.
    pub async fn save_session(&self, id: i64, session: &SessionRecord) -> Result<()> {
        let data = self.seal(("sessions", id), session)?;
        sqlx::query(
            "INSERT INTO sessions (user_id, data) VALUES (?, ?) \
             ON CONFLICT(user_id) DO UPDATE SET data = excluded.data, updated_at = unixepoch()",
        )
        .bind(id)
        .bind(data)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Check for a saved session without contacting the site or validating expiry.
    pub async fn has_session(&self, id: i64) -> Result<bool> {
        Ok(
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sessions WHERE user_id = ?)")
                .bind(id)
                .fetch_one(&self.pool)
                .await?,
        )
    }

    /// Authenticate and deserialize the saved session, if present.
    pub async fn session(&self, id: i64) -> Result<Option<SessionRecord>> {
        let data: Option<String> =
            sqlx::query_scalar("SELECT data FROM sessions WHERE user_id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        data.map(|data| self.unseal(("sessions", id), &data))
            .transpose()
    }

    /// Forget site access without removing account settings.
    pub async fn delete_session(&self, id: i64) -> Result<()> {
        sqlx::query("DELETE FROM sessions WHERE user_id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Update navigation for one Telegram message independently of other panels.
    pub async fn save_view(&self, id: i64, message: i32, view: &View) -> Result<()> {
        let data = self.seal(("views", id, message), view)?;
        sqlx::query(
            "INSERT INTO views (user_id, message_id, data) VALUES (?, ?, ?) \
             ON CONFLICT(user_id, message_id) DO UPDATE SET data = excluded.data, updated_at = unixepoch()",
        )
        .bind(id)
        .bind(message)
        .bind(data)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Restore a panel only for its original account and message ID.
    pub async fn view(&self, id: i64, message: i32) -> Result<Option<View>> {
        let data: Option<String> =
            sqlx::query_scalar("SELECT data FROM views WHERE user_id = ? AND message_id = ?")
                .bind(id)
                .bind(message)
                .fetch_optional(&self.pool)
                .await?;
        data.map(|data| self.unseal(("views", id, message), &data))
            .transpose()
    }

    /// Retain message navigation for 30 days and offline timetables for 90 days.
    pub async fn prune(&self) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM views WHERE updated_at < unixepoch() - 2592000")
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM schedules WHERE updated_at < unixepoch() - 7776000")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
}
