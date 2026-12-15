use crate::{
    config::Config,
    credentials::Cipher,
    model::*,
    render::{self, Assets},
    storage::{Account, Storage},
    telegram,
    workspace::{self, Site, Workspace},
};
use anyhow::{Result, anyhow};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use chrono_tz::Tz;
use futures::{StreamExt, stream};
use moka::future::Cache;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, PoisonError, Weak},
    time::{Duration, Instant},
};
use teloxide::{
    adaptors::{Throttle, throttle::Limits},
    prelude::*,
    requests::RequesterExt,
    types::{InlineKeyboardMarkup, MessageId},
};
use tokio::sync::{Mutex, Semaphore};
use tokio_util::sync::CancellationToken;

pub type Telegram = Throttle<Bot>;
type ScheduleKey = (i64, u64, String, NaiveDate);

/// The site no longer accepts the account's session. No password is stored, so only the
/// user can sign in again; handlers answer with `tr!(LOGIN_AGAIN)`.
#[derive(Debug)]
pub struct LoginRequired;

impl std::fmt::Display for LoginRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the site session ended; the user has to sign in again")
    }
}

impl std::error::Error for LoginRequired {}

pub fn login_required(error: &anyhow::Error) -> bool {
    error.is::<LoginRequired>()
}

/// moka hands every waiting caller one shared error; keep the variants handlers branch on.
fn unshare(error: Arc<anyhow::Error>) -> anyhow::Error {
    if error.is::<LoginRequired>() {
        LoginRequired.into()
    } else if let Some(api) = error.downcast_ref::<workspace::ApiError>() {
        workspace::ApiError(api.0).into()
    } else {
        anyhow!("{error:#}")
    }
}

pub struct Session {
    // Attachment routes only exist in the Workspace that fetched the week.
    generation: u64,
    pub client: Workspace,
    docs: Cache<i64, Document>,
    /// Cookie header last written to `sessions`, so rotated cookies get persisted.
    saved_cookies: std::sync::Mutex<String>,
    /// References last written to `reference_cache`; unchanged ones are not rewritten.
    saved_refs: std::sync::Mutex<Option<Arc<ReferenceData>>>,
}

impl Session {
    fn new(client: Workspace, saved_cookies: String) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            generation: NEXT.fetch_add(1, Ordering::Relaxed),
            client,
            saved_cookies: std::sync::Mutex::new(saved_cookies),
            saved_refs: std::sync::Mutex::default(),
            docs: Cache::builder()
                .max_capacity(256)
                .time_to_live(Duration::from_secs(900))
                .build(),
        }
    }
    pub async fn references(&self) -> Arc<ReferenceData> {
        self.client.references().await
    }
    async fn document(&self, id: i64) -> Result<Document> {
        self.docs
            .try_get_with(id, self.client.document(id))
            .await
            .map_err(|e| anyhow!("{e}"))
    }
    pub async fn assets(
        &self,
        subjects: &[&Subject],
        teacher: bool,
        refresh: bool,
    ) -> Result<Assets> {
        let mut assets = Assets::default();
        if teacher {
            return Ok(assets);
        }
        if refresh {
            self.docs.invalidate_all();
        }
        let ids = limited_file_ids(
            subjects
                .iter()
                .flat_map(|s| s.extra_data.homework.files.iter().copied()),
        )?;
        let results = stream::iter(
            ids.into_iter()
                .map(|id| async move { self.document(id).await }),
        )
        .buffered(4)
        .collect::<Vec<_>>()
        .await;
        for doc in results.into_iter().flatten() {
            assets.documents.insert(doc.id, doc);
        }
        Ok(assets)
    }
}

pub struct App {
    pub config: Config,
    /// The college website and its shared request budget (12 concurrent requests).
    pub site: Site,
    pub storage: Storage,
    pub bot: Telegram,
    pub bot_username: String,
    sessions: Cache<i64, Arc<Session>>,
    schedules: Cache<ScheduleKey, Arc<Vec<ScheduleDay>>>,
    pub downloads: Semaphore,
    limits: std::sync::Mutex<HashMap<(i64, bool), RateWindow>>,
    circuit: crate::resilience::Circuit,
    user_locks: std::sync::Mutex<HashMap<i64, Weak<Mutex<()>>>>,
    pub(crate) pending_logout: Cache<i64, MessageId>,
    pub pending_groups: Cache<i64, i32>,
    started: Instant,
    pub cancel: CancellationToken,
}

#[derive(Default)]
struct RateWindow {
    times: VecDeque<Instant>,
    blocked: Option<Instant>,
}

pub struct Loaded {
    pub days: Arc<Vec<ScheduleDay>>,
    pub session: Option<Arc<Session>>,
    pub stale: bool,
}

impl App {
    pub async fn new(config: Config, bot: Telegram, bot_username: String) -> Result<Self> {
        let storage = Storage::open(&config.database_path, Cipher::new(&config.secret)?).await?;
        storage.check_secret().await?;
        let site = Site::new(
            config.base_url.clone(),
            config.device.clone(),
            Arc::new(Semaphore::new(12)),
        );
        Ok(Self {
            config,
            site,
            storage,
            bot,
            bot_username,
            sessions: Cache::builder()
                .max_capacity(512)
                .time_to_idle(Duration::from_secs(86400))
                .build(),
            schedules: Cache::builder()
                .max_capacity(2048)
                .time_to_live(Duration::from_secs(300))
                .support_invalidation_closures()
                .build(),
            pending_logout: Cache::builder()
                .max_capacity(512)
                .time_to_live(Duration::from_secs(300))
                .build(),
            pending_groups: Cache::builder()
                .max_capacity(512)
                .time_to_idle(Duration::from_secs(900))
                .build(),
            downloads: Semaphore::new(3),
            limits: std::sync::Mutex::default(),
            circuit: crate::resilience::Circuit::new(5, Duration::from_secs(30)),
            user_locks: std::sync::Mutex::default(),
            started: Instant::now(),
            cancel: CancellationToken::new(),
        })
    }

    pub fn now(&self) -> DateTime<Tz> {
        Utc::now().with_timezone(&self.config.timezone)
    }

    pub async fn lock_user(&self, id: i64) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = {
            let mut locks = self
                .user_locks
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(lock) = locks.get(&id).and_then(Weak::upgrade) {
                lock
            } else {
                let lock = Arc::new(Mutex::new(()));
                locks.insert(id, Arc::downgrade(&lock));
                lock
            }
        };
        lock.lock_owned().await
    }

    pub async fn allow(&self, id: i64, login: bool) -> bool {
        let now = Instant::now();
        let (window, max, block) = if login { (60, 5, 300) } else { (10, 8, 20) };
        let mut limits = self.limits.lock().unwrap_or_else(PoisonError::into_inner);
        let rate = limits.entry((id, login)).or_default();
        if rate.blocked.is_some_and(|end| now < end) {
            return false;
        }
        while rate
            .times
            .front()
            .is_some_and(|time| now.duration_since(*time) >= Duration::from_secs(window))
        {
            rate.times.pop_front();
        }
        if rate.times.len() >= max {
            rate.blocked = Some(now + Duration::from_secs(block));
            return false;
        }
        rate.times.push_back(now);
        true
    }

    pub async fn stats(&self) -> Result<String> {
        let (users, notify) = self.storage.counts().await?;
        Ok(render::stats(
            users,
            notify,
            self.sessions.entry_count(),
            self.started.elapsed().as_secs(),
            self.config.notify_time,
        ))
    }
}
/// Grace period for requests already in progress at shutdown; systemd allows 35 s in total.
const DRAIN: Duration = Duration::from_secs(25);

pub async fn run(config: Config) -> Result<()> {
    let http = teloxide::net::default_reqwest_settings()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(60))
        .build()?;
    let bot = Bot::with_client(&config.token, http).throttle(Limits::default());
    let me = bot.get_me().await?;
    let username = me.user.username.unwrap_or_default();
    let app = Arc::new(App::new(config, bot.clone(), username.clone()).await?);
    // The menu is a convenience: a failure must not keep the bot from starting.
    if let Err(error) = telegram::set_commands(&app).await {
        tracing::warn!(%error, "could not set the command menu");
    }
    let handler = dptree::entry()
        .branch(Update::filter_message().endpoint(telegram::handle_message))
        .branch(Update::filter_callback_query().endpoint(telegram::handle_callback))
        .branch(Update::filter_inline_query().endpoint(telegram::handle_inline));
    let mut dispatcher = Dispatcher::builder(bot.clone(), handler)
        .dependencies(dptree::deps![app.clone()])
        .worker_queue_size(16)
        .build();
    let shutdown = dispatcher.shutdown_token();
    // `stop` ends polling and scheduling; `app.cancel` aborts whatever outlives the drain.
    let stop = CancellationToken::new();
    let background = tokio::spawn(app.clone().background(stop.clone()));
    let watchdog = tokio::spawn(crate::systemd::watchdog(stop.clone()));
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    // Connection resets on long polling are routine; teloxide retries with backoff.
    let listener = teloxide::update_listeners::polling_default(bot).await;
    let listener_errors = Arc::new(|error: teloxide::RequestError| async move {
        tracing::warn!(%error, "telegram polling failed; retrying");
    });
    let dispatch = dispatcher.dispatch_with_listener(listener, listener_errors);
    tokio::pin!(dispatch);
    tracing::info!(%username, "bot started");
    crate::systemd::notify("READY=1");
    let dispatch_ended = tokio::select! {
        _ = &mut dispatch => true,
        _ = tokio::signal::ctrl_c() => false,
        _ = terminate.recv() => false,
    };
    tracing::info!("shutting down");
    crate::systemd::notify("STOPPING=1");
    stop.cancel();
    if tokio::time::timeout(DRAIN, async {
        if !dispatch_ended {
            // The dispatcher drains its workers while it is being polled.
            let _ = shutdown.shutdown();
            (&mut dispatch).await;
        }
    })
    .await
    .is_err()
    {
        tracing::warn!("requests still running after {DRAIN:?}; cancelling them");
    }
    app.cancel.cancel();
    for task in [background, watchdog] {
        if tokio::time::timeout(Duration::from_secs(3), task)
            .await
            .is_err()
        {
            tracing::warn!("background task did not stop in time");
        }
    }
    app.storage.close().await;
    anyhow::ensure!(!dispatch_ended, "telegram dispatcher stopped unexpectedly");
    Ok(())
}

pub enum CallbackOutcome {
    Show,
    Done,
    Unhandled,
}

/// The reply for a failed request: a lost session needs the user, anything else just failed.
pub fn failure(error: &anyhow::Error) -> &'static str {
    if login_required(error) {
        tr!(LOGIN_AGAIN)
    } else {
        tr!(SCHEDULE_FAILED)
    }
}

/// The reply for a failed sign-in: wrong credentials, or the site did not answer.
pub fn login_failure(error: &anyhow::Error) -> &'static str {
    if error.is::<workspace::CredentialsRejected>() {
        tr!(LOGIN_REJECTED)
    } else {
        tr!(SITE_DOWN)
    }
}

pub fn command(text: &str) -> (&str, &str) {
    let text = text.trim();
    text.split_once(char::is_whitespace)
        .map(|(c, a)| (c, a.trim()))
        .unwrap_or((text, ""))
}

pub fn parse_group_id(text: &str) -> Option<i64> {
    text.trim()
        .parse::<i64>()
        .ok()
        .filter(|g| (1..=100_000).contains(g))
}

mod auth;
mod notifications;
mod schedule;

pub use notifications::notification_due;
