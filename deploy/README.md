# Deployment and distribution

Last updated: 2026-12-29

## What this is

How the Organizations backend and site go live, and how the command line is packaged. People who release Organizations use it.

## How it works

The backend is one container image. It runs in the shared cluster in AWS Mumbai (`ap-south-1`), described in [silicon-infrastructure](https://github.com/teamofsilicons/silicon-infrastructure).

1. A push to `staging` starts `backend.yml`. It builds the image, runs [all backend tests](pods/test.sh) against it and stores it. Nothing goes live. The commit gets the mark `silicon/staging`.
2. `staging` is merged into `main`. `main-source.yml` refuses any other branch, and a commit without a green mark.
3. When the GitHub variable `SILICON_DEPLOYS` is `on`, `backend.yml` releases exactly that image: `migrate` runs, new copies start, and the old ones stop when the new ones are ready. It is watched for 15 minutes, and the last good version comes back by itself if something is wrong.

[How a backend goes live](https://github.com/teamofsilicons/silicon-infrastructure/blob/main/DEPLOYS.md) has the details, and how to go back by hand.

| File | What it does |
| --- | --- |
| `pod.yaml` | What one copy needs: settings, secrets, size, number of copies |
| [`pods/`](pods/README.md) | How several copies work together, and the tests of the image |
| `stack.json`, `package.py`, `install.py`, `test_install.py` | [One server of its own](#one-server-of-its-own) instead of the cluster. Production does not use it |
| `verification-*.json` | What was checked after earlier releases |

| Address | Serves | Runs on |
| --- | --- | --- |
| `backend.organizations.teamofsilicons.com` | The API | AWS |
| `organizations.teamofsilicons.com` | The site | Vercel |

AWS serves no pages. The site answers no API calls: its pages call the backend, and `/auth/*` and `/api/orgs/logos/*` on the site only redirect there.

## The site

The site is the Vercel project with root directory `web/`, including files outside it because the docs pages are built from `../docs`. Vercel builds the branch `website` and puts it live. The run of a merge to `main` moves that branch once the new copies of the server are ready, and moves it back if the server then fails its 15-minute watch. Nobody pushes to `website` by hand.

It needs no secret and no production setting. Set the `SILICON_*_URL` names from `web/README.md` only for a company's own services.

For a few minutes the old pages meet the new backend, and after going back it can be the other way round. So both must work with the version before.

## Service configuration

- The settings are in [`.env.example`](../.env.example) and [`pod.yaml`](pod.yaml). Secrets never belong in the repository, process arguments, the site or logs.
- Accounts and Organizations are separate services with separate PostgreSQL databases.
- Register `silicon-organizations` in Accounts with the callback `https://organizations.teamofsilicons.com/auth/callback`, and give the backend its own app secret. Accounts' private routes for organizations accept only this app.
- Accounts must know the site's address, because invitations return there.
- Keep `ORGANIZATIONS_SESSION_KEY` across releases: it opens the saved answers and the site's sign-ins.
- Whatever stands in front must pass `/v1/orgs/*/events` on unbuffered and uncompressed, and allow a connection for at least 325 seconds. The backend closes streams after four to five minutes.

After a release, check a sign-in, an invitation, choosing a work account, an app access change and a notification that really arrives. A ready server or a queued message proves none of these. If a release fails, never put an older database over newer accounts or history.

## Ting 0.4 and live views

The backend needs Ting 0.4. It registers 13 types before it sends notifications or opens live views. Twelve are for people: `roleChanged`, `ownerOffered`, `ownerLeft`, `ownerRemoved`, `voteStarted`, `votePassed`, `voteFailed`, `voteCancelled`, `teamAdded`, `teamRemoved`, `memberRemoved` and `inviteSent`, each after `silicon-organizations.`. The last, `silicon-organizations.workspaceChanged`, holds nothing and goes only to the receiver of an open view.

- Without Ting there are no live updates. Everything else works, and notifications wait in `outbox`.
- Never give a waiting message a new key. With its old key it is sent once, however often it is tried.
- Never reset people's subscriptions to make a test pass.

## CLI archives

`scripts/package-cli.py` builds one target and makes a `.tar.gz` with `apps.yaml`, the command, the licence and the docs. Beside it are its SHA-256 and a record of the checks. It runs `--version`, `--help`, `accounts --json`, `login status --json` and `docs guide` with an empty home and no service. An archive built for another system is marked as not verified.

```sh
python3 scripts/package-cli.py
python3 scripts/package-cli.py --target linux-x86_64
```

A new version is part of an ordinary release. Raise the version and write its notes; a push to `staging` then builds and starts every package, and after a merge to `main`, once the backend was watched for 15 minutes, exactly these files are published. [`deploy/packages.toml`](../deploy/packages.toml) says what that is, and [DEPLOYS.md](https://github.com/teamofsilicons/silicon-infrastructure/blob/main/DEPLOYS.md#packages) how it works and what to do when it stops.

`package-cli.yml` builds Linux x86_64 and ARM64, macOS ARM64 and x86_64, and Windows x86_64, each on its own system. It can also be started by hand, to look at packages before that. The notes of each release are in [`crates/cli/releases`](../crates/cli/releases), the receipts in [`docs/evidence`](../docs/evidence) (`apps-release-*.json`).

Silicon Apps needs at least Linux x86_64, Windows x86_64 and macOS ARM64, or a public reason for a missing one. Don't call a target tested because it compiled on another one.

People install and update with `silicon-apps install silicon-organizations`. Organizations has no updater of its own. When releasing the Rust packages, publish the core before the client.

## One server of its own

These files put the backend, its PostgreSQL and Caddy on one ARM64 server with Amazon Linux 2023.

1. `stack.json` makes the server, a fixed address, a private bucket and the access rights. Only AWS Systems Manager can reach the server for administration.
2. `production-package.yml`, started by hand, builds the API (glibc 2.34) and runs `package.py`, which needs a clean checkout and writes the archive and its SHA-256. If GitHub cannot store them, they are assets of a draft release named `production-build-RUN_ID-ATTEMPT`.
3. A person uploads the archive to `releases/` in the bucket, downloads it on the server, checks its SHA-256 and runs the `install.py` inside it as root with `--archive`, `--sha256`, `--revision`, `--secret`, `--bucket` and `--region`.
4. `install.py` checks the archive, reads the secret from AWS Secrets Manager, backs up the database, runs `organizations-api migrate` and starts the services. Only one can run at a time. If the new release does not become ready, it stops the services and leaves the choice to a person: the database may already have changed.

The secret is JSON with `ORGANIZATIONS_APP_SECRET`, `ORGANIZATIONS_DATABASE_URL` (user and database `organizations` on `127.0.0.1`) and `ORGANIZATIONS_SESSION_KEY` (32 random bytes as base64url).

Caddy passes `/v1/*`, `/healthz` and `/readyz` to the API and answers 404 to the rest. The database is backed up every hour: three days on the server, 30 days in the bucket. Try a backup by restoring it to a separate database, never over the live one.

`python3 -m unittest deploy/test_install.py` tests the installer without a server.
