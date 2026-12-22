//! Telegram timetables for KTK. [app] coordinates the site client, storage and message handlers.

pub mod app;
pub mod config;
pub mod credentials;
pub mod messages;
pub mod model;
pub mod render;
pub mod resilience;
pub mod storage;
pub mod systemd;
pub mod telegram;
pub mod workspace;

/// Include the Git revision when the build supplied one.
pub fn version() -> String {
    let version = env!("CARGO_PKG_VERSION");
    match option_env!("KTK_REVISION") {
        Some(hash) => format!("{version} ({hash})"),
        None => version.to_owned(),
    }
}
