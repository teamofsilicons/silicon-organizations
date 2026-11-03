# Public API and Rust package

The public API lives under `/v1` at the configured Organizations origin. Authenticate private reads and actions with the selected account's Organizations app token. Use a stable `Idempotency-Key` on mutations. Errors are JSON with `error.code`, `error.message`, and `error.hint`.

| Method and path | Purpose |
| --- | --- |
| `GET /v1/meta` | Connection metadata, including `app_id`. |
| `POST /v1/auth/slt` | Exchange `{slt}` from Accounts for an Organizations sign-in. |
| `POST /v1/auth/code` | Exchange `{code, redirect_uri, code_verifier}` after hosted sign-in. |
| `POST /v1/auth/refresh` | Refresh `{refresh_token}` using the same operation key after uncertainty. |
| `POST /v1/auth/logout` | Revoke the selected app session. |
| `GET /v1/me` | Current account, its organization list and addressed invitations. |
| `GET /v1/orgs` | Organizations visible to the selected account. |
| `GET /v1/orgs/availability/{org_id}` | `{available: boolean}`. |
| `POST /v1/orgs` | Create with `{org_id, name, handle, logo_url?}` from a personal account. |
| `GET /v1/orgs/{org_id}` | Authorized org/member/team/invite/governance view and capabilities. |
| `POST /v1/orgs/{org_id}/actions` | Public domain action with an `action` discriminator. |
| `GET /v1/invites/{invite}` | Invitation acceptance context. |
| `POST /v1/invites/{invite}/accept` | Accept with signed-in identity or Accounts invitation proof. |
| `POST /v1/invites/{invite}/decline` | Decline an invitation addressed to the proven recipient. |
| `GET /v1/orgs/{org_id}/logs` | Authorized events filtered by member, team, app, kind, from/to. |
| `GET /v1/apps?q=…` | App catalog suggestions. |
| `POST /v1/reports` | Queue `{message, pr?}` to the three report recipients. |

Actions cover organization updates, invitations, work handle changes, Silicon creation/STK rotation, membership closure, owner offers and acceptance, removal votes, admin assignment, team structure/membership/admins, and app policies. The CLI command guide demonstrates the public actions. Use `action ORG ACTION --data JSON` when an integration needs the underlying JSON form.

## Rust usage

The package is stateless. The calling program owns token storage, refresh coordination and operation keys. It does not read a home directory, create telemetry, or include service-internal bridge operations.

```rust,no_run
use silicon_organizations_client::OrganizationsClient;
use serde_json::json;

# async fn example(token: &str) -> Result<(), Box<dyn std::error::Error>> {
let client = OrganizationsClient::new("https://organizations.teamofsilicons.com")?
    .with_token(token);
let organization = client.organization("example").await?;
let team = client.action("example", &json!({
    "action": "team_create",
    "name": "Design",
    "description": "Design and presentation"
}), "create-design-team-20261103").await?;
# Ok(())
# }
```

Store member UUIDs, not handles. Treat responses containing an STK or token as secrets. After an uncertain mutation, preserve its operation key and exact body. Permission checks use current work-account roles and team authority; a cached capability value is only a UI hint.
