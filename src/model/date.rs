//! Local calendar arithmetic for commands, academic weeks and navigation buttons.

use super::*;

/// A timetable week identified by its Monday.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Week {
    pub start: NaiveDate,
}

impl Week {
    /// Normalize any date to the beginning of its week.
    pub fn new(date: NaiveDate) -> Self {
        Self {
            start: week_start(date),
        }
    }
}

/// Academic week 1 contains September 1.
pub fn academic_year_start(date: NaiveDate) -> NaiveDate {
    let start = week_start(date);
    let first_week = |year| NaiveDate::from_ymd_opt(year, 9, 1).map(week_start);
    first_week(start.year())
        .filter(|first| *first <= start)
        .or_else(|| first_week(start.year() - 1))
        .unwrap_or(start)
}

/// Maximum distance from today for commands and navigation.
pub const MAX_DAYS_FROM_TODAY: i64 = 3650;

/// Apply the same navigation horizon to typed dates and button callbacks.
pub fn within_reach(date: NaiveDate, today: NaiveDate) -> bool {
    (date - today).num_days().abs() <= MAX_DAYS_FROM_TODAY
}

/// Subtract the weekday offset, retaining the original date at the calendar boundary.
pub fn week_start(date: NaiveDate) -> NaiveDate {
    date.checked_sub_days(Days::new(date.weekday().num_days_from_monday().into()))
        .unwrap_or(date)
}

/// Move by a signed number of calendar days, returning an error on overflow.
pub fn shift(date: NaiveDate, delta: i64) -> Result<NaiveDate> {
    let days = Days::new(delta.unsigned_abs());
    if delta >= 0 {
        date.checked_add_days(days)
    } else {
        date.checked_sub_days(days)
    }
    .ok_or_else(|| anyhow::anyhow!("date out of range"))
}

/// Encode the week's Monday at 06:00 local time for the week picker.
pub fn week_millis(date: NaiveDate, tz: Tz) -> Result<i64> {
    Ok(tz
        .from_local_datetime(&week_start(date).and_hms_opt(6, 0, 0).unwrap())
        .earliest()
        .ok_or_else(|| anyhow::anyhow!("invalid local week start"))?
        .timestamp_millis())
}

/// Convert a timestamp to local time or read the date prefix of an unzoned value.
pub fn day_date(raw: &str, tz: Tz) -> Option<NaiveDate> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&tz).date_naive())
        .ok()
        .or_else(|| {
            raw.get(..10)
                .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        })
}

/// Parse an ISO or dotted date. An empty argument means today and a missing year defaults to this year.
pub fn parse_date(raw: &str, today: NaiveDate) -> Result<NaiveDate> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(today);
    }
    let date = match ["%Y-%m-%d", "%d.%m.%Y"]
        .into_iter()
        .find_map(|format| NaiveDate::parse_from_str(raw, format).ok())
    {
        Some(date) => date,
        None => NaiveDate::parse_from_str(&format!("{raw}.{}", today.year()), "%d.%m.%Y")?,
    };
    // Chrono accepts signed and two-digit years.
    ensure!(within_reach(date, today), "date is too far from today");
    Ok(date)
}

/// Resolve relative dates and weekday names, including today.
pub fn parse_day(raw: &str, today: NaiveDate) -> Option<NaiveDate> {
    const WEEKDAYS: [(&str, &str); 7] = [
        ("пн", "понедельник"),
        ("вт", "вторник"),
        ("ср", "среда"),
        ("чт", "четверг"),
        ("пт", "пятница"),
        ("сб", "суббота"),
        ("вс", "воскресенье"),
    ];
    let word = raw.trim().trim_end_matches('.').to_lowercase();
    let ahead = match word.as_str() {
        "сегодня" | "today" => 0,
        "завтра" | "tomorrow" => 1,
        "послезавтра" => 2,
        _ => {
            let weekday = WEEKDAYS
                .iter()
                .position(|(short, full)| {
                    word == *short || (word.chars().count() >= 3 && full.starts_with(&word))
                })
                .or_else(|| {
                    word.parse::<chrono::Weekday>()
                        .ok()
                        .map(|day| day.num_days_from_monday() as usize)
                })?;
            (weekday as u32 + 7 - today.weekday().num_days_from_monday()) % 7
        }
    };
    today.checked_add_days(Days::new(ahead.into()))
}
