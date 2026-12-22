//! Share group timetables without exposing the sender's private schedule.

use super::*;

/// How an inline query selects lessons within a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineSubgroup {
    /// Use the account preference when the group is omitted.
    Own,
    Both,
    One(&'static str),
}

/// Query format is `[group] [subgroup] [date or day]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlineRequest {
    pub group: Option<i64>,
    pub subgroup: InlineSubgroup,
    pub date: Option<NaiveDate>,
}

/// Resolve an optional group number, subgroup and day relative to today.
pub fn inline_request(query: &str, today: NaiveDate) -> Option<InlineRequest> {
    let mut words = query.split_whitespace().peekable();
    let group = match words.peek().map(|word| word.parse::<i64>()) {
        Some(Ok(group)) if GROUP_IDS.contains(&group) => {
            words.next();
            Some(group)
        }
        Some(Ok(_)) => return None,
        _ => None,
    };
    let mut request = InlineRequest {
        group,
        subgroup: if group.is_some() {
            InlineSubgroup::Both
        } else {
            InlineSubgroup::Own
        },
        date: None,
    };
    for word in words {
        let lower = word.to_lowercase();
        if matches!(
            lower.as_str(),
            "группа" | "гр" | "подгруппа" | "подгр" | "group" | "subgroup"
        ) {
            continue;
        }
        if matches!(lower.as_str(), "обе" | "все" | "all" | "both") {
            request.subgroup = InlineSubgroup::Both;
        } else if let Some(subgroup) = personal_subgroup(word) {
            request.subgroup = InlineSubgroup::One(subgroup);
        } else if let Some(day) = parse_day(word, today) {
            request.date = Some(day);
        } else {
            request.date = Some(parse_date(word, today).ok()?);
        }
    }
    Some(request)
}

/// Telegram expires unanswered inline queries.
const INLINE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(10);

enum Inline {
    Articles(Vec<InlineQueryResult>),
    Login,
    Nothing,
}

/// Only group schedules can be shared in inline mode.
pub async fn handle_inline(app: Arc<App>, query: InlineQuery) -> Result<()> {
    let id = query.from.id.0 as i64;
    let work = inline_inner(&app, id, &query.query);
    let outcome = tokio::select! {
        _ = app.cancel.cancelled() => return Ok(()),
        result = tokio::time::timeout(INLINE_DEADLINE, work) => result,
    };
    let login = InlineQueryResultsButton {
        text: crate::messages::INLINE_LOGIN.into(),
        kind: InlineQueryResultsButtonKind::StartParameter("login".into()),
    };
    let answer = app
        .bot
        .answer_inline_query(query.id, Vec::<InlineQueryResult>::new())
        .is_personal(true)
        .cache_time(60);
    let answer = match outcome {
        Err(_) => return Ok(()),
        Ok(Ok(Inline::Articles(articles))) => answer.results(articles),
        Ok(Ok(Inline::Login)) => answer.button(login).cache_time(0),
        Ok(Err(error)) if login_required(&error) => answer.button(login).cache_time(0),
        Ok(Ok(Inline::Nothing)) => answer.cache_time(0),
        Ok(Err(error)) => {
            tracing::warn!(user_id = id, error = %error, "inline query failed");
            answer.cache_time(0)
        }
    };
    // Telegram may discard a late answer.
    if let Err(error) = answer.await {
        tracing::debug!(user_id = id, %error, "inline answer not delivered");
    }
    Ok(())
}

/// Require a linked account and an explicit or saved group before loading shared results.
async fn inline_inner(app: &App, id: i64, query: &str) -> Result<Inline> {
    let today = app.now().date_naive();
    let Some(request) = inline_request(query, today) else {
        return Ok(Inline::Nothing);
    };
    let _guard = app.lock_user(id).await;
    let Some(account) = app.storage.account(id).await? else {
        return Ok(Inline::Login);
    };
    let Some(group) = request.group.or(account.group_id) else {
        return Ok(Inline::Nothing);
    };
    if !app.allow(id, false) {
        return Ok(Inline::Nothing);
    }
    let mut view = View::own(&account, request.date.unwrap_or(today));
    view.group = Some(group);
    view.show_all |= view.subgroup.is_empty();
    match request.subgroup {
        InlineSubgroup::Own => (),
        InlineSubgroup::Both => view.show_all = true,
        InlineSubgroup::One(subgroup) => {
            view.show_all = false;
            view.subgroup = subgroup.into();
        }
    }
    let loaded = app.load_schedule(&account, &view, false, true).await?;
    // Place the requested day closest to the input field.
    let tz = app.config.timezone;
    let mut dates: Vec<NaiveDate> = loaded
        .days
        .iter()
        .filter(|day| !non_school_day(day, &view, false))
        .filter_map(|day| day_date(&day.date, tz))
        .filter(|date| *date != view.date)
        .collect();
    dates.sort_unstable();
    dates.dedup();
    dates.push(view.date);
    let refs = app.load_references(id, loaded.session.as_deref()).await;
    let mut articles = Vec::with_capacity(dates.len());
    for date in dates {
        let mut day = view.clone();
        day.date = date;
        let text = app.render_shared(&refs, &day, &loaded)?;
        let article = InlineQueryResultArticle::new(
            format!(
                "{group}:{}:{date}",
                if day.show_all { "all" } else { &day.subgroup },
            ),
            render::inline_day(date, date == today),
            InputMessageContent::Text(InputMessageContentText::new(render::fit_text(
                &text,
                render::MESSAGE_LIMIT,
            ))),
        )
        .description(render::inline_title(group, &day));
        articles.push(InlineQueryResult::Article(article));
    }
    Ok(Inline::Articles(articles))
}
