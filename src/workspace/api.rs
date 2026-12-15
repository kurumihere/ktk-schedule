use super::http::{JSON_LIMIT, read_body};
use super::*;

#[derive(Clone, Default)]
pub(super) struct Endpoints {
    pub(super) personal: String,
    pub(super) group: String,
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
        pub(super) enum ServerFn { $($name,)+ }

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

impl Workspace {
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
    pub(super) async fn call(&self, function: ServerFn, fields: &[(&str, &str)]) -> Result<Value> {
        let fields: Vec<_> = fields.iter().map(|(k, v)| (*k, Field::Text(v))).collect();
        self.call_fields(function, &fields).await
    }

    pub(super) async fn call_fields(
        &self,
        function: ServerFn,
        fields: &[(&str, Field<'_>)],
    ) -> Result<Value> {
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
