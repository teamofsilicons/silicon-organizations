//! Organizations' domain model and authority rules. Identity and credentials live in Accounts.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
pub use silicon_publishing_policy::{
    Context as PublishingContext, OrganizationContext, Permission, PublishingPolicy, ResourceKind,
    ResourcePolicy, Subject,
};
use std::collections::{BTreeMap, BTreeSet};
pub const APP_ID: &str = "silicon-organizations";
pub const ACCOUNTS_APP_ID: &str = "silicon-accounts";
pub type Result<T> = std::result::Result<T, DomainError>;
#[derive(Debug, Clone, Serialize, Deserialize, thiserror::Error)]
#[error("{message} {hint}")]
pub struct DomainError {
    pub code: String,
    pub message: String,
    pub hint: String,
    pub status: u16,
}
impl DomainError {
    pub fn new(
        status: u16,
        code: &str,
        message: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        Self {
            status,
            code: code.into(),
            message: message.into(),
            hint: hint.into(),
        }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(
            400,
            "invalid_request",
            message,
            "Check the documented fields and try again.",
        )
    }
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(
            403,
            "permission_denied",
            message,
            "Sign in with a work account that has the required role.",
        )
    }
    pub fn missing(message: impl Into<String>) -> Self {
        Self::new(
            404,
            "not_found",
            message,
            "Refresh the organization and check the identifier.",
        )
    }
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(
            409,
            "conflict",
            message,
            "Refresh and retry with the current state.",
        )
    }
}
pub fn handle(value: &str) -> Result<String> {
    let s = value.trim().to_ascii_lowercase();
    if !(3..=30).contains(&s.len())
        || !s
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Err(DomainError::invalid(
            "Handles and org IDs need 3–30 letters a–z, digits, hyphens or underscores.",
        ));
    }
    Ok(s)
}
/// A safe, case-sensitive app identifier for integration routes. Accounts
/// verifies registration and binds the identifier to the live bearer session.
pub fn integration_app_id(value: &str) -> Result<&str> {
    if value.is_empty()
        || value.len() > 80
        || !value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Err(DomainError::invalid(
            "Use the app's exact Accounts app ID: lowercase letters, digits, hyphens or underscores, up to 80 characters.",
        ));
    }
    Ok(value)
}
pub fn name(value: &str) -> Result<String> {
    let s = value.trim();
    if s.is_empty() || s.chars().count() > 100 || s.chars().any(char::is_control) {
        return Err(DomainError::invalid(
            "A name must contain 1–100 characters without control characters.",
        ));
    }
    Ok(s.into())
}
pub fn logo_url(value: Option<&str>) -> Result<Option<String>> {
    let Some(value) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let url = url::Url::parse(value)
        .map_err(|_| DomainError::invalid("The logo must be an absolute HTTPS image URL."))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.as_str().len() > 2048
    {
        return Err(DomainError::invalid(
            "The logo must use HTTPS, contain no credentials, and be at most 2,048 characters.",
        ));
    }
    Ok(Some(url.into()))
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Account {
    pub uuid: String,
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub pfp_url: String,
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub org_id: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Everywhere,
    Only,
    Except,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Access {
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub apps: BTreeSet<String>,
    #[serde(default)]
    pub extra_apps: BTreeSet<String>,
    #[serde(default)]
    pub excluded_apps: BTreeSet<String>,
}
impl Access {
    pub fn validate(&self) -> Result<()> {
        // Every policy change is copied to each member's Accounts policy.
        if [&self.apps, &self.extra_apps, &self.excluded_apps]
            .iter()
            .any(|list| list.len() > 1000)
        {
            return Err(DomainError::invalid(
                "An app list can hold at most 1,000 app IDs.",
            ));
        }
        for a in self
            .apps
            .iter()
            .chain(&self.extra_apps)
            .chain(&self.excluded_apps)
        {
            if a.is_empty()
                || a.len() > 80
                || !a
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
            {
                return Err(DomainError::invalid(format!("“{a}” is not an app ID.")));
            }
        }
        Ok(())
    }
    pub fn allows(&self, app: &str) -> bool {
        if matches!(app, APP_ID | ACCOUNTS_APP_ID) {
            return true;
        }
        let base = match self.mode {
            Mode::Everywhere => true,
            Mode::Only => self.apps.contains(app),
            Mode::Except => !self.apps.contains(app),
        };
        (base || self.extra_apps.contains(app)) && !self.excluded_apps.contains(app)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamPermissions {
    pub enabled: bool,
    pub structure: bool,
    pub members: bool,
    pub admins: bool,
    pub settings: bool,
}
impl Default for TeamPermissions {
    fn default() -> Self {
        Self {
            enabled: true,
            structure: true,
            members: true,
            admins: true,
            settings: true,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Member {
    #[serde(flatten)]
    pub account: Account,
    #[serde(default)]
    pub owner: bool,
    #[serde(default)]
    pub admin: bool,
    #[serde(default)]
    pub manage_admins: bool,
    #[serde(default)]
    pub settings: Access,
    pub joined_at: i64,
    #[serde(default)]
    pub removed_at: Option<i64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Team {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub members: BTreeSet<String>,
    #[serde(default)]
    pub admins: BTreeSet<String>,
    #[serde(default)]
    pub admin_team: bool,
    #[serde(default)]
    pub settings: Access,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Invite {
    pub id: String,
    pub target: String,
    #[serde(default)]
    pub target_uuid: Option<String>,
    pub handle: String,
    #[serde(default)]
    pub teams: BTreeSet<String>,
    #[serde(default)]
    pub team_admins: BTreeSet<String>,
    #[serde(default)]
    pub admin: bool,
    #[serde(default)]
    pub manage_admins: bool,
    #[serde(default)]
    pub settings: Access,
    pub invited_by: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub status: String,
    #[serde(default)]
    pub acceptance_url: Option<String>,
    #[serde(default)]
    pub accepted_by: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OwnerOffer {
    pub id: String,
    pub member: String,
    pub offered_by: String,
    pub created_at: i64,
    pub status: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vote {
    pub id: String,
    pub target: String,
    pub started_by: String,
    pub also_remove: bool,
    pub electorate: BTreeSet<String>,
    pub ballots: BTreeMap<String, bool>,
    pub created_at: i64,
    pub expires_at: i64,
    pub status: String,
    #[serde(default)]
    pub decided_at: Option<i64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Organization {
    pub org_id: String,
    pub name: String,
    #[serde(default)]
    pub logo_url: Option<String>,
    pub created_at: i64,
    pub version: i64,
    #[serde(default)]
    pub settings: Access,
    #[serde(default)]
    pub publishing_policy: PublishingPolicy,
    #[serde(default)]
    pub admin_team_permissions: TeamPermissions,
    #[serde(default)]
    pub members: BTreeMap<String, Member>,
    #[serde(default)]
    pub teams: BTreeMap<String, Team>,
    #[serde(default)]
    pub invites: BTreeMap<String, Invite>,
    #[serde(default)]
    pub owner_offers: BTreeMap<String, OwnerOffer>,
    #[serde(default)]
    pub votes: BTreeMap<String, Vote>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Capabilities {
    pub owner: bool,
    pub admin: bool,
    pub manage_admins: bool,
    pub team_admins: BTreeSet<String>,
    pub team_structure: bool,
    pub team_members: bool,
    pub team_admins_manage: bool,
    pub team_settings: bool,
}
impl Organization {
    pub fn new(org_id: String, name: String, logo_url: Option<String>, now: i64) -> Self {
        Self {
            org_id,
            name,
            logo_url,
            created_at: now,
            version: 0,
            settings: Access::default(),
            publishing_policy: PublishingPolicy::default(),
            admin_team_permissions: TeamPermissions::default(),
            members: BTreeMap::new(),
            teams: BTreeMap::new(),
            invites: BTreeMap::new(),
            owner_offers: BTreeMap::new(),
            votes: BTreeMap::new(),
        }
    }
    pub fn member(&self, uuid: &str) -> Result<&Member> {
        self.members
            .get(uuid)
            .filter(|m| m.removed_at.is_none())
            .ok_or_else(|| {
                DomainError::forbidden(
                    "This work account is not a current member of this organization.",
                )
            })
    }
    pub fn publishing_context(&self, actor: &str) -> Result<OrganizationContext> {
        self.member(actor)?;
        let admin = self.capabilities(actor).admin;
        let teams = self
            .teams
            .values()
            .filter(|t| t.members.contains(actor))
            .map(|t| t.id.clone())
            .collect();
        let access = self.effective_access(actor)?;
        let permissions = ResourceKind::ALL
            .into_iter()
            .filter(|kind| access.allows(kind.app_id()))
            .map(|kind| {
                (
                    kind,
                    if admin {
                        Permission::ALL.into_iter().collect()
                    } else {
                        self.publishing_policy.permissions(actor, &teams, kind)
                    },
                )
            })
            .collect();
        Ok(OrganizationContext {
            org_id: self.org_id.clone(),
            name: self.name.clone(),
            logo_url: self.logo_url.clone(),
            admin,
            teams,
            permissions,
        })
    }
    pub fn validate_publishing_subject(&self, subject: &Subject) -> Result<()> {
        match subject {
            Subject::Account(uuid) => {
                self.member(uuid)?;
            }
            Subject::Team(id) if self.teams.contains_key(id) => {}
            Subject::Team(_) => {
                return Err(DomainError::invalid(
                    "Choose a current team in this organization.",
                ));
            }
        }
        Ok(())
    }
    pub fn capabilities(&self, uuid: &str) -> Capabilities {
        let Ok(m) = self.member(uuid) else {
            return Capabilities::default();
        };
        let owner = m.owner;
        let admin = owner
            || m.admin
            || self
                .teams
                .values()
                .any(|t| t.admin_team && t.members.contains(uuid));
        let manage_admins = owner || (admin && m.manage_admins);
        let p = &self.admin_team_permissions;
        Capabilities {
            owner,
            admin,
            manage_admins,
            team_admins: self
                .teams
                .values()
                .filter(|t| t.admins.contains(uuid) && t.members.contains(uuid))
                .map(|t| t.id.clone())
                .collect(),
            team_structure: owner || (admin && p.enabled && p.structure),
            team_members: owner || (admin && p.enabled && p.members),
            team_admins_manage: owner || (admin && p.enabled && p.admins),
            team_settings: owner || (admin && p.enabled && p.settings),
        }
    }
    pub fn owners(&self) -> BTreeSet<String> {
        self.members
            .iter()
            .filter(|(_, m)| m.owner && m.removed_at.is_none())
            .map(|(id, _)| id.clone())
            .collect()
    }
    pub fn effective_access(&self, uuid: &str) -> Result<Access> {
        let m = self.member(uuid)?;
        let mut a = self.settings.clone();
        a.extra_apps.extend(m.settings.extra_apps.clone());
        a.excluded_apps.extend(m.settings.excluded_apps.clone());
        for t in self.teams.values().filter(|t| t.members.contains(uuid)) {
            a.extra_apps.extend(t.settings.extra_apps.clone());
            a.excluded_apps.extend(t.settings.excluded_apps.clone());
        }
        Ok(a)
    }
    pub fn can_manage_admin(&self, actor: &str, target: &str) -> bool {
        let a = self.capabilities(actor);
        let t = self.capabilities(target);
        a.owner
            || (a.manage_admins
                && !t.owner
                && !self.members.get(target).is_some_and(|m| m.manage_admins))
    }
    /// Holding a Silicon's credential is holding its roles, so issuing one needs
    /// the same authority as removing that member.
    pub fn can_control_account(&self, actor: &str, target: &str) -> bool {
        self.capabilities(actor).admin
            && (actor == target
                || !self.capabilities(target).admin
                || self.can_manage_admin(actor, target))
    }
    pub fn can_team(&self, actor: &str, team: &Team, part: &str) -> bool {
        let c = self.capabilities(actor);
        match part {
            "members" => c.team_members || c.team_admins.contains(&team.id),
            "admins" => c.team_admins_manage || c.team_admins.contains(&team.id),
            "settings" => c.team_settings || c.team_admins.contains(&team.id),
            _ => c.team_structure,
        }
    }
    pub fn remove_member(&mut self, uuid: &str, now: i64) -> Result<()> {
        let m = self.member(uuid)?;
        if m.owner && self.owners().len() == 1 {
            return Err(DomainError::conflict(
                "The last owner cannot leave or be removed.",
            ));
        }
        let m = self.members.get_mut(uuid).unwrap();
        m.removed_at = Some(now);
        m.owner = false;
        m.admin = false;
        m.manage_admins = false;
        for t in self.teams.values_mut() {
            t.members.remove(uuid);
            t.admins.remove(uuid);
        }
        for offer in self
            .owner_offers
            .values_mut()
            .filter(|o| o.member == uuid && o.status == "pending")
        {
            offer.status = "cancelled".into();
        }
        Ok(())
    }
    /// The votes about this member that have ended. Their entries in the log are open to the member.
    pub fn ended_votes(&self, actor: &str) -> Vec<String> {
        self.votes
            .values()
            .filter(|v| v.target == actor && v.status != "open")
            .map(|v| v.id.clone())
            .collect()
    }
    pub fn visible(&self, actor: &str) -> Result<Value> {
        self.member(actor)?;
        let caps = self.capabilities(actor);
        let mut org = self.clone();
        org.votes
            .retain(|_, v| v.target != actor || v.status != "open");
        if !caps.owner {
            org.owner_offers.retain(|_, o| o.member == actor);
            org.votes
                .retain(|_, v| v.electorate.contains(actor) || v.target == actor);
        }
        if !caps.admin {
            org.invites.retain(|_, i| i.invited_by == actor);
            org.teams.retain(|_, t| t.members.contains(actor));
            org.members.retain(|id, m| {
                id == actor
                    || m.owner
                    || self.capabilities(id).admin
                    || org.teams.values().any(|t| t.members.contains(id))
            });
            for m in org.members.values_mut() {
                if m.account.uuid != actor {
                    m.settings = Access::default();
                    m.account.email = None;
                }
            }
        }
        for m in org.members.values_mut() {
            m.account.email = None;
        }
        Ok(
            json!({"org":{"org_id":org.org_id,"name":org.name,"logo_url":org.logo_url,"created_at":org.created_at,"version":org.version,"settings":org.settings,"admin_team_permissions":org.admin_team_permissions},"members":org.members.values().map(|m|{let mut value=serde_json::to_value(m).expect("Member serialization is infallible");value["effective_admin"]=self.capabilities(&m.account.uuid).admin.into();value}).collect::<Vec<_>>(),"teams":org.teams.values().collect::<Vec<_>>(),"invites":org.invites.values().collect::<Vec<_>>(),"owner_offers":org.owner_offers.values().collect::<Vec<_>>(),"votes":org.votes.values().collect::<Vec<_>>(),"capabilities":caps}),
        )
    }
}
pub fn threshold(count: usize) -> usize {
    (count * 3).div_ceil(4)
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub kind: String,
    pub actor: String,
    #[serde(default)]
    pub member: Option<String>,
    #[serde(default)]
    pub team: Option<String>,
    #[serde(default)]
    pub app: Option<String>,
    pub data: Value,
    #[serde(default)]
    pub hidden_from: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notification {
    pub kind: String,
    pub recipient: String,
    pub data: Value,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Outcome {
    pub events: Vec<Event>,
    pub notifications: Vec<Notification>,
    pub closed_accounts: Vec<String>,
    pub policies_changed: bool,
    pub response: Value,
}
impl Outcome {
    pub fn event(
        &mut self,
        kind: &str,
        actor: &str,
        member: Option<&str>,
        team: Option<&str>,
        data: Value,
    ) {
        self.events.push(Event {
            kind: kind.into(),
            actor: actor.into(),
            member: member.map(str::to_owned),
            team: team.map(str::to_owned),
            app: None,
            data,
            hidden_from: None,
        });
    }
    pub fn notify(&mut self, kind: &str, to: &str, data: Value) {
        self.notifications.push(Notification {
            kind: kind.into(),
            recipient: to.into(),
            data,
        });
    }
}
mod actions;
pub mod endpoints;
pub use actions::{
    app_settings, apply_action, ensure_handle_free, id_list, optional_switch, optional_text,
    reconcile_votes, validate_new_member,
};
