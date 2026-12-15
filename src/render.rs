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
        ("start", tr!(CMD_START)),
        ("schedule", tr!(CMD_SCHEDULE)),
        ("login", tr!(CMD_LOGIN)),
        ("logout", tr!(CMD_LOGOUT)),
        ("help", tr!(CMD_HELP)),
    ];
    if owner {
        list.extend([
            ("stats", tr!(CMD_STATS)),
            ("my_id", tr!(CMD_MY_ID)),
            ("announce", tr!(CMD_ANNOUNCE)),
        ]);
    }
    list
}

pub fn inline_title(group: i64, view: &View) -> String {
    let subgroup = if view.show_all {
        tr!(SUB_BOTH)
    } else {
        subgroup_label(&view.subgroup)
    };
    tr!(INLINE_TITLE, group = group, subgroup = subgroup)
}

pub fn inline_day(date: NaiveDate, today: bool) -> String {
    format!(
        "{}{} {}",
        if today {
            format!("{} | ", tr!(TODAY))
        } else {
            String::new()
        },
        tr!(DAYS)[date.weekday().num_days_from_monday() as usize],
        date.format("%d.%m")
    )
}

pub fn shared_header(group: i64, view: &View) -> String {
    format!("{}\n\n", inline_title(group, view))
}

pub fn signed_in(account: &crate::storage::Account) -> String {
    if account.teacher_hash.is_empty() {
        tr!(
            SIGNED_IN,
            group = account.group_id,
            subgroup = subgroup_label(&account.subgroup)
        )
    } else {
        tr!(TEACHER_SIGNED_IN).into()
    }
}

pub fn file_failed(name: &str) -> String {
    tr!(FILE_FAILED, name = name)
}

fn no_pairs_note(date: Option<NaiveDate>, today: bool) -> &'static str {
    match (date.map(|d| d.weekday()), today) {
        (Some(chrono::Weekday::Sun), true) => tr!(TODAY_OFF),
        (Some(chrono::Weekday::Sun), false) => tr!(DAY_OFF),
        _ => tr!(NO_CLASSES),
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
    format!("{}\n\n", tr!(GROUP_HEADER, group = group))
}

fn academic_week(date: NaiveDate) -> (i64, NaiveDate, NaiveDate) {
    let start = week_start(date);
    let number = (start - academic_year_start(start)).num_days() / 7 + 1;
    let end = start.checked_add_days(Days::new(5)).unwrap_or(start);
    (number, start, end)
}

pub fn week_label(date: NaiveDate) -> String {
    let (number, start, end) = academic_week(date);
    let label = |d: NaiveDate| format!("{:02} {}", d.day(), tr!(MONTHS)[d.month0() as usize]);
    tr!(
        WEEK,
        number = number,
        start = label(start),
        end = label(end)
    )
}

pub fn short_week_label(date: NaiveDate) -> String {
    let (number, start, end) = academic_week(date);
    tr!(
        SHORT_WEEK,
        number = number,
        start = start.format("%d.%m").to_string(),
        end = end.format("%d.%m").to_string()
    )
}

pub fn short_day(day: &ScheduleDay, tz: Tz) -> String {
    day_date(&day.date, tz)
        .map(|d| {
            format!(
                "{} {}",
                tr!(DAYS)[d.weekday().num_days_from_monday() as usize],
                d.format("%d.%m")
            )
        })
        .unwrap_or_else(|| day.date.clone())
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
