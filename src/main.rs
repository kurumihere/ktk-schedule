use anyhow::Result;
use std::io::IsTerminal;

const HELP: &str = "\
Telegram schedule bot for KTK

Usage: ktk-schedule [OPTION]

Run without options to start the bot.

Options:
      --check    Validate settings, apply SQLite migrations and check saved
                 session decryption without contacting Telegram or KTK
      --env      Print a sample .env file with all settings
  -V, --version  Print the version and Git revision when available
  -h, --help     Show this help

Configuration:
  Set BOT_TOKEN and CREDENTIALS_SECRET in the environment or a local .env file.
  Environment variables override .env. Systemd credentials take precedence
  for both secrets.";

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [flag] if flag == "--version" || flag == "-V" => {
            let version = env!("CARGO_PKG_VERSION");
            match option_env!("KTK_REVISION") {
                Some(hash) => println!("ktk-schedule {version} ({hash})"),
                None => println!("ktk-schedule {version}"),
            }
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
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "ktk_schedule=info,teloxide=warn".into()),
        )
        // journald stores raw bytes: colors only for a human at a terminal.
        .with_ansi(std::io::stdout().is_terminal())
        .init();
    let config = ktk_schedule::config::Config::load()?;
    if !args.is_empty() {
        let cipher = ktk_schedule::credentials::Cipher::new(&config.secret)?;
        let storage = ktk_schedule::storage::Storage::open(&config.database_path, cipher).await?;
        let checked = storage.check_secret().await;
        storage.close().await;
        checked?;
        println!("Configuration and SQLite are ready.");
        return Ok(());
    }
    ktk_schedule::app::run(config).await
}
