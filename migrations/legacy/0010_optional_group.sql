-- A personal timetable does not require membership in a group.
DROP TRIGGER reset_schedule_alerts;
ALTER TABLE accounts RENAME COLUMN group_id TO old_group_id;
ALTER TABLE accounts ADD COLUMN group_id INTEGER CHECK (group_id > 0);
UPDATE accounts SET group_id = old_group_id WHERE teacher_hash = '';
ALTER TABLE accounts DROP COLUMN old_group_id;

CREATE TRIGGER reset_schedule_alerts AFTER UPDATE OF group_id, subgroup, show_all ON accounts
WHEN OLD.group_id IS NOT NEW.group_id OR OLD.subgroup != NEW.subgroup OR OLD.show_all != NEW.show_all
BEGIN
    UPDATE schedule_alerts SET snapshot = NULL, checked_at = 0 WHERE user_id = NEW.user_id;
END;
