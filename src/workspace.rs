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
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::AsyncWriteExt,
    sync::{Mutex, RwLock, Semaphore, SemaphorePermit},
};

const JSON_LIMIT: usize = 4 * 1024 * 1024;
pub const FILE_LIMIT: usize = 50 * 1024 * 1024;
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36";
const MAX_SCRIPTS: usize = 64;
const MAX_CANDIDATES: usize = 128;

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
    pub fn new(base: Url, device: impl Into<String>, permits: Arc<Semaphore>) -> Self {
        Self {
            base,
            device: device.into(),
            permits,
            discovery: Arc::default(),
        }
    }
}

/// Discovery results are the same for every account, so one crawl serves all sessions.
/// `generation` lets a session that saw a stale address force exactly one fresh crawl.
#[derive(Default)]
struct Discovery {
    generation: u64,
    candidates: Option<Candidates>,
}

#[derive(Clone, Default)]
struct Endpoints {
    personal: String,
    group: String,
    sign_in: String,
    logout: String,
    student_homework: String,
    student_webinar: String,
    group_homework: String,
    group_webinar: String,
}

macro_rules! server_functions {
    ($($name:ident => $method:ident, $path:ident, $slot:ident;)+) => {
        #[derive(Clone, Copy, Debug)]
        enum ServerFn { $($name,)+ }

        impl ServerFn {
            fn method(self) -> Method {
                match self { $(Self::$name => Method::$method,)+ }
            }

            fn default_path(self) -> &'static str {
                match self { $(Self::$name => $path,)+ }
            }

            fn slot(self, endpoints: &mut Endpoints) -> &mut String {
                match self { $(Self::$name => &mut endpoints.$slot,)+ }
            }
        }
    };
}

server_functions! {
    SignIn => POST, DEFAULT_DIGITAL_SIGN_IN, sign_in;
    Logout => POST, DEFAULT_DIGITAL_LOGOUT, logout;
    // A session has one personal timetable, either student or teacher.
    Student => GET, DEFAULT_DIGITAL_STUDENT, personal;
    Teacher => GET, DEFAULT_DIGITAL_TEACHER, personal;
    Group => GET, DEFAULT_DIGITAL_GROUP, group;
    StudentHomework => GET, DEFAULT_DIGITAL_STUDENT_HOMEWORK, student_homework;
    StudentWebinar => GET, DEFAULT_DIGITAL_STUDENT_WEBINAR, student_webinar;
    GroupHomework => GET, DEFAULT_DIGITAL_GROUP_HOMEWORK, group_homework;
    GroupWebinar => GET, DEFAULT_DIGITAL_GROUP_WEBINAR, group_webinar;
}

impl ServerFn {
    fn can_rediscover(self) -> bool {
        matches!(
            self,
            Self::SignIn | Self::Student | Self::Teacher | Self::Group | Self::Logout
        )
    }

    fn discovered(self, candidates: &Candidates) -> Option<&String> {
        match self {
            Self::SignIn => candidates.digital_sign_in.as_ref(),
            Self::Student => candidates.digital_student_schedule.as_ref(),
            Self::Teacher => candidates.digital_teacher_schedule.as_ref(),
            Self::Group => candidates.digital_group_schedule.as_ref(),
            Self::Logout => candidates.digital_logout.as_ref(),
            // Discovery cannot distinguish these endpoints.
            Self::StudentHomework
            | Self::StudentWebinar
            | Self::GroupHomework
            | Self::GroupWebinar => None,
        }
    }
}

#[derive(Clone, Default)]
pub struct Candidates {
    pub digital_sign_in: Option<String>,
    pub digital_student_schedule: Option<String>,
    pub digital_teacher_schedule: Option<String>,
    pub digital_group_schedule: Option<String>,
    pub digital_logout: Option<String>,
}

pub const DEFAULT_DIGITAL_SIGN_IN: &str =
    "/_serverFn/9cd5b48fd0588913cb64c83d8ae2b42d5f3e97ed5dd47dc10f211cdc2322c1f6";
pub const DEFAULT_DIGITAL_STUDENT: &str =
    "/_serverFn/85d2195b8f64b023a2c16160b65ef47139dea3a839096c4b75b3888cda49f16c";
pub const DEFAULT_DIGITAL_TEACHER: &str =
    "/_serverFn/9fd2616a2ecddd56f79974f2111a13f2c9d89265cb6832c8c9e7ae2939e56f4a";
pub const DEFAULT_DIGITAL_GROUP: &str =
    "/_serverFn/d418f54f8d5ba132bd168b1792cc8f0efbff634c7861f6aa66890cb9f7103c05";
pub const DEFAULT_DIGITAL_LOGOUT: &str =
    "/_serverFn/2e1ca1208f926608597adee62b6f7a786ebfd7e01b208963ecb9bee6e800f9f5";
pub const DEFAULT_DIGITAL_STUDENT_HOMEWORK: &str =
    "/_serverFn/6856a131ea327da0ae2769d0e8b9950bce030194dda15acd331dd5ad2c273f38";
pub const DEFAULT_DIGITAL_STUDENT_WEBINAR: &str =
    "/_serverFn/b218948fba15961755e1cf6c0742e352d8709719e99ac7bd3e06315787e13650";
const DEFAULT_DIGITAL_GROUP_HOMEWORK: &str =
    "/_serverFn/c45239ec7e4dc5b1d502259920ddafa06eec8ce3391ba127bd60b4e86e07c60b";
const DEFAULT_DIGITAL_GROUP_WEBINAR: &str =
    "/_serverFn/b45e772e2c78dafc8e71009e176b018dc30498e626381ce78c54098424cb9335";
const MAX_LESSON_EXTRAS: usize = 40;

/// Allow only same-origin redirects without credentials.
fn http_client(base: &Url, jar: Arc<Jar>) -> Result<HttpClient> {
    let origin = base.origin();
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("sec-fetch-site", "same-origin"),
        ("sec-fetch-mode", "cors"),
        ("sec-fetch-dest", "empty"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    Ok(HttpClient::builder()
        .cookie_provider(jar)
        .default_headers(headers)
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("too many redirects")
            } else if attempt.url().origin() != origin {
                attempt.error("cross-origin redirect is forbidden")
            } else if !attempt.url().username().is_empty() || attempt.url().password().is_some() {
                attempt.error("redirect credentials are forbidden")
            } else {
                attempt.follow()
            }
        }))
        .build()?)
}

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

pub struct Workspace {
    http: HttpClient,
    jar: Arc<Jar>,
    base: Url,
    permits: Arc<Semaphore>,
    discovery: Arc<Mutex<Discovery>>,
    discovery_seen: AtomicU64,
    endpoints: RwLock<Endpoints>,
    /// References accumulated across weeks.
    digital_refs: RwLock<Arc<ReferenceData>>,
    /// Session-specific download routes.
    digital_files: std::sync::Mutex<HashMap<i64, DigitalFile>>,
    pub subgroup: String,
    pub group: i64,
    pub teacher: String,
    branch: String,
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
            discovery_seen: AtomicU64::new(0),
            endpoints: RwLock::default(),
            digital_refs: RwLock::default(),
            digital_files: std::sync::Mutex::default(),
            subgroup: String::new(),
            group: 0,
            teacher: String::new(),
            branch: String::new(),
            session_id: String::new(),
        })
    }

    /// Send under a request permit, retrying idempotent requests on 5xx, connection errors
    /// and timeouts. The permit is returned so the caller reads the body under it.
    async fn send(
        &self,
        request: impl Fn() -> RequestBuilder,
        idempotent: bool,
    ) -> Result<(Response, SemaphorePermit<'_>)> {
        let attempts = if idempotent { 3 } else { 1 };
        let mut attempt = 0;
        loop {
            let permit = self.permits.acquire().await?;
            attempt += 1;
            let retry = attempt < attempts;
            match request().send().await {
                Ok(response) if retry && response.status().is_server_error() => (),
                Ok(response) => return Ok((response, permit)),
                Err(error) if retry && (error.is_connect() || error.is_timeout()) => (),
                Err(error) => return Err(error.without_url().into()),
            }
            drop(permit);
            tokio::time::sleep(Duration::from_millis(100 << (attempt - 1))).await;
        }
    }

    fn endpoint_url(&self, path: &str) -> Result<Url> {
        ensure!(!path.is_empty(), "workspace endpoint unavailable");
        let url = self.base.join(path)?;
        ensure!(
            url.origin() == self.base.origin(),
            "API endpoint has a different origin"
        );
        Ok(url)
    }

    async fn request(&self, url: Url, limit: usize) -> Result<Vec<u8>> {
        let (response, _permit) = self
            .send(
                || {
                    self.http
                        .get(url.clone())
                        .header("Referer", self.base.as_str())
                        .header("Accept", "application/json,text/html,*/*")
                        .header("X-Requested-With", "XMLHttpRequest")
                },
                true,
            )
            .await?;
        ensure_status(&response)?;
        read_body(response, limit).await
    }

    async fn get_text(&self, url: Url) -> Result<String> {
        Ok(String::from_utf8(self.request(url, JSON_LIMIT).await?)?)
    }

    async fn call_once(
        &self,
        function: ServerFn,
        path: &str,
        fields: &[(&str, Field<'_>)],
    ) -> Result<Value> {
        let url = self.endpoint_url(path)?;
        let payload = seroval_fields(fields);
        let referer = match function {
            ServerFn::SignIn => self.base.join("/welcome?redirect=%2F")?,
            _ => self.base.clone(),
        };
        let method = function.method();
        let (response, _permit) = self
            .send(
                || {
                    let request = if method == Method::GET {
                        let mut url = url.clone();
                        url.query_pairs_mut()
                            .append_pair("payload", &payload.to_string());
                        self.http.get(url)
                    } else {
                        self.http.post(url.clone()).json(&payload)
                    };
                    request
                        .header("Origin", self.base.origin().ascii_serialization())
                        .header("Referer", referer.as_str())
                        .header("x-tsr-serverfn", "true")
                        .header("x-application-storage-mode", "ordinary")
                        .header(
                            "Accept",
                            "application/x-tss-framed, application/x-ndjson, application/json",
                        )
                },
                method == Method::GET,
            )
            .await?;
        ensure_status(&response)?;
        let body = read_body(response, JSON_LIMIT).await?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| ApiError(None))?;
        decode_seroval(&raw)
    }

    /// Refresh stale function IDs once after a site update.
    async fn call(&self, function: ServerFn, fields: &[(&str, &str)]) -> Result<Value> {
        let fields: Vec<_> = fields.iter().map(|(k, v)| (*k, Field::Text(v))).collect();
        self.call_fields(function, &fields).await
    }

    async fn call_fields(&self, function: ServerFn, fields: &[(&str, Field<'_>)]) -> Result<Value> {
        let path = {
            let mut endpoints = self.endpoints.write().await;
            let slot = function.slot(&mut endpoints);
            if slot.is_empty() {
                *slot = function.default_path().into();
            }
            slot.clone()
        };
        let error = match self.call_once(function, &path, fields).await {
            Err(error) if rediscover(&error) && function.can_rediscover() => error,
            result => return result,
        };
        let Ok(candidates) = self.discover(true).await else {
            return Err(error);
        };
        let Some(found) = function
            .discovered(&candidates)
            .filter(|found| **found != path)
            .cloned()
        else {
            return Err(error);
        };
        tracing::info!(function = ?function, "server function moved; using rediscovered address");
        *function.slot(&mut *self.endpoints.write().await) = found.clone();
        self.call_once(function, &found, fields).await
    }
}
fn ensure_status(response: &Response) -> Result<()> {
    if response.status() != StatusCode::OK {
        return Err(ApiError(Some(response.status())).into());
    }
    Ok(())
}
async fn read_body(response: Response, limit: usize) -> Result<Vec<u8>> {
    ensure!(
        response
            .content_length()
            .is_none_or(|size| size <= limit as u64),
        "response exceeds size limit"
    );
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.without_url())?;
        ensure!(
            bytes.len().saturating_add(chunk.len()) <= limit,
            "response exceeds size limit"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

mod auth;
mod discovery;
mod files;
mod schedule;

pub use discovery::script_urls;
