use serde_json::json;
use silicon_organizations_core::*;
use std::collections::{BTreeMap, BTreeSet};
fn member(id: &str, owner: bool) -> Member {
    Member {
        account: Account {
            uuid: id.into(),
            id: format!("c:{id}.example"),
            kind: "carbon".into(),
            display_name: id.into(),
            org_id: Some("example".into()),
            ..Account::default()
        },
        owner,
        admin: false,
        manage_admins: false,
        settings: Access::default(),
        joined_at: 0,
        removed_at: None,
    }
}
fn org(owners: usize) -> Organization {
    let mut o = Organization::new("example".into(), "Example".into(), None, 0);
    for n in 0..owners {
        o.members
            .insert(format!("owner{n}"), member(&format!("owner{n}"), true));
    }
    for id in ["member1", "member2", "admin1", "admin2"] {
        o.members.insert(id.into(), member(id, false));
    }
    o.members.get_mut("admin1").unwrap().admin = true;
    o.members.get_mut("admin2").unwrap().admin = true;
    o
}
fn team(id: &str) -> Team {
    Team {
        id: id.into(),
        name: id.into(),
        description: String::new(),
        members: ["member1".into()].into(),
        admins: ["member1".into()].into(),
        admin_team: false,
        settings: Access::default(),
    }
}
#[test]
fn org_ids_are_case_insensitive_and_have_exact_boundaries() {
    assert_eq!(handle("AbC_1").unwrap(), "abc_1");
    for x in ["ab", "a.b", "x@y", "😀abc", &"a".repeat(31)] {
        assert!(handle(x).is_err());
    }
    assert!(handle(&"a".repeat(30)).is_ok());
}
#[test]
fn ownership_acceptance_enforces_ten_owner_limit_not_pending_offer_count() {
    let mut o = org(9);
    apply_action(
        &mut o,
        "owner0",
        &json!({"action":"owner_offer","member":"member1"}),
        "offer1",
        1,
    )
    .unwrap();
    apply_action(
        &mut o,
        "owner0",
        &json!({"action":"owner_offer","member":"member2"}),
        "offer2",
        2,
    )
    .unwrap();
    apply_action(
        &mut o,
        "member1",
        &json!({"action":"owner_accept","offer":"offer1"}),
        "accept1",
        3,
    )
    .unwrap();
    let error = apply_action(
        &mut o,
        "member2",
        &json!({"action":"owner_accept","offer":"offer2"}),
        "accept2",
        4,
    )
    .unwrap_err();
    assert_eq!(error.status, 409);
    assert_eq!(o.owners().len(), 10);
    assert_eq!(o.owner_offers["offer2"].status, "pending");
}
#[test]
fn impossible_vote_fails_and_frozen_electorate_rejects_later_owner() {
    let mut o = org(4);
    apply_action(
        &mut o,
        "owner0",
        &json!({"action":"vote_start","member":"owner3","also_remove":false}),
        "vote1",
        0,
    )
    .unwrap();
    o.members.get_mut("member1").unwrap().owner = true;
    assert!(
        apply_action(
            &mut o,
            "member1",
            &json!({"action":"vote_cast","vote":"vote1","yes":true}),
            "late",
            1
        )
        .is_err()
    );
    let out = apply_action(
        &mut o,
        "owner1",
        &json!({"action":"vote_cast","vote":"vote1","yes":false}),
        "no",
        2,
    )
    .unwrap();
    assert_eq!(o.votes["vote1"].status, "failed");
    assert!(o.members["owner3"].owner);
    assert_eq!(
        out.notifications
            .iter()
            .filter(|n| n.kind == "vote.failed")
            .count(),
        3
    );
    assert!(!out.notifications.iter().any(|n| n.recipient == "owner3"));
}
#[test]
fn seven_day_expiration_prevents_late_passing_vote() {
    let mut o = org(3);
    apply_action(
        &mut o,
        "owner0",
        &json!({"action":"vote_start","member":"owner2"}),
        "vote1",
        0,
    )
    .unwrap();
    assert!(
        apply_action(
            &mut o,
            "owner1",
            &json!({"action":"vote_cast","vote":"vote1","yes":true}),
            "late",
            7 * 86400
        )
        .is_err()
    );
    reconcile_votes(&mut o, 7 * 86400, &mut Outcome::default()).unwrap();
    assert_eq!(o.votes["vote1"].status, "failed");
    assert!(o.members["owner2"].owner);
}
#[test]
fn single_other_owner_removal_is_immediate_and_preserves_membership_when_chosen() {
    let mut o = org(2);
    let result = apply_action(
        &mut o,
        "owner0",
        &json!({"action":"vote_start","member":"owner1","also_remove":false}),
        "remove",
        0,
    )
    .unwrap();
    assert_eq!(result.response["immediate"], true);
    assert_eq!(o.votes["remove"].status, "passed");
    assert!(o.member("owner1").is_ok());
    assert!(!o.member("owner1").unwrap().owner);
    assert!(
        !result
            .notifications
            .iter()
            .any(|n| n.kind == "vote.started")
    );
}
#[test]
fn team_admin_can_only_make_team_access_stricter() {
    let mut o = org(1);
    let mut t = team("design");
    t.settings.extra_apps.insert("present".into());
    t.settings.excluded_apps.insert("calc".into());
    o.teams.insert(t.id.clone(), t);
    apply_action(&mut o,"member1",&json!({"action":"policy_update","scope":"team","team":"design","settings":{"extra_apps":["present"],"excluded_apps":["calc","write"]}}),"tighten",0).unwrap();
    assert!(apply_action(&mut o,"member1",&json!({"action":"policy_update","scope":"team","team":"design","settings":{"extra_apps":["present"],"excluded_apps":["calc"]}}),"loosen",1).is_err());
    assert!(apply_action(&mut o,"member1",&json!({"action":"policy_update","scope":"team","team":"design","settings":{"extra_apps":["present","write"],"excluded_apps":["calc","write"]}}),"grant",2).is_err());
}
#[test]
fn failed_action_does_not_partially_modify_aggregate() {
    let mut o = org(1);
    o.teams.insert("design".into(), team("design"));
    let before = serde_json::to_value(&o).unwrap();
    let error = apply_action(
        &mut o,
        "admin1",
        &json!({"action":"team_update","team":"design","name":"Renamed","admin_team":true}),
        "partial",
        1,
    )
    .unwrap_err();
    assert_eq!(error.status, 403);
    assert_eq!(serde_json::to_value(&o).unwrap(), before);
}
#[test]
fn a_value_of_the_wrong_type_is_refused_and_never_ignored() {
    let mut o = org(2);
    o.logo_url = Some("https://example.test/logo.png".into());
    o.teams.insert("design".into(), team("design"));
    let before = serde_json::to_value(&o).unwrap();
    let invite = json!({"action":"invite","target":"person@example.test","handle":"newperson"});
    let admin = json!({"action":"admin_set","member":"member1","admin":true});
    let update = json!({"action":"team_update","team":"design"});
    let policy = json!({"action":"policy_update","scope":"org"});
    let vote = json!({"action":"vote_start","member":"owner1"});
    for (action, field, wrong) in [
        (&json!({"action":"update"}), "name", json!(5)),
        (&json!({"action":"update"}), "logo_url", json!(5)),
        (
            &json!({"action":"team_create","name":"Two"}),
            "description",
            json!(["a"]),
        ),
        (&update, "name", json!({"a":1})),
        (&update, "description", json!(5)),
        (&update, "admin_team", json!("true")),
        (&update, "settings", json!([])),
        (&admin, "manage_admins", json!("false")),
        (&vote, "also_remove", json!("false")),
        (&invite, "admin", json!("yes")),
        (&invite, "manage_admins", json!(1)),
        (&invite, "teams", json!("design")),
        (&invite, "team_admins", json!([5])),
        (&invite, "settings", json!({"mode":"sometimes"})),
        (&policy, "settings", json!([])),
    ] {
        let mut input = action.clone();
        input[field] = wrong;
        let error = apply_action(&mut o, "owner0", &input, "wrong", 1).unwrap_err();
        assert_eq!(error.status, 400, "{input}");
        assert!(
            error.message.contains(&format!("“{field}”")),
            "{input}: {}",
            error.message
        );
        assert_eq!(serde_json::to_value(&o).unwrap(), before);
    }
    // Left out and null stay what they were.
    apply_action(
        &mut o,
        "owner0",
        &json!({"action":"update","name":null}),
        "a",
        1,
    )
    .unwrap();
    assert_eq!(o.name, "Example");
    assert!(o.logo_url.is_some());
    apply_action(
        &mut o,
        "owner0",
        &json!({"action":"update","logo_url":null}),
        "b",
        1,
    )
    .unwrap();
    assert_eq!(o.logo_url, None);
    let nothing = json!({"action":"team_update","team":"design","name":null,"description":null,"admin_team":null});
    apply_action(&mut o, "owner0", &nothing, "c", 1).unwrap();
    assert_eq!(serde_json::to_value(&o.teams).unwrap(), before["teams"]);
}
#[test]
fn invitation_privileges_are_the_same_as_post_join_privileges() {
    let mut o = org(1);
    o.teams.insert("design".into(), team("design"));
    for actor in ["member1", "admin1"] {
        assert!(apply_action(&mut o,actor,&json!({"action":"invite","target":"person@example.test","handle":"newperson","teams":["design"],"admin":true}),&format!("{actor}-admin"),1).is_err());
    }
    o.members.get_mut("admin1").unwrap().manage_admins = true;
    assert!(apply_action(&mut o,"admin1",&json!({"action":"invite","target":"person@example.test","handle":"newperson","teams":["design"],"admin":true,"manage_admins":true}),"privileged",1).is_err());
    apply_action(&mut o,"member1",&json!({"action":"invite","target":"person@example.test","handle":"newperson","teams":["design"],"team_admins":["design"]}),"team-invite",1).unwrap();
    assert_eq!(o.invites["team-invite"].expires_at, 14 * 86400 + 1);
}
#[test]
fn each_admin_team_permission_switch_is_independent() {
    let mut o = org(1);
    o.teams.insert("design".into(), team("design"));
    o.admin_team_permissions.members = false;
    assert!(
        apply_action(
            &mut o,
            "admin1",
            &json!({"action":"team_create","name":"New"}),
            "newteam",
            1
        )
        .is_ok()
    );
    assert!(
        apply_action(
            &mut o,
            "admin1",
            &json!({"action":"team_member_add","team":"design","member":"member2"}),
            "add",
            1
        )
        .is_err()
    );
    apply_action(
        &mut o,
        "owner0",
        &json!({"action":"team_member_add","team":"design","member":"member2"}),
        "owner-add",
        1,
    )
    .unwrap();
    o.admin_team_permissions.enabled = false;
    assert!(
        apply_action(
            &mut o,
            "admin1",
            &json!({"action":"team_delete","team":"design"}),
            "delete",
            1
        )
        .is_err()
    );
    apply_action(
        &mut o,
        "member1",
        &json!({"action":"team_admin_set","team":"design","member":"member2","admin":true}),
        "team-admin",
        1,
    )
    .unwrap();
}
#[test]
fn removing_voter_recounts_only_remaining_electorate() {
    let mut o = org(5);
    let electorate: BTreeSet<_> = o.owners().into_iter().filter(|x| x != "owner4").collect();
    o.votes.insert(
        "vote".into(),
        Vote {
            id: "vote".into(),
            target: "owner4".into(),
            started_by: "owner0".into(),
            also_remove: false,
            electorate,
            ballots: BTreeMap::from([("owner0".into(), true), ("owner1".into(), true)]),
            created_at: 0,
            expires_at: 604800,
            status: "open".into(),
            decided_at: None,
        },
    );
    apply_action(
        &mut o,
        "owner2",
        &json!({"action":"owner_step_down"}),
        "down",
        1,
    )
    .unwrap();
    assert_eq!(o.votes["vote"].status, "open");
    apply_action(
        &mut o,
        "owner3",
        &json!({"action":"owner_step_down"}),
        "down2",
        2,
    )
    .unwrap();
    assert_eq!(o.votes["vote"].status, "passed");
}
#[test]
fn issuing_a_credential_needs_the_authority_to_remove_that_member() {
    let mut o = org(2);
    o.members.get_mut("admin2").unwrap().manage_admins = true;
    // A plain admin controls ordinary members only.
    assert!(o.can_control_account("admin1", "member1"));
    assert!(!o.can_control_account("admin1", "owner0"));
    assert!(!o.can_control_account("admin1", "admin2"));
    // Its own credential is already its own.
    assert!(o.can_control_account("admin1", "admin1"));
    // Manage admins reaches plain admins, never owners or its peers.
    assert!(o.can_control_account("admin2", "admin1"));
    assert!(!o.can_control_account("admin2", "owner0"));
    o.members.get_mut("admin1").unwrap().manage_admins = true;
    assert!(!o.can_control_account("admin2", "admin1"));
    assert!(o.can_control_account("owner0", "admin1"));
    assert!(o.can_control_account("owner0", "owner1"));
    assert!(!o.can_control_account("member1", "member2"));
}
#[test]
fn unbounded_text_and_app_lists_are_rejected_at_the_boundary() {
    let mut o = org(1);
    let long = "x".repeat(4001);
    assert!(
        apply_action(
            &mut o,
            "owner0",
            &json!({"action":"team_create","name":"Design","description":long}),
            "team1",
            1,
        )
        .is_err()
    );
    assert!(
        apply_action(
            &mut o,
            "owner0",
            &json!({"action":"invite","target":format!("{}@example.test", "a".repeat(320)),"handle":"guest"}),
            "invite1",
            1,
        )
        .is_err()
    );
    let apps: Vec<String> = (0..1001).map(|n| format!("app{n}")).collect();
    assert!(
        apply_action(
            &mut o,
            "owner0",
            &json!({"action":"policy_update","scope":"org","settings":{"mode":"only","apps":apps}}),
            "policy1",
            1,
        )
        .is_err()
    );
    assert!(o.teams.is_empty() && o.invites.is_empty());
}
