use super::*;
use silicon_organizations_client::OrganizationsClient;

struct TestServer {
    app: App,
    url: String,
    client: OrganizationsClient,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

async fn serve(db: PgPool, accounts: Router) -> anyhow::Result<TestServer> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let accounts_url = format!("http://{}", listener.local_addr()?);
    let accounts_task = tokio::spawn(async move { axum::serve(listener, accounts).await.unwrap() });
    let turns = db.options().get_max_connections() as usize - 2;
    let app = App {
        db,
        accounts: AccountsClient::builder()
            .base_url(&accounts_url)
            .max_retries(0)
            .build()?,
        config: Arc::new(Config {
            contacts_url: reqwest::Url::parse(&accounts_url)?,
            accounts_pages: tokio::sync::OnceCell::new_with(Some(
                "https://accounts.example".into(),
            )),
            backend_url: "http://127.0.0.1:8660".into(),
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
        turns: Arc::new(tokio::sync::Semaphore::new(turns)),
        stop: Arc::new(tokio::sync::watch::channel(false).0),
    };
    let router = routes()
        .merge(api::routes())
        .merge(live::routes())
        .merge(logos::routes())
        .with_state(app.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let api_task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    Ok(TestServer {
        app,
        client: OrganizationsClient::new(&url)?,
        url,
        tasks: vec![accounts_task, api_task],
    })
}

async fn store_org(db: &PgPool, org: &Organization) -> anyhow::Result<()> {
    sqlx::query("UPDATE organizations SET state=$2 WHERE org_id=$1")
        .bind(&org.org_id)
        .bind(serde_json::to_value(org)?)
        .execute(db)
        .await?;
    Ok(())
}

fn client_status(result: silicon_organizations_client::Result<Value>, status: u16) {
    match result {
        Err(silicon_organizations_client::Error::Api(error)) => assert_eq!(error.status, status),
        other => panic!("Expected HTTP {status}, received {other:?}"),
    }
}

#[tokio::test]
async fn apps_check_current_membership_roles_policy_and_idempotency() -> anyhow::Result<()> {
    for app_id in ["briefcase", "write", "calc", "dm", "custom_app"] {
        check_app(app_id).await?;
    }
    Ok(())
}

async fn check_app(app_id: &str) -> anyhow::Result<()> {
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
    let server = serve(db.clone(), accounts).await?;
    let app = server.app.clone();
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
    let member_client = server.client.with_token(&format!("{app_id}:{member}"));
    let member_api = member_client.integration(app_id)?;
    let owner_client = server.client.with_token(&format!("{app_id}:{owner}"));
    let owner_api = owner_client.integration(app_id)?;
    let context = member_api.me().await?;
    assert_eq!(context["account_uuid"], member);
    assert_eq!(context["organizations"][0]["capabilities"]["admin"], false);
    assert_eq!(
        member_api.organization(&org_id).await?["org"]["org_id"],
        org_id
    );
    let mut headers = HeaderMap::new();
    let auth = |uuid: &str| format!("Bearer {app_id}:{uuid}").parse().unwrap();
    headers.insert("authorization", auth(&member));
    let snapshot = me(State(app.clone()), Path(app_id.into()), headers.clone())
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
        me(State(app.clone()), Path(app_id.into()), headers.clone())
            .await
            .map_err(|e| anyhow::anyhow!("{:?}", e.0))?
            .0["organizations"],
        json!([])
    );
    assert!(
        show(
            State(app.clone()),
            Path((app_id.into(), org_id.clone())),
            headers.clone()
        )
        .await
        .is_err()
    );
    // A valid session of a different app cannot be used on this app route.
    headers.insert(
        "authorization",
        format!("Bearer silicon-organizations:{owner}").parse()?,
    );
    assert!(
        me(State(app.clone()), Path(app_id.into()), headers.clone())
            .await
            .is_err()
    );
    headers.insert("authorization", auth(&member));
    headers.insert("idempotency-key", uuid::Uuid::new_v4().to_string().parse()?);
    assert_eq!(
        action(
            State(app.clone()),
            Path((app_id.into(), org_id.clone())),
            headers.clone(),
            Json(json!({"action":"admin_set","member":member,"admin":true}))
        )
        .await
        .unwrap_err()
        .0
        .status,
        403
    );
    // A team admin cannot create organization-wide teams or issue credentials.
    headers.insert("idempotency-key", uuid::Uuid::new_v4().to_string().parse()?);
    assert_eq!(
        action(
            State(app.clone()),
            Path((app_id.into(), org_id.clone())),
            headers.clone(),
            Json(json!({"action":"team_create","name":"Engineering"}))
        )
        .await
        .unwrap_err()
        .0
        .status,
        403
    );
    headers.insert("authorization", auth(&owner));
    headers.insert("idempotency-key", uuid::Uuid::new_v4().to_string().parse()?);
    assert_eq!(
        action(
            State(app.clone()),
            Path((app_id.into(), org_id.clone())),
            headers.clone(),
            Json(json!({"action":"silicon_rotate","member":member}))
        )
        .await
        .unwrap_err()
        .0
        .status,
        403
    );
    let body = json!({"action":"team_create","name":"Engineering","app_id":"forged-app"});
    let operation_key = headers["idempotency-key"].to_str()?;
    let created = owner_api.action(&org_id, &body, operation_key).await?;
    let replay = owner_api.action(&org_id, &body, operation_key).await?;
    assert_eq!(created["team"], replay["team"]);
    let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE org_id=$1")
        .bind(&org_id)
        .fetch_one(&db)
        .await?;
    assert_eq!(audit, 1);
    let audit_app: String = sqlx::query_scalar("SELECT app FROM audit_events WHERE org_id=$1")
        .bind(&org_id)
        .fetch_one(&db)
        .await?;
    assert_eq!(audit_app, app_id);
    org = load(&app, &org_id)
        .await
        .map_err(|e| anyhow::anyhow!("{:?}", e.0))?;
    // App policy combines org grants and team grants, with exclusions winning.
    org.settings.mode = Mode::Only;
    org.settings.apps.insert("another-app".into());
    store_org(&db, &org).await?;
    assert_eq!(member_api.me().await?["groups"], json!([]));
    org.teams
        .get_mut(&team_id)
        .unwrap()
        .settings
        .extra_apps
        .insert(app_id.into());
    store_org(&db, &org).await?;
    assert_eq!(
        member_api.me().await?["groups"].as_array().unwrap().len(),
        2
    );
    org.teams
        .get_mut(&team_id)
        .unwrap()
        .settings
        .excluded_apps
        .insert(app_id.into());
    store_org(&db, &org).await?;
    assert_eq!(member_api.me().await?["groups"], json!([]));
    client_status(member_api.organization(&org_id).await, 403);
    org.settings = Access::default();
    org.teams.get_mut(&team_id).unwrap().settings = Access::default();
    // Role loss changes the view immediately, denies new actions, and removes
    // privileged state from a recovered receipt rather than replaying old JSON.
    org.members.get_mut(&owner).unwrap().owner = false;
    store_org(&db, &org).await?;
    let recovered = owner_api.action(&org_id, &body, operation_key).await?;
    assert_eq!(recovered["capabilities"]["admin"], false);
    client_status(
        owner_api
            .action(&org_id, &body, &uuid::Uuid::new_v4().to_string())
            .await,
        403,
    );
    org.members.get_mut(&owner).unwrap().owner = true;
    // The app policy is checked under the mutation lock and on saved results,
    // independently of the integration handler's earlier authorization read.
    org.members
        .get_mut(&owner)
        .unwrap()
        .settings
        .excluded_apps
        .insert(app_id.into());
    store_org(&db, &org).await?;
    let verified_owner = || Actor {
        account: org.members[&owner].account.clone(),
        token: format!("{app_id}:{owner}"),
    };
    for replay in [true, false] {
        let mut request_headers = headers.clone();
        if !replay {
            request_headers.insert("idempotency-key", uuid::Uuid::new_v4().to_string().parse()?);
        }
        let error = api::action_as(
            app.clone(),
            org_id.clone(),
            request_headers,
            body.clone(),
            verified_owner(),
            Some(app_id),
        )
        .await
        .unwrap_err();
        assert_eq!(error.0.status, 403);
    }
    org.members
        .get_mut(&owner)
        .unwrap()
        .settings
        .excluded_apps
        .clear();
    org.teams.get_mut(&team_id).unwrap().members.remove(&member);
    org.teams.get_mut(&team_id).unwrap().admins.remove(&member);
    sqlx::query("UPDATE organizations SET state=$2 WHERE org_id=$1")
        .bind(&org_id)
        .bind(serde_json::to_value(&org)?)
        .execute(&db)
        .await?;
    headers.insert("authorization", auth(&member));
    assert_eq!(
        me(State(app.clone()), Path(app_id.into()), headers.clone())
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
        .insert(app_id.into());
    sqlx::query("UPDATE organizations SET state=$2 WHERE org_id=$1")
        .bind(&org_id)
        .bind(serde_json::to_value(&org)?)
        .execute(&db)
        .await?;
    assert_eq!(
        me(State(app.clone()), Path(app_id.into()), headers.clone())
            .await
            .map_err(|e| anyhow::anyhow!("{:?}", e.0))?
            .0["groups"],
        json!([])
    );
    assert!(
        show(
            State(app.clone()),
            Path((app_id.into(), org_id.clone())),
            headers
        )
        .await
        .is_err()
    );
    // App exclusions are specific to the calling app. Another allowed app
    // still sees the same work identity's organization.
    let other = server.client.with_token(&format!("another-app:{member}"));
    assert_eq!(
        other.integration("another-app")?.me().await?["groups"],
        json!([format!("organization:{org_id}")])
    );
    org.members
        .get_mut(&member)
        .unwrap()
        .settings
        .excluded_apps
        .clear();
    org.members.get_mut(&member).unwrap().removed_at = Some(now());
    store_org(&db, &org).await?;
    assert_eq!(member_api.me().await?["groups"], json!([]));
    client_status(member_api.organization(&org_id).await, 403);
    Ok(())
}

#[test]
fn only_live_userinfo_for_the_exact_app_and_account_is_accepted() {
    let uuid = "e8c5e4e0-e951-4c6d-b5e9-2452c7df1a10";
    let mut value = json!({"uuid":uuid,"sub":uuid,"id":"c:ada.example","kind":"carbon","membership_id":format!("briefcase:{uuid}")});
    assert!(account_from_userinfo(&value, "briefcase").is_ok());
    value["membership_id"] = format!("silicon-organizations:{uuid}").into();
    assert!(account_from_userinfo(&value, "briefcase").is_err());
    value["membership_id"] = format!("briefcase:{uuid}").into();
    value["sub"] = "another-account".into();
    assert!(account_from_userinfo(&value, "briefcase").is_err());
    value["sub"] = uuid.into();
    for app_id in ["write", "calc", "dm", "custom_app"] {
        value["membership_id"] = format!("{app_id}:{uuid}").into();
        for kind in ["carbon", "silicon"] {
            value["kind"] = kind.into();
            assert!(account_from_userinfo(&value, app_id).is_ok());
            assert!(account_from_userinfo(&value, "briefcase").is_err());
        }
    }
    value["membership_id"] = format!("write:{uuid}").into();
    value["kind"] = "organization".into();
    assert!(account_from_userinfo(&value, "write").is_err());
}

#[tokio::test]
async fn http_authentication_fails_closed_and_preserves_the_organizations_audience()
-> anyhow::Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let redirected = Arc::new(AtomicUsize::new(0));
    let redirect_counter = redirected.clone();
    let accounts = Router::new()
        .route("/v1/userinfo", get(|headers: HeaderMap| async move {
            match bearer(&headers).as_deref() {
                Some("revoked" | "expired" | "disabled") => (StatusCode::UNAUTHORIZED, Json(json!({"error":"invalid_token"}))).into_response(),
                Some("denied") => (StatusCode::FORBIDDEN, Json(json!({"error":"access_removed"}))).into_response(),
                Some("outage") => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"unavailable"}))).into_response(),
                Some("malformed") => (StatusCode::OK, "not json").into_response(),
                Some("redirect") => (StatusCode::TEMPORARY_REDIRECT, [("location", "/must-not-follow")]).into_response(),
                // This is a valid Write session for a Silicon account. The
                // integration must reject it when the path asks for Briefcase.
                _ => Json(json!({"uuid":"e8c5e4e0-e951-4c6d-b5e9-2452c7df1a10","sub":"e8c5e4e0-e951-4c6d-b5e9-2452c7df1a10","kind":"silicon","id":"si:test.example","membership_id":"write:e8c5e4e0-e951-4c6d-b5e9-2452c7df1a10"})).into_response(),
            }
        }))
        .route("/must-not-follow", get(move || {
            redirect_counter.fetch_add(1, Ordering::SeqCst);
            async { StatusCode::OK }
        }))
        .route("/v1/oauth/introspect", post(|| async { Json(json!({"active":false})) }))
        .route("/v1/internal/organizations/actor", post(|| async {
            (StatusCode::UNAUTHORIZED, Json(json!({"error":{"code":"token_wrong_audience","message":"Organizations session required"}})))
        }));
    // All these requests must fail before a database read is possible.
    let db = PgPool::connect_lazy("postgres://postgres@127.0.0.1:1/unused")?;
    let server = serve(db, accounts).await?;
    let http = reqwest::Client::new();
    let url = format!("{}/v1/integrations/briefcase/me", server.url);
    for (token, status, code) in [
        (None, 401, "authentication_required"),
        (Some("revoked"), 401, "app_session_ended"),
        (Some("expired"), 401, "app_session_ended"),
        (Some("disabled"), 401, "app_session_ended"),
        (Some("denied"), 401, "app_session_ended"),
        (Some("outage"), 503, "accounts_unavailable"),
        (Some("malformed"), 503, "accounts_unavailable"),
        (Some("redirect"), 503, "accounts_unavailable"),
        (Some("write-session"), 401, "app_session_required"),
    ] {
        let mut request = http.get(&url).header("x-app-id", "briefcase");
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let response = request.send().await?;
        assert_eq!(response.status().as_u16(), status, "{token:?}");
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(response.json::<Value>().await?["error"]["code"], code);
    }
    assert_eq!(redirected.load(Ordering::SeqCst), 0);
    client_status(server.client.with_token("write-session").me().await, 401);
    Ok(())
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

#[tokio::test]
async fn publishing_grants_follow_current_teams_and_service_credentials() -> anyhow::Result<()> {
    use base64::Engine;
    use silicon_organizations_core::{Permission, ResourceKind};
    let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
        return Ok(());
    };
    let db = PgPool::connect(&database).await?;
    sqlx::migrate!("../../migrations").run(&db).await?;
    let owner = uuid::Uuid::new_v4().to_string();
    let member = uuid::Uuid::new_v4().to_string();
    let accounts=Router::new()
      .route("/v1/userinfo",get(|headers:HeaderMap|async move{
        let token=bearer(&headers).unwrap_or_default();let (aud,id)=token.split_once(':').unwrap_or(("wrong",""));
        Json(json!({"uuid":id,"sub":id,"kind":"carbon","id":"c:publisher","membership_id":format!("{aud}:{id}")}))
      }))
      .route("/v1/apps/{id}",get(|Path(id):Path<String>,h:HeaderMap|async move{
        let expected=format!("Basic {}",base64::engine::general_purpose::STANDARD.encode(format!("{id}:service-fixture")));
        if h.get("authorization").and_then(|h|h.to_str().ok())!=Some(expected.as_str()){return Err(axum::http::StatusCode::UNAUTHORIZED)}
        Ok(Json(json!({"app_id":id,"status":"active"})))
      }))
      .route("/v1/accounts/{id}",get(|Path(id):Path<String>|async move{Json(json!({"uuid":id,"id":"c:publisher","kind":"carbon","status":"active"}))}));
    let server = serve(db.clone(), accounts).await?;
    let id = format!("pub-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let team = uuid::Uuid::new_v4().to_string();
    let mut org = Organization::new(id.clone(), "Publishing".into(), None, now());
    for (uuid, is_owner) in [(&owner, true), (&member, false)] {
        org.members.insert(uuid.clone(),serde_json::from_value(json!({"uuid":uuid,"id":"c:publisher","kind":"carbon","display_name":"Publisher","pfp_url":"","org_id":id,"owner":is_owner,"joined_at":now()}))?);
    }
    org.teams.insert(
        team.clone(),
        serde_json::from_value(json!({"id":team,"name":"Drafts","members":[member],"admins":[]}))?,
    );
    sqlx::query(
        "INSERT INTO organizations(org_id,state,created_at,updated_at) VALUES($1,$2,$3,$3)",
    )
    .bind(&id)
    .bind(serde_json::to_value(&org)?)
    .bind(now())
    .execute(&db)
    .await?;
    let http = reqwest::Client::new();
    let root = format!("{}/v1/integrations/developer", server.url);
    let lookup_url = format!("{root}/publishers/{id}");
    let outside = format!("developer:{}", uuid::Uuid::new_v4());
    let lookup = http.get(&lookup_url).bearer_auth(&outside).send().await?;
    assert_eq!(lookup.status(), 200);
    assert_eq!(
        lookup.json::<Value>().await?,
        json!({"org_id":id,"name":"Publishing"})
    );
    assert_eq!(http.get(&lookup_url).send().await?.status(), 401);
    assert_eq!(
        http.get(format!("{root}/publishers/missing-{}", &id[4..]))
            .bearer_auth(&outside)
            .send()
            .await?
            .status(),
        404
    );
    let policy = json!({"action":"publishing_policy_update","publishing_policy":{"grants":[{"subject":{"type":"team","id":team},"resources":["apps","interfaces","cells"],"permissions":["create","edit"]}]}});
    let action_url = format!("{root}/orgs/{id}/actions");
    assert_eq!(
        http.post(&action_url)
            .bearer_auth(format!("developer:{member}"))
            .header("idempotency-key", uuid::Uuid::new_v4().to_string())
            .json(&policy)
            .send()
            .await?
            .status(),
        403
    );
    let response = http
        .post(&action_url)
        .bearer_auth(format!("developer:{owner}"))
        .header("idempotency-key", uuid::Uuid::new_v4().to_string())
        .json(&policy)
        .send()
        .await?;
    assert!(response.status().is_success(), "{}", response.text().await?);
    let context: PublishingContext = http
        .get(format!("{root}/publishing"))
        .bearer_auth(format!("developer:{member}"))
        .send()
        .await?
        .json()
        .await?;
    assert!(context.allows(
        &id,
        ResourceKind::Apps,
        &ResourcePolicy::default(),
        Permission::Create
    ));
    assert!(!context.allows(
        &id,
        ResourceKind::Apps,
        &ResourcePolicy::default(),
        Permission::Publish
    ));
    let direct: ResourcePolicy = serde_json::from_value(
        json!({"grants":[{"subject":{"type":"account","id":member},"permissions":["manage"]}]}),
    )?;
    assert!(context.allows(&id, ResourceKind::Cells, &direct, Permission::Manage));
    assert!(context.allows(&id, ResourceKind::Apps, &direct, Permission::Publish));
    let service_url = format!(
        "{}/v1/integrations/silicon-cells/publishing/accounts/{member}",
        server.url
    );
    assert_eq!(
        http.get(&service_url)
            .basic_auth("silicon-cells", Some("wrong"))
            .send()
            .await?
            .status(),
        403
    );
    assert_eq!(
        http.get(&service_url)
            .basic_auth("silicon-apps", Some("service-fixture"))
            .send()
            .await?
            .status(),
        403
    );
    let current: PublishingContext = http
        .get(&service_url)
        .basic_auth("silicon-cells", Some("service-fixture"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert!(current.allows(
        &id,
        ResourceKind::Cells,
        &ResourcePolicy::default(),
        Permission::Create
    ));
    assert!(!current.allows(&id, ResourceKind::Apps, &direct, Permission::Manage));
    org = load(&server.app, &id)
        .await
        .map_err(|e| anyhow::anyhow!("{:?}", e.0))?;
    org.teams.get_mut(&team).unwrap().members.remove(&member);
    store_org(&db, &org).await?;
    let current: PublishingContext = http
        .get(format!("{root}/publishing"))
        .bearer_auth(format!("developer:{member}"))
        .send()
        .await?
        .json()
        .await?;
    assert!(!current.allows(
        &id,
        ResourceKind::Apps,
        &ResourcePolicy::default(),
        Permission::Create
    ));
    assert!(current.allows(&id, ResourceKind::Apps, &direct, Permission::Manage));
    org.members.remove(&member);
    store_org(&db, &org).await?;
    let current: PublishingContext = http
        .get(&service_url)
        .basic_auth("silicon-cells", Some("service-fixture"))
        .send()
        .await?
        .json()
        .await?;
    assert!(!current.allows(&id, ResourceKind::Cells, &direct, Permission::Manage));
    assert_eq!(
        http.get(format!("{root}/publishing"))
            .bearer_auth(format!("silicon-apps:{owner}"))
            .send()
            .await?
            .status(),
        401
    );
    // The isolated suite retains unique fixtures, including immutable audit rows.
    Ok(())
}

/// Every row of every table.
async fn all_rows(db: &PgPool) -> anyhow::Result<std::collections::BTreeMap<String, Vec<Value>>> {
    let tables: Vec<String> = sqlx::query_scalar("SELECT table_name::text FROM information_schema.tables WHERE table_schema='public' AND table_name<>'_sqlx_migrations'")
        .fetch_all(db)
        .await?;
    let mut all = std::collections::BTreeMap::new();
    for table in tables {
        let rows = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT to_jsonb(t) FROM \"{table}\" t ORDER BY to_jsonb(t)::text"
        )))
        .fetch_all(db)
        .await?;
        all.insert(table, rows);
    }
    Ok(all)
}

/// The live database has changes 1 to 6. `migrate` and the first start leave every row as it is.
#[tokio::test]
async fn a_database_from_before_the_pods_keeps_every_row() -> anyhow::Result<()> {
    let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
        return Ok(());
    };
    let server_of_tests = PgPool::connect(&database).await?;
    let name = format!("before_the_pods_{}", uuid::Uuid::new_v4().simple());
    let run = async |sql: String| {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&server_of_tests)
            .await
    };
    run(format!("CREATE DATABASE {name}")).await?;
    let options: sqlx::postgres::PgConnectOptions = database.parse()?;
    let db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(5)
        .connect_with(options.database(&name))
        .await?;
    let old = sqlx::migrate!("../../migrations")
        .iter()
        .filter(|change| change.version <= 6)
        .cloned()
        .collect();
    sqlx::migrate::Migrator::with_migrations(old)
        .run(&db)
        .await?;

    let [owner, member, picture, draft, invite] =
        std::array::from_fn(|_| uuid::Uuid::new_v4().to_string());
    let id = "from-before";
    let link = format!("http://127.0.0.1/api/orgs/logos/{picture}");
    let photo = "https://accounts.example/v1/photos/one.png";
    let mut org = Organization::new(id.into(), "Before".into(), Some(link.clone()), now());
    org.version = 9;
    for uuid in [&owner, &member] {
        org.members.insert(uuid.clone(), serde_json::from_value(json!({"uuid":uuid,"id":"c:test.before","kind":"carbon","display_name":"Member","pfp_url":photo,"org_id":id,"owner":uuid==&owner,"joined_at":now()}))?);
    }
    org.invites.insert(invite.clone(), serde_json::from_value(json!({"id":invite,"target":"new@example.test","handle":"new","invited_by":owner,"created_at":now(),"expires_at":now()+9999,"status":"pending"}))?);
    insert_org(&db, &org).await?;
    let mut image = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(8, 8).write_to(&mut image, image::ImageFormat::Png)?;
    let image = image.into_inner();
    for (logo, of) in [(&picture, Some(id)), (&draft, None)] {
        sqlx::query("INSERT INTO organization_logos VALUES($1,$2,$3,'image/png',$4,8,8,$5)")
            .bind(logo)
            .bind(&owner)
            .bind(of)
            .bind(&image)
            .bind(now())
            .execute(&db)
            .await?;
    }
    let others: [(&'static str, &str); 13] = [
        (
            "INSERT INTO operations VALUES('someone','key','hash','operation','pending',$1,1)",
            "sealed answer",
        ),
        (
            "INSERT INTO operation_steps VALUES('operation','create',$1)",
            "sealed request",
        ),
        (
            "INSERT INTO organization_reservations VALUES('half-made','operation',$1,1)",
            &owner,
        ),
        (
            "INSERT INTO organization_logo_reservations VALUES($1,'operation')",
            &draft,
        ),
        (
            "INSERT INTO organization_logo_upload_counts VALUES($1,1)",
            &owner,
        ),
        (
            "INSERT INTO invitations VALUES($1,'from-before','new@example.test','pending',9999999999)",
            &invite,
        ),
        (
            "INSERT INTO audit_events(org_id,event_key,occurred_at,kind,actor,data) VALUES('from-before','made',1,'org.created',$1,'{\"a\":[1,null]}')",
            &owner,
        ),
        (
            "INSERT INTO outbox(event_key,org_id,kind,payload,next_at,created_at) VALUES('waiting',$1,'mail','{}',9999999999,1)",
            id,
        ),
        (
            "INSERT INTO service_state VALUES($1,'4711')",
            "accounts_cursor",
        ),
        ("INSERT INTO subscriptions VALUES($1,1)", &owner),
        (
            "INSERT INTO accounts_event_inbox VALUES('event',$1,4712,'{}',false)",
            id,
        ),
        (
            "INSERT INTO people_invitations VALUES('sent',$1,'someone',NULL,1)",
            &invite,
        ),
        ("INSERT INTO contacts_connections VALUES($1)", &owner),
    ];
    for (sql, value) in others {
        sqlx::query(sql).bind(value).execute(&db).await?;
    }
    let before = all_rows(&db).await?;
    assert_eq!(before.len(), 15);
    for (table, rows) in &before {
        assert!(!rows.is_empty(), "{table} has no row to compare");
    }

    // It must not start before `migrate`, and running that twice does no harm.
    assert!(crate::check_migrated(&db).await.is_err());
    for _ in 0..2 {
        crate::migrate(&db).await?;
        crate::check_migrated(&db).await?;
        let mut after = all_rows(&db).await?;
        after.retain(|table, _| before.contains_key(table));
        assert_eq!(after, before);
    }

    // The start adds the message about the logo's new address, and changes nothing else.
    let server = serve(db.clone(), live_accounts()).await?;
    logos::announce(&server.app)
        .await
        .map_err(|e| anyhow::anyhow!("{:?}", e.0))?;
    let client = server.client.with_token(&format!("live:{owner}"));
    let view = client.organization(id).await?;
    assert_eq!(view["members"].as_array().unwrap().len(), 2);
    let shown = format!("http://127.0.0.1:8660/v1/logos/{picture}");
    assert_eq!(view["org"]["logo_url"], shown.as_str());
    let opened = reqwest::get(shown.replace("http://127.0.0.1:8660", &server.url)).await?;
    assert_eq!(opened.status(), 200);
    assert_eq!(opened.bytes().await?, image);
    let mut after = all_rows(&db).await?;
    after.retain(|table, _| before.contains_key(table));
    let sent = after.get_mut("outbox").unwrap();
    assert_eq!(sent.len(), 2);
    sent.retain(|row| row["event_key"] == "waiting");
    assert_eq!(after, before);

    db.close().await;
    run(format!("DROP DATABASE {name} WITH (FORCE)")).await?;
    Ok(())
}

/// Accounts answers for the tokens "live:<uuid>", a work account, and "personal:<uuid>". It calls
/// every other one inactive.
fn live_accounts() -> Router {
    Router::new()
        .route("/v1/oauth/introspect", axum::routing::post(|body: String| async move {
            let uuid = body.strip_prefix("token=live%3A").or(body.strip_prefix("token=personal%3A"));
            Json(json!({"active":uuid.is_some(),"token_type":"access_token","client_id":"silicon-organizations","sub":uuid}))
        }))
        .route("/v1/internal/organizations/actor", axum::routing::post(|Json(body): Json<Value>| async move {
            let (kind, uuid) = body["access_token"].as_str().unwrap().split_once(':').unwrap();
            let id = if kind == "personal" { "c:test" } else { "c:test.example" };
            Json(json!({"uuid":uuid,"id":id,"kind":"carbon","display_name":"Owner"}))
        }))
}
async fn insert_org(db: &PgPool, org: &Organization) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO organizations(org_id,state,created_at,updated_at) VALUES($1,$2,$3,$3)",
    )
    .bind(&org.org_id)
    .bind(serde_json::to_value(org)?)
    .bind(now())
    .execute(db)
    .await?;
    Ok(())
}

async fn saved(db: &PgPool, org: &str) -> anyhow::Result<Value> {
    Ok(
        sqlx::query_scalar("SELECT state FROM organizations WHERE org_id=$1")
            .bind(org)
            .fetch_one(db)
            .await?,
    )
}
/// How the version before this one finds the upload a saved link belongs to. It deletes every
/// other upload of that organization.
fn older_version_finds(link: &Value) -> Option<&str> {
    link.as_str()?
        .strip_prefix("http://127.0.0.1/api/orgs/logos/")
}
async fn pictures(db: &PgPool, org: &str) -> anyhow::Result<Vec<String>> {
    Ok(
        sqlx::query_scalar("SELECT id FROM organization_logos WHERE org_id=$1")
            .bind(org)
            .fetch_all(db)
            .await?,
    )
}

#[tokio::test]
async fn saved_links_stay_and_are_shown_with_the_addresses_of_today() -> anyhow::Result<()> {
    let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
        return Ok(());
    };
    let db = PgPool::connect(&database).await?;
    sqlx::migrate!("../../migrations").run(&db).await?;
    let sent = Arc::new(std::sync::Mutex::new(Vec::<(String, Value)>::new()));
    let received = sent.clone();
    let accounts = live_accounts().fallback(move |uri: axum::http::Uri, body: String| {
        let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        if body["version"].is_i64() {
            received.lock().unwrap().push((uri.path().into(), body));
        }
        async { Json(json!({})) }
    });
    let server = serve(db.clone(), accounts).await?;
    let update = async |client: &OrganizationsClient, id: &str, mut body: Value| {
        body["action"] = "update".into();
        let key = uuid::Uuid::new_v4().to_string();
        client.action(id, &body, &key).await
    };
    let failed = |e: ApiError| anyhow::anyhow!("{:?}", e.0);
    let owner = uuid::Uuid::new_v4().to_string();
    let (old, new) = (
        "http://127.0.0.1/api/orgs/logos/",
        "http://127.0.0.1:8660/v1/logos/",
    );
    let external = "https://images.example/logos/ours.png";
    let photo = "https://accounts.example/v1/photos/one.png";
    let elsewhere = "https://iris.example/default.png";
    let mut upload = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(8, 8).write_to(&mut upload, image::ImageFormat::Png)?;
    let upload = upload.into_inner();

    for before in [old, new, ""] {
        let picture = uuid::Uuid::new_v4().to_string();
        let id = format!("logo-{}", &picture[..8]);
        let (link, shown) = if before.is_empty() {
            (external.to_owned(), external.to_owned())
        } else {
            (format!("{before}{picture}"), format!("{new}{picture}"))
        };
        let mut org = Organization::new(id.clone(), "Example".into(), Some(link.clone()), now());
        org.version = 4;
        let guest = uuid::Uuid::new_v4().to_string();
        for (uuid, pfp_url) in [(&owner, photo), (&guest, elsewhere)] {
            org.members.insert(uuid.clone(), serde_json::from_value(json!({"uuid":uuid,"id":"c:test.example","kind":"carbon","display_name":"Member","pfp_url":pfp_url,"org_id":id,"owner":uuid==&owner,"joined_at":now()}))?);
        }
        insert_org(&db, &org).await?;
        if !before.is_empty() {
            sqlx::query("INSERT INTO organization_logos(id,uploader_uuid,org_id,content_type,image_bytes,width,height,created_at) VALUES($1,'test',$2,'image/png','x',1,1,$3)")
                .bind(&picture).bind(&id).bind(now()).execute(&db).await?;
        }
        let untouched = saved(&db, &id).await?;

        // Shown with today's addresses, while the table keeps what it had.
        let client = server.client.with_token(&format!("live:{owner}"));
        let view = client.organization(&id).await?;
        assert_eq!(view["org"]["logo_url"], shown);
        let photo_of = |view: &Value, uuid: &str| {
            let members = view["members"].as_array().unwrap();
            members.iter().find(|m| m["uuid"] == uuid).unwrap()["pfp_url"].clone()
        };
        let shown_photo = format!("{}/v1/photos/one.png", server.app.config.accounts_url);
        assert_eq!(photo_of(&view, &owner), shown_photo);
        assert_eq!(photo_of(&view, &guest), elsewhere);
        assert_eq!(saved(&db, &id).await?, untouched);

        // A change of the name keeps the picture, the old link and the photos. The page may send
        // the logo link along, as an older or as this version showed it.
        for logo_url in [None, Some(&link), Some(&shown)] {
            let mut body = json!({"name":"Renamed"});
            if let Some(logo_url) = logo_url {
                body["logo_url"] = logo_url.as_str().into();
            }
            let view = update(&client, &id, body).await?;
            assert_eq!(view["org"]["logo_url"], shown);
            let state = saved(&db, &id).await?;
            if before.is_empty() {
                assert_eq!(state["logo_url"], external);
            } else {
                assert_eq!(older_version_finds(&state["logo_url"]), Some(&*picture));
                assert_eq!(pictures(&db, &id).await?, std::slice::from_ref(&picture));
            }
            assert_eq!(state["members"][&owner]["pfp_url"], photo);
            assert_eq!(state["members"][&guest]["pfp_url"], elsewhere);
        }

        // Accounts learns the new link, once, under a version it has not seen yet.
        for _ in 0..2 {
            logos::announce(&server.app).await.map_err(failed)?;
        }
        let queued: Vec<(String, i64)> = sqlx::query_as(
            "SELECT event_key,next_at FROM outbox WHERE org_id=$1 AND kind='projection'",
        )
        .bind(&id)
        .fetch_all(&db)
        .await?;
        if before.is_empty() {
            assert!(queued.is_empty());
        } else {
            assert_eq!(queued.len(), 1);
            assert!(queued[0].1 > now(), "older servers get time to stop");
            let state = saved(&db, &id).await?;
            let last = sent.lock().unwrap().last().unwrap().1["version"].clone();
            let mut tx = db.begin().await?;
            worker::send(
                &server.app,
                &mut tx,
                Some(&id),
                "projection",
                &json!({}),
                &queued[0].0,
            )
            .await
            .map_err(failed)?;
            tx.commit().await?;
            let (path, body) = sent.lock().unwrap().pop().unwrap();
            assert!(path.ends_with(&id), "{path}");
            assert_eq!(body["logo_url"], shown);
            assert_eq!(body["name"], "Renamed");
            assert!(body["version"].as_i64() > last.as_i64(), "{body} {last}");
            let mut after = saved(&db, &id).await?;
            assert_eq!(
                after["version"].as_i64(),
                state["version"].as_i64().map(|v| v + 1)
            );
            after["version"] = state["version"].clone();
            assert_eq!(after, state, "only the version counts on");
        }

        // A new upload is shown new, saved so that the older version knows it, and replaces the old.
        let uploaded: Value = reqwest::Client::new()
            .post(format!("{}/v1/logos", server.url))
            .bearer_auth(format!("live:{owner}"))
            .header("idempotency-key", uuid::Uuid::new_v4().to_string())
            .header("content-type", "image/png")
            .body(upload.clone())
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let fresh = uploaded["id"].as_str().unwrap().to_owned();
        assert_eq!(uploaded["logo_url"], format!("{new}{fresh}"));
        let view = update(&client, &id, json!({"logo_id":fresh})).await?;
        assert_eq!(view["org"]["logo_url"], format!("{new}{fresh}"));
        let state = saved(&db, &id).await?;
        assert_eq!(older_version_finds(&state["logo_url"]), Some(&*fresh));
        assert_eq!(pictures(&db, &id).await?, [fresh]);
    }
    Ok(())
}

#[tokio::test]
async fn wrong_input_gets_a_400_that_names_the_field() -> anyhow::Result<()> {
    let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
        return Ok(());
    };
    let db = PgPool::connect(&database).await?;
    sqlx::migrate!("../../migrations").run(&db).await?;
    // Accounts is only asked who is calling. Anything else would not end in a 400.
    let accounts = live_accounts().fallback(|| async { axum::http::StatusCode::BAD_GATEWAY });
    let server = serve(db.clone(), accounts).await?;
    let owner = uuid::Uuid::new_v4().to_string();
    let id = format!("wrong-{}", &owner[..8]);
    let logo = "https://images.example/logo.png";
    let mut org = Organization::new(id.clone(), "Right".into(), Some(logo.into()), now());
    org.members.insert(owner.clone(), serde_json::from_value(json!({"uuid":owner,"id":"c:test.example","kind":"carbon","display_name":"Owner","pfp_url":"","org_id":id,"owner":true,"joined_at":now()}))?);
    insert_org(&db, &org).await?;
    sqlx::query("INSERT INTO subscriptions(uuid,registered_at) VALUES($1,$2)")
        .bind(&owner)
        .bind(now())
        .execute(&db)
        .await?;
    let before = saved(&db, &id).await?;

    let silicon = json!({"action":"silicon_create","handle":"scout","display_name":"Scout"});
    let update = json!({});
    let create = json!({"org_id":format!("{id}-2"),"name":"New","handle":"owner"});
    let report = json!({"message":"It broke."});
    let (actions, patch) = (format!("orgs/{id}/actions"), format!("orgs/{id}"));
    let (actions, patch) = (actions.as_str(), patch.as_str());
    for (method, path, body, field, wrong) in [
        ("POST", actions, &silicon, "teams", json!("design")),
        ("POST", actions, &silicon, "team_admins", json!({"a":1})),
        ("POST", actions, &silicon, "admin", json!("yes")),
        ("POST", actions, &silicon, "manage_admins", json!(1)),
        (
            "POST",
            actions,
            &silicon,
            "settings",
            json!({"mode":"sometimes"}),
        ),
        ("POST", actions, &silicon, "settings", Value::Null),
        ("PATCH", patch, &update, "name", json!(5)),
        ("PATCH", patch, &update, "logo_url", json!(5)),
        ("POST", "orgs", &create, "logo_url", json!(5)),
        ("POST", "reports", &report, "pr", json!(5)),
        ("POST", "reports", &report, "message", json!("zero \0")),
    ] {
        let mut body = body.clone();
        body[field] = wrong;
        // Only a personal account creates organizations.
        let who = if path == "orgs" { "personal" } else { "live" };
        let answer = reqwest::Client::new()
            .request(method.parse()?, format!("{}/v1/{path}", server.url))
            .bearer_auth(format!("{who}:{owner}"))
            .header("Idempotency-Key", uuid::Uuid::new_v4().to_string())
            .json(&body)
            .send()
            .await?;
        assert_eq!(answer.status(), 400, "{path} {body}");
        let text = answer.text().await?;
        let named = text.contains(&format!("“{field}”")) || text.contains("U+0000");
        assert!(named, "{path} {body}: {text}");
    }
    assert_eq!(saved(&db, &id).await?, before);
    let asked = reqwest::get(format!("{}/v1/invites/%00", server.url)).await?;
    assert_eq!(asked.status(), 400);
    Ok(())
}

#[tokio::test]
async fn a_repeated_answer_is_the_same_and_holds_nothing_unknown() -> anyhow::Result<()> {
    let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
        return Ok(());
    };
    let db = PgPool::connect(&database).await?;
    sqlx::migrate!("../../migrations").run(&db).await?;
    let silicon = uuid::Uuid::new_v4().to_string();
    let account = json!({"uuid":silicon,"id":"si:scout.test","kind":"silicon","display_name":"Scout","pfp_url":"","new":1});
    let accounts = live_accounts().fallback(move |uri: axum::http::Uri| async move {
        Json(if uri.path().ends_with("/accounts") {
            json!({"account":account,"stk":"stk_of_a_test","slt":null,"new":1})
        } else {
            json!({})
        })
    });
    let server = serve(db.clone(), accounts).await?;
    let owner = uuid::Uuid::new_v4().to_string();
    let id = format!("twice-{}", &owner[..8]);
    let mut org = Organization::new(id.clone(), "Twice".into(), None, now());
    org.members.insert(owner.clone(), serde_json::from_value(json!({"uuid":owner,"id":"c:test.example","kind":"carbon","display_name":"Owner","pfp_url":"","org_id":id,"owner":true,"joined_at":now()}))?);
    insert_org(&db, &org).await?;

    let client = server.client.with_token(&format!("live:{owner}"));
    let key = uuid::Uuid::new_v4().to_string();
    let create = json!({"action":"silicon_create","handle":"scout","display_name":"Scout"});
    let first = client.action(&id, &create, &key).await?;
    assert_eq!(first["stk"], "stk_of_a_test");
    assert_eq!(first["account"]["uuid"], silicon.as_str());
    assert_eq!(first["account"].get("new"), None);
    for unknown in ["slt", "new"] {
        assert_eq!(first.get(unknown), None);
    }
    assert_eq!(client.action(&id, &create, &key).await?, first);
    Ok(())
}

/// Changes wait for Accounts with an open transaction, and need a second connection for a moment.
#[tokio::test]
async fn three_connections_are_enough_for_many_changes_at_once() -> anyhow::Result<()> {
    let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
        return Ok(());
    };
    let db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(3)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&database)
        .await?;
    sqlx::migrate!("../../migrations").run(&db).await?;
    // The listener keeps one of them, as in the real program.
    let _listener = sqlx::postgres::PgListener::connect_with(&db).await?;
    let accounts = live_accounts().fallback(|| async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        Json(json!({}))
    });
    let server = serve(db.clone(), accounts).await?;
    let owner = uuid::Uuid::new_v4().to_string();
    let client = server.client.with_token(&format!("live:{owner}"));
    let mut work = Vec::new();
    for _ in 0..12 {
        let picture = uuid::Uuid::new_v4().to_string();
        let id = format!("few-{}", &picture[..8]);
        let mut org = Organization::new(id.clone(), "Few".into(), None, now());
        org.members.insert(owner.clone(), serde_json::from_value(json!({"uuid":owner,"id":"c:test.example","kind":"carbon","display_name":"Owner","pfp_url":"","org_id":id,"owner":true,"joined_at":now()}))?);
        insert_org(&db, &org).await?;
        sqlx::query("INSERT INTO organization_logos(id,uploader_uuid,content_type,image_bytes,width,height,created_at) VALUES($1,$2,'image/png','x',1,1,$3)")
            .bind(&picture).bind(&owner).bind(now()).execute(&db).await?;
        let client = client.clone();
        work.push(tokio::spawn(async move {
            let key = uuid::Uuid::new_v4().to_string();
            let change = json!({"action":"update","logo_id":picture});
            let changed = client.action(&id, &change, &key).await?;
            let read = client.organization(&id).await?;
            assert_eq!(changed["org"]["logo_url"], read["org"]["logo_url"]);
            anyhow::Ok(())
        }));
    }
    for done in work {
        done.await??;
    }
    Ok(())
}

#[tokio::test]
async fn ten_servers_ask_accounts_for_events_as_often_as_one() -> anyhow::Result<()> {
    let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
        return Ok(());
    };
    let db = PgPool::connect(&database).await?;
    sqlx::migrate!("../../migrations").run(&db).await?;
    let id = format!("ev-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    insert_org(
        &db,
        &Organization::new(id.clone(), "Events".into(), None, now()),
    )
    .await?;
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (count, org) = (asked.clone(), id.clone());
    let accounts = Router::new().fallback(move || {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let event = json!({"event_id":format!("event-{org}"),"org_id":org,"account_uuid":"someone","kind":"account.signed_in","cursor":chrono::Utc::now().timestamp_micros()});
        async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            Json(json!({"items":[event]}))
        }
    });
    let server = serve(db.clone(), accounts).await?;
    let round = async || -> anyhow::Result<()> {
        let servers = (0..10).map(|_| worker::ingest(&server.app));
        for result in futures_util::future::join_all(servers).await {
            result.map_err(|e| anyhow::anyhow!("{:?}", e.0))?;
        }
        Ok(())
    };
    round().await?;
    round().await?;
    let times = || asked.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        times(),
        1,
        "the second round came before two seconds passed"
    );
    tokio::time::sleep(Duration::from_millis(2100)).await;
    round().await?;
    assert_eq!(times(), 2);
    let logged: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE org_id=$1")
        .bind(&id)
        .fetch_one(&db)
        .await?;
    assert_eq!(logged, 1);
    Ok(())
}

#[tokio::test]
async fn a_ticket_opens_one_live_view_for_one_member_from_our_own_site() -> anyhow::Result<()> {
    let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
        return Ok(());
    };
    let db = PgPool::connect(&database).await?;
    sqlx::migrate!("../../migrations").run(&db).await?;
    let server = serve(db.clone(), live_accounts()).await?;
    let owner = uuid::Uuid::new_v4().to_string();
    let id = format!("live-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let mut org = Organization::new(id.clone(), "Live".into(), None, now());
    org.members.insert(owner.clone(), serde_json::from_value(json!({"uuid":owner,"id":"c:test.example","kind":"carbon","display_name":"Owner","pfp_url":"","org_id":id,"owner":true,"joined_at":now()}))?);
    insert_org(&db, &org).await?;
    let http = reqwest::Client::new();
    let ask = async |token: Option<String>| -> anyhow::Result<(u16, Value)> {
        let mut request = http.post(format!("{}/v1/orgs/{id}/events/tickets", server.url));
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let response = request.send().await?;
        Ok((response.status().as_u16(), response.json().await?))
    };
    let ticket = async || -> anyhow::Result<String> {
        let (status, body) = ask(Some(format!("live:{owner}"))).await?;
        assert_eq!(status, 201, "{body}");
        let url = body["url"].as_str().unwrap();
        let start = format!("http://127.0.0.1:8660/v1/orgs/{id}/events?ticket=");
        let ticket = url.strip_prefix(&start).unwrap();
        assert!(ticket.len() >= 43 && !url.contains(&owner));
        Ok(ticket.into())
    };
    let open = async |org: &str, ticket: &str, origin: &str| -> anyhow::Result<(u16, Value)> {
        let response = http
            .get(format!(
                "{}/v1/orgs/{org}/events?ticket={ticket}",
                server.url
            ))
            .header("origin", origin)
            .send()
            .await?;
        let status = response.status().as_u16();
        Ok((
            status,
            response.json::<Value>().await?["error"]["code"].clone(),
        ))
    };
    assert_eq!(ask(None).await?.0, 401);
    assert_eq!(ask(Some("other".into())).await?.0, 401);
    let stranger = ask(Some(format!("live:{}", uuid::Uuid::new_v4()))).await?.0;
    assert!(matches!(stranger, 403 | 404), "{stranger}");

    let site = server.app.config.public_url.clone();
    let refused = (401, json!("invalid_ticket"));
    let first = ticket().await?;
    assert_eq!(
        open(&id, &first, "https://elsewhere.example").await?,
        refused
    );
    assert_eq!(open("another-org", &first, &site).await?, refused);
    // Accepted: it gets as far as Ting, which this test does not run.
    assert_eq!(open(&id, &first, &site).await?.0, 503);
    assert_eq!(
        open(&id, &first, &site).await?,
        refused,
        "a ticket works once"
    );
    let late = ticket().await?;
    sqlx::query("UPDATE live_tickets SET expires_at=$1 WHERE org_id=$2")
        .bind(now())
        .bind(&id)
        .execute(&db)
        .await?;
    assert_eq!(open(&id, &late, &site).await?, refused);
    // The database never holds a usable ticket or a readable sign-in.
    let fresh = ticket().await?;
    let (digest, token): (Vec<u8>, String) =
        sqlx::query_as("SELECT digest,token_cipher FROM live_tickets WHERE org_id=$1")
            .bind(&id)
            .fetch_one(&db)
            .await?;
    assert_eq!(digest, Sha256::digest(&fresh).to_vec());
    assert!(!token.contains(&owner));
    Ok(())
}

#[tokio::test]
async fn the_log_reads_newest_first_and_still_oldest_first() -> anyhow::Result<()> {
    let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
        return Ok(());
    };
    let db = PgPool::connect(&database).await?;
    sqlx::migrate!("../../migrations").run(&db).await?;
    let owner = uuid::Uuid::new_v4().to_string();
    let server = serve(db.clone(), live_accounts()).await?;
    let id = format!("log-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let mut org = Organization::new(id.clone(), "Log".into(), None, now());
    org.members.insert(owner.clone(), serde_json::from_value(json!({"uuid":owner,"id":"c:test.example","kind":"carbon","display_name":"Owner","pfp_url":"","org_id":id,"owner":true,"joined_at":now()}))?);
    sqlx::query(
        "INSERT INTO organizations(org_id,state,created_at,updated_at) VALUES($1,$2,$3,$3)",
    )
    .bind(&id)
    .bind(serde_json::to_value(&org)?)
    .bind(now())
    .execute(&db)
    .await?;
    for i in 0..5 {
        sqlx::query("INSERT INTO audit_events(org_id,event_key,occurred_at,kind,actor,data) VALUES($1,$2,$3,$4,$5,'{}')")
            .bind(&id)
            .bind(format!("{id}:{i}"))
            .bind(now() + i)
            .bind(if i == 0 { "org.created" } else { "team.created" })
            .bind(&owner)
            .execute(&db)
            .await?;
    }
    let read = async |token: String, query: String| -> anyhow::Result<(u16, Value)> {
        let r = reqwest::Client::new()
            .get(format!("{}/v1/orgs/{id}/logs?{query}", server.url))
            .bearer_auth(token)
            .send()
            .await?;
        Ok((r.status().as_u16(), r.json().await?))
    };
    let live = || format!("live:{owner}");
    let ids = |page: &Value| -> Vec<i64> {
        page["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_i64().unwrap())
            .collect()
    };
    let (_, oldest) = read(live(), "limit=10".into()).await?;
    let ascending = ids(&oldest);
    assert_eq!(ascending.len(), 5);
    assert!(ascending.is_sorted());
    assert_eq!(oldest["has_more"], false);

    let mut newest = Vec::new();
    let mut before = String::new();
    loop {
        let (_, page) = read(live(), format!("order=desc&limit=2{before}")).await?;
        newest.extend(ids(&page));
        if page["has_more"] != true {
            break;
        }
        before = format!("&before={}", page["next_cursor"]);
    }
    assert!(newest.iter().eq(ascending.iter().rev()));

    let (_, page) = read(live(), format!("after={}&limit=2", ascending[1])).await?;
    assert_eq!(ids(&page), ascending[2..4]);
    assert_eq!(page["has_more"], true);
    // A filter looks past the rows it drops: the only match is the oldest row.
    let (_, page) = read(live(), "order=desc&limit=1&kind=org.".into()).await?;
    assert_eq!(ids(&page), ascending[..1]);
    // An inactive token is refused though the profile was read beside it.
    let (status, refused) = read("ended".into(), String::new()).await?;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (401, &json!("invalid_access_token"))
    );
    Ok(())
}

/// Two organizations with the same people and the same changes. In one of them there is also a vote.
struct Twin {
    url: String,
    id: String,
    /// What is different by chance in every organization, and one name for it in both.
    names: Vec<(String, String)>,
}
impl Twin {
    async fn call(&self, who: &str, path: &str, body: Option<Value>) -> anyhow::Result<String> {
        let http = reqwest::Client::new();
        let request = match body {
            Some(body) => http
                .post(format!("{}{path}", self.url))
                .header("idempotency-key", uuid::Uuid::new_v4().to_string())
                .json(&body),
            None => http.get(format!("{}{path}", self.url)),
        };
        let answer = request.bearer_auth(who).send().await?;
        let (status, text) = (answer.status(), answer.text().await?);
        anyhow::ensure!(status == 200, "{path}: {status} {text}");
        Ok(text)
    }
    async fn act(&mut self, who: &str, body: Value) -> anyhow::Result<Value> {
        let name = body["name"].as_str().unwrap_or("vote").to_owned();
        let path = format!("/v1/orgs/{}/actions", self.id);
        let text = self.call(&format!("live:{who}"), &path, Some(body)).await?;
        let answer: Value = serde_json::from_str(&text)?;
        for made in ["team", "vote"] {
            if let Some(id) = answer[made].as_str() {
                self.names.push((id.into(), name.clone()));
            }
        }
        Ok(answer)
    }
    fn name(&self, mut text: String) -> String {
        for (id, name) in &self.names {
            text = text.replace(id, name);
        }
        text
    }
    /// The same text for both, as long as there is nothing in it that only one of them has.
    fn compare(&self, value: &mut Value, rows: &[i64]) {
        let place = |id: i64| match rows.iter().position(|r| *r == id) {
            Some(place) => json!(format!("row {place}")),
            None if id == 0 => json!("start"),
            None => json!(format!("{id} is not in the log")),
        };
        match value {
            Value::Object(fields) => {
                for (key, value) in fields.iter_mut() {
                    match (key.as_str(), value.as_i64()) {
                        ("id" | "next_cursor", Some(id)) => *value = place(id),
                        (key, Some(_)) if key.ends_with("_at") => *value = json!("a time"),
                        _ => self.compare(value, rows),
                    }
                }
            }
            Value::Array(values) => {
                values.iter_mut().for_each(|v| self.compare(v, rows));
                // Teams come in the order of their ids.
                if values
                    .iter()
                    .all(|v| v["name"].is_string() || v.is_string())
                {
                    values.sort_by_key(|v| (v["name"].to_string(), v.to_string()));
                }
            }
            Value::String(text) => *text = self.name(std::mem::take(text)),
            _ => {}
        }
    }
    async fn log(&self, who: &str, query: &str) -> anyhow::Result<Value> {
        let path = format!("/v1/orgs/{}/logs?{query}", self.id);
        Ok(serde_json::from_str(
            &self.call(&format!("live:{who}"), &path, None).await?,
        )?)
    }
    async fn kinds(&self, who: &str) -> anyhow::Result<Vec<String>> {
        let log = self.log(who, "").await?;
        let kinds = log["events"].as_array().unwrap().iter();
        Ok(kinds.map(|e| e["kind"].as_str().unwrap().into()).collect())
    }
    /// All that this person can read, by every way there is.
    async fn all(&self, who: &str, peer: &str) -> anyhow::Result<Vec<(String, Value)>> {
        let log = self.log(who, "").await?;
        let rows: Vec<i64> = log["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_i64().unwrap())
            .collect();
        let team = &self.names[1].0;
        let mut seen = Vec::new();
        for (what, token, path) in [
            ("organization", "live", format!("/v1/orgs/{}", self.id)),
            (
                "for an app",
                "briefcase",
                format!("/v1/integrations/briefcase/orgs/{}", self.id),
            ),
        ] {
            let text = self.call(&format!("{token}:{who}"), &path, None).await?;
            let mut view = serde_json::from_str(&text)?;
            self.compare(&mut view, &rows);
            seen.push((what.into(), view));
        }
        let middle = rows[rows.len() / 2];
        let last = rows[rows.len() - 1];
        for order in ["", "&order=desc"] {
            for page in ["", "&limit=1", "&limit=2"] {
                for (what, filter) in [
                    ("", String::new()),
                    ("votes", "&kind=vote".into()),
                    ("teams", "&kind=team".into()),
                    ("an app", "&app=write".into()),
                    ("since ever", "&from=0".into()),
                    ("before ever", "&to=0".into()),
                    ("own", format!("&member={who}")),
                    ("of a peer", format!("&member={peer}")),
                    ("of a team", format!("&team={team}")),
                    (
                        "from the middle",
                        format!("&after={middle}&before={middle}"),
                    ),
                    ("from the end", format!("&after={last}&before={}", last + 1)),
                ] {
                    let query = format!("{order}{page}{filter}");
                    let mut log = self.log(who, &query).await?;
                    self.compare(&mut log, &rows);
                    seen.push((format!("log {order}{page} {what}"), log));
                    let path = format!("/v1/orgs/{}/logs?format=csv{query}", self.id);
                    let csv = self.call(&format!("live:{who}"), &path, None).await?;
                    // The number and the time of a row are the first two columns.
                    let lines: Vec<_> = csv
                        .lines()
                        .map(|l| self.name(l.splitn(3, ',').last().unwrap().into()))
                        .collect();
                    seen.push((format!("csv {order}{page} {what}"), json!(lines)));
                }
            }
        }
        Ok(seen)
    }
}

/// The rule for ownership votes in docs/model.md, for every way to read an organization.
#[tokio::test]
async fn an_open_vote_is_read_by_the_other_owners_only() -> anyhow::Result<()> {
    let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
        return Ok(());
    };
    let db = PgPool::connect(&database).await?;
    sqlx::migrate!("../../migrations").run(&db).await?;
    let accounts = live_accounts().route("/v1/userinfo", get(|headers: HeaderMap| async move {
        let token = bearer(&headers).unwrap_or_default();
        let (app, uuid) = token.split_once(':').unwrap_or(("wrong", ""));
        Json(json!({"uuid":uuid,"sub":uuid,"kind":"carbon","id":"c:test.example","membership_id":format!("{app}:{uuid}")}))
    })).route(
        "/v1/internal/organizations/{org}/accounts/{uuid}/policy",
        axum::routing::put(|| async { Json(json!({})) }),
    );
    let server = serve(db.clone(), accounts).await?;
    let people: Vec<String> = (0..5).map(|_| uuid::Uuid::new_v4().to_string()).collect();
    let [ann, ben, cas, target, lead] = &people[..] else {
        unreachable!()
    };
    let mut twins = Vec::new();
    for _ in 0..2 {
        let id = format!("twin-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        let mut org = Organization::new(id.clone(), "Twin".into(), None, now());
        for person in &people {
            org.members.insert(person.clone(), serde_json::from_value(json!({"uuid":person,"id":"c:test.example","kind":"carbon","display_name":"Test","pfp_url":"","org_id":id,"owner":person!=lead,"joined_at":now()}))?);
        }
        insert_org(&db, &org).await?;
        let mut twin = Twin {
            url: server.url.clone(),
            names: vec![(id.clone(), "the organization".into())],
            id,
        };
        let team = twin
            .act(ann, json!({"action":"team_create","name":"Design"}))
            .await?["team"]
            .clone();
        for person in [lead, target] {
            twin.act(
                ann,
                json!({"action":"team_member_add","team":team,"member":person}),
            )
            .await?;
        }
        twin.act(
            ann,
            json!({"action":"team_admin_set","team":team,"member":lead,"admin":true}),
        )
        .await?;
        twins.push(twin);
    }
    // What decides whether a live view is told to read again.
    let digest = async |twin: &Twin, who: &str| -> anyhow::Result<Vec<u8>> {
        let wrong = |e: ApiError| anyhow::anyhow!("{:?}", e.0);
        let account =
            json!({"uuid":who,"id":"c:test.example","kind":"carbon","display_name":"Test"});
        let actor = Actor {
            account: parse_account(&account).map_err(wrong)?,
            token: format!("live:{who}"),
        };
        live::snapshot(&server.app, &twin.id, &actor)
            .await
            .map_err(wrong)
    };
    let mut round = 0;
    let mut same = async |twins: &mut [Twin], when: &str| -> anyhow::Result<()> {
        // First as it is, then after a change by the target, who also reads the answer to it.
        for change in [false, true] {
            if change {
                round += 1;
                let mut answers = Vec::new();
                for twin in twins.iter_mut() {
                    let mut answer = twin
                        .act(
                            target,
                            json!({"action":"team_create","name":format!("Team {round}")}),
                        )
                        .await?;
                    twin.compare(&mut answer, &[]);
                    answers.push(answer);
                }
                assert_eq!(answers[0], answers[1], "answer to the target {when}");
            }
            let (with, without) = (
                twins[0].all(target, ann).await?,
                twins[1].all(target, ann).await?,
            );
            for (a, b) in with.iter().zip(&without) {
                assert_eq!(a, b, "{when}, changed: {change}");
            }
            assert_eq!(with.len(), without.len());
        }
        Ok(())
    };
    same(&mut twins, "before the vote").await?;

    let quiet = digest(&twins[0], target).await?;
    let others = digest(&twins[0], ben).await?;
    let vote = twins[0]
        .act(ann, json!({"action":"vote_start","member":target}))
        .await?["vote"]
        .clone();
    assert_eq!(
        digest(&twins[0], target).await?,
        quiet,
        "live view of the target"
    );
    assert_ne!(
        digest(&twins[0], ben).await?,
        others,
        "live view of another owner"
    );
    same(&mut twins, "after the start").await?;

    let quiet = digest(&twins[0], target).await?;
    twins[0]
        .act(ben, json!({"action":"vote_cast","vote":vote,"yes":true}))
        .await?;
    assert_eq!(
        digest(&twins[0], target).await?,
        quiet,
        "live view of the target"
    );
    same(&mut twins, "after a cast").await?;
    // The other owners and the admin of the target's team still see it.
    for who in [ann, ben, cas, lead] {
        let kinds = twins[0].kinds(who).await?;
        for kind in ["vote.started", "vote.cast"] {
            assert!(
                kinds.iter().any(|k| k == kind),
                "{kind} for {who}: {kinds:?}"
            );
        }
    }
    let votes = async |who: &str| -> anyhow::Result<Value> {
        let path = format!("/v1/orgs/{}", twins[0].id);
        let view: Value =
            serde_json::from_str(&twins[0].call(&format!("live:{who}"), &path, None).await?)?;
        Ok(view["votes"].clone())
    };
    assert_eq!(votes(ben).await?[0]["id"], vote);
    assert_eq!(votes(target).await?, json!([]));

    // Once it has ended, the target sees all of it, and the version counts again.
    let quiet = digest(&twins[0], target).await?;
    twins[0]
        .act(cas, json!({"action":"vote_cast","vote":vote,"yes":false}))
        .await?;
    assert_ne!(digest(&twins[0], target).await?, quiet);
    let kinds = twins[0].kinds(target).await?;
    let about: Vec<_> = kinds.iter().filter(|k| k.starts_with("vote.")).collect();
    assert_eq!(
        about,
        ["vote.started", "vote.cast", "vote.cast", "vote.failed"]
    );
    let newest = twins[0].log(target, "order=desc&limit=1").await?;
    assert_eq!(
        (&newest["events"][0]["kind"], &newest["has_more"]),
        (&json!("vote.failed"), &json!(true))
    );
    let versions = [
        saved(&db, &twins[0].id).await?,
        saved(&db, &twins[1].id).await?,
    ]
    .map(|s| s["version"].as_i64().unwrap());
    assert_eq!(versions[0], versions[1] + 1);

    // An entry about a vote that the organization does not know yet waits until it is known.
    let before = twins[0].kinds(target).await?;
    for (i, data) in [json!({"vote":"not known"}), json!({"vote":""}), json!({})]
        .iter()
        .enumerate()
    {
        sqlx::query("INSERT INTO audit_events(org_id,event_key,occurred_at,kind,actor,member,data,hidden_from) VALUES($1,$2,$3,'vote.started',$4,$5,$6,$5)")
            .bind(&twins[0].id)
            .bind(format!("{}:unknown:{i}", twins[0].id))
            .bind(now())
            .bind(ann)
            .bind(target)
            .bind(data)
            .execute(&db)
            .await?;
    }
    assert_eq!(twins[0].kinds(target).await?, before);
    assert_eq!(twins[0].kinds(ben).await?.len(), before.len() + 3);
    let newest = twins[0].log(target, "order=desc&limit=1").await?;
    assert_eq!(newest["events"][0]["kind"], "vote.failed");
    Ok(())
}
