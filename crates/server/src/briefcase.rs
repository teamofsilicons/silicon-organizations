//! Briefcase's first-party management surface. A live Briefcase Accounts token
//! identifies exactly one account; linked personal/work accounts never confer
//! authority here. Public Organizations routes retain their own audience.
use super::*;

const ROOT: &str = "/v1/integrations/briefcase";

pub fn routes() -> Router<App> {
    Router::new()
        .route(&format!("{ROOT}/me"), get(me))
        .route(&format!("{ROOT}/orgs/{{org}}"), get(show))
        .route(&format!("{ROOT}/orgs/{{org}}/actions"), post(action))
}

fn unavailable() -> ApiError {
    DomainError::new(
        503,
        "accounts_unavailable",
        "Accounts could not verify this Briefcase session.",
        "Retry when Accounts is available.",
    )
    .into()
}

fn account_from_userinfo(value: &Value) -> ApiResult<Account> {
    let account = parse_account(value)?;
    // Accounts builds this field using the verified token's app, not input
    // claims. The live userinfo endpoint checks signature, expiry, family
    // revocation, membership, account state and current application policy.
    if uuid::Uuid::parse_str(&account.uuid).is_err()
        || value["sub"].as_str() != Some(account.uuid.as_str())
        || value["membership_id"].as_str() != Some(format!("briefcase:{}", account.uuid).as_str())
        || !matches!(account.kind.as_str(), "carbon" | "silicon")
    {
        return Err(DomainError::new(
            401,
            "briefcase_session_required",
            "Sign in to Briefcase with Silicon Accounts.",
            "Only a current Briefcase app session can use this integration.",
        )
        .into());
    }
    Ok(account)
}

async fn actor(app: &App, headers: &HeaderMap) -> ApiResult<Actor> {
    let token = bearer(headers)
        .filter(|token| token.len() <= 16_384)
        .ok_or_else(|| {
            DomainError::new(
                401,
                "authentication_required",
                "Sign in to Briefcase first.",
                "Use a Briefcase Accounts access token.",
            )
        })?;
    let mut response = app
        .http
        .get(format!(
            "{}/v1/userinfo",
            app.config.accounts_url.trim_end_matches('/')
        ))
        .bearer_auth(&token)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|_| unavailable())?;
    if response.status().as_u16() == 401 || response.status().as_u16() == 403 {
        return Err(DomainError::new(
            401,
            "briefcase_session_ended",
            "This Briefcase session is no longer active.",
            "Sign in again with Silicon Accounts.",
        )
        .into());
    }
    if !response.status().is_success() {
        return Err(unavailable());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        if bytes.len() + chunk.len() > 256 * 1024 {
            return Err(unavailable());
        }
        bytes.extend_from_slice(&chunk);
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
    Ok(Actor {
        account: account_from_userinfo(&value)?,
        token,
    })
}

async fn me(State(app): State<App>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let actor = actor(&app, &headers).await?;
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
        if !org
            .effective_access(&actor.account.uuid)?
            .allows("briefcase")
        {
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
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let actor = actor(&app, &headers).await?;
    let org = load(&app, &handle(&id)?).await?;
    require_access(&org, &actor.account.uuid)?;
    Ok(Json(org.visible(&actor.account.uuid)?))
}

fn require_access(org: &Organization, actor: &str) -> ApiResult<()> {
    org.member(actor)?;
    if !org.effective_access(actor)?.allows("briefcase") {
        return Err(DomainError::forbidden(
            "Your organization does not allow Briefcase for this work account.",
        )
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
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = actor(&app, &headers).await?;
    if !allowed_action(field(&body, "action")?) {
        return Err(
            DomainError::forbidden("This action is managed in Silicon Organizations.").into(),
        );
    }
    require_access(&load(&app, &handle(&id)?).await?, &actor.account.uuid)?;
    api::action_as(app, id, headers, body, actor, true).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn bridge_checks_current_membership_roles_policy_and_idempotency() -> anyhow::Result<()> {
        let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
            return Ok(());
        };
        let db = sqlx::PgPool::connect(&database).await?;
        sqlx::migrate!("../../migrations").run(&db).await?;
        let owner = uuid::Uuid::new_v4().to_string();
        let member = uuid::Uuid::new_v4().to_string();
        let outsider = uuid::Uuid::new_v4().to_string();
        let accounts = Router::new().route("/v1/userinfo", get(|headers: HeaderMap| async move {
            let token = bearer(&headers).unwrap_or_default();
            let (app, uuid) = token.split_once(':').unwrap_or(("wrong", ""));
            Json(json!({"uuid":uuid,"sub":uuid,"kind":"carbon","id":"c:test.example","membership_id":format!("{app}:{uuid}")}))
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let accounts_url = format!("http://{}", listener.local_addr()?);
        let accounts_task = tokio::spawn(async move { axum::serve(listener, accounts).await });
        let app = App {
            db: db.clone(),
            accounts: AccountsClient::new(&accounts_url)?,
            config: Arc::new(Config {
                accounts_url,
                app_secret: "sa_app_local_test".into(),
                public_url: "http://127.0.0.1".into(),
                apps_url: "http://127.0.0.1".into(),
                ting_url: "http://127.0.0.1".into(),
                ting_app_id: "silicon-organizations".into(),
                delivery: "local".into(),
                environment: "test".into(),
            }),
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            cipher: Arc::new(Aes256Gcm::new_from_slice(&[0; 32]).unwrap()),
            catalog_ready: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            live_changes: tokio::sync::broadcast::channel(16).0,
            live_slots: Arc::new(tokio::sync::Semaphore::new(8)),
        };
        let org_id = format!("bc-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        let mut org = Organization::new(org_id.clone(), "Example".into(), None, now());
        for (uuid, is_owner) in [(&owner, true), (&member, false)] {
            org.members.insert(uuid.clone(), serde_json::from_value(json!({"uuid":uuid,"id":"c:test.example","kind":"carbon","display_name":"Test member","pfp_url":"","org_id":org_id,"owner":is_owner,"joined_at":now()}))?);
        }
        let team_id = uuid::Uuid::new_v4().to_string();
        org.teams.insert(
            team_id.clone(),
            serde_json::from_value(
                json!({"id":team_id,"name":"Design","members":[member],"admins":[member]}),
            )?,
        );
        sqlx::query(
            "INSERT INTO organizations(org_id,state,created_at,updated_at) VALUES($1,$2,$3,$3)",
        )
        .bind(&org_id)
        .bind(serde_json::to_value(&org)?)
        .bind(now())
        .execute(&db)
        .await?;
        let mut headers = HeaderMap::new();
        let auth = |uuid: &str| format!("Bearer briefcase:{uuid}").parse().unwrap();
        headers.insert("authorization", auth(&member));
        let snapshot = me(State(app.clone()), headers.clone())
            .await
            .map_err(|e| anyhow::anyhow!("{:?}", e.0))?
            .0;
        assert_eq!(
            snapshot["groups"],
            json!([
                format!("organization:{org_id}"),
                format!("team:{org_id}/{team_id}")
            ])
        );
        headers.insert("authorization", auth(&outsider));
        assert_eq!(
            me(State(app.clone()), headers.clone())
                .await
                .map_err(|e| anyhow::anyhow!("{:?}", e.0))?
                .0["organizations"],
            json!([])
        );
        assert!(
            show(State(app.clone()), Path(org_id.clone()), headers.clone())
                .await
                .is_err()
        );
        // A token valid for a different app is not a Briefcase token.
        headers.insert(
            "authorization",
            format!("Bearer silicon-organizations:{owner}").parse()?,
        );
        assert!(me(State(app.clone()), headers.clone()).await.is_err());
        headers.insert("authorization", auth(&member));
        headers.insert("idempotency-key", uuid::Uuid::new_v4().to_string().parse()?);
        assert!(
            action(
                State(app.clone()),
                Path(org_id.clone()),
                headers.clone(),
                Json(json!({"action":"admin_set","member":member,"admin":true}))
            )
            .await
            .is_err()
        );
        // A team admin cannot create organization-wide teams or issue credentials.
        assert!(
            action(
                State(app.clone()),
                Path(org_id.clone()),
                headers.clone(),
                Json(json!({"action":"team_create","name":"Engineering"}))
            )
            .await
            .is_err()
        );
        headers.insert("authorization", auth(&owner));
        headers.insert("idempotency-key", uuid::Uuid::new_v4().to_string().parse()?);
        assert!(
            action(
                State(app.clone()),
                Path(org_id.clone()),
                headers.clone(),
                Json(json!({"action":"silicon_rotate","member":member}))
            )
            .await
            .is_err()
        );
        let body = json!({"action":"team_create","name":"Engineering"});
        let created = action(
            State(app.clone()),
            Path(org_id.clone()),
            headers.clone(),
            Json(body.clone()),
        )
        .await
        .map_err(|e| anyhow::anyhow!("{:?}", e.0))?
        .0;
        let replay = action(
            State(app.clone()),
            Path(org_id.clone()),
            headers.clone(),
            Json(body),
        )
        .await
        .map_err(|e| anyhow::anyhow!("{:?}", e.0))?
        .0;
        assert_eq!(created["team"], replay["team"]);
        let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE org_id=$1")
            .bind(&org_id)
            .fetch_one(&db)
            .await?;
        assert_eq!(audit, 1);
        org = load(&app, &org_id)
            .await
            .map_err(|e| anyhow::anyhow!("{:?}", e.0))?;
        org.teams.get_mut(&team_id).unwrap().members.remove(&member);
        org.teams.get_mut(&team_id).unwrap().admins.remove(&member);
        sqlx::query("UPDATE organizations SET state=$2 WHERE org_id=$1")
            .bind(&org_id)
            .bind(serde_json::to_value(&org)?)
            .execute(&db)
            .await?;
        headers.insert("authorization", auth(&member));
        assert_eq!(
            me(State(app.clone()), headers.clone())
                .await
                .map_err(|e| anyhow::anyhow!("{:?}", e.0))?
                .0["groups"],
            json!([format!("organization:{org_id}")])
        );
        org.members
            .get_mut(&member)
            .unwrap()
            .settings
            .excluded_apps
            .insert("briefcase".into());
        sqlx::query("UPDATE organizations SET state=$2 WHERE org_id=$1")
            .bind(&org_id)
            .bind(serde_json::to_value(&org)?)
            .execute(&db)
            .await?;
        assert_eq!(
            me(State(app.clone()), headers.clone())
                .await
                .map_err(|e| anyhow::anyhow!("{:?}", e.0))?
                .0["groups"],
            json!([])
        );
        assert!(
            show(State(app.clone()), Path(org_id), headers)
                .await
                .is_err()
        );
        accounts_task.abort();
        Ok(())
    }

    #[test]
    fn only_live_userinfo_for_the_exact_briefcase_account_is_accepted() {
        let uuid = "e8c5e4e0-e951-4c6d-b5e9-2452c7df1a10";
        let mut value = json!({"uuid":uuid,"sub":uuid,"id":"c:ada.example","kind":"carbon","membership_id":format!("briefcase:{uuid}")});
        assert!(account_from_userinfo(&value).is_ok());
        value["membership_id"] = format!("silicon-organizations:{uuid}").into();
        assert!(account_from_userinfo(&value).is_err());
        value["membership_id"] = format!("briefcase:{uuid}").into();
        value["sub"] = "another-account".into();
        assert!(account_from_userinfo(&value).is_err());
    }
    #[test]
    fn integration_does_not_issue_credentials_or_use_org_actor_tokens() {
        for action in [
            "silicon_create",
            "silicon_rotate",
            "silicon_link",
            "owner_offer",
            "leave",
        ] {
            assert!(!allowed_action(action));
        }
        for action in [
            "team_create",
            "team_member_remove",
            "team_admin_set",
            "admin_set",
            "invite",
        ] {
            assert!(allowed_action(action));
        }
    }
}
