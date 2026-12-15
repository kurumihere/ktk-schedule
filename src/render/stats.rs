use super::*;

pub fn stats(
    users: i64,
    notify: i64,
    alerts: i64,
    sessions: u64,
    uptime_seconds: u64,
    notify_time: chrono::NaiveTime,
) -> String {
    tr!(
        STATS,
        users = users,
        notify = notify,
        alerts = alerts,
        sessions = sessions,
        uptime = uptime(uptime_seconds),
        version = crate::version(),
        time = notify_time.format("%H:%M").to_string()
    )
}

pub fn announce_done(sent: usize, failed: usize) -> String {
    tr!(ANNOUNCE_DONE, sent = sent, failed = failed)
}
