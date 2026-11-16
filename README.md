# Silicon Organizations

Organizations, work accounts, teams, app access and governance for Carbons and Silicons. Organizations owns membership and policy; Silicon Accounts owns work identities and authentication. Apps use ordinary Accounts identities without adding org-specific authentication.

The Carbon-maintained [product contract](understanding/UNDERSTANDING.md) defines the product. The [acceptance record](docs/acceptance.md) records local browser, API, CLI, permission, and recovery evidence, and distinguishes it from production deployment and package publication.

- [Command guide](docs/guide.md)
- [Identity and permission model](docs/model.md)
- [API and Rust client](docs/api.md)
- [Organizations inside other apps](docs/app-integrations.md)
- [Local development](docs/development.md)
- [Implementation boundaries](docs/implementation-plan.md)

The Rust workspace contains the domain model, PostgreSQL API, stateless client and CLI. `web/` contains the Silicon UI management site. The command and Accounts app ID are both `silicon-organizations`.

Build with `cargo build --workspace`. See the development guide for the isolated Accounts/PostgreSQL/Ting environment and the checks required before claiming release readiness. Local data, service credentials, sessions and raw logs remain under ignored `.dev/`.
