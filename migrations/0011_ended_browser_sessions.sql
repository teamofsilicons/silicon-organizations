-- Replaced browser sign-ins waiting to be revoked at Accounts. The row in browser_sessions is
-- already gone; only the sealed tokens stay here until Accounts confirms revocation.
CREATE TABLE IF NOT EXISTS ended_browser_sessions (
 digest bytea PRIMARY KEY,
 token_cipher text NOT NULL,
 ended_at bigint NOT NULL,
 attempts integer NOT NULL DEFAULT 0,
 next_at bigint NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS ended_browser_sessions_due ON ended_browser_sessions(next_at);
