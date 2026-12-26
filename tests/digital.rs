mod support;
use chrono::NaiveDate;
use ktk_schedule::{
    model::{ScheduleScope, SessionRecord, Week},
    workspace::{DEFAULT_DIGITAL_STUDENT, Workspace, unauthorized},
};
use support::*;
use wiremock::{Mock, ResponseTemplate, matchers::path};

fn week() -> Week {
    Week::new(NaiveDate::from_ymd_opt(2026, 9, 1).unwrap())
}

#[tokio::test]
async fn sign_in_escapes_credentials_like_the_website_and_needs_no_discovery() {
    let digital = Digital::start(false, "left").await;
    // Backslash sequences, quotes and `<` are rewritten by the server unless escaped.
    let password = r#"p"a\ss\n<x>"#;
    let client = Workspace::login(&digital.site(), "1000204", password)
        .await
        .unwrap();
    assert_eq!(*digital.passwords.lock().unwrap(), [password]);
    assert_eq!(client.group, 269);
    assert!(client.teacher.is_empty());
    assert_eq!(client.session_id, "sess-1");
    let record = client.session_record().await;
    assert_eq!(record.cookie, "education_system_auth_session=S1");
    assert!(!serde_json::to_string(&record).unwrap().contains(password));
    assert!(digital.requests_to("/").await.is_empty());

    let error = Workspace::login(&digital.site(), "1000204", "wrong")
        .await
        .err()
        .unwrap();
    let rejected = error
        .downcast_ref::<ktk_schedule::workspace::CredentialsRejected>()
        .unwrap();
    assert_eq!(rejected.0, "Неверный логин или пароль.");
}

#[tokio::test]
async fn weeks_follow_the_configured_timezone_and_text_is_unescaped() {
    let digital = Digital::start(false, "left").await;
    let client = Workspace::login(&digital.site(), "1000204", "secret")
        .await
        .unwrap();
    for tz in [
        chrono_tz::Pacific::Kiritimati,
        chrono_tz::Asia::Yekaterinburg,
    ] {
        let monday = ktk_schedule::model::day_date("2026-08-31T00:00:00Z", tz).unwrap();
        let days = client
            .schedule(ScheduleScope::Student, Week::new(monday))
            .await
            .unwrap();
        assert_eq!(days[0].date, "2026-08-31");
        assert_eq!(days[0].subjects[0].discipline, "МДК \"Веб\" <1>");
        assert_eq!(days[0].subjects[0].teacher, "Иванова Анна Петровна");
    }
    let sent: Vec<_> = digital
        .requests_to(DEFAULT_DIGITAL_STUDENT)
        .await
        .iter()
        .map(|r| server_fn_data(r)["weekStart"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(sent, ["2026-08-31", "2026-08-31"]);
    let refs = client.references().await;
    assert_eq!(refs.halls[&389].number, "18А");
    assert_eq!(refs.presets[&55].call_set[0].duration, 90);
}

#[tokio::test]
async fn expired_sessions_are_reported_as_unauthorized() {
    let digital = Digital::start(false, "left").await;
    let client = Workspace::login(&digital.site(), "1000204", "secret")
        .await
        .unwrap();
    digital.dead.lock().unwrap().insert("S1".into());
    let error = client
        .schedule(ScheduleScope::Student, week())
        .await
        .unwrap_err();
    assert!(unauthorized(&error), "{error:#}");
}

#[tokio::test]
async fn restored_sessions_send_the_saved_cookie_and_follow_rotation() {
    let digital = Digital::start(false, "left").await;
    let site = digital.site();
    let record = SessionRecord {
        cookie: "education_system_auth_session=S7".into(),
        session_id: "sess-7".into(),
        group: 269,
        ..Default::default()
    };
    let client = Workspace::from_session(&site, &record).unwrap();
    let rotation = Mock::given(path(DEFAULT_DIGITAL_STUDENT))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("set-cookie", "education_system_auth_session=S8; Path=/")
                .set_body_json(seroval(&digital_week(
                    "2026-08-31",
                    "Rotated",
                    "left",
                    "269",
                ))),
        )
        .up_to_n_times(1)
        .with_priority(1)
        .mount_as_scoped(&digital.server)
        .await;
    client
        .schedule(ScheduleScope::Student, week())
        .await
        .unwrap();
    drop(rotation);
    digital.dead.lock().unwrap().insert("S7".into());
    client
        .schedule(ScheduleScope::Student, week())
        .await
        .unwrap();
    let cookies: Vec<_> = digital
        .requests_to(DEFAULT_DIGITAL_STUDENT)
        .await
        .iter()
        .map(|r| {
            r.headers
                .get("cookie")
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(
        cookies,
        [
            "education_system_auth_session=S7",
            "education_system_auth_session=S8"
        ]
    );
    assert!(Workspace::from_session(&site, &SessionRecord::default()).is_err());
}

#[tokio::test]
async fn moved_server_functions_are_rediscovered_once_for_every_session() {
    let digital = Digital::start(false, "left").await;
    let site = digital.site();
    let first = Workspace::login(&site, "1000204", "secret").await.unwrap();
    let second = Workspace::login(&site, "1000204", "secret").await.unwrap();
    let moved = "/_serverFn/abcdefabcdefabcdefabcdefabcdefabcdefabcdefabcdefabcdefabcdefabcd";
    Mock::given(path(DEFAULT_DIGITAL_STUDENT))
        .respond_with(ResponseTemplate::new(404))
        .with_priority(1)
        .mount(&digital.server)
        .await;
    Mock::given(path("/"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string("<script type=\"module\" src=\"/static/assets/app.js\"></script>"),
        )
        .mount(&digital.server)
        .await;
    Mock::given(path("/static/assets/app.js"))
        .respond_with(ResponseTemplate::new(200).set_body_string(
            r#"import{a}from"./shared.js";import(`./shared.js#copy`);import("//foreign.test/script.js")"#,
        ))
        .mount(&digital.server)
        .await;
    Mock::given(path("/static/assets/shared.js"))
        .respond_with(ResponseTemplate::new(200).set_body_string("import('./week.js')"))
        .mount(&digital.server)
        .await;
    Mock::given(path("/static/assets/week.js"))
        .respond_with(ResponseTemplate::new(200).set_body_string(format!(
            r#"import "./app.js";s=W({{method:`GET`}}).middleware([i]).handler(U(`{}`)),queryKey:X.ownStudentWeek(e,t),queryFn:()=>s({{data:t}})"#,
            moved.strip_prefix("/_serverFn/").unwrap()
        )))
        .mount(&digital.server)
        .await;
    Mock::given(path(moved))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(seroval(&digital_week(
                "2026-08-31",
                "Moved",
                "left",
                "269",
            ))),
        )
        .mount(&digital.server)
        .await;
    for client in [&first, &second] {
        let days = client
            .schedule(ScheduleScope::Student, week())
            .await
            .unwrap();
        assert_eq!(days[0].subjects[0].discipline, "Moved");
    }
    assert_eq!(digital.requests_to("/").await.len(), 1);
    for file in ["app.js", "shared.js", "week.js"] {
        assert_eq!(
            digital
                .requests_to(&format!("/static/assets/{file}"))
                .await
                .len(),
            1
        );
    }
    first
        .schedule(ScheduleScope::Student, week())
        .await
        .unwrap();
    assert_eq!(digital.requests_to(DEFAULT_DIGITAL_STUDENT).await.len(), 2);
}

#[tokio::test]
async fn revoking_ends_the_session_on_the_site() {
    let digital = Digital::start(false, "left").await;
    let client = Workspace::login(&digital.site(), "1000204", "secret")
        .await
        .unwrap();
    client.revoke_session().await.unwrap();
    assert_eq!(*digital.revoked.lock().unwrap(), ["sess-1"]);
}

mod app {
    use super::*;
    use ktk_schedule::{
        app::login_required,
        model::View,
        telegram::handle_message,
        workspace::{DEFAULT_DIGITAL_LOGOUT, DEFAULT_DIGITAL_SIGN_IN},
    };
    use serde_json::{Value, json};
    use std::sync::Arc;
    use teloxide::types::Message;

    fn today_view(app: &ktk_schedule::app::App, account: &ktk_schedule::storage::Account) -> View {
        View::own(account, app.now().date_naive())
    }

    fn message(text: &str) -> Message {
        serde_json::from_value(json!({"message_id":9,"date":1788202800,"from":{"id":42,"is_bot":false,"first_name":"Test"},"chat":{"id":42,"type":"private","first_name":"Test"},"text":text})).unwrap()
    }

    async fn sent_texts(telegram: &wiremock::MockServer) -> Vec<String> {
        telegram
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.url.path().to_lowercase().ends_with("/sendmessage"))
            .map(|r| {
                r.body_json::<Value>().unwrap()["text"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    }

    #[tokio::test]
    async fn sign_in_stores_no_password_and_detects_the_subgroup() {
        let digital = Digital::start(false, "right").await;
        let telegram = telegram_server().await;
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("bot.sqlite3");
        let app = digital_app(&digital, &telegram, path.to_str().unwrap()).await;
        let password = "Sup3r-Secret-Passw0rd";
        let account = app.sign_in(42, "1000204", password).await.unwrap();
        assert_eq!(account.personal_subgroup, "right");
        assert_eq!(account.subgroup, "right");
        let fetched = digital.requests_to(DEFAULT_DIGITAL_STUDENT).await.len();
        app.load(&account, &today_view(&app, &account), false)
            .await
            .unwrap();
        assert_eq!(
            digital.requests_to(DEFAULT_DIGITAL_STUDENT).await.len(),
            fetched
        );
        app.storage.close().await;
        for file in [path.clone(), path.with_extension("sqlite3-wal")] {
            if let Ok(bytes) = std::fs::read(&file) {
                for secret in [password, "1000204"] {
                    assert!(
                        !bytes.windows(secret.len()).any(|w| w == secret.as_bytes()),
                        "{secret} found in {}",
                        file.display()
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn a_rejected_session_asks_for_a_new_sign_in_instead_of_reusing_a_password() {
        let digital = Digital::start(false, "left").await;
        let telegram = telegram_server().await;
        let app = Arc::new(digital_app(&digital, &telegram, ":memory:").await);
        let account = app.sign_in(42, "1000204", "secret").await.unwrap();
        let view = today_view(&app, &account);
        app.load(&account, &view, true).await.unwrap();
        digital.dead.lock().unwrap().insert("S1".into());
        let error = app.load(&account, &view, true).await.err().unwrap();
        assert!(login_required(&error), "{error:#}");
        assert_eq!(
            digital.sign_ins.load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert!(app.storage.session(42).await.unwrap().is_none());
        let before = digital.server.received_requests().await.unwrap().len();
        assert!(login_required(
            &app.load(&account, &view, true).await.err().unwrap()
        ));
        assert_eq!(
            digital.server.received_requests().await.unwrap().len(),
            before
        );
        handle_message(app.clone(), message("/schedule"))
            .await
            .unwrap();
        assert_eq!(
            sent_texts(&telegram).await.last().unwrap(),
            ktk_schedule::messages::LOGIN_AGAIN
        );
        let account = app.sign_in(42, "1000204", "secret").await.unwrap();
        app.load(&account, &view, true).await.unwrap();
    }

    #[tokio::test]
    async fn subgroup_lookup_skips_homework() {
        let digital = Digital::start(false, "middle").await;
        let telegram = telegram_server().await;
        let app = digital_app(&digital, &telegram, ":memory:").await;
        app.sign_in(42, "1000204", "secret").await.unwrap();
        assert_eq!(digital.requests_to(DEFAULT_DIGITAL_STUDENT).await.len(), 2);
        let tasks = digital
            .requests_to(ktk_schedule::workspace::DEFAULT_DIGITAL_STUDENT_HOMEWORK)
            .await;
        assert!(tasks.is_empty());
    }

    #[tokio::test]
    async fn a_refused_group_timetable_does_not_end_a_live_session() {
        let digital = Digital::start(false, "left").await;
        let telegram = telegram_server().await;
        let app = digital_app(&digital, &telegram, ":memory:").await;
        let account = app.sign_in(42, "1000204", "secret").await.unwrap();
        let mut view = today_view(&app, &account);
        view.group = Some(270);
        app.load(&account, &view, false).await.unwrap();
        let mut other_week = view.clone();
        other_week.date += chrono::Duration::days(7);
        app.load(&account, &other_week, false).await.unwrap();
        Mock::given(path(ktk_schedule::workspace::DEFAULT_DIGITAL_GROUP))
            .respond_with(ResponseTemplate::new(403))
            .up_to_n_times(1)
            .with_priority(1)
            .mount(&digital.server)
            .await;
        Mock::given(path(DEFAULT_DIGITAL_STUDENT))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("set-cookie", "education_system_auth_session=S8; Path=/")
                    .set_body_json(seroval(&digital_week(
                        &ktk_schedule::model::week_start(app.now().date_naive()).to_string(),
                        "Personal",
                        "left",
                        "269",
                    ))),
            )
            .with_priority(1)
            .mount(&digital.server)
            .await;
        let homework = ktk_schedule::workspace::DEFAULT_DIGITAL_STUDENT_HOMEWORK;
        let before = digital.requests_to(homework).await.len();
        let error = app.load(&account, &view, true).await.err().unwrap();
        assert_eq!(
            ktk_schedule::app::failure(&error),
            ktk_schedule::messages::NO_ACCESS
        );
        for week in [view.week(), other_week.week()] {
            assert!(
                app.storage
                    .schedule(42, "group:270", &week.to_string())
                    .await
                    .unwrap()
                    .is_none()
            );
        }
        assert!(!login_required(&error), "{error:#}");
        assert_eq!(digital.requests_to(homework).await.len(), before);
        assert_eq!(
            app.storage.session(42).await.unwrap().unwrap().cookie,
            "education_system_auth_session=S8"
        );
        let group = ktk_schedule::workspace::DEFAULT_DIGITAL_GROUP;
        let requests = digital.requests_to(group).await.len();
        app.load(&account, &other_week, false).await.unwrap();
        assert_eq!(digital.requests_to(group).await.len(), requests + 1);
        app.load(&account, &view, false).await.unwrap();
    }

    #[tokio::test]
    async fn a_complete_refresh_replaces_an_unreadable_offline_week() {
        let digital = Digital::start(false, "left").await;
        let telegram = telegram_server().await;
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("bot.sqlite3");
        let path = db_path.to_str().unwrap();
        let app = digital_app(&digital, &telegram, path).await;
        let account = app.sign_in(42, "1000204", "secret").await.unwrap();
        let view = View::own(&account, week().start);
        Mock::given(wiremock::matchers::path(
            ktk_schedule::workspace::DEFAULT_DIGITAL_STUDENT_HOMEWORK,
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(seroval(&json!({
            "result": {"homework": {"task": "Read"}}
        }))))
        .mount(&digital.server)
        .await;
        app.load(&account, &view, true).await.unwrap();
        let db = sqlx::SqlitePool::connect(path).await.unwrap();
        let start = view.week().to_string();
        let update = sqlx::query("UPDATE schedules SET data = 'unreadable' WHERE user_id = 42 AND scope = 'personal' AND week = ?")
            .bind(&start).execute(&db).await.unwrap();
        assert_eq!(update.rows_affected(), 1);
        let fresh = app.load(&account, &view, true).await.unwrap();
        assert_eq!(
            fresh.days[0].subjects[0]
                .extra_data
                .homework
                .task
                .as_deref(),
            Some("Read")
        );
        let saved = app
            .storage
            .schedule(42, "personal", &start)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(saved, *fresh.days);
    }

    #[tokio::test]
    async fn restored_references_are_written_only_after_changes() {
        let digital = Digital::start(false, "left").await;
        let telegram = telegram_server().await;
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("bot.sqlite3");
        let path = db_path.to_str().unwrap();
        let app = digital_app(&digital, &telegram, path).await;
        let account = app.sign_in(42, "1000204", "secret").await.unwrap();
        let view = View::own(&account, week().start);
        let loaded = app.load(&account, &view, false).await.unwrap();
        app.render_schedule_content(&account, &view, &loaded)
            .await
            .unwrap();
        app.storage.close().await;
        drop(app);
        let db = sqlx::SqlitePool::connect(path).await.unwrap();
        let snapshot = || {
            sqlx::query_scalar::<_, String>("SELECT data FROM reference_cache WHERE user_id = 42")
                .fetch_one(&db)
        };
        let original = snapshot().await.unwrap();
        let app = digital_app(&digital, &telegram, path).await;
        let loaded = app.load(&account, &view, false).await.unwrap();
        app.render_schedule_content(&account, &view, &loaded)
            .await
            .unwrap();
        assert!(original == snapshot().await.unwrap());
        let client = &loaded.session.as_ref().unwrap().client;
        let mut refs = (*client.references().await).clone();
        refs.types.get_mut(&5).unwrap().name = "Экзамен".into();
        client.seed_references(refs).await;
        app.render_schedule_content(&account, &view, &loaded)
            .await
            .unwrap();
        assert_eq!(
            app.storage.references(42).await.unwrap().unwrap().types[&5].name,
            "Экзамен"
        );
    }

    #[tokio::test]
    async fn restarts_restore_the_session_without_signing_in() {
        let digital = Digital::start(false, "left").await;
        let telegram = telegram_server().await;
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("bot.sqlite3");
        let first = digital_app(&digital, &telegram, path.to_str().unwrap()).await;
        let account = first.sign_in(42, "1000204", "secret").await.unwrap();
        first.storage.close().await;
        drop(first);
        let second = digital_app(&digital, &telegram, path.to_str().unwrap()).await;
        let loaded = second
            .load(&account, &today_view(&second, &account), true)
            .await
            .unwrap();
        assert!(!loaded.stale);
        assert_eq!(digital.requests_to(DEFAULT_DIGITAL_SIGN_IN).await.len(), 1);
        let cookie = digital.requests_to(DEFAULT_DIGITAL_STUDENT).await;
        assert_eq!(
            cookie.last().unwrap().headers.get("cookie").unwrap(),
            "education_system_auth_session=S1"
        );
    }

    #[tokio::test]
    async fn signing_in_again_ends_the_old_session_only_after_success() {
        let digital = Digital::start(false, "left").await;
        let telegram = telegram_server().await;
        let app = digital_app(&digital, &telegram, ":memory:").await;
        app.sign_in(42, "1000204", "secret").await.unwrap();
        assert!(app.sign_in(42, "1000204", "wrong").await.is_err());
        assert!(digital.revoked.lock().unwrap().is_empty());
        assert!(app.storage.session(42).await.unwrap().is_some());
        app.sign_in(42, "1000204", "secret").await.unwrap();
        assert_eq!(*digital.revoked.lock().unwrap(), ["sess-1"]);
        app.sign_out(42).await.unwrap();
        assert_eq!(*digital.revoked.lock().unwrap(), ["sess-1", "sess-2"]);
        assert_eq!(digital.requests_to(DEFAULT_DIGITAL_LOGOUT).await.len(), 2);
        assert!(app.storage.account(42).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn failed_session_write_preserves_the_previous_login() {
        let digital = Digital::start(false, "left").await;
        let telegram = telegram_server().await;
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("bot.sqlite3");
        let app = digital_app(&digital, &telegram, path.to_str().unwrap()).await;
        let account = app.sign_in(42, "1000204", "secret").await.unwrap();
        let db = sqlx::SqlitePool::connect_with(
            sqlx::sqlite::SqliteConnectOptions::new().filename(&path),
        )
        .await
        .unwrap();
        sqlx::query(
            "CREATE TRIGGER reject_session BEFORE UPDATE ON sessions
             BEGIN SELECT RAISE(ABORT, 'session write failed'); END",
        )
        .execute(&db)
        .await
        .unwrap();
        let error = app.sign_in(42, "1000204", "secret").await.unwrap_err();
        assert!(error.to_string().contains("session write failed"));
        assert_eq!(*digital.revoked.lock().unwrap(), ["sess-2"]);
        assert_eq!(
            app.storage.session(42).await.unwrap().unwrap().session_id,
            "sess-1"
        );
        app.load(&account, &today_view(&app, &account), true)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn failed_logout_keeps_the_saved_session_valid_after_restart() {
        let digital = Digital::start(false, "left").await;
        let telegram = telegram_server().await;
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("bot.sqlite3");
        let app = digital_app(&digital, &telegram, path.to_str().unwrap()).await;
        let account = app.sign_in(42, "1000204", "secret").await.unwrap();
        app.storage.close().await;
        assert!(app.sign_out(42).await.is_err());
        assert!(digital.revoked.lock().unwrap().is_empty());
        let app = digital_app(&digital, &telegram, path.to_str().unwrap()).await;
        app.load(&account, &today_view(&app, &account), true)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn change_alerts_announce_expiry_once_before_the_morning_notification() {
        let digital = Digital::start(false, "left").await;
        let telegram = telegram_server().await;
        let app = digital_app(&digital, &telegram, ":memory:").await;
        app.sign_in(42, "1000204", "secret").await.unwrap();
        app.storage.set_alerts(42, true).await.unwrap();
        app.storage.set_notify(42, true).await.unwrap();
        digital.dead.lock().unwrap().insert("S1".into());

        let today = app.now().date_naive();
        app.check_changes(42, today).await.unwrap();
        assert_eq!(
            sent_texts(&telegram).await,
            [ktk_schedule::messages::LOGIN_AGAIN]
        );
        app.check_changes(42, today).await.unwrap();
        app.notify_one(42, today).await.unwrap();
        assert_eq!(sent_texts(&telegram).await.len(), 1);
    }

    #[tokio::test]
    async fn change_alerts_keep_a_live_session_when_group_access_is_denied() {
        let digital = Digital::start(false, "left").await;
        let telegram = telegram_server().await;
        let app = digital_app(&digital, &telegram, ":memory:").await;
        app.sign_in(42, "1000204", "secret").await.unwrap();
        app.storage.set_alerts(42, true).await.unwrap();
        app.storage.set_subgroup(42, "right", false).await.unwrap();
        Mock::given(path(ktk_schedule::workspace::DEFAULT_DIGITAL_GROUP))
            .respond_with(ResponseTemplate::new(403))
            .with_priority(1)
            .expect(1)
            .mount(&digital.server)
            .await;

        app.check_changes(42, app.now().date_naive()).await.unwrap();
        assert!(app.storage.has_session(42).await.unwrap());
        assert!(sent_texts(&telegram).await.is_empty());
    }

    #[tokio::test]
    async fn a_session_that_ended_overnight_is_announced_once() {
        let digital = Digital::start(false, "left").await;
        let telegram = telegram_server().await;
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("bot.sqlite3");
        let evening = digital_app(&digital, &telegram, path.to_str().unwrap()).await;
        evening.sign_in(42, "1000204", "secret").await.unwrap();
        evening.storage.set_notify(42, true).await.unwrap();
        evening.storage.close().await;
        drop(evening);
        digital.dead.lock().unwrap().insert("S1".into());
        let app = digital_app(&digital, &telegram, path.to_str().unwrap()).await;
        let today = app.now().date_naive();
        assert_eq!(
            app.storage
                .notification_ids(&today.to_string())
                .await
                .unwrap(),
            [42]
        );
        app.notify_one(42, today).await.unwrap();
        assert_eq!(
            sent_texts(&telegram).await,
            [ktk_schedule::messages::LOGIN_AGAIN]
        );
        let tomorrow = today.succ_opt().unwrap();
        assert!(
            app.storage
                .notification_ids(&tomorrow.to_string())
                .await
                .unwrap()
                .is_empty()
        );
    }
}

fn distance_week() -> serde_json::Value {
    let lesson = |date: &str, pair: i64, journal: i64, pair_type: i64, homework: bool| {
        serde_json::json!({"pairNumber": pair, "lesson": {
            "journalId": journal, "date": date, "pairNumber": pair, "groupId": "269",
            "subgroup": "middle", "teacherId": "t-1", "auditoriumId": 900,
            "disciplineShortName": format!("L{journal}"), "disciplineFullName": format!("L{journal}"),
            "pairTypeId": pair_type, "billingType": null, "academicHours": 2,
            "hasHomework": homework, "assessment": {"grade": 0, "mark": 0}
        }})
    };
    let day = |date: &str, pairs: Vec<serde_json::Value>| serde_json::json!({"date": date, "pages": [{"pairs": pairs}]});
    let mut independent = lesson("2026-09-03", 1, 15, 9, false);
    independent["lesson"]["disciplineShortName"] = serde_json::Value::Null;
    independent["lesson"]["auditoriumId"] = serde_json::Value::Null;
    serde_json::json!({"result": {
        "scope": {"weekStart": "2026-08-31"},
        "maxPairNumber": 6,
        "days": [
            day("2026-08-31", vec![lesson("2026-08-31", 1, 11, 7, true), lesson("2026-08-31", 2, 12, 5, false)]),
            day("2026-09-01", vec![lesson("2026-09-01", 1, 13, 5, false)]),
            day("2026-09-02", vec![lesson("2026-09-02", 1, 14, 5, false)]),
            day("2026-09-03", vec![independent])
        ],
        "references": {
            "teachers": [{"id": "t-1", "surname": "Иванова", "name": "Анна", "patronymic": "Петровна"}],
            "auditoriums": [{"auditoriumId": 900, "code": "Д", "buildingShortCode": "", "variant": "virtual"}],
            "pairTypes": [
                {"id": 5, "name": "Лекция", "billingType": "Theoretical"},
                {"id": 7, "name": "Самостоятельная работа", "billingType": "IndependentWork"},
                {"id": 9, "name": "Самостоятельная работа", "billingType": "IndependentWork"}
            ]
        },
        "callPresets": [],
        "bellScopes": []
    }})
}

#[tokio::test]
async fn distance_lessons_carry_tasks_webinars_and_downloadable_files() {
    use ktk_schedule::{
        model::{View, non_school_day, visible_subjects},
        workspace::{DEFAULT_DIGITAL_STUDENT_HOMEWORK, DEFAULT_DIGITAL_STUDENT_WEBINAR},
    };
    use wiremock::{Request, matchers::query_param};
    let digital = Digital::start(false, "left").await;
    Mock::given(path(DEFAULT_DIGITAL_STUDENT))
        .respond_with(ResponseTemplate::new(200).set_body_json(seroval(&distance_week())))
        .with_priority(1)
        .mount(&digital.server)
        .await;
    Mock::given(path(DEFAULT_DIGITAL_STUDENT_HOMEWORK))
        .respond_with(|request: &Request| {
            let data = server_fn_data(request);
            // The API expects numeric IDs.
            assert_eq!(data["journalId"], 11);
            assert_eq!(data["weekStart"], "2026-08-31");
            ResponseTemplate::new(200).set_body_json(seroval(&serde_json::json!({"result": {
                "homework": {"task": "Прочитать §3", "deadline": null, "requiresResponse": false, "files": [
                    {"userFileId": 501, "caption": "Лекция", "extension": "pdf", "sizeBytes": 4, "availability": "available"},
                    {"userFileId": 501, "availability": "available"},
                    {"userFileId": 502, "availability": "missing"}
                ]}
            }})))
        })
        .mount(&digital.server)
        .await;
    Mock::given(path(DEFAULT_DIGITAL_STUDENT_WEBINAR))
        .respond_with(|request: &Request| {
            // Personal responses may omit status.
            let body = match server_fn_data(request)["journalId"].as_i64() {
                Some(13) => serde_json::json!({"result": {"webinar": "https://meet.example/13"}}),
                Some(14) => serde_json::json!({"result": {"status": "restricted", "webinar": "https://meet.example/14"}}),
                _ => serde_json::json!({"result": {"webinar": null}}),
            };
            ResponseTemplate::new(200).set_body_json(seroval(&body))
        })
        .mount(&digital.server)
        .await;
    Mock::given(path("/api/timetable/students/self/lessons/11/files/501"))
        .and(query_param("weekStart", "2026-08-31"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"%PDF".to_vec()))
        .mount(&digital.server)
        .await;

    let client = Workspace::login(&digital.site(), "1000204", "password")
        .await
        .unwrap();
    let days = client
        .schedule(ScheduleScope::Student, week())
        .await
        .unwrap();
    let account = ktk_schedule::storage::Account {
        id: 42,
        group_id: Some(269),
        personal_subgroup: "left".into(),
        subgroup: "left".into(),
        show_all: false,
        teacher_hash: String::new(),
        notify: false,
        notify_minute: None,
    };
    let view = View::own(&account, NaiveDate::from_ymd_opt(2026, 9, 1).unwrap());
    let names = |i: usize| -> Vec<String> {
        visible_subjects(&days[i], &view, false)
            .iter()
            .map(|s| s.discipline.clone())
            .collect()
    };
    assert_eq!(names(0), ["L11", "L12"]);
    let task = &days[0].subjects[0].extra_data.homework;
    assert_eq!(task.task.as_deref(), Some("Прочитать §3"));
    assert_eq!(task.files, [501]);
    assert_eq!(names(1), ["L13"]);
    assert_eq!(
        days[1].subjects[0].extra_data.homework.webinar.as_deref(),
        Some("https://meet.example/13")
    );
    assert_eq!(names(2), ["L14"]);
    assert!(!non_school_day(&days[2], &view, false));
    assert_eq!(names(3), ["L15"]);
    assert!(!non_school_day(&days[3], &view, false));
    assert!(!days[3].subjects[0].extended_data.remote);
    assert_eq!(visible_subjects(&days[2], &view, true).len(), 1);

    assert_eq!(client.document(501).unwrap().caption, "Лекция.pdf");
    let (file, name) = client.download(501).await.unwrap();
    assert_eq!(name, "Лекция.pdf");
    assert_eq!(std::fs::read(&file).unwrap(), b"%PDF");
    assert!(client.download(999).await.is_err());
}
