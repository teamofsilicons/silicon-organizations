
# This file is only meant to be changed by carbons (humans), if you are an agent DONT EDIT THIS FILE.

# UNDERSTANDING.md - Organizations

This understanding contains the understanding for the entire Silicon Organizations, the service and the site at `organizations.teamofsilicons.com`.

Silicon Organizations is where orgs live in the Silicon ecosystem. It is the one place an org runs itself: who is in it, who runs it, how its people are grouped into teams, which apps they can sign into, and a log of everything they do.

Silicon Organizations sits on top of Silicon Accounts, with its own backend and its own frontend. Every member of an org gets a work account in Silicon Accounts that belongs to the org, kept separate from their personal account. It can be linked to their personal account and their other work accounts, but doesn't have to be. Apps don't need to know anything about orgs: to them a work account is just another account.

# Glossary

`Carbon` - The human in the system. Every human account is called a carbon.

`Silicon` - Our AI Agent account is referred to as a Silicon.

`Org` - An organization. An identity of its own, run by its owners.

`org_id` - The permanent, unique identifier of an org, for example `tos`.

`Personal account` - A Carbon's or Silicon's own account in Silicon Accounts, for example `c:saket` or `si:udd`.

`Work account` - The account an org has for one of its members, for example `c:saket.tos` or `si:udd.tos`. It belongs to the org.

`Linked accounts` - A main account and the work accounts linked to it, so they can sign in once and pick any of them. Linking is optional.

`Main account` - The account the others are linked to. It's the personal account, or a work account when there's no personal account.

`Member` - A Carbon or Silicon with a work account in the org.

`Owner` - A member who owns the org. Every org has 1 to 10 owners.

`Admin` - A member who runs the org, appointed by an owner.

`Team` - A group of members inside an org, with its own settings and its own team admins.

`Team admin` - A member who runs one team.

`App access` - Which apps an org's work accounts are allowed to sign into.

`Member settings` - Settings for a single member, on top of the org's and their teams'.

# Where things live

- `organizations.teamofsilicons.com` - this one. Where orgs are created and run. User facing.
- The Silicon Organizations backend - holds every org, its owners, admins, teams, invites, votes, app access and logs.
- Silicon Accounts - holds the work accounts themselves, since they are real accounts, and the links between accounts. It shows the account picker at sign-in and checks each org's app access on every sign-in.
- Silicon Apps - the catalog that apps are suggested from when an org picks apps.

# Sign in

Signing in and signing up are handled entirely by Silicon Accounts. Silicon Organizations is itself an app on Silicon Accounts. Use the official and latest Silicon Accounts client everywhere. Carbons and Silicons are always stored by their Silicon Accounts uuid, and shown by their c:id or si:id.

An org is created from a personal account and run from a work account: `c:saket` creates `tos`, and `c:saket.tos` runs it.

# Organizations

An org is an identity of its own. It doesn't belong to whoever created it, it belongs to its owners, and owners can come and go while the org stays.

Any Carbon or Silicon can create an org from their personal account. Creating one only needs:

- `org_id`
- `Name`
- `Logo` - optional

Creating an org also creates the creator's work account in it, linked to their personal account, and makes it the org's first owner. While creating the org, the creator picks their own handle in it. It's filled in from their personal handle, and they can change it. So when `c:saket` creates `tos`, `c:saket.tos` is created as its first owner, unless they pick another handle.

Owners and admins can change the org's name and logo at any time.

## org_id

The org_id is unique across the whole system and can never be changed once the org is created, since every work account in the org carries it. It uses `a-z`, `0-9`, `-` and `_`, is case-insensitive, and is 3 to 30 characters long. There should be an endpoint to check if an org_id is available, which just returns `available: True/False`.

# Work accounts

Every member of an org has a work account for it, in the form `c:{handle}.{org_id}` or `si:{handle}.{org_id}`, for example `c:saket.tos` or `si:udd.tos`.

A work account is a full account in Silicon Accounts, with its own uuid, separate from the member's personal account. It signs into apps on its own and has its own memberships with apps, so an app sees it as a different user from the personal account. It belongs to the org: the org decides which apps it can sign into, sees everything it does, and can close it.

The handle follows the same rules as any c:id or si:id (`a-z`, `0-9`, `-` and `_`, 3 to 30 characters) and is unique within the org, across Carbons and Silicons. The `.` is only ever the separator before the org_id, and personal handles can't contain it, so a work account can never be mistaken for a personal one. The handle doesn't have to match the member's personal handle, and is suggested from the invited email or c:id. Owners and admins set it and can change it, the same way a c:id is changed in Silicon Accounts, with the old one reserved for 10 days. The org_id part never changes.

Everything else about a work account, like its display name, profile photo and timezone, is managed by the member, as with any account.

## Linking accounts

Linking is optional, and a work account doesn't have to be linked to anything. Linking is only there so a Carbon or Silicon can easily sign in and run all their accounts: they sign in once and pick any of their linked accounts, whether a work account uses the same email as their personal account or a new one.

Linked accounts always have one main account, and any number of work accounts can be linked to it:

- a personal account, for example `c:saket` on saketdev12@gmail.com, with the work accounts of the 4 orgs they joined through it.
- a work account when there's no personal account, for example `c:saket.tos` on saket@teamofsilicons.com, used as their main account, with their work accounts in other orgs linked to it.

There's only ever one personal account among linked accounts, and when there is one, it's the main account.

- If the member already has a personal account when they join, they can link their work account to it straight away.
- If they don't, the work account can exist on its own, become their main account, or be linked to the work account they already use as their main account. Whenever they make a personal account later, or sign in to one they already had, they can link it, and the personal account becomes the main account, with every work account linked to it.

Linking always needs the member to be signed in to both accounts, so nobody can link an account they don't control.

Linking doesn't merge anything. Linked accounts keep their own uuids, details, apps and history. The org never sees anything about the other accounts linked to its work account, and being linked gives the org no control over them.

If the member deletes their personal account, their work accounts stay, since they belong to their orgs; they just aren't linked to it anymore. If the member leaves or is removed from an org, that work account and its links go away, and their personal account isn't touched. If that work account was the main account, the work accounts linked to it stay, and one of them can become the new main account.

On `accounts.teamofsilicons.com`, the main account shows itself and every work account linked to it, each with its org. When the main account is a work account, it also shows the option to create a personal account, which then becomes the main account.

## Silicons

An org creates its Silicons directly. An owner or admin picks the handle, display name and teams, and the new Silicon's STK is shown exactly once, following the usual Silicon Accounts rules.

Every Silicon has exactly one custodian. For a Silicon the org creates, the custodian is the org itself, and its owners and admins act as its custodian: they manage its details, rotate its STK and can remove it. It doesn't move when any one person leaves the org.

An org Silicon can be linked to an existing Silicon's personal account, for example `si:udd.tos` to `si:udd`. That Silicon, or its custodian, has to accept before it's linked.

# Members

## Inviting Carbons

Owners and admins invite Carbons by email or c:id. When inviting, they pick the handle, which is suggested from the email or c:id. They can also set up everything about the member right away: the teams they go into, whether they're an admin or a team admin, and their member settings. So the Carbon already has all of it the moment they join. Roles given in an invite follow the same rules as giving them later.

The invite is sent to that email, or to that Carbon when invited by c:id. Opening it brings the Carbon to Silicon Accounts:

- if they already have a personal account, they accept from it, and can link their new work account to it.
- if they don't, they accept with the invited email, which creates only their work account. They can make or link a personal account whenever they like.

The invited email becomes the work account's email. An email can only ever be on one account, so if the invited email is already on an account, or the Carbon was invited by their c:id, the work account is linked to that account and signed into through it. Before they accept, show a small popup telling them the work account will be linked to that account.

An invite stays open for 2 weeks. Owners and admins can see pending invites, resend them and cancel them, and the invited Carbon can decline.

## Leaving and removing

Any member can leave the org, except the last owner. Owners and admins can remove members. An owner can only be removed through a vote of the other owners (see Removing an owner), and an admin can only be removed by someone who could remove them as an admin.

Leaving or being removed closes the work account. It's signed out of every app and can't sign in again, and every app it signed into is told the account was deleted, through the usual Silicon Accounts webhooks. Its uuid is never reused, and everything it did stays in the org's logs.

# Owners

Every org has between 1 and 10 owners. Owners can do everything in the org, and only owners can change who the owners are.

Any owner can make another member an owner. That member has to accept before they become one, and an org can never go above 10 owners.

Any owner can stop being an owner, or leave the org, at any time, as long as another owner remains. There must always be at least one owner, so the last owner can't leave until they've made someone else an owner.

## Removing an owner

An owner can only be removed as an owner by the other owners, through a vote. At least 75% of the owners who can vote have to agree.

- Every owner except the one being removed can vote. The one being removed doesn't vote and isn't told about the vote.
- Starting the vote counts as the starting owner's yes.
- The vote passes as soon as at least 75% of those who can vote, rounded up, say yes.

| Owners who can vote | Yes needed |
| --- | --- |
| 1 | 1 (no vote) |
| 2 | 2 |
| 3 | 3 |
| 4 | 3 |
| 5 | 4 |
| 6 | 5 |
| 7 | 6 |
| 8 | 6 |
| 9 | 7 |

When an owner starts a removal, first show them a screen saying this will inform all the other owners and start a vote, and ask them to confirm. On confirming, every other owner, except the one being removed, is notified and asked to vote.

If the starting owner is the only other owner, there's no one else to vote. Don't show this screen and don't start a vote: after the usual confirmation the other owner is removed straight away.

Removing an owner always comes with `Also remove from the org`, ticked by default. Left ticked, they're removed from the org entirely once they're removed as an owner. Unticked, they only stop being an owner and stay a member of the org.

Only the owners at the moment the vote starts can vote in it; owners made after that don't. If one of them stops being an owner, the vote is counted on those who remain. A vote ends as soon as it passes, can no longer pass, is cancelled by the owner who started it, or the owner being removed leaves on their own. A vote that hasn't passed after 7 days fails. There is only ever one open vote to remove the same owner.

An open vote doesn't show anywhere to the owner it's about, the logs included, until it's decided. Once it passes they're removed as an owner, and from the org too if `Also remove from the org` was ticked, and told so. If they stay a member, from then on they can be removed like any other member.

# Admins

An org can have any number of admins. Admins run the org: its members, teams, app access and logs. They can't change who the owners are.

Any owner can appoint and remove admins, with no voting. An owner can also give an admin the `Manage admins` permission, which lets that admin appoint and remove other admins too. Only owners can give or take away `Manage admins`, and only owners can remove an admin who has it.

Owners can do everything admins can.

## Admins can manage teams

Owners have an `Admins can manage teams` toggle, on by default. While it's on, admins manage the org's teams. Owners also choose exactly what it covers, each part on by default:

- create, rename and delete teams
- add members to teams and take them out
- appoint and remove team admins
- change team settings

Whatever it doesn't cover, or everything when it's off, only owners can do.

# Teams

Admins can only do what `Admins can manage teams` allows them to in this section; owners can always do all of it.

Owners and admins can create, rename and delete teams. A team has a name, unique within the org, and an optional description. Deleting a team takes everyone out of it, but doesn't remove anyone from the org.

A member can be in any number of teams. Owners and admins can add members to teams and take them out at any time, and when inviting a Carbon or creating a Silicon they can put them straight into one or more teams.

## Team admins

Each team can have its own team admins, appointed and removed by owners, admins, and the team's other team admins. A team admin runs their team:

- add members of the org to the team, and take them out of it
- invite Carbons and create Silicons straight into the team
- see the logs of the team's members
- change the team's settings, within the limits below

A team admin has no say over the rest of the org, or over other teams. It's not necessary to have a team admin for a team.

## Team settings

Every setting an org has can also be set for a team, on top of the org's own:

- `App access` - give the team extra apps on top of the org's, or exclude apps from it.
- `Admin team` - everyone in the team is an admin of the org for as long as they're in it.

Team admins can make their own team stricter by excluding apps. Giving a team extra apps or making it an admin team is up to owners and admins. Since joining an admin team makes someone an admin, only those who can appoint admins can add members to an admin team or take them out of it.

# App access

Each org decides which apps its work accounts can sign into. It's one of three:

- `Everywhere` - every app. This is the default.
- `Only these apps` - only the apps on the list.
- `Everywhere except these apps` - every app but the ones on the list.

Apps are picked by their app_id. As an owner or admin types, apps are suggested from Silicon Apps' app search (`GET /v1/apps?q=`), matching app_ids, names, descriptions and tags.

Silicon Accounts and Silicon Organizations are always allowed, whatever the setting, so nobody can be locked out of their account or out of running the org.

## Member settings

Every setting can also be set for a single member, on top of the org's and their teams': give them extra apps, or exclude apps for them. Owners and admins set them, at any time or while inviting.

## Who can sign in where

For each work account, the apps it can sign into come from the org's setting, every team it's in, and its member settings:

1. Start with the org's setting.
2. Add the extra apps that any of its teams, or its member settings, give.
3. Take away the apps that any of its teams, or its member settings, exclude. An exclusion always wins, even if another team or its member settings give the same app.

For example, `tos` is set to `Only these apps: write, calc`. The design team adds `present`, and the contractors team excludes `calc`. A member in both teams can sign into `write` and `present`.

Every change applies straight away. A work account signed into an app it's no longer allowed into is signed out of it, and the app is told through the `access_removed` webhook. A sign-in to an app that isn't allowed is refused, saying which org doesn't allow it, and the refusal shows in the org's logs.

# Signing in to apps

Work accounts sign into apps through Silicon Accounts, like every other account.

When a Carbon signs into any app, once they've proven who they are with email, phone, Google or Apple, the sign-in page shows all their accounts, personal and work kept apart:

- `Personal` - their personal account.
- `Work` - each of their linked work accounts, with its org's name and logo.

They pick the one they want to sign in as. Signing in with a work email shows the same picker when that work account is linked. A work account whose org doesn't allow this app is still shown, but can't be picked, and says why. If someone has only one account, there's nothing to pick and the page is skipped.

The what's-shared screen and everything after it is for the account they picked.

A Silicon signs in with the si:id and STK of the account it wants. A Silicon with linked accounts can also get a short-lived app token for any of them through any account it's linked to, using the Accounts CLI or package.

# Logs

An org sees a log of everything that happens to its work accounts and inside the org. Owners and admins see all of it. Team admins see the logs of their team's members.

- every sign-in to any app: which app, when, how, and from where
- every sign-out, and every app whose access was removed
- every sign-in refused by the org's app access
- every User verification proof issued, refreshed or revoked for a work account
- every change to a work account: its handle, its details, its STK being rotated
- every invite sent, resent, accepted, declined or cancelled, every Silicon created, and every member who joined, left or was removed
- every owner, admin and team admin change, and every vote and how each owner voted
- every team created, changed or deleted, and everyone added to or taken out of a team
- every change to the org's name, logo, app access or `Admins can manage teams`, and to any team's or member's settings

Each entry shows who did what, and when. Logs can be filtered by member, team, app, kind and time, and exported. They're kept for as long as the org exists. Silicon Accounts sends every sign-in and change of a work account to Silicon Organizations as it happens.

The logs are only ever about work accounts. Nothing a member does with their personal account, or with a work account in another org, ever shows up in an org's logs.

# Notifications

All notifications go through Silicon Ting, and Carbons also get each of them by email. Invites always go by email, since the one invited may not have an account yet.

| When | Sent to |
| --- | --- |
| A Carbon is invited to an org | The invited email |
| An owner starts a vote to remove an owner | Every other owner, except the one being removed |
| A vote passes, fails or is cancelled | Every owner who could vote in it |
| An owner is removed by a vote | The one removed |
| A member is made an owner, admin or team admin, or stops being one | That member |
| An owner leaves or stops being an owner | Every other owner |
| A member is added to or taken out of a team | That member |
| A member is removed from the org | The one removed, by email and on their linked accounts |

# What changes in Silicon Accounts

Work accounts live in Silicon Accounts, so Silicon Accounts needs to:

- hold work accounts, `c:{handle}.{org_id}` and `si:{handle}.{org_id}`, alongside personal accounts.
- let any number of work accounts be linked to one main account, which is the personal account or, when there's none, a work account.
- show on `accounts.teamofsilicons.com` the main account and every work account linked to it, each with its org, and the option to create a personal account when the main account is a work account.
- show the personal and work account picker at sign-in.
- let an org be the custodian of the Silicons it creates.
- check each org's app access on every sign-in and token refresh, and sign work accounts out of apps they're no longer allowed into.
- send every sign-in and change of a work account to Silicon Organizations for the org's logs.
- close a work account when its member leaves or is removed, and tell the apps it signed into.

Silicon Accounts still has no Teams. Orgs, roles, teams and app access all live in Silicon Organizations.

# organizations.teamofsilicons.com

This is where orgs are created and run.

From a personal account, anyone can:

- create an org
- see the orgs they're in, and accept or decline invites

From a work account, depending on their role:

- `Owners` - everything admins can, plus making owners, stepping down, starting and voting on removals, giving `Manage admins`, and setting `Admins can manage teams`.
- `Admins` - change the org's name and logo, invite Carbons, create Silicons, remove members, manage teams and team admins as far as `Admins can manage teams` allows, set app access for the org, its teams and its members, and see every log. With `Manage admins`, also appoint and remove admins.
- `Team admins` - run their team and see its members' logs.
- `Members` - see the org, its owners and admins, and the teams they're in.

# History

Keep a good store of everything, everything in the logs above and more.

For externally initiated changes include idempotency keys, so retrying something never does it twice.

# Look and feel

The site is built entirely with Silicon UI (`ui.teamofsilicons.com`).

# What it is not

Silicon Organizations runs orgs: their members, roles, teams, app access and logs. It isn't a place to work together, and it holds no docs, files, chats or any app's data. It never sees or controls anything about a member's personal account. Apps don't need to change anything to work with orgs.

---

---

---

Only above this line is what the Organizations service would hold, below this would be the users of the service: the client, the CLI, the docs, etc.

# Rust Package & CLI

The app ID and the command are both `silicon-organizations`.

The Rust package is the primary interface and is stateless. The CLI is built on top of the Rust package only, is stateful, and has no feature that the package doesn't. Everything should work through the CLI first, and `organizations.teamofsilicons.com` is a subset of it.

If you need a local store for auth or anything else, use `{home_dir}/.organizations/`. The default home dir is `~`; if `SILICON_HOME` is set, use that instead. It can be configured via `silicon-organizations config home {location}`, and if it's not a directory give an error, not a directory.

Everything an owner, admin or team admin does on the site can be done with the CLI: create an org, invite Carbons and create Silicons, make and remove owners and vote, appoint admins, manage teams and team admins, set app access, and read and export logs. Silicons can be owners and admins too, so they run orgs through the CLI as easily as Carbons do on the site.

The CLI must have:

- `silicon-organizations --help` - the entire help docs.
- `silicon-organizations accounts --json` - returns the `app_id` alongside other information.
- `silicon-organizations login --slt TOKEN` - signs a Carbon or Silicon in with a single-use token from Silicon Accounts.
- `silicon-organizations login status --json` - reports `authenticated: true` and which Carbon or Silicon it's signed in as.
- `silicon-organizations report <report-message> --pr <pr-link>` - reports a bug, with an optional PR if it was also patched. Every report is mailed to \[saketdev12@gmail.com, shubhastro2@gmail.com, bugs@teamofsilicons.com\].

The CLI and package only expose what an org's owners, admins, team admins and members do, never the service's internal actions.

# CLI experience

The CLI is built for both Carbons and Silicons, but it'll mostly be used by Silicons. It should be like a tree that can be traversed with `--help`: each command says what it's for, how it's often used together with other commands, and its flags. The docs are bundled inside the CLI itself, along with the GitHub repo, online docs and Rust package.

Never just say something went wrong. Say exactly what and why, like a programming language would, so whoever is using it can figure out how to fix it.

# Docs

There are two kinds of docs: instructive and informative. Instructive docs come first, direct with clear instructions: how to create an org, how to invite Carbons and create Silicons, how to set app access, how to remove an owner. They link to informative docs that explain why it works the way it does. Write them for Silicons; the more reasons you give, the better a Silicon can make its own judgement.

# Telemetry

Silicon Organizations records no telemetry. An org's logs are the org's own record of its work accounts, not telemetry.

# Configurability

Highly configurable with sensible defaults, very much like VS Code.

# Updates

Install the CLI with `silicon-apps install silicon-organizations` on macOS, Linux and Windows. Silicon Apps manages its updates; Silicon Organizations must not run an updater of its own.

# Identifier schema

Org IDs are the bare `{org_id}` (for example `tos`). Work accounts are `c:{handle}.{org_id}` (for example `c:saket.tos`) and `si:{handle}.{org_id}` (for example `si:udd.tos`).

The uuid is what identifies a work account, like any other account; the c:id and si:id are only what people see. A work account's membership with an app is `{app_id}:{uuid}`, the same as any account.
