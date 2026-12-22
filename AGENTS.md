# Working on ktk-schedule

## Scope and review

- Agree on the scope with the maintainer. Keep each change small enough to review independently.
- Follow the maintainer's current instructions for local commits. Use a single imperative English subject, capitalize the first verb and keep the rest lowercase except for case-sensitive identifiers.
- Ask before pushing. Treat deployment and changes to a live database as separate actions requiring explicit approval.
- Keep secrets, live responses, browser profiles, database files and local tools outside Git. Never print tokens, passwords, cookies or student records.

## Code and documentation

- Use English for comments, Rustdoc, documentation and logs. Keep Telegram messages in Russian. Use ASCII hyphens and arrows in prose and UI text.
- Follow the style of [ppy/osu](https://github.com/ppy/osu) in idiomatic Rust. Start with a short summary, link related items and explain side effects, ownership, failure modes and unusual constraints where useful.
- Put the reason for a workaround next to the code. Remove obsolete comments when behavior changes.
- Keep site transport in `workspace`, schedule rules in `model`, text formatting in `render`, Telegram interaction in `telegram` and orchestration in `app`.
- Prefer a shared rule over repeated checks. Avoid helpers that only forward arguments.

## Data and delivery

- Serialize operations on the same account with the user lock. Recheck queued work after acquiring it.
- Keep personal lessons, grades, homework and file access scoped to the user's session. Inline messages use group data.
- Preserve the authenticated context of encrypted rows. Keep historical migration files byte-for-byte intact. Add new migrations after the current baseline.
- Exercise fresh installs and upgrades on temporary databases. Use the bot's `--check` on a copy because it applies migrations.
- Advance delivery state only after successful delivery. Treat a missing timetable as unpublished until the site supplies usable data.

## Verification

Extend the nearest relevant test before adding another fixture. Use mock services for repeatable tests. Keep live account data out of test cases.

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked
cargo test --locked --all-targets
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps
```

Check affected deployment scripts with their declared shell. Report which checks ran, limitations and the local commits awaiting review.
