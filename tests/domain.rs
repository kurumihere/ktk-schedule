use chrono::{NaiveDate, TimeZone};
use chrono_tz::Asia::Yekaterinburg as TZ;
use ktk_schedule::{
    app::notification_due,
    config::Config,
    i18n::Language,
    model::*,
    render::{self, Assets},
    storage::Account,
    telegram,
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
    }
}
fn date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, 1).unwrap()
}

#[test]
fn dates_and_academic_weeks_match_the_existing_interface() {
    for input in ["01.09", "1.9", "01.09.2026", "2026-09-01", ""] {
        assert_eq!(parse_date(input, date()).unwrap(), date());
    }
    assert!(parse_date("31.02", date()).is_err());
    assert_eq!(
        Language::Ru.sync_scope(|| render::week_label(date())),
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
    // `%Y` happily parses signed and two-digit years; both used to reach rendering.
    for input in ["01.01.-262144", "01.09.26", "2040-01-01", "31.12.262143"] {
        assert!(parse_date(input, date()).is_err(), "{input}");
    }
    assert!(parse_date("2035-01-01", date()).is_ok());
    assert!(within_reach(shift(date(), 3650).unwrap(), date()));
    assert!(!within_reach(shift(date(), -3651).unwrap(), date()));
    for extreme in [NaiveDate::MIN, NaiveDate::MAX] {
        assert!(render::week_label(extreme).starts_with("Неделя "));
        assert!(render::short_week_label(extreme).starts_with("Неделя "));
    }
}

#[test]
fn attachments_accept_alternate_api_shapes_without_duplicate_ids() {
    let value = json!({"Files": [{"ID": 101}, {"FileID":"102"}, {"Document":{"ID":103}}, 101, -1, 2.5], "FileID":104, "Documents":[{"DocumentID":105}], "Attachments":[{"File":{"ID":106}}]});
    assert_eq!(
        attachment_ids(&value).unwrap(),
        [101, 102, 103, 104, 105, 106]
    );
    let homework: Homework = serde_json::from_value(value).unwrap();
    assert_eq!(homework.files, [101, 102, 103, 104, 105, 106]);
}

#[test]
fn both_schedule_formats_and_null_optional_data_are_supported() {
    let old = parse_schedule(&json!([{"Date":"2026-09-01", "Subjects":[{"Pair":1,"Discipline":"Math", "ExtraData":null}]}])).unwrap();
    assert_eq!(old[0].subjects[0].extra_data, ExtraData::default());
    let new = parse_schedule(&json!([{"MaxPair":4,"DayList":[{"Date":"2026-09-01","Pairs":[{"Number":2,"Subgroups":{"right":[{"Discipline":"Math","CallPreset":8}]}}]}]}])).unwrap();
    assert_eq!(new[0].call_preset, 8);
    assert_eq!(new[0].subjects[0].pair, 2);
    assert_eq!(new[0].subjects[0].subgroup, "right");
    assert!(parse_schedule(&json!([])).unwrap().is_empty());
    assert!(digital_week(&json!({"days": []})).unwrap().0.is_empty());
    assert!(digital_week(&json!({"days": [{}]})).is_err());
    assert!(parse_schedule(&json!({"error":"not a schedule"})).is_err());
    assert!(parse_schedule(&json!([{"unrelated":[]}])).is_err());
    // The updated workspace sends explicit nulls for unfilled fields.
    let nulled = parse_schedule(&json!([{"Date":"2026-10-16","CallPreset":null,"Today":null,"MaxPair":null,"Subjects":[{"Pair":null,"Discipline":null,"LectureHall":null,"Mark":null,"Appraisal":null,"Subgroup":null,"Teacher":null,"Group":null,"CallPreset":null,"ExtendedData":{"AcademicHour":null,"DisciplineFull":null,"PairType":null},"ExtraData":{"LectureTheme":null,"LectureHomework":null,"LectureType":null,"Sheet":null,"Homework":null}}]}])).unwrap();
    assert_eq!(nulled[0].subjects[0], Subject::default());
    let doc: Document =
        serde_json::from_value(json!({"ID": null, "Caption": null, "Icon": null})).unwrap();
    assert_eq!(doc.caption, "");
}

#[test]
fn digital_environment_schedule_and_seroval_decoding_are_supported() {
    let seroval_raw: Value = serde_json::from_str(
        r#"{
        "t": 10, "i": 0, "p": {
            "k": ["result"],
            "v": [{
                "t": 10, "i": 1, "p": {
                    "k": ["scope", "maxPairNumber", "days", "references", "callPresets", "bellScopes"],
                    "v": [
                        { "t": 10, "i": 2, "p": { "k": ["weekStart"], "v": [{ "t": 1, "s": "2026-10-26" }] } },
                        { "t": 0, "s": 9 },
                        {
                            "t": 9, "i": 3, "a": [
                                {
                                    "t": 10, "i": 4, "p": {
                                        "k": ["date", "pages"],
                                        "v": [
                                            { "t": 1, "s": "2026-10-26" },
                                            {
                                                "t": 9, "i": 5, "a": [
                                                    {
                                                        "t": 10, "i": 6, "p": {
                                                            "k": ["pairs"],
                                                            "v": [
                                                                {
                                                                    "t": 9, "i": 7, "a": [
                                                                        {
                                                                            "t": 10, "i": 8, "p": {
                                                                                "k": ["pairNumber", "lesson"],
                                                                                "v": [
                                                                                    { "t": 0, "s": 2 },
                                                                                    {
                                                                                        "t": 10, "i": 9, "p": {
                                                                                            "k": [
                                                                                                "journalId", "date", "pairNumber", "groupId", "subgroup",
                                                                                                "teacherId", "auditoriumId", "disciplineShortName",
                                                                                                "disciplineFullName", "pairTypeId", "academicHours",
                                                                                                "assessment"
                                                                                            ],
                                                                                            "v": [
                                                                                                { "t": 0, "s": 596415 },
                                                                                                { "t": 1, "s": "2026-10-26" },
                                                                                                { "t": 0, "s": 2 },
                                                                                                { "t": 1, "s": "369" },
                                                                                                { "t": 1, "s": "left" },
                                                                                                { "t": 1, "s": "t-1" },
                                                                                                { "t": 0, "s": 389 },
                                                                                                { "t": 1, "s": "СГ.02 Ин. язык в ПД" },
                                                                                                { "t": 1, "s": "Иностранный язык" },
                                                                                                { "t": 0, "s": 5 },
                                                                                                { "t": 0, "s": 2 },
                                                                                                { "t": 10, "i": 10, "p": { "k": ["grade", "mark"], "v": [{ "t": 0, "s": 0 }, { "t": 0, "s": 0 }] } }
                                                                                            ]
                                                                                        }
                                                                                    }
                                                                                ]
                                                                            }
                                                                        }
                                                                    ]
                                                                }
                                                            ]
                                                        }
                                                    }
                                                ]
                                            }
                                        ]
                                    }
                                }
                            ]
                        },
                        {
                            "t": 10, "i": 11, "p": {
                                "k": ["teachers", "auditoriums", "pairTypes"],
                                "v": [
                                    { "t": 9, "i": 12, "a": [{ "t": 10, "i": 13, "p": { "k": ["id", "surname", "name", "patronymic"], "v": [{ "t": 1, "s": "t-1" }, { "t": 1, "s": "Бородина" }, { "t": 1, "s": "Наталья" }, { "t": 1, "s": "Владимировна" }] } }] },
                                    { "t": 9, "i": 14, "a": [{ "t": 10, "i": 15, "p": { "k": ["auditoriumId", "code"], "v": [{ "t": 0, "s": 389 }, { "t": 1, "s": "18А" }] } }] },
                                    { "t": 9, "i": 16, "a": [{ "t": 10, "i": 17, "p": { "k": ["id", "name", "billingType"], "v": [{ "t": 0, "s": 5 }, { "t": 1, "s": "Практика" }, { "t": 1, "s": "Practice" }] } }] }
                                ]
                            }
                        },
                        {
                            "t": 9, "i": 18, "a": [
                                {
                                    "t": 10, "i": 19, "p": {
                                        "k": ["id", "name", "beginTime", "steps"],
                                        "v": [
                                            { "t": 0, "s": 55 },
                                            { "t": 1, "s": "понедельник" },
                                            { "t": 1, "s": "08:00" },
                                            {
                                                "t": 9, "i": 20, "a": [
                                                    { "t": 10, "i": 21, "p": { "k": ["position", "duration", "breakDuration"], "v": [{ "t": 0, "s": 0 }, { "t": 0, "s": 30 }, { "t": 0, "s": 10 }] } },
                                                    { "t": 10, "i": 22, "p": { "k": ["position", "duration", "breakDuration"], "v": [{ "t": 0, "s": 1 }, { "t": 0, "s": 70 }, { "t": 0, "s": 10 }] } }
                                                ]
                                            }
                                        ]
                                    }
                                }
                            ]
                        },
                        {
                            "t": 9, "i": 23, "a": [
                                {
                                    "t": 10, "i": 24, "p": {
                                        "k": ["assignments"],
                                        "v": [
                                            {
                                                "t": 9, "i": 25, "a": [
                                                    { "t": 10, "i": 26, "p": { "k": ["date", "presetId"], "v": [{ "t": 1, "s": "2026-10-26" }, { "t": 0, "s": 55 }] } }
                                                ]
                                            }
                                        ]
                                    }
                                }
                            ]
                        }
                    ]
                }
            }]
        }
    }"#,
    )
    .unwrap();

    let (days, refs) = parse_digital_schedule(&seroval_raw).unwrap();
    assert_eq!(days.len(), 1);
    assert_eq!(days[0].date, "2026-10-26");
    assert_eq!(days[0].call_preset, 55);
    assert_eq!(days[0].subjects.len(), 1);
    let s = &days[0].subjects[0];
    assert_eq!(s.pair, 2);
    assert_eq!(s.discipline, "СГ.02 Ин. язык в ПД");
    assert_eq!(s.teacher, "Бородина Наталья Владимировна");
    assert_eq!(s.subgroup, "left");
    assert_eq!(refs.halls.get(&389).unwrap().number, "18А");
    assert_eq!(refs.presets.get(&55).unwrap().begin, "08:00");
    assert_eq!(refs.presets.get(&55).unwrap().call_set.len(), 2);
    assert_eq!(refs.presets.get(&55).unwrap().call_set[1].duration, 70);

    // parse_schedule should transparently handle it as well
    let transparent = parse_schedule(&seroval_raw).unwrap();
    assert_eq!(transparent[0].subjects[0].discipline, "СГ.02 Ин. язык в ПД");

    // Rendering check
    let a = account();
    let v = View::own(&a, NaiveDate::from_ymd_opt(2026, 10, 26).unwrap());
    let rendered = render::schedule(
        &days[0],
        &v,
        &refs,
        &Assets::default(),
        false,
        false,
        TZ.with_ymd_and_hms(2026, 10, 26, 8, 0, 0).unwrap(),
    );
    assert!(rendered.contains("СГ.02 Ин. язык в ПД"));
    assert!(rendered.contains("Бородина Наталья Владимировна"));
    assert!(rendered.contains("18А"));
    assert!(rendered.contains("08:40 - 09:50"));
}

#[test]
fn seroval_strings_round_trip_like_the_website_escapes_them() {
    for raw in [
        "",
        "plain",
        r#"quote " and backslash \ and \n literal"#,
        "line\nbreak\ttab\r\u{8}\u{c}",
        "<script>\u{2028}\u{2029}",
        r"\x3C already looks escaped",
    ] {
        assert_eq!(seroval_unescape(&seroval_escape(raw)), raw, "{raw:?}");
    }
    assert_eq!(seroval_escape("<b>\"x\""), r#"\x3Cb>\"x\""#);
    // deserializeString leaves unknown sequences alone.
    assert_eq!(seroval_unescape(r"a\qb\x3Cc"), r"a\qb<c");
    let request = seroval_fields(&[("password", Field::Text("a\"<b"))]);
    assert_eq!(
        decode_seroval(&request).unwrap()["data"]["password"],
        "a\"<b"
    );
    assert_eq!(request["f"], 127);
}

#[test]
fn seroval_dictionaries_sets_and_maps_decode_to_json() {
    let node = json!({"t": 10, "i": 0, "p": {"k": ["byId", "tags", "map"], "v": [
        // Null-prototype dictionaries (`indexById`) are objects, not key lists.
        {"t": 11, "i": 1, "p": {"k": ["269", "V011"], "v": [{"t": 0, "s": 1}, {"t": 0, "s": 2}]}, "o": 0},
        {"t": 7, "i": 2, "l": 2, "a": [{"t": 1, "s": "a"}, {"t": 4, "i": 3}]},
        {"t": 8, "i": 4, "e": {"k": [{"t": 1, "s": "x\\x3C"}], "v": [{"t": 2, "s": 2}], "s": 1}}
    ]}});
    let decoded = decode_seroval(&node).unwrap();
    assert_eq!(decoded["byId"], json!({"269": 1, "V011": 2}));
    // A dangling reference decodes to null instead of failing the whole response.
    assert_eq!(decoded["tags"], json!(["a", null]));
    assert_eq!(decoded["map"], json!({"x<": true}));
}

#[test]
fn seroval_references_cannot_expand_beyond_the_node_budget() {
    // 1000 nodes referenced 2000 times would expand to two million copies.
    let big: Vec<_> = (0..1000).map(|n| json!({"t": 0, "s": n})).collect();
    let mut items = vec![json!({"t": 9, "i": 1, "a": big})];
    items.extend((0..2000).map(|_| json!({"t": 4, "i": 1})));
    let bomb = json!({"t": 9, "i": 0, "a": items});
    let error = decode_seroval(&bomb).unwrap_err();
    assert!(error.to_string().contains("exceeds"), "{error}");
}

#[test]
fn subgroups_are_inferred_only_from_conclusive_timetables() {
    let day = |subgroups: &[&str]| ScheduleDay {
        subjects: subgroups
            .iter()
            .map(|s| Subject {
                subgroup: (*s).into(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    assert_eq!(infer_subgroup(&[day(&["middle", "right"])]), Some("right"));
    assert_eq!(infer_subgroup(&[day(&["left"]), day(&["1"])]), Some("left"));
    assert_eq!(infer_subgroup(&[day(&["left"]), day(&["right"])]), None);
    assert_eq!(infer_subgroup(&[day(&["middle"])]), None);
    assert_eq!(infer_subgroup(&[]), None);
}

#[test]
fn weeks_know_their_academic_year_and_sessions_hide_their_cookies() {
    let tz = TZ;
    // The week of September 1st 2026 starts on August 31st but belongs to 2026/27.
    assert_eq!(
        Week::new(NaiveDate::from_ymd_opt(2026, 9, 3).unwrap(), tz)
            .unwrap()
            .academic_year(),
        2026
    );
    assert_eq!(
        Week::new(NaiveDate::from_ymd_opt(2026, 8, 28).unwrap(), tz)
            .unwrap()
            .academic_year(),
        2025
    );
    let record = SessionRecord {
        cookie: "education_system_auth_session=SECRET".into(),
        ..Default::default()
    };
    assert!(
        !format!("{record:?}").contains("SECRET"),
        "cookies are never logged"
    );
}

#[test]
fn reference_merges_report_whether_anything_changed() {
    let hall = |number: &str| Hall {
        id: 1,
        number: number.into(),
        ..Default::default()
    };
    let mut refs = ReferenceData::default();
    assert!(refs.is_empty());
    let mut update = ReferenceData::default();
    update.halls.insert(1, hall("301"));
    assert!(refs.merge(update.clone()));
    assert!(!refs.merge(update));
    let mut renamed = ReferenceData::default();
    renamed.halls.insert(1, hall("302"));
    assert!(refs.merge(renamed));
    assert_eq!(refs.halls[&1].number, "302");
}

#[test]
fn digital_auth_decoding_for_students_and_teachers() {
    let student_seroval: Value = serde_json::from_str(
        r#"{"t":10,"i":0,"p":{"k":["result"],"v":[{"t":10,"i":1,"p":{"k":["user","session"],"v":[{"t":10,"i":2,"p":{"k":["hash","name","surname","patronymic","group","photo","branch","isStudent","accessLabel"],"v":[{"t":1,"s":"abc"},{"t":1,"s":"Иван"},{"t":1,"s":"Иванов"},{"t":1,"s":"Иванович"},{"t":1,"s":"269"},{"t":2,"s":0},{"t":1,"s":"branch-1"},{"t":2,"s":2},{"t":1,"s":"Студент"}]},"o":0},{"t":10,"i":3,"p":{"k":["id"],"v":[{"t":1,"s":"sess-1"}]},"o":0}]},"o":0}]},"o":0}"#,
    )
    .unwrap();
    let decoded = decode_seroval(&student_seroval).unwrap();
    assert_eq!(decoded["user"]["isStudent"], true);
    assert_eq!(decoded["user"]["group"], "269");
    assert_eq!(decoded["user"]["name"], "Иван");

    let teacher_seroval: Value = serde_json::from_str(
        r#"{"t":10,"i":0,"p":{"k":["result"],"v":[{"t":10,"i":1,"p":{"k":["user","session"],"v":[{"t":10,"i":2,"p":{"k":["hash","name","surname","patronymic","group","photo","branch","isStudent","accessLabel"],"v":[{"t":1,"s":"teacher-hash-123"},{"t":1,"s":"Ольга"},{"t":1,"s":"Петрова"},{"t":1,"s":"Сергеевна"},{"t":2,"s":0},{"t":2,"s":0},{"t":1,"s":"branch-1"},{"t":2,"s":3},{"t":1,"s":"Преподаватель"}]},"o":0},{"t":10,"i":3,"p":{"k":["id"],"v":[{"t":1,"s":"sess-2"}]},"o":0}]},"o":0}]},"o":0}"#,
    )
    .unwrap();
    let decoded_t = decode_seroval(&teacher_seroval).unwrap();
    assert_eq!(decoded_t["user"]["isStudent"], false);
    assert_eq!(decoded_t["user"]["hash"], "teacher-hash-123");

    let error_seroval: Value = serde_json::from_str(
        r#"{"t":10,"i":0,"p":{"k":["error"],"v":[{"t":10,"i":1,"p":{"k":["appError"],"v":[{"t":10,"i":2,"p":{"k":["type","code","message"],"v":[{"t":1,"s":"appError"},{"t":1,"s":"authRequired"},{"t":1,"s":"Неверный логин или пароль."}]},"o":0}]},"o":0}]},"o":0}"#,
    )
    .unwrap();
    let decoded_err = decode_seroval(&error_seroval).unwrap();
    assert!(decoded_err["user"].is_null());
    assert_eq!(
        decoded_err["error"]["appError"]["message"],
        "Неверный логин или пароль."
    );
}

#[test]
fn filtering_keeps_common_lessons_and_avoids_copying_subjects() {
    let day: ScheduleDay = serde_json::from_value(json!({"Subjects":[{"Discipline":"Common","Subgroup":"middle"},{"Discipline":"Left","Subgroup":"1-я подгруппа"},{"Discipline":"Right","Subgroup":"2-я подгруппа"}]})).unwrap();
    let mut view = View::own(&account(), date());
    let visible = visible_subjects(&day, &view, false);
    assert_eq!(visible.len(), 2);
    assert!(std::ptr::eq(visible[0], &day.subjects[0]));
    assert_eq!(visible[1].discipline, "Left");
    view.show_all = true;
    assert_eq!(visible_subjects(&day, &view, false).len(), 3);
}

#[test]
fn personal_scope_does_not_filter_out_personal_schedule_subjects() {
    let day: ScheduleDay = serde_json::from_value(json!({
        "Subjects": [
            {"Discipline": "English", "Subgroup": "1-я подгруппа", "Pair": 2},
            {"Discipline": "Lab", "Subgroup": "2-я подгруппа", "Pair": 4}
        ]
    }))
    .unwrap();
    let view = View::own(&account(), date());
    let group_subjects = visible_subjects_scoped(&day, &view, false, false);
    assert_eq!(group_subjects.len(), 1);
    assert_eq!(group_subjects[0].discipline, "English");

    let personal_subjects = visible_subjects_scoped(&day, &view, false, true);
    assert_eq!(personal_subjects.len(), 2);
}

#[test]
fn personal_scope_uses_the_linked_subgroup_not_a_global_default() {
    let mut a = account();
    a.personal_subgroup = "right".into();
    a.subgroup = "right".into();
    let mut v = View::own(&a, date());
    assert_eq!(v.scope(&a), "personal");
    v.subgroup = "left".into();
    assert_eq!(v.scope(&a), "group:269");
    v.group = Some(270);
    v.select_date(shift(date(), 7).unwrap());
    assert_eq!(v.scope(&a), "group:270");
}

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
        Language::Ru.sync_scope(|| {
            render::schedule(
                &day,
                &View::own(&account(), now.date_naive()),
                &refs,
                &Assets::default(),
                false,
                false,
                now,
            )
        })
    };
    assert!(at(8, 55, 0).contains("идёт 0 мин, осталось 1 ч 10 мин"));
    assert!(!at(10, 5, 0).contains("идёт"));
    let text = at(9, 0, 0);
    for expected in [
        "1 пара [45 мин] | пусто\n08:00 - 08:45",
        "2 пара [70 мин] | Second\n08:55 - 10:05\nидёт 5 мин, осталось 1 ч 5 мин",
        "3 пара [70 мин] | Third\n10:15 - 11:25",
        "4 пара [70 мин] | Fourth\n11:55 - 13:05",
        "5 пара [30 мин] | Fifth\n13:15 - 13:45",
    ] {
        assert!(text.contains(expected), "missing: {expected}\n{text}");
    }
}

#[test]
fn student_schedule_text_is_preserved() {
    let day: ScheduleDay = serde_json::from_value(json!({"Date":"2026-09-01T00:00:00Z", "CallPreset":1,"MaxPair":6,"Subjects":[{"Pair":1,"Discipline":"Математика","Teacher":"Иванов И. И.","Group":"269","LectureHall":42,"Appraisal":5,"Mark":128,"ExtraData":{"Sheet":7,"Homework":{"Task":" Решить пример ","Webinar":" https://example.test/lesson ","Files":[10]}}}]})).unwrap();
    let refs = ReferenceData {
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
        ..Default::default()
    };
    let assets = Assets {
        documents: HashMap::from([
            (
                10,
                Document {
                    id: 10,
                    caption: "task.pdf".into(),
                    icon: "pdf".into(),
                },
            ),
            (
                11,
                Document {
                    id: 11,
                    caption: "answer.pdf".into(),
                    icon: "pdf".into(),
                },
            ),
        ]),
        submissions: HashMap::from([(7, 11)]),
    };
    let text = Language::Ru.sync_scope(|| {
        render::schedule(
            &day,
            &View::own(&account(), date()),
            &refs,
            &assets,
            false,
            false,
            TZ.with_ymd_and_hms(2026, 9, 1, 8, 30, 0).unwrap(),
        )
    });
    assert_eq!(
        text,
        "Сегодня | 01.09.2026\n\n1 пара [90 мин] | Математика\n08:00 - 09:30\nидёт 30 мин, осталось 1 ч\nОценка: 5+\nИванов И. И.\nКабинет: 301\nЗадание: Решить пример\nВебинар: https://example.test/lesson\n1 файл\n  • task.pdf\n1 файл (моя работа)\n  • answer.pdf"
    );
}

#[test]
fn teacher_output_omits_personal_grades_and_homework_submissions() {
    let day: ScheduleDay = serde_json::from_value(json!({"Date":"2026-09-01","Subjects":[{"Pair":2,"Discipline":"Math","Teacher":"Other","Group":"269","LectureHall":3,"Appraisal":5,"Mark":16,"ExtraData":{"Sheet":7}}]})).unwrap();
    let assets = Assets {
        submissions: HashMap::from([(7, 11)]),
        ..Default::default()
    };
    let text = Language::Ru.sync_scope(|| {
        render::schedule(
            &day,
            &View::own(&account(), date()),
            &ReferenceData::default(),
            &assets,
            true,
            false,
            TZ.with_ymd_and_hms(2026, 9, 2, 12, 0, 0).unwrap(),
        )
    });
    assert_eq!(
        text,
        "01.09.2026\n\n1 пара | пусто\n\n2 пара | Math\nГруппа: 269\nКабинет: 3"
    );
}

#[test]
fn keyboard_keeps_labels_order_and_callback_data() {
    Language::Ru.sync_scope(|| {
    // Wednesday has no pairs and gets no button.
    let days: Vec<ScheduleDay> = serde_json::from_value(json!([
        {"Date":"2026-09-01","Subjects":[{"Discipline":"Math","Pair":1}]},
        {"Date":"2026-09-02"}
    ]))
    .unwrap();
    let keyboard = serde_json::to_value(telegram::schedule_keyboard(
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
    use telegram::{InlineRequest, InlineSubgroup, inline_request};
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
    // No group number: the own group with the own subgroup.
    assert_eq!(
        inline_request("", date()),
        request(None, InlineSubgroup::Own, None)
    );
    assert_eq!(
        inline_request("05.09", date()),
        request(None, InlineSubgroup::Own, sept_5)
    );
    // Days by name: the next occurrence from Tuesday 01.09 on, today included.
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
    // "вторая" is the subgroup, not Tuesday.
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
fn shared_timetables_drop_marks_and_tasks_but_keep_live_times() {
    Language::Ru.sync_scope(|| {
    let day: ScheduleDay = serde_json::from_value(json!({
        "Date":"2026-09-01T00:00:00Z","CallPreset":1,
        "Subjects":[{"Pair":1,"Discipline":"Math","Appraisal":5,"Mark":2,"Teacher":"Иванов",
            "ExtraData":{"Homework":{"Task":"Прочитать §3","Webinar":"https://meet.example/1","Files":[7]}}}]
    }))
    .unwrap();
    let mut refs = ReferenceData::default();
    let preset: Preset = serde_json::from_value(json!({"ID":1,"Begin":"1970-01-01T08:00:00Z","CallSet":[{"PairNumber":1,"Duration":90,"Break":10}]})).unwrap();
    refs.presets.insert(1, preset);
    let mut view = View::own(&account(), date());
    view.group = Some(270);
    let now = TZ.with_ymd_and_hms(2026, 9, 1, 8, 30, 0).unwrap();
    let text = render::shared_schedule(&day, &view, &refs, now);
    // As of sending: today and the running pair, like the own timetable.
    assert!(
        text.starts_with("Сегодня | 01.09.2026\n\n1 пара"),
        "{text}"
    );
    assert!(text.contains("идёт"), "{text}");
    assert!(text.contains("Вебинар: https://meet.example/1"));
    for hidden in ["Оценка", "Отметка", "Задание", "1 файл"] {
        assert!(!text.contains(hidden), "{hidden} in {text}");
    }
    // The own view still shows marks and the task.
    let own = render::schedule(&day, &view, &refs, &Assets::default(), false, false, now);
    assert!(own.contains("Оценка: 5") && own.contains("Задание: Прочитать §3"));
    assert_eq!(render::inline_title(270, &view), "Группа 270 | 1 подгруппа");
    view.show_all = true;
    assert_eq!(
        render::inline_title(270, &view),
        "Группа 270 | обе подгруппы"
    );
    assert_eq!(render::inline_day(date(), false), "Вт 01.09");
    assert_eq!(render::inline_day(date(), true), "Сегодня | Вт 01.09");
    });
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
fn notifications_catch_up_for_thirty_minutes() {
    let time = |h, m, s| chrono::NaiveTime::from_hms_opt(h, m, s).unwrap();
    let target = time(7, 30, 0);
    assert!(!notification_due(time(7, 29, 59), target));
    assert!(notification_due(time(7, 30, 0), target));
    assert!(notification_due(time(8, 0, 0), target));
    assert!(!notification_due(time(8, 0, 1), target));
}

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
        ("KTK_BASE_URL", "http://workspace.ktk-45.ru/"),
        ("KTK_BASE_URL", "http://127.0.0.1/"),
        ("KTK_BASE_URL", "https://user:password@workspace.ktk-45.ru/"),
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
fn attachment_limits_reject_large_or_pathological_payloads() {
    let accepted = json!({"Files":(1..=MAX_ATTACHMENTS).collect::<Vec<_>>()});
    assert_eq!(attachment_ids(&accepted).unwrap().len(), MAX_ATTACHMENTS);
    let huge = json!({"Files":(1..=320_000).collect::<Vec<_>>()});
    assert!(
        attachment_ids(&huge)
            .unwrap_err()
            .to_string()
            .contains("too many attachments")
    );
    assert!(serde_json::from_value::<Homework>(huge).is_err());
    let duplicates = json!({"Files":vec![1;10_000]});
    assert!(
        attachment_ids(&duplicates)
            .unwrap_err()
            .to_string()
            .contains("structure exceeds limit")
    );
    let mut nested = json!(1);
    for _ in 0..40 {
        nested = json!([nested]);
    }
    assert!(attachment_ids(&json!({"Files":nested})).is_err());
    assert_eq!(limited_file_ids([3, 1, 3, 2, 0, -1]).unwrap(), [1, 2, 3]);
    assert!(limited_file_ids(1..=MAX_ATTACHMENTS as i64 + 1).is_err());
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

    let text_single = Language::Ru.sync_scope(|| {
        render::schedule(
            &day_single,
            &View::own(&account(), date()),
            &refs,
            &Assets::default(),
            false,
            false,
            TZ.with_ymd_and_hms(2026, 10, 27, 8, 0, 0).unwrap(),
        )
    });
    // Only one physical building ("IT"), so "(IT)" must NOT be shown.
    assert!(text_single.contains("Кабинет: Дистанционно"));
    assert!(text_single.contains("Кабинет: 15"));
    assert!(text_single.contains("Кабинет: 18А"));
    assert!(!text_single.contains("(IT)"));

    let text_multi = Language::Ru.sync_scope(|| {
        render::schedule(
            &day_multi,
            &View::own(&account(), date()),
            &refs,
            &Assets::default(),
            false,
            false,
            TZ.with_ymd_and_hms(2026, 10, 26, 8, 0, 0).unwrap(),
        )
    });
    // Multiple physical buildings ("IT" and "АиВТ-1"), so buildings MUST be shown.
    assert!(text_multi.contains("Кабинет: 18А (IT)"));
    assert!(text_multi.contains("Кабинет: 205 (АиВТ-1)"));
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
            ktk_schedule::tr!(TOO_MANY_REQUESTS).to_owned(),
            ktk_schedule::tr!(LOGGED_OUT).to_owned(),
            ktk_schedule::tr!(PRIVATE_ONLY).to_owned(),
            ktk_schedule::tr!(FOREIGN_BUTTONS).to_owned(),
            ktk_schedule::tr!(STALE_MESSAGE).to_owned(),
            ktk_schedule::tr!(REQUEST_FAILED).to_owned(),
            ktk_schedule::tr!(SCHEDULE_FAILED).to_owned(),
            ktk_schedule::tr!(TIMEOUT).to_owned(),
            ktk_schedule::tr!(DATE_FORMAT).to_owned(),
            ktk_schedule::tr!(NOTIFY_ON).to_owned(),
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
        // The "/" menu descriptions follow the same style.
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
        let keyboard = serde_json::to_value(telegram::schedule_keyboard(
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

#[test]
fn nullable_records_preserve_wire_names_and_reject_wrong_types() {
    let preset: Preset = serde_json::from_value(json!({
        "ID": 12,
        "Begin": null,
        "CallSet": [{"Break": 5, "Duration": null}]
    }))
    .unwrap();
    assert_eq!(
        serde_json::to_value(preset).unwrap(),
        json!({
            "ID": 12,
            "Begin": "",
            "CallSet": [{"Break": 5, "Duration": 0, "PairNumber": 0}]
        })
    );
    assert!(serde_json::from_value::<Preset>(json!({"ID": "bad"})).is_err());
    assert!(serde_json::from_value::<ScheduleDay>(json!({"Date": null})).is_err());
    assert!(serde_json::from_value::<ExtendedData>(json!({"Remote": null})).is_err());
}

#[tokio::test]
async fn language_is_scoped_to_each_request_and_site_content_is_preserved() {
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
    let show = || async {
        tokio::task::yield_now().await;
        render::schedule(
            &day,
            &view,
            &ReferenceData::default(),
            &Assets::default(),
            false,
            true,
            TZ.with_ymd_and_hms(2026, 9, 1, 7, 30, 0).unwrap(),
        )
    };
    let (en, ru) = tokio::join!(Language::En.scope(show()), Language::Ru.scope(show()));
    assert!(en.contains("Class 1 | История"));
    assert!(en.contains("Assignment: Прочитать главу 2"));
    assert!(en.contains("Иванова А. П."));
    assert!(en.contains("21 files"));
    assert!(en.contains("Room: Online"));
    assert!(ru.contains("Кабинет: Дистанционно"));
    assert!(ru.contains("1 пара | История"));
    assert!(ru.contains("Задание: Прочитать главу 2"));
    assert!(ru.contains("21 файл"));
    assert_eq!(parse_day("Tomorrow", date()), date().succ_opt());
    assert_eq!(parse_day("Thu", date()), parse_day("четверг", date()));
    assert_eq!(Language::from_telegram(Some("fr")), Language::Ru);
    assert_eq!(Language::from_telegram(None), Language::Ru);
    assert_eq!(Language::from_telegram(Some("ru-RU")), Language::Ru);
}

#[test]
fn fluent_selects_file_plurals() {
    for (count, ru) in [
        (0, "файлов"),
        (1, "файл"),
        (2, "файла"),
        (5, "файлов"),
        (11, "файлов"),
        (12, "файлов"),
        (21, "файл"),
        (22, "файла"),
        (111, "файлов"),
    ] {
        let render = || ktk_schedule::tr!(FILE_COUNT, count = count);
        assert_eq!(Language::Ru.sync_scope(render), format!("{count} {ru}"));
        let en = if count == 1 { "file" } else { "files" };
        assert_eq!(Language::En.sync_scope(render), format!("{count} {en}"));
    }
}

#[test]
fn fluent_preserves_literal_filename() {
    let name = "{ $name }.txt";
    assert_eq!(
        Language::En.sync_scope(|| ktk_schedule::tr!(FILE_FAILED, name = name)),
        r#"Could not retrieve "{ $name }.txt"."#
    );
}
