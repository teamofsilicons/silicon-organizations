# Saved working scripts

Hand-written scripts that existed only in git-ignored folders of the working copies on Saket's Mac. Saved unchanged on December 26, 2026 so they are not lost. They are a record, not supported tools: most are tied to one past release, to local ports and to paths on that Mac. Several write to production or publish. Read a script before running it.

| Folder here | Original location | What it holds |
| --- | --- | --- |
| `main-checkout/` | `silicon-organizations/.dev/` | Install and live checks for the November 16 app-session release |
| `main-checkout/release-sessions/` | `silicon-organizations/.dev/release-sessions/` | Transfer, install, CLI upload and live checks for release 0.2.0 (November 10) |
| `interface-people/` | `.worktrees/org-interface-people/silicon-organizations/.dev/` | Local fixtures, end-to-end tests, install and catalog scripts for the November 18 Interface API release |
| `interface-people/web-screens/` | the same worktree's `web/.screens/` | Browser checks for that release |

- `interface-people/spec.py` generated `docs/openapi.json` as first committed. The file was later edited by hand, so running the script now would drop the `before` and `order` activity-log parameters.
- The supported production installer is `deploy/install.py`; the steps are in `deploy/README.md`.
- Not saved: databases, logs, build output, session and app credentials, and two scripts whose code is already in `scripts/acceptance-silicon.py` and `tests/live_logo_cli.py`.
