-- Language selection is available before sign-in. Logout removes the preference.
CREATE TABLE languages (
    user_id INTEGER PRIMARY KEY CHECK (user_id > 0),
    language TEXT NOT NULL CHECK (language IN ('ru', 'en'))
) STRICT;

-- Notifications have no incoming Telegram update to read the language from.
ALTER TABLE accounts ADD COLUMN notify_language TEXT NOT NULL DEFAULT 'en'
    CHECK (notify_language IN ('ru', 'en'));
