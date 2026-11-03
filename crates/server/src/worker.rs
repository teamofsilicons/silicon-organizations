//! Durable cross-service effects. Authority changes are drained before mutation success;
//! mail and Ting are retried independently with stable deduplication keys.
use super::*;
use silicon_accounts_client::types::{IssueAppVerification, IssueUserVerification};
pub async fn run(app: App) {
    let delivery = async {
        let mut next_registration = 0;
        let mut failures = 0u32;
        loop {
            if app.config.delivery != "local"
                && !app.catalog_ready.load(std::sync::atomic::Ordering::Acquire)
                && now() >= next_registration
            {
                match register_types(&app).await {
                    Ok(()) => {
                        app.catalog_ready
                            .store(true, std::sync::atomic::Ordering::Release);
                        failures = 0;
                    }
                    Err(e) => {
                        failures += 1;
                        next_registration = now() + (5i64 << failures.min(6)).min(300);
                        tracing::warn!(code=%e.0.code,"Ting type registration pending; retry scheduled");
                    }
                }
            }
            if let Err(e) = deliver(&app).await {
                tracing::warn!(code=%e.0.code,"Outbox processing will retry");
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    };
    let events = async {
        loop {
            if let Err(e) = ingest(&app).await {
                tracing::warn!(code=%e.0.code,"Accounts event ingestion will retry");
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    };
    let votes = async {
        let mut last_logo_prune = 0;
        loop {
            if now() - last_logo_prune >= 3600 {
                if let Err(e) = logos::prune(&app).await {
                    tracing::warn!(code=%e.0.code,"Unused logo cleanup will retry");
                } else {
                    last_logo_prune = now();
                }
            }
            if let Err(e) = expire_votes(&app).await {
                tracing::warn!(code=%e.0.code,"Vote expiration will retry");
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    };
    tokio::join!(delivery, events, votes);
}
async fn app_proof(app: &App, scope: &str, key: &str) -> ApiResult<String> {
    let proof = app
        .app()
        .issue_app_verification(
            &IssueAppVerification {
                receiving_app: app.config.ting_app_id.clone(),
                scopes: vec![scope.into()],
                access_ttl_seconds: Some(300),
            },
            Some(&format!("{key}:proof:{}", now() / 120)),
        )
        .await?;
    Ok(proof.proof_token.expose().into())
}
async fn register_types(app: &App) -> ApiResult<()> {
    let proof = app_proof(app, "types.manage", "orgs-type-catalog-v1").await?;
    for (kind, description) in [
        (
            "role.changed",
            "Your organization role or team-admin role changed.",
        ),
        (
            "owner.offered",
            "You have been offered organization ownership and must accept.",
        ),
        (
            "owner.left",
            "An owner left the organization or stepped down.",
        ),
        (
            "owner.removed",
            "You were removed as an owner following the governance process.",
        ),
        (
            "vote.started",
            "You are eligible to vote on an owner removal.",
        ),
        (
            "vote.passed",
            "An owner-removal vote you could vote in passed.",
        ),
        (
            "vote.failed",
            "An owner-removal vote you could vote in failed or expired.",
        ),
        (
            "vote.cancelled",
            "An owner-removal vote you could vote in was cancelled.",
        ),
        ("team.added", "You were added to an organization team."),
        (
            "team.removed",
            "You were removed from an organization team.",
        ),
        (
            "member.removed",
            "Your organization work account was closed.",
        ),
        ("invite.sent", "You were invited to join an organization."),
    ] {
        let response = app
            .http
            .post(format!(
                "{}/v1/apps/{APP_ID}/types",
                app.config.ting_url.trim_end_matches('/')
            ))
            .bearer_auth(&proof)
            .json(&json!({"type":format!("{APP_ID}.{kind}"),"description":description}))
            .send()
            .await?;
        if !response.status().is_success() {
            let status = response.status();
            let body: Value = response.json().await.unwrap_or(json!({}));
            if status.as_u16() == 409
                && (body["error"]["code"] == "type_exists" || body["code"] == "type_exists")
            {
                continue;
            }
            return Err(DomainError::new(
                503,
                "ting_catalog_pending",
                format!("Ting did not register notification type {kind} ({status})."),
                "Registration retries automatically before notification delivery.",
            )
            .into());
        }
    }
    Ok(())
}
pub async fn enroll(app: &App, uuid: &str, token: &str) -> ApiResult<()> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM subscriptions WHERE uuid=$1)")
            .bind(uuid)
            .fetch_one(&app.db)
            .await?;
    if exists {
        return Ok(());
    }
    let proof = app
        .app()
        .issue_user_verification(
            &IssueUserVerification {
                subject_token: token.into(),
                receiving_app: app.config.ting_app_id.clone(),
                scopes: vec!["subscriptions.register".into()],
                access_ttl_seconds: Some(300),
            },
            Some(&format!("orgs:enroll:{uuid}:{:x}", Sha256::digest(token))),
        )
        .await?;
    let r = app
        .http
        .post(format!(
            "{}/v1/subscriptions",
            app.config.ting_url.trim_end_matches('/')
        ))
        .bearer_auth(proof.proof_token.expose())
        .json(&json!({"app_id":APP_ID,"for":uuid}))
        .send()
        .await?;
    if !r.status().is_success() {
        return Err(DomainError::new(
            503,
            "ting_registration_pending",
            "Ting recipient registration has not succeeded.",
            "It will be retried when the account next opens Organizations.",
        )
        .into());
    }
    sqlx::query("INSERT INTO subscriptions(uuid,registered_at) VALUES($1,$2) ON CONFLICT(uuid) DO UPDATE SET registered_at=$2").bind(uuid).bind(now()).execute(&app.db).await?;
    sqlx::query("UPDATE outbox SET next_at=0 WHERE kind='notification' AND status='pending' AND payload->>'recipient'=$1").bind(uuid).execute(&app.db).await?;
    Ok(())
}
pub async fn drain_authority(app: &App, op: &str) -> ApiResult<()> {
    loop {
        let mut tx = app.db.begin().await?;
        let row=sqlx::query("SELECT id,event_key,org_id,kind,payload FROM outbox WHERE status='pending' AND kind IN ('policy','close') AND event_key LIKE $1 ORDER BY id FOR UPDATE LIMIT 1").bind(format!("{op}:%")).fetch_optional(&mut *tx).await?;
        let Some(row) = row else {
            tx.commit().await?;
            break;
        };
        send_row(app, &mut tx, &row, true).await?;
        tx.commit().await?;
    }
    let pending:i64=sqlx::query_scalar("SELECT count(*) FROM outbox WHERE status='pending' AND kind IN ('policy','close') AND event_key LIKE $1").bind(format!("{op}:%")).fetch_one(&app.db).await?;
    if pending > 0 {
        return Err(DomainError::new(503,"authority_sync_pending","The change is saved, but Accounts has not confirmed its authority update yet.","Retry this exact action with the same idempotency key. The durable worker is also retrying it.").into());
    }
    Ok(())
}
async fn deliver(app: &App) -> ApiResult<()> {
    for _ in 0..30 {
        let mut tx = app.db.begin().await?;
        let row=sqlx::query("SELECT id,event_key,org_id,kind,payload FROM outbox WHERE status='pending' AND next_at<=$1 ORDER BY CASE WHEN kind IN ('policy','close') THEN 0 ELSE 1 END,id FOR UPDATE SKIP LOCKED LIMIT 1").bind(now()).fetch_optional(&mut *tx).await?;
        let Some(row) = row else {
            tx.commit().await?;
            break;
        };
        send_row(app, &mut tx, &row, false).await?;
        tx.commit().await?;
    }
    Ok(())
}
async fn send_row(
    app: &App,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    row: &sqlx::postgres::PgRow,
    strict: bool,
) -> ApiResult<()> {
    let id: i64 = row.get("id");
    let key: String = row.get("event_key");
    let org: Option<String> = row.get("org_id");
    let kind: String = row.get("kind");
    let payload: Value = row.get("payload");
    if matches!(kind.as_str(), "notification" | "invite_notification")
        && let Some(org) = org.as_deref()
    {
        let current = load(app, org).await?;
        if let Some(reason) = superseded_reason(&current, &kind, &payload, now()) {
            sqlx::query(
                "UPDATE outbox SET status='superseded',last_error=$2,next_at=0 WHERE id=$1",
            )
            .bind(id)
            .bind(reason)
            .execute(&mut **tx)
            .await?;
            return Ok(());
        }
    }
    let result = send(app, org.as_deref(), &kind, &payload, &key).await;
    match result {
        Ok(()) => {
            sqlx::query("UPDATE outbox SET status=$2,sent_at=$3,attempts=attempts+1,last_error=NULL WHERE id=$1").bind(id).bind(if app.config.delivery=="local"&&matches!(kind.as_str(),"notification"|"invite_notification"|"mail"|"report"){"recorded"}else{"sent"}).bind(now()).execute(&mut **tx).await?;
        }
        Err(e) => {
            sqlx::query("UPDATE outbox SET attempts=attempts+1,next_at=$2+LEAST(300,(1::bigint << LEAST(attempts,8))),last_error=$3 WHERE id=$1").bind(id).bind(now()).bind(&e.0.message).execute(&mut **tx).await?;
            if strict {
                return Err(e);
            }
        }
    }
    Ok(())
}
/// Old work-account notifications cannot be delivered once that account closes.
/// Closure notifications themselves must still resolve linked recipients privately.
fn superseded_reason(
    org: &Organization,
    kind: &str,
    payload: &Value,
    at: i64,
) -> Option<&'static str> {
    if kind == "notification" {
        let event = payload["kind"].as_str()?;
        let is_closure = event == "member.removed"
            || (event == "owner.removed" && payload["data"]["also_remove"] == true);
        if !is_closure
            && org
                .members
                .get(payload["recipient"].as_str()?)
                .is_some_and(|m| m.removed_at.is_some())
        {
            return Some(
                "recipient_closed: This earlier work-account notification became obsolete when the account closed. It was not delivered.",
            );
        }
    } else if kind == "invite_notification" {
        let invite = org.invites.get(payload["invite"].as_str()?)?;
        if invite.status != "pending" || invite.expires_at <= at {
            return Some(
                "invitation_closed: This invitation notification became obsolete because the invitation ended. It was not delivered.",
            );
        }
    }
    None
}

async fn send(app: &App, org: Option<&str>, kind: &str, p: &Value, key: &str) -> ApiResult<()> {
    if matches!(kind, "notification" | "invite_notification")
        && app.config.delivery != "local"
        && !app.catalog_ready.load(std::sync::atomic::Ordering::Acquire)
    {
        return Err(DomainError::new(
            503,
            "ting_catalog_pending",
            "Notification type registration is still pending.",
            "The durable outbox will retry after registration.",
        )
        .into());
    }
    match kind {
        "policy" => {
            let org = org.ok_or_else(|| internal("Policy lacks organization"))?;
            if let Err(error) = app
                .app()
                .organization_policy(org, field(p, "uuid")?, &p["policy"], key)
                .await
            {
                let current = load(app, org).await?;
                if !(error.is_code("stale_org_policy")
                    && current.version + 2 > p["policy"]["version"].as_i64().unwrap_or(i64::MAX))
                {
                    return Err(error.into());
                }
            }
        }
        "close" => {
            app.app()
                .organization_account_action(
                    org.ok_or_else(|| internal("Closure lacks organization"))?,
                    field(p, "uuid")?,
                    "close",
                    &json!({}),
                    key,
                )
                .await?;
        }
        "mail" | "report" => {
            if app.config.delivery != "local" {
                app.app()
                    .organization_mail(org.unwrap_or("system"), p, key)
                    .await?;
            }
        }
        "invite_notification" => {
            if app.config.delivery == "local" {
                return Ok(());
            }
            let proof = app_proof(app, "tings.send", key).await?;
            app.app().organization_invitation_action(org.ok_or_else(||internal("Invitation notification lacks organization"))?,field(p,"invite")?,"notify",&json!({"proof_token":proof,"notification":{"type":format!("{APP_ID}.invite.sent"),"key":key,"data":{"org_id":org,"org_name":p["org_name"],"details":p["data"]},"metadata":{}}}),key).await?;
        }
        "notification" => {
            if app.config.delivery == "local" {
                return Ok(());
            }
            let org = org.ok_or_else(|| internal("Notification lacks organization"))?;
            let recipient = field(p, "recipient")?;
            let event_kind = field(p, "kind")?;
            let subject = format!(
                "{}: {}",
                p["org_name"].as_str().unwrap_or(org),
                event_kind.replace('.', " ")
            );
            let body = format!(
                "{}\n\n{}\n\nOpen your organization: {}/orgs/{}",
                subject,
                serde_json::to_string_pretty(&p["data"]).map_err(internal)?,
                app.config.public_url,
                org
            );
            app.app().organization_mail(org,&json!({"to_uuid":recipient,"kind":event_kind,"subject":subject,"text_body":body,"linked_accounts":event_kind=="member.removed"||event_kind=="owner.removed"}),&format!("{key}:mail")).await?;
            let proof = app
                .app()
                .issue_app_verification(
                    &IssueAppVerification {
                        receiving_app: app.config.ting_app_id.clone(),
                        scopes: vec!["tings.send".into()],
                        access_ttl_seconds: Some(300),
                    },
                    Some(&format!("{key}:proof:{}", now() / 120)),
                )
                .await?;
            let notification = json!({"type":format!("{APP_ID}.{event_kind}"),"for":recipient,"key":key,"data":{"org_id":org,"org_name":p["org_name"],"details":p["data"],"url":format!("{}/orgs/{}",app.config.public_url,org)},"metadata":{}});
            let removed = event_kind == "member.removed"
                || (event_kind == "owner.removed" && p["data"]["also_remove"] == true);
            if removed {
                app.app().organization_account_action(org,recipient,"notify-linked",&json!({"proof_token":proof.proof_token.expose(),"notification":notification}),&format!("{key}:linked")).await?;
                return Ok(());
            }
            let r = app
                .http
                .post(format!(
                    "{}/v1/tings",
                    app.config.ting_url.trim_end_matches('/')
                ))
                .bearer_auth(proof.proof_token.expose())
                .json(&notification)
                .send()
                .await?;
            if !r.status().is_success() {
                let status = r.status();
                let body: Value = r.json().await.unwrap_or(json!({}));
                if body["error"]["code"] == "type_not_registered"
                    || body["code"] == "type_not_registered"
                    || body["error"]["code"] == "unknown_type"
                {
                    app.catalog_ready
                        .store(false, std::sync::atomic::Ordering::Release);
                }
                return Err(DomainError::new(
                    503,
                    "ting_delivery_pending",
                    format!(
                        "Ting has not accepted this notification ({status}): {}",
                        body["error"]["message"]
                            .as_str()
                            .or_else(|| body["message"].as_str())
                            .unwrap_or(
                                "recipient registration or notification type may be pending"
                            )
                    ),
                    "The durable notification remains queued and will retry.",
                )
                .into());
            }
        }
        _ => return Err(internal("Unrecognized outbox kind")),
    }
    Ok(())
}
async fn ingest(app: &App) -> ApiResult<()> {
    let mut tx = app.db.begin().await?;
    sqlx::query("INSERT INTO service_state(key,value) VALUES('accounts_cursor','0') ON CONFLICT(key) DO NOTHING").execute(&mut *tx).await?;
    let cursor: Value = sqlx::query_scalar(
        "SELECT value FROM service_state WHERE key='accounts_cursor' FOR UPDATE",
    )
    .fetch_one(&mut *tx)
    .await?;
    let result = app
        .app()
        .organization_events(cursor.as_i64().unwrap_or(0))
        .await?;
    let mut next = cursor.as_i64().unwrap_or(0);
    for event in result["items"].as_array().cloned().unwrap_or_default() {
        let sequence = event["cursor"]
            .as_i64()
            .ok_or_else(|| internal("Accounts event cursor missing"))?;
        sqlx::query("INSERT INTO accounts_event_inbox(event_id,org_id,cursor,payload) VALUES($1,$2,$3,$4) ON CONFLICT(event_id) DO NOTHING").bind(field(&event,"event_id")?).bind(field(&event,"org_id")?).bind(sequence).bind(&event).execute(&mut *tx).await?;
        next = next.max(sequence);
    }
    sqlx::query("UPDATE service_state SET value=$1 WHERE key='accounts_cursor'")
        .bind(json!(next))
        .execute(&mut *tx)
        .await?;
    let pending:Vec<Value>=sqlx::query_scalar("SELECT payload FROM accounts_event_inbox i WHERE NOT processed AND EXISTS(SELECT 1 FROM organizations o WHERE o.org_id=i.org_id) ORDER BY cursor LIMIT 200 FOR UPDATE SKIP LOCKED").fetch_all(&mut *tx).await?;
    for event in pending {
        let org_id = field(&event, "org_id")?;
        let account = field(&event, "account_uuid")?;
        let kind = field(&event, "kind")?;
        let occurred = event["occurred_at"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|x| x.timestamp())
            .unwrap_or_else(now);
        sqlx::query("INSERT INTO audit_events(org_id,event_key,occurred_at,kind,actor,member,app,data) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(event_key) DO NOTHING").bind(org_id).bind(format!("accounts:{}",field(&event,"event_id")?)).bind(occurred).bind(kind).bind(event["actor_id"].as_str().unwrap_or(account)).bind(account).bind(event["app_id"].as_str()).bind(event.get("details").cloned().unwrap_or(json!({}))).execute(&mut *tx).await?;
        if kind.contains("profile")
            || kind.contains("photo")
            || kind.contains("id.changed")
            || kind.contains("id_changed")
            || kind == "account.rename"
        {
            let mut org = locked(&mut tx, org_id).await?;
            if let Some(member) = org
                .members
                .get_mut(account)
                .filter(|m| m.removed_at.is_none())
            {
                match app
                    .app()
                    .organization_request("GET", &[org_id, "accounts", account], None, None)
                    .await
                {
                    Ok(summary) => {
                        member.account = parse_account(&summary)?;
                        org.version += 1;
                        save_org(&mut tx, &org).await?;
                    }
                    Err(error) if error.status() == Some(404) => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        sqlx::query("UPDATE accounts_event_inbox SET processed=true WHERE event_id=$1")
            .bind(field(&event, "event_id")?)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}
async fn expire_votes(app: &App) -> ApiResult<()> {
    let mut tx = app.db.begin().await?;
    let rows=sqlx::query("SELECT state FROM organizations WHERE state->'votes' != '{}'::jsonb FOR UPDATE SKIP LOCKED").fetch_all(&mut *tx).await?;
    for row in rows {
        let mut org: Organization = serde_json::from_value(row.get("state")).map_err(internal)?;
        let mut out = Outcome::default();
        reconcile_votes(&mut org, now(), &mut out)?;
        if !out.events.is_empty() {
            org.version += 1;
            save_org(&mut tx, &org).await?;
            effects(
                app,
                &mut tx,
                &org,
                &out,
                &format!("vote-timer:{}:{}", org.org_id, org.version),
            )
            .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}
