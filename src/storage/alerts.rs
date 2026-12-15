use super::*;
use chrono::NaiveDate;
use std::collections::BTreeMap;

pub(crate) type Snapshot = BTreeMap<NaiveDate, BTreeMap<i64, Vec<String>>>;

impl Storage {
    pub async fn set_alerts(&self, id: i64, enabled: bool) -> Result<()> {
        let query = if enabled {
            "INSERT INTO schedule_alerts(user_id) VALUES (?) ON CONFLICT DO NOTHING"
        } else {
            "DELETE FROM schedule_alerts WHERE user_id = ?"
        };
        sqlx::query(query).bind(id).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn alerts_enabled(&self, id: i64) -> Result<bool> {
        Ok(
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM schedule_alerts WHERE user_id = ?)")
                .bind(id)
                .fetch_one(&self.pool)
                .await?,
        )
    }

    pub(crate) async fn due_alerts(&self) -> Result<Vec<i64>> {
        Ok(sqlx::query_scalar(
            "SELECT user_id FROM schedule_alerts JOIN sessions USING(user_id)
             WHERE user_id <= ? AND checked_at <= unixepoch() - 900 ORDER BY checked_at",
        )
        .bind(MAX_TELEGRAM_ID)
        .fetch_all(&self.pool)
        .await?)
    }

    pub(crate) async fn alert_snapshot(&self, id: i64) -> Result<Option<Snapshot>> {
        let row: Option<Option<String>> = sqlx::query_scalar(
            "UPDATE schedule_alerts SET checked_at = unixepoch()
             WHERE user_id = ? AND user_id <= ? AND EXISTS (SELECT 1 FROM sessions WHERE user_id = ?)
             RETURNING snapshot"
        ).bind(id).bind(MAX_TELEGRAM_ID).bind(id).fetch_optional(&self.pool).await?;
        match row {
            None => Ok(None),
            Some(None) => Ok(Some(Snapshot::new())),
            Some(Some(data)) => Ok(Some(self.unseal(("schedule_alerts", id), &data)?)),
        }
    }

    pub(crate) async fn save_alert_snapshot(&self, id: i64, snapshot: &Snapshot) -> Result<()> {
        let data = self.seal(("schedule_alerts", id), snapshot)?;
        sqlx::query("UPDATE schedule_alerts SET snapshot = ? WHERE user_id = ?")
            .bind(data)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
