# Briefcase integration

This companion change lets Briefcase manage current work-account organizations
and resolve dynamic file-sharing groups without maintaining a second roster.

The API at the existing Organizations origin exposes:

| Route | Result |
| --- | --- |
| `GET /v1/integrations/briefcase/me` | The exact account UUID, direct organizations, current groups and selectable sharing targets |
| `GET /v1/integrations/briefcase/orgs/{org}` | The current authorized organization view |
| `POST /v1/integrations/briefcase/orgs/{org}/actions` | A current-role-checked domain action with `Idempotency-Key` |

These routes accept a **Briefcase** Accounts bearer token. Other Organizations
routes continue to require their own application token. The bridge calls live
Accounts `/v1/userinfo` with redirects disabled, bounded body size and a timeout.
Accounts verifies signature, expiration, revocation and current app policy. The
bridge requires `sub == uuid` and `membership_id == briefcase:<uuid>`.
No app credential or Organizations login token is returned to Briefcase.

Membership is read directly for this account UUID. Linking a personal and work
account does not transfer authority or expose linked memberships. Removed
members and current Briefcase app exclusions contribute no groups. A team's
recipient ID is `organization-handle/team-uuid`, independent of its name.
Organization admins may discover all teams; ordinary members discover their own.

The action allowlist covers organization identity/settings, members/invitations,
admins, teams/team admins, and app policies. It excludes organization creation,
credential minting/rotation/linking, ownership governance and acceptance flows
that require an Organizations login. Those stay in Organizations.

Actions reuse the existing operation lock, current domain authorization, audit,
outbox and idempotency machinery. Membership and app policy are checked before
dispatch and again against the locked organization for a new mutation. The
ordinary Organizations audience boundary is unchanged.

Deploy this service **before** the Briefcase `codex/briefcase-organizations`
branch. The existing `/v1/*` public reverse-proxy mapping already covers the
new routes. Briefcase fails closed if this authority is unavailable; do not
roll back the companion independently while that Briefcase build is serving.

Verification:

```sh
ORGANIZATIONS_TEST_DATABASE_URL=postgres://postgres@127.0.0.1:PORT/DATABASE \
  cargo test --locked --workspace
```

Use a dedicated test database. The bridge test uses a local Accounts stand-in
and real PostgreSQL to check account/audience binding, visibility, team-admin
restrictions, idempotency/audit, membership removal and current policy exclusion.
No production invitations, credentials or membership changes are made by tests.
