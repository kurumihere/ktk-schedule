mod support;
use chrono::NaiveDate;
use ktk_schedule::{
    model::{Screen, View},
    telegram::{handle_callback, handle_inline, handle_message},
};
use serde_json::{Value, json};
use std::sync::{Arc, atomic::Ordering};
use support::*;
use teloxide::types::{CallbackQuery, InlineQuery, Message};

fn callback(id: i64, message: i32, data: &str) -> CallbackQuery {
    serde_json::from_value(json!({"id":"callback-test","from":{"id":id,"is_bot":false,"first_name":"Test"},"chat_instance":"TEST","data":data,"message":{"message_id":message,"date":1788202800,"chat":{"id":42,"type":"private","first_name":"Test"},"text":"Schedule"}})).unwrap()
}
fn message(chat: i64, text: &str) -> Message {
    serde_json::from_value(json!({"message_id":9,"date":1788202800,"from":{"id":42,"is_bot":false,"first_name":"Test"},"chat":{"id":chat,"type":if chat>0 {"private"} else {"group"},"title":"Test","first_name":"Test"},"text":text})).unwrap()
}
fn date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, 1).unwrap()
}

fn inline(id: i64, query: &str) -> InlineQuery {
    serde_json::from_value(json!({"id":"inline-test","from":{"id":id,"is_bot":false,"first_name":"Test","language_code":"ru"},"query":query,"offset":""})).unwrap()
}

async fn inline_answer(server: &wiremock::MockServer) -> Value {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .rfind(|r| r.url.path().to_lowercase().ends_with("/answerinlinequery"))
        .unwrap()
        .body_json()
        .unwrap()
}

#[tokio::test]
async fn private_command_menu_shows_core_commands_and_owner_tools() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let mut app = app(&college, &server).await;
    app.config.owner_id = 42;
    ktk_schedule::telegram::set_commands(&app).await.unwrap();
    let calls: Vec<Value> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path().to_lowercase().ends_with("/setmycommands"))
        .map(|r| r.body_json().unwrap())
        .collect();
    let names = |call: &Value| -> Vec<String> {
        call["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["command"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(calls[0]["scope"]["type"], "all_private_chats");
    let everyone = names(&calls[0]);
    assert_eq!(everyone, ["start", "schedule", "login", "logout", "help"]);
    assert!(calls[0]["language_code"].is_null());
    assert_eq!(calls[0]["commands"][0]["description"], "Главное меню");
    assert_eq!(calls.len(), 2);
    let owner = calls
        .iter()
        .find(|call| call["scope"]["type"] == "chat" && call["language_code"].is_null())
        .unwrap();
    assert_eq!(
        names(owner),
        [
            "start", "schedule", "login", "logout", "help", "stats", "my_id", "announce"
        ]
    );
}

#[tokio::test]
async fn start_clears_the_legacy_chat_menu_and_today_opens_the_schedule() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    app.sign_in(42, "user", "password").await.unwrap();
    handle_message(app.clone(), message(42, "/start"))
        .await
        .unwrap();
    let menu: Value = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .find(|r| r.url.path().to_lowercase().ends_with("/deletemycommands"))
        .unwrap()
        .body_json()
        .unwrap();
    assert_eq!(menu["scope"]["chat_id"], 42);
    handle_callback(app.clone(), callback(42, 100, "menu:today"))
        .await
        .unwrap();
    assert_eq!(
        app.storage.view(42, 100).await.unwrap().unwrap().date,
        app.now().date_naive()
    );
}

#[tokio::test]
async fn inline_query_shares_another_groups_timetable_without_personal_data() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    app.sign_in(42, "user", "password").await.unwrap();
    handle_inline(app.clone(), inline(42, "270 1 01.09.2026"))
        .await
        .unwrap();
    let answer = inline_answer(&server).await;
    assert_eq!(answer["is_personal"], true);
    assert_eq!(answer["results"].as_array().unwrap().len(), 2);
    let result = &answer["results"][1];
    assert_eq!(result["title"], "Вт 01.09");
    assert_eq!(result["description"], "Группа 270 | 1 подгруппа");
    let text = result["input_message_content"]["message_text"]
        .as_str()
        .unwrap();
    assert!(text.starts_with("Группа 270 | 1 подгруппа\n\n01.09.2026"));
    assert!(text.contains("Group 270"));
    assert!(!text.contains("Оценка") && !text.contains("Personal"));
    assert!(app.storage.view(42, 100).await.unwrap().is_none());
    assert!(
        !server.received_requests().await.unwrap().iter().any(|r| r
            .url
            .path()
            .to_lowercase()
            .ends_with("/sendmessage"))
    );
}

#[tokio::test]
async fn inline_results_pick_a_day_with_the_asked_one_last() {
    use wiremock::{Mock, ResponseTemplate, matchers::path};
    let college = College::start(false).await;
    // Group 271: pairs on Tuesday and Thursday, an empty Wednesday in between.
    let lesson = |date: &str, name: &str| {
        json!({
            "date": date,
            "pages": [{"pairs": [{"pairNumber": 1, "lesson": {
                "journalId": 7, "date": date, "pairNumber": 1, "groupId": "271",
                "subgroup": "middle", "teacherId": "t-1", "auditoriumId": 389,
                "disciplineShortName": name, "disciplineFullName": name,
                "pairTypeId": 5, "academicHours": 2
            }}]}]
        })
    };
    let mut base = digital_week("2026-08-31", "Tuesday", "middle", "271");
    base["result"]["days"] = json!([
        lesson("2026-09-01", "Tuesday"),
        {"date": "2026-09-02", "pages": []},
        lesson("2026-09-03", "Thursday"),
    ]);
    Mock::given(path(ktk_schedule::workspace::DEFAULT_DIGITAL_GROUP))
        .respond_with(ResponseTemplate::new(200).set_body_json(seroval(&base)))
        .with_priority(1)
        .mount(&college.server)
        .await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    app.sign_in(42, "user", "password").await.unwrap();
    let titles = |answer: &Value| -> Vec<String> {
        answer["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["title"].as_str().unwrap().to_owned())
            .collect()
    };
    handle_inline(app.clone(), inline(42, "271 01.09.2026"))
        .await
        .unwrap();
    let answer = inline_answer(&server).await;
    assert_eq!(titles(&answer), ["Чт 03.09", "Вт 01.09"]);
    let texts: Vec<&str> = answer["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["input_message_content"]["message_text"].as_str().unwrap())
        .collect();
    assert!(texts[0].contains("Thursday") && !texts[0].contains("Tuesday"));
    assert!(texts[1].contains("Tuesday"));
    handle_inline(app.clone(), inline(42, "271 02.09.2026"))
        .await
        .unwrap();
    assert_eq!(
        titles(&inline_answer(&server).await),
        ["Вт 01.09", "Чт 03.09", "Ср 02.09"]
    );
}

#[tokio::test]
async fn offline_group_views_keep_their_headers_on_empty_weeks_and_sundays() {
    use ktk_schedule::messages::{NO_PAIRS_THIS_WEEK, STALE_SCHEDULE};
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let mut view = View::own(&account, date());
    view.group = Some(270);
    view.subgroup = "left".into();
    app.storage
        .save_schedule(42, "group:270", &view.week().to_string(), &[])
        .await
        .unwrap();
    college.offline.store(true, Ordering::SeqCst);

    for (day, body) in [
        (date(), NO_PAIRS_THIS_WEEK),
        (
            date() + chrono::Days::new(5),
            "06.09.2026\n\nПар нет, выходной.",
        ),
    ] {
        view.select_date(day);
        let loaded = app.load(&account, &view, false).await.unwrap();
        let (text, files) = app
            .render_schedule_content(&account, &view, &loaded)
            .await
            .unwrap();
        assert_eq!(files, 0);
        assert_eq!(text, format!("{STALE_SCHEDULE}\n\nГруппа 270\n\n{body}"));

        handle_inline(
            app.clone(),
            inline(42, &format!("270 1 {}", day.format("%d.%m.%Y"))),
        )
        .await
        .unwrap();
        let answer = inline_answer(&server).await;
        assert_eq!(
            answer["results"][0]["input_message_content"]["message_text"],
            format!("{STALE_SCHEDULE}\n\nГруппа 270 | 1 подгруппа\n\n{body}")
        );
    }
}

#[tokio::test]
async fn inline_query_without_a_session_offers_the_private_chat() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    handle_inline(app.clone(), inline(42, "270 1"))
        .await
        .unwrap();
    let answer = inline_answer(&server).await;
    assert_eq!(answer["results"], json!([]));
    assert_eq!(answer["button"]["start_parameter"], "login");
    app.sign_in(42, "user", "password").await.unwrap();
    let group_requests = || async {
        college
            .server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.url.path() == "/v3/ws/groups/schedule")
            .count()
    };
    let before = group_requests().await;
    handle_inline(app.clone(), inline(42, "привет"))
        .await
        .unwrap();
    assert_eq!(inline_answer(&server).await["results"], json!([]));
    assert_eq!(group_requests().await, before);
}

#[tokio::test]
async fn refresh_button_fetches_new_data_and_updates_the_existing_message() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let a = app.sign_in(42, "user", "password").await.unwrap();
    let view = View::own(&a, date());
    app.show(&a, &view, None, false).await.unwrap();
    college.changed.store(true, Ordering::SeqCst);
    handle_callback(app.clone(), callback(42, 100, "schedule:refresh"))
        .await
        .unwrap();
    let requests = server.received_requests().await.unwrap();
    let edit: Value = requests
        .iter()
        .find(|r| r.url.path().to_lowercase().ends_with("/editmessagetext"))
        .unwrap()
        .body_json()
        .unwrap();
    assert_eq!(edit["message_id"], 100);
    assert!(edit["text"].as_str().unwrap().contains("Updated"));
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.url.path().to_lowercase().ends_with("/sendmessage"))
            .count(),
        1
    );
}

#[tokio::test]
async fn changing_weeks_keeps_the_selected_foreign_group_and_other_messages_unchanged() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let a = app.sign_in(42, "user", "password").await.unwrap();
    let mut first = View::own(&a, date());
    first.group = Some(270);
    let second = View::own(&a, date());
    app.storage.save_view(42, 100, &first).await.unwrap();
    app.storage.save_view(42, 101, &second).await.unwrap();
    handle_callback(app.clone(), callback(42, 100, "schedule:week:next"))
        .await
        .unwrap();
    let updated = app.storage.view(42, 100).await.unwrap().unwrap();
    assert_eq!(updated.group, Some(270));
    assert_eq!(updated.week().to_string(), "2026-09-07");
    assert_eq!(app.storage.view(42, 101).await.unwrap(), Some(second));
    let requests = college.server.received_requests().await.unwrap();
    assert!(requests.iter().any(|r| r.url.path()
        == ktk_schedule::workspace::DEFAULT_DIGITAL_GROUP
        && server_fn_data(r)["groupId"] == "270"));
}

#[tokio::test]
async fn buttons_cannot_be_used_by_another_telegram_user() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    handle_callback(app, callback(43, 100, "schedule:download"))
        .await
        .unwrap();
    assert!(college.server.received_requests().await.unwrap().is_empty());
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    let answer: Value = requests[0].body_json().unwrap();
    assert_eq!(answer["show_alert"], true);
}

#[tokio::test]
async fn navigation_in_another_message_keeps_group_input_active() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let mut view = View::own(&account, date());
    view.screen = Screen::Weeks;
    app.storage.save_view(42, 100, &view).await.unwrap();
    handle_callback(app.clone(), callback(42, 101, "menu:group"))
        .await
        .unwrap();
    assert_eq!(
        last_edit(&server).await["reply_markup"]["inline_keyboard"],
        json!([[{"text": "Назад", "callback_data": "menu:home"}]])
    );
    for action in ["schedule:back", "menu:home"] {
        handle_callback(app.clone(), callback(42, 100, action))
            .await
            .unwrap();
        assert_eq!(app.pending_groups.get(&42).await, Some(101), "{action}");
    }
    handle_message(app.clone(), message(42, "270"))
        .await
        .unwrap();
    assert_eq!(last_edit(&server).await["message_id"], 101);
    let selected = app.storage.view(42, 101).await.unwrap().unwrap();
    assert_eq!(selected.group, Some(270));
    assert!(selected.show_all);
}

#[tokio::test]
async fn back_cancels_group_input() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let a = app.sign_in(42, "user", "password").await.unwrap();
    let view = View::own(&a, date());
    app.storage.save_view(42, 100, &view).await.unwrap();
    handle_callback(app.clone(), callback(42, 100, "schedule:group:select"))
        .await
        .unwrap();
    assert_eq!(
        last_edit(&server).await["reply_markup"]["inline_keyboard"],
        json!([[{"text": "Назад", "callback_data": "schedule:back"}]])
    );
    assert_eq!(app.pending_groups.get(&42).await, Some(100));
    handle_callback(app.clone(), callback(42, 100, "schedule:back"))
        .await
        .unwrap();
    assert!(app.pending_groups.get(&42).await.is_none());
    assert_eq!(
        app.storage.view(42, 100).await.unwrap().unwrap().screen,
        Screen::Schedule
    );
}

#[tokio::test]
async fn login_in_a_group_does_not_send_credentials_to_workspace() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    handle_message(app, message(-100, "/login user password"))
        .await
        .unwrap();
    assert!(college.server.received_requests().await.unwrap().is_empty());
    let requests = server.received_requests().await.unwrap();
    let response: Value = requests[0].body_json().unwrap();
    assert_eq!(response["text"], ktk_schedule::messages::PRIVATE_ONLY);
}

#[tokio::test]
async fn start_opens_the_guest_menu_and_commands_for_other_bots_are_ignored() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    handle_message(app.clone(), message(42, "/start@test_bot"))
        .await
        .unwrap();
    handle_message(app, message(42, "/start@different_bot"))
        .await
        .unwrap();
    let messages = sent_messages(&server).await;
    assert_eq!(messages.len(), 1);
    let response = &messages[0];
    assert!(
        response["text"]
            .as_str()
            .unwrap()
            .starts_with("Для доступа к расписанию войдите в аккаунт колледжа.")
    );
    assert_eq!(
        response["reply_markup"]["inline_keyboard"][0][0]["callback_data"],
        "menu:login"
    );
}

#[tokio::test]
async fn login_stops_if_the_credential_message_cannot_be_deleted() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    wiremock::Mock::given(wiremock::matchers::path_regex(
        "(?i)/bot123456:TEST/deletemessage",
    ))
    .respond_with(wiremock::ResponseTemplate::new(400).set_body_json(json!({
        "ok": false, "error_code": 400, "description": "Bad Request: message can't be deleted"
    })))
    .with_priority(1)
    .mount(&server)
    .await;
    let app = Arc::new(app(&college, &server).await);
    handle_message(app.clone(), message(42, "/login user test-secret-794"))
        .await
        .unwrap();
    assert!(college.server.received_requests().await.unwrap().is_empty());
    assert!(app.storage.account(42).await.unwrap().is_none());
    let requests = server.received_requests().await.unwrap();
    let response: Value = requests
        .iter()
        .find(|r| r.url.path().to_lowercase().ends_with("/sendmessage"))
        .unwrap()
        .body_json()
        .unwrap();
    assert_eq!(response["text"], ktk_schedule::messages::LOGIN_CANCELLED);
    assert!(
        !response["text"]
            .as_str()
            .unwrap()
            .contains("test-secret-794")
    );
}

#[tokio::test]
async fn login_succeeds_after_deleting_the_credential_message() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    handle_message(app.clone(), message(42, "/login user password"))
        .await
        .unwrap();
    assert!(app.storage.account(42).await.unwrap().is_some());
    let requests = server.received_requests().await.unwrap();
    assert!(
        requests[0]
            .url
            .path()
            .to_lowercase()
            .ends_with("/deletemessage")
    );
}

#[tokio::test]
async fn logout_removes_credentials_and_all_user_state_and_disables_old_buttons() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let a = app.sign_in(42, "user", "password").await.unwrap();
    app.sign_in(43, "other", "password").await.unwrap();
    let view = View::own(&a, date());
    app.show(&a, &view, None, false).await.unwrap();
    app.storage.set_notify(42, true).await.unwrap();
    app.pending_groups.insert(42, 100).await;
    handle_message(app.clone(), message(-100, "/logout"))
        .await
        .unwrap();
    assert!(app.storage.account(42).await.unwrap().is_some());
    handle_message(app.clone(), message(42, "/logout"))
        .await
        .unwrap();
    assert!(app.storage.account(42).await.unwrap().is_some());
    handle_callback(app.clone(), callback(42, 100, "menu:confirm_logout"))
        .await
        .unwrap();
    assert!(app.storage.account(42).await.unwrap().is_none());
    assert!(app.storage.view(42, 100).await.unwrap().is_none());
    assert!(
        app.storage
            .schedule(
                42,
                &a.schedule_key(view.scope(&a)),
                &view.week().to_string()
            )
            .await
            .unwrap()
            .is_none()
    );
    assert!(app.pending_groups.get(&42).await.is_none());
    assert!(
        app.storage
            .notification_ids("2026-09-01")
            .await
            .unwrap()
            .is_empty()
    );
    assert!(app.storage.account(43).await.unwrap().is_some());
    let requests_before = college.server.received_requests().await.unwrap().len();
    handle_callback(app.clone(), callback(42, 100, "schedule:refresh"))
        .await
        .unwrap();
    handle_message(app.clone(), message(42, "/logout"))
        .await
        .unwrap();
    assert_eq!(
        college.server.received_requests().await.unwrap().len(),
        requests_before
    );
}

#[tokio::test]
async fn offline_schedule_keeps_hall_names_and_lesson_times() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let a = app.sign_in(42, "user", "password").await.unwrap();
    let view = View::own(&a, date());
    app.show(&a, &view, None, false).await.unwrap();
    college.offline.store(true, Ordering::SeqCst);
    app.show(&a, &view, None, true).await.unwrap();
    let texts: Vec<String> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path().to_lowercase().ends_with("/sendmessage"))
        .map(|r| {
            let body: Value = r.body_json().unwrap();
            body["text"].as_str().unwrap().to_owned()
        })
        .collect();
    assert_eq!(texts.len(), 2);
    assert!(texts[1].starts_with(ktk_schedule::messages::STALE_SCHEDULE));
    for text in &texts {
        assert!(text.contains("18А"), "{text}");
        assert!(text.contains("08:00 - 09:30"), "{text}");
    }
}

#[tokio::test]
async fn non_school_day_on_saturday_keeps_current_week() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let a = app.sign_in(42, "user", "password").await.unwrap();
    let saturday = NaiveDate::from_ymd_opt(2026, 10, 31).unwrap();
    let view = View::own(&a, saturday);
    app.show(&a, &view, None, false).await.unwrap();
    let requests = server.received_requests().await.unwrap();
    let msg: Value = requests
        .iter()
        .find(|r| r.url.path().to_lowercase().ends_with("/sendmessage"))
        .unwrap()
        .body_json()
        .unwrap();
    let text = msg["text"].as_str().unwrap();
    assert!(text.contains("31.10.2026"), "{text}");
    let saved_view = app.storage.view(42, 100).await.unwrap().unwrap();
    assert_eq!(
        saved_view.week(),
        NaiveDate::from_ymd_opt(2026, 10, 26).unwrap()
    );
    assert_eq!(saved_view.date, saturday);
}

#[tokio::test]
async fn day_buttons_step_through_calendar_days_including_days_off() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let a = app.sign_in(42, "user", "password").await.unwrap();
    let saturday = NaiveDate::from_ymd_opt(2026, 10, 31).unwrap();
    app.storage
        .save_view(42, 100, &View::own(&a, saturday))
        .await
        .unwrap();
    handle_callback(app.clone(), callback(42, 100, "schedule:next"))
        .await
        .unwrap();
    let edit: Value = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .rfind(|r| r.url.path().to_lowercase().ends_with("/editmessagetext"))
        .unwrap()
        .body_json()
        .unwrap();
    let text = edit["text"].as_str().unwrap();
    assert!(text.contains("01.11.2026"), "{text}");
    assert!(text.ends_with("Пар нет, выходной."), "{text}");
    let sunday = app.storage.view(42, 100).await.unwrap().unwrap();
    assert_eq!(sunday.date, NaiveDate::from_ymd_opt(2026, 11, 1).unwrap());
    handle_callback(app.clone(), callback(42, 100, "schedule:prev"))
        .await
        .unwrap();
    assert_eq!(
        app.storage.view(42, 100).await.unwrap().unwrap().date,
        saturday
    );
}

#[tokio::test]
async fn sunday_in_an_empty_week_is_shown_as_a_day_off() {
    let digital = Digital::start(false, "left").await;
    wiremock::Mock::given(wiremock::matchers::path(
        ktk_schedule::workspace::DEFAULT_DIGITAL_STUDENT,
    ))
    .respond_with(
        wiremock::ResponseTemplate::new(200).set_body_json(seroval(&json!({
            "result": {"days": []}
        }))),
    )
    .with_priority(1)
    .mount(&digital.server)
    .await;
    let server = telegram_server().await;
    let app = digital_app(&digital, &server, ":memory:").await;
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let sunday = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
    app.show(&account, &View::own(&account, sunday), None, false)
        .await
        .unwrap();

    let msg: Value = server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.url.path().to_lowercase().ends_with("/sendmessage"))
        .unwrap()
        .body_json()
        .unwrap();
    let text = msg["text"].as_str().unwrap();
    assert!(text.contains("01.11.2026"), "{text}");
    assert!(text.ends_with("Пар нет, выходной."), "{text}");
    assert_eq!(
        app.storage.view(42, 100).await.unwrap().unwrap().date,
        sunday
    );
}

#[tokio::test]
async fn groups_only_hear_the_bots_own_commands_and_owner_tools_stay_private() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let mut app = app(&college, &server).await;
    app.config.owner_id = 42;
    let app = Arc::new(app);
    for text in ["/unknown", "hello", "/stats", "/my_id"] {
        handle_message(app.clone(), message(-100, text))
            .await
            .unwrap();
    }
    handle_message(app.clone(), message(-100, "/announce hi"))
        .await
        .unwrap();
    let texts: Vec<String> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|r| {
            let body: Value = r.body_json().unwrap();
            body["text"].as_str().unwrap().to_owned()
        })
        .collect();
    assert_eq!(texts, ["Нет доступа."]);
    handle_message(app.clone(), message(42, "/stats"))
        .await
        .unwrap();
    let last: Value = server
        .received_requests()
        .await
        .unwrap()
        .last()
        .unwrap()
        .body_json()
        .unwrap();
    let text = last["text"].as_str().unwrap();
    assert!(text.starts_with("Статистика"));
    assert!(text.contains(&ktk_schedule::version()));
    assert!(text.contains("Всего аккаунтов: 0"));
    assert_eq!(
        last["reply_markup"]["inline_keyboard"][0][0]["callback_data"],
        "stats:refresh"
    );
    app.sign_in(42, "user", "password").await.unwrap();
    app.storage.set_alerts(42, true).await.unwrap();
    handle_callback(app.clone(), callback(42, 100, "stats:refresh"))
        .await
        .unwrap();
    let edit = last_edit(&server).await;
    assert_eq!(edit["message_id"], 100);
    let text = edit["text"].as_str().unwrap();
    assert!(text.contains("Всего аккаунтов: 1"));
    assert!(text.contains("Утреннее расписание: 0"));
    assert!(text.contains("Изменения расписания: 1"));
    assert!(text.ends_with(&format!(
        "Время по умолчанию: {}",
        app.config.notify_time.format("%H:%M")
    )));
    handle_message(app, message(42, "/my_id")).await.unwrap();
    assert_eq!(
        sent_messages(&server).await.last().unwrap()["text"],
        "Telegram ID: 42"
    );
}

#[tokio::test]
async fn non_owner_cannot_request_id_or_refresh_stats() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let mut app = app(&college, &server).await;
    app.config.owner_id = 43;
    let app = Arc::new(app);
    for command in ["/my_id", "/stats"] {
        handle_message(app.clone(), message(42, command))
            .await
            .unwrap();
    }
    handle_callback(app, callback(42, 100, "stats:refresh"))
        .await
        .unwrap();
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    assert!(
        requests[0]
            .url
            .path()
            .to_lowercase()
            .ends_with("/answercallbackquery")
    );
}

#[tokio::test]
async fn inline_waits_for_account_changes_before_reading_the_session() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    app.sign_in(42, "user", "password").await.unwrap();
    let guard = app.lock_user(42).await;
    let request = handle_inline(app.clone(), inline(42, "270 1"));
    tokio::pin!(request);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut request)
            .await
            .is_err()
    );
    app.sign_out(42).await.unwrap();
    drop(guard);
    request.await.unwrap();
    assert!(inline_answer(&server).await["button"].is_object());
}

#[tokio::test]
async fn day_buttons_only_select_dates_in_the_displayed_week() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let view = View::own(&account, date());
    app.storage.save_view(42, 100, &view).await.unwrap();
    for (action, expected) in [
        ("schedule:day:2026-09-02", "2026-09-02"),
        ("schedule:day:2026-09-08", "2026-09-02"),
        ("schedule:day:1", "2026-09-02"),
    ] {
        handle_callback(app.clone(), callback(42, 100, action))
            .await
            .unwrap();
        assert_eq!(
            app.storage
                .view(42, 100)
                .await
                .unwrap()
                .unwrap()
                .date
                .to_string(),
            expected
        );
    }
    assert_eq!(sent_messages(&server).await.len(), 2);
}

#[tokio::test]
async fn week_navigation_respects_the_date_limit_in_both_directions() {
    use ktk_schedule::{
        app::CallbackOutcome,
        model::{MAX_DAYS_FROM_TODAY, shift},
    };
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = app(&college, &server).await;
    let account = app.sign_in(42, "user", "password").await.unwrap();
    for (direction, action) in [(-1, "schedule:week:prev"), (1, "schedule:week:next")] {
        let date = shift(app.now().date_naive(), direction * MAX_DAYS_FROM_TODAY).unwrap();
        let mut view = View::own(&account, date);
        let outcome = app
            .apply_schedule_callback(&account, &mut view, action, &mut false, 5)
            .await
            .unwrap();
        assert!(matches!(outcome, CallbackOutcome::Done));
        assert_eq!(view.date, date);
    }
}

async fn sent_messages(server: &wiremock::MockServer) -> Vec<Value> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path().to_ascii_lowercase().ends_with("/sendmessage"))
        .map(|r| r.body_json().unwrap())
        .collect()
}

#[tokio::test]
async fn english_telegram_clients_receive_russian_messages() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let mut request = message(42, "/start");
    request.from.as_mut().unwrap().language_code = Some("en-GB".into());
    handle_message(app.clone(), request).await.unwrap();
    let sent = sent_messages(&server).await;
    assert!(!sent[0].to_string().contains("language"));
    assert!(sent[0]["text"].as_str().unwrap().starts_with("Для доступа"));
    assert!(app.storage.account(42).await.unwrap().is_none());
    handle_message(app.clone(), message(42, "/schedule"))
        .await
        .unwrap();
    assert_eq!(
        sent_messages(&server).await.last().unwrap()["text"],
        "Нужен вход: /login логин пароль"
    );
    app.sign_in(42, "user", "password").await.unwrap();
    handle_message(app.clone(), message(42, "/schedule 01.09.2026"))
        .await
        .unwrap();
    let sent = sent_messages(&server).await;
    let schedule = sent.last().unwrap();
    assert!(
        schedule["text"]
            .as_str()
            .unwrap()
            .contains("Иванова Анна Петровна")
    );
    assert!(
        schedule["text"]
            .as_str()
            .unwrap()
            .contains("1 пара [90 мин] | Personal")
    );
    assert_eq!(
        schedule["reply_markup"]["inline_keyboard"][0][1]["text"],
        "Неделя 1 (с 31 августа по 05 сентября)"
    );
    handle_inline(app.clone(), inline(42, "270 1 01.09.2026"))
        .await
        .unwrap();
    let answer = inline_answer(&server).await;
    assert_eq!(
        answer["results"][1]["description"],
        "Группа 270 | 1 подгруппа"
    );
    assert!(
        answer["results"][1]["title"]
            .as_str()
            .unwrap()
            .ends_with("Вт 01.09")
    );
    handle_message(app.clone(), message(42, "/logout"))
        .await
        .unwrap();
    handle_callback(app.clone(), callback(42, 100, "menu:confirm_logout"))
        .await
        .unwrap();
    assert_eq!(
        last_edit(&server).await["text"],
        "Выход выполнен, данные удалены."
    );
}

#[tokio::test]
async fn notifications_and_home_are_in_russian() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    app.sign_in(42, "user", "password").await.unwrap();
    handle_message(app.clone(), message(42, "/notify_on"))
        .await
        .unwrap();
    app.notify_one(42, date()).await.unwrap();
    assert!(
        sent_messages(&server).await.last().unwrap()["text"]
            .as_str()
            .unwrap()
            .contains("Оценка: 5")
    );
    let mut start = message(42, "/start");
    start.from.as_mut().unwrap().language_code = Some("en".into());
    handle_message(app, start).await.unwrap();
    assert!(
        sent_messages(&server).await.last().unwrap()["text"]
            .as_str()
            .unwrap()
            .starts_with("Группа 269 | ")
    );
}

async fn last_edit(server: &wiremock::MockServer) -> Value {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .rfind(|r| {
            r.url
                .path()
                .to_ascii_lowercase()
                .ends_with("/editmessagetext")
        })
        .unwrap()
        .body_json()
        .unwrap()
}

#[tokio::test]
async fn menu_edits_one_message_and_applies_settings_to_tomorrow() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    app.sign_in(42, "user", "password").await.unwrap();
    let mut request = message(42, "/menu");
    request.from.as_mut().unwrap().language_code = Some("fr".into());
    handle_message(app.clone(), request).await.unwrap();
    let sent = sent_messages(&server).await;
    assert!(
        sent[0]["text"]
            .as_str()
            .unwrap()
            .starts_with("Группа 269 | ")
    );
    let keyboard = &sent[0]["reply_markup"]["inline_keyboard"];
    assert_eq!(keyboard[0][0]["callback_data"], "menu:today");
    assert_eq!(keyboard[0][1]["callback_data"], "menu:tomorrow");
    assert!(!keyboard.to_string().contains("menu:schedule"));
    for action in [
        "menu:settings",
        "menu:notify:on",
        "menu:subgroup",
        "menu:subgroup:all",
        "menu:home",
        "menu:tomorrow",
    ] {
        handle_callback(app.clone(), callback(42, 100, action))
            .await
            .unwrap();
        assert_eq!(last_edit(&server).await["message_id"], 100);
    }
    let a = app.storage.account(42).await.unwrap().unwrap();
    assert!(a.notify && a.show_all);
    let view = app.storage.view(42, 100).await.unwrap().unwrap();
    assert!(view.show_all);
    assert_eq!(view.date, app.now().date_naive().succ_opt().unwrap());
    assert!(
        last_edit(&server).await["reply_markup"]
            .to_string()
            .contains("menu:home")
    );
    handle_callback(app.clone(), callback(42, 100, "menu:home"))
        .await
        .unwrap();
    assert!(
        last_edit(&server).await["text"]
            .as_str()
            .unwrap()
            .contains("✅ Утреннее расписание включено")
    );
    assert_eq!(sent_messages(&server).await.len(), 1);
}

#[tokio::test]
async fn old_logout_confirmations_cannot_end_a_new_session() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    app.sign_in(42, "user", "password").await.unwrap();
    for action in [
        "menu:logout",
        "menu:home",
        "menu:confirm_logout",
        "menu:logout",
    ] {
        handle_callback(app.clone(), callback(42, 100, action))
            .await
            .unwrap();
    }
    assert!(app.storage.has_session(42).await.unwrap());
    app.sign_in(42, "new", "password").await.unwrap();
    handle_callback(app.clone(), callback(42, 100, "menu:confirm_logout"))
        .await
        .unwrap();
    assert!(app.storage.has_session(42).await.unwrap());
}

#[tokio::test]
async fn russian_guest_can_open_login_and_inline_help_without_an_account() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    handle_message(app.clone(), message(42, "/start login"))
        .await
        .unwrap();
    let messages = sent_messages(&server).await;
    assert!(
        messages[0]["text"]
            .as_str()
            .unwrap()
            .contains("/login логин пароль")
    );
    handle_callback(app.clone(), callback(42, 100, "menu:help"))
        .await
        .unwrap();
    let help = last_edit(&server).await;
    assert!(help["text"].as_str().unwrap().contains("/notify_on 07:30"));
    assert!(
        help["text"]
            .as_str()
            .unwrap()
            .contains("@test_bot 369 1 завтра")
    );
    handle_callback(app.clone(), callback(42, 100, "menu:home"))
        .await
        .unwrap();
    assert!(
        last_edit(&server).await["text"]
            .as_str()
            .unwrap()
            .starts_with("Для доступа к расписанию")
    );
    assert!(college.server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn teacher_menu_skips_subgroups_and_reuses_the_group_prompt() {
    let college = College::start(true).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    app.sign_in(42, "teacher", "password").await.unwrap();
    handle_message(app.clone(), message(42, "/menu"))
        .await
        .unwrap();
    assert!(
        sent_messages(&server).await[0]["text"]
            .as_str()
            .unwrap()
            .contains("Преподаватель")
    );
    handle_callback(app.clone(), callback(42, 100, "menu:settings"))
        .await
        .unwrap();
    assert!(
        !last_edit(&server).await["reply_markup"]
            .to_string()
            .contains("menu:subgroup")
    );
    handle_callback(app.clone(), callback(42, 100, "menu:group"))
        .await
        .unwrap();
    assert_eq!(app.pending_groups.get(&42).await, Some(100));
    handle_message(app.clone(), message(42, "270"))
        .await
        .unwrap();
    assert_eq!(app.pending_groups.get(&42).await, None);
    assert_eq!(last_edit(&server).await["message_id"], 100);
    assert_eq!(
        app.storage.view(42, 100).await.unwrap().unwrap().group,
        Some(270)
    );
}

#[tokio::test]
async fn blocked_bot_does_not_send_a_second_error_message() {
    use wiremock::{Mock, ResponseTemplate, matchers::path_regex};
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    Mock::given(path_regex("(?i)/sendmessage$"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "ok": false, "error_code": 403, "description": "Forbidden: bot was blocked by the user"
        })))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    handle_message(app, message(42, "/start")).await.unwrap();
}

#[tokio::test]
async fn returning_to_own_group_preserves_saved_subgroup_preferences() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let account = app.sign_in(42, "user", "password").await.unwrap();
    for show_all in [true, false] {
        app.storage
            .set_subgroup(42, "right", show_all)
            .await
            .unwrap();
        let mut view = View::own(&account, date());
        view.group = Some(270);
        view.subgroup = "left".into();
        app.storage.save_view(42, 100, &view).await.unwrap();
        handle_callback(app.clone(), callback(42, 100, "schedule:subgroup:right"))
            .await
            .unwrap();
        let other = app.storage.view(42, 100).await.unwrap().unwrap();
        assert_eq!(other.group, Some(270));
        assert_eq!(other.subgroup, "right");
        assert!(!other.show_all);
        assert!(
            !last_edit(&server).await["reply_markup"]
                .to_string()
                .contains("schedule:subgroup:personal")
        );
        handle_callback(app.clone(), callback(42, 100, "schedule:my"))
            .await
            .unwrap();
        let saved = app.storage.account(42).await.unwrap().unwrap();
        assert_eq!(saved.show_all, show_all);
        assert_eq!(saved.subgroup, "right");
        assert_eq!(
            app.storage.view(42, 100).await.unwrap().unwrap(),
            View::own(&saved, date())
        );
    }
}

#[tokio::test]
async fn change_alerts_are_opt_in_and_ignore_outages_and_repeated_checks() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    app.sign_in(42, "user", "password").await.unwrap();
    assert!(!app.storage.alerts_enabled(42).await.unwrap());
    handle_callback(app.clone(), callback(42, 100, "menu:alerts:on"))
        .await
        .unwrap();
    assert!(
        last_edit(&server).await["reply_markup"]
            .to_string()
            .contains("menu:alerts:off")
    );
    handle_callback(app.clone(), callback(42, 100, "menu:home"))
        .await
        .unwrap();
    let home = last_edit(&server).await;
    let status = home["text"].as_str().unwrap();
    assert!(status.contains("Утреннее расписание выключено"), "{status}");
    assert!(
        status.contains("✅ Уведомления об изменениях включены"),
        "{status}"
    );
    assert!(!app.storage.account(42).await.unwrap().unwrap().notify);
    app.check_changes(42, date()).await.unwrap();
    college.offline.store(true, Ordering::SeqCst);
    assert!(app.check_changes(42, date()).await.is_err());
    assert!(sent_messages(&server).await.is_empty());
    college.offline.store(false, Ordering::SeqCst);
    college.changed.store(true, Ordering::SeqCst);
    let (a, b) = tokio::join!(app.check_changes(42, date()), app.check_changes(42, date()));
    a.unwrap();
    b.unwrap();
    let messages = sent_messages(&server).await;
    assert_eq!(messages.len(), 1);
    let text = messages[0]["text"].as_str().unwrap();
    assert!(text.contains("Было: 08:00 - 09:30 | Personal"), "{text}");
    assert!(text.contains("Стало: 08:00 - 09:30 | Updated"), "{text}");
    assert!(!text.contains("Оценка"));
    handle_callback(app.clone(), callback(42, 100, "menu:alerts:off"))
        .await
        .unwrap();
    assert!(!app.storage.alerts_enabled(42).await.unwrap());
    college.changed.store(false, Ordering::SeqCst);
    app.check_changes(42, date()).await.unwrap();
    assert_eq!(sent_messages(&server).await.len(), 1);
}

#[tokio::test]
async fn change_alerts_survive_restart_and_report_moves_without_fetching_homework() {
    use ktk_schedule::workspace::{DEFAULT_DIGITAL_STUDENT, DEFAULT_DIGITAL_STUDENT_HOMEWORK};
    use wiremock::{Mock, ResponseTemplate, matchers::path};
    let digital = Digital::start(false, "left").await;
    let server = telegram_server().await;
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("alerts.sqlite3");
    let app = digital_app(&digital, &server, db.to_str().unwrap()).await;
    app.sign_in(42, "user", "password").await.unwrap();
    app.storage.set_alerts(42, true).await.unwrap();
    let before = digital
        .requests_to(DEFAULT_DIGITAL_STUDENT_HOMEWORK)
        .await
        .len();
    app.check_changes(42, date()).await.unwrap();
    app.storage.close().await;
    drop(app);
    let app = digital_app(&digital, &server, db.to_str().unwrap()).await;
    // A long replacement must reach the recipient before the snapshot advances.
    let name = "📚".repeat(2200) + "Math";
    let mut week = digital_week("2026-08-31", &name, "left", "269");
    week["result"]["days"][1]["pages"][0]["pairs"][0]["pairNumber"] = json!(2);
    week["result"]["references"]["auditoriums"][0]["code"] = json!("402");
    week["result"]["references"]["teachers"][0]["surname"] = json!("Smith");
    Mock::given(path(DEFAULT_DIGITAL_STUDENT))
        .respond_with(ResponseTemplate::new(200).set_body_json(seroval(&week)))
        .with_priority(1)
        .mount(&digital.server)
        .await;
    app.check_changes(42, date()).await.unwrap();
    let messages = sent_messages(&server).await;
    assert!(messages.len() > 1);
    let mut text = String::new();
    for message in &messages {
        let part = message["text"].as_str().unwrap();
        assert!(!part.trim().is_empty() && part.encode_utf16().count() <= 4096);
        text.push_str(part);
    }
    assert!(text.contains(&name));
    app.check_changes(42, date()).await.unwrap();
    assert_eq!(sent_messages(&server).await.len(), messages.len());
    for part in [
        "Изменения в расписании",
        "1 пара",
        "2 пара",
        "402",
        "Smith",
        "18А",
        "Было: Нет занятия",
        "Стало: Нет занятия",
    ] {
        assert!(text.contains(part), "{part} missing in {text}");
    }
    assert_eq!(
        digital
            .requests_to(DEFAULT_DIGITAL_STUDENT_HOMEWORK)
            .await
            .len(),
        before
    );
    let refs = app.storage.references(42).await.unwrap().unwrap();
    assert_eq!(refs.halls[&389].number, "402");
    let saved = app
        .storage
        .schedule(42, "personal", "2026-08-31")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved[1].subjects[0].pair, 2);
    app.sign_out(42).await.unwrap();
    assert!(!app.storage.alerts_enabled(42).await.unwrap());
}

#[tokio::test]
async fn change_alerts_check_next_week_and_reset_after_a_subgroup_change() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = app(&college, &server).await;
    app.sign_in(42, "user", "password").await.unwrap();
    app.storage.set_alerts(42, true).await.unwrap();
    let sunday = NaiveDate::from_ymd_opt(2026, 9, 6).unwrap();
    app.check_changes(42, sunday).await.unwrap();
    college.changed.store(true, Ordering::SeqCst);
    app.check_changes(42, sunday).await.unwrap();
    let messages = sent_messages(&server).await;
    assert_eq!(messages.len(), 1);
    let text = messages[0]["text"].as_str().unwrap();
    assert!(text.contains("07.09.2026"), "{text}");
    assert!(!text.contains("08.09.2026"));
    app.storage.set_subgroup(42, "right", true).await.unwrap();
    app.check_changes(42, sunday).await.unwrap();
    assert_eq!(sent_messages(&server).await.len(), 1);
}

#[tokio::test]
async fn notification_menu_edits_time_without_changing_subscriptions() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    app.sign_in(42, "user", "password").await.unwrap();
    for (action, next) in [
        ("menu:settings", "menu:notifications"),
        ("menu:notifications", "menu:time"),
        ("menu:time", "menu:hour:6"),
        ("menu:hour:6", "menu:time:06:45"),
        ("menu:time:06:45", "menu:settings"),
    ] {
        handle_callback(app.clone(), callback(42, 100, action))
            .await
            .unwrap();
        let panel = last_edit(&server).await;
        assert_eq!(panel["message_id"], 100);
        assert!(panel["reply_markup"].to_string().contains(next), "{panel}");
    }
    let saved = app.storage.account(42).await.unwrap().unwrap();
    assert_eq!(saved.notify_minute, Some(405));
    assert!(!saved.notify);
    assert!(!app.storage.alerts_enabled(42).await.unwrap());
    handle_callback(app.clone(), callback(42, 100, "menu:notify:on"))
        .await
        .unwrap();
    assert!(
        last_edit(&server).await["reply_markup"]
            .to_string()
            .contains("06:45")
    );
    handle_callback(app.clone(), callback(42, 100, "menu:time:default"))
        .await
        .unwrap();
    let saved = app.storage.account(42).await.unwrap().unwrap();
    assert!(saved.notify);
    assert_eq!(saved.notify_minute, None);
    assert!(sent_messages(&server).await.is_empty());
}

#[tokio::test]
async fn exact_notification_time_rejects_invalid_input_and_survives_toggling() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    app.sign_in(42, "user", "password").await.unwrap();
    handle_message(app.clone(), message(42, "/notify_on 25:60"))
        .await
        .unwrap();
    assert!(!app.storage.account(42).await.unwrap().unwrap().notify);
    for cmd in ["/notify_on 07:43", "/notify_off", "/notify_on"] {
        handle_message(app.clone(), message(42, cmd)).await.unwrap();
    }
    let saved = app.storage.account(42).await.unwrap().unwrap();
    assert!(saved.notify);
    assert_eq!(saved.notify_minute, Some(463));
    assert!(
        sent_messages(&server).await.last().unwrap()["text"]
            .as_str()
            .unwrap()
            .contains("07:43")
    );
}

#[tokio::test]
async fn inline_skips_homework_and_private_views_only_load_the_selected_subgroup() {
    use ktk_schedule::workspace::DEFAULT_DIGITAL_GROUP;
    use wiremock::{Mock, ResponseTemplate, matchers::path};
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let mut week = digital_week("2026-08-31", "Math", "left", "270");
    let pairs = &mut week["result"]["days"][1]["pages"][0]["pairs"];
    let mut right = pairs[0].clone();
    right["lesson"]["subgroup"] = json!("right");
    right["lesson"]["journalId"] = json!(9);
    pairs.as_array_mut().unwrap().push(right);
    Mock::given(path(DEFAULT_DIGITAL_GROUP))
        .respond_with(ResponseTemplate::new(200).set_body_json(seroval(&week)))
        .with_priority(1)
        .mount(&college.server)
        .await;
    let requested = || async {
        college
            .server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.url.query().is_some())
            .filter_map(|r| server_fn_data(r)["journalId"].as_i64())
            .collect::<Vec<_>>()
    };
    handle_inline(app.clone(), inline(42, "270 1 01.09.2026"))
        .await
        .unwrap();
    assert!(requested().await.is_empty());
    let mut view = View::own(&account, date());
    view.group = Some(270);
    view.subgroup = "left".into();
    app.load(&account, &view, false).await.unwrap();
    assert_eq!(requested().await, [7]);
    view.subgroup = "right".into();
    app.load(&account, &view, false).await.unwrap();
    assert_eq!(requested().await, [7, 9]);
}

#[tokio::test]
async fn missing_group_keeps_personal_access_without_implicit_group_requests() {
    use ktk_schedule::{
        model::ScheduleScope,
        workspace::{DEFAULT_DIGITAL_GROUP, DEFAULT_DIGITAL_SIGN_IN},
    };
    use wiremock::{Mock, ResponseTemplate, matchers::path};
    let college = College::start(false).await;
    Mock::given(path(DEFAULT_DIGITAL_SIGN_IN))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("set-cookie", "education_system_auth_session=TEST; Path=/")
                .set_body_json(seroval(&json!({"result":{
                    "user":{"isStudent":true,"group":null,"subgroup":"left"},
                    "session":{"id":"session"}
                }}))),
        )
        .with_priority(1)
        .mount(&college.server)
        .await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let account = app.sign_in(42, "user", "password").await.unwrap();
    assert_eq!(account.group_id, None);
    assert_eq!(
        app.storage.account(42).await.unwrap().unwrap().group_id,
        None
    );
    assert!(!ktk_schedule::render::signed_in(&account).contains("269"));
    let mut view = View::own(&account, date());
    view.show_all = true;
    assert_eq!(view.scope(&account), ScheduleScope::Student);
    app.show(&account, &view, None, false).await.unwrap();
    let messages = sent_messages(&server).await;
    assert!(messages[0]["text"].as_str().unwrap().contains("Personal"));
    assert!(
        !messages[0]["reply_markup"]
            .to_string()
            .contains("schedule:subgroup:")
    );
    handle_inline(app.clone(), inline(42, "01.09.2026"))
        .await
        .unwrap();
    assert_eq!(inline_answer(&server).await["results"], json!([]));
    assert!(
        !college
            .server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .any(|r| r.url.path() == DEFAULT_DIGITAL_GROUP)
    );
    handle_inline(app, inline(42, "270 01.09.2026"))
        .await
        .unwrap();
    assert!(
        !inline_answer(&server).await["results"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn change_alerts_report_the_last_lesson_disappearing_and_returning_once() {
    use ktk_schedule::workspace::DEFAULT_DIGITAL_STUDENT;
    use wiremock::{Mock, ResponseTemplate, matchers::path};

    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = app(&college, &server).await;
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let view = View::own(&account, date());
    app.storage.set_alerts(42, true).await.unwrap();
    app.check_changes(42, date()).await.unwrap();
    let monday = View::own(&account, view.week());
    let initial = app.load(&account, &monday, true).await.unwrap();
    assert_eq!(initial.days[0].subjects[0].extra_data.homework.files, [10]);
    assert_eq!(initial.days[1].subjects.len(), 1);

    let mut week = digital_week("2026-08-31", "Personal", "middle", "269");
    let mock = |week: &Value| {
        Mock::given(path(DEFAULT_DIGITAL_STUDENT))
            .respond_with(ResponseTemplate::new(200).set_body_json(seroval(week)))
            .with_priority(1)
    };
    let mut missing = week.clone();
    missing["result"]["days"] = json!([]);
    mock(&missing).up_to_n_times(1).mount(&college.server).await;
    app.check_changes(42, date()).await.unwrap();
    assert!(sent_messages(&server).await.is_empty());

    week["result"]["days"][1]["pages"][0]["pairs"] = json!([]);
    mock(&week).up_to_n_times(2).mount(&college.server).await;
    for _ in 0..2 {
        app.check_changes(42, date()).await.unwrap();
    }
    let messages = sent_messages(&server).await;
    assert_eq!(messages.len(), 1);
    let text = messages[0]["text"].as_str().unwrap();
    assert!(text.contains("01.09.2026") && text.contains("Стало: Нет занятия"));
    college.offline.store(true, Ordering::SeqCst);
    let saved = app.load(&account, &view, false).await.unwrap();
    assert!(saved.stale);
    assert!(saved.days[1].subjects.is_empty());
    assert_eq!(saved.days[0].subjects[0].extra_data.homework.files, [10]);
    college.offline.store(false, Ordering::SeqCst);

    for _ in 0..2 {
        app.check_changes(42, date()).await.unwrap();
    }
    let messages = sent_messages(&server).await;
    assert_eq!(messages.len(), 2);
    assert!(
        messages[1]["text"]
            .as_str()
            .unwrap()
            .contains("Было: Нет занятия")
    );
    college.offline.store(true, Ordering::SeqCst);
    let saved = app.load(&account, &view, false).await.unwrap();
    assert!(saved.stale);
    assert_eq!(saved.days[1].subjects.len(), 1);
}

#[tokio::test]
async fn unknown_subgroup_can_return_to_personal_lessons_from_schedule_and_settings() {
    let college = College::start(false).await;
    let server = telegram_server().await;
    let app = Arc::new(app(&college, &server).await);
    let account = app.sign_in(42, "user", "password").await.unwrap();
    let original = View::own(&account, date());
    assert!(account.personal_subgroup.is_empty());
    app.storage.save_view(42, 100, &original).await.unwrap();

    for (action, subgroup, show_all) in [
        ("schedule:subgroup:left", "left", false),
        ("menu:subgroup:all", "", true),
    ] {
        handle_callback(app.clone(), callback(42, 100, action))
            .await
            .unwrap();
        let selected = app.storage.account(42).await.unwrap().unwrap();
        assert_eq!(selected.subgroup, subgroup);
        assert_eq!(selected.show_all, show_all);
        let reset = if action.starts_with("menu:") {
            handle_callback(app.clone(), callback(42, 100, "menu:subgroup"))
                .await
                .unwrap();
            "menu:subgroup:personal"
        } else {
            "schedule:subgroup:personal"
        };
        assert!(
            last_edit(&server).await["reply_markup"]
                .to_string()
                .contains(reset)
        );
        handle_callback(app.clone(), callback(42, 100, reset))
            .await
            .unwrap();
        let panel = last_edit(&server).await;
        assert!(!panel["reply_markup"].to_string().contains(reset));
        if reset == "schedule:subgroup:personal" {
            assert!(panel["text"].as_str().unwrap().contains("Personal"));
        }
        let saved = app.storage.account(42).await.unwrap().unwrap();
        assert_eq!(View::own(&saved, date()), original);
        assert_eq!(app.storage.view(42, 100).await.unwrap().unwrap(), original);
    }
}
