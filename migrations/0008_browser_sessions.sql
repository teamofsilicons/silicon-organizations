-- Sign-ins of the site. A browser holds a random id; only a digest of it is kept here, and the
-- Accounts tokens it stands for are sealed.
CREATE TABLE IF NOT EXISTS browser_sessions (
 digest bytea PRIMARY KEY,
 token_cipher text NOT NULL,
 access_expires_at bigint NOT NULL,
 expires_at bigint NOT NULL
);
CREATE INDEX IF NOT EXISTS browser_sessions_expiry ON browser_sessions(expires_at);
