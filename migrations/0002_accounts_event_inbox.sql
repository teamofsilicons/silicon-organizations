-- An Accounts work-account operation may commit before its Organizations aggregate.
-- Retain those events without blocking the global delivery cursor behind an orphan.
CREATE TABLE accounts_event_inbox (
 event_id text PRIMARY KEY,
 org_id text NOT NULL,
 cursor bigint UNIQUE NOT NULL,
 payload jsonb NOT NULL,
 processed boolean NOT NULL DEFAULT false
);
CREATE INDEX accounts_event_inbox_pending ON accounts_event_inbox(org_id,cursor) WHERE NOT processed;
