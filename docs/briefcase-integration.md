# Briefcase integration

Briefcase uses the shared [app integration API](app-integrations.md) with its
own Accounts session at `/v1/integrations/briefcase`. Other apps use the same
routes with their own app IDs and sessions.

Briefcase gets current memberships, teams, roles and sharing groups from this
service. No separate Organizations login is needed.
