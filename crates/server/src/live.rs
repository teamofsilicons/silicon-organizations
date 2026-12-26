//! One server-owned Ting receiver per open view. The browser never supplies a
//! receiver address or receives Accounts/Ting credentials. Only empty refresh
//! hints travel through anonymous Ting sessions; account notifications keep
//! their existing durable, account-wide delivery.
use super::*;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use std::{convert::Infallible, time::Duration};
use ting_client::{
    Prepared, ProofOperation,
    websocket::{Event, WebSocket},
};
use tokio::sync::{broadcast, mpsc};
use tokio_stream::wrappers::ReceiverStream;

type Sender = mpsc::Sender<std::result::Result<SseEvent, Infallible>>;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/v1/orgs/{org}/events", get(events))
        .route("/v1/orgs/{org}/events/tickets", post(ticket))
}

/// PostgreSQL delivers this only when the surrounding mutation commits.
pub async fn changed(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, org: &str) -> ApiResult<()> {
    sqlx::query("SELECT pg_notify('organizations_changed', $1)")
        .bind(org)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// One database listener per API process, including across replicas. Periodic
/// reconciliation below also recovers notifications lost during reconnects.
pub async fn listen_changes(app: App) {
    loop {
        let result: std::result::Result<(), sqlx::Error> = async {
            let mut listener = sqlx::postgres::PgListener::connect_with(&app.db).await?;
            listener.listen("organizations_changed").await?;
            let _ = app.live_changes.send(None);
            loop {
                let message = listener.recv().await?;
                let _ = app.live_changes.send(Some(message.payload().to_owned()));
            }
        }
        .await;
        if result.is_err() {
            tracing::warn!("Live organization updates disconnected; retrying");
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

fn emit(tx: &Sender, name: &str, data: Value) -> bool {
    tx.try_send(Ok(SseEvent::default().event(name).data(data.to_string())))
        .is_ok()
}

fn ting_error(_: ting_client::Error) -> ApiError {
    ApiError(DomainError::new(
        503,
        "live_updates_unavailable",
        "Live updates are temporarily unavailable.",
        "Refresh normally; live updates will reconnect.",
    ))
}

/// Long enough to open a stream, too short to be worth stealing.
const TICKET_LIFETIME: i64 = 30;

/// A page cannot send a bearer with a stream, and its site keeps the sign-in out of the browser.
/// The site's server asks for this instead: one stream, for this member and organization, once.
async fn ticket(
    State(app): State<App>,
    Path(org): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let org = handle(&org)?;
    let a = actor(&app, &headers).await?;
    load(&app, &org).await?.member(&a.account.uuid)?;
    let mut random = [0u8; 32];
    aes_gcm::aead::OsRng.fill_bytes(&mut random);
    let ticket = URL_SAFE_NO_PAD.encode(random);
    let expires_at = now() + TICKET_LIFETIME;
    sqlx::query("DELETE FROM live_tickets WHERE expires_at<=$1")
        .bind(now())
        .execute(&app.db)
        .await?;
    sqlx::query(
        "INSERT INTO live_tickets(digest,org_id,token_cipher,expires_at) VALUES($1,$2,$3,$4)",
    )
    .bind(Sha256::digest(&ticket).to_vec())
    .bind(&org)
    .bind(app.seal(&json!(a.token))?)
    .bind(expires_at)
    .execute(&app.db)
    .await?;
    let url = format!(
        "{}/v1/orgs/{org}/events?ticket={ticket}",
        app.config.backend_url
    );
    Ok((
        StatusCode::CREATED,
        Json(json!({"url":url,"expires_at":expires_at})),
    )
        .into_response())
}

/// The sign-in a ticket stands for. Using a ticket ends it.
async fn redeem(app: &App, org: &str, ticket: &str, headers: &HeaderMap) -> ApiResult<HeaderMap> {
    let refused = |message: &str| {
        ApiError(DomainError::new(
            401,
            "invalid_ticket",
            message,
            "Ask for a new ticket and open the stream within 30 seconds.",
        ))
    };
    if headers
        .get("origin")
        .is_some_and(|origin| origin.as_bytes() != app.config.public_url.as_bytes())
    {
        return Err(refused("Only the Organizations site can use this ticket."));
    }
    let sealed: Option<String> = sqlx::query_scalar(
        "DELETE FROM live_tickets WHERE digest=$1 AND org_id=$2 AND expires_at>$3 RETURNING token_cipher",
    )
    .bind(Sha256::digest(ticket).to_vec())
    .bind(org)
    .bind(now())
    .fetch_optional(&app.db)
    .await?;
    let sealed = sealed.ok_or_else(|| refused("This ticket was already used or has expired."))?;
    let token = app.unseal(&sealed)?;
    let bearer = format!("Bearer {}", token.as_str().unwrap_or_default());
    let mut signed = HeaderMap::new();
    signed.insert("authorization", bearer.parse().map_err(internal)?);
    Ok(signed)
}

#[derive(serde::Deserialize)]
struct Opening {
    ticket: Option<String>,
}
async fn events(
    State(app): State<App>,
    Path(org): Path<String>,
    Query(opening): Query<Opening>,
    mut headers: HeaderMap,
) -> ApiResult<Response> {
    let org = handle(&org)?;
    if app.stopping() {
        return Err(ting_error(ting_client::Error::network()));
    }
    if let Some(ticket) = &opening.ticket {
        headers = redeem(&app, &org, ticket, &headers).await?;
    }
    let a = actor(&app, &headers).await?;
    // Authorize before allocating a receiver, and subscribe before taking the
    // snapshot so a concurrent commit cannot fall into a registration gap.
    load(&app, &org).await?.member(&a.account.uuid)?;
    let slot = app.live_slots.clone().try_acquire_owned().map_err(|_| {
        ApiError(DomainError::new(
            429,
            "live_session_limit",
            "Too many live views are open.",
            "Close an unused view and retry.",
        ))
    })?;
    if !app.catalog_ready.load(std::sync::atomic::Ordering::Acquire) {
        return Err(ting_error(ting_client::Error::network()));
    }
    let changes = app.live_changes.subscribe();
    let client = ting_client::Client::new(&app.config.ting_url).map_err(ting_error)?;
    let mut socket = WebSocket::connect(&client).await.map_err(ting_error)?;
    socket
        .register(&[APP_ID.to_owned()], None)
        .await
        .map_err(ting_error)?;
    let digest = snapshot(&app, &org, &a).await?;
    let (tx, rx) = mpsc::channel(8);
    emit(
        &tx,
        "ready",
        json!({"session_id":socket.session_id(),"account_uuid":a.account.uuid,"org_id":org}),
    );
    tokio::spawn(async move {
        let _slot = slot;
        // Dropping the response cancels in-flight work as well as the socket.
        tokio::select! {
            _ = tx.closed() => {},
            _ = app.stopped() => { emit(&tx, "reconnect", json!({})); },
            result = receive(&app, &org, &a, socket, changes, digest, &tx) => {
                if let Err(error) = result {
                    let name = if matches!(error.0.status, 401 | 403 | 404) { "closed" } else { "unavailable" };
                    emit(&tx, name, json!({}));
                }
            }
        }
    });
    let mut response = Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(10)))
        .into_response();
    response
        .headers_mut()
        .insert("cache-control", "no-store, no-transform".parse().unwrap());
    response
        .headers_mut()
        .insert("x-accel-buffering", "no".parse().unwrap());
    Ok(response)
}

/// The log as one member reads it: $1 is the organization, $2 the member, $3 the votes about them that
/// have ended, `Organization::ended_votes`. Pages, their cursors and live views all start with this.
macro_rules! log_of_member {
    () => {
        "FROM audit_events WHERE org_id=$1 AND (hidden_from IS DISTINCT FROM $2 OR data->>'vote'=ANY($3))"
    };
}
pub(crate) use log_of_member;

/// Use the exact view authority, excluding the global version: changing a
/// hidden vote must not even produce a timing hint for its target.
fn visible_state(org: &Organization, account: &str) -> ApiResult<Value> {
    let mut view = org.visible(account)?;
    view["org"].as_object_mut().unwrap().remove("version");
    Ok(view)
}

pub(crate) async fn snapshot(app: &App, org_id: &str, actor: &Actor) -> ApiResult<Vec<u8>> {
    let account = verified_account(app, &actor.token).await?;
    if account.uuid != actor.account.uuid {
        return Err(DomainError::forbidden("The active account changed. Reopen this view.").into());
    }
    let org = load(app, org_id).await?;
    let view = visible_state(&org, &account.uuid)?;
    let caps = org.capabilities(&account.uuid);
    let scoped: Vec<String> = caps
        .team_admins
        .iter()
        .filter_map(|id| org.teams.get(id))
        .flat_map(|t| t.members.iter().cloned())
        .collect();
    // Mirrors the unfiltered logs endpoint, including team scope and private votes.
    let cursor: i64 = sqlx::query_scalar(concat!(
        "SELECT COALESCE(MAX(id),0) ",
        log_of_member!(),
        " AND ($4 OR member=ANY($5) OR actor=ANY($5))"
    ))
    .bind(org_id)
    .bind(&account.uuid)
    .bind(org.ended_votes(&account.uuid))
    .bind(caps.admin)
    .bind(&scoped)
    .fetch_one(&app.db)
    .await?;
    Ok(Sha256::digest(serde_json::to_vec(&json!([view, cursor])).map_err(internal)?).to_vec())
}

async fn receive(
    app: &App,
    org: &str,
    actor: &Actor,
    mut socket: WebSocket,
    mut changes: broadcast::Receiver<Option<String>>,
    mut digest: Vec<u8>,
    tx: &Sender,
) -> ApiResult<()> {
    let session_id = socket.session_id().to_owned();
    // Not all at the same moment, when many views were opened together.
    let lifetime = Duration::from_secs(rand::random_range(240..=300));
    let lifetime = tokio::time::sleep(lifetime);
    tokio::pin!(lifetime);
    let mut check = tokio::time::interval(Duration::from_secs(20));
    check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = &mut lifetime => { emit(tx, "reconnect", json!({})); return Ok(()); },
            event = socket.next_event() => {
                let event = event.map_err(ting_error)?;
                if is_refresh(&event, &session_id) {
                    // Authority may have changed after publishing the hint.
                    snapshot(app, org, actor).await?;
                    if !emit(tx, "refresh", json!({})) { return Ok(()); }
                }
            },
            change = changes.recv() => {
                if matches!(&change, Ok(Some(id)) if id != org) { continue; }
                reconcile(app, org, actor, &mut socket, &mut digest).await?;
            },
            _ = check.tick() => {
                reconcile(app, org, actor, &mut socket, &mut digest).await?;
            }
        }
    }
}

fn is_refresh(event: &Event, session_id: &str) -> bool {
    matches!(event, Event::Tings {session_id: Some(id), tings, ..}
        if id == session_id && tings.iter().any(|t| t["type"] == notifications::REFRESH_TYPE
            && t["session_id"] == session_id && t["for"].is_null() && t["data"] == json!({})))
}

async fn reconcile(
    app: &App,
    org: &str,
    actor: &Actor,
    socket: &mut WebSocket,
    digest: &mut Vec<u8>,
) -> ApiResult<()> {
    let next = snapshot(app, org, actor).await?;
    if next == *digest {
        return Ok(());
    }
    let key = format!("orgs-live:{}", uuid::Uuid::new_v4());
    let body = json!({"type":notifications::REFRESH_TYPE,"session_id":socket.session_id(),"key":key,"data":{},"metadata":{}});
    let request = Prepared::new(
        ProofOperation::Send,
        serde_json::to_vec(&body).map_err(internal)?,
    )
    .map_err(ting_error)?;
    let proof = worker::app_proof(app, "tings.send", &key).await?;
    // These are disposable hints, never durable lifecycle events. On an
    // uncertain send, close and refetch on reconnect instead of replaying it.
    socket.send(&request, &proof).await.map_err(ting_error)?;
    *digest = next;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_empty_refreshes_for_this_anonymous_receiver() {
        let valid = json!({"op":"tings","session_id":"recv_a","tings":[{
            "type":notifications::REFRESH_TYPE,"session_id":"recv_a","for":null,"data":{}}]});
        assert!(is_refresh(
            &serde_json::from_value(valid.clone()).unwrap(),
            "recv_a"
        ));
        assert!(!is_refresh(
            &serde_json::from_value(valid.clone()).unwrap(),
            "recv_b"
        ));
        for (field, value) in [
            ("for", json!("someone")),
            ("data", json!({"secret":true})),
            ("type", json!("other.event")),
            ("session_id", json!("recv_b")),
        ] {
            let mut bad = valid.clone();
            bad["tings"][0][field] = value;
            assert!(!is_refresh(&serde_json::from_value(bad).unwrap(), "recv_a"));
        }
    }
}
