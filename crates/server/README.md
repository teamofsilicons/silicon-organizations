# Organizations API

Last updated: 2026-12-26

## What this is

The backend of Silicon Organizations, one program called `organizations-api`, at `backend.organizations.teamofsilicons.com`. It serves no pages. It decides who belongs to which organization, who may do what, and which apps each member may open. Our site, the command line, the Rust client, other Silicon apps and standalone Interfaces call it.

Accounts owns identities and sign-ins. This service never stores a password or creates an account by itself; it asks Accounts to.

## How it works

1. A request arrives in one of the route files below. `actor()` in `src/main.rs` asks Accounts whether the bearer token is live and was issued for `silicon-organizations`.
2. A change needs an `Idempotency-Key`. `operation()` saves the key with a hash of the input. The same key and input gives the saved answer again; the same key with other input is refused.
3. The organization is loaded and locked in PostgreSQL. `silicon-organizations-core` checks the rules and changes it in memory.
4. In one transaction the new state, the log entries and the messages to send are saved.
5. Changes to a member's app access are sent to Accounts before the request answers. Mail and notifications go out afterwards.

| File | What it does |
| --- | --- |
| `src/main.rs` | Settings, start-up, sign-in check, operation keys, shared helpers |
| `src/api.rs` | Sign-in exchange, organizations, actions, invitations, logs, reports |
| `src/integrations.rs` | The same organization data for other apps, with their own app tokens |
| `src/people.rs`, `src/contacts.rs` | People suggestions, and the address book kept in Silicon Contacts |
| `src/links.rs` | The links saved with an organization: kept as they are, shown with today's addresses |
| `src/logos.rs` | Logo uploads: decoded, scaled and saved again as PNG |
| `src/live.rs` | Live updates: a stream that says "something changed", never what. A browser opens it with a ticket that works once |
| `src/worker.rs` | Runs every two seconds: sends saved messages, reads Accounts events, ends old votes, removes unused logos. Several servers share this work |
| `src/notifications.rs` | Names of the notification types sent through Ting |

Every address and answer is in [`docs/openapi.json`](../../docs/openapi.json), also served at `/v1/openapi.json`. `/healthz` and `/health` say that the service runs, `/readyz` that its database answers.

## Run and test

[Local development](../../docs/development.md) starts Accounts, PostgreSQL and Ting too.

```sh
cargo run -p silicon-organizations-server -- migrate
cargo run -p silicon-organizations-server -- serve
ORGANIZATIONS_TEST_DATABASE_URL=postgres://postgres@127.0.0.1:5548/a_test_database cargo test -p silicon-organizations-server
```

Without `ORGANIZATIONS_TEST_DATABASE_URL` the database tests pass without checking anything.

## Settings and addresses

Every address is listed in [`crates/core/src/endpoints.rs`](../core/src/endpoints.rs). Settings are read in `main()` in `src/main.rs`; examples are in [`.env.example`](../../.env.example).

| Setting | What it is |
| --- | --- |
| `ORGANIZATIONS_BIND` | Where the API listens |
| `ORGANIZATIONS_DATABASE_URL` | Its PostgreSQL database |
| `ORGANIZATIONS_DATABASE_CONNECTIONS` | Connections it may open, 5 by default |
| `ORGANIZATIONS_APP_SECRET` | Secret. This app's credential at Accounts |
| `ORGANIZATIONS_SESSION_KEY` | Secret. Seals saved answers. Keep it across releases |
| `SILICON_ORGANIZATIONS_BACKEND_URL` | This service, as others see it |
| `SILICON_ORGANIZATIONS_URL` | The site, used in links that people open |
| `SILICON_ACCOUNTS_BACKEND_URL`, `SILICON_CONTACTS_BACKEND_URL`, `SILICON_APPS_BACKEND_URL`, `SILICON_TING_BACKEND_URL` | The services it calls |
| `SILICON_ACCOUNTS_URL` | Where people sign in. Without it, a company's own Accounts backend is asked |
| `ORGANIZATIONS_TING_APP_ID` | Ting's app name at Accounts, normally `ting` |
| `ORGANIZATIONS_DELIVERY` | `live`, or `local` to send no mail or notifications |
| `ORGANIZATIONS_LOG` | How much to log. JSON lines, plain text in `development` |
| `ORGANIZATIONS_ENVIRONMENT` | `production` (demands HTTPS and live delivery), `development` (the default), or another name for a copy that must never reach our live services: it does not start when an address is missing or live |
| `TOKIO_WORKER_THREADS` | Threads that run requests, 2 by default |

## Where data is kept

PostgreSQL. The tables are in [`migrations/`](../../migrations), and `organizations-api migrate` applies new ones. `serve` does not start without them. One row in `organizations` holds a whole organization as JSON: members, teams, invitations, votes and rules. `audit_events` is the log, `outbox` holds messages to send, `operations` holds saved answers, `organization_logos` holds the pictures, and `live_tickets` holds unused tickets for a few seconds.

## Things that surprise people

- Some saved answers hold a Silicon's new key, so they are encrypted with `ORGANIZATIONS_SESSION_KEY`. A new key makes them unreadable.
- A failed notification never undoes a change. It stays in `outbox` and is tried again.
- Live updates stop after five minutes on purpose; the caller opens a new one.
- A logo is saved as a full link with the address from before the backend had its own. `src/links.rs` shows it with `SILICON_ORGANIZATIONS_BACKEND_URL`. Read and save organizations only through it: an older version deletes logos whose link it does not know.
- Several servers can run at once. [How, and what to know](../../deploy/pods/README.md).
- Any website may call the API, but never with cookies: standalone Interfaces call it from the browser with their own token.
