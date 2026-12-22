//! Russian message text shared by private chats and inline results.

use crate::model::*;
use chrono::{DateTime, Datelike, Days, NaiveDate, Timelike};
use chrono_tz::Tz;
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

mod stats;
mod time;
mod timetable;

pub use stats::*;
pub use time::*;
pub use timetable::*;

/// Include administrative commands only in the owner's menu.
pub fn commands(owner: bool) -> Vec<(&'static str, &'static str)> {
    let mut list = vec![
        ("start", "Главное меню"),
        ("schedule", "Расписание, можно с датой: /schedule 05.11"),
        ("login", "Вход: /login логин пароль"),
        ("logout", "Выход и удаление данных"),
        ("help", "Помощь по командам"),
    ];
    if owner {
        list.extend([
            ("stats", "Статистика"),
            ("my_id", "Мой Telegram ID"),
            ("announce", "Рассылка всем"),
        ]);
    }
    list
}

/// Identify the group and subgroup shown in an inline result.
pub fn inline_title(group: i64, view: &View) -> String {
    let subgroup = if view.show_all {
        crate::messages::SUB_BOTH
    } else {
        subgroup_label(&view.subgroup)
    };
    format!("Группа {group} | {subgroup}")
}

/// Label an inline date relative to the user's local day.
pub fn inline_day(date: NaiveDate, today: bool) -> String {
    format!(
        "{}{} {}",
        if today {
            format!("{} | ", crate::messages::TODAY)
        } else {
            String::new()
        },
        crate::messages::DAYS[date.weekday().num_days_from_monday() as usize],
        date.format("%d.%m")
    )
}

/// Separate the shared group label from the timetable body.
pub fn shared_header(group: i64, view: &View) -> String {
    format!("{}\n\n", inline_title(group, view))
}

/// Describe the linked group or role without exposing the login.
pub fn signed_in(account: &crate::storage::Account) -> String {
    if let Some(group) = account.group_id {
        format!(
            "Вход выполнен: группа {group} | {subgroup}.",
            subgroup = subgroup_label(&account.subgroup)
        )
    } else if account.teacher_hash.is_empty() {
        "Вход выполнен. Группа не указана.".into()
    } else {
        "Вход выполнен: преподаватель.".into()
    }
}

/// Identify the failed attachment without including transport errors.
pub fn file_failed(name: &str) -> String {
    format!("Не удалось получить файл \"{name}\".")
}

fn no_pairs_note(date: Option<NaiveDate>, today: bool) -> &'static str {
    match (date.map(|d| d.weekday()), today) {
        (Some(chrono::Weekday::Sun), true) => "Сегодня выходной.",
        (Some(chrono::Weekday::Sun), false) => "Пар нет, выходной.",
        _ => "Пар нет.",
    }
}

/// Report the selected date and distinguish Sundays from other empty days.
pub fn no_pairs(date: NaiveDate, today: bool) -> String {
    format!(
        "{}\n\n{}",
        date.format("%d.%m.%Y"),
        no_pairs_note(Some(date), today)
    )
}

/// Identify an explicitly selected group above a private timetable.
pub fn group_header(group: i64) -> String {
    format!("Группа {group}\n\n")
}

fn academic_week(date: NaiveDate) -> (i64, NaiveDate, NaiveDate) {
    let start = week_start(date);
    let number = (start - academic_year_start(start)).num_days() / 7 + 1;
    let end = start.checked_add_days(Days::new(5)).unwrap_or(start);
    (number, start, end)
}

/// Show the academic week number and its Monday to Saturday date range.
pub fn week_label(date: NaiveDate) -> String {
    let (number, start, end) = academic_week(date);
    let label = |d: NaiveDate| {
        format!(
            "{:02} {}",
            d.day(),
            crate::messages::MONTHS[d.month0() as usize]
        )
    };
    format!(
        "Неделя {number} (с {start} по {end})",
        start = label(start),
        end = label(end)
    )
}

/// Format a compact weekday and date for the timetable keyboard.
pub fn short_day(date: NaiveDate) -> String {
    format!(
        "{} {}",
        crate::messages::DAYS[date.weekday().num_days_from_monday() as usize],
        date.format("%d.%m")
    )
}

/// Maximum message length in UTF-16 code units.
pub(crate) const MESSAGE_LIMIT: usize = 4096;

/// Return the longest prefix that fits without splitting a Unicode scalar.
fn prefix(text: &str, limit: usize) -> &str {
    let mut used = 0;
    for (index, ch) in text.char_indices() {
        used += ch.len_utf16();
        if used > limit {
            return &text[..index];
        }
    }
    text
}

/// Fit a single editable message, reserving room for an ellipsis when needed.
pub fn fit_text(text: &str, limit: usize) -> String {
    let head = prefix(text, limit);
    if head.len() == text.len() || limit == 0 {
        return head.to_owned();
    }
    format!("{}…", prefix(head, limit - 1))
}

/// Split a report at line boundaries whenever a whole line fits.
pub(crate) fn message_parts(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let mut part = prefix(text, MESSAGE_LIMIT);
        if part.len() < text.len()
            && let Some((lines, _)) = part.rsplit_once('\n')
            && !lines.trim().is_empty()
        {
            part = &part[..lines.len() + 1];
        }
        text = &text[part.len()..];
        Some(part)
    })
    .filter(|part| !part.trim().is_empty())
}
