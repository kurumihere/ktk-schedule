//! Shared Russian labels and replies for Telegram.

pub const LOGIN_FIRST: &str = "Нужен вход: /login логин пароль";
pub const LOGIN_AGAIN: &str = "Сессия истекла. Нужен вход: /login логин пароль";
pub const LOGIN_USAGE: &str = "Формат: /login логин пароль";
pub const LOGIN_CANCELLED: &str = "Вход отменён: сообщение с паролем не удалось удалить.";
pub const LOGIN_REJECTED: &str = "Неверный логин или пароль.";
pub const SITE_DOWN: &str = "Сайт недоступен.";
pub const TOO_MANY_LOGINS: &str = "Слишком много попыток входа.";
pub const LOGGED_OUT: &str = "Выход выполнен, данные удалены.";
pub const PRIVATE_ONLY: &str = "Только в личном чате с ботом.";
pub const FOREIGN_BUTTONS: &str = "Кнопки только для владельца, в личном чате.";
pub const STALE_MESSAGE: &str = "Сообщение устарело: /schedule";
pub const REQUEST_FAILED: &str = "Не удалось выполнить запрос.";
pub const SCHEDULE_FAILED: &str = "Не удалось получить расписание.";
pub const TIMEOUT: &str = "Сайт не ответил вовремя.";
pub const DATE_FORMAT: &str = "Формат даты: 01.09 или 2026-09-01.";
pub const NOTIFY_OFF: &str = "Утренняя рассылка выключена.";
pub const GROUP_PROMPT: &str = "Номер группы:";
pub const GROUP_FORMAT: &str = "Номер группы - только цифры.";
pub const UNKNOWN_COMMAND: &str = "Неизвестная команда. Список: /start";
pub const NO_ACCESS: &str = "Нет доступа.";
pub const ANNOUNCE_HINT: &str = "Рассылка: /announce ответом на сообщение.";
pub const ANNOUNCE_USAGE: &str = "Формат: /announce текст, или /announce ответом на сообщение.";
pub const NO_RECIPIENTS: &str = "Получателей нет.";
pub const NO_FILES: &str = "Файлов нет.";
pub const FILES_OFFLINE: &str = "Файлы недоступны: сайт не отвечает.";
pub const NO_PAIRS_THIS_WEEK: &str = "Пар на неделе нет.";
pub const STALE_SCHEDULE: &str = "Сайт недоступен, сохранённая версия.";
pub const INLINE_LOGIN: &str = "Нужен вход в боте";
pub const HELP: &str = "/start | главное меню\n/login логин пароль | вход\n/schedule | расписание на сегодня\n/schedule завтра | другой день\n/schedule 05.11 | дата\n/logout | выход и удаление данных";
pub const HELP_NOTIFICATIONS: &str = "Уведомления\n/notify_on 07:30 | получать расписание в 07:30\n/notify_off | отключить утреннюю отправку\n\nИзменения на сегодня и завтра можно включить отдельно в настройках уведомлений.";
pub const SUB_ONE: &str = "1 подгруппа";
pub const SUB_TWO: &str = "2 подгруппа";
pub const SUB_BOTH: &str = "обе подгруппы";
pub const PERSONAL_SCHEDULE: &str = "Личное расписание";
pub const BOTH: &str = "Обе";
pub const TODAY: &str = "Сегодня";
pub const REFRESH: &str = "Обновить";
pub const OTHER_GROUP: &str = "Другая группа";
pub const BACK: &str = "Назад";
pub const LESSON_THEORY: &str = "Т";
pub const LESSON_PRACTICE: &str = "ПЗ";
pub const LESSON_INDEPENDENT: &str = "СР";
pub const GRADE: &str = "Оценка";
pub const ROOM: &str = "Кабинет";
pub const MINUTE: &str = "мин";
pub const HOUR: &str = "ч";
pub const MENU_BUTTON: &str = "Главное меню";
pub const HELP_BUTTON: &str = "Помощь";
pub const SETTINGS: &str = "Настройки";
pub const NOTIFICATIONS: &str = "Уведомления";
pub const DAYS: [&str; 7] = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];
pub const MONTHS: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];

/// Confirm the local delivery time selected in settings.
pub fn notify_saved(time: impl std::fmt::Display) -> String {
    format!("Расписание будет приходить в {time}.")
}

/// Select the Russian plural form using the last two digits to handle the teens.
fn counted(count: usize, forms: [&str; 3]) -> String {
    let noun = match (count % 100, count % 10) {
        (11..=14, _) => forms[2],
        (_, 1) => forms[0],
        (_, 2..=4) => forms[1],
        _ => forms[2],
    };
    format!("{count} {noun}")
}

/// Format a file count with the appropriate Russian noun form.
pub fn file_count(count: usize) -> String {
    counted(count, ["файл", "файла", "файлов"])
}

/// Format a teaching slot count with the appropriate Russian noun form.
pub fn pair_count(count: usize) -> String {
    counted(count, ["пара", "пары", "пар"])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_use_russian_plural_forms() {
        for (n, files, pairs) in [
            (0, "файлов", "пар"),
            (1, "файл", "пара"),
            (2, "файла", "пары"),
            (5, "файлов", "пар"),
            (11, "файлов", "пар"),
            (14, "файлов", "пар"),
            (21, "файл", "пара"),
            (22, "файла", "пары"),
            (111, "файлов", "пар"),
        ] {
            assert_eq!(file_count(n), format!("{n} {files}"));
            assert_eq!(pair_count(n), format!("{n} {pairs}"));
        }
    }
}
