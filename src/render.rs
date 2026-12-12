use crate::model::*;
use chrono::{DateTime, Datelike, Days, NaiveDate, Timelike};
use chrono_tz::Tz;
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

pub fn commands(owner: bool) -> Vec<(&'static str, &'static str)> {
    let mut list = vec![
        ("menu", tr!(CMD_MENU)),
        ("help", tr!(CMD_HELP)),
        ("schedule", tr!(CMD_SCHEDULE)),
        ("login", tr!(CMD_LOGIN)),
        ("language", tr!(CMD_LANGUAGE)),
        ("notify_on", tr!(CMD_NOTIFY_ON)),
        ("notify_off", tr!(CMD_NOTIFY_OFF)),
        ("logout", tr!(CMD_LOGOUT)),
        ("my_id", tr!(CMD_MY_ID)),
        ("start", tr!(CMD_START)),
    ];
    if owner {
        list.extend([("stats", tr!(CMD_STATS)), ("announce", tr!(CMD_ANNOUNCE))]);
    }
    list
}

/// Inline mode: the group of a result and the message header, e.g. "Группа 369, 1 подгруппа".
pub fn inline_title(group: i64, view: &View) -> String {
    let subgroup = if view.show_all {
        tr!(SUB_BOTH)
    } else {
        subgroup_label(&view.subgroup)
    };
    tr!(INLINE_TITLE, group = group, subgroup = subgroup)
}

/// Inline mode: a result's day, e.g. "Чт 05.11" or "Сегодня, Вт 03.11".
pub fn inline_day(date: NaiveDate, today: bool) -> String {
    format!(
        "{}{} {}",
        if today {
            format!("{}, ", tr!(TODAY))
        } else {
            String::new()
        },
        tr!(DAYS)[date.weekday().num_days_from_monday() as usize],
        date.format("%d.%m")
    )
}

/// Inline mode: the header of the message sent to a chat.
pub fn shared_header(group: i64, view: &View) -> String {
    format!("📋 {}\n\n", inline_title(group, view))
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

pub fn stats(users: i64, notify: i64, sessions: u64, uptime_seconds: u64, tz: Tz) -> String {
    tr!(
        STATS,
        users = users,
        notify = notify,
        sessions = sessions,
        uptime = uptime(uptime_seconds),
        tz = tz
    )
}

pub fn announce_done(sent: usize, failed: usize) -> String {
    tr!(ANNOUNCE_DONE, sent = sent, failed = failed)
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
        "📅 {}\n\n{}",
        date.format("%d.%m.%Y"),
        no_pairs_note(Some(date), today)
    )
}

pub fn group_header(group: i64) -> String {
    format!("📋 {}\n\n", tr!(GROUP_HEADER, group = group))
}

/// Academic week number with the Monday and Saturday it spans.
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
        start = start.format("%d.%m"),
        end = end.format("%d.%m")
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

#[derive(Default)]
pub struct Assets {
    pub documents: HashMap<i64, Document>,
    pub submissions: HashMap<i64, i64>,
}

pub fn duration(seconds: i64) -> String {
    let minutes = ((seconds + 30) / 60).max(0);
    let (hour, minute) = (tr!(HOUR), tr!(MINUTE));
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} {minute}"),
        (h, 0) => format!("{h} {hour}"),
        (h, m) => format!("{h} {hour} {m} {minute}"),
    }
}

pub fn uptime(seconds: u64) -> String {
    let mins = seconds / 60;
    let mut parts = Vec::new();
    if mins >= 1440 {
        parts.push(format!("{}{}", mins / 1440, tr!(DAY)));
    }
    if mins >= 60 {
        parts.push(format!("{}{}", mins % 1440 / 60, tr!(HOUR)));
    }
    parts.push(format!("{}{}", mins % 60, tr!(MINUTE)));
    parts.join(" ")
}

pub fn mark(value: i64, absence: &HashMap<i64, String>) -> String {
    match value {
        128 => "+".into(),
        256 => "-".into(),
        16 => "Н".into(),
        32 => "О".into(),
        8 => "🪲".into(),
        n => absence
            .get(&n)
            .map(|s| format!("{} {s}", if matches!(n, 4 | 11) { "Б" } else { "Н" }))
            .unwrap_or_else(|| n.to_string()),
    }
}

fn pair_type(t: &PairType) -> String {
    let emoji = match t.billing_type.as_str() {
        "Theoretical" => "📚 ",
        "Practice" => "🔬 ",
        "IndependentWork" => "📘 ",
        "Certification" => "📝 ",
        "Consultation" => "💬 ",
        "CourseWork" => "📄 ",
        _ => "",
    };
    format!("{emoji}{}", t.name)
}

pub fn file_icon(icon: &str) -> &'static str {
    for (part, emoji) in [
        ("pdf", "📄"),
        ("image", "🖼"),
        ("word", "📝"),
        ("excel", "📊"),
        ("powerpoint", "📽"),
        ("archive", "📦"),
        // Digital files name their extension instead.
        ("doc", "📝"),
        ("xls", "📊"),
        ("ppt", "📽"),
        ("png", "🖼"),
        ("jp", "🖼"),
        ("zip", "📦"),
        ("rar", "📦"),
        ("7z", "📦"),
    ] {
        if icon.contains(part) {
            return emoji;
        }
    }
    "📎"
}

pub fn timings(preset: &Preset) -> HashMap<i64, (i64, i64)> {
    let time = preset
        .begin
        .split_once('T')
        .map(|(_, t)| t)
        .unwrap_or(&preset.begin);
    let mut parts = time.split(':');
    let mut minutes = parts
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
        * 60
        + parts
            .next()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
    let mut timings = HashMap::new();
    for (i, call) in preset.call_set.iter().enumerate() {
        // The website uses array positions; API PairNumber starts at zero.
        let number = i as i64 + 1;
        timings.insert(number, (minutes, minutes + call.duration));
        minutes += call.duration + call.r#break;
    }
    timings
}

pub fn schedule(
    day: &ScheduleDay,
    view: &View,
    refs: &ReferenceData,
    assets: &Assets,
    teacher: bool,
    is_personal: bool,
    now: DateTime<Tz>,
) -> String {
    let date = day_date(&day.date, now.timezone());
    let today = date == Some(now.date_naive());
    let label = date
        .map(|d| d.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| day.date.clone());
    let mut out = format!(
        "📅 {}{label}\n\n",
        if today {
            format!("{} - ", tr!(TODAY))
        } else {
            String::new()
        }
    );
    let subjects = visible_subjects_scoped(day, view, teacher, is_personal);
    let last = subjects
        .iter()
        .map(|s| s.pair)
        .max()
        .unwrap_or(0)
        .clamp(0, 100);
    if last == 0 {
        out.push_str(no_pairs_note(date, today));
        return out;
    }
    let mut buildings = HashSet::new();
    for s in &subjects {
        if let Some(h) = refs.halls.get(&s.lecture_hall) {
            let (_, b) = h.parts();
            if !b.is_empty() {
                buildings.insert(b);
            }
        }
    }
    let show_building = buildings.len() > 1;
    let times = refs
        .presets
        .get(&day.call_preset)
        .map(timings)
        .unwrap_or_default();
    for pair in 1..=last {
        let items: Vec<_> = subjects.iter().filter(|s| s.pair == pair).collect();
        let slot = times.get(&pair);
        let write_pair_header = |out: &mut String| {
            out.push_str(&tr!(PAIR, pair = pair));
            if let Some((start, end)) = slot {
                write!(out, " [{} {}]", end - start, tr!(MINUTE)).unwrap();
            }
        };
        if items.is_empty() {
            write_pair_header(&mut out);
            writeln!(out, " - {}", tr!(EMPTY)).unwrap();
            write_time(&mut out, slot, false, now);
            out.push('\n');
        }
        for s in items {
            write_pair_header(&mut out);
            if view.show_all
                && let Some(sub) = personal_subgroup(&s.subgroup)
            {
                write!(out, " [{}]", if sub == "left" { 1 } else { 2 }).unwrap();
            }
            writeln!(out, " - {}", s.discipline).unwrap();
            write_time(&mut out, slot, today, now);
            if let Some(t) = refs
                .types
                .get(&s.extra_data.lecture_type)
                .or_else(|| refs.types.get(&s.extended_data.pair_type))
            {
                writeln!(out, "{}", pair_type(t)).unwrap();
            }
            if !teacher {
                if s.appraisal != 0 || matches!(s.mark, 128 | 256) {
                    write!(out, "📊 {}: ", tr!(GRADE)).unwrap();
                    if s.appraisal != 0 {
                        write!(out, "{}", s.appraisal).unwrap();
                    }
                    if matches!(s.mark, 128 | 256) {
                        out.push_str(&mark(s.mark, &refs.absence));
                    }
                    out.push('\n');
                }
                if s.mark != 0 && !matches!(s.mark, 128 | 256) {
                    writeln!(out, "📊 {}: {}", tr!(MARK), mark(s.mark, &refs.absence)).unwrap();
                }
                if !s.teacher.is_empty() {
                    writeln!(out, "👤 {}", s.teacher).unwrap();
                }
            } else if !s.group.is_empty() {
                writeln!(out, "👥 {}: {}", tr!(GROUP), s.group).unwrap();
            }
            if s.extended_data.remote {
                writeln!(out, "🏫 {}: {}", tr!(ROOM), tr!(ONLINE)).unwrap();
            } else if s.lecture_hall > 0 || refs.halls.contains_key(&s.lecture_hall) {
                writeln!(
                    out,
                    "🏫 {}: {}",
                    tr!(ROOM),
                    refs.halls
                        .get(&s.lecture_hall)
                        .filter(|h| !h.number.is_empty())
                        .map(|h| h.display(show_building))
                        .unwrap_or_else(|| s.lecture_hall.to_string())
                )
                .unwrap();
            }
            let h = &s.extra_data.homework;
            for (label, value) in [(tr!(TASK), &h.task), (tr!(WEBINAR), &h.webinar)] {
                if let Some(value) = value.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    writeln!(out, "{label}: {value}").unwrap();
                }
            }
            let n = h.files.len();
            if n > 0 {
                let suffix = if n == 1
                    || (crate::i18n::current() == crate::i18n::Language::Ru
                        && n % 10 == 1
                        && n % 100 != 11)
                {
                    tr!(FILE_ONE)
                } else if (2..=4).contains(&(n % 10)) && !(10..20).contains(&(n % 100)) {
                    tr!(FILE_FEW)
                } else {
                    tr!(FILE_MANY)
                };
                writeln!(out, "📎 {n} {suffix}").unwrap();
                if n <= 20 {
                    for id in &h.files {
                        write_filename(&mut out, *id, assets);
                    }
                }
            }
            if !teacher
                && let Some(id) = assets
                    .submissions
                    .get(&s.extra_data.sheet)
                    .filter(|id| **id > 0)
            {
                writeln!(out, "📤 {}", tr!(SUBMISSION)).unwrap();
                write_filename(&mut out, *id, assets);
            }
            out.push('\n');
        }
    }
    out.trim_end().into()
}

/// A day for a shared chat (inline mode): no marks and no tasks (text, deadline, files),
/// only the timetable itself with webinar links; times and countdowns are as of sending.
pub fn shared_schedule(
    day: &ScheduleDay,
    view: &View,
    refs: &ReferenceData,
    now: DateTime<Tz>,
) -> String {
    let mut day = day.clone();
    for subject in &mut day.subjects {
        subject.appraisal = 0;
        subject.mark = 0;
        let homework = &mut subject.extra_data.homework;
        homework.task = None;
        homework.deadline = None;
        homework.files.clear();
    }
    schedule(&day, view, refs, &Assets::default(), false, false, now)
}

fn write_filename(out: &mut String, id: i64, assets: &Assets) {
    if let Some(doc) = assets.documents.get(&id) {
        writeln!(out, "  • {}", doc.caption).unwrap();
    }
}

fn write_time(out: &mut String, time: Option<&(i64, i64)>, today: bool, now: DateTime<Tz>) {
    let Some(&(start, end)) = time else { return };
    writeln!(
        out,
        "⏰ {:02}:{:02} - {:02}:{:02}",
        start / 60,
        start % 60,
        end / 60,
        end % 60
    )
    .unwrap();
    if today {
        let seconds = i64::from(now.num_seconds_from_midnight());
        if seconds > start * 60 && seconds < end * 60 {
            writeln!(
                out,
                "⏳ {}",
                tr!(
                    IN_PROGRESS,
                    elapsed = duration(seconds - start * 60),
                    remaining = duration(end * 60 - seconds)
                )
            )
            .unwrap();
        } else if seconds < start * 60 && start * 60 - seconds <= 3600 {
            writeln!(
                out,
                "⏳ {}",
                tr!(STARTS_IN, time = duration(start * 60 - seconds))
            )
            .unwrap();
        }
    }
}

/// Telegram counts message limits in UTF-16 units; never split a Unicode scalar.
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
