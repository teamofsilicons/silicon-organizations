//! Wire names change independently of the durable domain/audit event names.
use super::*;

pub const REFRESH_TYPE: &str = "silicon-organizations.workspaceChanged";
pub const TYPES: &[(&str, &str, &str)] = &[
    (
        "role.changed",
        "roleChanged",
        "Your organization role or team-admin role changed.",
    ),
    (
        "owner.offered",
        "ownerOffered",
        "You have been offered organization ownership and must accept.",
    ),
    (
        "owner.left",
        "ownerLeft",
        "An owner left the organization or stepped down.",
    ),
    (
        "owner.removed",
        "ownerRemoved",
        "You were removed as an owner following the governance process.",
    ),
    (
        "vote.started",
        "voteStarted",
        "You are eligible to vote on an owner removal.",
    ),
    (
        "vote.passed",
        "votePassed",
        "An owner-removal vote you could vote in passed.",
    ),
    (
        "vote.failed",
        "voteFailed",
        "An owner-removal vote you could vote in failed or expired.",
    ),
    (
        "vote.cancelled",
        "voteCancelled",
        "An owner-removal vote you could vote in was cancelled.",
    ),
    (
        "team.added",
        "teamAdded",
        "You were added to an organization team.",
    ),
    (
        "team.removed",
        "teamRemoved",
        "You were removed from an organization team.",
    ),
    (
        "member.removed",
        "memberRemoved",
        "Your organization work account was closed.",
    ),
    (
        "invite.sent",
        "inviteSent",
        "You were invited to join an organization.",
    ),
];

pub fn wire_type(kind: &str) -> ApiResult<String> {
    TYPES
        .iter()
        .find(|(domain, _, _)| *domain == kind)
        .map(|(_, wire, _)| format!("{APP_ID}.{wire}"))
        .ok_or_else(|| internal("Unknown organization notification kind."))
}

pub fn catalog() -> Vec<Value> {
    let schema = json!({
        "type":"object", "required":["org_id","org_name","details"],
        "properties":{
            "org_id":{"type":"string","minLength":1},
            "org_name":{"type":"string"},
            "details":{"type":"object"},
            "url":{"type":"string"}
        }, "additionalProperties":false
    });
    let mut types: Vec<_> = TYPES
        .iter()
        .map(|(_, wire, description)| {
            json!({
                "type":format!("{APP_ID}.{wire}"), "description":description, "schema":schema
            })
        })
        .collect();
    types.push(json!({"type":REFRESH_TYPE,
        "description":"An open Organizations view should refresh its authorized data.",
        "schema":{"type":"object","additionalProperties":false}}));
    types
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_domain_events_have_unique_v4_names_and_schemas() {
        let catalog = catalog();
        let mut names = std::collections::BTreeSet::new();
        for item in &catalog {
            let name = item["type"].as_str().unwrap();
            let (app, event) = name.split_once('.').unwrap();
            assert_eq!(app, APP_ID);
            assert!(event.bytes().all(|c| c.is_ascii_alphanumeric()));
            assert!(names.insert(name));
            assert_eq!(item["schema"]["type"], "object");
        }
        assert_eq!(
            wire_type("role.changed").unwrap(),
            "silicon-organizations.roleChanged"
        );
        assert!(wire_type("unknown.event").is_err());
    }
}
