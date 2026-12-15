use super::*;

#[test]
fn keyboard_keeps_labels_order_and_callback_data() {
    Language::Ru.sync_scope(|| {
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
        false,
        true,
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
    assert_eq!(keyboard["inline_keyboard"][5][0]["callback_data"], "schedule:day:2026-09-01");
    assert_eq!(keyboard["inline_keyboard"].as_array().unwrap().len(), 7);
    for row in keyboard["inline_keyboard"].as_array().unwrap() {
        for button in row.as_array().unwrap() {
            assert!(button["callback_data"].as_str().unwrap().len() <= 64);
        }
    }
    });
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
    Language::Ru.sync_scope(|| {
        let account = account();
        let texts = [
            ktk_schedule::tr!(HELP).to_owned(),
            ktk_schedule::tr!(LOGIN_FIRST).to_owned(),
            ktk_schedule::tr!(LOGIN_AGAIN).to_owned(),
            ktk_schedule::tr!(LOGIN_USAGE).to_owned(),
            ktk_schedule::tr!(LOGIN_CANCELLED).to_owned(),
            ktk_schedule::tr!(LOGIN_REJECTED).to_owned(),
            ktk_schedule::tr!(SITE_DOWN).to_owned(),
            ktk_schedule::tr!(TOO_MANY_LOGINS).to_owned(),
            ktk_schedule::tr!(HELP_NOTIFICATIONS).to_owned(),
            ktk_schedule::tr!(LOGGED_OUT).to_owned(),
            ktk_schedule::tr!(PRIVATE_ONLY).to_owned(),
            ktk_schedule::tr!(FOREIGN_BUTTONS).to_owned(),
            ktk_schedule::tr!(STALE_MESSAGE).to_owned(),
            ktk_schedule::tr!(REQUEST_FAILED).to_owned(),
            ktk_schedule::tr!(SCHEDULE_FAILED).to_owned(),
            ktk_schedule::tr!(TIMEOUT).to_owned(),
            ktk_schedule::tr!(DATE_FORMAT).to_owned(),
            ktk_schedule::tr!(NOTIFY_SAVED, time = "07:30"),
            ktk_schedule::tr!(NOTIFY_OFF).to_owned(),
            ktk_schedule::tr!(GROUP_PROMPT).to_owned(),
            ktk_schedule::tr!(GROUP_FORMAT).to_owned(),
            ktk_schedule::tr!(UNKNOWN_COMMAND).to_owned(),
            ktk_schedule::tr!(NO_ACCESS).to_owned(),
            ktk_schedule::tr!(ANNOUNCE_HINT).to_owned(),
            ktk_schedule::tr!(ANNOUNCE_USAGE).to_owned(),
            ktk_schedule::tr!(NO_RECIPIENTS).to_owned(),
            ktk_schedule::tr!(NO_FILES).to_owned(),
            ktk_schedule::tr!(FILES_OFFLINE).to_owned(),
            ktk_schedule::tr!(NO_PAIRS_THIS_WEEK).to_owned(),
            ktk_schedule::tr!(STALE_SCHEDULE).to_owned(),
            render::signed_in(&account),
            render::announce_done(3, 1),
            render::file_failed("task.pdf"),
            render::no_pairs(NaiveDate::from_ymd_opt(2026, 9, 6).unwrap(), false),
            ktk_schedule::tr!(INLINE_LOGIN).to_owned(),
            render::shared_header(269, &View::own(&account, date())),
            render::inline_day(date(), true),
        ];
        let texts: Vec<String> = texts
            .into_iter()
            .chain(
                render::commands(true)
                    .iter()
                    .map(|(_, description)| description.to_string()),
            )
            .collect();
        for text in &texts {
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
    });
}

#[test]
fn sunday_without_classes_is_a_day_off() {
    Language::Ru.sync_scope(|| {
        let sunday = NaiveDate::from_ymd_opt(2026, 9, 6).unwrap();
        assert!(render::no_pairs(sunday, true).ends_with("Сегодня выходной."));
        assert!(render::no_pairs(sunday, false).ends_with("Пар нет, выходной."));
        let keyboard = serde_json::to_value(bot::schedule_keyboard(
            &[],
            &View::own(&account(), sunday),
            sunday,
            TZ,
            0,
            false,
            true,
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
    });
}
