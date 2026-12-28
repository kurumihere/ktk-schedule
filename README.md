# ktk-schedule

A Telegram bot for checking your class schedule on [KTK](https://ktk.education-system.ru).
It can send you the day's classes every morning and let you know when the schedule changes.

## Using the bot

Open a private chat, send `/start` and sign in with your KTK account.
The bot speaks Russian.

| Message | What you get |
| --- | --- |
| `/schedule` | Today's classes |
| `/schedule завтра` | Tomorrow's classes |
| `/schedule 05.11` | Classes on November 5 |
| `/notify_on 07:30` | A daily schedule at 07:30 |
| `/notify_off` | No more morning messages |
| `/logout` | Sign out and delete your saved data |

You can turn on change alerts for today and tomorrow separately in the notification settings.
If KTK is down, the bot shows the last saved schedule when available.

## Running locally

Install Rust with rustup and copy the [example configuration](.env.example) to `.env`
if you don't already have one.

- Set `BOT_TOKEN` to a test bot token from [@BotFather](https://t.me/BotFather).
- Generate `CREDENTIALS_SECRET` with `openssl rand -base64 32`. Keep the same key across restarts. Changing it invalidates saved sessions and caches.

Run these commands from the repository root with the toolchain pinned in [rust-toolchain.toml](rust-toolchain.toml).

```sh
cargo run --locked -- --check
cargo run --locked
```

The first command applies SQLite migrations and checks the database and saved sessions
without contacting Telegram or KTK. The second starts the bot.

## License

[BSD 3-Clause](LICENSE)
