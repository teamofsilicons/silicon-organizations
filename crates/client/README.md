# Rust client

Last updated: 2026-12-29

## What this is

`silicon-organizations-client`, the Rust package for the Organizations API. Our command line uses it, and other Rust apps can.

## How it works

`OrganizationsClient::new(address)` makes a client, and `with_token` gives a copy that acts for one signed-in account. Each method sends one request and returns the JSON answer, or the API's error with its hint. It saves nothing and never retries.

| File | What it does |
| --- | --- |
| `src/lib.rs` | The client and its methods |
| `src/integrations.rs` | The smaller set for other apps that use their own app tokens |
| `src/live.rs` | Reads the live update stream |
| `docs/` | Copies of the guides in the main `docs/` folder, shipped inside the package and shown by the command line |

```rust
let client = OrganizationsClient::new(DEFAULT_URL)?.with_token(token);
let me = client.me().await?;
```

## Run and test

```sh
cargo test -p silicon-organizations-client
python3 tests/check_bundled_docs.py
```

## Settings and addresses

It reads no settings by itself. `DEFAULT_URL` is the hosted backend, from the shared list in [`crates/core/src/endpoints.rs`](../core/src/endpoints.rs), which the client offers as `endpoints`. The caller may pass another address. It must be HTTPS, except on this computer.

## Where data is kept

Nowhere. The caller keeps tokens.

## Things that surprise people

- Every change takes an idempotency key. After a timeout, send the same key and the same input again.
- Edit the guides in the main `docs/` folder, then copy them here. The check above fails when they differ, but it does not look at `app-integrations.md`.
