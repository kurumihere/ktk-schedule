//! Account coordination, schedule delivery and background work.

use crate::{
    config::Config,
    credentials::Cipher,
    model::*,
    render::{self, Assets},
    storage::{Account, Storage},
    telegram,
    workspace::{self, CachedWeek, Site, Workspace},
};
use anyhow::{Result, anyhow};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use chrono_tz::Tz;
use futures::{StreamExt, stream};
use moka::future::Cache;
use std::{
    collections::{HashMap, VecDeque},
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

/// The rate-limited Telegram client shared by interactive and background requests.
pub type Telegram = Throttle<Bot>;
type ScheduleKey = (i64, u64, ScheduleScope, NaiveDate);

/// The saved session cannot be used for this request.
#[derive(Debug)]
pub struct LoginRequired;

impl std::fmt::Display for LoginRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the site session ended; the user has to sign in again")
    }
}

impl std::error::Error for LoginRequired {}

/// Identify session expiry even when the original error has additional context.
pub fn login_required(error: &anyhow::Error) -> bool {
    error.is::<LoginRequired>()
}

/// Preserve typed errors shared by concurrent cache requests.
fn unshare(error: Arc<anyhow::Error>) -> anyhow::Error {
    if error.is::<LoginRequired>() {
        LoginRequired.into()
    } else if let Some(api) = error.downcast_ref::<workspace::ApiError>() {
        workspace::ApiError(api.0).into()
    } else {
        anyhow!("{error:#}")
    }
}

/// One authenticated site client and the state last written to SQLite.
///
/// The generation separates weeks fetched by different clients for the same user.
/// Only the client that fetched a lesson knows its download routes.
pub struct Session {
    generation: u64,
    pub client: Workspace,
    /// Last persisted cookie header.
    saved_cookies: std::sync::Mutex<String>,
    /// Last persisted reference data.
    saved_refs: std::sync::Mutex<Weak<ReferenceData>>,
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
        }
    }

    /// Borrow the current room and bell data without cloning the underlying maps.
    pub async fn references(&self) -> Arc<ReferenceData> {
        self.client.references().await
    }
}

/// Shared services and short-lived state for one running bot.
///
/// Handlers and background jobs use [Self::lock_user] to serialize account changes.
/// Different users can load their schedules concurrently.
pub struct App {
    pub config: Config,
    pub site: Site,
    pub storage: Storage,
    pub bot: Telegram,
    pub bot_username: String,
    sessions: Cache<i64, Arc<Session>>,
    schedules: Cache<ScheduleKey, Arc<Mutex<CachedWeek>>>,
    pub downloads: Semaphore,
    limits: std::sync::Mutex<HashMap<(i64, bool), RateWindow>>,
    circuit: crate::resilience::Circuit,
    user_locks: std::sync::Mutex<HashMap<i64, Weak<Mutex<()>>>>,
    pub(crate) pending_logout: Cache<i64, MessageId>,
    pub pending_groups: Cache<i64, i32>,
    started: Instant,
    pub cancel: CancellationToken,
}

/// Accepted request times and the end of any temporary block for one rate limit.
#[derive(Default)]
struct RateWindow {
    times: VecDeque<Instant>,
    blocked: Option<Instant>,
}

/// A live week or an offline snapshot. Only live results have a download session.
pub struct Loaded {
    pub days: Arc<Vec<ScheduleDay>>,
    pub session: Option<Arc<Session>>,
    pub stale: bool,
}

impl App {
    /// Open storage and check the session key before accepting Telegram updates.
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

    /// Use the configured timezone for day boundaries and notification times.
    pub fn now(&self) -> DateTime<Tz> {
        Utc::now().with_timezone(&self.config.timezone)
    }

    /// Hold exclusive access to one account until the returned guard is dropped.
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

    /// Record an accepted request or reject it while the relevant limit is active.
    ///
    /// Login attempts and ordinary interactions have separate windows.
    pub fn allow(&self, id: i64, login: bool) -> bool {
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

    /// Combine persisted account counts with the current process uptime and session cache size.
    pub async fn stats(&self) -> Result<String> {
        let (users, notify, alerts) = self.storage.counts().await?;
        Ok(render::stats(
            users,
            notify,
            alerts,
            self.sessions.entry_count(),
            self.started.elapsed().as_secs(),
            self.config.notify_time,
        ))
    }
}

/// Keep the drain timeout below the systemd stop timeout.
const DRAIN: Duration = Duration::from_secs(25);

/// Start polling and background tasks, then drain in-flight work on shutdown.
///
/// The stop signal prevents new batches. Cancellation interrupts requests that
/// outlive the dispatcher drain period.
pub async fn run(config: Config) -> Result<()> {
    let http = teloxide::net::default_reqwest_settings()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(60))
        .build()?;
    let bot = Bot::with_client(&config.token, http).throttle(Limits::default());
    let me = bot.get_me().await?;
    let username = me.user.username.unwrap_or_default();
    let app = Arc::new(App::new(config, bot.clone(), username.clone()).await?);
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
    // Stop accepting work before cancelling unfinished requests.
    let stop = CancellationToken::new();
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    // Teloxide retries polling failures with backoff.
    let listener = teloxide::update_listeners::polling_default(bot).await;
    let listener_errors = Arc::new(|error: teloxide::RequestError| async move {
        tracing::warn!(%error, "telegram polling failed; retrying");
    });
    let dispatch = dispatcher.dispatch_with_listener(listener, listener_errors);
    tokio::pin!(dispatch);
    // The installer holds an exclusive lock while it can still restore the snapshot.
    let executable = std::fs::File::open("/proc/self/exe")?;
    crate::systemd::notify("READY=1");
    loop {
        match executable.try_lock_shared() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) => tokio::select! {
                _ = terminate.recv() => return Ok(()),
                _ = tokio::signal::ctrl_c() => return Ok(()),
                _ = tokio::time::sleep(Duration::from_millis(100)) => {},
            },
            Err(std::fs::TryLockError::Error(error)) => return Err(error.into()),
        }
    }
    drop(executable);
    let background = tokio::spawn(app.clone().background(stop.clone()));
    let alerts = tokio::spawn(app.clone().watch_changes(stop.clone()));
    let watchdog = tokio::spawn(crate::systemd::watchdog(stop.clone()));
    tracing::info!(%username, "bot started");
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
    for task in [background, alerts, watchdog] {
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

/// How the Telegram handler should proceed after applying a schedule action.
pub enum CallbackOutcome {
    /// Render the selected panel using the ordinary cache policy.
    Show,
    /// Discard the selected in-memory week before rendering.
    Refresh,
    /// Leave the current message unchanged.
    Done,
    /// Let the Telegram handler process a message-specific action.
    Unhandled,
}

/// Map schedule failures to a safe reply without exposing a site response.
pub fn failure(error: &anyhow::Error) -> &'static str {
    if login_required(error) {
        crate::messages::LOGIN_AGAIN
    } else if workspace::unauthorized(error) {
        crate::messages::NO_ACCESS
    } else {
        crate::messages::SCHEDULE_FAILED
    }
}

/// Distinguish rejected credentials from a site outage.
pub fn login_failure(error: &anyhow::Error) -> &'static str {
    if error.is::<workspace::CredentialsRejected>() {
        crate::messages::LOGIN_REJECTED
    } else {
        crate::messages::SITE_DOWN
    }
}

/// Split the command from its arguments at the first whitespace character.
pub fn command(text: &str) -> (&str, &str) {
    let text = text.trim();
    text.split_once(char::is_whitespace)
        .map(|(c, a)| (c, a.trim()))
        .unwrap_or((text, ""))
}

/// Accept only group numbers in the range supported by inline queries.
pub fn parse_group_id(text: &str) -> Option<i64> {
    text.trim()
        .parse::<i64>()
        .ok()
        .filter(|g| GROUP_IDS.contains(g))
}

mod alerts;
mod auth;
mod notifications;
mod schedule;

pub use notifications::notification_due;
