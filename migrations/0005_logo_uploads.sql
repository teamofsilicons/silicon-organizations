CREATE TABLE organization_logos (
 id text PRIMARY KEY,
 uploader_uuid text NOT NULL,
 org_id text REFERENCES organizations(org_id),
 content_type text NOT NULL CHECK (content_type = 'image/png'),
 image_bytes bytea NOT NULL CHECK (octet_length(image_bytes) <= 2097152),
 width integer NOT NULL CHECK (width BETWEEN 1 AND 512),
 height integer NOT NULL CHECK (height BETWEEN 1 AND 512),
 created_at bigint NOT NULL
);
CREATE INDEX organization_logos_uploader ON organization_logos(uploader_uuid, created_at);
CREATE INDEX organization_logos_drafts ON organization_logos(created_at) WHERE org_id IS NULL;
-- Preserve a draft while a cross-service creation/update is awaiting recovery.
CREATE TABLE organization_logo_reservations (
 logo_id text NOT NULL REFERENCES organization_logos(id) ON DELETE CASCADE,
 operation_id text NOT NULL REFERENCES operations(operation_id) ON DELETE CASCADE,
 PRIMARY KEY (logo_id, operation_id)
);
CREATE TABLE organization_logo_upload_counts (
 uploader_uuid text NOT NULL,
 created_at bigint NOT NULL
);
CREATE INDEX organization_logo_upload_count_window ON organization_logo_upload_counts(uploader_uuid,created_at);
