# AGENTS.md - ktk-schedule

KTK college schedule bot for Telegram and VK, written in Rust (`teloxide`, `sqlx`/SQLite, `reqwest`).
It is a single binary (`ktk-schedule`), not a web service or library.
In production it talks to the digital platform `https://ktk.education-system.ru/` (TanStack Start server functions using the seroval wire format); the legacy `workspace.ktk-45.ru` REST site is also supported and covered by tests.

## 1. Repository layout

- `src/main.rs` - CLI (`--help`, `--version`, `--check`), dotenv loading, tracing (plain text unless stdout is a terminal), starts `app::run`.
- `src/lib.rs` - re-exports `pub mod` items so `tests/` can access internal modules.
- `src/app.rs` - `App`, `Session`, `Loaded`, `LoginRequired`; moka caches, rate limiter, circuit breaker, sign-in/out, `load`/`resolve`/`show`/`present`, notifications, `run` (dispatcher, VK loop, two-phase shutdown).
- `src/telegram.rs` - commands, `schedule:*` callbacks, keyboards, `/announce`, inline queries, file download.
- `src/vk.rs` - VK Bots Long Poll loop, paced API client (`VkClient`), keyboards, handlers.
- `src/workspace.rs` - signed-in site session (`Workspace`): `Platform`, `Site`, discovery, server functions, legacy REST, files.
- `src/model.rs` - schedule data, `View`/`Screen`/`Week`, date helpers, seroval codec, digital week parser, `SessionRecord`, `ReferenceData`, limits.
- `src/render.rs` - all user-facing text, schedule formatting, week labels, `fit_text`.
- `src/storage.rs` - SQLite persistence (`accounts`, `sessions`, `schedules`, `views`, `reference_cache`) with sealing via `Cipher`.
- `src/credentials.rs` - AES-256-GCM `cache:v1:` sealing bound to a context tuple.
- `src/config.rs` - `Config::load` / `Config::from_values`; secrets from systemd credentials or env.
- `src/systemd.rs` - `sd_notify` over `$NOTIFY_SOCKET` (`READY`, `WATCHDOG`, `STOPPING`), without libsystemd.
- `src/resilience.rs` - `Circuit` breaker (5 failures -> 30 s cooldown -> single probe).
- `migrations/0001..0005_*.sql` - SQLite schema history, applied by `sqlx::migrate!()` in `Storage::open` (`0005` is the current schema).
- `tests/support/mod.rs` - test harnesses: `College` (legacy wiremock site), `Digital` (digital platform mock answering in seroval), `telegram_server()`, `app()`, `digital_app()`, `vk_app()`.
- `tests/*.rs` - integration tests; `tests/har.rs` replays a private HAR capture (ignored by default).
- `deploy/` - systemd unit templates and daily backup timer.
- `.github/` - `ci.yml` (`test` + `deploy`), `dependabot.yml` (auto-merge).
- `.env.example` - local config template (`.env` is gitignored).

Generated artifacts (`target/`, `data/`, `*.sqlite3*`, `*.har`) are untracked.

## 2. Security and design invariants

1. **Private chat first.** `/login`, `/logout`, `/schedule`, `/notify_*`, personal buttons, `/stats`, and `/announce` only run in private chats: Telegram checks `private()` (`chat.is_private() && from.id == chat.id`), and VK checks `peer_id == from_id`. In group chats, non-command messages are ignored. Telegram inline mode (`telegram::handle_inline`) can post into any chat, so it only renders a `group:` scope via `App::render_shared` / `render::shared_schedule` (no marks, tasks, or files; only webinars and live lesson times at send time).
2. **Passwords are never stored or logged.** `/login` sends the password to the site once (`App::sign_in`) and stores only the resulting sealed site session (`sessions` table). When a session is rejected, `LoginRequired` prompts the user to sign in again. In Telegram, the `/login` message is deleted before processing; if `delete_message` fails, login is aborted.
3. **HTTPS only, no credentials in URLs.** `KTK_BASE_URL` and `VK_API_URL` must be HTTPS without userinfo (`config.rs:https_url`). Redirects stay same-origin without userinfo, and file links must match the site origin (`workspace.rs:http_client/download`). Loopback HTTP is only permitted in `tests/support/mod.rs`. Errors that may contain a secret URL (such as a VK long poll key) are logged `without_url()`.
4. **Per-user cache scopes.** Cache scope is `personal`, `group:{id}`, or `teacher:{hash}` (`View::scope`). Another group's schedule is always fetched separately; grades and homework from `personal` never leak into a `group:` scope.
5. **All persisted data is sealed.** Sessions, schedules, views, and reference data pass through `Storage::seal` / `Storage::unseal` (`cache:v1:`, AES-256-GCM, bound to contexts `("sessions", id)`, `("schedules", id, scope, week)`, `("views", id, message)`, `("references", id)`). `CREDENTIALS_SECRET` must remain stable; `Storage::check_secret` rejects a secret that cannot decrypt existing sessions.
6. **Hard limits.** `MAX_ATTACHMENTS = 64`, attachment depth 32 / 4096 nodes, `JSON_LIMIT = 4 MiB`, `FILE_LIMIT = 50 MiB`, seroval `MAX_SEROVAL_NODES = 1 Mi` (prevents reference amplification), and dates within `MAX_DAYS_FROM_TODAY = 3650`.
7. **No unsafe code.** `Cargo.toml` sets `unsafe_code = "forbid"` (which also forbids `std::env::set_var` in tests).
8. **Centralized user-facing text.** All bot copy lives in `render.rs` and is kept short and neutral without greetings or promotion (enforced by `tests/domain.rs:bot_texts_stay_short_neutral_and_free_of_promotion`). VK links to Telegram only via `render::TELEGRAM_BOT`.

## 3. Callbacks, commands, and inline mode

Callbacks always start with `schedule:`; any other payload is ignored.

| Group | Meaning | Example |
|---|---|---|
| `schedule:week:prev/next/select/page:{-1,1}/open:{millis}/today` | week navigation | `schedule:week:open:1725147600000` |
| `schedule:prev/next/today/refresh` | day navigation | `schedule:refresh` |
| `schedule:day:{index}` | day from `loaded.days` | `schedule:day:3` |
| `schedule:subgroup:left/right/all` | subgroup filter (Telegram, students) | `schedule:subgroup:left` |
| `schedule:subgroup:menu`, `schedule:subgroup:set:{left,right,all}` | VK subgroup menu and filter buttons | `schedule:subgroup:set:all` |
| `schedule:my` | return to own schedule | `schedule:my` |
| `schedule:group:select` + number + `schedule:back` | view another group's schedule | `schedule:group:select` |
| `schedule:download` | files of the day (VK replies with the Telegram link) | `schedule:download` |

Invalid payloads (missing `schedule:` prefix, malformed index like `schedule:day:01x`, wrong case like `Group:269`) are ignored in VK or return an error in Telegram.

Commands: `/start`, `/my_id`, `/login`, `/logout`, `/schedule [date]`, `/notify_on`, `/notify_off`, `/stats`, `/announce`. VK also accepts `/refresh`, `/my`, and Russian aliases (`"Начать"`, `"Обновить"`, `"Моё"` in any case). Both platforms parse commands with `telegram::command`. Help texts are `render::HELP` and `render::VK_HELP`. Telegram's `/` command menu is registered at startup by `telegram::set_commands` for private chats using `render::COMMANDS` (plus `OWNER_COMMANDS` in the owner's chat).

Inline mode (Telegram only): `@bot [group] [subgroup] [date]`, parsed by `telegram::inline_request` (e.g. `369`, `369 1`, `369 2 05.11`, `369 1 чт`, `369 обе завтра`; weekday names via `model::parse_day`; omitted group defaults to the user's own group and subgroup). Results present a day picker with the week's other days that have lessons first and the requested day (defaulting to today) last, marked `is_personal` and cached for 60 s. Users without a session receive empty results with the `INLINE_LOGIN` button (`/start login`).

Subgroups are stored canonically as `left` / `right`, normalized from user input by `personal_subgroup()` (e.g. `1` / `первая` / `left` -> `left`) and formatted via `subgroup_label()`.

## 4. Request and callback flow

Handlers acquire `lock_user(id)`, load the `View` from storage, mutate it, render, and persist:

```rust
let _guard = app.lock_user(id).await;
let Some(a) = account(app, id).await? else { return Ok(()); };
let Some(mut view) = app.storage.view(id, message.0).await? else { /* stale */ return Ok(()); };
// match on `data`, e.g. view.select_date(...); view.screen = Screen::Schedule;
app.show(&a, &view, Some(message), refresh).await
```

- Stale views, missing accounts, and buttons belonging to another user return early (`callback_inner`, `vk::handle_callback`).
- Errors are logged with `tracing::warn!` and mapped to static `render` messages: `telegram::failure(&error)` returns `LOGIN_AGAIN` for `LoginRequired` or `SCHEDULE_FAILED` otherwise; `telegram::login_failure` returns `LOGIN_REJECTED` (for typed `CredentialsRejected`) or `SITE_DOWN`. Raw debug output (`{:?}`) is never shown to users.

## 5. Module boundaries

| Responsibility | Module |
|---|---|
| Dates, weeks, visibility (`week_start`, `shift`, `Week`, `day_date`, `parse_date`, `parse_day`, `within_reach`, `visible_subjects*`, `non_school_day*`, `infer_subgroup`) | `model.rs` |
| seroval encode/decode, digital week parsing | `model.rs` |
| Texts, emoji, declensions, UTF-16 truncation | `render.rs` |
| Site HTTP, discovery, retries, server functions, files | `workspace.rs` |
| Sealing | `credentials.rs` + `Storage::seal/unseal` |
| SQL, migrations | `storage.rs` + `migrations/*.sql` |
| Keyboards, commands, callbacks | `telegram.rs`, `vk.rs` |
| Caches, sessions, circuit, rate limit, background, shutdown | `app.rs` |
| Env and credentials | `config.rs` (`from_values` is pure) |

Single sources of truth:
- Lesson timings: `render::timings`
- Privacy checks: `private()` / `owner()` in `telegram.rs` and the `peer_id == from_id` check in `vk.rs`
- Stale-cache fallback: `App::load`
- Sunday "today = next week" roll-forward: `App::resolve`

## 6. Core modules and entry points

| Path | ~Lines | Owns | Notes |
|---|---|---|---|
| `src/workspace.rs` | 1340 | `Platform`/`Site`/`Workspace`, `call`/`call_once`, `discover`/`crawl`, legacy `refresh` probing, files | Server function IDs change on site deploys; rediscovery handles 404s. |
| `src/model.rs` | 1250 | Schedule types, seroval codec, `digital_week`, `View::scope`, limits | Supports two legacy shapes (`Date` / `DayList`) plus digital `days`/`pages`/`pairs` and `ordinary`/`directions`. |
| `src/vk.rs` | 1190 | Long poll loop, `VkClient` pacing, handlers | Inline keyboards enforce `<= 6` rows, `<= 10` buttons, labels `<= 40` chars (`tests/vk.rs`). |
| `src/app.rs` | 980 | Sessions, `load`, `resolve`, `render_schedule_content`, `notify_one`, `run` | Caches `sessions`/`schedules`/`pending_groups`; 12 fetch permits, 3 download permits, 45/120 s deadlines. |
| `src/telegram.rs` | 730 | Commands, callbacks, download, announce | Enforces privacy, login `delete_message` guard, and private-only owner tools. |
| `src/render.rs` | 470 | All texts, `schedule`, `fit_text` | Telegram limit is 4096 UTF-16 units; `fit_text` truncates on `char` boundaries and appends `…`. |
| `src/storage.rs` | 360 | Tables, sealing, pruning | Single SQLite connection, WAL, `synchronous=NORMAL`, `secure_delete=ON`; `save_account` clears user caches. |

Key abstractions:
- `App::load(&account, &view, refresh)` - returns days + session + `stale` flag; falls back to SQLite on site failure; raises `LoginRequired` when the site rejects the session.
- `App::resolve` - resolves the `(View, Loaded)` pair actually displayed (advancing Sunday to next week).
- `Session::references` / `Session::assets` - holds reference data (in-memory for digital, 1 h cache for legacy) and attachments.
- `App::session(&account)` - returns the in-memory or restored site session (`Workspace::login` is only called inside `sign_in`).
- `App::allow(id, login)` - rate limiter: login 5/60 s (300 s block), other actions 8/10 s (20 s block), shared across Telegram and VK.
- `App::lock_user(id)` - per-user mutex guarding account and view mutations.
- `Workspace::call(ServerFn, fields)` / `call_fields` (typed `Field::Number`) - invokes a digital server function with automatic rediscovery.

## 7. Key helpers by module

- `model.rs`: `personal_subgroup`, `subgroup_label`, `week_start`, `shift`, `week_millis`, `Week::new/academic_year`, `academic_year_start`, `within_reach`, `day_date`, `parse_date`, `parse_day`, `visible_subjects(_scoped)`, `non_school_day(_scoped)`, `infer_subgroup`, `attachment_ids`, `limited_file_ids`, `parse_schedule`, `parse_digital_schedule`, `digital_week`, `seroval_escape/unescape/request`, `seroval_fields` + `Field`, `decode_seroval`, `null_default`, `positive_id`, `ReferenceData::merge/is_empty`, `PlatformUser`.
- `render.rs`: `signed_in`, `vk_signed_in`, `vk_menu`, `stats`, `announce_done`, `file_failed`, `no_pairs`, `group_header`, `inline_title`, `inline_day`, `shared_header`, `shared_schedule`, `week_label`, `short_week_label`, `short_day`, `schedule`, `duration`, `uptime`, `mark`, `file_icon`, `timings`, `fit_text`.
- `workspace.rs`: `unauthorized`, `CredentialsRejected`, `Platform::detect`, `Site::new`, `script_urls`, `find_group`, `find_subgroup`, `Candidates::add`.
- `telegram.rs`: `schedule_keyboard`, `week_keyboard`, `command`, `inline_request`, `failure`, `login_failure`, `private`, `owner`, `account`.
- `app.rs`: `login_required`, `notification_due`, `App::{now, lock_user, allow, sign_in, session, sign_out, load, resolve, shows_today, render_shared, send, show, show_loaded, present, stats, notify_one}`.
- `systemd.rs`: `notify`, `watchdog`.

## 8. Lifecycle and configuration

`app::run`:
1. Calls `getMe`, initializes `App::new` (opens and migrates SQLite, runs `check_secret`), starts the Telegram dispatcher (`worker_queue_size = 16`, polling errors logged as warnings), VK loop, background task, and watchdog, then sends `READY=1`.
2. On `SIGTERM`/`SIGINT`: sends `STOPPING=1`; cancellation token stops polling and scheduling; in-flight requests get 25 s (`DRAIN`), then `app.cancel` aborts remaining work; background tasks get 3 s; SQLite closes. systemd's `TimeoutStopSec=35` covers this window.

| Task | Owner | Notes |
|---|---|---|
| `telegram::handle_message/callback` | dispatcher | 120 s deadline (`/announce` 1 h); errors reply with `render` texts |
| `telegram::handle_inline` | dispatcher | 10 s deadline (Telegram drops older queries); shares `allow(id, false)` |
| `vk::run` -> `dispatch` | `JoinSet` (max 16) | 120 s deadline; replies on failure; drained on shutdown |
| `App::background` | 30 s ticker | Sends notifications when `notification_due` (0..120 s window), fan-out 4; cleans locks/limits and runs `prune` every 300 s |
| `systemd::watchdog` | `WATCHDOG_USEC / 3` | active only under systemd |
| `App::load` | all callers | 5 min moka cache, circuit breaker, 45 s timeout, `LoginRequired` / SQLite fallback |

Environment variables are read only in `config.rs` (aside from `$NOTIFY_SOCKET` / `$WATCHDOG_USEC` in `systemd.rs`):

| Env | Default | Notes |
|---|---|---|
| `BOT_TOKEN` | required | `digits:secret`; systemd credential `bot_token` overrides env |
| `CREDENTIALS_SECRET` | required, >= 32 bytes | must remain stable; systemd credential `credentials_secret` |
| `KTK_BASE_URL` | `https://ktk.education-system.ru/` | HTTPS, host, no userinfo; host selects `Platform` |
| `DATABASE_PATH` | `data/bot.sqlite3` | set by systemd unit in production; `:memory:` in tests |
| `KTK_DEVICE_NAME` | `ktk-schedule` | included in sign-in fingerprint |
| `DEFAULT_GROUP_ID` | `269` | `1..=100000` |
| `DEFAULT_SUBGROUP` | `1` | fallback when the timetable does not reveal subgroup |
| `OWNER_TELEGRAM_ID` / `OWNER_VK_ID` | `0` | `0` disables `/stats` and `/announce` |
| `NOTIFY_TIME` | `07:30` | `HH:MM` |
| `TIMEZONE` | `Asia/Yekaterinburg` | drives `Week` (`weekStart` and legacy millis) |
| `VK_GROUP_TOKEN` | none | systemd credential `vk_group_token`; empty disables VK |
| `VK_GROUP_ID` | none | required when `VK_GROUP_TOKEN` is set, positive |
| `VK_API_URL` | `https://api.vk.com/method/` | HTTPS, no userinfo, normalized with trailing `/` |
| `RUST_LOG` | `ktk_schedule=info,teloxide=warn` | logging filter |

## 9. Persistence (schema 0005, STRICT tables)

- `accounts(user_id PK, group_id, personal_subgroup, subgroup, show_all, teacher_hash, notify, notified_date, created_at)` - user settings. `user_id` is the Telegram ID, or VK ID + `VK_ID_OFFSET` (`10^18`).
- `sessions(user_id PK -> accounts, data, updated_at)` - sealed `SessionRecord` (cookie header, session ID, endpoints). Missing row means the user must `/login`. Rotated cookies are persisted via `App::persist_cookies`.
- `schedules(user_id, scope, week)`, `views(user_id, message_id)` (VK uses conversation message ID), `reference_cache(user_id)` - sealed caches; `prune` removes views older than 30 days and weeks older than 90 days.
- `save_account(account, session)` clears the user's caches and stores the session in one transaction; `notify` and `notified_date` are preserved across re-login. `delete_account` cascades.
- `notification_ids(date)` selects rows with `notify = 1`, not yet notified on `date`, and an existing `sessions` row.
- Schema history lives in `migrations/0001..0005_*.sql`; table rebuilds (see `0005`) rename old tables first, copy rows, and drop child tables before parents to avoid cascade deletes.

## 10. Implementation details and gotchas

1. **Digital wire format.** Requests are `{t: node, f: 127, m: []}`; responses are bare seroval nodes. String nodes use JavaScript escaping (`<` -> `\x3C`, `"` -> `\"`) via `seroval_request` / `decode_seroval`. `t:11` represents null-prototype dictionaries (objects).
2. **Sliding sessions.** Digital sessions expire 30 days after last use (`expiresAt - lastSeen = 30 d`); there is no proactive refresh. Auth failures arrive in-band as `{error: {appError: {code: "authRequired"}}}` with HTTP 200; `server_error` maps them to 401 -> `LoginRequired` (a refused *group* timetable only invalidates the session if the personal timetable is also refused).
3. **Server function IDs.** IDs are content hashes that change across site deploys. `Workspace::call` triggers one rediscovery crawl on 404/410 or non-JSON responses, shared across sessions (`Site` discovery generation). Fallback defaults are `DEFAULT_DIGITAL_*`.
4. **Digital tasks, webinars, files.** Digital weeks only include `hasHomework`, `billingType`, and auditorium flags; `Workspace::lesson_extras` fetches homework (`ownStudentLessonHomework` / `groupLessonHomework`) for flagged lessons and webinar links for distance lessons (capped at `MAX_LESSON_EXTRAS` calls per week), using `DEFAULT_DIGITAL_*_HOMEWORK/WEBINAR`. Files download from `/api/timetable/{students/self|groups/{id}}/lessons/{journal}/files/{file}?weekStart=` only when listed by the session (`digital_files`).
5. **Distance days.** Distance lessons are always shown to both students and teachers; webinars and tasks are fetched as extras when present.
6. **Subgroup detection.** Digital accounts do not expose subgroup directly; `App::detect_subgroup` infers it from the personal timetable (which only contains the student's own split lessons) and falls back to `DEFAULT_SUBGROUP`.
7. **Login message deletion.** `delete_message` failure aborts Telegram login. VK cannot delete user messages, so `render::vk_signed_in` advises the user to delete their password message.
8. **UTF-16 truncation.** `fit_text(text, 4096)` measures UTF-16 code units as required by Telegram without slicing mid-character.
9. **Circuit breaker.** Callers always invoke `permit.finish(healthy)`; a rejected session (`LoginRequired`) still counts as a healthy site response.
10. **Week timestamps.** `week_millis` is Monday 06:00 in `TIMEZONE`; `Week` stores both the date and millis so conversions never assume a hardcoded zone.
11. **Date bounds.** User dates pass through `parse_date` / `within_reach`; `%Y` accepts negative years such as `-262144`, which would otherwise panic in `week_label`.
12. **VK polling and pacing.** Long poll keys expire roughly hourly (`failed: 2`), triggering key renewal while keeping `ts`. API calls are paced at 60 ms to stay under 20 req/s; error codes 6 and 10 are retried once.
13. **Teloxide listener errors.** `dispatch_with_listener` is given an explicit error handler in `app::run` so listener errors are logged cleanly.
14. **Date string comparisons.** `storage.prune` and `mark_notified` compare `%Y-%m-%d` strings lexicographically.
15. **SQLite file ownership.** Root must not open the live SQLite WAL file directly, as that creates root-owned `-wal`/`-shm` files; deploy and backup scripts run `sqlite3` as `ktk-schedule`.
16. **Wiremock scoping.** `wiremock::MockGuard` drops did not reliably unmount scoped mocks here; tests use `.up_to_n_times(n)`.
17. **Required CI check.** The `master` branch ruleset requires the `test` job in `.github/workflows/ci.yml`.

## 11. Build, test, and deployment

Local checks:
```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

HAR replay (with DevTools Network capture including main JS bundles, "Preserve log", and "Disable cache"):
```sh
KTK_HAR_PATH=/path/to/capture.har cargo test --locked --test har -- --ignored
```

**CI/CD.** `.github/workflows/ci.yml` is the only pipeline. The `test` job (GitHub-hosted `ubuntu-latest` in `debian:13-slim`) runs on every push and PR and runs `cargo check --locked --all-targets`. The `deploy` job (`needs: test`, `self-hosted`, same container, `environment: production`) runs only on `master` (or manual dispatch from `master` after approval): it builds `cargo build --locked --release`, streams the binary over SSH with `zstd` to `/opt/ktk-schedule/<prod|test>/ktk-schedule`, and restarts `systemctl restart ktk-schedule@<prod|test>.service`.

**Dependabot.** `.github/dependabot.yml` schedules weekly updates for cargo, GitHub Actions, and `rust-toolchain`. `.github/workflows/dependabot.yml` enables rebase auto-merge on Dependabot PRs once the required `test` check passes.

**Host** (Debian 13, systemd 257, SSH alias `vps`):

| Path | Purpose |
|---|---|
| `/etc/systemd/system/ktk-schedule@.service` | `prod` and `test` instances (`Type=notify`, watchdog, sandbox, `MemoryMax=256M`) |
| `/etc/ktk-schedule/<instance>/bot.env` | environment settings (`0600` root) |
| `/etc/ktk-schedule/<instance>/{bot_token,credentials_secret,vk_group_token}.cred` | `systemd-creds` sealed secrets |
| `/opt/ktk-schedule/<instance>/ktk-schedule` | deployed binary |
| `/var/lib/ktk-schedule/<instance>/bot.sqlite3` | SQLite database (owner `ktk-schedule`) |
| `/var/backups/ktk-schedule/<instance>/` | 14 daily backups (`ktk-schedule-backup@<instance>.timer`) |
