mod support;
use chrono::NaiveDate;
use ktk_schedule::{
    model::{ScheduleScope, View, Week},
    workspace::{
        Candidates, DEFAULT_DIGITAL_STUDENT, DEFAULT_DIGITAL_STUDENT_HOMEWORK, ServerFn,
        script_urls,
    },
};
use std::sync::atomic::Ordering;
use support::*;
use wiremock::{Mock, ResponseTemplate, matchers::path};

fn week() -> Week {
    Week::new(NaiveDate::from_ymd_opt(2026, 9, 1).unwrap())
}

#[tokio::test]
async fn teachers_can_open_both_personal_and_group_schedules() {
    let college = College::start(true).await;
    let client = college.login().await;
    assert_eq!(client.teacher, "TEACHER");
    assert!(
        client
            .schedule(ScheduleScope::Student, week())
            .await
            .is_err()
    );
    assert_eq!(
        client
            .schedule(ScheduleScope::Teacher, week())
            .await
            .unwrap()[0]
            .subjects[0]
            .discipline,
        "Personal"
    );
    assert_eq!(
        client
            .schedule(ScheduleScope::Group(270), week())
            .await
            .unwrap()[0]
            .subjects[0]
            .discipline,
        "Group 270"
    );
}

#[tokio::test]
async fn files_and_homework_are_discovered_and_downloaded() {
    let college = College::start(false).await;
    let client = college.login().await;
    let days = client
        .schedule(ScheduleScope::Student, week())
        .await
        .unwrap();
    assert_eq!(days.len(), 2);
    for day in days {
        assert_eq!(day.subjects[0].extra_data.homework.files, [10]);
    }
    let requests = college.server.received_requests().await.unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.url.path() == DEFAULT_DIGITAL_STUDENT_HOMEWORK)
            .count(),
        1
    );
    assert_eq!(client.document(10).unwrap().caption, "task.pdf");
    let (bytes, name) = client.download(10).await.unwrap();
    assert_eq!(tokio::fs::read(&bytes).await.unwrap(), b"%PDF-test");
    assert_eq!(name, "task.pdf");
}

#[tokio::test]
async fn lesson_request_limit_counts_homework_and_webinars_separately() {
    use ktk_schedule::workspace::DEFAULT_DIGITAL_STUDENT_WEBINAR;
    use serde_json::json;
    let college = College::start(false).await;
    let client = college.login().await;
    let mut data = digital_week("2026-08-31", "Math", "middle", "269");
    let result = &mut data["result"];
    result["references"]["auditoriums"] = json!([{"auditoriumId":900,"variant":"virtual"}]);
    let pairs: Vec<_> = (1..=41)
        .map(|id| {
            json!({
                "pairNumber":id, "lesson":{"disciplineShortName":"Math","journalId":id,
                "hasHomework":true, "auditoriumId":if id == 1 {900} else {389}}
            })
        })
        .collect();
    result["days"] = json!([{"date":"2026-08-31","pages":[{"pairs":pairs}]}]);
    Mock::given(path(DEFAULT_DIGITAL_STUDENT))
        .respond_with(ResponseTemplate::new(200).set_body_json(seroval(&data)))
        .with_priority(1)
        .mount(&college.server)
        .await;
    Mock::given(path(DEFAULT_DIGITAL_STUDENT_WEBINAR))
        .respond_with(ResponseTemplate::new(200).set_body_json(seroval(
            &json!({"result":{"webinar":"https://meet.example/1"}}),
        )))
        .mount(&college.server)
        .await;
    let days = client
        .schedule(ScheduleScope::Student, week())
        .await
        .unwrap();
    let subjects = &days[0].subjects;
    assert_eq!(
        subjects[0].extra_data.homework.webinar.as_deref(),
        Some("https://meet.example/1")
    );
    assert_eq!(
        subjects[38].extra_data.homework.task.as_deref(),
        Some("Do it")
    );
    assert!(subjects[39].extra_data.homework.task.is_none());
    let requests = college.server.received_requests().await.unwrap();
    let count = |path: &str| requests.iter().filter(|r| r.url.path() == path).count();
    assert_eq!(count(DEFAULT_DIGITAL_STUDENT_HOMEWORK), 39);
    assert_eq!(count(DEFAULT_DIGITAL_STUDENT_WEBINAR), 1);
}

#[tokio::test]
async fn refresh_reloads_data_and_offline_fallback_remains_private() {
    let college = College::start(false).await;
    let telegram = telegram_server().await;
    let app = app(&college, &telegram).await;
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let view = View::own(&account, NaiveDate::from_ymd_opt(2026, 9, 1).unwrap());
    let first = app.load(&account, &view, false).await.unwrap();
    college.changed.store(true, Ordering::SeqCst);
    let cached = app.load(&account, &view, false).await.unwrap();
    assert!(std::sync::Arc::ptr_eq(&first.days, &cached.days));
    let refreshed = app.load(&account, &view, true).await.unwrap();
    assert_eq!(refreshed.days[0].subjects[0].discipline, "Updated");
    college.offline.store(true, Ordering::SeqCst);
    let saved = app.load(&account, &view, true).await.unwrap();
    assert!(saved.stale);
    assert_eq!(saved.days[0].subjects[0].discipline, "Updated");
    assert!(
        app.storage
            .schedule(43, "personal", &view.week().to_string())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn concurrent_loads_share_one_request_and_one_schedule_allocation() {
    let college = College::start(false).await;
    let telegram = telegram_server().await;
    let app = app(&college, &telegram).await;
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let count_before = college
        .server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == DEFAULT_DIGITAL_STUDENT)
        .count();
    let view = View::own(&account, NaiveDate::from_ymd_opt(2026, 9, 1).unwrap());
    let results = futures::future::join_all((0..8).map(|_| app.load(&account, &view, false))).await;
    let first = results[0].as_ref().unwrap();
    for result in &results {
        assert!(std::sync::Arc::ptr_eq(
            &first.days,
            &result.as_ref().unwrap().days
        ));
    }
    let count_after = college
        .server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == DEFAULT_DIGITAL_STUDENT)
        .count();
    assert_eq!(count_after - count_before, 1);
}

#[test]
fn discovery_checks_more_than_twelve_scripts_but_limits_requests() {
    let html = (0..70)
        .map(|i| format!("<script src='/{i}.mjs'></script>"))
        .collect::<String>();
    let urls = script_urls(&html, &"https://college.test/".parse().unwrap());
    assert_eq!(urls.len(), 64);
    assert_eq!(urls[63].path(), "/63.mjs");
}

#[test]
fn discovery_ignores_external_scripts() {
    let urls = script_urls(
        "<script src='/main.js'></script><script src='https://foreign.test/app.js'></script> './chunk.js' <link rel='modulepreload' href='/preload.js'><script src='/main.js'></script>",
        &"https://college.test/".parse().unwrap(),
    );
    assert_eq!(
        urls.iter().map(|u| u.path()).collect::<Vec<_>>(),
        ["/main.js", "/preload.js"]
    );
}

#[tokio::test]
async fn oversized_responses_are_rejected_instead_of_truncated_and_parsed() {
    let college = College::start(false).await;
    let client = college.login().await;
    Mock::given(path(DEFAULT_DIGITAL_STUDENT))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![b' '; 4 * 1024 * 1024 + 1]))
        .with_priority(1)
        .mount(&college.server)
        .await;
    assert!(
        client
            .schedule(ScheduleScope::Student, week())
            .await
            .unwrap_err()
            .to_string()
            .contains("size limit")
    );
}

#[tokio::test]
async fn file_redirects_stay_on_the_workspace_origin() {
    let college = College::start(false).await;
    let other = wiremock::MockServer::start().await;
    let client = college.login().await;
    client
        .schedule(ScheduleScope::Student, week())
        .await
        .unwrap();
    let redirect = Mock::given(path("/api/timetable/students/self/lessons/7/files/10"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("Location", format!("{}/private", other.uri())),
        )
        .with_priority(1)
        .mount_as_scoped(&college.server)
        .await;
    assert!(client.download(10).await.is_err());
    assert!(other.received_requests().await.unwrap().is_empty());
    drop(redirect);
}

#[tokio::test]
async fn same_origin_file_redirects_are_followed() {
    let college = College::start(false).await;
    let client = college.login().await;
    client
        .schedule(ScheduleScope::Student, week())
        .await
        .unwrap();
    Mock::given(path("/api/timetable/students/self/lessons/7/files/10"))
        .respond_with(ResponseTemplate::new(302).insert_header("Location", "/download/final.pdf"))
        .with_priority(1)
        .mount(&college.server)
        .await;
    Mock::given(path("/download/final.pdf"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"PDF".to_vec()))
        .mount(&college.server)
        .await;
    let (file, _) = client.download(10).await.unwrap();
    assert_eq!(tokio::fs::read(file).await.unwrap(), b"PDF");
}

#[test]
fn attachment_batches_are_bounded_across_lessons() {
    use ktk_schedule::model::{MAX_ATTACHMENTS, Subject, lesson_file_ids};
    let mut subjects = vec![Subject::default(); MAX_ATTACHMENTS + 1];
    for (i, subject) in subjects.iter_mut().enumerate() {
        subject.extra_data.homework.files = vec![i as i64 + 1];
    }
    let refs: Vec<_> = subjects.iter().collect();
    assert!(lesson_file_ids(&refs).is_err());
}

#[tokio::test]
async fn unchanged_references_share_storage_and_updates_preserve_snapshots() {
    use std::sync::Arc;
    let college = College::start(false).await;
    let client = college.login().await;
    client
        .schedule(ScheduleScope::Student, week())
        .await
        .unwrap();
    let first = client.references().await;
    client
        .schedule(ScheduleScope::Student, week())
        .await
        .unwrap();
    assert!(Arc::ptr_eq(&first, &client.references().await));
    let mut update = (*first).clone();
    update.halls.get_mut(&389).unwrap().number = "402".into();
    client.seed_references(update).await;
    let changed = client.references().await;
    assert!(!Arc::ptr_eq(&first, &changed));
    assert_eq!(first.halls[&389].number, "18А");
    assert_eq!(changed.halls[&389].number, "402");
}

#[tokio::test]
async fn account_switch_replaces_session_and_clears_private_state() {
    let college = College::start(false).await;
    let telegram = telegram_server().await;
    let app = app(&college, &telegram).await;
    let first = app.sign_in(42, "first", "password").await.unwrap();
    let old_session = app.session(&first).await.unwrap();
    let view = View::own(&first, chrono::NaiveDate::from_ymd_opt(2026, 9, 1).unwrap());
    app.load(&first, &view, false).await.unwrap();
    app.storage.save_view(42, 100, &view).await.unwrap();
    app.storage.set_notify(42, true).await.unwrap();
    app.pending_groups.insert(42, 100).await;
    college
        .changed
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let second = app.sign_in(42, "second", "password").await.unwrap();
    assert!(!std::sync::Arc::ptr_eq(
        &old_session,
        &app.session(&second).await.unwrap()
    ));
    assert!(app.storage.view(42, 100).await.unwrap().is_none());
    assert!(
        app.storage
            .schedule(42, "personal", &view.week().to_string())
            .await
            .unwrap()
            .is_none()
    );
    assert!(app.pending_groups.get(&42).await.is_none());
    assert!(app.storage.account(42).await.unwrap().unwrap().notify);
    let loaded = app.load(&second, &view, false).await.unwrap();
    assert_eq!(loaded.days[0].subjects[0].discipline, "Updated");
}

#[tokio::test]
async fn file_redirect_loops_are_bounded() {
    let college = College::start(false).await;
    let client = college.login().await;
    client
        .schedule(ScheduleScope::Student, week())
        .await
        .unwrap();
    Mock::given(path("/api/timetable/students/self/lessons/7/files/10"))
        .respond_with(ResponseTemplate::new(302).insert_header(
            "Location",
            "/api/timetable/students/self/lessons/7/files/10",
        ))
        .with_priority(1)
        .expect(5)
        .mount(&college.server)
        .await;
    let error = client.download(10).await.unwrap_err();
    assert!(format!("{error:#}").contains("too many redirects"));
}

#[test]
fn discovery_matches_handlers_to_query_keys_and_sign_in_policy() {
    let mut candidates = Candidates::default();
    let mut js = format!(
        "p=G({{accessPolicy:M.signIn}}),a=W({{method:`POST`}}).middleware([p]).handler(U(`{:064x}`));",
        1
    );
    let queries = [
        (ServerFn::Student, "ownStudentWeek"),
        (ServerFn::Teacher, "ownTeacherWeek"),
        (ServerFn::Group, "groupWeek"),
        (ServerFn::StudentHomework, "ownStudentLessonHomework"),
        (ServerFn::StudentWebinar, "ownStudentLessonWebinar"),
    ];
    for (n, (_, key)) in queries.iter().enumerate() {
        let args = if n >= 3 { "{signal:e}" } else { "" };
        js.push_str(&format!("f{n}=W({{method:`GET`}}).middleware([b,p]).handler(U(`{:064x}`));queryKey:X.{key}(e,t),queryFn:({args})=>f{n}({{data:t}});", n+2));
    }
    candidates.add(&js);
    assert_eq!(
        candidates.path(ServerFn::SignIn).unwrap(),
        format!("/_serverFn/{:064x}", 1)
    );
    for (n, (function, _)) in queries.into_iter().enumerate() {
        assert_eq!(
            candidates.path(function).unwrap(),
            format!("/_serverFn/{:064x}", n + 2)
        );
    }
}

#[test]
fn discovery_rejects_ambiguous_and_unrelated_handlers() {
    let mut c = Candidates::default();
    c.add("collegeId fingerprint weekStart groupId");
    c.add(&format!("x=W({{method:`POST`}}).middleware([p]).handler(U(`{:064x}`));queryKey:X.groupWeek(e),queryFn:()=>x({{data:e}})",1));
    assert!(c.path(ServerFn::SignIn).is_none());
    assert!(c.path(ServerFn::Group).is_none());
    for id in [1, 2] {
        c.add(&format!("x=W({{method:`GET`}}).middleware([p]).handler(U(`{id:064x}`));queryKey:X.groupWeek(e),queryFn:()=>x({{data:e}})"));
    }
    assert!(c.path(ServerFn::Group).is_none());
}

#[tokio::test]
async fn restored_session_rebuilds_file_routes_for_cached_weeks() {
    let college = College::start(false).await;
    let telegram = telegram_server().await;
    let app = app(&college, &telegram).await;
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let record = app.storage.session(42).await.unwrap().unwrap();
    let view = View::own(&account, week().start);
    let first = app.load(&account, &view, false).await.unwrap();
    Mock::given(path(DEFAULT_DIGITAL_STUDENT))
        .respond_with(ResponseTemplate::new(401))
        .with_priority(1)
        .up_to_n_times(1)
        .mount(&college.server)
        .await;
    let other = View::own(&account, week().start + chrono::Days::new(7));
    assert!(
        matches!(app.load(&account, &other, true).await, Err(e) if ktk_schedule::app::login_required(&e))
    );
    assert!(app.storage.session(42).await.unwrap().is_none());
    app.storage.save_session(42, &record).await.unwrap();
    let restored = app.session(&account).await.unwrap();
    assert!(restored.client.document(10).is_err());
    let loaded = app.load(&account, &view, false).await.unwrap();
    assert!(!std::sync::Arc::ptr_eq(&first.days, &loaded.days));
    assert_eq!(
        loaded.session.unwrap().client.download(10).await.unwrap().1,
        "task.pdf"
    );
}

#[tokio::test]
async fn queued_notifications_skip_disabled_or_expired_accounts() {
    let college = College::start(false).await;
    let telegram = telegram_server().await;
    let app = app(&college, &telegram).await;
    app.sign_in(42, "user", "password").await.unwrap();
    let day = week().start;
    app.storage.set_notify(42, true).await.unwrap();
    assert_eq!(
        app.storage
            .notification_ids(&day.to_string())
            .await
            .unwrap(),
        [42]
    );
    app.storage.set_notify(42, false).await.unwrap();
    app.notify_one(42, day).await.unwrap();
    app.storage.set_notify(42, true).await.unwrap();
    app.storage.delete_session(42).await.unwrap();
    app.notify_one(42, day).await.unwrap();
    assert!(telegram.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn notification_waits_for_publication_and_then_marks_delivery() {
    let college = College::start(false).await;
    let telegram = telegram_server().await;
    let app = app(&college, &telegram).await;
    app.sign_in(42, "user", "password").await.unwrap();
    app.storage.set_notify(42, true).await.unwrap();
    let day = ktk_schedule::model::week_start(app.now().date_naive()) + chrono::Days::new(14);
    Mock::given(path(DEFAULT_DIGITAL_STUDENT))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(seroval(&serde_json::json!({"result":{"days":[]}}))),
        )
        .with_priority(1)
        .up_to_n_times(1)
        .mount(&college.server)
        .await;
    app.notify_one(42, day).await.unwrap();
    assert_eq!(
        app.storage
            .notification_ids(&day.to_string())
            .await
            .unwrap(),
        [42]
    );
    assert!(telegram.received_requests().await.unwrap().is_empty());
    let (first, second) = tokio::join!(app.notify_one(42, day), app.notify_one(42, day));
    first.unwrap();
    second.unwrap();
    assert!(
        app.storage
            .notification_ids(&day.to_string())
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(telegram.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn navigating_days_fetches_only_missing_homework_and_refresh_reloads_it() {
    let college = College::start(false).await;
    let app = app(&college, &telegram_server().await).await;
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let mut data = digital_week("2026-08-31", "Math", "middle", "269");
    data["result"]["days"][1]["pages"][0]["pairs"][0]["lesson"]["journalId"] = 8.into();
    Mock::given(path(DEFAULT_DIGITAL_STUDENT))
        .respond_with(ResponseTemplate::new(200).set_body_json(seroval(&data)))
        .with_priority(1)
        .mount(&college.server)
        .await;
    let monday = View::own(&account, week().start);
    let tuesday = View::own(&account, week().start + chrono::Days::new(1));
    let first = app.load(&account, &monday, true).await.unwrap();
    assert_eq!(first.days[0].subjects[0].extra_data.homework.files, [10]);
    assert!(
        first.days[1].subjects[0]
            .extra_data
            .homework
            .files
            .is_empty()
    );
    let both = app.load(&account, &tuesday, false).await.unwrap();
    for day in both.days.iter() {
        assert_eq!(day.subjects[0].extra_data.homework.files, [10]);
    }
    app.load(&account, &monday, false).await.unwrap();
    app.load(&account, &tuesday, true).await.unwrap();
    let ids: Vec<_> = college
        .server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == DEFAULT_DIGITAL_STUDENT_HOMEWORK)
        .map(|r| server_fn_data(r)["journalId"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, [7, 8, 8]);

    college.server.reset().await;
    let saved = app.load(&account, &monday, true).await.unwrap();
    assert!(saved.stale);
    for day in saved.days.iter() {
        assert_eq!(day.subjects[0].extra_data.homework.files, [10]);
    }
}

#[tokio::test]
async fn slow_homework_keeps_the_timetable_and_completed_webinar() {
    use ktk_schedule::workspace::DEFAULT_DIGITAL_STUDENT_WEBINAR;
    use std::time::Duration;
    let college = College::start(false).await;
    let app = app(&college, &telegram_server().await).await;
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let view = View::own(&account, week().start);
    let mut data = digital_week("2026-08-31", "Math", "middle", "269");
    data["result"]["references"]["auditoriums"][0]["variant"] = "virtual".into();
    Mock::given(path(DEFAULT_DIGITAL_STUDENT))
        .respond_with(ResponseTemplate::new(200).set_body_json(seroval(&data)))
        .with_priority(1)
        .mount(&college.server)
        .await;
    Mock::given(path(DEFAULT_DIGITAL_STUDENT_HOMEWORK))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(30)))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&college.server)
        .await;
    Mock::given(path(DEFAULT_DIGITAL_STUDENT_WEBINAR))
        .respond_with(ResponseTemplate::new(200).set_body_json(seroval(
            &serde_json::json!({"result":{"webinar":"https://meet.example/day"}}),
        )))
        .mount(&college.server)
        .await;
    let loaded = tokio::time::timeout(Duration::from_secs(7), app.load(&account, &view, true))
        .await
        .unwrap()
        .unwrap();
    assert!(!loaded.stale);
    let homework = &loaded.days[0].subjects[0].extra_data.homework;
    assert_eq!(
        homework.webinar.as_deref(),
        Some("https://meet.example/day")
    );
    assert!(homework.task.is_none());
    let retry = app.load(&account, &view, false).await.unwrap();
    let homework = &retry.days[0].subjects[0].extra_data.homework;
    assert_eq!(homework.task.as_deref(), Some("Do it"));
    assert_eq!(
        homework.webinar.as_deref(),
        Some("https://meet.example/day")
    );
}

#[tokio::test]
async fn teacher_can_read_a_week_saved_under_the_original_cache_key() {
    let college = College::start(true).await;
    let server = telegram_server().await;
    let app = app(&college, &server).await;
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let view = View::own(&account, week().start);
    let saved = ktk_schedule::model::ScheduleDay {
        date: view.date.to_string(),
        ..Default::default()
    };
    app.storage
        .save_schedule(42, "teacher:TEACHER", &view.week().to_string(), &[saved])
        .await
        .unwrap();
    college.offline.store(true, Ordering::SeqCst);
    let loaded = app.load(&account, &view, false).await.unwrap();
    assert!(loaded.stale);
    assert_eq!(loaded.days[0].date, view.date.to_string());
}

#[tokio::test]
async fn unknown_subgroup_keeps_personal_lessons_until_an_explicit_choice() {
    let college = College::start(false).await;
    let app = app(&college, &telegram_server().await).await;
    app.sign_in(42, "user", "password").await.unwrap();
    let account = app.storage.account(42).await.unwrap().unwrap();
    assert!(account.personal_subgroup.is_empty());
    let mut view = View::own(&account, week().start);
    assert!(view.subgroup.is_empty());
    assert_eq!(view.scope(&account), ScheduleScope::Student);
    for subgroup in ["left", "right"] {
        view.subgroup = subgroup.into();
        assert_eq!(view.scope(&account), ScheduleScope::Group(269));
    }
}

#[tokio::test]
async fn restricted_homework_is_removed_from_the_offline_schedule() {
    let college = College::start(false).await;
    let app = app(&college, &telegram_server().await).await;
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let view = View::own(&account, week().start);
    let first = app.load(&account, &view, true).await.unwrap();
    assert_eq!(first.days[0].subjects[0].extra_data.homework.files, [10]);

    Mock::given(path(DEFAULT_DIGITAL_STUDENT_HOMEWORK))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(seroval(&serde_json::json!({
                "result": {"status": "restricted"}
            }))),
        )
        .with_priority(1)
        .mount(&college.server)
        .await;
    app.load(&account, &view, true).await.unwrap();
    college.offline.store(true, Ordering::SeqCst);
    let saved = app.load(&account, &view, true).await.unwrap();
    assert!(saved.stale);
    assert_eq!(
        saved.days[0].subjects[0].extra_data.homework,
        Default::default()
    );
}
