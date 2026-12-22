CREATE TABLE schedule_alerts (
    user_id INTEGER PRIMARY KEY REFERENCES accounts(user_id) ON DELETE CASCADE,
    snapshot TEXT,
    checked_at INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TRIGGER reset_schedule_alerts AFTER UPDATE OF group_id, subgroup, show_all ON accounts
WHEN OLD.group_id != NEW.group_id OR OLD.subgroup != NEW.subgroup OR OLD.show_all != NEW.show_all
BEGIN
    UPDATE schedule_alerts SET snapshot = NULL, checked_at = 0 WHERE user_id = NEW.user_id;
END;
