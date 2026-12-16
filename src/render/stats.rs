use super::*;

pub fn stats(
    users: i64,
    notify: i64,
    alerts: i64,
    sessions: u64,
    uptime_seconds: u64,
    notify_time: chrono::NaiveTime,
) -> String {
    format!(
        "Статистика\n\nПользователи\nВсего аккаунтов: {users}\nУтреннее расписание: {notify}\nИзменения расписания: {alerts}\n\nРабота бота\nВерсия: {version}\nВремя работы: {uptime}\nСессий в кеше: {sessions}\nВремя по умолчанию: {time}",
        uptime = uptime(uptime_seconds),
        version = crate::version(),
        time = notify_time.format("%H:%M")
    )
}

pub fn announce_done(sent: usize, failed: usize) -> String {
    format!("Доставлено: {sent}, ошибок: {failed}.")
}
