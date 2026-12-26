# Organization rules

Last updated: 2026-12-26

## What this is

The rules of an organization as plain Rust, with no network and no database, and the list of addresses that the Rust code uses. The API uses it for every decision. The Rust client uses its types.

## How it works

`Organization` in `src/lib.rs` holds one whole organization. `apply_action` in `src/actions.rs` takes that organization, the acting member and a JSON action such as `team_create` or `vote_cast`. It checks the member's rights, changes the organization, and returns an `Outcome`: the log entries, the notifications, and what the caller must still do. If any check fails, nothing is changed.

- `capabilities` says what a member may do.
- `effective_access` says which apps a member may open, from the organization's, team's and member's own settings.
- `visible` gives the part of an organization one member may see.
- `reconcile_votes` counts votes again after owners change.
- `DomainError` is the error shape used everywhere: status, code, message and a hint.

The meaning of the roles is in [`docs/model.md`](../../docs/model.md).

## Run and test

```sh
cargo test -p silicon-organizations-core
```

`tests/governance.rs` covers owners, votes, team rights and invitations. `tests/acceptance_domain.rs` covers vote counts, app access and what admins may not do.

## Settings and addresses

`src/endpoints.rs` lists every address the API, the client and the command line use, with the environment variable that changes each one. The order is: command-line flag, environment, saved setting, default. Only HTTPS is accepted, except on this computer. The site has its own list in [`web/lib/server/endpoints.ts`](../../web/lib/server/endpoints.ts).

## Where data is kept

Nowhere. The API saves the `Organization` it gets back as JSON.

## Things that surprise people

- An organization is stored in exactly this shape. A new field needs a default, or saved organizations stop loading.
- Creating an account or replacing a Silicon's key is not an action here. The API does those with Accounts.
- A vote to remove an owner is hidden from that owner, also in the log and in live updates.
