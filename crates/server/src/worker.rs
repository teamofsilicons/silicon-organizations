//! Durable cross-service effects. Authority changes are drained before mutation success;
//! mail and Ting are retried independently with stable deduplication keys.
use super::*;
use silicon_accounts_client::types::{IssueAppVerification, IssueUserVerification};
use silicon_accounts_client::{EventFeed, EventReceiver, Received};
use tokio::sync::Notify;
/// All servers share this name at Accounts, so only one of them receives the events. When it is gone
/// another one gets everything it had not acknowledged.
const RECEIVER: &str = "organizations";

/// Every server runs this. What must happen once is locked row by row or claimed. Accounts sends its
/// events to one server.
pub async fn run(app: App) {
    let delivery = async {
        let mut next_registration = 0;
        let mut failures = 0u32;
        while !app.stopping() {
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
                        // Until it works this server opens no live views, so do not wait for long.
                        failures += 1;
                        next_registration = now() + (5i64 << failures.min(3)).min(30);
                        tracing::warn!(code=%e.0.code,"Ting type registration pending; retry scheduled");
                    }
                }
            }
            if let Err(e) = deliver(&app).await {
                tracing::warn!(code=%e.0.code,"Outbox processing will retry");
            }
            pause(&app).await;
        }
    };
    let votes = async {
        let mut announced = false;
        let mut next_prune = 0;
        while !app.stopping() {
            if !announced {
                match logos::announce(&app).await {
                    Ok(()) => announced = true,
                    Err(e) => tracing::warn!(code=%e.0.code,"Logo addresses will be sent later"),
                }
            }
            if now() >= next_prune {
                next_prune = now() + 60;
                if let Err(e) = prune_logos(&app).await {
                    tracing::warn!(code=%e.0.code,"Unused logo cleanup will retry");
                }
            }
            if let Err(e) = expire_votes(&app).await {
                tracing::warn!(code=%e.0.code,"Vote expiration will retry");
            }
            if let Err(e) = sessions::revoke_ended(&app).await {
                tracing::warn!(code=%e.0.code,"Replaced session revocation will retry");
            }
            pause(&app).await;
        }
    };
    tokio::join!(delivery, events(&app), votes);
}
async fn pause(app: &App) {
    tokio::select! {
        _ = app.stopped() => {},
        _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {},
    }
}
/// True for one server at a time: the work called `name` is due, and is this server's now. Nobody
/// else gets it for `seconds`, unless `due_in` says otherwise before.
async fn claim(app: &App, name: &str, seconds: f64) -> ApiResult<bool> {
    Ok(sqlx::query_scalar(
        "WITH due AS (UPDATE service_state SET value=to_jsonb(extract(epoch FROM clock_timestamp())::float8+$2) WHERE key=$1 AND value::float8<=extract(epoch FROM clock_timestamp())::float8 RETURNING 1),
         first AS (INSERT INTO service_state(key,value) VALUES($1,to_jsonb(extract(epoch FROM clock_timestamp())::float8+$2)) ON CONFLICT(key) DO NOTHING RETURNING 1)
         SELECT EXISTS(SELECT 1 FROM due) OR EXISTS(SELECT 1 FROM first)",
    )
    .bind(name)
    .bind(seconds)
    .fetch_one(&app.db)
    .await?)
}
async fn due_in(app: &App, name: &str, seconds: f64) -> ApiResult<()> {
    sqlx::query("UPDATE service_state SET value=to_jsonb(extract(epoch FROM clock_timestamp())::float8+$2) WHERE key=$1")
        .bind(name)
        .bind(seconds)
        .execute(&app.db)
        .await?;
    Ok(())
}
async fn prune_logos(app: &App) -> ApiResult<()> {
    if !claim(app, "logo_prune_due", 3600.0).await? {
        return Ok(());
    }
    let pruned = logos::prune(app).await;
    if pruned.is_err() {
        due_in(app, "logo_prune_due", 60.0).await?;
    }
    pruned
}
pub(crate) async fn app_proof(app: &App, scope: &str, key: &str) -> ApiResult<String> {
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
    let proof = app_proof(app, "types.manage", "orgs-type-catalog-v2").await?;
    for definition in notifications::catalog() {
        let kind = definition["type"].as_str().unwrap_or("unknown");
        let response = app
            .http
            .post(format!(
                "{}/v1/apps/{APP_ID}/types",
                app.config.ting_url.trim_end_matches('/')
            ))
            .bearer_auth(&proof)
            .json(&definition)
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
    sqlx::query("UPDATE outbox SET next_at=0 WHERE kind IN ('notification','invite_notification') AND status='pending' AND payload->>'recipient'=$1").bind(uuid).execute(&app.db).await?;
    Ok(())
}
pub async fn drain_authority(app: &App, op: &str) -> ApiResult<()> {
    loop {
        let mut tx = app.begin_long().await?;
        let row=sqlx::query("SELECT id,event_key,org_id,kind,payload FROM outbox WHERE status='pending' AND kind IN ('policy','close') AND event_key LIKE $1 ORDER BY id FOR UPDATE LIMIT 1").bind(format!("{op}:%")).fetch_optional(&mut **tx).await?;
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
        if app.stopping() {
            break;
        }
        let mut tx = app.begin_long().await?;
        let row=sqlx::query("SELECT id,event_key,org_id,kind,payload FROM outbox WHERE status='pending' AND next_at<=$1 ORDER BY CASE WHEN kind IN ('policy','close') THEN 0 ELSE 1 END,id FOR UPDATE SKIP LOCKED LIMIT 1").bind(now()).fetch_optional(&mut **tx).await?;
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
        let current = load_with(app, &mut **tx, org).await?;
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
    let result = send(app, tx, org.as_deref(), &kind, &payload, &key).await;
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

pub(crate) async fn send(
    app: &App,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: Option<&str>,
    kind: &str,
    p: &Value,
    key: &str,
) -> ApiResult<()> {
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
                let current = load_with(app, &mut **tx, org).await?;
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
        "projection" => {
            // Sent as it is now, so a late retry never brings back an older name or logo. Accounts
            // refuses other content under a version it has seen, and the last change of this
            // organization used the next one. So this counts as a change of its own.
            let org = org.ok_or_else(|| internal("Projection lacks organization"))?;
            let mut current = locked(app, tx, org).await?;
            current.version += 1;
            let body = json!({"name":current.name,"logo_url":current.logo_url,"version":current.version+1});
            app.app()
                .organization_upsert(org, &body, &format!("{key}:{}", current.version))
                .await?;
            save_org(app, tx, &current).await?;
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
            app.app().organization_invitation_action(org.ok_or_else(||internal("Invitation notification lacks organization"))?,field(p,"invite")?,"notify",&json!({"proof_token":proof,"notification":{"type":notifications::wire_type("invite.sent")?,"key":key,"data":{"org_id":org,"org_name":p["org_name"],"details":p["data"]},"metadata":{}}}),key).await?;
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
            let proof = app_proof(app, "tings.send", key).await?;
            let notification = json!({"type":notifications::wire_type(event_kind)?,"for":recipient,"key":key,"data":{"org_id":org,"org_name":p["org_name"],"details":p["data"],"url":format!("{}/orgs/{}",app.config.public_url,org)},"metadata":{}});
            let removed = event_kind == "member.removed"
                || (event_kind == "owner.removed" && p["data"]["also_remove"] == true);
            if removed {
                app.app()
                    .organization_account_action(
                        org,
                        recipient,
                        "notify-linked",
                        &json!({"proof_token":proof,"notification":notification}),
                        &format!("{key}:linked"),
                    )
                    .await?;
                return Ok(());
            }
            let r = app
                .http
                .post(format!(
                    "{}/v1/tings",
                    app.config.ting_url.trim_end_matches('/')
                ))
                .bearer_auth(&proof)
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
/// Accounts pushes its events, and they are saved before they are acknowledged. They are worked through
/// from our own table: at once, and every two seconds for what had to wait. That is an event whose
/// organization is not saved yet, or one that failed.
pub(crate) async fn events(app: &App) {
    let saved = Notify::new();
    let process = async {
        while !app.stopping() {
            if let Err(e) = process_events(app).await {
                tracing::warn!(code=%e.0.code,"Accounts events will be processed later");
            }
            tokio::select! {
                _ = saved.notified() => {},
                _ = pause(app) => {},
            }
        }
    };
    tokio::join!(receive_events(app, &saved), process);
}
async fn receive_events(app: &App, saved: &Notify) {
    while !app.stopping() {
        match cursor(app).await {
            Ok(cursor) => {
                let receiver = EventReceiver::new(
                    app.accounts.clone(),
                    APP_ID,
                    &app.config.app_secret,
                    EventFeed::WorkEvents,
                    RECEIVER,
                )
                .starting_after(cursor);
                // It connects again by itself, and ends only when Accounts refuses.
                let refused = tokio::select! {
                    _ = app.stopped() => return,
                    refused = receiver.run(|received| save_received(app, saved, received)) => refused,
                };
                tracing::error!(code=%refused.code(),"Accounts refused to send its events; trying again in a minute");
            }
            Err(e) => {
                tracing::warn!(code=%e.0.code,"Accounts events wait for the database");
            }
        }
        tokio::select! {
            _ = app.stopped() => {},
            _ = tokio::time::sleep(std::time::Duration::from_secs(60)) => {},
        }
    }
}
/// `Ok` acknowledges it.
async fn save_received(app: &App, saved: &Notify, received: Received) -> ApiResult<()> {
    let result = match received {
        Received::Event(event) => save_events(app, &[(event.id, event.data)], Some(event.id)).await,
        Received::Reset => read_all_events(app).await,
        _ => Ok(()),
    };
    match &result {
        Ok(()) => saved.notify_one(),
        Err(e) => {
            tracing::warn!(code=%e.0.code,"An Accounts event was not saved; it will come again")
        }
    }
    result
}
/// The last event that was saved.
async fn cursor(app: &App) -> ApiResult<i64> {
    let cursor: Option<Value> =
        sqlx::query_scalar("SELECT value FROM service_state WHERE key='accounts_cursor'")
            .fetch_optional(&app.db)
            .await?;
    Ok(cursor.and_then(|v| v.as_i64()).unwrap_or(0))
}
/// Saves events with their numbers and, in the same transaction, how far we are. One that is there
/// already stays as it is.
async fn save_events(app: &App, events: &[(i64, Value)], cursor: Option<i64>) -> ApiResult<()> {
    let mut tx = app.db.begin().await?;
    for (number, event) in events {
        let (id, org) = match (event["event_id"].as_str(), event["org_id"].as_str()) {
            (Some(id), Some(org)) => (id.to_owned(), org),
            // Kept for a person to look at. It belongs to no organization, so it is never processed.
            _ => {
                tracing::error!(number, "Accounts sent an event that cannot be read");
                (format!("unreadable:{number}"), "")
            }
        };
        sqlx::query("INSERT INTO accounts_event_inbox(event_id,org_id,cursor,payload) VALUES($1,$2,$3,$4) ON CONFLICT(event_id) DO NOTHING").bind(id).bind(org).bind(number).bind(event).execute(&mut *tx).await?;
    }
    if let Some(cursor) = cursor {
        sqlx::query("INSERT INTO service_state(key,value) VALUES('accounts_cursor',$1) ON CONFLICT(key) DO UPDATE SET value=$1").bind(json!(cursor)).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}
/// Accounts says that events may be missing. It keeps them all, so it says that only after it went
/// back to a backup. New events then have numbers that we have seen for others: so read from the
/// first one, not from our cursor, and leave out what we have by its id.
async fn read_all_events(app: &App) -> ApiResult<()> {
    let mut after = 0;
    loop {
        let page = app.app().organization_events(after).await?;
        let items = page["items"].as_array().cloned().unwrap_or_default();
        if items.is_empty() {
            return save_events(app, &[], Some(after)).await;
        }
        let events = items
            .into_iter()
            .map(|event| match event["cursor"].as_i64() {
                Some(number) if number > after => {
                    after = number;
                    Ok((number, event))
                }
                _ => Err(internal("Accounts listed its events out of order")),
            })
            .collect::<ApiResult<Vec<_>>>()?;
        save_events(app, &events, None).await?;
    }
}
/// One at a time, oldest first. One that fails stays for the next round and holds up no other.
async fn process_events(app: &App) -> ApiResult<()> {
    let mut last = (i64::MIN, String::new());
    while !app.stopping() {
        let mut tx = app.begin_long().await?;
        let next: Option<(i64, String, Value)> = sqlx::query_as("SELECT cursor,event_id,payload FROM accounts_event_inbox i WHERE NOT processed AND (cursor,event_id)>($1,$2) AND EXISTS(SELECT 1 FROM organizations o WHERE o.org_id=i.org_id) ORDER BY cursor,event_id LIMIT 1 FOR UPDATE SKIP LOCKED").bind(last.0).bind(&last.1).fetch_optional(&mut **tx).await?;
        let Some((number, id, event)) = next else {
            break;
        };
        match process_event(app, &mut tx, &id, &event).await {
            Ok(()) => tx.commit().await?,
            // Accounts is away, so the others would wait for it too.
            Err(e) if matches!(e.0.status, 429 | 502..=504) => return Err(e),
            Err(e) => {
                tracing::warn!(code=%e.0.code,event=%id,"An Accounts event will be processed later");
            }
        }
        last = (number, id);
    }
    Ok(())
}
async fn process_event(
    app: &App,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: &str,
    event: &Value,
) -> ApiResult<()> {
    let org_id = field(event, "org_id")?;
    let account = field(event, "account_uuid")?;
    let kind = field(event, "kind")?;
    let occurred = event["occurred_at"]
        .as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|x| x.timestamp())
        .unwrap_or_else(now);
    sqlx::query("INSERT INTO audit_events(org_id,event_key,occurred_at,kind,actor,member,app,data) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(event_key) DO NOTHING").bind(org_id).bind(format!("accounts:{id}")).bind(occurred).bind(kind).bind(event["actor_id"].as_str().unwrap_or(account)).bind(account).bind(event["app_id"].as_str()).bind(event.get("details").cloned().unwrap_or(json!({}))).execute(&mut **tx).await?;
    if kind.contains("profile")
        || kind.contains("photo")
        || kind.contains("id.changed")
        || kind.contains("id_changed")
        || kind == "account.rename"
    {
        let mut org = locked(app, tx, org_id).await?;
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
                    save_org(app, tx, &org).await?;
                }
                Err(error) if error.status() == Some(404) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    live::changed(tx, org_id).await?;
    sqlx::query("UPDATE accounts_event_inbox SET processed=true WHERE event_id=$1")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
async fn expire_votes(app: &App) -> ApiResult<()> {
    if !claim(app, "votes_due", 2.0).await? {
        return Ok(());
    }
    let mut tx = app.db.begin().await?;
    let rows=sqlx::query("SELECT state FROM organizations WHERE jsonb_path_exists(state,'$.votes.* ? (@.status == \"open\")') FOR UPDATE SKIP LOCKED").fetch_all(&mut *tx).await?;
    for row in rows {
        let mut org = links::open(app, row.get("state"))?;
        let mut out = Outcome::default();
        reconcile_votes(&mut org, now(), &mut out)?;
        if !out.events.is_empty() {
            org.version += 1;
            save_org(app, &mut tx, &org).await?;
            effects(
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

#[cfg(test)]
mod tests;
