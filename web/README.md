# Silicon Organizations web

Next.js App Router, React, TypeScript and Silicon UI. The shared component sources and their registry checksums are retained in `components/silicon-ui/`. The Carbon-maintained `../understanding/UNDERSTANDING.md` is the product contract.

Run `pnpm install`, then `pnpm dev`. Default local origin: `http://localhost:8661`. Run `pnpm typecheck`, `pnpm lint`, `pnpm test` and `pnpm build` before release. With the local site running, `pnpm test:ux` checks guided Silicon setup; `pnpm test:recovery` checks interrupted creation; `pnpm test:handoff` checks creator key safety; and `pnpm test:creation-layout` checks compact viewports. These use intercepted fixture responses.

## Configuration

- `ORGANIZATIONS_API_URL`: private Organizations API origin, default `http://127.0.0.1:8660`.
- `ORGANIZATIONS_PUBLIC_URL`: the exact browser origin.
- `ACCOUNTS_PUBLIC_URL`: the public Accounts origin, default `http://localhost:8650` in development.
- `ORGANIZATIONS_SESSION_KEY`: 32 random bytes encoded as base64url; required in production. Never commit it.
- `ORGANIZATIONS_SESSION_DIR`: persistent private directory for encrypted browser sessions, shared across processes on a host. It must survive deployment. Default `.sessions` is development only; production must set a persistent location.

The browser holds only an authenticated opaque HttpOnly cookie. On HTTPS origins both session and OAuth-state cookies use the `__Host-` prefix, with no Domain attribute. OAuth uses PKCE S256 and a sealed ten-minute state cookie. Tokens remain encrypted in the server session directory. Refresh operations are saved before exchange, serialized by an automatically renewed filesystem lease, and replayed with the same operation key after transient failures. Revocation keeps a tombstone, preventing older cookies from restoring a signed-out session. The original refresh expiry is never extended. Multiple hosts require a shared durable session volume with atomic filesystem locking, or a replacement transactional store.

The same-origin `/api/orgs/*` BFF blocks internal/auth/dev endpoints and applies Origin checks to mutations. Accounts access and refresh tokens stay on the server. Authentication and invitation exchange have separate server routes. New-email invitations hand their one-use Accounts proof to `/auth/work-invite` by an origin-checked POST, so the proof stays out of URLs. Creating or rotating a Silicon deliberately displays its new STK once in the custodian's dialog.

## Product surfaces

The workspace reads the server's capabilities and renders members, invitations, teams, app settings, owners/votes and logs accordingly. The server remains authoritative for every role and constraint. Secret STK answers are removed from the mutation cache and shown only in the current dialog. Idempotency keys persist for retries of each logical action.

`/docs` renders the actual root `docs/*.md`, bundled by `scripts/build-docs.mjs` before development, typechecking and builds. Raw HTML in Markdown is not executed. The site records no telemetry.

The neutral system-font design follows Accounts `web/blank-canvas` at `9dc6583`. Like that reference, the application stays in light mode regardless of system preference. Desktop uses an inset scrolling page and fixed navigation; mobile opens the complete navigation in a modal. Sections have durable `?org=…&section=…` URLs. `pnpm screens` checks isolated fixture layouts at 1440 and 390 pixels under both system color preferences, including guided flows and permission/profile dialogs. It performs no live mutations; browser acceptance against the dedicated local Accounts stack is recorded separately.
