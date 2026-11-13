# Identities, permissions and consistency

## Identity

Accounts owns every Carbon/Silicon identity and its immutable UUID. A work identity carries a public handle such as `c:alex.example`, where the suffix names its org. Organizations owns that work membership, its roles, teams, policies and audit history. Applications treat the work account as an ordinary separate Accounts account.

Linked accounts share a sign-in convenience, not data or app memberships. Linking requires control of both identities. A linked group contains at most one personal account, which is main whenever present. Without one, a work account is main. Removing a linked account preserves the others. Org administrators cannot inspect the personal or other work accounts linked to their member.

An org-created Silicon has the org as its sole custodian. Owners and admins act for that custodian. No creator's personal account becomes the Silicon's custodian implicitly. Rotating a Silicon's STK or requesting an account link for it hands over that Silicon's sign-in and roles, so it needs the authority to remove that member: any admin for an ordinary member, `Manage admins` or ownership for an admin, and ownership for an owner or a `Manage admins` holder. A Silicon admin can always rotate its own.

## Authority

Owners have full organization authority. Admins manage the organization but cannot change ownership. `Manage admins` adds authority to appoint and remove ordinary admins, and only an owner can grant/revoke that permission or remove a holder. Membership in an admin team adds effective admin authority without changing a member's direct admin appointment.

Org admins' team powers are governed by a master switch and four independent settings: structure, membership, team-admin appointment, and settings. Each defaults on. Team admins have scoped authority over their own team; their authority cannot be used to give themselves org-level administration, access another team, or grant apps.

App access combines the org's base policy, all current team grants/exclusions and the member's grants/exclusions. Exclusions win over grants. Accounts and Organizations are always allowed. Accounts must enforce the effective policy at authentication and token refresh and revoke previously granted access when it is withdrawn.

## Ownership votes

Only owners can start a removal. The target is excluded and cannot discover an open vote in either the UI, API or logs. Eligible voters are frozen when voting starts; owners who leave are excluded from the count. Every decision recalculates the remaining electorate. This matters when another removal or resignation changes the threshold.

The starter's yes counts. The required yes count is `ceil(eligible_owners * 0.75)`. A vote ends when it passes, cannot reach its threshold, is cancelled by its starter, its target is no longer an owner, or seven days elapse. Org-level mutation serialization protects the last-owner invariant and concurrent ownership changes.

## Consistency and records

Organization mutations and their audit/notification jobs are durably recorded. Operations that create/close Accounts identities or alter authentication policy span two services, so stable operation identities and retryable progress are required. Do not interpret a local row write as evidence that remote credentials or sessions were changed successfully.

Every work-account activity event is scoped to its owning org. Personal activity never enters that org's history. Team-admin views and exports must apply the same authorization as the log UI. Open vote visibility is enforced in storage/query logic rather than relying on a hidden button.

Notifications go through Ting; Carbons also receive email, and invitations always use email. Delivery failure must remain visible and retryable. Successful outbox insertion is distinct from Ting/email-provider acceptance.

Open management views use separate, ephemeral Ting receiver sessions for empty refresh hints. The server binds each stream to one authenticated work account and org, rechecks current authority, and sends no org data through the anonymous receiver. Lifecycle notifications stay account-wide and durable. Closing a view never revokes an account subscription, acknowledges a lifecycle notification, or closes another view's receiver. See the [live receiver contract](api.md#live-receiver-sessions).
