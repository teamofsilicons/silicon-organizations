use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;
use silicon_organizations_core::{
    Access, Account, Member, Mode, Organization, Outcome, Team, Vote, apply_action,
    reconcile_votes, threshold,
};

fn member(id: &str, owner: bool) -> Member {
    Member {
        account: Account {
            uuid: id.into(),
            id: format!("c:{id}.example"),
            kind: "carbon".into(),
            display_name: id.into(),
            pfp_url: String::new(),
            timezone: None,
            org_id: Some("example".into()),
            email: None,
        },
        owner,
        admin: false,
        manage_admins: false,
        settings: Access::default(),
        joined_at: 0,
        removed_at: None,
    }
}

fn organization(owners: &[&str]) -> Organization {
    let mut org = Organization::new("example".into(), "Example".into(), None, 0);
    for id in owners {
        org.members.insert((*id).into(), member(id, true));
    }
    org
}

fn team(id: &str, members: &[&str]) -> Team {
    Team {
        id: id.into(),
        name: id.into(),
        description: String::new(),
        members: members.iter().map(|s| (*s).into()).collect(),
        admins: BTreeSet::new(),
        admin_team: false,
        settings: Access::default(),
    }
}

#[test]
fn contract_vote_thresholds_for_every_supported_owner_count() {
    assert_eq!(
        (1..=9).map(threshold).collect::<Vec<_>>(),
        [1, 2, 3, 3, 4, 5, 6, 6, 7]
    );
}

#[test]
fn a_vote_cascade_recounts_after_each_owner_is_removed() {
    let mut org = organization(&["alice", "beth", "carol", "david", "erin", "frank"]);
    let owners = org.owners();
    for (id, target, starter, yes) in [
        ("first", "alice", "beth", vec!["beth", "carol", "david"]),
        ("second", "beth", "alice", vec!["alice", "carol", "david"]),
    ] {
        org.votes.insert(
            id.into(),
            Vote {
                id: id.into(),
                target: target.into(),
                started_by: starter.into(),
                also_remove: false,
                electorate: owners
                    .iter()
                    .filter(|s| s.as_str() != target)
                    .cloned()
                    .collect(),
                ballots: yes
                    .into_iter()
                    .map(|s| (s.into(), true))
                    .collect::<BTreeMap<_, _>>(),
                created_at: 0,
                expires_at: 604800,
                status: "open".into(),
                decided_at: None,
            },
        );
    }
    // Five eligible voters initially need four yeses. Frank stepping down lowers both
    // thresholds to three. Resolving the first vote then removes Alice's yes from the second.
    org.members.get_mut("frank").unwrap().owner = false;
    let mut outcome = Outcome::default();
    reconcile_votes(&mut org, 100, &mut outcome).unwrap();
    assert_eq!(org.votes["first"].status, "passed");
    assert_eq!(org.votes["second"].status, "open");
    assert!(org.members["beth"].owner);
    assert!(!org.members["alice"].owner);
}

#[test]
fn exclusions_override_every_grant_and_protected_apps_remain_allowed() {
    let mut org = organization(&["alice"]);
    org.members.insert("beth".into(), member("beth", false));
    org.settings.mode = Mode::Only;
    org.settings.apps = ["write", "calc"].map(String::from).into();
    let mut design = team("design", &["beth"]);
    design.settings.extra_apps.insert("present".into());
    design.settings.extra_apps.insert("calc".into());
    let mut contractors = team("contractors", &["beth"]);
    contractors.settings.excluded_apps = ["calc", "silicon-accounts", "silicon-organizations"]
        .map(String::from)
        .into();
    org.teams.insert(design.id.clone(), design);
    org.teams.insert(contractors.id.clone(), contractors);
    org.members
        .get_mut("beth")
        .unwrap()
        .settings
        .extra_apps
        .insert("calc".into());
    let access = org.effective_access("beth").unwrap();
    for app in [
        "write",
        "present",
        "silicon-accounts",
        "silicon-organizations",
    ] {
        assert!(access.allows(app), "{app} should be allowed");
    }
    for app in ["calc", "briefcase"] {
        assert!(!access.allows(app), "{app} should be excluded");
    }
}

#[test]
fn team_admin_cannot_turn_team_membership_into_org_admin_authority() {
    let mut org = organization(&["alice"]);
    for id in ["beth", "carol"] {
        org.members.insert(id.into(), member(id, false));
    }
    let mut design = team("design", &["beth"]);
    design.admins.insert("beth".into());
    org.teams.insert(design.id.clone(), design);
    assert!(
        apply_action(
            &mut org,
            "beth",
            &json!({"action":"team_member_add", "team":"design", "member":"carol"}),
            "add",
            1
        )
        .is_ok()
    );
    assert!(
        apply_action(
            &mut org,
            "beth",
            &json!({"action":"team_update", "team":"design", "admin_team":true}),
            "elevate",
            2
        )
        .is_err()
    );
    assert!(!org.capabilities("beth").admin);
}

#[test]
fn admin_team_membership_and_privileged_admin_removal_are_protected() {
    let mut org = organization(&["alice"]);
    for id in ["beth", "carol", "david"] {
        org.members.insert(id.into(), member(id, false));
    }
    org.members.get_mut("beth").unwrap().admin = true;
    org.members.get_mut("carol").unwrap().admin = true;
    org.members.get_mut("carol").unwrap().manage_admins = true;
    let mut admins = team("admins", &["david"]);
    admins.admin_team = true;
    org.teams.insert(admins.id.clone(), admins);
    assert!(org.capabilities("david").admin);
    assert!(
        apply_action(
            &mut org,
            "beth",
            &json!({"action":"team_member_remove", "team":"admins", "member":"david"}),
            "remove-admin",
            1
        )
        .is_err()
    );
    assert!(
        apply_action(
            &mut org,
            "carol",
            &json!({"action":"admin_set", "member":"carol", "admin":false}),
            "self-demote",
            2
        )
        .is_err()
    );
    assert!(
        apply_action(
            &mut org,
            "alice",
            &json!({"action":"team_member_remove", "team":"admins", "member":"david"}),
            "owner-removes",
            3
        )
        .is_ok()
    );
    assert!(!org.capabilities("david").admin);
}

#[test]
fn last_owner_cannot_leave_or_step_down_and_target_cannot_inspect_open_vote() {
    let mut org = organization(&["alice"]);
    assert!(apply_action(&mut org, "alice", &json!({"action":"leave"}), "leave", 1).is_err());
    assert!(
        apply_action(
            &mut org,
            "alice",
            &json!({"action":"owner_step_down"}),
            "step-down",
            1
        )
        .is_err()
    );
    for id in ["beth", "carol", "david"] {
        org.members.insert(id.into(), member(id, true));
    }
    apply_action(
        &mut org,
        "beth",
        &json!({"action":"vote_start", "member":"alice", "also_remove":false}),
        "removal",
        2,
    )
    .unwrap();
    assert_eq!(org.visible("alice").unwrap()["votes"], json!([]));
    assert_eq!(
        org.visible("carol").unwrap()["votes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let denied = apply_action(
        &mut org,
        "alice",
        &json!({"action":"vote_cast", "vote":"removal", "yes":true}),
        "guess",
        3,
    )
    .unwrap_err();
    assert_eq!(denied.status, 404);
}

#[test]
fn an_open_vote_does_not_show_in_the_version() {
    let mut org = organization(&["alice", "beth", "carol", "target"]);
    let mut act = |who: &str, op: &str, body: serde_json::Value| {
        let before = org.version;
        let done = apply_action(&mut org, who, &body, op, 10).unwrap();
        (
            org.version - before,
            done.events.last().unwrap().kind.clone(),
        )
    };
    let start = || json!({"action":"vote_start","member":"target","also_remove":false});
    let cast = |vote: &str, yes: bool| json!({"action":"vote_cast","vote":vote,"yes":yes});
    assert_eq!(act("alice", "one", start()), (0, "vote.started".into()));
    assert_eq!(act("beth", "a", cast("one", true)), (0, "vote.cast".into()));
    // The end is no secret any more, whichever way a vote ends.
    assert_eq!(
        act("carol", "b", cast("one", false)),
        (1, "vote.failed".into())
    );
    assert_eq!(act("alice", "two", start()).0, 0);
    let cancel = json!({"action":"vote_cancel","vote":"two"});
    assert_eq!(act("alice", "c", cancel), (1, "vote.cancelled".into()));
    // Other changes count as before, also while a vote is open.
    assert_eq!(act("alice", "three", start()).0, 0);
    let team = json!({"action":"team_create","name":"Design"});
    assert_eq!(act("target", "d", team).0, 1);
    assert_eq!(act("beth", "e", cast("three", true)).0, 0);
    let last = act("carol", "f", cast("three", true));
    assert_eq!(last, (1, "vote.passed".into()));

    // Of two owners one decides alone, so the vote is never open.
    let mut org = organization(&["alice", "target"]);
    apply_action(&mut org, "alice", &start(), "one", 10).unwrap();
    assert_eq!((org.version, org.owners().len()), (1, 1));
}
