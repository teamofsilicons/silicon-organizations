-- A prepared cross-service command is durable before it leaves this service.
-- Preserve derived policy/identity inputs across retries and changes to the org.
CREATE TABLE operation_steps (
 operation_id text NOT NULL REFERENCES operations(operation_id),
 step text NOT NULL,
 request_cipher text NOT NULL,
 PRIMARY KEY(operation_id,step)
);
