//! Sign-ins of the Organizations site. A browser keeps a random id in a cookie on this address. The
//! Accounts tokens stay here, sealed, and are renewed here. Whoever sends a bearer token of their own
//! never comes near this.
use super::*;
use axum::{
    Extension, Form,
    extract::Request,
    http::{HeaderValue, Method, header},
    middleware::Next,
    response::Redirect,
};
use silicon_accounts_client::types::TokenResponse;
use subtle::ConstantTimeEq;

/// How long a browser has to finish a sign-in it started.
const SIGN_IN_SECONDS: i64 = 600;
/// How many open sign-ins a browser keeps at once, one per tab.
const MAX_SIGN_IN_COOKIES: usize = 3;
/// Accounts ends every sign-in after 900 days.
const LONGEST_SECONDS: i64 = 900 * 24 * 3600;
/// Tells the site that this browser is signed in, so that it knows which page to send. It proves
/// nothing.
const HINT: &str = "so_signed_in";

pub fn routes() -> Router<App> {
    Router::new()
        .route("/v1/session/start", get(start))
        .route("/v1/session/callback", get(callback))
        .route("/v1/session/work-invite", post(work_invite))
        .route("/v1/session/sign-out", post(sign_out))
}

/// Marks a request that our own page sent without a token of its own. Its answer holds no token.
#[derive(Clone)]
pub struct FromPage;
/// Marks an answer that refused the sign-in itself, see `ApiError`.
#[derive(Clone)]
pub struct SignInEnded;

/// Lets a browser session stand in for a bearer token.
pub async fn signed_in(
    State(app): State<App>,
    mut request: Request,
    next: Next,
) -> ApiResult<Response> {
    let headers = request.headers();
    if headers.contains_key(header::AUTHORIZATION) {
        return Ok(next.run(request).await);
    }
    let session = cookie(headers, session_name(&app));
    let page = from_page(&app, headers);
    if !page {
        let reads = matches!(*request.method(), Method::GET | Method::HEAD);
        if session.is_some() && !reads {
            return Err(foreign());
        }
        // Another site gets no answer from our cookie. A picture or a download names no origin.
        if headers.contains_key(header::ORIGIN) || !reads {
            return Ok(next.run(request).await);
        }
    }
    let known = session.is_some() || cookie(headers, HINT).is_some();
    let token = match &session {
        Some(id) => access_token(&app, id).await?,
        None => None,
    };
    let live = token.is_some();
    if let Some(token) = token {
        let bearer = format!("Bearer {token}").parse().map_err(internal)?;
        request.headers_mut().insert(header::AUTHORIZATION, bearer);
    }
    if page {
        request.extensions_mut().insert(FromPage);
    }
    let mut response = next.run(request).await;
    let refused = response.extensions().get::<SignInEnded>().is_some();
    if refused && let Some(id) = &session {
        end(&app, id).await?;
    }
    if known && response.status() == StatusCode::UNAUTHORIZED && (refused || !live) {
        forget(&app, &mut response);
    }
    Ok(response)
}
/// Any site may call with a bearer token, as standalone Interfaces do. Only our own page may also send
/// its cookie, and only it is told so.
pub async fn page_credentials(State(app): State<App>, request: Request, next: Next) -> Response {
    let page = from_page(&app, request.headers());
    let mut response = next.run(request).await;
    if page && let Ok(origin) = HeaderValue::from_str(&app.config.public_url) {
        let headers = response.headers_mut();
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
            HeaderValue::from_static("true"),
        );
    }
    response
}
fn from_page(app: &App, headers: &HeaderMap) -> bool {
    headers
        .get(header::ORIGIN)
        .is_some_and(|origin| origin.as_bytes() == app.config.public_url.as_bytes())
}
fn foreign() -> ApiError {
    DomainError::new(
        403,
        "invalid_origin",
        "This action must come from Silicon Organizations.",
        "Open the Organizations site, or send an access token without cookies.",
    )
    .into()
}

fn secure(app: &App) -> bool {
    app.config.backend_url.starts_with("https://")
}
// The prefix keeps other subdomains from setting these. Browsers take it only over HTTPS.
fn session_name(app: &App) -> &'static str {
    if secure(app) {
        "__Host-so_session"
    } else {
        "so_session"
    }
}
fn flow_prefix(app: &App) -> &'static str {
    if secure(app) {
        "__Host-so_signin_"
    } else {
        "so_signin_"
    }
}
/// Each sign-in attempt has its own cookie, so two tabs do not disturb each other.
fn flow_name(app: &App, state_hash: &[u8]) -> String {
    use std::fmt::Write;
    let mut name = String::from(flow_prefix(app));
    for byte in &state_hash[..8] {
        let _ = write!(&mut name, "{byte:02x}");
    }
    name
}
fn cookies(headers: &HeaderMap) -> impl Iterator<Item = (&str, &str)> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|part| {
            let (key, value) = part.trim().split_once('=')?;
            let (key, value) = (key.trim(), value.trim());
            (!key.is_empty() && !value.is_empty()).then_some((key, value))
        })
}
fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    cookies(headers).find_map(|(key, value)| (key == name).then(|| value.to_owned()))
}
fn set_cookie(app: &App, response: &mut Response, name: &str, value: &str, seconds: i64) {
    let secure = if secure(app) { "; Secure" } else { "" };
    let domain = match hint_domain(&app.config) {
        Some(site) if name == HINT => format!("; Domain={site}"),
        _ => String::new(),
    };
    let cookie = format!(
        "{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={seconds}{domain}{secure}"
    );
    if let Ok(cookie) = cookie.parse() {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
}
/// The site's host, when this one is below it. A cookie for it reaches both.
fn hint_domain(config: &Config) -> Option<String> {
    let host = |address: &str| Some(reqwest::Url::parse(address).ok()?.host_str()?.to_owned());
    let (site, backend) = (host(&config.public_url)?, host(&config.backend_url)?);
    backend.ends_with(&format!(".{site}")).then_some(site)
}
/// Whether the site can see that somebody is signed in.
pub fn site_sees_hint(config: &Config) -> bool {
    let host = |address: &str| {
        reqwest::Url::parse(address)
            .ok()?
            .host_str()
            .map(str::to_owned)
    };
    hint_domain(config).is_some() || host(&config.public_url) == host(&config.backend_url)
}
fn forget(app: &App, response: &mut Response) {
    set_cookie(app, response, session_name(app), "", 0);
    set_cookie(app, response, HINT, "", 0);
}
fn random() -> String {
    let mut bytes = [0u8; 32];
    aes_gcm::aead::OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}
fn digest(id: &str) -> Vec<u8> {
    Sha256::digest(id).to_vec()
}

struct Saved {
    access: String,
    refresh: String,
    access_until: i64,
    until: i64,
}
/// None for a session that ended. Tokens go only to the Accounts that issued them: with another one, or
/// with a new key, people sign in again.
async fn read<'c>(
    app: &App,
    db: impl sqlx::PgExecutor<'c>,
    digest: &[u8],
    lock: Lock,
) -> ApiResult<Option<Saved>> {
    let row = sqlx::query(match lock {
        Lock::None => {
            "SELECT token_cipher,access_expires_at,expires_at FROM browser_sessions WHERE digest=$1 AND expires_at>$2"
        }
        Lock::IfFree => {
            "SELECT token_cipher,access_expires_at,expires_at FROM browser_sessions WHERE digest=$1 AND expires_at>$2 FOR UPDATE SKIP LOCKED"
        }
        Lock::Wait => {
            "SELECT token_cipher,access_expires_at,expires_at FROM browser_sessions WHERE digest=$1 AND expires_at>$2 FOR UPDATE"
        }
    })
    .bind(digest)
    .bind(now())
    .fetch_optional(db)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let tokens = match app.unseal(row.get("token_cipher")) {
        Ok(tokens) if tokens["issuer"] == app.config.accounts_url.as_str() => tokens,
        _ => return Ok(None),
    };
    Ok(Some(Saved {
        access: field(&tokens, "access")?.into(),
        refresh: field(&tokens, "refresh")?.into(),
        access_until: row.get("access_expires_at"),
        until: row.get("expires_at"),
    }))
}
enum Lock {
    None,
    IfFree,
    Wait,
}
/// What is saved of new tokens: sealed, until when the access token lasts, and the sign-in itself.
fn to_save(app: &App, tokens: &TokenResponse) -> ApiResult<(String, i64, i64)> {
    let refresh = tokens
        .refresh_token
        .as_ref()
        .ok_or_else(|| internal("Accounts returned an incomplete sign-in."))?;
    let sealed = app.seal(&json!({
        "access":tokens.access_token.expose(),
        "refresh":refresh.expose(),
        "issuer":app.config.accounts_url,
    }))?;
    let access_until = match tokens.access_token_expires_at {
        Some(at) => at.unix_timestamp(),
        None => now() + tokens.expires_in as i64,
    };
    let until = match tokens.refresh_token_expires_at {
        Some(at) => at.unix_timestamp(),
        None => now() + LONGEST_SECONDS,
    };
    Ok((sealed, access_until, until))
}
enum Retire {
    None,
    /// Already removed from `browser_sessions` and queued in `ended_browser_sessions`.
    Queued(Vec<u8>),
    /// Currently locked by an in-flight renewal; wait for it in the background, then end it.
    Wait(Vec<u8>),
}
/// Moves a replaced session out of `browser_sessions` into `ended_browser_sessions` without waiting
/// for an in-flight renewal.
async fn queue_retire(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    old: Vec<u8>,
) -> ApiResult<Retire> {
    let row = sqlx::query(
        "SELECT token_cipher FROM browser_sessions WHERE digest=$1 FOR UPDATE SKIP LOCKED",
    )
    .bind(&old)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(row) = row {
        let cipher: String = row.get("token_cipher");
        sqlx::query("DELETE FROM browser_sessions WHERE digest=$1")
            .bind(&old)
            .execute(&mut **tx)
            .await?;
        let at = now();
        // Give the immediate background revocation a head start before the worker retries it.
        sqlx::query(
            "INSERT INTO ended_browser_sessions(digest,token_cipher,ended_at,attempts,next_at) \
             VALUES($1,$2,$3,0,$4) \
             ON CONFLICT(digest) DO UPDATE SET token_cipher=$2,ended_at=$3,attempts=0,next_at=$4",
        )
        .bind(&old)
        .bind(cipher)
        .bind(at)
        .bind(at + 10)
        .execute(&mut **tx)
        .await?;
        return Ok(Retire::Queued(old));
    }
    let locked: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM browser_sessions WHERE digest=$1)")
            .bind(&old)
            .fetch_one(&mut **tx)
            .await?;
    if locked {
        Ok(Retire::Wait(old))
    } else {
        Ok(Retire::None)
    }
}
fn spawn_retire(app: &App, retire: Retire) {
    match retire {
        Retire::None => {}
        Retire::Queued(old) => {
            let app = app.clone();
            tokio::spawn(async move {
                if let Err(e) = revoke_one(&app, &old).await {
                    tracing::warn!(code = %e.0.code, "a replaced browser session will be revoked later");
                }
            });
        }
        Retire::Wait(old) => {
            let app = app.clone();
            tokio::spawn(async move {
                if let Err(e) = finish_locked_retire(&app, &old).await {
                    tracing::warn!(code = %e.0.code, "a replaced browser session will be ended later");
                }
            });
        }
    }
}
/// Waits for an in-flight renewal of a replaced session to commit, removes its newest row, and
/// revokes it at Accounts.
async fn finish_locked_retire(app: &App, old: &[u8]) -> ApiResult<()> {
    let mut tx = app.begin_long().await?;
    let row = sqlx::query("SELECT token_cipher FROM browser_sessions WHERE digest=$1 FOR UPDATE")
        .bind(old)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(row) = row else {
        tx.commit().await?;
        return Ok(());
    };
    let cipher: String = row.get("token_cipher");
    sqlx::query("DELETE FROM browser_sessions WHERE digest=$1")
        .bind(old)
        .execute(&mut **tx)
        .await?;
    let at = now();
    sqlx::query(
        "INSERT INTO ended_browser_sessions(digest,token_cipher,ended_at,attempts,next_at) \
         VALUES($1,$2,$3,0,$4) \
         ON CONFLICT(digest) DO UPDATE SET token_cipher=$2,ended_at=$3,attempts=0,next_at=$4",
    )
    .bind(old)
    .bind(cipher)
    .bind(at)
    .bind(at + 10)
    .execute(&mut **tx)
    .await?;
    tx.commit().await?;
    revoke_one(app, old).await
}
async fn revoke_one(app: &App, old: &[u8]) -> ApiResult<()> {
    let cipher: Option<String> =
        sqlx::query_scalar("SELECT token_cipher FROM ended_browser_sessions WHERE digest=$1")
            .bind(old)
            .fetch_optional(&app.db)
            .await?;
    let Some(cipher) = cipher else {
        return Ok(());
    };
    revoke_cipher(app, old, &cipher).await
}
async fn revoke_cipher(app: &App, old: &[u8], cipher: &str) -> ApiResult<()> {
    let refresh = match app.unseal(cipher) {
        Ok(tokens) if tokens["issuer"] == app.config.accounts_url.as_str() => {
            tokens["refresh"].as_str().map(str::to_owned)
        }
        _ => None,
    };
    if let Some(refresh) = refresh
        && let Err(e) = app.app().revoke(&refresh).await
    {
        sqlx::query(
            "UPDATE ended_browser_sessions \
             SET attempts=attempts+1,next_at=$2+LEAST(300,(1::bigint << LEAST(attempts,8))) \
             WHERE digest=$1",
        )
        .bind(old)
        .bind(now())
        .execute(&app.db)
        .await?;
        tracing::warn!(
            code = e.code(),
            "a replaced browser session could not be revoked yet"
        );
        return Ok(());
    }
    sqlx::query("DELETE FROM ended_browser_sessions WHERE digest=$1")
        .bind(old)
        .execute(&app.db)
        .await?;
    Ok(())
}
/// Retries Accounts revocations for replaced browser sign-ins that could not be sent right away.
pub async fn revoke_ended(app: &App) -> ApiResult<()> {
    let at = now();
    sqlx::query("DELETE FROM ended_browser_sessions WHERE ended_at<=$1")
        .bind(at - LONGEST_SECONDS)
        .execute(&app.db)
        .await?;
    let rows = sqlx::query(
        "UPDATE ended_browser_sessions SET next_at=$2 \
         WHERE digest IN ( \
             SELECT digest FROM ended_browser_sessions \
             WHERE next_at<=$1 ORDER BY next_at LIMIT 20 FOR UPDATE SKIP LOCKED \
         ) RETURNING digest,token_cipher",
    )
    .bind(at)
    .bind(at + 30)
    .fetch_all(&app.db)
    .await?;
    for row in rows {
        if app.stopping() {
            break;
        }
        let old: Vec<u8> = row.get("digest");
        let cipher: String = row.get("token_cipher");
        revoke_cipher(app, &old, &cipher).await?;
    }
    Ok(())
}
/// Saves a new sign-in inside `tx`, retires any session this browser is replacing, and gives the
/// browser its cookies.
async fn begin_in(
    app: &App,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tokens: &TokenResponse,
    replaced: Option<&str>,
    response: &mut Response,
) -> ApiResult<Retire> {
    let id = random();
    let new_digest = digest(&id);
    let (sealed, access_until, until) = to_save(app, tokens)?;
    sqlx::query("DELETE FROM browser_sessions WHERE expires_at<=$1")
        .bind(now())
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO browser_sessions(digest,token_cipher,access_expires_at,expires_at) VALUES($1,$2,$3,$4)")
        .bind(&new_digest)
        .bind(sealed)
        .bind(access_until)
        .bind(until)
        .execute(&mut **tx)
        .await?;
    let retire = match replaced.map(digest).filter(|old| old != &new_digest) {
        Some(old) => queue_retire(tx, old).await?,
        None => Retire::None,
    };
    let seconds = until - now();
    set_cookie(app, response, session_name(app), &id, seconds);
    set_cookie(app, response, HINT, "1", seconds);
    Ok(retire)
}
/// Saves a new sign-in, ends any replaced session in the background, and gives the browser its cookies.
async fn begin(
    app: &App,
    tokens: &TokenResponse,
    replaced: Option<&str>,
    response: &mut Response,
) -> ApiResult<()> {
    let mut tx = app.db.begin().await?;
    let retire = begin_in(app, &mut tx, tokens, replaced, response).await?;
    tx.commit().await?;
    spawn_retire(app, retire);
    Ok(())
}
async fn end(app: &App, id: &str) -> ApiResult<()> {
    sqlx::query("DELETE FROM browser_sessions WHERE digest=$1")
        .bind(digest(id))
        .execute(&app.db)
        .await?;
    Ok(())
}
/// The access token of a session, renewed first when it is about to end. None: sign in again.
async fn access_token(app: &App, id: &str) -> ApiResult<Option<String>> {
    let digest = digest(id);
    let mut renewals = 0;
    for _ in 0..80 {
        let Some(saved) = read(app, &app.db, &digest, Lock::None).await? else {
            return Ok(None);
        };
        // Long enough for one request. Just renewed, it is as good as it gets.
        let needed = if renewals == 0 { 60 } else { 0 };
        if saved.access_until > now() + needed {
            return Ok(Some(saved.access));
        }
        if renewals == 3 {
            break;
        }
        // On its own, so that a browser that goes away does not stop it halfway.
        let (app, digest) = (app.clone(), digest.clone());
        let renewed = tokio::spawn(async move { renew(&app, &digest).await });
        if renewed.await.map_err(internal)?? {
            renewals += 1;
        } else {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
    Err(renewal_pending())
}
fn renewal_pending() -> ApiError {
    DomainError::new(
        503,
        "session_renewal_pending",
        "Your sign-in could not be renewed right now.",
        "Retry in a moment. Your sign-in has been kept.",
    )
    .into()
}
/// Trades the refresh token for new ones. False while somebody else does. Whoever holds the row is the
/// only one to use its refresh token, on every server. The key comes from that token, so after a lost
/// answer the next one repeats this same renewal, and Accounts never sees a used token as a new request.
async fn renew(app: &App, digest: &[u8]) -> ApiResult<bool> {
    let mut tx = app.begin_long().await?;
    let Some(saved) = read(app, &mut **tx, digest, Lock::IfFree).await? else {
        return Ok(false);
    };
    if saved.access_until > now() + 60 {
        return Ok(true);
    }
    let key = format!("browser-refresh:{:x}", Sha256::digest(&saved.refresh));
    match app.app().refresh_with_key(&saved.refresh, &key).await {
        Ok(tokens) => {
            let (sealed, access_until, until) = to_save(app, &tokens)?;
            sqlx::query("UPDATE browser_sessions SET token_cipher=$2,access_expires_at=$3,expires_at=$4 WHERE digest=$1")
                .bind(digest)
                .bind(sealed)
                .bind(access_until)
                // A renewal never makes the sign-in itself longer.
                .bind(until.min(saved.until))
                .execute(&mut **tx)
                .await?;
        }
        Err(e) if e.is_code("refresh_in_progress") => return Ok(false),
        Err(e) if is_final(e.code()) => {
            tracing::info!(code = e.code(), "a browser session has ended");
            sqlx::query("DELETE FROM browser_sessions WHERE digest=$1")
                .bind(digest)
                .execute(&mut **tx)
                .await?;
        }
        Err(e) => {
            tracing::warn!(code = e.code(), "a browser session could not be renewed");
            return Err(renewal_pending());
        }
    }
    tx.commit().await?;
    Ok(true)
}
/// Whether Accounts said that this sign-in is over. Anything else may pass.
fn is_final(code: &str) -> bool {
    matches!(
        code,
        "invalid_grant"
            | "refresh_token_revoked"
            | "refresh_token_expired"
            | "refresh_superseded"
            | "refresh_result_unavailable"
            | "account_deleted"
            | "account_not_active"
            | "organization_app_not_allowed"
    )
}

fn safe_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && path.len() <= 2_000
        && !path.contains(|c: char| c == '\\' || c.is_control())
}
/// An address on our site, and never on another one.
fn page_address(app: &App, path: &str) -> String {
    let home = format!("{}/", app.config.public_url);
    let Ok(site) = reqwest::Url::parse(&home) else {
        return home;
    };
    if !safe_path(path) {
        return home;
    }
    match site.join(path) {
        Ok(target) if target.origin() == site.origin() => target.into(),
        _ => home,
    }
}
fn to_page(app: &App, path: &str) -> Response {
    Redirect::to(&page_address(app, path)).into_response()
}
fn with_query(address: String, query: &[(&str, &str)]) -> ApiResult<Response> {
    let url = reqwest::Url::parse_with_params(&address, query).map_err(internal)?;
    Ok(Redirect::to(url.as_str()).into_response())
}
type Fields = BTreeMap<String, String>;
fn page_callback(app: &App) -> String {
    format!("{}/auth/callback", app.config.public_url)
}

async fn start(
    State(app): State<App>,
    headers: HeaderMap,
    Query(query): Query<Fields>,
) -> ApiResult<Response> {
    let Ok(accounts) = accounts_pages(&app).await else {
        return Ok(to_page(&app, "/?signin=unavailable"));
    };
    // `browser` proves at the end that it is the same browser; it never stands in an address.
    let (state, verifier, browser) = (random(), random(), random());
    let state_hash = digest(&state);
    let browser_hash = digest(&browser);
    let return_to = query
        .get("return_to")
        .map(String::as_str)
        .filter(|path| safe_path(path))
        .unwrap_or("/");
    let expires_at = now() + SIGN_IN_SECONDS;
    sqlx::query("DELETE FROM browser_sign_ins WHERE expires_at<=$1")
        .bind(now())
        .execute(&app.db)
        .await?;
    sqlx::query(
        "INSERT INTO browser_sign_ins(state_hash,browser_hash,verifier_cipher,return_to,expires_at) \
         VALUES($1,$2,$3,$4,$5)",
    )
    .bind(&state_hash)
    .bind(&browser_hash)
    .bind(app.seal(&json!({"verifier": verifier}))?)
    .bind(return_to)
    .bind(expires_at)
    .execute(&app.db)
    .await?;
    let callback = page_callback(&app);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
    let mut parameters = vec![
        ("client_id", APP_ID),
        ("response_type", "code"),
        ("redirect_uri", &callback),
        ("state", &state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
    ];
    if query.get("switch").is_some_and(|switch| switch == "1") {
        parameters.push(("prompt", "login"));
    }
    let mut response = with_query(format!("{accounts}/authorize"), &parameters)?;
    let name = flow_name(&app, &state_hash);
    set_cookie(&app, &mut response, &name, &browser, SIGN_IN_SECONDS);
    // Browsers send the oldest cookie first.
    let prefix = flow_prefix(&app);
    let waiting: Vec<&str> = cookies(&headers)
        .map(|(cookie_name, _)| cookie_name)
        .filter(|cookie_name| {
            cookie_name.strip_prefix(prefix).is_some_and(|suffix| {
                suffix.len() == 16 && suffix.bytes().all(|b| b.is_ascii_hexdigit())
            })
        })
        .collect();
    for oldest in waiting.iter().rev().skip(MAX_SIGN_IN_COOKIES - 1) {
        set_cookie(&app, &mut response, oldest, "", 0);
    }
    Ok(response)
}
enum Exchange {
    Tokens(Box<TokenResponse>),
    Finished,
    Failed,
    Unavailable,
}
async fn exchange_code(
    app: &App,
    state_hash: &[u8],
    code: &str,
    verifier: &str,
) -> ApiResult<Exchange> {
    let key = format!("browser-code:{:x}", Sha256::digest(code));
    let callback = page_callback(app);
    let accounts = app.app();
    for _ in 0..40 {
        match accounts
            .exchange_code_with_key(code, &callback, Some(verifier), &key)
            .await
        {
            Ok(tokens) => return Ok(Exchange::Tokens(Box::new(tokens))),
            Err(e) if e.is_code("exchange_in_progress") => {
                tokio::time::sleep(Duration::from_millis(150)).await;
                let finished: Option<bool> =
                    sqlx::query_scalar("SELECT finished FROM browser_sign_ins WHERE state_hash=$1")
                        .bind(state_hash)
                        .fetch_optional(&app.db)
                        .await?;
                if finished == Some(true) {
                    return Ok(Exchange::Finished);
                }
            }
            Err(e) => {
                let finished: Option<bool> =
                    sqlx::query_scalar("SELECT finished FROM browser_sign_ins WHERE state_hash=$1")
                        .bind(state_hash)
                        .fetch_optional(&app.db)
                        .await?;
                if finished == Some(true) {
                    return Ok(Exchange::Finished);
                }
                if e.status().is_some_and(|status| status < 500) {
                    tracing::warn!(code = e.code(), "a browser sign-in failed");
                    return Ok(Exchange::Failed);
                }
                return Ok(Exchange::Unavailable);
            }
        }
    }
    Ok(Exchange::Unavailable)
}
/// Accounts sends the browser to the site, and the site sends it here.
async fn callback(
    State(app): State<App>,
    headers: HeaderMap,
    Query(query): Query<Fields>,
) -> ApiResult<Response> {
    let Some(state) = query.get("state").filter(|state| !state.is_empty()) else {
        return Ok(to_page(&app, "/?signin=expired"));
    };
    let state_hash = digest(state);
    let row = sqlx::query(
        "SELECT browser_hash,verifier_cipher,return_to,finished \
         FROM browser_sign_ins WHERE state_hash=$1 AND expires_at>$2",
    )
    .bind(&state_hash)
    .bind(now())
    .fetch_optional(&app.db)
    .await?;
    let Some(row) = row else {
        return Ok(to_page(&app, "/?signin=expired"));
    };
    // Only the browser that started this sign-in may finish it.
    let name = flow_name(&app, &state_hash);
    let Some(browser) = cookie(&headers, &name) else {
        return Ok(to_page(&app, "/?signin=expired"));
    };
    let expected: Vec<u8> = row.get("browser_hash");
    if !bool::from(digest(&browser).as_slice().ct_eq(expected.as_slice())) {
        return Ok(to_page(&app, "/?signin=expired"));
    }
    let return_to: String = row.get("return_to");
    // Reloaded or opened twice: go to the page with whatever session this browser already has.
    if row.get::<bool, _>("finished") {
        return Ok(to_page(&app, &return_to));
    }
    if query.contains_key("error") {
        let mut response = to_page(&app, "/?signin=cancelled");
        set_cookie(&app, &mut response, &name, "", 0);
        return Ok(response);
    }
    let Some(code) = query.get("code").filter(|code| !code.is_empty()) else {
        return Ok(to_page(&app, "/?signin=missing"));
    };
    let verifier_cipher: String = row.get("verifier_cipher");
    let Ok(saved) = app.unseal(&verifier_cipher) else {
        return Ok(to_page(&app, "/?signin=expired"));
    };
    let verifier = field(&saved, "verifier")?;
    let tokens = match exchange_code(&app, &state_hash, code, verifier).await? {
        Exchange::Tokens(tokens) => *tokens,
        Exchange::Finished => return Ok(to_page(&app, &return_to)),
        Exchange::Failed => return Ok(to_page(&app, "/?signin=failed")),
        Exchange::Unavailable => return Ok(to_page(&app, "/?signin=unavailable")),
    };
    let mut response = to_page(&app, &return_to);
    let replaced = cookie(&headers, session_name(&app));
    let mut tx = app.db.begin().await?;
    // Only the first request to finish this sign-in saves a session and hands out its cookie.
    let first = sqlx::query(
        "UPDATE browser_sign_ins SET finished=true,verifier_cipher='' \
         WHERE state_hash=$1 AND NOT finished",
    )
    .bind(&state_hash)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    let retire = if first {
        begin_in(&app, &mut tx, &tokens, replaced.as_deref(), &mut response).await?
    } else {
        Retire::None
    };
    tx.commit().await?;
    spawn_retire(&app, retire);
    Ok(response)
}
/// Accounts' invitation page sends its proof with a form, to the site or straight here.
async fn work_invite(
    State(app): State<App>,
    headers: HeaderMap,
    Form(form): Form<Fields>,
) -> ApiResult<Response> {
    // An unknown Accounts address refuses the request, like a wrong one.
    let accounts = accounts_pages(&app).await.ok();
    if !accounts.is_some_and(|accounts| sent_by(&headers, accounts)) {
        return Err(DomainError::new(
            403,
            "invalid_origin",
            "This invitation must be verified by Silicon Accounts.",
            "Open the invitation again from its message.",
        )
        .into());
    }
    let value = |name| form.get(name).map(String::as_str).unwrap_or_default();
    let (id, proof) = (value("invitation_id"), value("invitation_proof"));
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        || proof.is_empty()
        || proof.len() > 4096
    {
        return Err(DomainError::new(
            400,
            "invalid_proof",
            "This invitation proof is invalid.",
            "Open the invitation again from its message.",
        )
        .into());
    }
    let mut once = HeaderMap::new();
    let key = format!("work-invite-{id}").parse().map_err(internal)?;
    once.insert("idempotency-key", key);
    let body = json!({"invitation_proof":proof});
    let answer = (id.to_owned(), "accept".to_owned());
    let accepted = match api::answer_invite(app.clone(), answer, once, body).await {
        Ok(accepted) => accepted,
        Err(e) => {
            tracing::warn!(code=%e.0.code,"an invitation could not be accepted");
            return Ok(to_page(&app, &format!("/invites/{id}?accept=failed")));
        }
    };
    let org = field(&accepted, "org_id")?;
    let home = format!("/?org={org}");
    match accepted.get("tokens") {
        Some(tokens) => {
            let mut response = to_page(&app, &home);
            let replaced = cookie(&headers, session_name(&app));
            let tokens = serde_json::from_value(tokens.clone()).map_err(internal)?;
            begin(&app, &tokens, replaced.as_deref(), &mut response).await?;
            Ok(response)
        }
        None => with_query(
            format!("{}/v1/session/start", app.config.backend_url),
            &[("return_to", &home)],
        ),
    }
}
/// Whether a page of `site` sent this form. Once a form was passed on by a second address, browsers
/// write `Origin: null`, but still name the page that sent it as the referrer, which no other site can
/// make up.
fn sent_by(headers: &HeaderMap, site: &str) -> bool {
    let text = |name| headers.get(name).and_then(|value| value.to_str().ok());
    match text(header::ORIGIN) {
        Some("null") => text(header::REFERER)
            .and_then(|page| reqwest::Url::parse(page).ok())
            .is_some_and(|page| page.origin().ascii_serialization() == site),
        origin => origin == Some(site),
    }
}
async fn sign_out(State(app): State<App>, headers: HeaderMap) -> ApiResult<Response> {
    if !from_page(&app, &headers) {
        return Err(foreign());
    }
    if let Some(id) = cookie(&headers, session_name(&app)) {
        let mut tx = app.begin_long().await?;
        // Waits for a renewal, so that this ends the newest sign-in.
        if let Some(saved) = read(&app, &mut **tx, &digest(&id), Lock::Wait).await? {
            app.app().revoke(&saved.refresh).await.map_err(|e| {
                tracing::warn!(code = e.code(), "a browser session could not be ended");
                DomainError::new(
                    503,
                    "sign_out_pending",
                    "Sign-out could not be completed.",
                    "Retry in a moment. Your sign-in has been kept.",
                )
            })?;
        }
        sqlx::query("DELETE FROM browser_sessions WHERE digest=$1")
            .bind(digest(&id))
            .execute(&mut **tx)
            .await?;
        tx.commit().await?;
    }
    let mut response = Json(json!({"signed_out":true})).into_response();
    forget(&app, &mut response);
    Ok(response)
}
/// `POST /v1/invites/{id}/{answer}`. Accepting can sign somebody in. A page gets that as its session,
/// everybody else gets the tokens.
pub async fn answer_invite(
    State(app): State<App>,
    Path(answer): Path<(String, String)>,
    page: Option<Extension<FromPage>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Response> {
    let replaced = cookie(&headers, session_name(&app));
    let mut result = api::answer_invite(app.clone(), answer, headers, body).await?;
    let tokens = match page {
        Some(_) => result.as_object_mut().and_then(|r| r.remove("tokens")),
        None => None,
    };
    let mut response = Json(result).into_response();
    if let Some(tokens) = tokens {
        let tokens = serde_json::from_value(tokens).map_err(internal)?;
        begin(&app, &tokens, replaced.as_deref(), &mut response).await?;
    }
    Ok(response)
}

#[cfg(test)]
mod sign_in_tests;
#[cfg(test)]
mod tests;
