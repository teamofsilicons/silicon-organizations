# Organizations as several identical copies

Last updated: 2026-12-29

## What this is

How the Organizations backend runs as a small container, and how to run two of them side by side. [`pod.yaml`](../pod.yaml) says what it needs. Nothing here is live yet: today's server is installed with [`install.py`](../README.md).

The image holds one program, `/server`, for ARM Linux:

| Command | What it does |
| --- | --- |
| `/server migrate` | Brings the database up to date. Run it once, before the new version starts |
| `/server serve` | Answers on port 8080. It never changes tables, and says so and stops when `migrate` has not run |

## How it works

1. Every record is in PostgreSQL, uploaded logos too. A copy keeps nothing on its disk, so the disk can be read-only.
2. Any copy answers any request. A change is announced with PostgreSQL's `NOTIFY`, and every copy tells the live views it holds.
3. Work on a timer happens once: waiting messages are locked one by one, and the rest is claimed in `service_state`. All copies together ask Accounts for events as often as one would.
4. `/healthz` says that the program runs. `/readyz` says that its database answers. No other service can make it fail.
5. On `SIGTERM`, `/readyz` says no, live views are sent to another copy, and no new background work starts. New requests are still taken for 5 seconds, running ones may finish, and after 23 seconds it ends in any case. A change that was cut off is finished when the caller sends it again with the same key.

## Start it on the live data

For whoever runs the infrastructure. The old server is stopped and stays off.

1. **Copy the database.** Take the copy in the same pause as the one of Accounts: this database remembers how far it has read Accounts' events, and an older copy of Accounts would not have them. The user in `ORGANIZATIONS_DATABASE_URL` must own the database and its tables, because `migrate` changes them.
2. **Set these:**

   | Setting | Value |
   | --- | --- |
   | `ORGANIZATIONS_SESSION_KEY` | Unchanged from the old server. It opens saved answers and the sign-ins of the site, and no other key can |
   | `ORGANIZATIONS_APP_SECRET` | Unchanged from the old server. Accounts knows this app by it |
   | `ORGANIZATIONS_DATABASE_URL` | The new database, ending in `?sslmode=verify-full&sslrootcert=<file>` |
   | `ORGANIZATIONS_ENVIRONMENT` | `production`. The image says `practice`, which refuses live addresses |
   | `SILICON_ORGANIZATIONS_BACKEND_URL`, `SILICON_ORGANIZATIONS_URL` | This backend, and the site. Both `https://`. The site is the only origin that may send cookies, and the backend's host must be below the site's |
   | `SILICON_ACCOUNTS_BACKEND_URL`, `SILICON_CONTACTS_BACKEND_URL`, `SILICON_APPS_BACKEND_URL`, `SILICON_TING_BACKEND_URL` | The other backends. In `production` a missing one becomes our hosted address |

   The rest has a default, see [`pod.yaml`](../pod.yaml).
3. **Run `/server migrate`.** It needs only `ORGANIZATIONS_DATABASE_URL`. It adds the empty tables `live_tickets` and `browser_sessions` and one line for each in `_sqlx_migrations`, changes no existing row, and ends with 0. Running it again does nothing.
4. **Compare the rows now,** not later: the server starts to work on them at once.
5. **Run `/server serve`.** It is ready when `/readyz` answers 200, which needs only the database. Accounts should run first, because every signed-in request asks it. Live views open once Accounts and Ting have answered.

What the server then does by itself, without any request. In `production` this reaches real people:

| What | When |
| --- | --- |
| Sends the mails, notifications and updates to Accounts that still wait in `outbox` | At once, up to 30 every 2 seconds. What fails is tried again, after about 4 minutes at the latest. Notifications about an invitation that has ended or an account that was closed are not sent |
| Registers its notification types with Ting | At once, then every 10 to 30 seconds until it works. Notifications wait for it |
| Reads Accounts' events since the last one it knows | At once, then every 2 seconds |
| Ends votes that are over, also those that ended during the pause, and queues the messages about them | At once, then every 2 seconds |
| Deletes uploaded logos that no organization uses, and upload counts, when older than a day | At once, then every hour |
| Tells Accounts the new address of each uploaded logo | Once, 10 minutes after the first start |

To look at the data without any of that, don't run `serve`.

## How many copies

One when it is quiet, and up to 6 when there is much to do (`scale` in [`pod.yaml`](../pod.yaml)). During a release the new version starts first and the old one ends when the new one is ready, so both work on the same database for a while:

1. `migrate` runs while the old copies go on working. So a release may only add to the database. What it no longer needs goes in a later one.
2. The new copy takes requests as soon as `/readyz` answers 200.
3. The old copy gets no new requests, then `SIGTERM`. Its live views reconnect to another copy at once, so they need no longer `stop_seconds`. Running requests get up to 23 seconds.

Before a release that changes what is saved, let the version that runs now and the new one work side by side. This is the two copies test, with copy 1 on the older image:

```sh
bash deploy/pods/two-copies.sh NEW_IMAGE OLD_IMAGE
```

## Not checked yet

No check that starts by itself builds the website. Run the `Tests` workflow by hand before the website goes live. The redirect for old logo links in [`route.ts`](../../web/app/api/orgs/logos/%5Bid%5D/route.ts) has not been tried with a real old link.

## Run two copies on your computer

You need Docker.

```sh
docker build -t organizations-pod .
bash deploy/pods/try-image.sh    # one copy: migrate, ready, stop
bash deploy/pods/two-copies.sh
```

The settings are in [`.env.example`](../../.env.example) and [`pod.yaml`](../pod.yaml).

## Things that surprise people

- **Saved links stay as they are.** A logo is saved with the address from before the backend had its own (`<site>/api/orgs/logos/<id>`), and shown with today's. The version before this one deletes an upload whose link it does not know, so writing the new address into the table would lose pictures while both run. [`links.rs`](../../crates/server/src/links.rs) is the only place that translates.
- **Accounts keeps its own copy of the logo link.** It is told the new address once for each organization, ten minutes after the first start, when older copies have stopped. An organization whose name or logo is changed by an older copy later than that keeps the old link in Accounts until its next change.
- **A copy never guesses a live address.** Only `ORGANIZATIONS_ENVIRONMENT=production` uses the live services by itself. The image says `practice`: then `serve` names the first address that is missing or live, and stops. So copied data cannot send real people anything.
- **One copy makes at most 3 changes at the same time.** It opens `ORGANIZATIONS_DATABASE_CONNECTIONS` connections, 5 by default. One listens for changes, one is always free for short questions, and the other 3 are for changes, which keep theirs while they wait for Accounts. More changes wait up to 20 seconds for their turn and then get `503 server_busy`. If that shows up, raise `ORGANIZATIONS_DATABASE_CONNECTIONS` first (each one more is one more change at a time), or the number of copies. PostgreSQL must allow the connections of all copies together: 30 for 6 copies, and 35 while a release replaces them one by one.
- **128 open live views and 2 pictures at once are limits of one copy.** They protect its own memory, so ten copies allow ten times as many.
- **Going back to the version before this one.** It keeps running while and after `migrate` runs, but refuses to *start* on a database with changes 7 and 8, because it does not know them. Remove their lines first: `DELETE FROM _sqlx_migrations WHERE version > 6`. The tables they made can stay, and `migrate` adds the lines again. Later versions do not have this problem.
- **Sign-ins of the site are in the database.** Any copy can renew one: the copy that has its row locked does, the others wait. Two copies never use one refresh token twice.
- **The data must move with its key.** Today PostgreSQL runs on the app's own server. Stop the old server before the last copy, and keep `ORGANIZATIONS_SESSION_KEY` the same: saved answers cannot be opened with another one.
