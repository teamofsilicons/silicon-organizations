# Deployment and distribution

No production deployment is recorded yet. Use the [acceptance evidence](../docs/acceptance.md) to assess readiness; source compilation alone does not prove cross-service compatibility.

## Service configuration

Run Accounts and Organizations as separate services with separate PostgreSQL databases. Organizations' API binds to loopback behind the site/reverse proxy. Preserve the Organizations session key and browser session directory across restarts/releases; replacing them signs clients out. Secrets belong in private runtime configuration, never the repository, process arguments, frontend bundle or logs.

Register `silicon-organizations` in Silicon Apps/Accounts, configure its exact hosted callback, and give the backend its own app secret. The private Accounts bridge accepts only this service identity. Configure Accounts' Organizations origin to the intended site origin so invitation returns cannot redirect elsewhere. Configure current Ting and the Carbon-email delivery path. Do not reuse legacy IAM credentials or organization proofs.

Required runtime settings are documented in `.env.example`. Apply the additive Accounts migration before starting Organizations against the new bridge. Back up both databases and record the exact Accounts and Organizations commits used in the release. Keep the previous service binaries until the new versions pass readiness and end-to-end sign-in, invitation, work-account selection, policy-revocation, and notification checks.

At the public origin, route `/v1/*`, `/healthz`, and `/readyz` to the Rust API; route other paths to the Next.js site. In particular, `/api/orgs/*` remains on Next.js because it is the browser session boundary. The CLI default uses this public origin and requires the `/v1/*` mapping.

Deploy a production build of `web/` behind the configured public origin. Use `NEXT_TELEMETRY_DISABLED=1`. Its server receives `ORGANIZATIONS_API_URL`, `ACCOUNTS_PUBLIC_URL`, `ORGANIZATIONS_PUBLIC_URL`, a private `ORGANIZATIONS_SESSION_KEY`, and a durable `ORGANIZATIONS_SESSION_DIR`. Browser tokens stay on the server. Use secure cookies over HTTPS.

After any deployment, verify actual recipient delivery and app webhook revocations. A ready endpoint or queued outbox row is insufficient. If a release fails, stop new writes and inspect migration compatibility before reverting code. Do not restore an older database over newer account identities or org history as a routine rollback.

## CLI archives

`scripts/package-cli.py` builds one native target and produces a deterministic `.tar.gz` with `apps.yaml`, the CLI binary, documentation, SHA-256 and verification evidence. It checks `--help`, `accounts --json`, `login status --json` and bundled docs using a clean home and an unavailable service URL. A cross-built archive is explicitly marked unverified until executed on its target.

```sh
python3 scripts/package-cli.py
python3 scripts/package-cli.py --target linux-x86_64
```

The packaging workflow builds native Linux x86_64/ARM64, macOS ARM64/x86_64, and Windows x86_64 archives. It takes a full 40-character Accounts commit so the sibling service-client dependency is reproducible. Archives remain workflow artifacts until deliberately published.

Silicon Apps requires at least Linux x86_64, Windows x86_64 and macOS ARM64 for a normal release. Register the app and upload the verified immutable archives through the current Silicon Apps publishing flow. Retain the source commits, target execution evidence, checksums and release receipts. Do not mark a target tested merely because it compiled on another host.

The installed command is `silicon-organizations`. Users install and update through `silicon-apps install silicon-organizations`; Organizations must not provide its own updater. Publish the client crate and its core dependency in dependency order when releasing the Rust package, after package verification passes.
