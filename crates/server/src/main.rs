use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, rand_core::RngCore},
};
use axum::{
    Json, Router,
    extract::{MatchedPath, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use silicon_accounts_client::AccountsClient;
use silicon_organizations_core::*;
use sqlx::{PgPool, Row};
use std::{
    collections::BTreeMap,
    fs,
    process::Command,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
mod api;
mod contacts;
mod integrations;
mod links;
mod live;
mod logos;
mod notifications;
mod people;
mod worker;
#[derive(Clone)]
pub struct App {
    pub db: PgPool,
    pub accounts: AccountsClient,
    pub config: Arc<Config>,
    pub http: reqwest::Client,
    pub cipher: Arc<Aes256Gcm>,
    pub catalog_ready: Arc<std::sync::atomic::AtomicBool>,
    pub live_changes: tokio::sync::broadcast::Sender<Option<String>>,
    pub live_slots: Arc<tokio::sync::Semaphore>,
    /// Transactions that may wait for another service at the same time, see `begin_long`.
    pub turns: Arc<tokio::sync::Semaphore>,
    /// Becomes true when this server has to stop.
    pub stop: Arc<tokio::sync::watch::Sender<bool>>,
}
/// A transaction that stays open while another service answers.
pub struct LongTx {
    tx: sqlx::Transaction<'static, sqlx::Postgres>,
    _turn: tokio::sync::OwnedSemaphorePermit,
}
impl LongTx {
    pub async fn commit(self) -> std::result::Result<(), sqlx::Error> {
        self.tx.commit().await
    }
}
impl std::ops::Deref for LongTx {
    type Target = sqlx::Transaction<'static, sqlx::Postgres>;
    fn deref(&self) -> &Self::Target {
        &self.tx
    }
}
impl std::ops::DerefMut for LongTx {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.tx
    }
}
pub struct Config {
    pub accounts_url: String,
    /// Where people sign in: set, or asked from the Accounts backend once.
    pub accounts_pages: tokio::sync::OnceCell<String>,
    pub app_secret: String,
    /// This service's pages, for links a person opens.
    pub public_url: String,
    /// This service's own address, for links a program or an image tag loads.
    pub backend_url: String,
    pub apps_url: String,
    pub contacts_url: reqwest::Url,
    pub ting_url: String,
    pub ting_app_id: String,
    pub delivery: String,
    pub environment: String,
}
impl App {
    pub fn app(&self) -> silicon_accounts_client::AppClient<'_> {
        self.accounts.as_app(APP_ID, &self.config.app_secret)
    }
    /// For a transaction that waits for another service, or that saves something beside itself on a
    /// second connection. There are fewer turns than connections, so that second one, and every
    /// short question, always finds a free connection.
    pub async fn begin_long(&self) -> ApiResult<LongTx> {
        let turn = self.turns.clone().acquire_owned();
        let Ok(turn) = tokio::time::timeout(Duration::from_secs(20), turn).await else {
            return Err(DomainError::new(
                503,
                "server_busy",
                "Too many changes are being made right now.",
                "Retry shortly with the same idempotency key.",
            )
            .into());
        };
        Ok(LongTx {
            _turn: turn.map_err(internal)?,
            tx: self.db.begin().await?,
        })
    }
    pub fn stopping(&self) -> bool {
        *self.stop.borrow()
    }
    /// Waits until this server has to stop.
    pub async fn stopped(&self) {
        let _ = self.stop.subscribe().wait_for(|stop| *stop).await;
    }
    pub fn seal(&self, value: &Value) -> ApiResult<String> {
        let mut nonce = [0u8; 12];
        aes_gcm::aead::OsRng.fill_bytes(&mut nonce);
        let clear = serde_json::to_vec(value).map_err(internal)?;
        let encrypted = self
            .cipher
            .encrypt((&nonce).into(), clear.as_ref())
            .map_err(|_| internal("Could not seal operation response"))?;
        let mut bytes = nonce.to_vec();
        bytes.extend(encrypted);
        Ok(URL_SAFE_NO_PAD.encode(bytes))
    }
    pub fn unseal(&self, value: &str) -> ApiResult<Value> {
        let bytes = URL_SAFE_NO_PAD.decode(value).map_err(internal)?;
        if bytes.len() < 13 {
            return Err(internal("Invalid sealed response"));
        }
        let clear = self
            .cipher
            .decrypt((&bytes[..12]).into(), &bytes[12..])
            .map_err(|_| internal("Could not open operation response"))?;
        serde_json::from_slice(&clear).map_err(internal)
    }
}
#[derive(Debug)]
pub struct ApiError(pub DomainError);
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            StatusCode::from_u16(self.0.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            Json(json!({"error":self.0})),
        )
            .into_response()
    }
}
impl From<DomainError> for ApiError {
    fn from(e: DomainError) -> Self {
        Self(e)
    }
}
impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        if e.as_database_error()
            .is_some_and(|e| e.is_unique_violation())
        {
            return DomainError::conflict("An operation or identifier already exists. Refresh and retry the original request.").into();
        }
        // PostgreSQL keeps every character but this one.
        if e.as_database_error()
            .and_then(|e| e.code())
            .is_some_and(|code| matches!(&*code, "22021" | "22P05"))
        {
            return DomainError::invalid("Text must not contain the character U+0000.").into();
        }
        tracing::error!(error=%e,"database operation failed");
        internal(
            "The Organizations database could not finish this operation. Retry with the same idempotency key.",
        )
    }
}
impl From<silicon_accounts_client::Error> for ApiError {
    fn from(e: silicon_accounts_client::Error) -> Self {
        if let silicon_accounts_client::Error::Api(error) = &e {
            return Self(DomainError::new(
                error.status,
                &error.code,
                &error.message,
                error.hint.clone().unwrap_or_else(|| {
                    "Retry the original operation with the same idempotency key.".into()
                }),
            ));
        }
        if let silicon_accounts_client::Error::OAuth(error) = &e {
            return Self(DomainError::new(
                error.status,
                &error.error,
                error
                    .description
                    .clone()
                    .unwrap_or_else(|| "Accounts refused the token grant.".into()),
                "Sign in again if this grant is expired or revoked.",
            ));
        }
        let status = e.status().unwrap_or(503);
        Self(DomainError::new(
            status,
            "accounts_request_failed",
            e.to_string(),
            "Retry the original operation with the same idempotency key; check Accounts sign-in and authorization.",
        ))
    }
}
impl From<reqwest::Error> for ApiError {
    fn from(_: reqwest::Error) -> Self {
        Self(DomainError::new(
            503,
            "dependency_unavailable",
            "A connected service did not answer.",
            "Retry with the same idempotency key.",
        ))
    }
}
pub type ApiResult<T> = std::result::Result<T, ApiError>;
pub fn internal(e: impl std::fmt::Display) -> ApiError {
    ApiError(DomainError::new(
        500,
        "internal_error",
        e.to_string(),
        "Retry with the same idempotency key. If it persists, use the report command.",
    ))
}
pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
pub fn field<'a>(v: &'a Value, k: &str) -> ApiResult<&'a str> {
    v[k].as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DomainError::invalid(format!("“{k}” is required.")).into())
}
pub fn bearer(headers: &HeaderMap) -> Option<String> {
    headers
        .get("authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::to_owned)
}
pub fn key(headers: &HeaderMap) -> ApiResult<String> {
    let k = headers
        .get("Idempotency-Key")
        .and_then(|x| x.to_str().ok())
        .filter(|s| !s.is_empty() && s.len() <= 200)
        .ok_or_else(|| {
            DomainError::invalid("Supply an Idempotency-Key of 1–200 characters for this mutation.")
        })?;
    Ok(k.into())
}
pub struct Actor {
    pub account: Account,
    pub token: String,
}
async fn verified_account(app: &App, token: &str) -> ApiResult<Account> {
    let invalid = || {
        DomainError::new(
            401,
            "invalid_access_token",
            "Use an active access token issued for silicon-organizations.",
            "Refresh the app token through your original sign-in.",
        )
    };
    // Asked together, judged in order: the profile counts only once the token is known to be live.
    let accounts = app.app();
    let (live, profile) = tokio::join!(
        accounts.introspect(token),
        accounts.organization_actor(token)
    );
    let live = live.map_err(|_| {
        DomainError::new(
            503,
            "accounts_unavailable",
            "Accounts could not verify this token.",
            "Retry shortly.",
        )
    })?;
    if !live.active
        || live.token_type.as_deref() != Some("access_token")
        || live.client_id.as_deref() != Some(APP_ID)
        || live.sub.as_deref().is_none_or(str::is_empty)
    {
        return Err(invalid().into());
    }
    let account = parse_account(&profile?)?;
    if live.sub.as_deref() != Some(&account.uuid) {
        return Err(invalid().into());
    }
    Ok(account)
}
pub async fn actor(app: &App, headers: &HeaderMap) -> ApiResult<Actor> {
    let token = bearer(headers)
        .filter(|t| !t.is_empty() && t.len() <= 16384)
        .ok_or_else(|| {
            DomainError::new(
                401,
                "authentication_required",
                "Sign in to Silicon Organizations first.",
                "Use the silicon-organizations access token from Accounts.",
            )
        })?;
    let account = verified_account(app, &token).await?;
    let enroll_app = app.clone();
    let enroll_uuid = account.uuid.clone();
    let enroll_token = token.clone();
    tokio::spawn(async move {
        if let Err(e) = worker::enroll(&enroll_app, &enroll_uuid, &enroll_token).await {
            tracing::debug!(error=%e.0.code,"Ting enrollment will retry on the next signed-in request");
        }
    });
    Ok(Actor { account, token })
}
pub fn parse_account(v: &Value) -> ApiResult<Account> {
    let x = v.get("account").unwrap_or(v);
    let mut a: Account = serde_json::from_value(x.clone()).map_err(internal)?;
    if a.org_id.is_none() {
        a.org_id = x
            .pointer("/org/org_id")
            .or_else(|| x.pointer("/organization/org_id"))
            .and_then(Value::as_str)
            .map(str::to_owned);
    }
    Ok(a)
}
pub struct Operation {
    pub id: String,
    pub response: Option<Value>,
}
pub async fn operation(
    app: &App,
    actor: &str,
    key: &str,
    path: &str,
    body: &Value,
) -> ApiResult<Operation> {
    let hash = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&json!({"path":path,"body":body})).map_err(internal)?)
    );
    sqlx::query("INSERT INTO operations(actor,key,request_hash,operation_id,created_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(actor,key) DO NOTHING").bind(actor).bind(key).bind(&hash).bind(uuid::Uuid::new_v4().to_string()).bind(now()).execute(&app.db).await?;
    let row=sqlx::query("SELECT request_hash,operation_id,response_cipher,status FROM operations WHERE actor=$1 AND key=$2").bind(actor).bind(key).fetch_one(&app.db).await?;
    if row.get::<String, _>("request_hash") != hash {
        return Err(DomainError::conflict("This idempotency key was already used for different input. Retry the original request or choose a new key for a new action.").into());
    }
    let result: Option<String> = row.get("response_cipher");
    Ok(Operation {
        id: row.get("operation_id"),
        response: result.map(|s| app.unseal(&s)).transpose()?,
    })
}
pub async fn finish(
    app: &App,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    op: &str,
    response: &Value,
) -> ApiResult<()> {
    sqlx::query("UPDATE operations SET status='done',response_cipher=$2 WHERE operation_id=$1")
        .bind(op)
        .bind(app.seal(response)?)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
pub async fn prepared_load(app: &App, operation: &str, step: &str) -> ApiResult<Option<Value>> {
    let saved: Option<String> = sqlx::query_scalar(
        "SELECT request_cipher FROM operation_steps WHERE operation_id=$1 AND step=$2",
    )
    .bind(operation)
    .bind(step)
    .fetch_optional(&app.db)
    .await?;
    saved.map(|v| app.unseal(&v)).transpose()
}
pub async fn prepared(app: &App, operation: &str, step: &str, body: &Value) -> ApiResult<Value> {
    sqlx::query("INSERT INTO operation_steps(operation_id,step,request_cipher) VALUES($1,$2,$3) ON CONFLICT(operation_id,step) DO NOTHING").bind(operation).bind(step).bind(app.seal(body)?).execute(&app.db).await?;
    let mut value = prepared_load(app, operation, step)
        .await?
        .ok_or_else(|| internal("Prepared operation not found."))?;
    // Current credentials may refresh without changing the account or logical request.
    if let Some(token) = body.get("actor_token") {
        value["actor_token"] = token.clone();
    }
    Ok(value)
}
pub async fn load(app: &App, org: &str) -> ApiResult<Organization> {
    load_with(app, &app.db, org).await
}
/// Inside a transaction, read with it: a second connection may not be free.
pub async fn load_with<'c>(
    app: &App,
    db: impl sqlx::PgExecutor<'c>,
    org: &str,
) -> ApiResult<Organization> {
    let v: Option<Value> = sqlx::query_scalar("SELECT state FROM organizations WHERE org_id=$1")
        .bind(org)
        .fetch_optional(db)
        .await?;
    links::open(
        app,
        v.ok_or_else(|| DomainError::missing("Organization not found."))?,
    )
}
pub async fn locked(
    app: &App,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: &str,
) -> ApiResult<Organization> {
    let v: Option<Value> =
        sqlx::query_scalar("SELECT state FROM organizations WHERE org_id=$1 FOR UPDATE")
            .bind(org)
            .fetch_optional(&mut **tx)
            .await?;
    links::open(
        app,
        v.ok_or_else(|| DomainError::missing("Organization not found."))?,
    )
}
pub async fn save_org(
    app: &App,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: &Organization,
) -> ApiResult<()> {
    let members: Option<Value> =
        sqlx::query_scalar("SELECT state->'members' FROM organizations WHERE org_id=$1")
            .bind(&org.org_id)
            .fetch_optional(&mut **tx)
            .await?
            .flatten();
    sqlx::query("UPDATE organizations SET state=$2,updated_at=$3 WHERE org_id=$1")
        .bind(&org.org_id)
        .bind(links::close(app, org, members.as_ref())?)
        .bind(now())
        .execute(&mut **tx)
        .await?;
    for invite in org.invites.values() {
        sqlx::query("INSERT INTO invitations(id,org_id,target,status,expires_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(id) DO UPDATE SET status=$4,expires_at=$5").bind(&invite.id).bind(&org.org_id).bind(&invite.target).bind(&invite.status).bind(invite.expires_at).execute(&mut **tx).await?;
    }
    live::changed(tx, &org.org_id).await?;
    Ok(())
}
pub async fn enqueue(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: Option<&str>,
    kind: &str,
    key: &str,
    payload: Value,
) -> ApiResult<()> {
    sqlx::query("INSERT INTO outbox(org_id,kind,event_key,payload,created_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(event_key) DO NOTHING").bind(org).bind(kind).bind(key).bind(payload).bind(now()).execute(&mut **tx).await?;
    Ok(())
}
pub async fn effects(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: &Organization,
    out: &Outcome,
    op: &str,
) -> ApiResult<()> {
    for (i, e) in out.events.iter().enumerate() {
        sqlx::query("INSERT INTO audit_events(org_id,event_key,occurred_at,kind,actor,member,team,app,data,hidden_from) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(event_key) DO NOTHING").bind(&org.org_id).bind(format!("{op}:event:{i}")).bind(now()).bind(&e.kind).bind(&e.actor).bind(&e.member).bind(&e.team).bind(&e.app).bind(&e.data).bind(&e.hidden_from).execute(&mut **tx).await?;
    }
    people::record_events(tx, org, out, op).await?;
    for (i, n) in out.notifications.iter().enumerate() {
        enqueue(
            tx,
            Some(&org.org_id),
            "notification",
            &format!("{op}:notification:{i}"),
            json!({"kind":n.kind,"recipient":n.recipient,"data":n.data,"org_name":org.name}),
        )
        .await?;
    }
    for uuid in &out.closed_accounts {
        enqueue(
            tx,
            Some(&org.org_id),
            "close",
            &format!("{op}:close:{uuid}"),
            json!({"uuid":uuid}),
        )
        .await?;
    }
    if out.policies_changed {
        for m in org.members.values().filter(|m| m.removed_at.is_none()) {
            let mut policy =
                serde_json::to_value(org.effective_access(&m.account.uuid)?).map_err(internal)?;
            policy["version"] = (org.version + 2).into();
            enqueue(
                tx,
                Some(&org.org_id),
                "policy",
                &format!("{op}:policy:{}", m.account.uuid),
                json!({"uuid":m.account.uuid,"policy":policy}),
            )
            .await?;
        }
    }
    Ok(())
}
/// The program runs. It asks nobody.
async fn healthz() -> Json<Value> {
    Json(json!({"alive":true,"service":APP_ID,"version":env!("CARGO_PKG_VERSION")}))
}

static STARTED: OnceLock<Instant> = OnceLock::new();
static REQUESTS_TOTAL: AtomicU64 = AtomicU64::new(0);
static REQUESTS_BY_ENDPOINT: OnceLock<Mutex<BTreeMap<String, u64>>> = OnceLock::new();

async fn count_requests(request: Request, next: Next) -> Response {
    STARTED.get_or_init(Instant::now);
    let endpoint = request
        .extensions()
        .get::<MatchedPath>()
        .map(|matched| matched.as_str().to_owned())
        .unwrap_or_else(|| "<unmatched>".to_owned());
    if !matches!(endpoint.as_str(), "/health" | "/healthz" | "/readyz") {
        REQUESTS_TOTAL.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut by_endpoint) = REQUESTS_BY_ENDPOINT
            .get_or_init(|| Mutex::new(BTreeMap::new()))
            .lock()
        {
            *by_endpoint.entry(endpoint).or_default() += 1;
        }
    }
    next.run(request).await
}

async fn health() -> Json<Value> {
    Json(health_snapshot())
}

fn health_snapshot() -> Value {
    let by_endpoint = REQUESTS_BY_ENDPOINT
        .get_or_init(|| Mutex::new(BTreeMap::new()))
        .lock()
        .map(|values| values.clone())
        .unwrap_or_default();
    let (memory_used, memory_total) = memory();
    let (storage_used, storage_total) = storage();
    json!({
        "status": "ok", "service": APP_ID,
        "uptime_seconds": STARTED.get_or_init(Instant::now).elapsed().as_secs(),
        "memory": {"used_bytes": memory_used, "total_bytes": memory_total},
        "storage": {"used_bytes": storage_used, "total_bytes": storage_total},
        "requests_total": REQUESTS_TOTAL.load(Ordering::Relaxed),
        "requests_by_endpoint": by_endpoint,
        "process": {"pid": std::process::id()}
    })
}

fn memory() -> (Option<u64>, Option<u64>) {
    let used = fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status.lines().find_map(|line| {
                line.strip_prefix("VmRSS:")?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
                    .map(|kb| kb * 1024)
            })
        });
    let total = fs::read_to_string("/proc/meminfo").ok().and_then(|info| {
        info.lines().find_map(|line| {
            line.strip_prefix("MemTotal:")?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
                .map(|kb| kb * 1024)
        })
    });
    (used, total)
}

fn storage() -> (Option<u64>, Option<u64>) {
    let Ok(output) = Command::new("df").args(["-kP", "/"]).output() else {
        return (None, None);
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let Some(line) = stdout.lines().nth(1) else {
        return (None, None);
    };
    let mut fields = line.split_whitespace();
    let total = fields
        .nth(1)
        .and_then(|value| value.parse::<u64>().ok())
        .map(|kb| kb * 1024);
    let used = fields
        .next()
        .and_then(|value| value.parse::<u64>().ok())
        .map(|kb| kb * 1024);
    (used, total)
}

#[cfg(test)]
mod health_tests {
    #[test]
    fn health_snapshot_has_stable_fields() {
        let value = super::health_snapshot();
        for field in [
            "status",
            "service",
            "uptime_seconds",
            "memory",
            "storage",
            "requests_total",
            "requests_by_endpoint",
            "process",
        ] {
            assert!(value.get(field).is_some(), "missing health field {field}");
        }
        assert_eq!(value["status"], "ok");
    }
}
/// It can work: its database answers, and it is not about to stop. Other services do not count.
async fn readyz(State(app): State<App>) -> Response {
    let database = async {
        let question = sqlx::query("SELECT 1").execute(&app.db);
        matches!(
            tokio::time::timeout(Duration::from_secs(3), question).await,
            Ok(Ok(_))
        )
    };
    let ready = !app.stopping() && database.await;
    let status = if ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let body = json!({"ready":ready,"service":APP_ID,"version":env!("CARGO_PKG_VERSION")});
    (status, Json(body)).into_response()
}
async fn meta(State(app): State<App>) -> Json<Value> {
    let (pages, backend) = (&app.config.public_url, &app.config.backend_url);
    let accounts_pages = accounts_pages(&app)
        .await
        .inspect_err(|e| tracing::warn!(error=%e,"the Accounts sign-in address is unknown"))
        .ok();
    Json(
        json!({"app_id":APP_ID,"accounts_url":accounts_pages,"accounts_backend_url":app.config.accounts_url,"public_url":pages,"backend_url":backend,"version":env!("CARGO_PKG_VERSION"),"docs_url":format!("{pages}/docs"),"interface_api_documentation_url":format!("{pages}/docs/interfaces"),"openapi_url":format!("{backend}/v1/openapi.json"),"telemetry":false}),
    )
}
/// A company that runs its own Accounts sets only its backend; the sign-in page is read from there.
async fn accounts_pages(app: &App) -> anyhow::Result<&String> {
    app.config
        .accounts_pages
        .get_or_try_init(|| async {
            let found = app.accounts.oidc_discovery().await?;
            let page = reqwest::Url::parse(&found.authorization_endpoint)?;
            // Accounts itself may be a copy that still names the live page.
            if is_practice(&app.config.environment) && endpoints::is_live(page.as_str()) {
                anyhow::bail!("Accounts names the live sign-in page. Set SILICON_ACCOUNTS_URL.");
            }
            endpoints::address(&page.origin().ascii_serialization())
                .map_err(|e| anyhow::anyhow!(e.message))
        })
        .await
}
fn configure_tls() {
    // Accounts/reqwest and Ting enable different rustls providers. WebSocket TLS
    // needs an explicit process default when both providers are compiled in.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

#[cfg(test)]
#[test]
fn websocket_tls_config_has_an_unambiguous_provider() {
    configure_tls();
    let _ = rustls::ClientConfig::builder()
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth();
}

#[tokio::test]
#[ignore = "requires ORGANIZATIONS_TEST_TING_URL pointing to an HTTPS Ting service"]
async fn secure_ting_receiver_connects() {
    configure_tls();
    let origin = std::env::var("ORGANIZATIONS_TEST_TING_URL").unwrap();
    assert!(origin.starts_with("https://"));
    let client = ting_client::Client::new(&origin).unwrap();
    let receiver = ting_client::websocket::WebSocket::connect(&client)
        .await
        .unwrap();
    assert!(receiver.session_id().starts_with("recv_"));
    drop(receiver);
}

fn env(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.into())
}
/// One JSON object per line, except on a developer's own computer.
fn configure_logs() {
    let logs = tracing_subscriber::fmt().with_env_filter(env("ORGANIZATIONS_LOG", "info"));
    if env("ORGANIZATIONS_ENVIRONMENT", "development") == "development" {
        logs.init();
    } else {
        logs.json().flatten_event(true).init();
    }
}

fn main() -> anyhow::Result<()> {
    configure_tls();
    configure_logs();
    let mut runtime = tokio::runtime::Builder::new_multi_thread();
    // Tokio reads this setting by itself. Without it, it would start a thread for every core of the
    // machine, which is far more than one small copy may use.
    if env("TOKIO_WORKER_THREADS", "").is_empty() {
        runtime.worker_threads(2);
    }
    let runtime = runtime.enable_all().build()?;
    let command = std::env::args().nth(1);
    let result = match command.as_deref() {
        None | Some("serve") => runtime.block_on(serve()),
        Some("migrate") => runtime.block_on(async { migrate(&database(1).await?).await }),
        Some(other) => Err(anyhow::anyhow!(
            "Unknown command “{other}”. Use serve or migrate."
        )),
    };
    runtime.shutdown_timeout(Duration::from_secs(1));
    result
}

/// Only `production` uses our live services by itself, and a developer's own computer as before.
/// Any other copy, such as one that practises with copied data, could send real people messages. It
/// must be told every address, and may not be told a live one.
fn is_practice(environment: &str) -> bool {
    !matches!(environment, "production" | "development")
}
fn check_practice(
    environment: &str,
    setting: impl Fn(&str) -> Option<String>,
) -> anyhow::Result<()> {
    if !is_practice(environment) {
        return Ok(());
    }
    for (endpoint, needed) in [
        (&endpoints::ACCOUNTS_BACKEND, true),
        (&endpoints::TING_BACKEND, true),
        (&endpoints::CONTACTS_BACKEND, true),
        (&endpoints::APPS_BACKEND, true),
        (&endpoints::ORGANIZATIONS_BACKEND, true),
        // Without it, Accounts is asked.
        (&endpoints::ACCOUNTS, false),
    ] {
        let name = endpoint.env;
        match setting(name).filter(|value| !value.trim().is_empty()) {
            None if needed => anyhow::bail!(
                "{name} is missing. With ORGANIZATIONS_ENVIRONMENT “{environment}” every address must be set, so that nothing reaches a live service."
            ),
            Some(value) if endpoints::is_live(&value) => anyhow::bail!(
                "{name} is the address of a live service. Only ORGANIZATIONS_ENVIRONMENT “production” may use it, not “{environment}”."
            ),
            _ => {}
        }
    }
    Ok(())
}
#[cfg(test)]
#[test]
fn only_production_reaches_live_services_without_being_told() {
    let own = |name: &str| Some(format!("http://{}.localhost:8080", name.to_lowercase()));
    let check = |environment: &str, changed: &str, value: Option<&str>| {
        check_practice(environment, |name| {
            if name == changed {
                value.map(str::to_owned)
            } else {
                own(name)
            }
        })
        .map_err(|e| e.to_string())
    };
    let needed = [
        "SILICON_ACCOUNTS_BACKEND_URL",
        "SILICON_TING_BACKEND_URL",
        "SILICON_CONTACTS_BACKEND_URL",
        "SILICON_APPS_BACKEND_URL",
        "SILICON_ORGANIZATIONS_BACKEND_URL",
    ];
    // A misspelled or empty name is not production either.
    for environment in ["practice", "test", "Production", ""] {
        for name in needed {
            for value in [None, Some(" "), Some("https://ting.teamofsilicons.com")] {
                let refused = check(environment, name, value).unwrap_err();
                assert!(refused.contains(name), "{refused}");
            }
        }
        let page = "SILICON_ACCOUNTS_URL";
        assert!(check(environment, page, None).is_ok());
        assert!(check(environment, page, Some(endpoints::ACCOUNTS.default)).is_err());
    }
    for environment in ["production", "development"] {
        assert!(check_practice(environment, |_| None).is_ok());
    }
    // Contacts takes the same addresses as the others, but no path.
    assert!(contacts::origin("http://contacts.localhost:8080").is_ok());
    for wrong in ["http://contacts.example", "https://contacts.example/v1"] {
        let refused = contacts::origin(wrong).unwrap_err().to_string();
        assert!(
            refused.contains("SILICON_CONTACTS_BACKEND_URL"),
            "{refused}"
        );
    }
}

async fn database(connections: u32) -> anyhow::Result<PgPool> {
    let url = env(
        "ORGANIZATIONS_DATABASE_URL",
        "postgres://postgres@127.0.0.1:5548/organizations",
    );
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(connections)
        .connect(&url)
        .await
        .map_err(|e| unreadable_certificate(&url).unwrap_or_else(|| e.into()))
}
/// The database library only says “No such file”. This says which one, and nothing else of the
/// address, which can hold a password.
fn unreadable_certificate(database: &str) -> Option<anyhow::Error> {
    let database = reqwest::Url::parse(database).ok()?;
    let (_, path) = database
        .query_pairs()
        .filter(|(name, _)| matches!(&**name, "sslrootcert" | "ssl-root-cert" | "ssl-ca"))
        .last()?;
    let error = std::fs::read(&*path).err()?;
    Some(anyhow::anyhow!(
        "The certificate file of the database cannot be read: {path} ({error}). “sslrootcert” in ORGANIZATIONS_DATABASE_URL names it."
    ))
}
#[cfg(test)]
#[test]
fn a_missing_certificate_file_is_named_without_the_rest_of_the_address() {
    let named = |file: &str| {
        unreadable_certificate(&format!(
            "postgres://somebody:hidden@database.example/organizations?sslmode=verify-full{file}"
        ))
        .map(|e| e.to_string())
    };
    let said = named("&sslrootcert=/nowhere/rds.pem").unwrap();
    assert!(said.contains("certificate file of the database"), "{said}");
    assert!(said.contains("/nowhere/rds.pem"), "{said}");
    for private in ["somebody", "hidden", "database.example"] {
        assert!(!said.contains(private), "{said}");
    }
    assert_eq!(named(""), None);
    let readable = concat!("&sslrootcert=", env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    assert_eq!(named(readable), None);
}
/// Brings the database up to date. It leaves changes of a newer version alone, so that an older
/// version can still be started.
async fn migrate(db: &PgPool) -> anyhow::Result<()> {
    let mut migrator = sqlx::migrate!("../../migrations");
    migrator.set_ignore_missing(true).run(db).await?;
    tracing::info!("the database is up to date");
    Ok(())
}
/// `serve` changes no tables. Without the ones it needs it says so at once.
async fn check_migrated(db: &PgPool) -> anyhow::Result<()> {
    let applied: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success")
            .fetch_all(db)
            .await
            .unwrap_or_default();
    match sqlx::migrate!("../../migrations")
        .iter()
        .find(|change| !applied.contains(&change.version))
    {
        Some(change) => Err(anyhow::anyhow!(
            "The database lacks change {}. Run “organizations-api migrate” first.",
            change.version
        )),
        None => Ok(()),
    }
}
async fn stop_signal() -> std::io::Result<()> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate())?;
    tokio::select! {
        _ = terminate.recv() => Ok(()),
        interrupted = tokio::signal::ctrl_c() => interrupted,
    }
}
/// After the signal, requests are still accepted for this long: whoever sends them needs a moment
/// to notice that `/readyz` says no.
const STOP_ACCEPTING: Duration = Duration::from_secs(5);
/// Then what is running may finish. Work that takes longer is done again later, by its saved key.
const STOP_WITHIN: Duration = Duration::from_secs(23);

async fn serve() -> anyhow::Result<()> {
    let environment = env("ORGANIZATIONS_ENVIRONMENT", "development");
    check_practice(&environment, |name| std::env::var(name).ok())?;
    let secret = env("ORGANIZATIONS_SESSION_KEY", "");
    if secret.len() < 32 {
        return Err(anyhow::anyhow!(
            "ORGANIZATIONS_SESSION_KEY must contain at least 32 random characters."
        ));
    }
    let app_secret = env("ORGANIZATIONS_APP_SECRET", "");
    if app_secret.is_empty() {
        return Err(anyhow::anyhow!(
            "ORGANIZATIONS_APP_SECRET must be the official Accounts app credential."
        ));
    }
    let url = |endpoint: &endpoints::Endpoint, development: Option<&str>| {
        let local = development.filter(|_| environment != "production");
        endpoint
            .resolve(None, local)
            .map_err(|e| anyhow::anyhow!("{}: {}", endpoint.env, e.message))
    };
    let accounts_url = url(&endpoints::ACCOUNTS_BACKEND, None)?;
    let accounts_pages = std::env::var(endpoints::ACCOUNTS.env).is_ok_and(|v| !v.trim().is_empty())
        || accounts_url == endpoints::ACCOUNTS_BACKEND.default;
    let config = Config {
        accounts_pages: tokio::sync::OnceCell::new_with(if accounts_pages {
            Some(url(&endpoints::ACCOUNTS, None)?)
        } else {
            None
        }),
        accounts_url,
        app_secret,
        public_url: url(&endpoints::ORGANIZATIONS, Some("http://localhost:8661"))?,
        backend_url: url(
            &endpoints::ORGANIZATIONS_BACKEND,
            Some("http://localhost:8660"),
        )?,
        contacts_url: contacts::origin(&url(&endpoints::CONTACTS_BACKEND, None)?)?,
        apps_url: url(&endpoints::APPS_BACKEND, None)?,
        ting_url: url(&endpoints::TING_BACKEND, None)?,
        ting_app_id: env("ORGANIZATIONS_TING_APP_ID", "ting"),
        delivery: env("ORGANIZATIONS_DELIVERY", "live"),
        environment,
    };
    if config.environment == "production"
        && (!config.public_url.starts_with("https://")
            || !config.backend_url.starts_with("https://")
            || !config.accounts_url.starts_with("https://")
            || config.delivery != "live")
    {
        return Err(anyhow::anyhow!(
            "Production requires HTTPS URLs and live delivery."
        ));
    }
    let connections: u32 = env("ORGANIZATIONS_DATABASE_CONNECTIONS", "5").parse()?;
    if connections < 3 {
        return Err(anyhow::anyhow!(
            "ORGANIZATIONS_DATABASE_CONNECTIONS must be 3 or more."
        ));
    }
    let db = database(connections).await?;
    check_migrated(&db).await?;
    let state = App {
        db,
        accounts: AccountsClient::new(&config.accounts_url)?,
        config: Arc::new(config),
        http: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(20))
            .build()?,
        catalog_ready: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        live_changes: tokio::sync::broadcast::channel(256).0,
        live_slots: Arc::new(tokio::sync::Semaphore::new(128)),
        // One connection listens for changes, one stays free for short questions.
        turns: Arc::new(tokio::sync::Semaphore::new(connections as usize - 2)),
        stop: Arc::new(tokio::sync::watch::channel(false).0),
        cipher: Arc::new(
            Aes256Gcm::new_from_slice(&Sha256::digest(secret))
                .map_err(|_| anyhow::anyhow!("Invalid key"))?,
        ),
    };
    let worker_state = state.clone();
    let worker = tokio::spawn(async move { worker::run(worker_state).await });
    tokio::spawn(live::listen_changes(state.clone()));
    let stopping = state.clone();
    let router = Router::new()
        .route("/health", get(health))
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/v1/meta", get(meta))
        .route(
            "/v1/openapi.json",
            get(|| async {
                (
                    [("Content-Type", "application/json")],
                    include_str!("../../../docs/openapi.json"),
                )
            }),
        )
        .merge(api::routes())
        .merge(people::routes())
        .merge(contacts::routes())
        .merge(integrations::routes())
        .merge(logos::routes())
        .merge(live::routes())
        .layer(
            tower_http::cors::CorsLayer::new()
                .allow_origin(tower_http::cors::Any)
                .allow_methods([
                    axum::http::Method::GET,
                    axum::http::Method::POST,
                    axum::http::Method::PATCH,
                    axum::http::Method::PUT,
                    axum::http::Method::DELETE,
                ])
                .allow_headers([
                    axum::http::header::AUTHORIZATION,
                    axum::http::header::CONTENT_TYPE,
                    axum::http::HeaderName::from_static("idempotency-key"),
                ])
                .expose_headers([
                    axum::http::header::RETRY_AFTER,
                    axum::http::header::CONTENT_DISPOSITION,
                ]),
        )
        .route("/v1/dev/outbox", get(api::dev_outbox))
        .layer(axum::middleware::map_response(
            |mut response: Response| async move {
                response
                    .headers_mut()
                    .entry(axum::http::header::CACHE_CONTROL)
                    .or_insert("no-store".parse().unwrap());
                response
            },
        ))
        // JSON only, matching the site proxy; logo uploads read the raw body with their own cap.
        .layer(axum::extract::DefaultBodyLimit::max(1024 * 1024))
        .layer(axum::middleware::from_fn(count_requests))
        .with_state(state);
    let bind = env("ORGANIZATIONS_BIND", "127.0.0.1:8660");
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!(%bind,"Organizations API ready");
    let closing = stopping.clone();
    let mut server = tokio::spawn(
        axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                closing.stopped().await;
                tokio::time::sleep(STOP_ACCEPTING).await;
            })
            .into_future(),
    );
    tokio::select! {
        ended = &mut server => return Ok(ended??),
        signal = stop_signal() => signal?,
    }
    tracing::info!("stopping");
    stopping.stop.send_replace(true);
    let finished = async { tokio::join!(server, worker) };
    match tokio::time::timeout(STOP_WITHIN, finished).await {
        Ok((server, worker)) => {
            server??;
            worker?;
            tracing::info!("stopped");
        }
        Err(_) => tracing::warn!("stopped before everything was finished"),
    }
    Ok(())
}
