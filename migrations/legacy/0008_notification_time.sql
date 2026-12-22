ALTER TABLE accounts ADD COLUMN notify_minute INTEGER CHECK (notify_minute BETWEEN 0 AND 1439);
