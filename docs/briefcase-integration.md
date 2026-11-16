# Briefcase integration

Briefcase uses the shared [app integration API](app-integrations.md) with its
own Accounts session at `/v1/integrations/briefcase`. Its existing paths,
request bodies and response shapes are preserved. The same implementation
supports other apps using their own app IDs and sessions.

Deploy the Organizations integration before the Briefcase
`codex/briefcase-organizations` branch. Briefcase resolves current memberships,
teams, roles and sharing groups from this service and fails closed when that
authority is unavailable. No separate Organizations login is needed.
