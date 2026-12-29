-- An event is known by its id. After Accounts goes back to a backup, its new events have numbers that
-- were used before, so a number may occur twice here.
ALTER TABLE accounts_event_inbox DROP CONSTRAINT accounts_event_inbox_cursor_key;
CREATE INDEX accounts_event_inbox_next ON accounts_event_inbox(cursor,event_id) WHERE NOT processed;
