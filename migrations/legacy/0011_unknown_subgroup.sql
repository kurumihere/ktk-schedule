-- Empty means that neither the profile nor the personal timetable identified a subgroup.
DROP TRIGGER reset_schedule_alerts;
ALTER TABLE accounts RENAME COLUMN personal_subgroup TO old_personal_subgroup;
ALTER TABLE accounts RENAME COLUMN subgroup TO old_subgroup;
ALTER TABLE accounts ADD COLUMN personal_subgroup TEXT NOT NULL DEFAULT '' CHECK (personal_subgroup IN ('', 'left', 'right'));
ALTER TABLE accounts ADD COLUMN subgroup TEXT NOT NULL DEFAULT '' CHECK (subgroup IN ('', 'left', 'right'));
UPDATE accounts SET personal_subgroup = old_personal_subgroup, subgroup = old_subgroup;
ALTER TABLE accounts DROP COLUMN old_personal_subgroup;
ALTER TABLE accounts DROP COLUMN old_subgroup;

CREATE TRIGGER reset_schedule_alerts AFTER UPDATE OF group_id, subgroup, show_all ON accounts
WHEN OLD.group_id IS NOT NEW.group_id OR OLD.subgroup != NEW.subgroup OR OLD.show_all != NEW.show_all
BEGIN
    UPDATE schedule_alerts SET snapshot = NULL, checked_at = 0 WHERE user_id = NEW.user_id;
END;
