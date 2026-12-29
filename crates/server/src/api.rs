use super::*;
use crate::live::log_of_member;
use std::collections::BTreeSet;
pub fn routes() -> Router<App> {
    Router::new()
        .route("/v1/me", get(me))
        .route("/v1/orgs", get(me).post(create))
        .route("/v1/creations/status", get(creation_status))
        .route("/v1/orgs/availability/{org}", get(available))
        .route("/v1/orgs/{org}", get(show).patch(update))
        .route("/v1/orgs/{org}/actions", post(action))
        .route("/v1/orgs/{org}/logs", get(logs))
        .route("/v1/orgs/{org}/publishing-policy", get(publishing_policy))
        .route("/v1/invites/{id}", get(invite))
        .route("/v1/invites/{id}/{answer}", post(sessions::answer_invite))
        .route("/v1/apps", get(apps))
        .route("/v1/reports", post(report))
}
/// Sign-in for whoever keeps their own tokens. Our site uses `sessions` instead.
pub fn tokens() -> Router<App> {
    Router::new().route("/v1/auth/{kind}", post(auth))
}
pub(super) async fn lock_operation(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: &str,
) -> ApiResult<Option<String>> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    let result: Option<String> =
        sqlx::query_scalar("SELECT response_cipher FROM operations WHERE operation_id=$1")
            .bind(id)
            .fetch_one(&mut **tx)
            .await?;
    Ok(result)
}
async fn auth(
    State(app): State<App>,
    Path(kind): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let key = key(&headers)?;
    if kind == "logout" {
        let token = bearer(&headers).ok_or_else(|| {
            DomainError::new(
                401,
                "authentication_required",
                "Supply the session token to sign out.",
                "Use your current Organizations session.",
            )
        })?;
        app.app().revoke(&token).await?;
        return Ok(Json(json!({"signed_out":true})));
    }
    let secret = match kind.as_str() {
        "slt" => field(&body, "slt")?,
        "code" => field(&body, "code")?,
        "refresh" => field(&body, "refresh_token")?,
        _ => return Err(DomainError::missing("Authentication route not found.").into()),
    };
    let credential_scope = format!("auth:{kind}:{:x}", Sha256::digest(secret));
    let op = operation(
        &app,
        &credential_scope,
        &key,
        &format!("auth/{kind}"),
        &body,
    )
    .await?;
    if let Some(r) = op.response {
        validate_token_replay(&app, &r).await?;
        return Ok(Json(r));
    }
    let mut tx = app.begin_long().await?;
    if let Some(r) = lock_operation(&mut tx, &op.id).await? {
        let r = app.unseal(&r)?;
        validate_token_replay(&app, &r).await?;
        return Ok(Json(r));
    }
    let result = match kind.as_str() {
        "slt" => app.app().exchange_slt_with_key(secret, &op.id).await?,
        "code" => {
            app.app()
                .exchange_code_with_key(
                    secret,
                    field(&body, "redirect_uri")?,
                    optional_text(&body, "code_verifier")?,
                    &op.id,
                )
                .await?
        }
        "refresh" => app.app().refresh_with_key(secret, &key).await?,
        _ => unreachable!(),
    };
    let result = serde_json::to_value(result).map_err(internal)?;
    finish(&app, &mut tx, &op.id, &result).await?;
    tx.commit().await?;
    Ok(Json(result))
}
async fn validate_token_replay(app: &App, response: &Value) -> ApiResult<()> {
    let token = response["access_token"]
        .as_str()
        .ok_or_else(|| internal("Cached authentication result has no access token."))?;
    if let Err(e) = verified_account(app, token).await {
        if e.0.status != 401 {
            return Err(e);
        }
        return Err(DomainError::new(401,"invalid_grant","The recovered sign-in is no longer active. Its original expiry and revocation still apply.","Start a fresh sign-in; the original grant cannot create another session.").into());
    }
    Ok(())
}
async fn me(State(app): State<App>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let token = bearer(&headers).unwrap_or_default();
    let accounts = app.app();
    // Read beside the sign-in check, whose refusal comes first.
    let (a, linked) = tokio::try_join!(actor(&app, &headers), async {
        Ok(accounts.organization_linked_accounts(&token).await)
    })?;
    let linked = linked?;
    let invited_ids: BTreeSet<String> = linked["invitation_ids"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    let list = linked
        .get("accounts")
        .and_then(Value::as_array)
        .or_else(|| linked.as_array())
        .cloned()
        .unwrap_or_default();
    let mut ids: BTreeSet<String> = list
        .iter()
        .filter_map(|x| x["uuid"].as_str().map(str::to_owned))
        .collect();
    ids.insert(a.account.uuid.clone());
    let mut organizations = Vec::new();
    // Narrow to this caller's orgs in SQL; the loop below remains the authority.
    let mut targets = vec![a.account.id.to_ascii_lowercase()];
    targets.extend(a.account.email.as_ref().map(|e| e.to_ascii_lowercase()));
    let states: Vec<Value> = sqlx::query_scalar("SELECT state FROM organizations o WHERE state->'members' ?| $1 OR EXISTS(SELECT 1 FROM invitations i WHERE i.org_id=o.org_id AND i.status='pending' AND i.expires_at>$2 AND (i.id=ANY($3) OR i.target=ANY($4) OR o.state->'invites'->i.id->>'target_uuid'=ANY($1))) ORDER BY org_id")
        .bind(ids.iter().collect::<Vec<_>>())
        .bind(now())
        .bind(invited_ids.iter().collect::<Vec<_>>())
        .bind(&targets)
        .fetch_all(&app.db)
        .await?;
    let mut invites = Vec::new();
    for state in states {
        let org = links::open(&app, state)?;
        for m in org
            .members
            .values()
            .filter(|m| m.removed_at.is_none() && ids.contains(&m.account.uuid))
        {
            organizations.push(json!({"org_id":org.org_id,"name":org.name,"logo_url":org.logo_url,"work_account":m.account,"owner":m.owner,"admin":org.capabilities(&m.account.uuid).admin}));
        }
        for i in org
            .invites
            .values()
            .filter(|i| i.status == "pending" && i.expires_at > now())
        {
            if invited_ids.contains(&i.id)
                || i.target_uuid
                    .as_ref()
                    .is_some_and(|uuid| ids.contains(uuid))
                || i.target.eq_ignore_ascii_case(&a.account.id)
                || a.account
                    .email
                    .as_ref()
                    .is_some_and(|e| e.eq_ignore_ascii_case(&i.target))
            {
                invites.push(json!({"id":i.id,"org_id":org.org_id,"org_name":org.name,"handle":i.handle,"expires_at":i.expires_at,"acceptance_url":i.acceptance_url}));
            }
        }
    }
    Ok(Json(
        json!({"account":a.account,"organizations":organizations,"invites":invites}),
    ))
}
async fn creation_status(
    State(app): State<App>,
    headers: HeaderMap,
    Query(query): Query<BTreeMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let a = actor(&app, &headers).await?;
    let key = query
        .get("key")
        .filter(|k| !k.is_empty() && k.len() <= 200)
        .ok_or_else(|| DomainError::invalid("Supply the original creation key."))?;
    let row: Option<(String,String)> = sqlx::query_as("SELECT r.org_id,o.status FROM operations o JOIN organization_reservations r ON r.operation_id=o.operation_id WHERE o.actor=$1 AND o.key=$2")
        .bind(&a.account.uuid).bind(key).fetch_optional(&app.db).await?;
    Ok(Json(match row {
        Some((org_id, status)) => {
            json!({"status":if status=="done" {"complete"} else {"pending"},"org_id":org_id})
        }
        None => json!({"status":"none"}),
    }))
}
async fn available(State(app): State<App>, Path(org): Path<String>) -> ApiResult<Json<Value>> {
    let org = match handle(&org) {
        Ok(x) => x,
        Err(_) => return Ok(Json(json!({"available":false}))),
    };
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM organizations WHERE org_id=$1 UNION ALL SELECT 1 FROM organization_reservations WHERE org_id=$1)")
            .bind(org)
            .fetch_one(&app.db)
            .await?;
    Ok(Json(json!({"available":!exists})))
}
async fn show(
    State(app): State<App>,
    Path(org): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let a = actor(&app, &headers).await?;
    let org = load(&app, &handle(&org)?).await?;
    Ok(Json(org.visible(&a.account.uuid)?))
}
async fn publishing_policy(
    State(app): State<App>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let a = actor(&app, &headers).await?;
    let org = load(&app, &handle(&id)?).await?;
    integrations::policy_view(&org, &a.account.uuid)
}
async fn create(
    State(app): State<App>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let a = actor(&app, &headers).await?;
    if a.account.org_id.is_some() || a.account.id.contains('.') {
        return Err(DomainError::forbidden("Create an organization from a personal account. Select your personal account in Accounts first.").into());
    }
    let key = key(&headers)?;
    let op = operation(&app, &a.account.uuid, &key, "orgs/create", &body).await?;
    if let Some(r) = op.response {
        worker::drain_authority(&app, &op.id).await?;
        validate_creator_receipt(&app, &a, &r).await?;
        return Ok(Json(r));
    }
    let id = handle(field(&body, "org_id")?)?;
    let name = name(field(&body, "name")?)?;
    let h = handle(field(&body, "handle")?)?;
    // Validate external URLs before reserving a permanent organization ID.
    if body.get("logo_id").is_none() {
        logo_url(optional_text(&body, "logo_url")?)?;
    }
    let mut tx = app.begin_long().await?;
    if let Some(r) = lock_operation(&mut tx, &op.id).await? {
        tx.commit().await?;
        worker::drain_authority(&app, &op.id).await?;
        let result = app.unseal(&r)?;
        validate_creator_receipt(&app, &a, &result).await?;
        return Ok(Json(result));
    }
    let logo = logos::resolve(&app, &mut tx, &a.account.uuid, &body, None, None, &op.id)
        .await?
        .flatten();
    sqlx::query("INSERT INTO organization_reservations(org_id,operation_id,creator_uuid,created_at) SELECT $1,$2,$3,$4 WHERE NOT EXISTS(SELECT 1 FROM organizations WHERE org_id=$1) ON CONFLICT(org_id) DO NOTHING").bind(&id).bind(&op.id).bind(&a.account.uuid).bind(now()).execute(&app.db).await?;
    let reservation: Option<(String, String)> = sqlx::query_as(
        "SELECT operation_id,creator_uuid FROM organization_reservations WHERE org_id=$1",
    )
    .bind(&id)
    .fetch_optional(&app.db)
    .await?;
    if reservation
        .as_ref()
        .is_none_or(|(operation, creator)| operation != &op.id || creator != &a.account.uuid)
    {
        return Err(DomainError::conflict("This org ID is already in use or reserved by a pending creation. Resume a pending creation with its original idempotency key.").into());
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("org:{id}"))
        .execute(&mut **tx)
        .await?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM organizations WHERE org_id=$1)")
            .bind(&id)
            .fetch_one(&mut **tx)
            .await?;
    if exists {
        return Err(DomainError::conflict("This org ID is already in use.").into());
    }
    logos::reserve(&app, &body, &op.id).await?;
    let mut org = Organization::new(id.clone(), name.clone(), logo.clone(), now());
    app.app()
        .organization_upsert(
            &id,
            &json!({"name":name,"logo_url":logo,"version":1}),
            &format!("{}:projection", op.id),
        )
        .await?;
    let account_body=prepared(&app,&op.id,"creator",&json!({"operation_id":op.id,"kind":a.account.kind,"handle":h,"display_name":a.account.display_name,"actor_token":a.token,"link_to_actor":true,"initial_policy":initial_policy(&org,&Access::default(),&BTreeSet::new())?})).await?;
    let account_result = app
        .app()
        .organization_create_account(&id, &account_body, &format!("{}:account", op.id))
        .await?;
    let work = parse_account(&account_result)?;
    org.members.insert(
        work.uuid.clone(),
        Member {
            account: work.clone(),
            owner: true,
            admin: false,
            manage_admins: false,
            settings: Access::default(),
            joined_at: now(),
            removed_at: None,
        },
    );
    org.version = 1;
    sqlx::query(
        "INSERT INTO organizations(org_id,state,created_at,updated_at) VALUES($1,$2,$3,$3)",
    )
    .bind(&id)
    .bind(links::close(&app, &org, None)?)
    .bind(now())
    .execute(&mut **tx)
    .await?;
    logos::attach(&app, &mut tx, &org).await?;
    let mut outcome = Outcome::default();
    outcome.event(
        "org.created",
        &work.uuid,
        Some(&work.uuid),
        None,
        json!({"name":org.name}),
    );
    outcome.notify("role.changed", &work.uuid, json!({"owner":true}));
    effects(&mut tx, &org, &outcome, &op.id).await?;
    let mut result = json!({"org":org,"work_account":work,"switch_account_required":true});
    if let Some(stk) = account_result.get("stk") {
        result["stk"] = stk.clone();
    }
    finish(&app, &mut tx, &op.id, &result).await?;
    tx.commit().await?;
    Ok(Json(result))
}
async fn validate_creator_receipt(app: &App, actor: &Actor, receipt: &Value) -> ApiResult<()> {
    if receipt.get("stk").is_some_and(|v| !v.is_null()) {
        let org = load(app, field(&receipt["org"], "org_id")?).await?;
        let work_uuid = field(&receipt["work_account"], "uuid")?;
        let linked = app.app().organization_linked_accounts(&actor.token).await?;
        let still_linked = linked["accounts"]
            .as_array()
            .is_some_and(|accounts| accounts.iter().any(|account| account["uuid"] == work_uuid));
        if !still_linked || !org.capabilities(work_uuid).admin {
            return Err(DomainError::forbidden("You no longer have permission to retrieve this organization's creator Silicon credential.").into());
        }
    }
    Ok(())
}
async fn update(
    State(app): State<App>,
    Path(org): Path<String>,
    headers: HeaderMap,
    Json(mut body): Json<Value>,
) -> ApiResult<Json<Value>> {
    if !body.is_object() {
        return Err(DomainError::invalid("Supply a JSON object.").into());
    }
    body["action"] = "update".into();
    action(State(app), Path(org), headers, Json(body)).await
}
async fn action(
    State(app): State<App>,
    Path(org_id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let a = actor(&app, &headers).await?;
    action_as(app, org_id, headers, body, a, None).await
}

/// Shared mutation path: integrations supply an independently verified actor,
/// then use the same locking, current permissions, recovery and audit logic.
pub(super) async fn action_as(
    app: App,
    org_id: String,
    headers: HeaderMap,
    body: Value,
    a: Actor,
    integration_app: Option<&str>,
) -> ApiResult<Json<Value>> {
    let org_id = handle(&org_id)?;
    let action = field(&body, "action")?;
    // Reject unauthorized updates before creating durable operation metadata.
    // Recheck after locking the org below because roles can change meanwhile.
    if action == "update"
        && !load(&app, &org_id)
            .await?
            .capabilities(&a.account.uuid)
            .admin
    {
        return Err(
            DomainError::forbidden("Only owners and admins can change the organization.").into(),
        );
    }
    let key = key(&headers)?;
    let op = operation(
        &app,
        &a.account.uuid,
        &key,
        &format!("orgs/{org_id}/actions"),
        &body,
    )
    .await?;
    if let Some(r) = op.response {
        worker::drain_authority(&app, &op.id).await?;
        return Ok(Json(
            replay_action(&app, &org_id, &a.account.uuid, &body, r, integration_app).await?,
        ));
    }
    let mut tx = app.begin_long().await?;
    if let Some(r) = lock_operation(&mut tx, &op.id).await? {
        tx.commit().await?;
        worker::drain_authority(&app, &op.id).await?;
        return Ok(Json(
            replay_action(
                &app,
                &org_id,
                &a.account.uuid,
                &body,
                app.unseal(&r)?,
                integration_app,
            )
            .await?,
        ));
    }
    let mut org = locked(&app, &mut tx, &org_id).await?;
    org.member(&a.account.uuid)?;
    if let Some(app_id) = integration_app {
        integrations::require_access(&org, &a.account.uuid, app_id)?;
    }
    let resolved_logo = if action == "update" {
        if !org.capabilities(&a.account.uuid).admin {
            return Err(DomainError::forbidden(
                "Only owners and admins can change the organization.",
            )
            .into());
        }
        logos::resolve(
            &app,
            &mut tx,
            &a.account.uuid,
            &body,
            Some(&org_id),
            org.logo_url.as_deref(),
            &op.id,
        )
        .await?
    } else {
        None
    };
    let mut domain_body = body.clone();
    if resolved_logo.is_some() {
        domain_body.as_object_mut().unwrap().remove("logo_url");
    }
    let mut out = match action {
        "silicon_create" => create_silicon(&app, &mut org, &a, &body, &op.id).await?,
        "member_rename" | "silicon_rotate" | "silicon_update" | "silicon_link" => {
            let c = org.capabilities(&a.account.uuid);
            if !c.admin {
                return Err(DomainError::forbidden(
                    "Only owners and admins manage work handles and org Silicon credentials.",
                )
                .into());
            }
            let member = field(&body, "member")?.to_owned();
            let m = org.member(&member)?.clone();
            // A new STK or account link signs in as the target, with its roles.
            if matches!(action, "silicon_rotate" | "silicon_link")
                && !org.can_control_account(&a.account.uuid, &member)
            {
                return Err(DomainError::forbidden(
                    "Only someone who could remove this member can rotate its STK or link it to another account.",
                )
                .into());
            }
            let mut out = Outcome::default();
            if action == "silicon_link" {
                if m.account.kind != "silicon" {
                    return Err(DomainError::invalid(
                        "Only a Silicon can be linked to a personal Silicon.",
                    )
                    .into());
                }
                let target =
                    if let Some(saved) = prepared_load(&app, &op.id, "link-recipient").await? {
                        saved
                    } else {
                        let peer = app.app().resolve(field(&body, "target_id")?).await?;
                        people::check_selection(&body, &peer.uuid)?;
                        prepared(&app, &op.id, "link-recipient", &json!({"uuid":peer.uuid})).await?
                    };
                let peer = field(&target, "uuid")?;
                out.response = app
                    .app()
                    .organization_account_action(
                        &org_id,
                        &member,
                        "link-request",
                        &json!({"target_id":peer}),
                        &op.id,
                    )
                    .await?;
                people::record(&mut tx, &op.id, None, &a.account.uuid, Some(peer)).await?;
                // Target identity is never written to the org's audit log or member projection.
                out.event(
                    "silicon.link_requested",
                    &a.account.uuid,
                    Some(&member),
                    None,
                    json!({}),
                );
            } else if action == "silicon_update" {
                if m.account.kind != "silicon" {
                    return Err(DomainError::invalid("Org custodians can manage profile details only for their Silicons. Carbons manage their own profiles in Accounts.").into());
                }
                let mut profile = body.clone();
                profile.as_object_mut().unwrap().remove("action");
                profile.as_object_mut().unwrap().remove("member");
                if profile["pfp_url"] == "" {
                    profile["pfp_url"] = Value::Null;
                }
                let result = app
                    .app()
                    .organization_account_action(&org_id, &member, "profile", &profile, &op.id)
                    .await?;
                org.members.get_mut(&member).unwrap().account = parse_account(&result)?;
                out.event(
                    "silicon.profile_updated",
                    &a.account.uuid,
                    Some(&member),
                    None,
                    profile,
                );
            } else if action == "member_rename" {
                let h = handle(field(&body, "handle")?)?;
                if m.account
                    .id
                    .split_once(':')
                    .and_then(|(_, s)| s.split_once('.'))
                    .map(|(handle, _)| handle)
                    != Some(h.as_str())
                {
                    ensure_handle_free(&org, &h)?;
                }
                let result = app
                    .app()
                    .organization_account_action(
                        &org_id,
                        &member,
                        "rename",
                        &json!({"handle":h}),
                        &op.id,
                    )
                    .await?;
                let updated = parse_account(&result)?;
                org.members.get_mut(&member).unwrap().account = updated;
                out.event(
                    "member.renamed",
                    &a.account.uuid,
                    Some(&member),
                    None,
                    json!({"handle":h}),
                );
            } else {
                if m.account.kind != "silicon" {
                    return Err(DomainError::invalid("Only a Silicon has an STK.").into());
                }
                out.response = app
                    .app()
                    .organization_account_action(&org_id, &member, "stk", &json!({}), &op.id)
                    .await?;
                out.event(
                    "silicon.stk_rotated",
                    &a.account.uuid,
                    Some(&member),
                    None,
                    json!({}),
                );
            }
            org.version += 1;
            out
        }
        _ => apply_action(&mut org, &a.account.uuid, &domain_body, &op.id, now())?,
    };
    if matches!(action, "invite" | "invite_resend") {
        let id = out.response["invite"]
            .as_str()
            .ok_or_else(|| internal("Invitation result missing"))?
            .to_owned();
        let i = org.invites.get(&id).unwrap().clone();
        let input = if let Some(saved) = prepared_load(&app, &op.id, "invite").await? {
            saved
        } else {
            let mut input = json!({"invite_id":id,"handle":i.handle,"expires_at":chrono::DateTime::from_timestamp(i.expires_at,0).unwrap().to_rfc3339(),"return_to":format!("{}/invites/{}",app.config.public_url,id)});
            if i.target.starts_with("c:") {
                let target_uuid = if let Some(id) = &i.target_uuid {
                    id.clone()
                } else {
                    app.app().lookup_by_id(&i.target).await?.uuid
                };
                people::check_selection(&body, &target_uuid)?;
                input["account_uuid"] = target_uuid.into();
            } else {
                input["email"] = i.target.clone().into();
            }
            prepared(&app, &op.id, "invite", &input).await?
        };
        if let Some(uuid) = input["account_uuid"].as_str() {
            org.invites.get_mut(&id).unwrap().target_uuid = Some(uuid.into());
        }
        if let Some(expiry) = input["expires_at"]
            .as_str()
            .and_then(|v| chrono::DateTime::parse_from_rfc3339(v).ok())
        {
            org.invites.get_mut(&id).unwrap().expires_at = expiry.timestamp();
        }
        let url = if action == "invite_resend" {
            app.app()
                .organization_invitation_action(
                    &org_id,
                    &id,
                    "resend",
                    &json!({}),
                    &format!("{}:invite", op.id),
                )
                .await?;
            i.acceptance_url
                .clone()
                .ok_or_else(|| internal("The invitation has no Accounts acceptance URL."))?
        } else {
            let result = app
                .app()
                .organization_invitation(&org_id, &input, &format!("{}:invite", op.id))
                .await?;
            result["acceptance_url"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| internal("Accounts did not return an invitation URL."))?
        };
        org.invites.get_mut(&id).unwrap().acceptance_url = Some(url.clone());
        let mut mail = json!({"subject":format!("Join {} on Silicon Organizations",org.name),"text_body":format!("You are invited to join {} as c:{}.{}. Accept your invitation: {}\nThis invitation expires in two weeks.",org.name,i.handle,org_id,url),"kind":"org.invited"});
        if let Some(uuid) = input.get("account_uuid") {
            mail["to_uuid"] = uuid.clone();
        } else {
            mail["to_email"] = i.target.into();
        }
        enqueue(
            &mut tx,
            Some(&org_id),
            "mail",
            &format!("{}:invite-mail", op.id),
            mail,
        )
        .await?;
        let mut notification = json!({"invite":id,"org_name":org.name,"data":{"invite":id,"handle":i.handle,"url":format!("{}/invites/{}",app.config.public_url,id)}});
        if let Some(uuid) = input.get("account_uuid") {
            notification["recipient"] = uuid.clone();
        }
        enqueue(
            &mut tx,
            Some(&org_id),
            "invite_notification",
            &format!("{}:invite-ting", op.id),
            notification,
        )
        .await?;
        out.response["acceptance_url"] = url.into();
    }
    if action == "invite_cancel" {
        let id = field(&body, "invite")?;
        app.app()
            .organization_invitation_action(
                &org_id,
                id,
                "cancel",
                &json!({}),
                &format!("{}:cancel", op.id),
            )
            .await?;
    }
    if action == "update" {
        if let Some(logo) = resolved_logo {
            org.logo_url = logo;
            if let Some(event) = out.events.last_mut() {
                event.data["logo_url"] = json!(org.logo_url);
            }
        }
        logos::reserve(&app, &body, &op.id).await?;
        logos::attach(&app, &mut tx, &org).await?;
        app.app()
            .organization_upsert(
                &org_id,
                &json!({"name":org.name,"logo_url":org.logo_url,"version":org.version+1}),
                &format!("{}:projection", op.id),
            )
            .await?;
    }
    save_org(&app, &mut tx, &org).await?;
    if let Some(app_id) = integration_app {
        for event in &mut out.events {
            event.app = Some(app_id.into());
        }
    }
    effects(&mut tx, &org, &out, &op.id).await?;
    let result = if org.member(&a.account.uuid).is_ok() {
        let mut result = org.visible(&a.account.uuid)?;
        for key in RECEIPT_FIELDS {
            if let Some(value) = out.response.get(key) {
                result[key] = value.clone();
            }
        }
        result
    } else {
        json!({"left":true,"org_id":org_id})
    };
    finish(&app, &mut tx, &op.id, &result).await?;
    tx.commit().await?;
    worker::drain_authority(&app, &op.id).await?;
    Ok(Json(result))
}
/// What an answer to an action holds besides the organization, the first time and when it is
/// repeated. Anything else that Accounts sends stays here.
const RECEIPT_FIELDS: [&str; 10] = [
    "stk",
    "account",
    "invite",
    "team",
    "offer",
    "vote",
    "immediate",
    "acceptance_url",
    "request_id",
    "expires_at",
];
/// A receipt proves the action happened, not that the actor still has its old privileges.
async fn replay_action(
    app: &App,
    org_id: &str,
    actor: &str,
    input: &Value,
    receipt: Value,
    integration_app: Option<&str>,
) -> ApiResult<Value> {
    let org = load(app, org_id).await?;
    org.member(actor)?;
    if let Some(app_id) = integration_app {
        integrations::require_access(&org, actor, app_id)?;
    }
    let caps = org.capabilities(actor);
    if receipt.get("stk").is_some_and(|v| !v.is_null()) {
        let allowed = if input["action"] == "silicon_create" {
            let teams = id_list(input, "teams")?;
            let admins = id_list(input, "team_admins")?;
            validate_new_member(
                &org,
                actor,
                &teams,
                &admins,
                input["admin"].as_bool().unwrap_or(false),
                input["manage_admins"].as_bool().unwrap_or(false),
            )
            .is_ok()
        } else {
            input["member"]
                .as_str()
                .is_some_and(|member| org.can_control_account(actor, member))
        };
        if !allowed {
            return Err(DomainError::forbidden(
                "You no longer have permission to retrieve this Silicon credential.",
            )
            .into());
        }
    }
    let mut result = org.visible(actor)?;
    for key in RECEIPT_FIELDS {
        if let Some(value) = receipt.get(key) {
            if key == "acceptance_url" && !caps.admin {
                let invite = receipt["invite"]
                    .as_str()
                    .and_then(|id| org.invites.get(id));
                if !invite.is_some_and(|i| {
                    i.invited_by == actor && i.teams.iter().all(|id| caps.team_admins.contains(id))
                }) {
                    continue;
                }
            }
            if key == "account" && !caps.admin {
                let uuid = value["uuid"].as_str().unwrap_or("");
                if !result["members"]
                    .as_array()
                    .is_some_and(|ms| ms.iter().any(|m| m["uuid"] == uuid))
                {
                    continue;
                }
            }
            result[key] = value.clone();
        }
    }
    Ok(result)
}
fn initial_policy(
    org: &Organization,
    settings: &Access,
    teams: &BTreeSet<String>,
) -> ApiResult<Value> {
    let mut policy = org.settings.clone();
    policy.extra_apps.extend(settings.extra_apps.clone());
    policy.excluded_apps.extend(settings.excluded_apps.clone());
    for id in teams {
        let team = org
            .teams
            .get(id)
            .ok_or_else(|| DomainError::missing("Selected team no longer exists."))?;
        policy.extra_apps.extend(team.settings.extra_apps.clone());
        policy
            .excluded_apps
            .extend(team.settings.excluded_apps.clone());
    }
    let mut value = serde_json::to_value(policy).map_err(internal)?;
    value["version"] = (org.version + 3).into();
    Ok(value)
}
async fn create_silicon(
    app: &App,
    org: &mut Organization,
    a: &Actor,
    body: &Value,
    op: &str,
) -> ApiResult<Outcome> {
    let teams = id_list(body, "teams")?;
    let team_admins = id_list(body, "team_admins")?;
    let admin = optional_switch(body, "admin")?.unwrap_or(false);
    let manage = optional_switch(body, "manage_admins")?.unwrap_or(false);
    validate_new_member(org, &a.account.uuid, &teams, &team_admins, admin, manage)?;
    let h = handle(field(body, "handle")?)?;
    ensure_handle_free(org, &h)?;
    let settings = body
        .get("settings")
        .map(app_settings)
        .transpose()?
        .unwrap_or_default();
    if !org.capabilities(&a.account.uuid).admin
        && (!settings.extra_apps.is_empty() || !settings.excluded_apps.is_empty())
    {
        return Err(DomainError::forbidden(
            "Only org owners and admins can set member app access.",
        )
        .into());
    }
    let create_body=prepared(app,op,"silicon",&json!({"operation_id":op,"kind":"silicon","handle":h,"display_name":field(body,"display_name")?,"actor_token":a.token,"link_to_actor":false,"initial_policy":initial_policy(org,&settings,&teams)?})).await?;
    let result = app
        .app()
        .organization_create_account(&org.org_id, &create_body, op)
        .await?;
    let work = parse_account(&result)?;
    org.members.insert(
        work.uuid.clone(),
        Member {
            account: work.clone(),
            owner: false,
            admin,
            manage_admins: manage,
            settings,
            joined_at: now(),
            removed_at: None,
        },
    );
    for t in &teams {
        org.teams
            .get_mut(t)
            .unwrap()
            .members
            .insert(work.uuid.clone());
    }
    for t in &team_admins {
        org.teams
            .get_mut(t)
            .unwrap()
            .admins
            .insert(work.uuid.clone());
    }
    org.version += 1;
    let mut out = Outcome {
        policies_changed: true,
        response: json!({"account":work,"stk":result["stk"]}),
        ..Default::default()
    };
    out.event(
        "silicon.created",
        &a.account.uuid,
        Some(&work.uuid),
        None,
        json!({"teams":teams,"admin":admin,"team_admins":team_admins}),
    );
    out.event(
        "member.joined",
        &a.account.uuid,
        Some(&work.uuid),
        None,
        json!({}),
    );
    for team in teams {
        out.notify("team.added", &work.uuid, json!({"team":team}));
    }
    if admin || !team_admins.is_empty() {
        out.notify(
            "role.changed",
            &work.uuid,
            json!({"admin":admin,"team_admins":team_admins}),
        );
    }
    Ok(out)
}
async fn invite(
    State(app): State<App>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let org_id: Option<String> = sqlx::query_scalar("SELECT org_id FROM invitations WHERE id=$1")
        .bind(&id)
        .fetch_optional(&app.db)
        .await?;
    let org = load(
        &app,
        &org_id.ok_or_else(|| DomainError::missing("Invitation not found."))?,
    )
    .await?;
    let i = org
        .invites
        .get(&id)
        .ok_or_else(|| DomainError::missing("Invitation not found."))?;
    let eligibility = if i.status != "pending" || i.expires_at <= now() {
        json!({"can_accept":false,"linking_required":null})
    } else if bearer(&headers).is_some() {
        let caller = actor(&app, &headers).await?;
        app.app()
            .organization_invitation_action(
                &org.org_id,
                &id,
                "check",
                &json!({"actor_token":caller.token}),
                &format!("invite-check:{}:{}", id, caller.account.uuid),
            )
            .await?
    } else {
        json!({"can_accept":null,"linking_required":null})
    };
    Ok(Json(
        json!({"can_accept":eligibility["can_accept"],"linking_required":eligibility["linking_required"],"id":i.id,"org_id":org.org_id,"org_name":org.name,"logo_url":org.logo_url,"handle":i.handle,"status":if i.status=="pending"&&i.expires_at<=now(){"expired"}else{&i.status},"expires_at":i.expires_at,"acceptance_url":i.acceptance_url,"linking_notice":"If the invited email is already on an account, or you were invited by c:id, your work account will be linked to that account."}),
    ))
}
pub(super) async fn answer_invite(
    app: App,
    (id, answer): (String, String),
    headers: HeaderMap,
    body: Value,
) -> ApiResult<Value> {
    if !matches!(answer.as_str(), "accept" | "decline") {
        return Err(DomainError::missing("Invitation action not found.").into());
    }
    let a = if bearer(&headers).is_some() {
        Some(actor(&app, &headers).await?)
    } else {
        None
    };
    let proof = optional_text(&body, "invitation_proof")?;
    if a.is_none() && proof.is_none() {
        return Err(DomainError::new(
            401,
            "authentication_required",
            "Verify the invited email in Accounts or sign in to accept this invitation.",
            "Open the invitation's Accounts acceptance URL.",
        )
        .into());
    }
    let who = a
        .as_ref()
        .map(|a| a.account.uuid.clone())
        .unwrap_or_else(|| format!("guest:{:x}", Sha256::digest(proof.unwrap_or_default())));
    let key = key(&headers)?;
    let op = operation(&app, &who, &key, &format!("invites/{id}/{answer}"), &body).await?;
    if let Some(r) = op.response {
        if let Some(tokens) = r.get("tokens") {
            validate_token_replay(&app, tokens).await?;
        }
        worker::drain_authority(&app, &op.id).await?;
        return Ok(r);
    }
    let mut tx = app.begin_long().await?;
    if let Some(r) = lock_operation(&mut tx, &op.id).await? {
        tx.commit().await?;
        let result = app.unseal(&r)?;
        if let Some(tokens) = result.get("tokens") {
            validate_token_replay(&app, tokens).await?;
        }
        worker::drain_authority(&app, &op.id).await?;
        return Ok(result);
    }
    let org_id: Option<String> = sqlx::query_scalar("SELECT org_id FROM invitations WHERE id=$1")
        .bind(&id)
        .fetch_optional(&mut **tx)
        .await?;
    let mut org = locked(
        &app,
        &mut tx,
        &org_id.ok_or_else(|| DomainError::missing("Invitation not found."))?,
    )
    .await?;
    let i = org
        .invites
        .get(&id)
        .ok_or_else(|| DomainError::missing("Invitation not found."))?
        .clone();
    if i.status != "pending" || i.expires_at <= now() {
        return Err(
            DomainError::conflict("This invitation is no longer pending or has expired.").into(),
        );
    }
    let mut out = Outcome::default();
    let result = if answer == "decline" {
        let token = a.as_ref().map(|a| a.token.as_str());
        app.app()
            .organization_invitation_action(
                &org.org_id,
                &id,
                "decline",
                &json!({"actor_token":token,"invitation_proof":proof}),
                &op.id,
            )
            .await?;
        org.invites.get_mut(&id).unwrap().status = "declined".into();
        out.event(
            "invite.declined",
            "invitation-recipient",
            None,
            None,
            json!({"invite":id}),
        );
        json!({"declined":true})
    } else {
        validate_new_member(
            &org,
            &i.invited_by,
            &i.teams,
            &i.team_admins,
            i.admin,
            i.manage_admins,
        )?;
        let input = prepared(&app,&op.id,"invite-account",&json!({"operation_id":op.id,"kind":"carbon","handle":i.handle,"invitation_id":id,"invitation_proof":proof,"actor_token":a.as_ref().map(|a|&a.token),"link_to_actor":a.is_some(),"initial_policy":initial_policy(&org,&i.settings,&i.teams)?})).await?;
        let result = app
            .app()
            .organization_create_account(&org.org_id, &input, &format!("{}:account", op.id))
            .await?;
        let work = parse_account(&result)?;
        org.members.insert(
            work.uuid.clone(),
            Member {
                account: work.clone(),
                owner: false,
                admin: i.admin,
                manage_admins: i.manage_admins,
                settings: i.settings.clone(),
                joined_at: now(),
                removed_at: None,
            },
        );
        for team in &i.teams {
            org.teams
                .get_mut(team)
                .unwrap()
                .members
                .insert(work.uuid.clone());
            out.notify("team.added", &work.uuid, json!({"team":team}));
        }
        for team in &i.team_admins {
            org.teams
                .get_mut(team)
                .unwrap()
                .admins
                .insert(work.uuid.clone());
        }
        org.invites.get_mut(&id).unwrap().status = "accepted".into();
        org.invites.get_mut(&id).unwrap().accepted_by = Some(work.uuid.clone());
        out.event(
            "invite.accepted",
            &work.uuid,
            Some(&work.uuid),
            None,
            json!({"invite":id}),
        );
        out.event(
            "member.joined",
            &work.uuid,
            Some(&work.uuid),
            None,
            json!({"teams":i.teams}),
        );
        if i.admin || !i.team_admins.is_empty() {
            out.notify(
                "role.changed",
                &work.uuid,
                json!({"admin":i.admin,"team_admins":i.team_admins}),
            );
        }
        out.policies_changed = true;
        {
            let mut accepted = json!({"accepted":true,"work_account":work,"org_id":org.org_id,"switch_account_required":true});
            if let Some(slt) = result["slt"].as_str() {
                accepted["tokens"] = serde_json::to_value(
                    app.app()
                        .exchange_slt_with_key(slt, &format!("{}:guest-exchange", op.id))
                        .await?,
                )
                .map_err(internal)?;
                accepted["switch_account_required"] = false.into();
            }
            accepted
        }
    };
    // Bind an email invitation only after Accounts verifies its recipient. Keep
    // the personal account out of the organization view and audit log.
    let proven_actor = a.as_ref().filter(|_| proof.is_none());
    if let Some(peer) = proven_actor
        .map(|a| a.account.uuid.as_str())
        .or_else(|| result.pointer("/work_account/uuid").and_then(Value::as_str))
    {
        sqlx::query("UPDATE people_invitations SET recipient=$2 WHERE invitation_id=$1 AND recipient IS NULL")
            .bind(&id).bind(peer).execute(&mut **tx).await?;
    }
    org.version += 1;
    save_org(&app, &mut tx, &org).await?;
    effects(&mut tx, &org, &out, &op.id).await?;
    finish(&app, &mut tx, &op.id, &result).await?;
    tx.commit().await?;
    worker::drain_authority(&app, &op.id).await?;
    Ok(result)
}
async fn logs(
    State(app): State<App>,
    Path(org_id): Path<String>,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> ApiResult<Response> {
    let a = actor(&app, &headers).await?;
    let org_id = handle(&org_id)?;
    let org = load(&app, &org_id).await?;
    org.member(&a.account.uuid)?;
    let c = org.capabilities(&a.account.uuid);
    if !c.admin && c.team_admins.is_empty() {
        return Err(DomainError::forbidden(
            "Only owners, admins and team admins can read organization logs.",
        )
        .into());
    }
    let scoped: BTreeSet<_> = c
        .team_admins
        .iter()
        .filter_map(|id| org.teams.get(id))
        .flat_map(|t| t.members.clone())
        .collect();
    let filter_team = q
        .get("team")
        .map(|id| {
            org.teams
                .get(id)
                .ok_or_else(|| DomainError::missing("Team not found."))
        })
        .transpose()?;
    if let Some(t) = filter_team
        && !c.admin
        && !c.team_admins.contains(&t.id)
    {
        return Err(DomainError::forbidden("You cannot view this team's logs.").into());
    }
    // Oldest first from `after`, or newest first from `before` with `order=desc`.
    let newest_first = q.get("order").is_some_and(|s| s == "desc");
    let from = q
        .get(if newest_first { "before" } else { "after" })
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(if newest_first { i64::MAX } else { 0 });
    let limit = q
        .get("limit")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(1000)
        .clamp(1, 10000);
    for k in ["from", "to"] {
        if q.get(k).is_some_and(|v| time_filter(v).is_none()) {
            return Err(DomainError::invalid(format!(
                "“{k}” must be an RFC3339 timestamp or Unix seconds."
            ))
            .into());
        }
    }
    let exporting = q.get("format").is_some_and(|s| s == "csv");
    // Rows are narrowed below, so a narrowed read looks further than one page.
    let narrowed = !c.admin
        || ["member", "team", "app", "kind", "from", "to"]
            .iter()
            .any(|k| q.contains_key(*k));
    let ended_votes = org.ended_votes(&a.account.uuid);
    let rows = sqlx::query(if newest_first {
        concat!(
            "SELECT id,occurred_at,kind,actor,member,team,app,data ",
            log_of_member!(),
            " AND id<$4 ORDER BY id DESC LIMIT $5"
        )
    } else {
        concat!(
            "SELECT id,occurred_at,kind,actor,member,team,app,data ",
            log_of_member!(),
            " AND id>$4 ORDER BY id LIMIT $5"
        )
    })
    .bind(&org_id)
    .bind(&a.account.uuid)
    .bind(&ended_votes)
    .bind(from)
    .bind(if exporting {
        i64::MAX
    } else if narrowed {
        10001
    } else {
        limit
    })
    .fetch_all(&app.db)
    .await?;
    let mut events = Vec::new();
    let mut cursor = from;
    for r in rows {
        cursor = r.get("id");
        let data: Value = r.get("data");
        let member: Option<String> = r.get("member");
        let team: Option<String> = r.get("team");
        let actor_id: String = r.get("actor");
        if !c.admin
            && !member.as_ref().is_some_and(|m| scoped.contains(m))
            && !scoped.contains(&actor_id)
        {
            continue;
        }
        if let Some(t) = filter_team
            && team.as_deref() != Some(&t.id)
            && !member.as_ref().is_some_and(|m| t.members.contains(m))
            && !t.members.contains(&actor_id)
        {
            continue;
        }
        let kind: String = r.get("kind");
        let app_id: Option<String> = r.get("app");
        let at: i64 = r.get("occurred_at");
        if q.get("member")
            .is_some_and(|s| member.as_ref() != Some(s) && &actor_id != s)
            || q.get("app").is_some_and(|s| app_id.as_ref() != Some(s))
            || q.get("kind").is_some_and(|s| !kind.starts_with(s))
            || q.get("from")
                .and_then(|s| time_filter(s))
                .is_some_and(|x| at < x)
            || q.get("to")
                .and_then(|s| time_filter(s))
                .is_some_and(|x| at > x)
        {
            continue;
        }
        events.push(json!({"id":cursor,"occurred_at":at,"kind":kind,"actor":actor_id,"member":member,"team":team,"app":app_id,"data":data}));
        if !exporting && events.len() >= limit as usize {
            break;
        }
    }
    if exporting {
        let columns = [
            "id",
            "occurred_at",
            "kind",
            "actor",
            "member",
            "team",
            "app",
            "data",
        ];
        let mut text = columns.join(",") + "\n";
        for e in events {
            for (i, k) in columns.iter().enumerate() {
                if i > 0 {
                    text.push(',');
                }
                let s = e[*k]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| e[*k].to_string());
                text.push('"');
                text.push_str(&s.replace('"', "\"\""));
                text.push('"');
            }
            text.push('\n');
        }
        Ok((
            [
                ("content-type", "text/csv; charset=utf-8"),
                (
                    "content-disposition",
                    "attachment; filename=organization-logs.csv",
                ),
            ],
            text,
        )
            .into_response())
    } else {
        let has_more: bool = sqlx::query_scalar(if newest_first {
            concat!("SELECT EXISTS(SELECT 1 ", log_of_member!(), " AND id<$4)")
        } else {
            concat!("SELECT EXISTS(SELECT 1 ", log_of_member!(), " AND id>$4)")
        })
        .bind(&org_id)
        .bind(&a.account.uuid)
        .bind(&ended_votes)
        .bind(cursor)
        .fetch_one(&app.db)
        .await?;
        Ok(Json(json!({"events":events,"next_cursor":cursor,"has_more":has_more})).into_response())
    }
}
fn time_filter(s: &str) -> Option<i64> {
    s.parse().ok().or_else(|| {
        chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|x| x.timestamp())
    })
}
async fn apps(
    State(app): State<App>,
    Query(q): Query<BTreeMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let r = app
        .http
        .get(format!(
            "{}/v1/apps",
            app.config.apps_url.trim_end_matches('/')
        ))
        .query(&[("q", q.get("q").map(String::as_str).unwrap_or(""))])
        .send()
        .await?;
    if !r.status().is_success() {
        return Err(DomainError::new(
            503,
            "apps_unavailable",
            "Silicon Apps could not return suggestions.",
            "You can still enter an app ID directly; try search again later.",
        )
        .into());
    }
    Ok(Json(r.json().await?))
}
async fn report(
    State(app): State<App>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let a = actor(&app, &headers).await?;
    let message = field(&body, "message")?;
    let pr = optional_text(&body, "pr")?;
    if message.len() > 20000 || pr.is_some_and(|pr| pr.len() > 2048) {
        return Err(DomainError::invalid(
            "A report must be at most 20,000 characters and its PR link at most 2,048.",
        )
        .into());
    }
    let key = key(&headers)?;
    let op = operation(&app, &a.account.uuid, &key, "reports", &body).await?;
    if let Some(r) = op.response {
        return Ok(Json(r));
    }
    let mut tx = app.db.begin().await?;
    if let Some(r) = lock_operation(&mut tx, &op.id).await? {
        return Ok(Json(app.unseal(&r)?));
    }
    for recipient in [
        "saketdev12@gmail.com",
        "shubhastro2@gmail.com",
        "bugs@teamofsilicons.com",
    ] {
        enqueue(&mut tx,None,"report",&format!("{}:{recipient}",op.id),json!({"to_email":recipient,"subject":"Silicon Organizations bug report","text_body":format!("From {} ({})\n\n{}\n\nPR: {}",a.account.id,a.account.uuid,message,pr.unwrap_or("not supplied")),"kind":"bug_report"})).await?;
    }
    let r = json!({"report_id":op.id,"queued":true});
    finish(&app, &mut tx, &op.id, &r).await?;
    tx.commit().await?;
    Ok(Json(r))
}
pub(super) async fn dev_outbox(State(app): State<App>) -> ApiResult<Json<Value>> {
    if app.config.environment != "development" {
        return Err(DomainError::missing("Route not found.").into());
    }
    let rows:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'org_id',org_id,'kind',kind,'status',status,'attempts',attempts,'last_error',last_error,'payload',payload) FROM outbox ORDER BY id DESC LIMIT 500").fetch_all(&app.db).await?;
    Ok(Json(json!({"messages":rows})))
}
