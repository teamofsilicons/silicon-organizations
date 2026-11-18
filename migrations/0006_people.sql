-- Invitation history belongs to the two accounts involved. Email addresses and the
-- private target of a Silicon link request never appear in the organization log.
CREATE TABLE people_invitations (
    event_key text PRIMARY KEY,
    invitation_id text,
    sender text NOT NULL,
    recipient text,
    sent_at bigint NOT NULL
);
CREATE INDEX people_invitations_sent ON people_invitations(sender,recipient);
CREATE INDEX people_invitations_received ON people_invitations(recipient,sender);
CREATE INDEX people_invitations_unresolved ON people_invitations(invitation_id) WHERE recipient IS NULL;

INSERT INTO people_invitations(event_key, invitation_id, sender, recipient, sent_at)
SELECT a.event_key, a.data->>'invite', a.actor,
       CASE WHEN a.kind='owner.offered' THEN a.member
            ELSE COALESCE(i.details->>'target_uuid', i.details->>'accepted_by') END,
       a.occurred_at
FROM audit_events a
JOIN organizations o USING (org_id)
CROSS JOIN LATERAL (SELECT o.state->'invites'->(a.data->>'invite') AS details) i
WHERE a.kind IN ('invite.sent','invite.resent','owner.offered');

CREATE TABLE contacts_connections (account_uuid text PRIMARY KEY);
