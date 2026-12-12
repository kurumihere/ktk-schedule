use super::*;

/// The week a request is about: its Monday, and the Monday 06:00 local timestamp the legacy
/// API expects (`week_millis`). Both come from the configured `TIMEZONE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Week {
    pub start: NaiveDate,
    pub millis: i64,
}

impl Week {
    pub fn new(date: NaiveDate, tz: Tz) -> Result<Self> {
        Ok(Self {
            start: week_start(date),
            millis: week_millis(date, tz)?,
        })
    }

    /// Academic year the week belongs to (the year of its September 1st).
    pub fn academic_year(self) -> i32 {
        academic_year_start(self.start).year()
    }
}

/// Monday of week 1 of the academic year containing `date`; week 1 contains September 1st.
/// Total for every `NaiveDate`, including the extremes chrono can represent.
pub fn academic_year_start(date: NaiveDate) -> NaiveDate {
    let start = week_start(date);
    let first_week = |year| NaiveDate::from_ymd_opt(year, 9, 1).map(week_start);
    first_week(start.year())
        .filter(|first| *first <= start)
        .or_else(|| first_week(start.year() - 1))
        .unwrap_or(start)
}

/// User-selected dates (commands and week buttons) stay within ten years of today:
/// nothing useful lies further away, and extreme years are not worth a Workspace request.
pub const MAX_DAYS_FROM_TODAY: i64 = 3650;

pub fn within_reach(date: NaiveDate, today: NaiveDate) -> bool {
    (date - today).num_days().abs() <= MAX_DAYS_FROM_TODAY
}

pub fn week_start(date: NaiveDate) -> NaiveDate {
    date.checked_sub_days(Days::new(date.weekday().num_days_from_monday().into()))
        .unwrap_or(date)
}

pub fn shift(date: NaiveDate, delta: i64) -> Result<NaiveDate> {
    let days = Days::new(delta.unsigned_abs());
    if delta >= 0 {
        date.checked_add_days(days)
    } else {
        date.checked_sub_days(days)
    }
    .ok_or_else(|| anyhow::anyhow!("date out of range"))
}

pub fn week_millis(date: NaiveDate, tz: Tz) -> Result<i64> {
    Ok(tz
        .from_local_datetime(&week_start(date).and_hms_opt(6, 0, 0).unwrap())
        .earliest()
        .ok_or_else(|| anyhow::anyhow!("invalid local week start"))?
        .timestamp_millis())
}

pub fn day_date(raw: &str, tz: Tz) -> Option<NaiveDate> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&tz).date_naive())
        .ok()
        .or_else(|| {
            raw.get(..10)
                .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        })
}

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
    // `%Y` also accepts "26" or "-262144"; such dates are typos and must not reach rendering.
    ensure!(within_reach(date, today), "date is too far from today");
    Ok(date)
}

/// A day by name: "сегодня", "завтра", "послезавтра", or a weekday ("чт", "пятница", "пон.")
/// as its next occurrence from `today` on, today included.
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
