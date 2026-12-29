# Publishing rules

Last updated: 2026-12-29

## What this is

`silicon-publishing-policy`, a small Rust package that answers one question: may this account create, read, edit, publish or manage this app, Interface or Cell for an organization? Accounts, Apps, Interfaces and Cells use it, so they all decide the same way.

## How it works

Everything is in `src/lib.rs`.

1. An app calls `fetch` with a person's own app token, or `fetch_service` with the app's own secret for background work. Organizations answers with a `Context`: the person's organizations, teams and permissions.
2. The app keeps a `ResourcePolicy` beside each thing it stores: who may use it, and any extra grants.
3. `Context::allows` combines the two. If the person may use that product at all, owners and admins may do everything. Others need a grant, to them or to their team.

`lookup_publisher` finds the organization that something can be published under. All calls share one HTTP client, so they reuse open connections; no answer is kept. [`CHANGELOG.md`](CHANGELOG.md) lists what each version added.

## Run and test

```sh
cargo test -p silicon-publishing-policy
```

## Settings and addresses

None. The caller passes the Organizations address and the token.

## Where data is kept

Nowhere. Organizations keeps the rules of each organization, and each app keeps the policy of its own things.

## Things that surprise people

- Never accept a `Context` from a caller. Only one fetched from Organizations counts.
- A thing belongs to the organization, not to the member who made it. When that member leaves, their access ends and the thing stays.
- This package has its own version number. Other repositories use the published version or a copy, so a change here reaches them only after a release.
