# Organizations API

Last updated: 2026-12-29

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
| `src/sessions.rs` | Sign-ins of our site: start, return from Accounts, renewal, sign-out, and the cookie that stands in for a token |
| `src/integrations.rs` | The same organization data for other apps, with their own app tokens |
| `src/people.rs`, `src/contacts.rs` | People suggestions, and the address book kept in Silicon Contacts |
| `src/links.rs` | The links saved with an organization: kept as they are, shown with today's addresses |
| `src/logos.rs` | Logo uploads: decoded, scaled and saved again as PNG |
| `src/live.rs` | Live updates: a stream that says "something changed", never what. A browser opens it with a ticket that works once |
| `src/worker.rs` | Receives and logs the events that Accounts pushes. Every two seconds: sends saved messages, ends old votes. Every hour: removes unused logos. Several servers share this work |
| `src/notifications.rs` | Names of the notification types sent through Ting |

### How a browser is signed in

1. The site sends the browser to `GET /v1/session/start`, which sends it on to Accounts. Each attempt is saved in `browser_sign_ins` for ten minutes with a digest of a random secret held only in that attempt's cookie (`__Host-so_signin_…`, at most three per browser so several tabs work). `return_to` accepts only paths of the site.
2. Accounts returns the browser to the site's `/auth/callback`, which redirects to `GET /v1/session/callback`. Only the browser with that cookie can finish it, and only once: the first request turns the code into tokens, saves them sealed in `browser_sessions`, clears the verifier, and sets a random id in `__Host-so_session` (kept only as a digest) and `so_signed_in`. A reload or second request only opens the page with no fresh session cookie. Any previous session that browser held is removed immediately and revoked at Accounts in the background (`ended_browser_sessions` retries if Accounts is away).
3. The page calls the ordinary routes with that cookie. `signed_in()` puts the access token of the session into the request, so every other file sees only bearer tokens. A request with an `Authorization` header never looks at the cookie.
4. An access token in its last minute is renewed first. Whoever has the row locked renews; the others wait for the result, on every copy of the server. The operation key comes from the refresh token, so a renewal whose answer got lost is repeated and not made twice.
5. `POST /v1/session/sign-out` revokes the sign-in at Accounts and deletes the row. `POST /v1/session/work-invite` takes the form of Accounts' invitation page.

Cookies count only for our own page: a change needs `Origin` to be exactly `SILICON_ORGANIZATIONS_URL`, and only that origin gets `Access-Control-Allow-Credentials`. `/v1/integrations/*` and `/v1/auth/*` never look at the cookie.

The routes for the site, Interfaces and the command line are in [`docs/openapi.json`](../../docs/openapi.json), also served at `/v1/openapi.json`. The ones for other apps are in [`docs/app-integrations.md`](../../docs/app-integrations.md); `/v1/session/*` is only for our site and described above. `/healthz` and `/health` say that the service runs, `/readyz` that its database answers.

## Run and test

[Local development](../../docs/development.md) starts Accounts, PostgreSQL and Ting too.

```sh
cargo run -p silicon-organizations-server -- migrate
cargo run -p silicon-organizations-server -- serve
ORGANIZATIONS_TEST_DATABASE_URL=postgres://postgres@127.0.0.1:5548/a_test_database cargo test -p silicon-organizations-server
```

Without `ORGANIZATIONS_TEST_DATABASE_URL` the database tests pass without checking anything.

## Settings and addresses

Every address is listed in [`crates/core/src/endpoints.rs`](../core/src/endpoints.rs). Settings are read in `serve()` in `src/main.rs`; examples are in [`.env.example`](../../.env.example).

| Setting | What it is |
| --- | --- |
| `ORGANIZATIONS_BIND` | Where the API listens |
| `ORGANIZATIONS_DATABASE_URL` | Its PostgreSQL database |
| `ORGANIZATIONS_DATABASE_CONNECTIONS` | Connections it may open, 5 by default |
| `ORGANIZATIONS_APP_SECRET` | Secret. This app's credential at Accounts |
| `ORGANIZATIONS_SESSION_KEY` | Secret. Seals saved answers and the sign-ins of our site. Keep it across releases |
| `SILICON_ORGANIZATIONS_BACKEND_URL` | This service, as others see it. Its host must be the site's host or one below it, for the cookies |
| `SILICON_ORGANIZATIONS_URL` | The site: used in links that people open, and the only origin that may send cookies |
| `SILICON_ACCOUNTS_BACKEND_URL`, `SILICON_CONTACTS_BACKEND_URL`, `SILICON_APPS_BACKEND_URL`, `SILICON_TING_BACKEND_URL` | The services it calls |
| `SILICON_ACCOUNTS_URL` | Where people sign in. Without it, a company's own Accounts backend is asked |
| `ORGANIZATIONS_TING_APP_ID` | Ting's app name at Accounts, normally `ting` |
| `ORGANIZATIONS_DELIVERY` | `live`, or `local` to send no mail or notifications |
| `ORGANIZATIONS_LOG` | How much to log. JSON lines, plain text in `development` |
| `ORGANIZATIONS_ENVIRONMENT` | `production` (demands HTTPS and live delivery), `development` (the default), or another name for a copy that must never reach our live services: it does not start when an address is missing or live |
| `TOKIO_WORKER_THREADS` | Threads that run requests, 2 by default |

## Where data is kept

PostgreSQL. The tables are in [`migrations/`](../../migrations), and `organizations-api migrate` applies new ones. `serve` does not start without them. One row in `organizations` holds a whole organization as JSON: members, teams, invitations, votes and rules. `audit_events` is the log, `outbox` holds messages to send, `operations` holds saved answers, `organization_logos` holds the pictures, `browser_sign_ins` holds open and recently finished sign-in attempts, `browser_sessions` holds the sign-ins of our site, `ended_browser_sessions` holds replaced sign-ins waiting for Accounts to revoke them, and `live_tickets` holds unused tickets for 30 seconds.

## Things that surprise people

- Some saved answers hold a Silicon's new key, so they are encrypted with `ORGANIZATIONS_SESSION_KEY`. A new key makes them unreadable, and signs everybody out of the site. So does another Accounts address.
- A failed notification never undoes a change. It stays in `outbox` and is tried again.
- Live updates stop after four to five minutes on purpose; the caller opens a new one.
- A logo is saved as a full link with the address from before the backend had its own. `src/links.rs` shows it with `SILICON_ORGANIZATIONS_BACKEND_URL`. Read and save organizations only through it: an older version deletes logos whose link it does not know.
- Several servers can run at once. [How, and what to know](../../deploy/pods/README.md).
- Any website may call the API with a token of its own, as standalone Interfaces do. Cookies work only for our own page.
- An event from Accounts is known by its `event_id`, not by its number: after Accounts goes back to a backup, numbers come twice. One that cannot be processed stays in `accounts_event_inbox` with `processed=false`, is tried again and holds up no other.
- Accounts is asked once about each token, at every request. Its `actor` answer proves the signature, the app, a live sign-in and an active account. Nothing is remembered between requests, so a revoked token stops at once.
- The form of an invitation arrives with `Origin: null` when it came through the site's redirect. Then the `Referer`, which no other site can make up, must be Accounts.
