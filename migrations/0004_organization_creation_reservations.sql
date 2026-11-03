-- Reserve global identity before any cross-service account creation. A process crash
-- must not let another actor or operation take ownership of the half-created org.
CREATE TABLE organization_reservations (
 org_id text PRIMARY KEY,
 operation_id text NOT NULL UNIQUE REFERENCES operations(operation_id),
 creator_uuid text NOT NULL,
 created_at bigint NOT NULL
);
