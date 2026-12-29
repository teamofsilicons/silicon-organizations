//! Offline, command-local guidance shared by short and long help output.
use clap::Command;

pub fn command(cmd: Command) -> Command {
    enrich(cmd, "")
}
fn enrich(cmd: Command, path: &str) -> Command {
    let example = match path {
        "" | "accounts" => "accounts --json",
        "login" => "login --slt - < private-slt-file",
        "login status" => "login status --json",
        "logout" => "logout",
        "whoami" => "whoami --json",
        "listen" => "listen acme --json",
        "config" | "config show" => "config show",
        "config home" => "config home /absolute/existing/home",
        "config organizations-backend-url" => {
            "config organizations-backend-url https://backend.organizations.example.com"
        }
        "config accounts-backend-url" => {
            "config accounts-backend-url https://backend.accounts.example.com"
        }
        "orgs" | "orgs list" => "orgs list --json",
        "orgs available" => "orgs available acme",
        "orgs show" => "orgs show acme",
        "orgs create" => "orgs create acme --name 'Acme' --handle founder --logo-file ./logo.png",
        "orgs update" => "orgs update acme --name 'Acme Labs' --logo-file ./logo.png",
        "orgs team-permissions" => "orgs team-permissions acme --enabled --members --settings",
        "invites" | "invites list" => "invites list acme",
        "invites show" => "invites show INVITE_UUID",
        "invites create" => {
            "invites create acme person@example.com --handle colleague --teams TEAM_UUID"
        }
        "invites resend" => "invites resend acme INVITE_UUID",
        "invites cancel" => "invites cancel acme INVITE_UUID",
        "invites accept" => "invites accept INVITE_UUID",
        "invites decline" => "invites decline INVITE_UUID",
        "members" | "members list" => "members list acme",
        "members rename" => "members rename acme MEMBER_UUID new-handle",
        "members remove" => "members remove acme MEMBER_UUID",
        "members leave" => "members leave acme",
        "members settings" => "members settings acme MEMBER_UUID --excluded-apps calc",
        "silicons" | "silicons create" => "silicons create acme worker --name 'Acme Worker'",
        "silicons rotate" => "silicons rotate acme MEMBER_UUID",
        "silicons update" => {
            "silicons update acme MEMBER_UUID --name 'Build Worker' --timezone Asia/Kolkata"
        }
        "silicons link" => "silicons link acme MEMBER_UUID si:personal-worker",
        "owners" | "owners list" => "owners list acme",
        "owners offer" => "owners offer acme MEMBER_UUID",
        "owners accept" => "owners accept acme OFFER_UUID",
        "owners decline" => "owners decline acme OFFER_UUID",
        "owners step-down" => "owners step-down acme",
        "votes" | "votes list" => "votes list acme",
        "votes start" => "votes start acme OWNER_UUID --keep-member",
        "votes cast" => "votes cast acme VOTE_UUID --yes true",
        "votes cancel" => "votes cancel acme VOTE_UUID",
        "admins" | "admins set" => "admins set acme MEMBER_UUID --admin true --manage-admins false",
        "teams" | "teams list" => "teams list acme",
        "teams create" => "teams create acme Engineering --description 'Product development'",
        "teams update" => "teams update acme TEAM_UUID --name 'Platform'",
        "teams delete" => "teams delete acme TEAM_UUID",
        "teams add" => "teams add acme TEAM_UUID MEMBER_UUID",
        "teams remove" => "teams remove acme TEAM_UUID MEMBER_UUID",
        "teams admin" => "teams admin acme TEAM_UUID MEMBER_UUID --admin true",
        "access" | "access org" => "access org acme --mode only --apps write,calc",
        "access team" => "access team acme TEAM_UUID --excluded-apps calc",
        "access member" => "access member acme MEMBER_UUID --extra-apps write --excluded-apps calc",
        "apps" => "apps spreadsheet",
        "logs" => {
            "logs acme --member MEMBER_UUID --from 2026-11-01T00:00:00Z --format csv --output audit.csv"
        }
        "report" => {
            "report 'Describe the issue and reproduction steps' --pr https://github.com/teamofsilicons/silicon-organizations/pull/123"
        }
        "docs" => "docs guide",
        "action" => "action acme team_create --data '{\"name\":\"Engineering\"}'",
        _ => "docs guide",
    };
    let context = match path.split(' ').next().unwrap_or("") {
        "login" | "accounts" | "logout" | "whoami" => {
            "Get an Organizations-specific single-use token from Silicon Accounts. Use stdin for secrets. Sessions and refresh recovery are private to --home and bound to the two backend addresses that issued them. Select a personal account to create an org, or the relevant work account to manage one."
        }
        "config" => {
            "The home must already exist. Each home has its own private Organizations session and recovery journal. Changing the service URL requires a fresh sign-in; tokens are never forwarded to a different server."
        }
        "orgs" => {
            "Create from a personal Carbon or Silicon. Organization management uses your linked work account. Owners and admins change org details and app policy; only owners set the switches of what admins may do with teams. List/show reflects your current role. Use --logo-file for a still PNG, JPEG or WebP up to 2 MB, or --logo for an HTTPS URL; choose one. Images must be at most 4 million pixels and 4096 pixels per side. Uploads and the parent change have separate stable recovery keys: retry the same command with the unchanged file after a connection failure. Unattached uploads expire after 24 hours."
        }
        "invites" => {
            "Targets are a verified email address or c:handle. Org admins can invite; team admins can invite only into their teams. Admin roles need Manage admins. Invite acceptance must use the intended recipient identity; an already-owned email is linked to that identity. Unowned email onboarding creates only the work account. Invites expire after two weeks."
        }
        "members" => {
            "Use stable work-account UUIDs from members list. Owners/admins and team admins have different scopes; removing an admin needs Manage admins. Remove closes the work account and revokes app access. Owners must use owner governance to leave or be removed; the last owner cannot leave."
        }
        "silicons" => {
            "Create an organization-custodied Silicon, then store the returned STK privately. Org admins manage its profile, handle and credentials; team admins can create only within their teams. Linking requests independent approval by the target Silicon or its custodian in Accounts. An empty --pfp-url resets the photo."
        }
        "owners" => {
            "An organization has one to ten owners. Offers require explicit acceptance by the member. Step-down leaves your work account as a regular member; the last owner cannot step down. Use votes for another owner's removal."
        }
        "votes" => {
            "Only eligible owners vote. The target cannot inspect an open vote. The starter votes yes; passage requires ceil(75% of the other eligible owners), and votes end after seven days. With two owners the other owner can remove immediately. --keep-member preserves the work account. Only the starter can cancel."
        }
        "admins" => {
            "Owners and admins with Manage admins appoint/remove org admins. Only owners grant Manage admins. Admin-team membership also confers admin authority; remove that membership before removing effective admin access. Owners use the ownership controls."
        }
        "teams" => {
            "Org admins and the relevant team admins act within the configured permissions. An admin team grants org-admin authority; membership requires Manage admins. Ordinary team admins cannot grant themselves broader org authority. Team UUIDs come from teams list."
        }
        "access" => {
            "Org access modes are everywhere, only and except. Owners and admins set the org baseline. Team/member extras add apps; exclusions from every applicable level override all grants. Accounts and Organizations always remain accessible. Team admins can only tighten their teams' restrictions. Policy changes revoke forbidden app access."
        }
        "logs" => {
            "Org admins see org logs; team admins see events scoped to their teams' members. Ordinary members cannot read logs. Filters combine. --output exports all matching pages and refuses to overwrite an existing file. Open removal votes remain hidden from their target."
        }
        "apps" => {
            "Search app ID, name, description or tags before using an app ID in access settings. Public discovery does not grant app access."
        }
        "report" => {
            "Reports are queued durably to the maintainers named by the product contract. Include reproducible steps and an optional pull-request link; omit private tokens and unrelated personal information."
        }
        "docs" => {
            "Documentation is bundled inside this CLI and the Rust package and works offline. Topics: index, guide, model, api, integrations. The integrations guide explains how apps reuse their Accounts sessions for organization membership and management."
        }
        "action" => {
            "Call any documented public org action. The server enforces the same role rules as dedicated commands. The fields of each action are at https://organizations.teamofsilicons.com/docs/interfaces. Internal Accounts service bridges are intentionally unavailable."
        }
        _ => {
            "Run branch --help for command-specific examples. Use docs guide for workflows and docs api for the API. UUID placeholders come from the matching list/show command."
        }
    };
    let help = format!(
        "{context}\n\nExample:\n  silicon-organizations {example}\n\nMutations save a recovery key before sending. Repeat a failed command unchanged to resume, or supply --idempotency-key explicitly. Use --json for machine-readable results and docs guide for complete instructions."
    );
    cmd.after_help(help).mut_subcommands(|child| {
        let next = if path.is_empty() {
            child.get_name().to_owned()
        } else {
            format!("{path} {}", child.get_name())
        };
        enrich(child, &next)
    })
}
