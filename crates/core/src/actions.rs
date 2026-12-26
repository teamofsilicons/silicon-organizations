use super::*;
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DomainError::invalid(format!("“{k}” is required.")))
}
fn require(ok: bool, message: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(DomainError::forbidden(message))
    }
}
/// `null` counts as left out. A value of another type is refused, never ignored.
pub fn optional_text<'a>(v: &'a Value, k: &str) -> Result<Option<&'a str>> {
    match &v[k] {
        Value::Null => Ok(None),
        Value::String(text) => Ok(Some(text)),
        _ => Err(DomainError::invalid(format!("“{k}” must be text."))),
    }
}
/// `null` counts as left out. A value of another type is refused, never ignored.
pub fn optional_switch(v: &Value, k: &str) -> Result<Option<bool>> {
    match v[k] {
        Value::Null => Ok(None),
        Value::Bool(on) => Ok(Some(on)),
        _ => Err(DomainError::invalid(format!(
            "“{k}” must be true or false."
        ))),
    }
}
pub fn id_list(v: &Value, k: &str) -> Result<BTreeSet<String>> {
    v.get(k)
        .map(|v| {
            serde_json::from_value(v.clone())
                .map_err(|_| DomainError::invalid(format!("“{k}” must be a list of identifiers.")))
        })
        .unwrap_or(Ok(BTreeSet::new()))
}
/// The “settings” of an organization, a team or a member.
pub fn app_settings(v: &Value) -> Result<Access> {
    // A list would pass as settings with every field left out.
    let a: Access = Some(v)
        .filter(|v| v.is_object())
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .ok_or_else(|| {
            DomainError::invalid("“settings” must have a valid mode and lists of app IDs.")
        })?;
    a.validate()?;
    Ok(a)
}
fn description(v: &Value) -> Result<Option<String>> {
    match optional_text(v, "description")? {
        Some(d) if d.len() > 4000 => Err(DomainError::invalid(
            "Team descriptions must be at most 4,000 characters.",
        )),
        d => Ok(d.map(str::to_owned)),
    }
}
fn admin_change(org: &Organization, actor: &str, target: &str) -> Result<()> {
    require(
        org.can_manage_admin(actor, target),
        "Only an owner or an admin with Manage admins can change this admin.",
    )
}
fn team_member_change(org: &Organization, actor: &str, t: &Team, target: &str) -> Result<()> {
    require(
        org.can_team(actor, t, "members"),
        "You cannot manage members of this team.",
    )?;
    if t.admin_team {
        admin_change(org, actor, target)?;
    }
    Ok(())
}
/// Applies a public action to a locked organization. Account creation and other credential
/// operations are handled by the service before entering this pure authorization boundary.
pub fn apply_action(
    org: &mut Organization,
    actor: &str,
    input: &Value,
    operation: &str,
    now: i64,
) -> Result<Outcome> {
    let mut candidate = org.clone();
    let outcome = apply_action_inner(&mut candidate, actor, input, operation, now)?;
    *org = candidate;
    Ok(outcome)
}
fn apply_action_inner(
    org: &mut Organization,
    actor: &str,
    input: &Value,
    operation: &str,
    now: i64,
) -> Result<Outcome> {
    org.member(actor)?;
    let c = org.capabilities(actor);
    let action = field(input, "action")?;
    let mut out = Outcome::default();
    match action {
        "publishing_policy_update" => {
            require(
                c.admin,
                "Only organization owners and admins can change publishing permissions.",
            )?;
            let policy: PublishingPolicy = serde_json::from_value(
                input
                    .get("publishing_policy")
                    .cloned()
                    .ok_or_else(|| DomainError::invalid("Supply publishing_policy."))?,
            )
            .map_err(|_| {
                DomainError::invalid(
                    "Supply valid publishing grants for apps, interfaces or cells.",
                )
            })?;
            policy.validate().map_err(DomainError::invalid)?;
            for grant in &policy.grants {
                org.validate_publishing_subject(
                    grant.subject.as_ref().expect("validated grant subject"),
                )?;
            }
            org.publishing_policy = policy;
            out.event(
                "org.publishing_policy_updated",
                actor,
                None,
                None,
                input.clone(),
            );
        }
        "update" => {
            if input
                .get("org_id")
                .is_some_and(|v| v.as_str() != Some(org.org_id.as_str()))
            {
                return Err(DomainError::invalid(
                    "An org_id is permanent and cannot be changed.",
                ));
            }
            require(
                c.admin,
                "Only owners and admins can change the organization.",
            )?;
            if let Some(n) = optional_text(input, "name")? {
                org.name = name(n)?;
            }
            if input.get("logo_url").is_some() {
                org.logo_url = logo_url(optional_text(input, "logo_url")?)?;
            }
            if let Some(p) = input.get("admin_team_permissions") {
                require(c.owner, "Only owners can change Admins can manage teams.")?;
                org.admin_team_permissions = serde_json::from_value(p.clone()).map_err(|_| {
                    DomainError::invalid("Supply all five team permission switches.")
                })?;
            }
            out.event("org.updated", actor, None, None, input.clone());
        }
        "team_create" => {
            require(c.team_structure, "You cannot create teams.")?;
            let n = name(field(input, "name")?)?;
            if org
                .teams
                .values()
                .any(|t| t.name.to_lowercase() == n.to_lowercase())
            {
                return Err(DomainError::conflict(
                    "This organization already has a team with that name.",
                ));
            }
            let id = operation.to_owned();
            let t = Team {
                id: id.clone(),
                name: n,
                description: description(input)?.unwrap_or_default(),
                members: BTreeSet::new(),
                admins: BTreeSet::new(),
                admin_team: false,
                settings: Access::default(),
            };
            org.teams.insert(id.clone(), t);
            out.event("team.created", actor, None, Some(&id), input.clone());
            out.response = json!({"team":id});
        }
        "team_update" => {
            let id = field(input, "team")?.to_owned();
            let t = org
                .teams
                .get(&id)
                .ok_or_else(|| DomainError::missing("Team not found."))?
                .clone();
            if input.get("name").is_some() || input.get("description").is_some() {
                require(c.team_structure, "You cannot rename or describe teams.")?;
            }
            if let Some(n) = optional_text(input, "name")? {
                let n = name(n)?;
                if org
                    .teams
                    .values()
                    .any(|t| t.id != id && t.name.to_lowercase() == n.to_lowercase())
                {
                    return Err(DomainError::conflict(
                        "This organization already has a team with that name.",
                    ));
                }
                org.teams.get_mut(&id).unwrap().name = n;
            }
            if let Some(d) = description(input)? {
                org.teams.get_mut(&id).unwrap().description = d;
            }
            if let Some(a) = optional_switch(input, "admin_team")? {
                require(
                    c.team_settings && c.manage_admins,
                    "Changing an admin team requires team-settings and Manage admins authority.",
                )?;
                for member in &t.members {
                    admin_change(org, actor, member)?;
                }
                org.teams.get_mut(&id).unwrap().admin_team = a;
                for member in &t.members {
                    out.notify("role.changed", member, json!({"admin":a,"team":id}));
                }
            }
            if let Some(s) = input.get("settings") {
                set_team_policy(org, actor, &id, s)?;
                out.policies_changed = true;
            }
            out.event("team.updated", actor, None, Some(&id), input.clone());
        }
        "team_delete" => {
            require(c.team_structure, "You cannot delete teams.")?;
            let id = field(input, "team")?.to_owned();
            let t = org
                .teams
                .get(&id)
                .ok_or_else(|| DomainError::missing("Team not found."))?
                .clone();
            if t.admin_team {
                for member in &t.members {
                    admin_change(org, actor, member)?;
                }
            }
            org.teams.remove(&id);
            for member in &t.members {
                out.notify("team.removed", member, json!({"team":id,"name":t.name}));
            }
            out.event(
                "team.deleted",
                actor,
                None,
                Some(&id),
                json!({"name":t.name,"members":t.members}),
            );
            out.policies_changed = true;
        }
        "team_member_add" | "team_member_remove" | "team_admin_set" => {
            let id = field(input, "team")?.to_owned();
            let member = field(input, "member")?.to_owned();
            org.member(&member)?;
            let t = org
                .teams
                .get(&id)
                .ok_or_else(|| DomainError::missing("Team not found."))?
                .clone();
            if action == "team_admin_set" {
                require(
                    org.can_team(actor, &t, "admins"),
                    "You cannot appoint or remove this team's admins.",
                )?;
                if !t.members.contains(&member) {
                    return Err(DomainError::invalid(
                        "Add the member to this team before appointing them team admin.",
                    ));
                }
                let yes = input["admin"]
                    .as_bool()
                    .ok_or_else(|| DomainError::invalid("“admin” must be true or false."))?;
                let t = org.teams.get_mut(&id).unwrap();
                if yes {
                    t.admins.insert(member.clone());
                } else {
                    t.admins.remove(&member);
                }
                out.notify("role.changed", &member, json!({"team":id,"team_admin":yes}));
            } else {
                team_member_change(org, actor, &t, &member)?;
                let t = org.teams.get_mut(&id).unwrap();
                if action == "team_member_add" {
                    t.members.insert(member.clone());
                } else {
                    t.members.remove(&member);
                    t.admins.remove(&member);
                }
                out.notify(
                    if action == "team_member_add" {
                        "team.added"
                    } else {
                        "team.removed"
                    },
                    &member,
                    json!({"team":id,"name":t.name}),
                );
                out.policies_changed = true;
            }
            out.event(
                &format!("team.{}", action.trim_start_matches("team_")),
                actor,
                Some(&member),
                Some(&id),
                input.clone(),
            );
        }
        "admin_set" => {
            let member = field(input, "member")?.to_owned();
            let target = org.member(&member)?.clone();
            admin_change(org, actor, &member)?;
            if target.owner {
                return Err(DomainError::invalid(
                    "Owners already have admin authority. Use the owner controls to change ownership.",
                ));
            }
            let admin = input["admin"]
                .as_bool()
                .ok_or_else(|| DomainError::invalid("“admin” must be true or false."))?;
            if input.get("manage_admins").is_some() {
                require(c.owner, "Only an owner can give or remove Manage admins.")?;
            }
            if !admin
                && org
                    .teams
                    .values()
                    .any(|t| t.admin_team && t.members.contains(&member))
            {
                return Err(DomainError::conflict(
                    "This member is an admin through an admin team. Remove them from that team first.",
                ));
            }
            let m = org.members.get_mut(&member).unwrap();
            m.admin = admin;
            if let Some(v) = optional_switch(input, "manage_admins")? {
                m.manage_admins = v && admin;
            }
            if !admin {
                m.manage_admins = false;
            }
            out.event("admin.changed", actor, Some(&member), None, input.clone());
            out.notify("role.changed", &member, input.clone());
        }
        "owner_offer" => {
            require(c.owner, "Only owners can offer ownership.")?;
            let member = field(input, "member")?.to_owned();
            if org.member(&member)?.owner {
                return Err(DomainError::conflict("This member is already an owner."));
            }
            if org.owners().len() >= 10 {
                return Err(DomainError::conflict(
                    "An organization can have at most ten owners.",
                ));
            }
            if org
                .owner_offers
                .values()
                .any(|o| o.member == member && o.status == "pending")
            {
                return Err(DomainError::conflict(
                    "This member already has a pending ownership offer.",
                ));
            }
            org.owner_offers.insert(
                operation.into(),
                OwnerOffer {
                    id: operation.into(),
                    member: member.clone(),
                    offered_by: actor.into(),
                    created_at: now,
                    status: "pending".into(),
                },
            );
            out.event(
                "owner.offered",
                actor,
                Some(&member),
                None,
                json!({"offer":operation}),
            );
            out.notify("owner.offered", &member, json!({"offer":operation}));
            out.response = json!({"offer":operation});
        }
        "owner_accept" | "owner_decline" => {
            let id = field(input, "offer")?.to_owned();
            let o = org
                .owner_offers
                .get(&id)
                .ok_or_else(|| DomainError::missing("Ownership offer not found."))?
                .clone();
            require(
                o.member == actor,
                "Only the invited member can answer this ownership offer.",
            )?;
            if o.status != "pending" {
                return Err(DomainError::conflict(
                    "This ownership offer has already been answered.",
                ));
            }
            if action == "owner_accept" {
                if org.owners().len() >= 10 {
                    return Err(DomainError::conflict(
                        "An organization can have at most ten owners.",
                    ));
                }
                if !org.member(&o.offered_by).is_ok_and(|m| m.owner) {
                    return Err(DomainError::conflict(
                        "The member who offered ownership is no longer an owner.",
                    ));
                }
                org.members.get_mut(actor).unwrap().owner = true;
                out.notify("role.changed", actor, json!({"owner":true}));
            }
            org.owner_offers.get_mut(&id).unwrap().status = if action == "owner_accept" {
                "accepted"
            } else {
                "declined"
            }
            .into();
            out.event(
                if action == "owner_accept" {
                    "owner.added"
                } else {
                    "owner.declined"
                },
                actor,
                Some(actor),
                None,
                json!({"offer":id}),
            );
        }
        "owner_step_down" => {
            require(c.owner, "Only an owner can step down.")?;
            if org.owners().len() <= 1 {
                return Err(DomainError::conflict(
                    "The last owner cannot step down. Another member must accept ownership first.",
                ));
            }
            org.members.get_mut(actor).unwrap().owner = false;
            for owner in org.owners() {
                out.notify(
                    "owner.left",
                    &owner,
                    json!({"member":actor,"left_org":false}),
                );
            }
            out.event("owner.stepped_down", actor, Some(actor), None, json!({}));
            out.notify("role.changed", actor, json!({"owner":false}));
        }
        "leave" | "member_remove" => {
            let member = if action == "leave" {
                actor.to_owned()
            } else {
                field(input, "member")?.to_owned()
            };
            let m = org.member(&member)?.clone();
            if action == "member_remove" {
                require(c.admin, "Only owners and admins can remove members.")?;
                if m.owner {
                    return Err(DomainError::forbidden(
                        "An owner can only be removed through the owner removal process.",
                    ));
                }
                if org.capabilities(&member).admin {
                    admin_change(org, actor, &member)?;
                }
            }
            let was_owner = m.owner;
            org.remove_member(&member, now)?;
            out.closed_accounts.push(member.clone());
            out.event(
                if action == "leave" {
                    "member.left"
                } else {
                    "member.removed"
                },
                actor,
                Some(&member),
                None,
                json!({}),
            );
            out.notify("member.removed", &member, json!({"left":action=="leave"}));
            if was_owner {
                for owner in org.owners() {
                    out.notify(
                        "owner.left",
                        &owner,
                        json!({"member":member,"left_org":true}),
                    );
                }
            }
            out.policies_changed = true;
        }
        "vote_start" => {
            require(c.owner, "Only owners can start an owner removal.")?;
            let target = field(input, "member")?.to_owned();
            if target == actor {
                return Err(DomainError::invalid(
                    "Use step down or leave to end your own ownership.",
                ));
            }
            if !org.member(&target)?.owner {
                return Err(DomainError::invalid("The target is not an owner."));
            }
            if org
                .votes
                .values()
                .any(|v| v.target == target && v.status == "open")
            {
                return Err(DomainError::conflict(
                    "An owner removal vote for this member is already open.",
                ));
            }
            let electorate: BTreeSet<_> =
                org.owners().into_iter().filter(|x| x != &target).collect();
            let also_remove = optional_switch(input, "also_remove")?.unwrap_or(true);
            let v = Vote {
                id: operation.into(),
                target: target.clone(),
                started_by: actor.into(),
                also_remove,
                electorate: electorate.clone(),
                ballots: BTreeMap::from([(actor.into(), true)]),
                created_at: now,
                expires_at: now + 7 * 86400,
                status: "open".into(),
                decided_at: None,
            };
            org.votes.insert(operation.into(), v);
            if electorate.len() > 1 {
                for owner in electorate.iter().filter(|id| *id != actor) {
                    out.notify(
                        "vote.started",
                        owner,
                        json!({"vote":operation,"target":target,"also_remove":also_remove}),
                    );
                }
            }
            out.event(
                "vote.started",
                actor,
                Some(&target),
                None,
                json!({"vote":operation,"also_remove":also_remove,"yes":true}),
            );
            out.events.last_mut().unwrap().hidden_from = Some(target);
            out.response = json!({"vote":operation,"immediate":electorate.len()==1});
        }
        "vote_cast" | "vote_cancel" => {
            let id = field(input, "vote")?.to_owned();
            let vote = org
                .votes
                .get(&id)
                .ok_or_else(|| DomainError::missing("Vote not found."))?
                .clone();
            if vote.target == actor {
                return Err(DomainError::missing("Vote not found."));
            }
            require(
                c.owner && vote.electorate.contains(actor),
                "Only the owners eligible when this vote began may vote.",
            )?;
            if vote.status != "open" || now >= vote.expires_at {
                return Err(DomainError::conflict(
                    "This vote has already ended or expired.",
                ));
            }
            if action == "vote_cancel" {
                require(
                    vote.started_by == actor,
                    "Only the owner who started this vote can cancel it.",
                )?;
                org.votes.get_mut(&id).unwrap().status = "cancelled".into();
                org.votes.get_mut(&id).unwrap().decided_at = Some(now);
                for voter in &vote.electorate {
                    out.notify(
                        "vote.cancelled",
                        voter,
                        json!({"vote":id,"target":vote.target}),
                    );
                }
            } else {
                if vote.ballots.contains_key(actor) {
                    return Err(DomainError::conflict(
                        "You have already voted in this removal.",
                    ));
                }
                let yes = input["yes"]
                    .as_bool()
                    .ok_or_else(|| DomainError::invalid("“yes” must be true or false."))?;
                org.votes
                    .get_mut(&id)
                    .unwrap()
                    .ballots
                    .insert(actor.into(), yes);
            }
            out.event(
                if action == "vote_cancel" {
                    "vote.cancelled"
                } else {
                    "vote.cast"
                },
                actor,
                Some(&vote.target),
                None,
                input.clone(),
            );
            if action == "vote_cast" {
                out.events.last_mut().unwrap().hidden_from = Some(vote.target);
            }
        }
        "policy_update" => {
            let scope = field(input, "scope")?;
            let settings = input
                .get("settings")
                .ok_or_else(|| DomainError::invalid("“settings” is required."))?;
            match scope {
                "org" => {
                    require(c.admin, "Only owners and admins can change org app access.")?;
                    org.settings = app_settings(settings)?;
                    out.event("policy.org_changed", actor, None, None, settings.clone());
                }
                "member" => {
                    require(
                        c.admin,
                        "Only owners and admins can change member app access.",
                    )?;
                    let member = field(input, "member")?;
                    org.member(member)?;
                    let mut a = app_settings(settings)?;
                    a.mode = Mode::Everywhere;
                    a.apps.clear();
                    org.members.get_mut(member).unwrap().settings = a;
                    out.event(
                        "policy.member_changed",
                        actor,
                        Some(member),
                        None,
                        settings.clone(),
                    );
                }
                "team" => {
                    let team = field(input, "team")?;
                    set_team_policy(org, actor, team, settings)?;
                    out.event(
                        "policy.team_changed",
                        actor,
                        None,
                        Some(team),
                        settings.clone(),
                    );
                }
                _ => {
                    return Err(DomainError::invalid(
                        "Policy scope must be org, team, or member.",
                    ));
                }
            }
            out.policies_changed = true;
        }
        "invite" => {
            let target = field(input, "target")?.trim().to_lowercase();
            // 320 is the longest valid email address.
            if target.len() > 320 || !(target.starts_with("c:") || target.contains('@')) {
                return Err(DomainError::invalid(
                    "Invite a Carbon using an email address or c:id.",
                ));
            }
            let h = handle(field(input, "handle")?)?;
            if org.invites.values().any(|i| {
                i.status == "pending" && i.expires_at > now && (i.target == target || i.handle == h)
            }) {
                return Err(DomainError::conflict(
                    "A pending invite already reserves this target or handle.",
                ));
            }
            ensure_handle_free(org, &h)?;
            let teams = id_list(input, "teams")?;
            let team_admins = id_list(input, "team_admins")?;
            let admin = optional_switch(input, "admin")?.unwrap_or(false);
            let manage_admins = optional_switch(input, "manage_admins")?.unwrap_or(false);
            validate_new_member(org, actor, &teams, &team_admins, admin, manage_admins)?;
            let settings = input
                .get("settings")
                .map(app_settings)
                .transpose()?
                .unwrap_or_default();
            if !c.admin && (!settings.extra_apps.is_empty() || !settings.excluded_apps.is_empty()) {
                return Err(DomainError::forbidden(
                    "Only owners and admins can set member app access.",
                ));
            }
            org.invites.insert(
                operation.into(),
                Invite {
                    id: operation.into(),
                    target: target.clone(),
                    target_uuid: None,
                    handle: h,
                    teams,
                    team_admins,
                    admin,
                    manage_admins,
                    settings,
                    invited_by: actor.into(),
                    created_at: now,
                    expires_at: now + 14 * 86400,
                    status: "pending".into(),
                    acceptance_url: None,
                    accepted_by: None,
                },
            );
            out.event(
                "invite.sent",
                actor,
                None,
                None,
                json!({"invite":operation,"target":target}),
            );
            out.response = json!({"invite":operation});
        }
        "invite_resend" | "invite_cancel" => {
            let id = field(input, "invite")?.to_owned();
            let invite = org
                .invites
                .get(&id)
                .ok_or_else(|| DomainError::missing("Invitation not found."))?
                .clone();
            require(
                c.admin
                    || (!c.team_admins.is_empty()
                        && invite.invited_by == actor
                        && invite.teams.iter().all(|t| c.team_admins.contains(t))),
                "You cannot manage this invitation.",
            )?;
            if invite.status != "pending" {
                return Err(DomainError::conflict(
                    "This invitation is no longer pending.",
                ));
            }
            let i = org.invites.get_mut(&id).unwrap();
            if action == "invite_cancel" {
                i.status = "cancelled".into();
            } else {
                i.expires_at = now + 14 * 86400;
            }
            out.event(
                if action == "invite_cancel" {
                    "invite.cancelled"
                } else {
                    "invite.resent"
                },
                actor,
                None,
                None,
                json!({"invite":id}),
            );
            out.response = json!({"invite":id});
        }
        "member_update" => {
            require(
                c.admin,
                "Only owners and admins can change member settings.",
            )?;
            let member = field(input, "member")?.to_owned();
            org.member(&member)?;
            if let Some(s) = input.get("settings") {
                let mut s = app_settings(s)?;
                s.mode = Mode::Everywhere;
                s.apps.clear();
                org.members.get_mut(&member).unwrap().settings = s;
                out.policies_changed = true;
            }
            out.event("member.updated", actor, Some(&member), None, input.clone());
        }
        _ => {
            return Err(DomainError::invalid(format!(
                "Unknown action “{action}”. Use the documented organization actions."
            )));
        }
    }
    reconcile_votes(org, now, &mut out)?;
    if !only_hidden(org, &out) {
        org.version += 1;
    }
    Ok(out)
}
/// Whether all that happened belongs to votes that are still open. The version counts the changes that
/// every owner can see, so it counts a vote when it ends.
fn only_hidden(org: &Organization, out: &Outcome) -> bool {
    let hidden = |e: &Event| {
        e.hidden_from.is_some()
            && e.data["vote"]
                .as_str()
                .and_then(|id| org.votes.get(id))
                .is_some_and(|v| v.status == "open")
    };
    !out.policies_changed && !out.events.is_empty() && out.events.iter().all(hidden)
}
pub fn ensure_handle_free(org: &Organization, h: &str) -> Result<()> {
    if org.members.values().any(|m| {
        m.removed_at.is_none()
            && m.account
                .id
                .split_once(':')
                .and_then(|(_, s)| s.split_once('.'))
                .is_some_and(|(handle, _)| handle == h)
    }) {
        return Err(DomainError::conflict(
            "This handle is already used by a member.",
        ));
    }
    Ok(())
}
pub fn validate_new_member(
    org: &Organization,
    actor: &str,
    teams: &BTreeSet<String>,
    team_admins: &BTreeSet<String>,
    admin: bool,
    manage_admins: bool,
) -> Result<()> {
    let c = org.capabilities(actor);
    if !c.admin {
        require(
            !teams.is_empty() && teams.iter().all(|t| c.team_admins.contains(t)),
            "Team admins can invite or create members only into their own teams.",
        )?;
    }
    if admin {
        require(
            c.manage_admins,
            "Appointing an admin requires Manage admins or ownership.",
        )?;
    }
    if manage_admins {
        require(
            c.owner && admin,
            "Only owners can grant Manage admins to an admin.",
        )?;
    }
    for team in teams {
        let t = org
            .teams
            .get(team)
            .ok_or_else(|| DomainError::missing("One of the selected teams does not exist."))?;
        require(
            org.can_team(actor, t, "members"),
            "You cannot assign members to one of these teams.",
        )?;
        if t.admin_team {
            require(
                c.manage_admins,
                "Assigning an admin team requires Manage admins or ownership.",
            )?;
        }
    }
    for team in team_admins {
        if !teams.contains(team) {
            return Err(DomainError::invalid(
                "A team admin must also belong to that team.",
            ));
        }
        let t = &org.teams[team];
        require(
            org.can_team(actor, t, "admins"),
            "You cannot appoint admins in one of these teams.",
        )?;
    }
    Ok(())
}
fn set_team_policy(org: &mut Organization, actor: &str, id: &str, s: &Value) -> Result<()> {
    let t = org
        .teams
        .get(id)
        .ok_or_else(|| DomainError::missing("Team not found."))?
        .clone();
    require(
        org.can_team(actor, &t, "settings"),
        "You cannot change this team's settings.",
    )?;
    let c = org.capabilities(actor);
    let mut a = app_settings(s)?;
    a.mode = Mode::Everywhere;
    a.apps.clear();
    if !c.team_settings
        && (a.extra_apps != t.settings.extra_apps
            || !a.excluded_apps.is_superset(&t.settings.excluded_apps))
    {
        return Err(DomainError::forbidden(
            "Team admins can only add exclusions. An owner or permitted admin must grant apps or remove exclusions.",
        ));
    }
    org.teams.get_mut(id).unwrap().settings = a;
    Ok(())
}
/// Re-evaluates each frozen electorate against current owners; resolves cascades before commit.
pub fn reconcile_votes(org: &mut Organization, now: i64, out: &mut Outcome) -> Result<()> {
    loop {
        let owners = org.owners();
        let mut decisions = Vec::new();
        for v in org.votes.values().filter(|v| v.status == "open") {
            let eligible: BTreeSet<_> = v.electorate.intersection(&owners).cloned().collect();
            let yes = v
                .ballots
                .iter()
                .filter(|(id, b)| **b && eligible.contains(*id))
                .count();
            let cast = v.ballots.keys().filter(|id| eligible.contains(*id)).count();
            let needed = threshold(eligible.len());
            let status = if !owners.contains(&v.target) {
                Some("cancelled")
            } else if eligible.is_empty() || now >= v.expires_at {
                Some("failed")
            } else if yes >= needed {
                Some("passed")
            } else if yes + eligible.len() - cast < needed {
                Some("failed")
            } else {
                None
            };
            if let Some(status) = status {
                decisions.push((v.clone(), status));
                break;
            }
        }
        if decisions.is_empty() {
            break;
        }
        for (v, status) in decisions {
            let vote = org.votes.get_mut(&v.id).unwrap();
            vote.status = status.into();
            vote.decided_at = Some(now);
            if status == "passed" {
                if org.owners().len() <= 1 {
                    return Err(DomainError::conflict(
                        "This removal would leave the organization without an owner.",
                    ));
                }
                org.members.get_mut(&v.target).unwrap().owner = false;
                if v.also_remove {
                    org.remove_member(&v.target, now)?;
                    out.closed_accounts.push(v.target.clone());
                    out.policies_changed = true;
                }
                out.notify(
                    "owner.removed",
                    &v.target,
                    json!({"vote":v.id,"also_remove":v.also_remove}),
                );
                out.event(
                    "owner.removed",
                    &v.started_by,
                    Some(&v.target),
                    None,
                    json!({"vote":v.id,"also_remove":v.also_remove}),
                );
            }
            out.event(
                &format!("vote.{status}"),
                &v.started_by,
                Some(&v.target),
                None,
                json!({"vote":v.id,"ballots":v.ballots}),
            );
            for voter in &v.electorate {
                out.notify(
                    &format!("vote.{status}"),
                    voter,
                    json!({"vote":v.id,"target":v.target}),
                );
            }
        }
    }
    Ok(())
}
