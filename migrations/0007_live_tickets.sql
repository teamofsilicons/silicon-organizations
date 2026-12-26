-- One-use permission for a page to open one live view on this service. Only a digest of the
-- ticket is kept, and the sign-in it stands for is sealed.
CREATE TABLE IF NOT EXISTS live_tickets (
 digest bytea PRIMARY KEY,
 org_id text NOT NULL,
 token_cipher text NOT NULL,
 expires_at bigint NOT NULL
);
CREATE INDEX IF NOT EXISTS live_tickets_expiry ON live_tickets(expires_at);
