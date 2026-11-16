//! Organization access for apps using their existing Accounts sessions. A token
//! identifies exactly one account; linked personal/work accounts never confer
//! authority here. Public Organizations routes retain their own audience.
use super::*;

const ROOT: &str = "/v1/integrations/{app}";

pub fn routes() -> Router<App> {
    Router::new()
        .route(&format!("{ROOT}/me"), get(me))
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
