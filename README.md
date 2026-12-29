# Silicon Organizations

Organizations, work accounts, teams, app access and governance for Carbons and Silicons. Organizations owns membership and policy; Silicon Accounts owns work identities and authentication. Apps use ordinary Accounts identities without adding org-specific authentication.

The Carbon-maintained [product contract](understanding/UNDERSTANDING.md) defines the product. The [acceptance record](docs/acceptance.md) records local browser, API, CLI, permission, and recovery evidence, and distinguishes it from production deployment and package publication.

- [Standalone Interface guide](docs/interfaces.md) and [OpenAPI contract](docs/openapi.json)
- [Command guide](docs/guide.md)
- [Identity and permission model](docs/model.md)
- [API and Rust client](docs/api.md)
- [Organizations inside other apps](docs/app-integrations.md)
- [Local development](docs/development.md)
- [Implementation boundaries](docs/implementation-plan.md)

## Folders

| Folder | What it is |
| --- | --- |
| [`crates/server`](crates/server/README.md) | The backend: the API, its database and background work |
| [`crates/core`](crates/core/README.md) | The rules of an organization, without network or database |
| [`crates/client`](crates/client/README.md) | The Rust client |
| [`crates/cli`](crates/cli/README.md) | The `silicon-organizations` command |
| [`crates/publishing`](crates/publishing/README.md) | Publishing rules shared with Accounts, Apps, Interfaces and Cells |
| [`web`](web/README.md) | The site |
| [`deploy`](deploy/README.md) | Releases and how production runs |

When you change code in a folder, update its README and its "Last updated" date.

The command and the Accounts app ID are both `silicon-organizations`.

Build with `cargo build --workspace`. See the development guide for the isolated Accounts/PostgreSQL/Ting environment and the checks required before claiming release readiness. Local data, service credentials, sessions and raw logs remain under ignored `.dev/`.

### Publishing integrations

The shared `crates/publishing` evaluator is vendored by Apps, Accounts, Interfaces and Cells. `GET /v1/integrations/{app}/publishing` requires that app’s live Accounts token, and so does `GET .../publishers/{id}`, which returns the ID and name of one organization. Organization admins use `publishing_policy_update` through `/v1/integrations/{app}/orgs/{id}/actions` with `{publishing_policy:{grants:[...]}}`; `GET .../publishing-policy` reads it and `POST .../publishing-policy/validate` checks resource subjects. A grant names an account UUID or team ID, resource kinds (`apps`, `interfaces`, `cells`; empty means all) and Create/Read/Edit/Publish/Manage permissions. Resource grants cannot Create. Membership and product exclusions apply before grants.

`GET /v1/integrations/{service}/publishing/accounts/{uuid}` is reserved for `silicon-apps`, `silicon-interfaces` and `silicon-cells` using their own Accounts-verified Basic credentials. It returns only that product’s permissions and supports revocation checks during background work. This endpoint is not a user-token or browser API.
