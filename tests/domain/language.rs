use super::*;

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
