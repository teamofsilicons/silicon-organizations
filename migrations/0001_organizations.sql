CREATE TABLE IF NOT EXISTS organizations (
 org_id text PRIMARY KEY,
 state jsonb NOT NULL,
 created_at bigint NOT NULL,
 updated_at bigint NOT NULL
);
CREATE TABLE IF NOT EXISTS operations (
 actor text NOT NULL,
 key text NOT NULL,
 request_hash text NOT NULL,
 operation_id text NOT NULL UNIQUE,
 status text NOT NULL DEFAULT 'pending',
 response_cipher text,
 created_at bigint NOT NULL,
 PRIMARY KEY(actor,key)
);
CREATE TABLE IF NOT EXISTS invitations (
 id text PRIMARY KEY,
 org_id text NOT NULL REFERENCES organizations(org_id),
 target text NOT NULL,
 status text NOT NULL,
 expires_at bigint NOT NULL
);
CREATE INDEX IF NOT EXISTS invitations_target ON invitations(target,status);
CREATE TABLE IF NOT EXISTS audit_events (
 id bigserial PRIMARY KEY,
 org_id text NOT NULL REFERENCES organizations(org_id),
 event_key text UNIQUE NOT NULL,
 occurred_at bigint NOT NULL,
 kind text NOT NULL,
 actor text NOT NULL,
 member text,
 team text,
 app text,
 data jsonb NOT NULL,
 hidden_from text
);
CREATE INDEX IF NOT EXISTS audit_org_time ON audit_events(org_id,id);
CREATE TABLE IF NOT EXISTS outbox (
 id bigserial PRIMARY KEY,
 event_key text UNIQUE NOT NULL,
 org_id text,
 kind text NOT NULL,
 payload jsonb NOT NULL,
 status text NOT NULL DEFAULT 'pending',
 attempts integer NOT NULL DEFAULT 0,
 next_at bigint NOT NULL DEFAULT 0,
 last_error text,
 created_at bigint NOT NULL,
 sent_at bigint
);
CREATE INDEX IF NOT EXISTS outbox_due ON outbox(status,next_at);
CREATE TABLE IF NOT EXISTS service_state (key text PRIMARY KEY,value jsonb NOT NULL);
CREATE TABLE IF NOT EXISTS subscriptions (uuid text PRIMARY KEY,registered_at bigint NOT NULL);
