-- Open and recently finished website sign-ins. Each belongs to one browser by the digest of a
-- secret held only in that browser's cookie, and gives out a session once.
CREATE TABLE IF NOT EXISTS browser_sign_ins (
 state_hash bytea PRIMARY KEY,
 browser_hash bytea NOT NULL,
 verifier_cipher text NOT NULL,
 return_to text NOT NULL,
 finished boolean NOT NULL DEFAULT false,
 expires_at bigint NOT NULL
);
CREATE INDEX IF NOT EXISTS browser_sign_ins_expiry ON browser_sign_ins(expires_at);
