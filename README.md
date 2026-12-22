# ktk-schedule

A Rust Telegram bot for [KTK](https://ktk.education-system.ru). Students and teachers can browse timetables, receive morning schedules and subscribe to changes. Inline queries share group schedules without private grades or homework.

## Run locally

Use the Rust toolchain pinned in `rust-toolchain.toml`. Build the bot and inspect the sample settings.

```sh
cargo build --locked
./target/debug/ktk-schedule --env
```

Set `BOT_TOKEN` and a stable, randomly generated `CREDENTIALS_SECRET` of at least 32 bytes. Keep the secret available for restores. Use a separate bot token and database for development. Systemd credentials take precedence over environment variables, which override the local `.env` file.

```sh
./target/debug/ktk-schedule --check
./target/debug/ktk-schedule
```

The check opens or creates the configured SQLite database, applies migrations and validates integrity, foreign keys and stored sessions. It does not contact Telegram or KTK. Run it on a copy when rehearsing an upgrade.

## Request flow

1. Telegram handlers check the chat, sender and message state. A per-user lock serializes changes with background deliveries.
2. The application resolves the account's schedule scope and week. Concurrent requests for the same session, scope and week share one fetch.
3. The workspace client decodes KTK responses and fetches lesson details as needed. A temporary outage can use the saved week. A denial of access bypasses that fallback.
4. The renderer separates private and shared output. Each editable message has its own saved navigation state.

Morning delivery uses the configured local time and a 30-minute catch-up window. Change alerts compare today and tomorrow with the previous snapshot, including across week boundaries. The first successful observation establishes a baseline. A failed multi-part delivery can repeat earlier parts on retry.

## SQLite and recovery

The schema starts at `migrations/0001_initial.sql`. SQLx verifies applied migration checksums on startup. A database with a different migration history requires a one-time transfer before deployment. Create a fresh database with `--check`, copy the application tables in a transaction with foreign keys enabled, then verify row counts and run `--check` again with the original encryption secret. Keep the fresh database's `_sqlx_migrations` table intact.

The bot stores account preferences separately from encrypted sessions, cached weeks, reference data, message views and alert snapshots. Login passwords are never saved. Expired sessions leave preferences intact. Signing out deletes the account and its dependent rows.

Daily backups use SQLite's backup API. Before deployment the installer rehearses the upgrade on a copy, then stops the service and takes a rollback snapshot. Restore the matching database and binary together when rolling back across schema versions. Keep the encryption secret separate from backups.

Run `cargo doc --locked --no-deps --open` for the module documentation. See [AGENTS.md](AGENTS.md) for development checks.
