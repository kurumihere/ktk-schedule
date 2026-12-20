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

pub fn inline_title(group: i64, view: &View) -> String {
    let subgroup = if view.show_all {
        crate::messages::SUB_BOTH
    } else {
        subgroup_label(&view.subgroup)
    };
    format!("Группа {group} | {subgroup}")
}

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

pub fn shared_header(group: i64, view: &View) -> String {
    format!("{}\n\n", inline_title(group, view))
}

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

pub fn no_pairs(date: NaiveDate, today: bool) -> String {
    format!(
        "{}\n\n{}",
        date.format("%d.%m.%Y"),
        no_pairs_note(Some(date), today)
    )
}

pub fn group_header(group: i64) -> String {
    format!("Группа {group}\n\n")
}

fn academic_week(date: NaiveDate) -> (i64, NaiveDate, NaiveDate) {
    let start = week_start(date);
    let number = (start - academic_year_start(start)).num_days() / 7 + 1;
    let end = start.checked_add_days(Days::new(5)).unwrap_or(start);
    (number, start, end)
}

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

pub fn short_week_label(date: NaiveDate) -> String {
    let (number, start, end) = academic_week(date);
    format!(
        "Неделя {number} ({start} - {end})",
        start = start.format("%d.%m"),
        end = end.format("%d.%m")
    )
}

pub fn short_day(date: NaiveDate) -> String {
    format!(
        "{} {}",
        crate::messages::DAYS[date.weekday().num_days_from_monday() as usize],
        date.format("%d.%m")
    )
}

/// Telegram measures text length in UTF-16 code units.
pub fn fit_text(text: &str, limit: usize) -> String {
    if text.encode_utf16().count() <= limit {
        return text.into();
    }
    let mut used = 0;
    let mut out = String::new();
    for c in text.chars() {
        if used + c.len_utf16() + 1 > limit {
            break;
        }
        out.push(c);
        used += c.len_utf16();
    }
    if limit > 0 {
        out.push('…');
    }
    out
}
