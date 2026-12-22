//! KTK site sessions, timetable requests and session-bound downloads.

use crate::model::*;
use anyhow::{Context, Result, ensure};
use futures::{StreamExt, stream};
use reqwest::{
    Client as HttpClient, Method, RequestBuilder, Response, StatusCode, Url,
    cookie::{CookieStore, Jar},
    header::{HeaderMap, HeaderValue},
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, PoisonError},
    time::Duration,
};
use tokio::{
    io::AsyncWriteExt,
    sync::{Mutex, RwLock, Semaphore, SemaphorePermit},
};

pub const FILE_LIMIT: usize = 50 * 1024 * 1024;

/// A site status code, or no code when the response could not be decoded.
#[derive(Debug)]
pub struct ApiError(pub Option<StatusCode>);
impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(status) => write!(f, "workspace returned {status}"),
            None => f.write_str("workspace returned an unexpected response"),
        }
    }
}
impl std::error::Error for ApiError {}
/// Recognize both rejected sessions and denied access to a group.
pub fn unauthorized(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ApiError>()
        .is_some_and(|e| matches!(e.0, Some(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)))
}
fn rediscover(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ApiError>()
        .is_some_and(|e| matches!(e.0, None | Some(StatusCode::NOT_FOUND | StatusCode::GONE)))
}

/// The site rejected the credentials.
#[derive(Debug)]
pub struct CredentialsRejected(pub String);
impl std::fmt::Display for CredentialsRejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "credentials rejected: {}", self.0)
    }
}
impl std::error::Error for CredentialsRejected {}

/// Server functions can return an authentication error with HTTP 200.
/// Treat it as unauthorized to prevent a stale cache fallback.
fn server_error(value: &Value) -> Option<anyhow::Error> {
    let error = value.get("error").filter(|e| !e.is_null())?;
    let details = error.get("appError").unwrap_or(error);
    let field = |key: &str| {
        details
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    let (code, kind) = (field("code"), field("type"));
    let auth = ["auth", "session", "unauthor", "forbidden", "login"]
        .iter()
        .any(|word| code.contains(word) || kind.contains(word));
    Some(ApiError(auth.then_some(StatusCode::UNAUTHORIZED)).into())
}

/// Shared request limits and endpoint discovery state.
#[derive(Clone)]
pub struct Site {
    pub base: Url,
    pub device: String,
    pub permits: Arc<Semaphore>,
    discovery: Arc<Mutex<Discovery>>,
}

impl Site {
    /// Share the request budget and discovery cache across clients for this origin.
    pub fn new(base: Url, device: impl Into<String>, permits: Arc<Semaphore>) -> Self {
        Self {
            base,
            device: device.into(),
            permits,
            discovery: Arc::default(),
        }
    }
}

#[derive(Default)]
struct Discovery {
    checked: Option<std::time::Instant>,
    candidates: Candidates,
}

const MAX_LESSON_EXTRAS: usize = 40;

#[derive(Clone, Debug)]
struct DigitalFile {
    caption: String,
    extension: String,
    journal: i64,
    week_start: String,
    /// Personal timetable when absent.
    group: Option<String>,
}

const MAX_DIGITAL_FILES: usize = 4096;

/// The cookie jar, role, file routes and reference data of one site session.
///
/// Only request limits and endpoint discovery are shared across users via [Site].
pub struct Workspace {
    http: HttpClient,
    jar: Arc<Jar>,
    base: Url,
    permits: Arc<Semaphore>,
    discovery: Arc<Mutex<Discovery>>,
    endpoints: RwLock<Endpoints>,
    /// References accumulated across weeks.
    digital_refs: RwLock<Arc<ReferenceData>>,
    /// Session-specific download routes.
    digital_files: std::sync::Mutex<HashMap<i64, DigitalFile>>,
    pub subgroup: String,
    pub group: i64,
    pub teacher: String,
    pub session_id: String,
}

impl Workspace {
    fn new(site: &Site, jar: Arc<Jar>) -> Result<Self> {
        Ok(Self {
            http: http_client(&site.base, jar.clone())?,
            jar,
            base: site.base.clone(),
            permits: site.permits.clone(),
            discovery: site.discovery.clone(),
            endpoints: RwLock::default(),
            digital_refs: RwLock::default(),
            digital_files: std::sync::Mutex::default(),
            subgroup: String::new(),
            group: 0,
            teacher: String::new(),
            session_id: String::new(),
        })
    }
}

mod api;
mod auth;
mod discovery;
mod files;
mod http;
mod schedule;

pub use api::*;
pub use discovery::{Candidates, script_urls};
use http::{ensure_status, http_client};
pub(crate) use schedule::CachedWeek;
