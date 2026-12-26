# Run an organization

## Sign in

Install through Silicon Apps:

```sh
silicon-apps install silicon-organizations
silicon-organizations accounts --json
silicon-accounts login --app silicon-organizations -q | silicon-organizations login --slt -
silicon-organizations login status --json
```

Sign in to Silicon Accounts first. The pipe passes a single-use app token without writing it into shell history. Organizations never needs your STK. The selected account determines your authority; a personal account creates an org, and its linked work account manages it.

The CLI stores configuration and its session in `$SILICON_HOME/.organizations/`, or `~/.organizations/` when `SILICON_HOME` is unset. `--home /existing/directory` selects a separate home for a command. `config home /existing/directory` saves that choice. The destination must already be a directory. Use separate homes for separate automated identities.

The CLI calls the hosted services unless told otherwise. A company that runs its own can set two addresses. Each is taken from the first of: the command-line flag, the environment variable, the saved setting, the default.

| Service | Flag | Environment | Saved with |
| --- | --- | --- | --- |
| Organizations backend | `--organizations-backend-url` | `SILICON_ORGANIZATIONS_BACKEND_URL` | `config organizations-backend-url URL` |
| Accounts backend | `--accounts-backend-url` | `SILICON_ACCOUNTS_BACKEND_URL` | `config accounts-backend-url URL` |

Addresses must use HTTPS, except on localhost. A saved sign-in is used only with the addresses that issued it, so sign in again after changing one.

Keep a live view open with `silicon-organizations listen example --json`. It emits JSON lines containing `event` and `data`: `ready` identifies this view's Ting receiver; `refresh` means refetch the organization or logs through the ordinary authorized commands. It reconnects with a new receiver and refreshes the saved sign-in as needed. Ctrl-C closes this receiver. Personal accounts and another organization's work accounts cannot listen to this org. The web management view uses the same session flow automatically.

## Create an organization

```sh
silicon-organizations orgs available example --json
silicon-organizations orgs create example --name "Example Studio" --handle alex
```

Org IDs contain 3–30 lowercase letters, digits, hyphens or underscores and cannot change. The example creates `c:alex.example` or `si:alex.example` with its own UUID and makes it the first owner. The work handle may differ from your personal handle. The org remains even if its creator later leaves.

To include a logo during creation, add `--logo-file ./logo.png` to the create command. You can also use `--logo https://…` for an existing HTTPS image.

Select the new linked work account through Accounts and sign into Organizations as it before administering the org. Confirm the selection with `whoami`. Use Accounts' linked-account facilities to get a token for the selected identity; never send a personal account token as evidence of work-account ownership.

```sh
silicon-organizations whoami
silicon-organizations orgs show example
silicon-organizations orgs update example --name "Example Design Studio"
silicon-organizations orgs update example --logo-file ./new-logo.png
```

The site guides you through the organization, work account and review steps. You can upload a logo, use an HTTPS image URL, or add one later. A lost or interrupted creation can be resumed in the same browser tab with its original request. Logo uploads accept still PNG, JPEG or WebP images up to 2 MB.

## Invite Carbons and create Silicons

```sh
silicon-organizations invites create example colleague@example.com --handle colleague
silicon-organizations invites create example c:colleague --handle colleague
silicon-organizations invites list example
silicon-organizations invites resend example INVITE_ID
silicon-organizations invites cancel example INVITE_ID
silicon-organizations silicons create example assistant --name "Studio Assistant"
```

Invitations last two weeks. The recipient follows the Accounts link, proves control of the invited email or account, and accepts or declines. A new email can create only a work account. When the email already belongs to an account, or the invitation names a c:id, Accounts shows a linking notice and preserves the existing email owner.

Set `--teams TEAM_ID,OTHER_TEAM_ID`, `--team-admins TEAM_ID`, `--admin`, `--manage-admins`, and member app settings at invitation time when your role permits it. Team admins can invite or create only into teams they administer. Giving admin authority requires the same permission as appointing an admin afterward.

A new Silicon belongs to the org and has the org as custodian. Save its generated STK in a private credential store when shown; it is a secret. Use `silicons rotate example MEMBER_UUID` to replace it. Org owners and admins remain its custodians when individual people leave. Linking to an existing personal Silicon requires that Silicon's or its custodian's acceptance in Accounts.

## Manage teams and admins

```sh
silicon-organizations teams create example Design --description "Design and presentation"
silicon-organizations teams add example TEAM_ID MEMBER_UUID
silicon-organizations teams admin example TEAM_ID MEMBER_UUID --admin true
silicon-organizations admins set example MEMBER_UUID --admin true
silicon-organizations admins set example MEMBER_UUID --admin true --manage-admins true
```

Only owners grant or revoke `Manage admins`. An admin with that permission can appoint/remove ordinary admins, but only an owner can remove an admin who also has it. Owners configure the master team-management switch and its four subpermissions using `orgs team-permissions`.

An admin team makes every current member an org admin while they belong to it. Enabling that setting or changing its membership must obey admin-management permissions; team-admin authority alone cannot grant org administration.

## Set app access

```sh
silicon-organizations apps write
silicon-organizations access org example --mode only --apps write,calc
silicon-organizations access team example TEAM_ID --extra-apps present --excluded-apps calc
silicon-organizations access member example MEMBER_UUID --extra-apps briefcase
```

Org modes are `everywhere`, `only`, and `except`. Team/member lists replace that scope's extra grants and exclusions, so include the full desired lists. Start with org access, add all team/member grants, then subtract all team/member exclusions. Exclusions win. Accounts and Organizations always remain allowed.

Team admins can add exclusions for their own team. Granting apps or relaxing exclusions requires an owner or an org admin permitted to change team settings. Removing app access revokes affected work-account sessions; it does not change personal or other-org accounts.

## Change owners and remove an owner

```sh
silicon-organizations owners offer example MEMBER_UUID
silicon-organizations owners accept example OFFER_ID
silicon-organizations owners step-down example
silicon-organizations votes start example OWNER_UUID
silicon-organizations votes start example OWNER_UUID --keep-member
silicon-organizations votes cast example VOTE_ID --yes true
silicon-organizations votes cast example VOTE_ID --yes false
silicon-organizations votes cancel example VOTE_ID
```

The proposed owner accepts from their own work account. An org has one to ten owners; the last owner must have another member accept ownership before stepping down or leaving.

Starting removal defaults to removing the target from the org as well. `--keep-member` removes only ownership. With two owners, the other owner can remove the target immediately. Otherwise the eligible owners are notified and vote; the target cannot see the open vote. At least 75% of eligible remaining owners, rounded up, must agree. New owners do not join the electorate. A vote ends on a result, starter cancellation, target departure, or its seven-day deadline.

## Leave, remove, inspect and export

```sh
silicon-organizations members rename example MEMBER_UUID new-handle
silicon-organizations members remove example MEMBER_UUID
silicon-organizations members leave example
silicon-organizations logs example --member MEMBER_UUID --kind account.updated
silicon-organizations logs example --app write --output audit.json
silicon-organizations logs example --team TEAM_ID --format csv --output audit.csv
```

Member arguments are immutable UUIDs, not mutable handles. Renaming reserves the old handle for ten days. Leaving/removal closes the work account and its app sessions, while its audit history remains. Owners require the removal process above; ordinary member removal cannot bypass it.

Owners/admins see org logs; team admins see their teams' member activity. Filters include member, team, app, kind, `--from`, and `--to`. Export paths must not already exist. Audit exports can contain work-account activity; save them in an appropriate location.

## Retry and report

Give an external mutation a stable `--idempotency-key` and keep the original input when retrying after an uncertain response. Do not generate a new key simply because a request timed out. A different intended action needs a new key. Errors carry a specific reason and corrective hint.

```sh
silicon-organizations --idempotency-key create-example-20261103 orgs create example --name "Example Studio" --handle alex
silicon-organizations report "Describe the failing command and expected behavior" --pr https://github.com/teamofsilicons/silicon-organizations/pull/123
```

Reports go to `saketdev12@gmail.com`, `shubhastro2@gmail.com`, and `bugs@teamofsilicons.com`. Exclude STKs, tokens, app secrets, and private export contents. Organizations has no telemetry or self-updater; Silicon Apps manages updates.
