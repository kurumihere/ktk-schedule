use super::*;

#[test]
fn empty_weeks_and_malformed_responses_are_distinct() {
    assert!(digital_week(&json!({"days": []})).unwrap().0.is_empty());
    assert!(digital_week(&json!({"days": [{}]})).is_err());
    assert!(parse_digital_schedule(&json!({"error":"missing week"})).is_err());
    assert!(parse_digital_schedule(&json!([])).is_err());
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
    assert!(rendered.contains(" | Ин. язык в ПД [ ПЗ ]"), "{rendered}");
    assert!(rendered.contains("Бородина Наталья Владимировна"));
    assert!(rendered.contains("18А"));
    assert!(rendered.contains("08:40 - 09:50"));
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
    assert_eq!(v.scope(&a), ScheduleScope::Student);
    v.subgroup = "left".into();
    assert_eq!(v.scope(&a), ScheduleScope::Group(269));
    v.group = Some(270);
    v.select_date(shift(date(), 7).unwrap());
    assert_eq!(v.scope(&a), ScheduleScope::Group(270));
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

#[test]
fn schedule_scopes_preserve_existing_storage_keys() {
    let mut a = account();
    let mut v = View::own(&a, date());
    assert_eq!(a.schedule_key(v.scope(&a)), "personal");
    v.show_all = true;
    assert_eq!(v.scope(&a), ScheduleScope::Group(269));
    assert_eq!(a.schedule_key(v.scope(&a)), "group:269");
    a.teacher_hash = "T-42".into();
    assert_eq!(v.scope(&a), ScheduleScope::Teacher);
    assert_eq!(a.schedule_key(v.scope(&a)), "teacher:T-42");
    v.group = Some(270);
    assert_eq!(v.scope(&a), ScheduleScope::Group(270));
    assert_eq!(a.schedule_key(v.scope(&a)), "group:270");
}

#[test]
fn nested_pair_types_supply_names_and_missing_billing_types() {
    let (days, refs) = digital_week(&json!({
        "references": {"pairTypes": {
            "revision": "test",
            "records": {"items": [
                {"id": 5, "name": "Лекция", "billingType": "Theoretical"},
                {"id": "6", "name": "Практика", "billingType": "Practice"}
            ]}
        }},
        "days": [{"date": "2026-12-14", "pages": [{"pairs": [
            {"pairNumber": 1, "lesson": {"disciplineShortName": "A", "pairTypeId": "5"}},
            {"pairNumber": 2, "lesson": {"disciplineShortName": "B", "pairTypeId": 6, "billingType": "IndependentWork"}}
        ]}]}]
    })).unwrap();
    assert_eq!(refs.types.len(), 2);
    assert_eq!(refs.types[&5].name, "Лекция");
    assert_eq!(refs.types[&6].name, "Практика");
    let lessons = &days[0].subjects;
    assert_eq!(lessons[0].extended_data.billing_type, "Theoretical");
    assert_eq!(lessons[1].extended_data.billing_type, "IndependentWork");
}

#[test]
fn invalid_reference_rows_do_not_hide_valid_lessons() {
    let (days, refs) = digital_week(&json!({
        "references": {
            "teachers": [null, {"id":"t", "surname":"Иванов", "name":"Иван", "patronymic":null}],
            "auditoriums": [{}, {"auditoriumId":7, "code":"Д", "buildingShortCode":null}],
            "pairTypes": {"records":{"items":[{"id":"invalid"}, {"id":5, "name":"Лекция"}]}}
        },
        "days":[{"date":"2026-12-14", "pages":[{"pairs":[
            {"pairNumber":1, "lesson":{"disciplineShortName":"A","teacherId":"t","auditoriumId":7,"pairTypeId":5}}
        ]}]}]
    })).unwrap();
    let lesson = &days[0].subjects[0];
    assert_eq!(lesson.teacher, "Иванов Иван");
    assert!(lesson.extended_data.remote);
    assert_eq!(refs.types[&5].name, "Лекция");
}

#[test]
fn group_pairs_keep_explicit_subgroups_and_direction_order() {
    let (days, _) = digital_week(&json!({"days": [{
        "date": "2026-12-14",
        "pairs": [
            {"pairNumber": 2, "ordinary": null, "directions": [
                {"lessons": [{"disciplineShortName": "D"}, {"disciplineShortName": "E", "subgroup": "right"}]}
            ]},
            {"pairNumber": 1, "ordinary": {
                "wholeLessons": [{"disciplineFullName": "A"}],
                "leftLessons": [{"disciplineShortName": "B", "subgroup": ""}],
                "rightLessons": [{"disciplineShortName": "C", "subgroup": "left"}]
            }}
        ]
    }]})).unwrap();
    let actual: Vec<_> = days[0]
        .subjects
        .iter()
        .map(|s| (s.pair, s.discipline.as_str(), s.subgroup.as_str()))
        .collect();
    assert_eq!(
        actual,
        [
            (1, "A", "middle"),
            (1, "B", "left"),
            (1, "C", "left"),
            (2, "D", ""),
            (2, "E", "right"),
        ]
    );
}

#[test]
fn personal_pages_skip_empty_slots_and_keep_nullable_lesson_fields() {
    let (days, _) = digital_week(&json!({"days":[
        {"date":"2026-12-14","pages":[
            {"pairs":[{"pairNumber":1,"lesson":null}]},
            {"pairs":[{"pairNumber":2,"lesson":{
                "disciplineShortName":"  ", "disciplineFullName":" English ",
                "pairTypeId":" 5 ", "teacherId":null, "auditoriumId":null,
                "hasHomework":null, "assessment":{"grade":null,"mark":2}
            }}]}
        ]},
        {"date":"2026-12-15","pages":null,"pairs":null}
    ]}))
    .unwrap();
    assert_eq!(days[0].subjects.len(), 1);
    let s = &days[0].subjects[0];
    assert_eq!((s.pair, s.discipline.as_str()), (2, "English"));
    assert_eq!((s.appraisal, s.mark, s.extended_data.pair_type), (0, 2, 5));
    assert!(!s.extended_data.has_homework);
    assert!(days[1].subjects.is_empty());
}

#[test]
fn malformed_pairs_are_not_reported_as_a_day_off() {
    for day in [
        json!({"date":"2026-12-14","pages":[{"pairs":{}}]}),
        json!({"date":"2026-12-14","pairs":[{"pairNumber":1,"ordinary":{"wholeLessons":"invalid"}}]}),
    ] {
        assert!(digital_week(&json!({"days":[day]})).is_err());
    }
}

#[test]
fn bell_times_follow_the_requested_group_and_date() {
    let (days, refs) = digital_week(&json!({
        "scope": {"groupId":"269"},
        "days":[{"date":"2026-12-14"},{"date":"2026-12-15"},{"date":"2026-12-16"}],
        "callPresets":[
            {"id":1,"beginTime":"08:00","steps":[
                {"position":0,"duration":45,"breakDuration":10},
                {"duration":70,"breakDuration":null}
            ]},
            {"id":2,"beginTime":"09:00","steps":[{"duration":90}]}
        ],
        "bellScopes":[
            {"group":"269","assignments":[
                {"date":"2026-12-14","presetId":1},
                {"date":"2026-12-15","presetId":2},
                {"date":"2026-12-16","presetId":null}
            ]},
            {"group":"270","assignments":[
                {"date":"2026-12-14","presetId":2},
                {"date":"2026-12-16","presetId":1}
            ]}
        ]
    }))
    .unwrap();
    assert_eq!(
        days.iter().map(|d| d.call_preset).collect::<Vec<_>>(),
        [1, 2, 0]
    );
    let first = &refs.presets[&days[0].call_preset];
    assert_eq!(first.call_set[1].pair_number, 2);
    assert_eq!(render::timings(first)[&2], (535, 605));
    assert_eq!(
        render::timings(&refs.presets[&days[1].call_preset])[&1],
        (540, 630)
    );
}

#[test]
fn unscoped_bells_only_fill_missing_dates_for_a_group() {
    let specific = json!({"group":"269","assignments":[
        {"date":"2026-12-14","presetId":1},
        {"date":"2026-12-15","presetId":null}
    ]});
    let fallback = json!({"assignments":[
        {"date":"2026-12-14","presetId":2}, null,
        {"date":"2026-12-15","presetId":2},
        {"date":"2026-12-16","presetId":2}
    ]});
    for scopes in [[&specific, &fallback], [&fallback, &specific]] {
        let (days, _) = digital_week(&json!({
            "scope":{"groupId":"269"},
            "days":[{"date":"2026-12-14"},{"date":"2026-12-15"},{"date":"2026-12-16"}],
            "bellScopes":scopes
        }))
        .unwrap();
        assert_eq!(
            days.iter().map(|d| d.call_preset).collect::<Vec<_>>(),
            [1, 0, 2]
        );
    }
}
