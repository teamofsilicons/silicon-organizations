# Deployment and distribution

Last updated: 2026-12-26

## What this is

Everything that puts the Organizations backend on its AWS server, and the packaging of the command line. The site is a Vercel project and is not part of this release. People who release Organizations use it. Nothing here runs by itself: every GitHub workflow is started by hand, the [tests](../docs/development.md#checks) too.

## How it works

1. `production-package.yml` builds the API for the server from one commit. `package.py` puts it in one archive with Caddy and writes its SHA-256.
2. A person uploads the archive to the private bucket and runs `install.py` on the server.
3. `install.py` checks the archive, reads the secrets, backs up the database, switches to the new release, brings the database up to date with `organizations-api migrate`, and restarts the services. If the new release does not become ready, it stops the services and leaves the choice to a person.
4. Caddy answers only `backend.organizations.teamofsilicons.com`. `/v1/*`, `/healthz` and `/readyz` go to the API; anything else is "not found".

| File | What it does |
| --- | --- |
| `stack.json` | The AWS server, address, bucket and access rights |
| `package.py` | Makes the release archive |
| `install.py` | Installs one release on the server |
| `test_install.py` | Checks the installer without a server: `python3 -m unittest deploy/test_install.py` |
| `verification-*.json` | What was checked after earlier releases |

## Where data is kept

On the server: PostgreSQL and three days of backups. The site's sign-ins are in a DynamoDB table. The private bucket keeps hourly backups for 30 days. Secrets are in AWS Secrets Manager.

## Things that surprise people

- An older release is never started again automatically, because the database may already have changed.
- The backend's session key must survive every release: it opens the saved answers. The site has its own, different key.
- `silicon-apps` updates the command line. Organizations has no updater of its own.

The rest of this page has the details.

## Current state

Organizations is live at [organizations.teamofsilicons.com](https://organizations.teamofsilicons.com) on the dedicated AWS us-east-2 stack. Version 0.2.0 passed public HTTPS readiness and 15 production API/browser/CLI checks for receiver isolation, reconnect, revocation and account-inbox delivery. Production invitation delivery remains unverified. See the [acceptance evidence](../docs/acceptance.md) and [session release record](verification-sessions-2026-11-10.json).

Shared app-session integration is live as of November 16, 2026, at `/v1/integrations/{app}`. Apps can use their existing Accounts sessions for current membership, teams, roles and authorized management. The Briefcase paths remain compatible. The [deployment record](verification-app-sessions-2026-11-16.json) includes 16 read-only production checks, the running binary digest, preserved browser sessions and a verified backup restore. Production work-account mutations were not exercised; those authorization checks passed locally against real PostgreSQL and an Accounts stand-in.

## Service configuration

Run Accounts and Organizations as separate services with separate PostgreSQL databases. Organizations' API binds to loopback behind Caddy. Preserve the Organizations session key across restarts/releases; it opens the saved answers. Secrets belong in private runtime configuration, never the repository, process arguments, frontend bundle or logs.

Register `silicon-organizations` in Silicon Apps/Accounts, configure its exact hosted callback, and give the backend its own app secret. The private Accounts bridge accepts only this service identity. Configure Accounts' Organizations origin to the intended site origin so invitation returns cannot redirect elsewhere. Configure current Ting and the Carbon-email delivery path. Do not reuse legacy IAM credentials or organization proofs.

Required runtime settings are documented in `.env.example`. Apply the additive Accounts migration before starting Organizations against the new bridge. Back up both databases and record the exact Accounts and Organizations commits used in the release. Keep the previous service binaries until the new versions pass readiness and end-to-end sign-in, invitation, work-account selection, policy-revocation, and notification checks.

| Address | Serves | Runs on |
| --- | --- | --- |
| `backend.organizations.teamofsilicons.com` | `/v1/*`, `/healthz`, `/readyz` | AWS |
| `organizations.teamofsilicons.com` | the site | Vercel |

AWS serves no pages, and the site answers no API calls. Saved links to uploaded logos stay as they are; the backend shows them with its own address and tells Accounts the new ones once.

The site is the Vercel project with root directory `web/`, including files outside it because the docs pages are built from `../docs`. It needs these production settings:

- `ORGANIZATIONS_SESSION_KEY`: a new 32-byte key encoded as base64url. Do not copy the backend's key, which also opens its saved answers.
- `REFRESH_STATE_TABLE`, `REFRESH_STATE_REGION`, `REFRESH_STATE_ROLE_ARN`: the DynamoDB table for sign-ins, with a string partition key `pk` and `expires` as its time-to-live attribute, and a role this Vercel project may assume with `GetItem` and `PutItem` on keys that start with `silicon-organizations#`.

Set `SILICON_*_URL` names from `web/README.md` only for a company's own services. Browser tokens stay on the site's server.

After any deployment, verify actual recipient delivery and app webhook revocations. A ready endpoint or queued outbox row is insufficient. If a release fails, stop new writes and inspect migration compatibility before reverting code. Do not restore an older database over newer account identities or org history as a routine rollback.

## Ting 0.4 and live views

This revision requires Ting 0.4 and registers 13 schema-bearing types before delivering notifications or opening live views. The twelve lifecycle wire names are `roleChanged`, `ownerOffered`, `ownerLeft`, `ownerRemoved`, `voteStarted`, `votePassed`, `voteFailed`, `voteCancelled`, `teamAdded`, `teamRemoved`, `memberRemoved`, and `inviteSent`, each prefixed by `silicon-organizations.`. Domain/audit names and existing outbox keys remain unchanged. `silicon-organizations.workspaceChanged` accepts only an empty object and is sent only to a server-owned anonymous receiver.

The Accounts invitation relay must accept `silicon-organizations.inviteSent` before activating this release. [Accounts PR #21](https://github.com/teamofsilicons/silicon-accounts/pull/21) adds that compatibility while retaining the legacy name for exact retries; it does not rewrite notification types or idempotency keys.

Old three-part types remain in Ting's history. Their type-specific preference rules do not automatically apply to the replacement names; review/carry those rules through the recipient's Ting settings as part of rollout. App-wide rules and subscriptions remain in effect for lifecycle notifications. Never reset subscriptions or opt recipients into required delivery to make tests pass.

Do not re-key an old pending send after an uncertain outcome. Its original key remains unchanged; if Ting or the Accounts relay reports an idempotency conflict against the changed wire type, the job stays pending for receipt reconciliation rather than sending a duplicate. Inspect sent history and the outbox before resolving these cases. No schema/data reset is required for the Organizations database.

Pages open live updates on the backend itself. Forward `/v1/orgs/*/events` as an unbuffered stream and allow a connection for at least 325 seconds. The backend closes streams after five minutes; the browser/CLI reconnect and refetch. Avoid response caching or compression buffering of `text/event-stream`. A Ting outage disables live hints while ordinary reads/actions and queued lifecycle delivery remain available. Recheck the local session acceptance tests and actual production recipient delivery separately.

## CLI archives

`scripts/package-cli.py` builds one native target and produces a deterministic `.tar.gz` with `apps.yaml`, the CLI binary, documentation, SHA-256 and verification evidence. It checks `--help`, `accounts --json`, `login status --json` and bundled docs using a clean home and an unavailable service URL. A cross-built archive is explicitly marked unverified until executed on its target.

```sh
python3 scripts/package-cli.py
python3 scripts/package-cli.py --target linux-x86_64
```

The packaging workflow builds native Linux x86_64/ARM64, macOS ARM64/x86_64, and Windows x86_64 archives. It takes a full 40-character Accounts commit so the sibling service-client dependency is reproducible. The five 0.2.0 archives were published through Silicon Apps; see the [release evidence](../docs/evidence/apps-release-0.2.0.json).

Silicon Apps requires at least Linux x86_64, Windows x86_64 and macOS ARM64 for a normal release. Register the app and upload the verified immutable archives through the current Silicon Apps publishing flow. Retain the source commits, target execution evidence, checksums and release receipts. Do not mark a target tested merely because it compiled on another host.

The installed command is `silicon-organizations`. Users install and update through `silicon-apps install silicon-organizations`; Organizations must not provide its own updater. Publish the client crate and its core dependency in dependency order when releasing the Rust package, after package verification passes.

## Dedicated production host

`stack.json` provisions an ARM64 EC2 host and elastic IP, encrypted retained root disk, SSM-only administration, HTTP/HTTPS ingress, an encrypted versioned private backup/release bucket, and a role scoped to this service's runtime secret and bucket. Backups expire after 30 days. PostgreSQL and the API process bind to loopback. The current stack is `silicon-organizations-production` in `us-east-2`; never put secret values in command arguments, logs or source control.

The `production-package.yml` workflow builds an ARM64 Linux release from a committed Organizations revision. Its API targets glibc 2.34. It downloads the official Caddy release and checks its upstream digest. The site is not part of this package. `package.py` requires a clean checkout and creates an archive and SHA-256 receipt.

If Actions artifact storage refuses the upload, the workflow retains the same archive and receipt as assets of a draft release named `production-build-RUN_ID-ATTEMPT`. Download those assets with `gh release download` and perform the same revision and SHA-256 checks. Each run attempt uses a new draft; it never overwrites an earlier archive or publishes a CLI/SDK release.

The root-only `install.py` verifies the archive hash and source revision, fetches the private runtime secret from Secrets Manager, backs up the database, runs `organizations-api migrate` and only then starts the API, installs restricted systemd services and Caddy, and configures hourly PostgreSQL backups. An exclusive lock prevents concurrent installs. If activation or readiness fails after the release switch, the installer stops services. An operator must assess schema and data compatibility before any manual rollback; no older code is started automatically. Local installer tests run with `python3 -m unittest deploy/test_install.py`.

The provisioned stack's instance is `i-009f2243b3b086b68`, public IP `77.112.139.194`, and bucket is `silicon-organizations-production-backups-r72bmcjvcksr`. EC2 termination protection is enabled. Its runtime secret is `silicon-organizations/production/runtime`; the private JSON must contain `ORGANIZATIONS_APP_SECRET`, `ORGANIZATIONS_DATABASE_URL` for the dedicated loopback `organizations` role/database, and `ORGANIZATIONS_SESSION_KEY` containing 32 random bytes encoded as base64url. Preserve the session key across releases. `/var/lib/organizations-web/sessions` holds sign-ins from when this host served the site; the installer stops that service and leaves its files. The instance role can read only that secret and the bucket's release objects, and can write only its backup objects.

For an installation, obtain the workflow artifact for the exact committed revision and verify its SHA-256 receipt locally. Upload the immutable archive to the stack bucket's `releases/` prefix. Using SSM, download it to the host and verify the receipt **before** extracting its installer. Run the extracted installer as root with `--archive` pointing to the downloaded archive, `--sha256` set to the verified digest, `--revision` set to the full Organizations commit, `--secret` set to the runtime secret name or ARN, `--bucket` to the bucket above, and `--region us-east-2`. The secret value is fetched directly on the host, not passed through SSM. Verify the host's API binary with `ldd` before starting it; Amazon Linux 2023 provides glibc 2.34.

For each release, confirm local API readiness, HTTPS certificate issuance, public routing and sign-in with the deployed Accounts bridge. Exercise an invitation, real recipient delivery, a work-account selection, policy revocation and notification delivery; distinguish tests that use real providers from synthetic local checks. The backup timer is hourly; local dumps are removed after three days and private bucket backups expire after 30 days. Verify a backup by restoring it to a separate database, never over the active database. If a migration changed the schema or the prior release is incompatible, leave writers stopped, inspect the pre-deploy dump and schema, and plan recovery without overwriting newer identity or organization data.
