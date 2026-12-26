//! Command-line entry point for running the bot and checking deployments.

use anyhow::Result;
use std::io::IsTerminal;

const HELP: &str = "\
Telegram schedule bot for KTK

Usage: ktk-schedule [OPTION]

Run without options to start the bot.

Options:
      --check    Validate settings, apply migrations and check SQLite integrity
                 and saved sessions without contacting Telegram or KTK
      --env      Print a sample .env file with all settings
  -V, --version  Print the version and Git revision when available
  -h, --help     Show this help

Configuration:
  Set BOT_TOKEN and CREDENTIALS_SECRET in the environment or a local .env file.
  Environment variables override .env. Systemd credentials take precedence
  for both secrets.";

/// Handle informational flags before reading secrets or opening SQLite.
///
/// The deployment check runs migrations and verifies the local database without
/// starting the Telegram dispatcher or contacting KTK.
#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [flag] if flag == "--version" || flag == "-V" => {
            println!("ktk-schedule {}", ktk_schedule::version());
            return Ok(());
        }
        [flag] if flag == "--env" => {
            print!("{}", include_str!("../.env.example"));
            return Ok(());
        }
        [flag] if flag == "--help" || flag == "-h" => {
            println!("{HELP}");
            return Ok(());
        }
        [] => (),
        [flag] if flag == "--check" => (),
        _ => anyhow::bail!("unknown arguments; use --help"),
    }
    match dotenvy::dotenv() {
        Ok(_) => {}
        Err(dotenvy::Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(dotenvy::Error::Io(error)) => anyhow::bail!("cannot read .env ({error})"),
        // Parse errors may include a line containing secrets.
        Err(_) => anyhow::bail!("invalid .env syntax"),
    }
    let filter = match std::env::var("RUST_LOG") {
        Ok(value) if !value.trim().is_empty() => tracing_subscriber::EnvFilter::try_new(value)
            .map_err(|_| anyhow::anyhow!("invalid RUST_LOG filter"))?,
        Err(std::env::VarError::NotUnicode(_)) => anyhow::bail!("RUST_LOG must be UTF-8"),
        _ => "ktk_schedule=info,teloxide=warn".into(),
    };
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(std::io::stdout().is_terminal())
        .init();
    let config = ktk_schedule::config::Config::load()?;
    if !args.is_empty() {
        let cipher = ktk_schedule::credentials::Cipher::new(&config.secret)?;
        let storage = ktk_schedule::storage::Storage::open(&config.database_path, cipher).await?;
        let checked = storage.check_database().await;
        storage.close().await;
        checked?;
        println!("Configuration and SQLite are ready.");
        return Ok(());
    }
    tracing::info!(version = %ktk_schedule::version(), "Starting schedule bot");
    ktk_schedule::app::run(config).await
}
