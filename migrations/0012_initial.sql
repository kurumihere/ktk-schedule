-- A missing group and an unknown subgroup are valid for personal schedules.
CREATE TABLE accounts (
    user_id INTEGER PRIMARY KEY CHECK (user_id > 0),
    show_all INTEGER NOT NULL DEFAULT 0 CHECK (show_all IN (0, 1)),
    teacher_hash TEXT NOT NULL DEFAULT '',
    notify INTEGER NOT NULL DEFAULT 0 CHECK (notify IN (0, 1)),
    notified_date TEXT,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    notify_minute INTEGER CHECK (notify_minute BETWEEN 0 AND 1439),
    group_id INTEGER CHECK (group_id > 0),
    personal_subgroup TEXT NOT NULL DEFAULT '' CHECK (personal_subgroup IN ('', 'left', 'right')),
    subgroup TEXT NOT NULL DEFAULT '' CHECK (subgroup IN ('', 'left', 'right'))
) STRICT;
CREATE INDEX accounts_notify ON accounts(user_id) WHERE notify = 1;

-- Only the encrypted site session survives a restart. No password is stored.
CREATE TABLE sessions (
    user_id INTEGER PRIMARY KEY REFERENCES accounts(user_id) ON DELETE CASCADE,
    data TEXT NOT NULL,
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

-- The user, scope and week also identify the encrypted payload.
CREATE TABLE schedules (
    user_id INTEGER NOT NULL REFERENCES accounts(user_id) ON DELETE CASCADE,
    scope TEXT NOT NULL,
    week TEXT NOT NULL,
    data TEXT NOT NULL,
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (user_id, scope, week)
) STRICT, WITHOUT ROWID;
CREATE INDEX schedules_updated ON schedules(updated_at);

-- Each Telegram message owns its navigation state.
CREATE TABLE views (
    user_id INTEGER NOT NULL REFERENCES accounts(user_id) ON DELETE CASCADE,
    message_id INTEGER NOT NULL,
    data TEXT NOT NULL,
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (user_id, message_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX views_updated ON views(updated_at);

-- Offline rendering needs both rooms and bell times.
CREATE TABLE reference_cache (
    user_id INTEGER PRIMARY KEY REFERENCES accounts(user_id) ON DELETE CASCADE,
    data TEXT NOT NULL,
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

-- A null snapshot establishes a baseline on the next successful check.
CREATE TABLE schedule_alerts (
    user_id INTEGER PRIMARY KEY REFERENCES accounts(user_id) ON DELETE CASCADE,
    snapshot TEXT,
    checked_at INTEGER NOT NULL DEFAULT 0
) STRICT;

-- A change of audience must not look like a timetable edit.
CREATE TRIGGER reset_schedule_alerts AFTER UPDATE OF group_id, subgroup, show_all ON accounts
WHEN OLD.group_id IS NOT NEW.group_id OR OLD.subgroup != NEW.subgroup OR OLD.show_all != NEW.show_all
BEGIN
    UPDATE schedule_alerts SET snapshot = NULL, checked_at = 0 WHERE user_id = NEW.user_id;
END;
