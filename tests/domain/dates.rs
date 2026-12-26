use super::*;
use chrono::Datelike;

#[test]
fn dates_and_academic_weeks_match_the_existing_interface() {
    for input in ["01.09", "1.9", "01.09.2026", "2026-09-01", ""] {
        assert_eq!(parse_date(input, date()).unwrap(), date());
    }
    assert!(parse_date("31.02", date()).is_err());
    // The week of September 1st 2026 starts on August 31st but belongs to 2026/27.
    assert_eq!(
        academic_year_start(NaiveDate::from_ymd_opt(2026, 9, 3).unwrap()).year(),
        2026
    );
    assert_eq!(
        academic_year_start(NaiveDate::from_ymd_opt(2026, 8, 28).unwrap()).year(),
        2025
    );
    assert_eq!(
        render::week_label(date()),
        "Неделя 1 (с 31 августа по 05 сентября)"
    );
    assert_eq!(
        week_millis(date(), TZ).unwrap(),
        TZ.with_ymd_and_hms(2026, 8, 31, 6, 0, 0)
            .unwrap()
            .timestamp_millis()
    );
    assert_eq!(day_date("2026-08-31T22:00:00Z", TZ), Some(date()));
}

#[test]
fn dates_far_from_today_are_rejected_and_week_labels_never_panic() {
    // Chrono accepts signed and two-digit years.
    for input in ["01.01.-262144", "01.09.26", "2040-01-01", "31.12.262143"] {
        assert!(parse_date(input, date()).is_err(), "{input}");
    }
    assert!(parse_date("2035-01-01", date()).is_ok());
    assert!(within_reach(shift(date(), 3650).unwrap(), date()));
    assert!(!within_reach(shift(date(), -3651).unwrap(), date()));
    for extreme in [NaiveDate::MIN, NaiveDate::MAX] {
        assert!(render::week_label(extreme).starts_with("Неделя "));
    }
}

#[test]
fn notifications_catch_up_for_thirty_minutes() {
    let time = |h, m, s| chrono::NaiveTime::from_hms_opt(h, m, s).unwrap();
    let target = time(7, 30, 0);
    assert!(!notification_due(time(7, 29, 59), target));
    assert!(notification_due(time(7, 30, 0), target));
    assert!(notification_due(time(8, 0, 0), target));
    assert!(!notification_due(time(8, 0, 1), target));
}

#[test]
fn week_start_and_lesson_date_follow_the_selected_timezone() {
    for zone in [
        TZ,
        chrono_tz::Europe::Moscow,
        chrono_tz::America::New_York,
        chrono_tz::UTC,
    ] {
        let monday = zone.with_ymd_and_hms(2026, 8, 31, 6, 0, 0).unwrap();
        assert_eq!(
            week_millis(date(), zone).unwrap(),
            monday.timestamp_millis()
        );
        assert_eq!(
            day_date(&monday.to_rfc3339(), zone),
            Some(monday.date_naive())
        );
    }
}
