//! Organization access for apps using their existing Accounts sessions. A token
//! identifies exactly one account; linked personal/work accounts never confer
//! authority here. Public Organizations routes retain their own audience.
use super::*;

const ROOT: &str = "/v1/integrations/{app}";

pub fn routes() -> Router<App> {
    Router::new()
        .route(&format!("{ROOT}/me"), get(me))
        .route(&format!("{ROOT}/publishing"), get(publishing))
        .route(&format!("{ROOT}/publishers/{{org}}"), get(publisher))
        .route(
            &format!("{ROOT}/publishing/accounts/{{uuid}}"),
            get(service_publishing),
        )
        .route(
            &format!("{ROOT}/orgs/{{org}}/publishing-policy"),
            get(publishing_policy),
        )
        .route(
            &format!("{ROOT}/orgs/{{org}}/publishing-policy/validate"),
            post(validate_resource_policy),
        )
        .route(&format!("{ROOT}/orgs/{{org}}"), get(show))
        .route(&format!("{ROOT}/orgs/{{org}}/actions"), post(action))
        .layer(axum::middleware::map_response(
            |mut response: Response| async move {
                response.headers_mut().insert(
                    axum::http::header::CACHE_CONTROL,
                    "no-store".parse().unwrap(),
                );
                response
            },
        ))
}

fn unavailable() -> ApiError {
    DomainError::new(
        503,
        "accounts_unavailable",
        "Accounts could not verify this app session.",
        "Retry when Accounts is available.",
    )
    .into()
}

fn account_from_userinfo(value: &Value, app_id: &str) -> ApiResult<Account> {
    let account = parse_account(value).map_err(|_| unavailable())?;
    // Accounts builds this field using the verified token's app, not input
    // claims. The live userinfo endpoint checks signature, expiry, family
    // revocation, membership, account state and current application policy.
    if uuid::Uuid::parse_str(&account.uuid).is_err()
        || value["sub"].as_str() != Some(account.uuid.as_str())
        || value["membership_id"].as_str() != Some(format!("{app_id}:{}", account.uuid).as_str())
        || !matches!(account.kind.as_str(), "carbon" | "silicon")
    {
        return Err(DomainError::new(
            401,
            "app_session_required",
            "The session must belong to the app named in this integration route.",
            "Use that app's current Silicon Accounts access token.",
        )
        .into());
    }
    Ok(account)
}

async fn actor(app: &App, headers: &HeaderMap, app_id: &str) -> ApiResult<Actor> {
    integration_app_id(app_id)?;
    let token = bearer(headers)
        .filter(|token| token.len() <= 16_384)
        .ok_or_else(|| {
            DomainError::new(
                401,
                "authentication_required",
                "Sign in to the app first.",
                "Use the app's Accounts access token.",
            )
        })?;
    // The official SDK sends only the bearer token for userinfo. No other
    // app's service credentials are needed or stored. It disables redirects.
    // Bound the entire call, including the SDK's transient-error retries.
    let accounts = app
        .accounts
        .clone()
        .with_timeout(std::time::Duration::from_secs(10));
    let client = accounts.as_app(app_id, "");
    let info = tokio::time::timeout(std::time::Duration::from_secs(10), client.userinfo(&token))
        .await
        .map_err(|_| unavailable())?
        .map_err(|error| {
            if matches!(error.status(), Some(401 | 403)) {
                DomainError::new(
                    401,
                    "app_session_ended",
                    "This app session is no longer active.",
                    "Refresh or sign in again through the app's Silicon Accounts login.",
                )
                .into()
            } else {
                unavailable()
            }
        })?;
    let value = serde_json::to_value(info).map_err(|_| unavailable())?;
    Ok(Actor {
        account: account_from_userinfo(&value, app_id)?,
        token,
    })
}

async fn me(
    State(app): State<App>,
    Path(app_id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let actor = actor(&app, &headers, &app_id).await?;
    let states: Vec<Value> = sqlx::query_scalar(
        "SELECT state FROM organizations WHERE state->'members' ? $1 ORDER BY org_id",
    )
    .bind(&actor.account.uuid)
    .fetch_all(&app.db)
    .await?;
    let mut organizations = Vec::new();
    let mut groups = Vec::new();
    let mut targets = Vec::new();
    for state in states {
        let org: Organization = serde_json::from_value(state).map_err(internal)?;
        if org.member(&actor.account.uuid).is_err() {
            continue;
        }
        // Enforce policy from its authority even while Accounts delivery is
        // retrying. Exclusions, including team exclusions, win immediately.
        if !org.effective_access(&actor.account.uuid)?.allows(&app_id) {
            continue;
        }
        let visible = org.visible(&actor.account.uuid)?;
        let caps = org.capabilities(&actor.account.uuid);
        groups.push(format!("organization:{}", org.org_id));
        targets.push(
            json!({"type":"organization", "id":org.org_id, "name":org.name, "org_id":org.org_id}),
        );
        for team in org.teams.values() {
            let id = format!("{}/{}", org.org_id, team.id);
            if team.members.contains(&actor.account.uuid) {
                groups.push(format!("team:{id}"));
            }
            if caps.admin || team.members.contains(&actor.account.uuid) {
                targets
                    .push(json!({"type":"team", "id":id, "name":team.name, "org_id":org.org_id}));
            }
        }
        organizations.push(json!({"org_id":org.org_id,"name":org.name,"logo_url":org.logo_url,"capabilities":visible["capabilities"],"member_count":visible["members"].as_array().map(Vec::len),"team_count":visible["teams"].as_array().map(Vec::len)}));
    }
    Ok(Json(
        json!({"account_uuid":actor.account.uuid,"organizations":organizations,"groups":groups,"share_targets":targets}),
    ))
}

async fn show(
    State(app): State<App>,
    Path((app_id, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let actor = actor(&app, &headers, &app_id).await?;
    let org = load(&app, &handle(&id)?).await?;
    require_access(&org, &actor.account.uuid, &app_id)?;
    Ok(Json(org.visible(&actor.account.uuid)?))
}

pub(super) fn require_access(org: &Organization, actor: &str, app_id: &str) -> ApiResult<()> {
    org.member(actor)?;
    if !org.effective_access(actor)?.allows(app_id) {
        return Err(DomainError::forbidden(format!(
            "Your organization does not allow {app_id} for this work account.",
        ))
        .into());
    }
    Ok(())
}

fn allowed_action(action: &str) -> bool {
    matches!(
        action,
        "update"
            | "publishing_policy_update"
            | "team_create"
            | "team_update"
            | "team_delete"
            | "team_member_add"
            | "team_member_remove"
            | "team_admin_set"
            | "admin_set"
            | "member_update"
            | "invite"
            | "invite_cancel"
            | "invite_resend"
            | "member_remove"
            | "policy_update"
    )
}

/// Exact invite destination. Only the public publisher identity leaves Organizations.
async fn publisher(
    State(app): State<App>,
    Path((app_id, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    actor(&app, &headers, &app_id).await?;
    let org = load(&app, &handle(&id)?).await?;
    Ok(Json(json!({"org_id":org.org_id,"name":org.name})))
}

async fn publishing(
    State(app): State<App>,
    Path(app_id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let actor = actor(&app, &headers, &app_id).await?;
    let states: Vec<Value> = sqlx::query_scalar(
        "SELECT state FROM organizations WHERE state->'members' ? $1 ORDER BY org_id",
    )
    .bind(&actor.account.uuid)
    .fetch_all(&app.db)
    .await?;
    let mut organizations = Vec::new();
    for state in states {
        let org: Organization = serde_json::from_value(state).map_err(internal)?;
        if require_access(&org, &actor.account.uuid, &app_id).is_ok() {
            organizations.push(org.publishing_context(&actor.account.uuid)?);
        }
    }
    Ok(Json(json!(PublishingContext {
        account_uuid: actor.account.uuid,
        organizations
    })))
}

async fn publishing_policy(
    State(app): State<App>,
    Path((app_id, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let actor = actor(&app, &headers, &app_id).await?;
    let org = load(&app, &handle(&id)?).await?;
    require_access(&org, &actor.account.uuid, &app_id)?;
    policy_view(&org, &actor.account.uuid)
}

pub(super) fn policy_view(org: &Organization, actor: &str) -> ApiResult<Json<Value>> {
    if !org.capabilities(actor).admin {
        return Err(DomainError::forbidden(
            "Only organization owners and admins can inspect publishing settings.",
        )
        .into());
    }
    Ok(Json(
        json!({"org_id":org.org_id,"publishing_policy":org.publishing_policy}),
    ))
}

/// Services use this before persisting resource grants; it validates current
/// member/team targets without exposing the full organization directory.
async fn validate_resource_policy(
    State(app): State<App>,
    Path((app_id, id)): Path<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = actor(&app, &headers, &app_id).await?;
    let org = load(&app, &handle(&id)?).await?;
    require_access(&org, &actor.account.uuid, &app_id)?;
    let policy: ResourcePolicy = serde_json::from_value(body)
        .map_err(|_| DomainError::invalid("Supply a resource access policy."))?;
    policy.validate().map_err(DomainError::invalid)?;
    for subject in policy
        .grants
        .iter()
        .filter_map(|g| g.subject.as_ref())
        .chain(policy.audience.include.iter())
        .chain(policy.audience.exclude.iter())
    {
        org.validate_publishing_subject(subject)?;
    }
    Ok(Json(json!({"valid":true})))
}

async fn action(
    State(app): State<App>,
    Path((app_id, id)): Path<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = actor(&app, &headers, &app_id).await?;
    if !allowed_action(field(&body, "action")?) {
        return Err(
            DomainError::forbidden("This action is managed in Silicon Organizations.").into(),
        );
    }
    require_access(
        &load(&app, &handle(&id)?).await?,
        &actor.account.uuid,
        &app_id,
    )?;
    api::action_as(app, id, headers, body, actor, Some(&app_id)).await
}

#[cfg(test)]
mod tests;

/// Background delivery and long-running resource operations cannot retain a
/// departed member's old grants. Only these platform services may recheck UUIDs.
async fn service_publishing(
    State(app): State<App>,
    Path((service, uuid)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    if !["silicon-apps", "silicon-interfaces", "silicon-cells"].contains(&service.as_str())
        || uuid::Uuid::parse_str(&uuid).is_err()
    {
        return Err(DomainError::forbidden("This publishing integration is not available.").into());
    }
    use base64::Engine;
    let encoded = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Basic "))
        .filter(|v| v.len() < 4096)
        .ok_or_else(|| DomainError::forbidden("Service credentials are required."))?;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| DomainError::forbidden("Invalid service credentials."))?;
    let decoded = String::from_utf8(decoded)
        .map_err(|_| DomainError::forbidden("Invalid service credentials."))?;
    let (id, secret) = decoded
        .split_once(':')
        .filter(|(id, s)| *id == service && !s.is_empty())
        .ok_or_else(|| DomainError::forbidden("Credentials must belong to this service."))?;
    let accounts = app
        .accounts
        .clone()
        .with_timeout(std::time::Duration::from_secs(10));
    let client = accounts.as_app(id, secret);
    let verified = tokio::time::timeout(std::time::Duration::from_secs(10), client.app())
        .await
        .map_err(|_| unavailable())?
        .map_err(|_| DomainError::forbidden("Accounts rejected these service credentials."))?;
    let _ = verified;
    let account = tokio::time::timeout(std::time::Duration::from_secs(10), client.lookup(&uuid))
        .await
        .map_err(|_| unavailable())?
        .map_err(|_| unavailable())?;
    if account.uuid != uuid || account.status != "active" {
        return Ok(Json(json!(PublishingContext {
            account_uuid: uuid,
            organizations: vec![]
        })));
    }
    let states: Vec<Value> = sqlx::query_scalar(
        "SELECT state FROM organizations WHERE state->'members' ? $1 ORDER BY org_id",
    )
    .bind(&uuid)
    .fetch_all(&app.db)
    .await?;
    let mut organizations = Vec::new();
    for state in states {
        let org: Organization = serde_json::from_value(state).map_err(internal)?;
        if require_access(&org, &uuid, &service).is_ok() {
            let mut context = org.publishing_context(&uuid)?;
            context
                .permissions
                .retain(|kind, _| kind.app_id() == service);
            organizations.push(context)
        }
    }
    Ok(Json(json!(PublishingContext {
        account_uuid: uuid,
        organizations
    })))
}
