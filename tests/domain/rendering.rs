use super::*;

#[test]
fn invalid_bell_times_do_not_invent_midnight_or_overflow() {
    let (_, mut refs) = digital_week(&json!({
        "days": [], "callPresets": [{"id": 1, "steps": [
            {"position":0,"duration":45,"breakDuration":10},
            {"position":i64::MAX,"duration":i64::MAX,"breakDuration":0}
        ]}]
    }))
    .unwrap();
    let mut preset = refs.presets.remove(&1).unwrap();
    assert_eq!(preset.call_set[1].pair_number, 2);
    for begin in ["", "25:00", "08:60", "broken", "9223372036854775807:00"] {
        preset.begin = begin.into();
        assert!(render::timings(&preset).is_empty(), "{begin:?}");
    }
    preset.begin = "08:00".into();
    let first = HashMap::from([(1, (480, 525))]);
    assert_eq!(render::timings(&preset), first);
    preset.call_set[1].duration = 45;
    preset.call_set[0].r#break = i64::MAX;
    assert_eq!(render::timings(&preset), first);
}

#[test]
fn zero_based_calls_match_website_times_and_durations() {
    let preset: Preset = serde_json::from_value(json!({
        "ID": 21, "Begin": "0000-01-01T08:00:00Z", "CallSet": [
            {"PairNumber":0,"Duration":45,"Break":10},
            {"PairNumber":1,"Duration":70,"Break":10},
            {"PairNumber":2,"Duration":70,"Break":30},
            {"PairNumber":3,"Duration":70,"Break":10},
            {"PairNumber":4,"Duration":30,"Break":10},
            {"PairNumber":5,"Duration":70,"Break":20}
        ]
    }))
    .unwrap();
    assert_eq!(
        render::timings(&preset),
        HashMap::from([
            (1, (480, 525)),
            (2, (535, 605)),
            (3, (615, 685)),
            (4, (715, 785)),
            (5, (795, 825)),
            (6, (835, 905))
        ])
    );
    let day: ScheduleDay = serde_json::from_value(json!({
        "Date":"2026-09-07", "CallPreset":21, "Subjects":[
            {"Pair":2,"Discipline":"Second"},
            {"Pair":3,"Discipline":"Third"},
            {"Pair":4,"Discipline":"Fourth"},
            {"Pair":5,"Discipline":"Fifth"}
        ]
    }))
    .unwrap();
    let refs = ReferenceData {
        presets: HashMap::from([(21, preset)]),
        ..Default::default()
    };
    let at = |hour, minute, second| {
        let now = TZ
            .with_ymd_and_hms(2026, 9, 7, hour, minute, second)
            .unwrap();
        render::schedule(
            &day,
            &View::own(&account(), now.date_naive()),
            &refs,
            &Assets::default(),
            false,
            false,
            now,
        )
    };
    assert!(at(8, 54, 59).contains("2-я пара начнётся через 1 мин"));
    assert!(at(8, 55, 0).contains("Идёт 2-я пара, осталось 1 ч 10 мин"));
    assert!(at(10, 4, 59).contains("Идёт 2-я пара, осталось 1 мин"));
    assert!(at(10, 5, 0).contains("3-я пара начнётся через 10 мин"));
    assert!(at(13, 45, 0).contains("Занятия закончились"));
    let text = at(9, 0, 0);
    assert!(text.starts_with("Сегодня | 07.09.2026\n4 пары | 08:55 - 13:45\nИдёт 2-я пара, осталось 1 ч 5 мин\nСледующая пара в 10:15\n\n2 пара"));
    for expected in [
        "2 пара [70 мин] | Second\n08:55 - 10:05",
        "3 пара [70 мин] | Third\n10:15 - 11:25",
        "4 пара [70 мин] | Fourth\n11:55 - 13:05",
        "5 пара [30 мин] | Fifth\n13:15 - 13:45",
    ] {
        assert!(text.contains(expected), "missing: {expected}\n{text}");
    }
}

#[test]
fn student_schedule_text_is_preserved() {
    let day: ScheduleDay = serde_json::from_value(json!({"Date":"2026-09-01T00:00:00Z", "CallPreset":1,"MaxPair":6,"Subjects":[{"Pair":1,"Discipline":"Математика","Teacher":"Иванов И. И.","Group":"269","LectureHall":42,"ExtendedData":{"PairType":5},"Appraisal":5,"Mark":128,"ExtraData":{"Sheet":7,"Homework":{"Task":" Решить пример ","Webinar":" https://example.test/lesson ","Files":[10]}}}]})).unwrap();
    let refs = ReferenceData {
        types: HashMap::from([(
            5,
            PairType {
                id: 5,
                name: "Практическое занятие".into(),
            },
        )]),
        halls: HashMap::from([(
            42,
            Hall {
                id: 42,
                number: "301".into(),
                ..Default::default()
            },
        )]),
        presets: HashMap::from([(
            1,
            Preset {
                id: 1,
                begin: "1970-01-01T08:00:00Z".into(),
                call_set: vec![Call {
                    duration: 90,
                    r#break: 10,
                    pair_number: 1,
                }],
            },
        )]),
    };

    let assets = Assets {
        documents: HashMap::from([(
            10,
            Document {
                id: 10,
                caption: "task.pdf".into(),
            },
        )]),
    };
    let text = render::schedule(
        &day,
        &View::own(&account(), date()),
        &refs,
        &assets,
        false,
        false,
        TZ.with_ymd_and_hms(2026, 9, 1, 8, 30, 0).unwrap(),
    );
    assert_eq!(
        text,
        "Сегодня | 01.09.2026\n1 пара | 08:00 - 09:30\nИдёт 1-я пара, осталось 1 ч\n\n1 пара [90 мин] | Математика [ ПЗ ]\n08:00 - 09:30\nОценка: 5+\nИванов И. И.\nКабинет: 301\nЗадание: Решить пример\nВебинар: https://example.test/lesson\n1 файл\n- task.pdf"
    );
}

#[test]
fn teacher_output_omits_personal_grades() {
    let day: ScheduleDay = serde_json::from_value(json!({"Date":"2026-09-01","Subjects":[{"Pair":2,"Discipline":"Math","Teacher":"Other","Group":"269","LectureHall":3,"Appraisal":5,"Mark":16,"ExtraData":{"Sheet":7}}]})).unwrap();
    let text = render::schedule(
        &day,
        &View::own(&account(), date()),
        &ReferenceData::default(),
        &Assets::default(),
        true,
        false,
        TZ.with_ymd_and_hms(2026, 9, 2, 12, 0, 0).unwrap(),
    );
    assert_eq!(
        text,
        "01.09.2026\n1 пара\n\n2 пара | Math\nГруппа: 269\nКабинет: 3"
    );
}

#[test]
fn shared_timetables_drop_marks_and_tasks_but_keep_live_times() {
    let day: ScheduleDay = serde_json::from_value(json!({
        "Date":"2026-09-01T00:00:00Z","CallPreset":1,
        "Subjects":[{"Pair":1,"Discipline":"Math","Appraisal":5,"Mark":2,"Teacher":"Иванов",
            "ExtraData":{"Homework":{"Task":"Прочитать §3","Deadline":"2026-09-04","Webinar":"https://meet.example/1","Files":[7]}}}]
    }))
    .unwrap();
    let mut refs = ReferenceData::default();
    let preset: Preset = serde_json::from_value(json!({"ID":1,"Begin":"1970-01-01T08:00:00Z","CallSet":[{"PairNumber":1,"Duration":90,"Break":10}]})).unwrap();
    refs.presets.insert(1, preset);
    let mut view = View::own(&account(), date());
    view.group = Some(270);
    let now = TZ.with_ymd_and_hms(2026, 9, 1, 8, 30, 0).unwrap();
    let text = render::shared_schedule(&day, &view, &refs, now);
    assert!(
        text.starts_with(
            "Сегодня | 01.09.2026\n1 пара | 08:00 - 09:30\nИдёт 1-я пара, осталось 1 ч\n\n1 пара"
        ),
        "{text}"
    );
    assert!(text.contains("Идёт"), "{text}");
    assert!(text.contains("Вебинар: https://meet.example/1"));
    for hidden in [
        "Оценка",
        "Отметка",
        "Задание",
        "Срок сдачи",
        "04.09.2026",
        "1 файл",
    ] {
        assert!(!text.contains(hidden), "{hidden} in {text}");
    }
    let own = render::schedule(&day, &view, &refs, &Assets::default(), false, false, now);
    assert!(own.contains("Оценка: 5") && own.contains("Задание: Прочитать §3"));
    assert!(own.contains("Срок сдачи: 04.09.2026"));
    assert_eq!(render::inline_title(270, &view), "Группа 270 | 1 подгруппа");
    view.show_all = true;
    assert_eq!(
        render::inline_title(270, &view),
        "Группа 270 | обе подгруппы"
    );
    assert_eq!(render::inline_day(date(), false), "Вт 01.09");
    assert_eq!(render::inline_day(date(), true), "Сегодня | Вт 01.09");
}

#[test]
fn messages_handle_unicode_limits() {
    let long = "🦀".repeat(3000);
    let result = render::fit_text(&long, 4096);
    assert!(result.encode_utf16().count() <= 4096);
    assert!(result.ends_with('…'));
    assert_eq!(render::fit_text("Привет!", 4096), "Привет!");
}

#[test]
fn building_short_code_is_only_shown_when_multiple_buildings_exist_in_the_day() {
    let day_single: ScheduleDay = serde_json::from_value(json!({
        "Date": "2026-10-27T00:00:00Z",
        "CallPreset": 1,
        "MaxPair": 3,
        "Subjects": [
            {
                "Pair": 1,
                "Discipline": "Дистанционная пара",
                "Teacher": "Преподаватель 1",
                "LectureHall": 334,
                "Subgroup": "middle"
            },
            {
                "Pair": 2,
                "Discipline": "АСОС",
                "Teacher": "Преподаватель 2",
                "LectureHall": 310,
                "Subgroup": "middle"
            },
            {
                "Pair": 3,
                "Discipline": "ПОКС",
                "Teacher": "Преподаватель 3",
                "LectureHall": 389,
                "Subgroup": "middle"
            }
        ]
    }))
    .unwrap();

    let day_multi: ScheduleDay = serde_json::from_value(json!({
        "Date": "2026-10-26T00:00:00Z",
        "CallPreset": 1,
        "MaxPair": 3,
        "Subjects": [
            {
                "Pair": 2,
                "Discipline": "Ин. язык",
                "Teacher": "Преподаватель 1",
                "LectureHall": 389,
                "Subgroup": "left"
            },
            {
                "Pair": 3,
                "Discipline": "ОБП",
                "Teacher": "Преподаватель 2",
                "LectureHall": 325,
                "Subgroup": "middle"
            }
        ]
    }))
    .unwrap();

    let refs = ReferenceData {
        halls: HashMap::from([
            (
                310,
                Hall {
                    id: 310,
                    number: "15".into(),
                    building: "IT".into(),
                },
            ),
            (
                389,
                Hall {
                    id: 389,
                    number: "18А".into(),
                    building: "IT".into(),
                },
            ),
            (
                325,
                Hall {
                    id: 325,
                    number: "205".into(),
                    building: "АиВТ-1".into(),
                },
            ),
            (
                334,
                Hall {
                    id: 334,
                    number: "Дистанционно".into(),
                    building: "".into(),
                },
            ),
        ]),
        ..Default::default()
    };

    let text_single = render::schedule(
        &day_single,
        &View::own(&account(), date()),
        &refs,
        &Assets::default(),
        false,
        false,
        TZ.with_ymd_and_hms(2026, 10, 27, 8, 0, 0).unwrap(),
    );
    assert!(text_single.contains("Кабинет: Дистанционно"));
    assert!(text_single.contains("Кабинет: 15"));
    assert!(text_single.contains("Кабинет: 18А"));
    assert!(!text_single.contains("(IT)"));

    let text_multi = render::schedule(
        &day_multi,
        &View::own(&account(), date()),
        &refs,
        &Assets::default(),
        false,
        false,
        TZ.with_ymd_and_hms(2026, 10, 26, 8, 0, 0).unwrap(),
    );
    assert!(text_multi.contains("Кабинет: 18А (IT)"));
    assert!(text_multi.contains("Кабинет: 205 (АиВТ-1)"));
}

#[test]
fn multiline_tasks_and_deadlines_use_the_schedule_timezone() {
    let day: ScheduleDay = serde_json::from_value(json!({
        "Date":"2026-09-01", "Subjects":[{"Pair":1, "Discipline":"Math",
            "ExtraData":{"Homework":{"Task":"1. Read\n2. Write","Deadline":"2026-09-01T22:30:00Z"}}}]
    })).unwrap();
    let tz = chrono_tz::Asia::Yekaterinburg;
    let text = render::schedule(
        &day,
        &View::own(&account(), date()),
        &ReferenceData::default(),
        &Assets::default(),
        false,
        true,
        tz.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap(),
    );
    assert!(
        text.contains("Задание:\n1. Read\n2. Write\nСрок сдачи: 02.09.2026 03:30"),
        "{text}"
    );
}

#[test]
fn gaps_follow_visible_pairs_and_include_breaks_between_classes() {
    let day: ScheduleDay = serde_json::from_value(json!({
        "Date":"2026-09-01", "CallPreset":1, "Subjects":[
            {"Pair":4,"Discipline":"Math"},
            {"Pair":2,"Subgroup":"right","Discipline":"History"},
            {"Pair":1,"Subgroup":"right","Discipline":"Chemistry"},
            {"Pair":1,"Discipline":"Physics"}
        ]
    }))
    .unwrap();
    let mut view = View::own(&account(), date());
    view.subgroup = "left".into();
    let now = TZ.with_ymd_and_hms(2026, 9, 2, 12, 0, 0).unwrap();
    let mut refs = ReferenceData::default();
    let no_times = render::shared_schedule(&day, &view, &refs, now);
    assert_eq!(
        no_times,
        "01.09.2026\n2 пары\n\n1 пара | Physics\n\nОкно | пары 2 - 3\n\n4 пара | Math"
    );
    refs.presets.insert(
        1,
        Preset {
            id: 1,
            begin: "08:00".into(),
            call_set: vec![
                Call {
                    duration: 90,
                    r#break: 10,
                    ..Default::default()
                };
                4
            ],
        },
    );
    let text = render::shared_schedule(&day, &view, &refs, now);
    assert!(
        text.contains("Окно | пары 2 - 3\n09:30 - 13:00 | 3 ч 30 мин"),
        "{text}"
    );
    let during_gap = TZ.with_ymd_and_hms(2026, 9, 1, 10, 0, 0).unwrap();
    let status = render::shared_schedule(&day, &view, &refs, during_gap);
    assert!(status.contains("2 пары | 08:00 - 14:30\n4-я пара начнётся через 3 ч"));
    view.show_all = true;
    let text = render::shared_schedule(&day, &view, &refs, now);
    assert!(
        text.contains("Окно | 3 пара\n11:10 - 13:00 | 1 ч 50 мин"),
        "{text}"
    );
    assert_eq!(text.matches("Окно").count(), 1);
    assert!(text.starts_with("01.09.2026\n3 пары | 08:00 - 14:30\n\n"));
}

#[test]
fn lesson_type_prefers_reference_name_and_falls_back_to_billing_type() {
    let (days, refs) = digital_week(&json!({
        "references": {"pairTypes": [
            {"id":"5","name":"Лекция","billingType":"Theoretical"},
            {"id":6,"name":" ","billingType":"Practice"}
        ]},
        "days":[{"date":"2026-09-01","pages":[{"pairs":[
            {"pairNumber":1,"lesson":{"disciplineShortName":"МДК.01.02 A","pairTypeId":"5","billingType":"Theoretical"}},
            {"pairNumber":2,"lesson":{"disciplineShortName":"B","pairTypeId":6}},
            {"pairNumber":3,"lesson":{"disciplineShortName":"C","billingType":"IndependentWork"}},
            {"pairNumber":4,"lesson":{"disciplineShortName":"D","billingType":"Unknown"}}
        ]}]}]
    })).unwrap();
    let text = render::shared_schedule(
        &days[0],
        &View::own(&account(), date()),
        &refs,
        TZ.with_ymd_and_hms(2026, 9, 1, 8, 30, 0).unwrap(),
    );
    assert!(text.contains("A [ Л ]"), "{text}");
    assert!(text.contains("B [ ПЗ ]"), "{text}");
    assert!(text.contains("C [ СР ]"), "{text}");
    assert!(text.contains("D") && !text.contains("Unknown"));
}

#[test]
fn remote_lessons_preserve_site_content() {
    let view = View::own(&account(), date());
    let mut day = ScheduleDay {
        date: date().to_string(),
        ..Default::default()
    };
    let mut subject = Subject {
        pair: 1,
        discipline: "История".into(),
        teacher: "Иванова А. П.".into(),
        ..Default::default()
    };
    subject.extended_data.remote = true;
    subject.extra_data.homework.task = Some("Прочитать главу 2".into());
    subject.extra_data.homework.files = (1..=21).collect();
    day.subjects.push(subject);
    let ru = render::schedule(
        &day,
        &view,
        &ReferenceData::default(),
        &Assets::default(),
        false,
        true,
        TZ.with_ymd_and_hms(2026, 9, 1, 7, 30, 0).unwrap(),
    );
    assert!(ru.contains("Кабинет: Дистанционно"));
    assert!(ru.contains("1 пара | История"));
    assert!(ru.contains("Задание: Прочитать главу 2"));
    assert!(ru.contains("21 файл"));
}

#[test]
fn independent_work_keeps_its_number_without_bell_times() {
    let preset: Preset = serde_json::from_value(json!({
        "Begin":"08:00", "CallSet":[{"Duration":60},{"Duration":60},{"Duration":60}]
    }))
    .unwrap();
    let refs = ReferenceData {
        presets: HashMap::from([(1, preset)]),
        ..Default::default()
    };
    let mut day: ScheduleDay = serde_json::from_value(json!({
        "Date":"2026-09-01","CallPreset":1,"Subjects":[
            {"Pair":1,"Discipline":"A","ExtendedData":{"BillingType":"IndependentWork"}},
            {"Pair":2,"Discipline":"B"},
            {"Pair":3,"Discipline":"C","ExtendedData":{"BillingType":"IndependentWork"}}
        ]
    }))
    .unwrap();
    let at = |day: &ScheduleDay, hour| {
        render::shared_schedule(
            day,
            &View::own(&account(), date()),
            &refs,
            TZ.with_ymd_and_hms(2026, 9, 1, hour, 30, 0).unwrap(),
        )
    };
    let text = at(&day, 8);
    assert!(text.contains("3 пары | 09:00 - 10:00"), "{text}");
    assert!(text.contains("2-я пара начнётся через 30 мин"), "{text}");
    assert!(text.contains("1 пара | A [ СР ]"));
    assert!(text.contains("3 пара | C [ СР ]"));
    assert!(!text.contains("08:00") && !text.contains("11:00"));
    assert!(!at(&day, 9).contains("Следующая пара"));
    day.subjects[1].pair = 1;
    let parallel = at(&day, 8);
    assert!(parallel.contains("1 пара [60 мин] | B"));
    assert!(parallel.contains("1 пара | A [ СР ]"));
    day.subjects.truncate(1);
    let only = at(&day, 8);
    assert!(
        !only.contains(':') && !only.contains("Идёт") && !only.contains("закончились"),
        "{only}"
    );
}
