use super::*;

#[test]
fn week_picker_keeps_page_directions() {
    let keyboard = bot::week_keyboard(&View::own(&account(), date()), TZ).unwrap();
    let row = &serde_json::to_value(keyboard).unwrap()["inline_keyboard"][0];
    assert_eq!(
        row[0],
        json!({"text":"⬅️","callback_data":"schedule:week:page:-1"})
    );
    assert_eq!(
        row[2],
        json!({"text":"➡️","callback_data":"schedule:week:page:1"})
    );
}

#[test]
fn keyboard_keeps_labels_order_and_callback_data() {
    let days: Vec<ScheduleDay> = serde_json::from_value(json!([
        {"Date":"2026-09-01","Subjects":[{"Discipline":"Math","Pair":1}]},
        {"Date":"2026-09-02"}
    ]))
    .unwrap();
    let keyboard = serde_json::to_value(bot::schedule_keyboard(
        &days,
        &View::own(&account(), date()),
        date(),
        TZ,
        2,
        &account(),
    ))
    .unwrap();
    assert_eq!(
        keyboard["inline_keyboard"][0],
        json!([
            {"text":"⬅️ неделя","callback_data":"schedule:week:prev"},
            {"text":"Неделя 1 (с 31 августа по 05 сентября)","callback_data":"schedule:week:select"},
            {"text":"неделя ➡️","callback_data":"schedule:week:next"}
        ])
    );
    assert_eq!(
        keyboard["inline_keyboard"][1][1],
        json!({"text":"Обновить","callback_data":"schedule:refresh"})
    );
    assert_eq!(keyboard["inline_keyboard"][3][0]["text"], "✅ 1 подгруппа");
    assert_eq!(
        keyboard["inline_keyboard"][4][0]["text"],
        "Скачать файлы (2)"
    );
    assert_eq!(keyboard["inline_keyboard"][5][0]["text"], "✅ Вт 01.09");
    assert_eq!(
        keyboard["inline_keyboard"][5][0]["callback_data"],
        "schedule:day:2026-09-01"
    );
    assert_eq!(keyboard["inline_keyboard"].as_array().unwrap().len(), 7);
    for row in keyboard["inline_keyboard"].as_array().unwrap() {
        for button in row.as_array().unwrap() {
            assert!(button["callback_data"].as_str().unwrap().len() <= 64);
        }
    }
}

#[test]
fn inline_queries_name_a_group_subgroup_and_date() {
    use bot::{InlineRequest, InlineSubgroup, inline_request};
    let request = |group, subgroup, date| {
        Some(InlineRequest {
            group,
            subgroup,
            date,
        })
    };
    let sept_5 = NaiveDate::from_ymd_opt(2026, 9, 5);
    assert_eq!(
        inline_request("369", date()),
        request(Some(369), InlineSubgroup::Both, None)
    );
    for query in ["369 1", " 369  первая ", "369 1 подгруппа", "369 left"] {
        assert_eq!(
            inline_request(query, date()),
            request(Some(369), InlineSubgroup::One("left"), None),
            "{query}"
        );
    }
    assert_eq!(
        inline_request("369 2 05.09", date()),
        request(Some(369), InlineSubgroup::One("right"), sept_5)
    );
    assert_eq!(
        inline_request("369 Обе", date()),
        request(Some(369), InlineSubgroup::Both, None)
    );
    assert_eq!(
        inline_request("", date()),
        request(None, InlineSubgroup::Own, None)
    );
    assert_eq!(
        inline_request("05.09", date()),
        request(None, InlineSubgroup::Own, sept_5)
    );
    // Weekdays are relative to Tuesday, September 1.
    let day = |d| NaiveDate::from_ymd_opt(2026, 9, d);
    for (word, expected) in [
        ("вт", day(1)),
        ("сегодня", day(1)),
        ("завтра", day(2)),
        ("Ср", day(2)),
        ("чт", day(3)),
        ("четверг", day(3)),
        ("Пт.", day(4)),
        ("пят", day(4)),
        ("сб", day(5)),
        ("вс", day(6)),
        ("пн", day(7)),
        ("понедельник", day(7)),
        ("послезавтра", day(3)),
    ] {
        assert_eq!(parse_day(word, date()), expected, "{word}");
    }
    for word in ["п", "чет1", "вторая", "все", "01.09"] {
        assert_eq!(parse_day(word, date()), None, "{word}");
    }
    assert_eq!(
        inline_request("369 1 чт", date()),
        request(Some(369), InlineSubgroup::One("left"), day(3))
    );
    assert_eq!(
        inline_request("369 обе завтра", date()),
        request(Some(369), InlineSubgroup::Both, day(2))
    );
    // The ordinal selects a subgroup.
    assert_eq!(
        inline_request("369 вторая", date()),
        request(Some(369), InlineSubgroup::One("right"), None)
    );
    assert_eq!(
        inline_request("пятница", date()),
        request(None, InlineSubgroup::Own, day(4))
    );
    for query in ["0", "100001", "-5", "369 3", "369 abc", "369 31.02", "abc"] {
        assert_eq!(inline_request(query, date()), None, "{query}");
    }
}

#[test]
fn bot_texts_stay_short_neutral_and_free_of_promotion() {
    use ktk_schedule::messages::*;
    let account = account();
    let replies = [
        HELP,
        LOGIN_FIRST,
        LOGIN_AGAIN,
        LOGIN_USAGE,
        LOGIN_CANCELLED,
        LOGIN_REJECTED,
        SITE_DOWN,
        TOO_MANY_LOGINS,
        HELP_NOTIFICATIONS,
        LOGGED_OUT,
        PRIVATE_ONLY,
        FOREIGN_BUTTONS,
        STALE_MESSAGE,
        REQUEST_FAILED,
        SCHEDULE_FAILED,
        TIMEOUT,
        DATE_FORMAT,
        NOTIFY_OFF,
        GROUP_PROMPT,
        GROUP_FORMAT,
        UNKNOWN_COMMAND,
        NO_ACCESS,
        ANNOUNCE_HINT,
        ANNOUNCE_USAGE,
        NO_RECIPIENTS,
        NO_FILES,
        FILES_OFFLINE,
        NO_PAIRS_THIS_WEEK,
        STALE_SCHEDULE,
        INLINE_LOGIN,
    ];
    let examples = [
        notify_saved("07:30"),
        render::signed_in(&account),
        render::announce_done(3, 1),
        render::file_failed("task.pdf"),
        render::no_pairs(NaiveDate::from_ymd_opt(2026, 9, 6).unwrap(), false),
        render::shared_header(269, &View::own(&account, date())),
        render::inline_day(date(), true),
    ];
    let commands = render::commands(true).into_iter().map(|(_, text)| text);
    for text in replies
        .into_iter()
        .chain(examples.iter().map(String::as_str))
        .chain(commands)
    {
        let lower = format!(" {} ", text.to_lowercase());
        for word in [
            "привет",
            "доброе утро",
            "пожалуйста",
            "напиши",
            "попробуй",
            "введите",
            "используй",
            "рекоменд",
            "совет",
            " ты ",
            " вы ",
            " ваш",
            " твой",
            "💡",
            "👉",
        ] {
            assert!(!lower.contains(word), "{text:?} contains {word:?}");
        }
        assert!(text.chars().count() <= 220, "too long: {text}");
    }
}

#[test]
fn sunday_without_classes_is_a_day_off() {
    let sunday = NaiveDate::from_ymd_opt(2026, 9, 6).unwrap();
    assert!(render::no_pairs(sunday, true).ends_with("Сегодня выходной."));
    assert!(render::no_pairs(sunday, false).ends_with("Пар нет, выходной."));
    let keyboard = serde_json::to_value(bot::schedule_keyboard(
        &[],
        &View::own(&account(), sunday),
        sunday,
        TZ,
        0,
        &account(),
    ))
    .unwrap();
    assert_eq!(
        keyboard["inline_keyboard"][1],
        json!([
            {"text":"⬅️","callback_data":"schedule:prev"},
            {"text":"Обновить","callback_data":"schedule:refresh"},
            {"text":"➡️","callback_data":"schedule:next"}
        ])
    );
}
