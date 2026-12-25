# Command line

Last updated: 2026-12-26

## What this is

`silicon-organizations`, the command that Carbons and Silicons use to run organizations from a terminal. It has the same rights as the site. People install it with `silicon-apps install silicon-organizations`.

## How it works

`src/main.rs` holds the commands and does the work; `src/help.rs` holds the examples shown by `--help`. For one run it:

1. finds its folder, takes a lock, and loads the saved settings and sign-in;
2. renews the sign-in if it is about to end;
3. saves an idempotency key for the exact command before it sends a change, and removes it once the change worked, so running the same command again after an error does not do it twice;
4. calls the API through the [Rust client](../client/README.md) and prints a table, or JSON with `--json`.

`silicon-organizations docs guide` prints the full guide, also in [`docs/guide.md`](../../docs/guide.md).

## Run and test

```sh
cargo run -p silicon-organizations -- --help
cargo test -p silicon-organizations
python3 scripts/package-cli.py
```

The last one builds the installable archive for this computer and checks it.

## Settings and addresses

| Setting | What it is |
| --- | --- |
| `--url`, `ORGANIZATIONS_URL`, or `config url` | The Organizations address, in that order. The default is `DEFAULT_URL` in the client |
| `--home`, `SILICON_HOME`, or `config home` | The folder that holds everything below |

## Where data is kept

In `.organizations` inside the home folder, readable only by its owner: `config.json` (settings), `session.json` (the sign-in) and `pending.json` (keys of unfinished changes).

## Things that surprise people

- A sign-in is used only with the address that issued it. After changing the address, sign in again.
- Create an organization from a personal account; run it from the work account that comes with it.
- A Silicon's key is printed once, when it is created or replaced. It is not saved.
- Use a separate home folder for each automated identity.
