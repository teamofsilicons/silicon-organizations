# Organizations API

Last updated: 2026-12-26

## What this is

The backend of Silicon Organizations, one program called `organizations-api`. It decides who belongs to which organization, who may do what, and which apps each member may open. Our site, the command line, the Rust client, other Silicon apps and standalone Interfaces call it.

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
| `src/logos.rs` | Logo uploads: decoded, scaled and saved again as PNG |
| `src/live.rs` | Live updates: a stream that says "something changed", never what |
| `src/worker.rs` | Runs every two seconds: sends saved messages, reads Accounts events, ends old votes, removes unused logos |
| `src/notifications.rs` | Names of the notification types sent through Ting |

Every address and answer is in [`docs/openapi.json`](../../docs/openapi.json), also served at `/v1/openapi.json`. `/healthz` and `/readyz` say whether the service and its database work.

## Run and test

Accounts must be checked out beside this repository. [Local development](../../docs/development.md) starts Accounts, PostgreSQL and Ting too.

```sh
cargo run -p silicon-organizations-server
ORGANIZATIONS_TEST_DATABASE_URL=postgres://postgres@127.0.0.1:5548/a_test_database cargo test -p silicon-organizations-server
```

Without `ORGANIZATIONS_TEST_DATABASE_URL` the database tests pass without checking anything.

## Settings and addresses

They are read in `main()` in `src/main.rs`; examples are in [`.env.example`](../../.env.example).

| Setting | What it is |
| --- | --- |
| `ORGANIZATIONS_BIND` | Where the API listens |
| `ORGANIZATIONS_DATABASE_URL` | Its PostgreSQL database |
| `ORGANIZATIONS_APP_SECRET` | Secret. This app's credential at Accounts |
| `ORGANIZATIONS_SESSION_KEY` | Secret. Seals saved answers. Keep it across releases |
| `ORGANIZATIONS_PUBLIC_URL` | The site's address, used in links |
| `ORGANIZATIONS_ACCOUNTS_URL`, `ORGANIZATIONS_CONTACTS_URL`, `ORGANIZATIONS_APPS_URL`, `ORGANIZATIONS_TING_URL` | The services it calls |
| `ORGANIZATIONS_TING_APP_ID` | Ting's app name at Accounts, normally `ting` |
| `ORGANIZATIONS_ENVIRONMENT` | `production` demands HTTPS and live delivery |
| `ORGANIZATIONS_DELIVERY` | `live`, or `local` to send no mail or notifications |
| `ORGANIZATIONS_LOG` | How much to log |

## Where data is kept

PostgreSQL. The tables are in [`migrations/`](../../migrations), and the service applies new ones when it starts. One row in `organizations` holds a whole organization as JSON: members, teams, invitations, votes and rules. `audit_events` is the log, `outbox` holds messages to send, `operations` holds saved answers, and `organization_logos` holds the pictures.

## Things that surprise people

- Some saved answers hold a Silicon's new key, so they are encrypted with `ORGANIZATIONS_SESSION_KEY`. A new key makes them unreadable.
- A failed notification never undoes a change. It stays in `outbox` and is tried again.
- Live updates stop after five minutes on purpose; the caller opens a new one.
- A logo link that is not recognized as our own counts as another picture, and the old upload is deleted at the next save.
