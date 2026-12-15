use chrono::{NaiveDate, TimeZone};
use chrono_tz::Asia::Yekaterinburg as TZ;
use ktk_schedule::{
    app::notification_due,
    config::Config,
    i18n::Language,
    model::*,
    render::{self, Assets},
    storage::Account,
    telegram as bot,
};
use serde_json::{Value, json};
use std::collections::HashMap;

fn account() -> Account {
    Account {
        id: 42,
        group_id: 269,
        personal_subgroup: "left".into(),
        subgroup: "left".into(),
        show_all: false,
        teacher_hash: String::new(),
        notify: false,
        notify_minute: None,
    }
}
fn date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, 1).unwrap()
}

mod dates;
mod language;
mod rendering;
mod schedule;
mod seroval;
mod telegram;

#[test]
fn invalid_configuration_fails_before_network_requests() {
    let mut values = HashMap::from([
        ("BOT_TOKEN", "123456:TEST"),
        ("CREDENTIALS_SECRET", "01234567890123456789012345678901"),
    ]);
    assert!(Config::from_values(|k| values.get(k).map(|v| v.to_string())).is_ok());
    for (key, value) in [
        ("NOTIFY_TIME", "25:00"),
        ("TIMEZONE", "Nowhere"),
        ("DEFAULT_SUBGROUP", "3"),
        ("DEFAULT_GROUP_ID", "-1"),
        ("KTK_BASE_URL", "file:///tmp"),
        ("KTK_BASE_URL", "http://ktk.education-system.ru/"),
        ("KTK_BASE_URL", "http://127.0.0.1/"),
        (
            "KTK_BASE_URL",
            "https://user:password@ktk.education-system.ru/",
        ),
        ("BOT_TOKEN", "invalid"),
    ] {
        let previous = values.insert(key, value);
        assert!(
            Config::from_values(|k| values.get(k).map(|v| v.to_string())).is_err(),
            "{key}"
        );
        if let Some(previous) = previous {
            values.insert(key, previous);
        } else {
            values.remove(key);
        }
    }
}

#[test]
fn cached_attachments_require_positive_file_ids() {
    let homework: Homework = serde_json::from_value(json!({"Files":[101,102]})).unwrap();
    assert_eq!(homework.files, [101, 102]);
    for invalid in [json!([0]), json!([-1]), json!([{"id":10}]), json!([[10]])] {
        assert!(serde_json::from_value::<Homework>(json!({"Files":invalid})).is_err());
    }
}

#[test]
fn attachment_limits_apply_to_cached_files_and_downloads() {
    let accepted = json!({"Files":(1..=MAX_ATTACHMENTS).collect::<Vec<_>>()});
    assert_eq!(
        serde_json::from_value::<Homework>(accepted)
            .unwrap()
            .files
            .len(),
        MAX_ATTACHMENTS
    );
    let huge = json!({"Files":vec![1; MAX_ATTACHMENTS + 1]});
    assert!(serde_json::from_value::<Homework>(huge).is_err());
    assert_eq!(limited_file_ids([3, 1, 3, 2, 0, -1]).unwrap(), [1, 2, 3]);
    assert!(limited_file_ids(1..=MAX_ATTACHMENTS as i64 + 1).is_err());
}
