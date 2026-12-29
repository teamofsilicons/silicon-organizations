//! Website sign-in (`start` and `callback`) and replacement of an existing browser session,
//! tested against a stand-in Accounts that enforces single-use codes and idempotent recovery.
use super::*;
use crate::integrations::tests::insert_org;
use futures_util::FutureExt;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

const SITE: &str = "http://127.0.0.1";
const ACCOUNTS_PAGES: &str = "https://accounts.example";
const ALICE: &str = "11111111-1111-4111-8111-111111111111";
const BOB: &str = "22222222-2222-4222-8222-222222222222";
const CAROL: &str = "33333333-3333-4333-8333-333333333333";

/// Stand-in Accounts for sign-in flows:
/// - each authorization code works once, and the same Idempotency-Key replays the saved tokens;
/// - concurrent calls with the same key get 409 `exchange_in_progress`, matching Accounts;
/// - tracks distinct sessions so revoking one never ends another.
#[derive(Default)]
struct MockAccounts {
    /// code -> (code_challenge, account_uuid)
    codes: HashMap<String, (String, String)>,
    /// idempotency_key -> (form_body, optional saved response)
    receipts: HashMap<String, (Fields, Option<Value>)>,
    /// refresh_token -> (session_id, account_uuid)
    refreshes: HashMap<String, (u32, String)>,
    /// access_token -> (session_id, account_uuid)
    accesses: HashMap<String, (u32, String)>,
    /// Sessions revoked via `/v1/oauth/revoke`.
    revoked_sessions: HashSet<u32>,
    /// Refresh tokens received by `/v1/oauth/revoke`.
    revoked_tokens: Vec<String>,
    /// Idempotency keys received on code exchanges.
    exchange_keys: Vec<String>,
    grants: usize,
    next_session: u32,
    next_token: u32,
    lose_answers: bool,
    exchange_delay: Duration,
    refresh_delay: Duration,
    revoke_delay: Duration,
    revoke_down: bool,
}
type SharedAccounts = Arc<Mutex<MockAccounts>>;

fn error_response(status: StatusCode, code: &str) -> Response {
    (
        status,
        Json(json!({"error": {"code": code, "message": "Refused."}})),
    )
        .into_response()
}

fn mock_accounts_router(accounts: SharedAccounts) -> Router {
    Router::new()
        .route("/v1/oauth/token", post(mock_token))
        .route("/v1/oauth/revoke", post(mock_revoke))
        .route("/v1/internal/organizations/actor", post(mock_actor))
        .route(
            "/v1/events/stream",
            get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
        )
        .fallback(mock_fallback)
        .with_state(accounts)
}

async fn mock_fallback(uri: axum::http::Uri, body: String) -> Response {
    let sent: Value = serde_json::from_str(&body).unwrap_or_default();
    if uri.path().ends_with("/accounts") {
        return Json(json!({
            "account": {
                "uuid": CAROL,
                "id": "c:carol.example",
                "kind": "carbon",
                "display_name": "Carol",
            },
            "slt": sent["invitation_proof"].is_string().then_some("short-lived"),
        }))
        .into_response();
    }
    Json(json!({})).into_response()
}

async fn mock_token(
    State(accounts): State<SharedAccounts>,
    headers: HeaderMap,
    body: String,
) -> Response {
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let form: Fields = reqwest::Url::parse(&format!("http://form/?{body}"))
        .map(|u| u.query_pairs().into_owned().collect())
        .unwrap_or_default();
    if form.get("grant_type").map(String::as_str) == Some("refresh_token") {
        let delay = accounts.lock().unwrap().refresh_delay;
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        let mut a = accounts.lock().unwrap();
        let refresh = form["refresh_token"].clone();
        let Some((session_id, uuid)) = a.refreshes.get(&refresh).cloned() else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "invalid_grant"})),
            )
                .into_response();
        };
        if a.revoked_sessions.contains(&session_id) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "invalid_grant"})),
            )
                .into_response();
        }
        a.next_token += 1;
        let n = a.next_token;
        let new_access = format!("access-{session_id}-{n}");
        let new_refresh = format!("refresh-{session_id}-{n}");
        a.accesses
            .insert(new_access.clone(), (session_id, uuid.clone()));
        a.refreshes.insert(new_refresh.clone(), (session_id, uuid));
        return Json(json!({
            "access_token": new_access,
            "refresh_token": new_refresh,
            "token_type": "Bearer",
            "expires_in": 1800,
        }))
        .into_response();
    }
    if !form.contains_key("code") {
        let mut a = accounts.lock().unwrap();
        a.next_session += 1;
        a.next_token += 1;
        let session_id = a.next_session;
        let n = a.next_token;
        let access = format!("access-{session_id}-{n}");
        let refresh = format!("refresh-{session_id}-{n}");
        a.accesses
            .insert(access.clone(), (session_id, CAROL.into()));
        a.refreshes
            .insert(refresh.clone(), (session_id, CAROL.into()));
        return Json(json!({
            "access_token": access,
            "refresh_token": refresh,
            "token_type": "Bearer",
            "expires_in": 1800,
        }))
        .into_response();
    }

    let delay = {
        let mut a = accounts.lock().unwrap();
        a.exchange_keys.push(key.clone());
        match a.receipts.get(&key) {
            Some((_, None)) => return error_response(StatusCode::CONFLICT, "exchange_in_progress"),
            Some((asked, _)) if *asked != form => {
                return error_response(StatusCode::CONFLICT, "idempotency_key_reused");
            }
            Some((_, Some(_))) if a.lose_answers => {
                return error_response(StatusCode::BAD_GATEWAY, "lost");
            }
            Some((_, Some(answer))) => return Json(answer.clone()).into_response(),
            None => {
                a.receipts.insert(key.clone(), (form.clone(), None));
            }
        }
        a.exchange_delay
    };
    if !delay.is_zero() {
        tokio::time::sleep(delay).await;
    }
    let mut a = accounts.lock().unwrap();
    let code = form.get("code").map(String::as_str).unwrap_or_default();
    let verifier = form
        .get("code_verifier")
        .map(String::as_str)
        .unwrap_or_default();
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier));
    let account = match a.codes.remove(code) {
        Some((expected, account)) if expected == challenge => account,
        _ => {
            a.receipts.remove(&key);
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "invalid_grant"})),
            )
                .into_response();
        }
    };
    a.grants += 1;
    a.next_session += 1;
    a.next_token += 1;
    let session_id = a.next_session;
    let n = a.next_token;
    let access = format!("access-{session_id}-{n}");
    let refresh = format!("refresh-{session_id}-{n}");
    a.accesses
        .insert(access.clone(), (session_id, account.clone()));
    a.refreshes.insert(refresh.clone(), (session_id, account));
    let answer = json!({
        "access_token": access,
        "refresh_token": refresh,
        "token_type": "Bearer",
        "expires_in": 1800,
    });
    a.receipts.insert(key, (form, Some(answer.clone())));
    if a.lose_answers {
        return error_response(StatusCode::BAD_GATEWAY, "lost");
    }
    Json(answer).into_response()
}

async fn mock_revoke(State(accounts): State<SharedAccounts>, body: String) -> Response {
    let delay = accounts.lock().unwrap().revoke_delay;
    if !delay.is_zero() {
        tokio::time::sleep(delay).await;
    }
    let form: Fields = reqwest::Url::parse(&format!("http://form/?{body}"))
        .map(|u| u.query_pairs().into_owned().collect())
        .unwrap_or_default();
    let mut a = accounts.lock().unwrap();
    if a.revoke_down {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    }
    if let Some(token) = form.get("token") {
        a.revoked_tokens.push(token.clone());
        if let Some((session_id, _)) = a.refreshes.get(token).cloned() {
            a.revoked_sessions.insert(session_id);
        }
    }
    Json(json!({"revoked": true})).into_response()
}

async fn mock_actor(State(accounts): State<SharedAccounts>, Json(body): Json<Value>) -> Response {
    let a = accounts.lock().unwrap();
    let token = body["access_token"].as_str().unwrap_or_default();
    match a.accesses.get(token) {
        Some((session_id, uuid)) if !a.revoked_sessions.contains(session_id) => Json(json!({
            "uuid": uuid,
            "id": format!("c:{}", &uuid[..8]),
            "kind": "carbon",
            "display_name": "Member",
        }))
        .into_response(),
        _ => error_response(StatusCode::UNAUTHORIZED, "token_revoked"),
    }
}

struct Site {
    db: PgPool,
    accounts: SharedAccounts,
    http: reqwest::Client,
    apps: Vec<App>,
    copies: Vec<String>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

struct Started {
    location: String,
    cookies: Vec<String>,
    state: String,
    back: String,
}

impl Started {
    fn cookie(&self) -> &str {
        pair(&self.cookies[0])
    }
}

impl Site {
    async fn run<F, Fut>(copies: usize, backend_url: &str, test: F) -> anyhow::Result<()>
    where
        F: FnOnce(Site) -> Fut,
        Fut: std::future::Future<Output = anyhow::Result<()>>,
    {
        let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
            return Ok(());
        };
        let admin = PgPool::connect(&database).await?;
        let name = format!("signin_test_{}", uuid::Uuid::new_v4().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&admin)
            .await?;
        let options: sqlx::postgres::PgConnectOptions = database.parse()?;
        let db = sqlx::postgres::PgPoolOptions::new()
            .max_connections(4)
            .connect_with(options.database(&name))
            .await?;
        sqlx::migrate!("../../migrations").run(&db).await?;

        let accounts = SharedAccounts::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let accounts_url = format!("http://{}", listener.local_addr()?);
        let accounts_router = mock_accounts_router(accounts.clone());
        let mut tasks = vec![tokio::spawn(async move {
            axum::serve(listener, accounts_router).await.unwrap();
        })];

        let mut apps = Vec::new();
        let mut urls = Vec::new();
        for _ in 0..copies {
            let app = App {
                db: db.clone(),
                accounts: AccountsClient::builder()
                    .base_url(&accounts_url)
                    .max_retries(0)
                    .build()?,
                config: Arc::new(Config {
                    contacts_url: reqwest::Url::parse(&accounts_url)?,
                    accounts_pages: tokio::sync::OnceCell::new_with(Some(ACCOUNTS_PAGES.into())),
                    backend_url: backend_url.into(),
                    accounts_url: accounts_url.clone(),
                    app_secret: "sa_app_local_test".into(),
                    public_url: SITE.into(),
                    apps_url: SITE.into(),
                    ting_url: SITE.into(),
                    ting_app_id: "silicon-organizations".into(),
                    delivery: "local".into(),
                    environment: "test".into(),
                }),
                http: reqwest::Client::builder()
                    .redirect(reqwest::redirect::Policy::none())
                    .build()?,
                cipher: Arc::new(Aes256Gcm::new_from_slice(&[7; 32]).unwrap()),
                catalog_ready: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                live_changes: tokio::sync::broadcast::channel(16).0,
                live_slots: Arc::new(tokio::sync::Semaphore::new(8)),
                turns: Arc::new(tokio::sync::Semaphore::new(2)),
                stop: Arc::new(tokio::sync::watch::channel(false).0),
            };
            let router = crate::router(app.clone());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
            urls.push(format!("http://{}", listener.local_addr()?));
            tasks.push(tokio::spawn(async move {
                axum::serve(listener, router).await.unwrap();
            }));
            apps.push(app);
        }

        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let site = Site {
            db: db.clone(),
            accounts,
            http,
            apps: apps.clone(),
            copies: urls,
            tasks,
        };
        let outcome = std::panic::AssertUnwindSafe(test(site))
            .catch_unwind()
            .await;
        for app in apps {
            app.stop.send_replace(true);
        }
        db.close().await;
        let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
        )))
        .execute(&admin)
        .await;
        admin.close().await;
        match outcome {
            Ok(result) => result,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }

    async fn get(&self, copy: usize, path: &str, cookies: &str) -> reqwest::Response {
        let mut req = self.http.get(format!("{}{path}", self.copies[copy]));
        if !cookies.is_empty() {
            req = req.header("cookie", cookies);
        }
        req.send().await.unwrap()
    }

    async fn start(&self, path: &str, cookies: &str, account: &str) -> Started {
        let r = self.get(0, path, cookies).await;
        assert_eq!(r.status(), 303);
        let location = r.headers()["location"].to_str().unwrap().to_owned();
        let asked: Fields = reqwest::Url::parse(&location)
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect();
        let code = random();
        let state = asked["state"].clone();
        self.accounts.lock().unwrap().codes.insert(
            code.clone(),
            (asked["code_challenge"].clone(), account.into()),
        );
        Started {
            location,
            cookies: set_cookies(&r),
            back: format!("/v1/session/callback?code={code}&state={state}"),
            state,
        }
    }

    async fn sign_in(&self, account: &str, existing_session: Option<&str>) -> (String, Started) {
        let started = self
            .start("/v1/session/start", existing_session.unwrap_or(""), account)
            .await;
        let cookies = match existing_session {
            Some(old) => format!("{old}; {}", started.cookie()),
            None => started.cookie().to_owned(),
        };
        let r = self.get(0, &started.back, &cookies).await;
        assert_eq!(r.status(), 303);
        assert_eq!(r.headers()["location"], format!("{SITE}/"));
        let session = session_cookie(&r).expect("sign-in must set a session cookie");
        (session, started)
    }

    async fn who(&self, copy: usize, session: &str) -> Option<String> {
        let r = self
            .http
            .get(format!("{}/v1/me", self.copies[copy]))
            .header("origin", SITE)
            .header("cookie", session)
            .send()
            .await
            .unwrap();
        if r.status() == 401 {
            return None;
        }
        assert_eq!(r.status(), 200);
        let body: Value = r.json().await.unwrap();
        Some(body["account"]["uuid"].as_str().unwrap().to_owned())
    }

    async fn sessions_count(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM browser_sessions")
            .fetch_one(&self.db)
            .await
            .unwrap()
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        for app in &self.apps {
            app.stop.send_replace(true);
        }
        for task in &self.tasks {
            task.abort();
        }
    }
}

fn set_cookies(r: &reqwest::Response) -> Vec<String> {
    r.headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap().to_owned())
        .collect()
}

fn pair(cookie: &str) -> &str {
    cookie.split(';').next().unwrap()
}

fn session_cookie(r: &reqwest::Response) -> Option<String> {
    let found = set_cookies(r).into_iter().find(|c| {
        (c.starts_with("so_session=") || c.starts_with("__Host-so_session="))
            && !c.contains("Max-Age=0")
    })?;
    Some(pair(&found).to_owned())
}

/// Applies `Set-Cookie` headers to a simple cookie jar (`name=value` list).
fn apply_cookies(jar: &mut Vec<String>, response: &reqwest::Response) {
    for raw in set_cookies(response) {
        let kv = pair(&raw);
        let (name, value) = kv.split_once('=').unwrap();
        jar.retain(|c| c.split_once('=').unwrap().0 != name);
        if !value.is_empty() && !raw.contains("Max-Age=0") {
            jar.push(kv.to_owned());
        }
    }
}

#[tokio::test]
async fn a_sign_in_finishes_once() -> anyhow::Result<()> {
    Site::run(1, "http://127.0.0.1:8660", |site| async move {
        let started = site
            .start("/v1/session/start?return_to=%2F%3Forg%3Dstudio", "", ALICE)
            .await;
        let mut jar = vec![started.cookie().to_owned()];
        let first = site.get(0, &started.back, &jar.join("; ")).await;
        assert_eq!(first.status(), 303);
        assert_eq!(first.headers()["location"], format!("{SITE}/?org=studio"));
        let mine = session_cookie(&first).expect("the first answer signs the browser in");
        apply_cookies(&mut jar, &first);
        assert_eq!(site.who(0, &mine).await.as_deref(), Some(ALICE));
        assert_eq!(site.sessions_count().await, 1);
        assert_eq!(site.accounts.lock().unwrap().grants, 1);
        let left: String =
            sqlx::query_scalar("SELECT verifier_cipher FROM browser_sign_ins WHERE state_hash=$1")
                .bind(digest(&started.state))
                .fetch_one(&site.db)
                .await?;
        assert!(left.is_empty(), "verifier_cipher is cleared once finished");

        // Replaying the callback with the original sign-in cookie gives no second session.
        let replayed = site.get(0, &started.back, started.cookie()).await;
        assert_eq!(
            session_cookie(&replayed),
            None,
            "a finished sign-in gives out no second session cookie"
        );
        assert_eq!(replayed.status(), 303);
        assert_eq!(
            replayed.headers()["location"],
            format!("{SITE}/?org=studio")
        );
        assert!(set_cookies(&replayed).is_empty());
        assert_eq!(site.sessions_count().await, 1);

        // Reloading the callback URL lands on return_to, still signed in, never with a fresh session.
        let reloaded = site.get(0, &started.back, &jar.join("; ")).await;
        assert_eq!(reloaded.status(), 303);
        assert_eq!(
            reloaded.headers()["location"],
            format!("{SITE}/?org=studio")
        );
        assert_eq!(session_cookie(&reloaded), None);
        assert!(set_cookies(&reloaded).is_empty());
        assert_eq!(site.who(0, &mine).await.as_deref(), Some(ALICE));
        assert_eq!(site.sessions_count().await, 1);

        // After signing out, reloading the callback still gives no fresh session.
        let signed_out = site
            .http
            .post(format!("{}/v1/session/sign-out", site.copies[0]))
            .header("origin", SITE)
            .header("cookie", &jar.join("; "))
            .send()
            .await?;
        assert_eq!(signed_out.status(), 200);
        apply_cookies(&mut jar, &signed_out);
        assert_eq!(site.sessions_count().await, 0);

        let after_sign_out = site.get(0, &started.back, &jar.join("; ")).await;
        assert_eq!(after_sign_out.status(), 303);
        assert_eq!(
            after_sign_out.headers()["location"],
            format!("{SITE}/?org=studio")
        );
        assert_eq!(session_cookie(&after_sign_out), None);
        assert!(set_cookies(&after_sign_out).is_empty());
        assert_eq!(site.sessions_count().await, 0);
        assert_eq!(site.accounts.lock().unwrap().grants, 1);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn the_browser_cookie_is_separate_from_the_state() -> anyhow::Result<()> {
    Site::run(
        1,
        "https://backend.organizations.example",
        |site| async move {
            let started = site.start("/v1/session/start", "", ALICE).await;
            let (name, secret) = started.cookie().split_once('=').unwrap();
            assert!(
                name.starts_with("__Host-so_signin_"),
                "each attempt needs its own __Host- cookie, got {name}"
            );
            assert!(
                !started.location.contains(secret),
                "the cookie secret must never appear in an address"
            );
            assert_eq!(
                started.cookies[0],
                format!("{name}={secret}; Path=/; HttpOnly; SameSite=Lax; Max-Age=600; Secure")
            );
            let stored_hash: Vec<u8> =
                sqlx::query_scalar("SELECT browser_hash FROM browser_sign_ins WHERE state_hash=$1")
                    .bind(digest(&started.state))
                    .fetch_one(&site.db)
                    .await?;
            assert_eq!(stored_hash, digest(secret));

            let state = &started.state;
            for wrong in [
                String::new(),
                format!("__Host-so_signin={state}"),
                format!("{name}={state}"),
                format!("{name}="),
                format!("{name}={}", URL_SAFE_NO_PAD.encode(digest(secret))),
            ] {
                let r = site.get(0, &started.back, &wrong).await;
                assert_eq!(r.status(), 303);
                assert_eq!(r.headers()["location"], format!("{SITE}/?signin=expired"));
                assert_eq!(session_cookie(&r), None);
                assert!(!r.text().await?.contains(secret));
            }
            assert_eq!(site.accounts.lock().unwrap().grants, 0);

            let done = site.get(0, &started.back, started.cookie()).await;
            assert_eq!(done.status(), 303);
            assert_eq!(done.headers()["location"], format!("{SITE}/"));
            let session = session_cookie(&done).expect("original browser finishes cleanly");
            assert!(session.starts_with("__Host-so_session="));
            let session_secret = session.split_once('=').unwrap().1;

            // Nothing secret in plain text across all tables in the database.
            let tables: Vec<String> = sqlx::query_scalar(
                "SELECT table_name::text FROM information_schema.tables \
             WHERE table_schema='public' AND table_name<>'_sqlx_migrations'",
            )
            .fetch_all(&site.db)
            .await?;
            let mut dump = String::new();
            for table in tables {
                let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                    "SELECT to_jsonb(t)::text FROM \"{table}\" t"
                )))
                .fetch_all(&site.db)
                .await?;
                for row in rows {
                    dump.push_str(&row);
                    dump.push('\n');
                }
            }
            for hidden in [secret, session_secret, "access-", "refresh-"] {
                assert!(
                    !dump.contains(hidden),
                    "found secret {hidden:?} in database"
                );
            }
            Ok(())
        },
    )
    .await
}

#[tokio::test]
async fn two_tabs_sign_in_side_by_side() -> anyhow::Result<()> {
    Site::run(1, "http://127.0.0.1:8660", |site| async move {
        let one = site
            .start("/v1/session/start?return_to=%2F%3Forg%3Dalpha", "", ALICE)
            .await;
        let two = site
            .start(
                "/v1/session/start?return_to=%2F%3Forg%3Dbeta",
                one.cookie(),
                BOB,
            )
            .await;
        assert_eq!(two.cookies.len(), 1, "tab 2 leaves tab 1's cookie alone");
        assert_ne!(
            one.cookie().split_once('=').unwrap().0,
            two.cookie().split_once('=').unwrap().0
        );

        let both = format!("{}; {}", one.cookie(), two.cookie());
        let first = site.get(0, &one.back, &both).await;
        assert_eq!(first.headers()["location"], format!("{SITE}/?org=alpha"));
        let alice = session_cookie(&first).expect("tab 1 signs in");
        assert_eq!(site.who(0, &alice).await.as_deref(), Some(ALICE));

        let second = site.get(0, &two.back, &both).await;
        assert_eq!(second.headers()["location"], format!("{SITE}/?org=beta"));
        let bob = session_cookie(&second).expect("tab 2 signs in");
        assert_eq!(site.who(0, &bob).await.as_deref(), Some(BOB));

        // At most three open sign-ins per browser; a fourth removes the oldest.
        let mut kept: Vec<String> = Vec::new();
        for n in 0..5 {
            let next = site
                .start("/v1/session/start", &kept.join("; "), ALICE)
                .await;
            for cleared in &next.cookies[1..] {
                assert_eq!(cleared.contains("Max-Age=0"), n >= 3);
                assert_eq!(
                    pair(cleared),
                    format!("{}=", kept[0].split_once('=').unwrap().0)
                );
                kept.remove(0);
            }
            kept.push(next.cookie().to_owned());
            assert_eq!(kept.len(), (n + 1).min(3));
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn a_lost_answer_is_asked_for_again() -> anyhow::Result<()> {
    Site::run(1, "http://127.0.0.1:8660", |site| async move {
        let started = site
            .start("/v1/session/start?return_to=%2F%3Forg%3Dstudio", "", ALICE)
            .await;
        let mut jar = vec![started.cookie().to_owned()];

        site.accounts.lock().unwrap().lose_answers = true;
        let lost = site.get(0, &started.back, &jar.join("; ")).await;
        assert_eq!(lost.status(), 303);
        assert_eq!(
            lost.headers()["location"],
            format!("{SITE}/?signin=unavailable")
        );
        assert_eq!(session_cookie(&lost), None);
        apply_cookies(&mut jar, &lost);
        assert!(
            !jar.is_empty(),
            "a lost answer must keep the sign-in cookie so the browser can retry"
        );
        assert_eq!(site.sessions_count().await, 0);

        site.accounts.lock().unwrap().lose_answers = false;
        let retried = site.get(0, &started.back, &jar.join("; ")).await;
        assert_eq!(retried.status(), 303);
        assert_eq!(retried.headers()["location"], format!("{SITE}/?org=studio"));
        let session = session_cookie(&retried).expect("retry finishes the sign-in");
        assert_eq!(site.who(0, &session).await.as_deref(), Some(ALICE));
        assert_eq!(site.sessions_count().await, 1);

        let a = site.accounts.lock().unwrap();
        assert_eq!(a.grants, 1, "Accounts created only one session");
        assert!(
            a.exchange_keys.len() == 2 && a.exchange_keys[0] == a.exchange_keys[1],
            "both attempts sent the same Idempotency-Key: {:?}",
            a.exchange_keys
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn two_copies_finish_a_sign_in_once() -> anyhow::Result<()> {
    Site::run(2, "http://127.0.0.1:8660", |site| async move {
        let started = site
            .start("/v1/session/start?return_to=%2F%3Forg%3Dstudio", "", ALICE)
            .await;
        site.accounts.lock().unwrap().exchange_delay = Duration::from_millis(200);
        let (a, b, c, d) = tokio::join!(
            site.get(0, &started.back, started.cookie()),
            site.get(1, &started.back, started.cookie()),
            site.get(0, &started.back, started.cookie()),
            site.get(1, &started.back, started.cookie()),
        );
        let answers = [&a, &b, &c, &d];
        for answer in answers {
            assert_eq!(answer.status(), 303);
            assert_eq!(answer.headers()["location"], format!("{SITE}/?org=studio"));
        }
        let issued: Vec<String> = answers.into_iter().filter_map(session_cookie).collect();
        assert_eq!(
            issued.len(),
            1,
            "exactly one answer hands out a session cookie"
        );
        assert_eq!(site.sessions_count().await, 1);
        assert_eq!(site.accounts.lock().unwrap().grants, 1);
        assert_eq!(site.who(0, &issued[0]).await.as_deref(), Some(ALICE));
        assert_eq!(site.who(1, &issued[0]).await.as_deref(), Some(ALICE));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn a_sign_in_from_the_version_before_starts_again() -> anyhow::Result<()> {
    Site::run(1, "http://127.0.0.1:8660", |site| async move {
        let state = random();
        let verifier = random();
        let code = random();
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        site.accounts
            .lock()
            .unwrap()
            .codes
            .insert(code.clone(), (challenge, ALICE.into()));
        // Exactly what the old version sealed into its single `so_signin` cookie.
        let old_cookie = site.apps[0]
            .seal(&json!({
                "state": state,
                "verifier": verifier,
                "return_to": "/?org=studio",
                "until": now() + SIGN_IN_SECONDS,
            }))
            .unwrap();
        let r = site
            .get(
                0,
                &format!("/v1/session/callback?code={code}&state={state}"),
                &format!("so_signin={old_cookie}"),
            )
            .await;
        assert_eq!(r.status(), 303);
        assert_eq!(r.headers()["location"], format!("{SITE}/?signin=expired"));
        assert_eq!(session_cookie(&r), None);
        assert_eq!(site.accounts.lock().unwrap().grants, 0);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn return_to_takes_only_short_paths_of_the_page() -> anyhow::Result<()> {
    Site::run(1, "http://127.0.0.1:8660", |site| async move {
        let long = format!("/{}", "a".repeat(2_000));
        for bad in [
            "https://evil.example/",
            "//evil.example/",
            "/\\evil.example/",
            "/a\r\nb",
            "/a\x7fb",
            "/a\u{0085}b",
            "/a\0b",
            &long,
        ] {
            let query = reqwest::Url::parse_with_params("http://a/", [("return_to", bad)])?
                .query()
                .unwrap()
                .to_owned();
            let started = site
                .start(&format!("/v1/session/start?{query}"), "", ALICE)
                .await;
            let done = site.get(0, &started.back, started.cookie()).await;
            assert_eq!(done.status(), 303, "{bad:?}");
            assert_eq!(done.headers()["location"], format!("{SITE}/"), "{bad:?}");
        }
        // Valid paths, including a non-ASCII segment, stay on the page and never fail.
        for (path, expected) in [
            (
                "/?org=studio&section=teams",
                format!("{SITE}/?org=studio&section=teams"),
            ),
            ("/invites/abc", format!("{SITE}/invites/abc")),
            ("/%C3%A9", format!("{SITE}/%C3%A9")),
        ] {
            let query = reqwest::Url::parse_with_params("http://a/", [("return_to", path)])?
                .query()
                .unwrap()
                .to_owned();
            let started = site
                .start(&format!("/v1/session/start?{query}"), "", ALICE)
                .await;
            let done = site.get(0, &started.back, started.cookie()).await;
            assert_eq!(done.status(), 303, "{path:?}");
            assert_eq!(done.headers()["location"], expected, "{path:?}");
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn a_replaced_sign_in_is_ended_without_delaying_the_new_one() -> anyhow::Result<()> {
    Site::run(1, "http://127.0.0.1:8660", |site| async move {
        // Browser 1 signs in as Alice; Browser 2 signs in as Bob.
        let (alice, _) = site.sign_in(ALICE, None).await;
        let (bob, _) = site.sign_in(BOB, None).await;
        assert_eq!(site.who(0, &alice).await.as_deref(), Some(ALICE));
        assert_eq!(site.who(0, &bob).await.as_deref(), Some(BOB));
        assert_eq!(site.sessions_count().await, 2);

        // Slow Accounts revocation must not delay the new sign-in.
        site.accounts.lock().unwrap().revoke_delay = Duration::from_millis(1200);
        let started_carol = site.start("/v1/session/start", &alice, CAROL).await;
        let begun = std::time::Instant::now();
        let done = site
            .get(
                0,
                &started_carol.back,
                &format!("{alice}; {}", started_carol.cookie()),
            )
            .await;
        let took = begun.elapsed();
        assert_eq!(done.status(), 303);
        assert_eq!(done.headers()["location"], format!("{SITE}/"));
        let carol = session_cookie(&done).expect("new sign-in succeeds");
        assert!(
            took < Duration::from_millis(800),
            "revoking the replaced session delayed the new sign-in ({took:?})"
        );

        // Replaced session is immediately gone here; new session and other browser keep working.
        assert_eq!(
            site.who(0, &alice).await,
            None,
            "replaced session ends here immediately"
        );
        assert_eq!(site.who(0, &carol).await.as_deref(), Some(CAROL));
        assert_eq!(site.who(0, &bob).await.as_deref(), Some(BOB));
        assert_eq!(site.sessions_count().await, 2);

        // Background revocation finishes at Accounts for Alice only, then clears the queue row.
        let deadline = std::time::Instant::now() + Duration::from_secs(4);
        while site.accounts.lock().unwrap().revoked_tokens.is_empty()
            && std::time::Instant::now() < deadline
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        {
            let a = site.accounts.lock().unwrap();
            assert_eq!(
                a.revoked_tokens.len(),
                1,
                "exactly Alice's refresh token was revoked"
            );
            assert!(a.revoked_sessions.contains(&1));
            assert!(
                !a.revoked_sessions.contains(&2),
                "Bob's session was not revoked"
            );
            assert!(
                !a.revoked_sessions.contains(&3),
                "Carol's session was not revoked"
            );
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            let queued: i64 = sqlx::query_scalar("SELECT count(*) FROM ended_browser_sessions")
                .fetch_one(&site.db)
                .await?;
            if queued == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let queued: i64 = sqlx::query_scalar("SELECT count(*) FROM ended_browser_sessions")
            .fetch_one(&site.db)
            .await?;
        assert_eq!(queued, 0);

        // Reloading Carol's finished callback must not end Carol's session.
        let reload = site
            .get(
                0,
                &started_carol.back,
                &format!("{carol}; {}", started_carol.cookie()),
            )
            .await;
        assert_eq!(reload.status(), 303);
        assert_eq!(session_cookie(&reload), None);
        assert_eq!(site.who(0, &carol).await.as_deref(), Some(CAROL));
        assert_eq!(site.accounts.lock().unwrap().revoked_tokens.len(), 1);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn a_replaced_sign_in_is_ended_after_accounts_returns() -> anyhow::Result<()> {
    Site::run(1, "http://127.0.0.1:8660", |site| async move {
        let worker_app = site.apps[0].clone();
        let worker = tokio::spawn(async move { worker::run(worker_app).await });

        let (alice, _) = site.sign_in(ALICE, None).await;
        site.accounts.lock().unwrap().revoke_down = true;
        let (bob, _) = site.sign_in(BOB, Some(&alice)).await;

        // Even while Accounts refuses revoke, the new sign-in works and Alice's is gone here.
        assert_eq!(site.who(0, &alice).await, None);
        assert_eq!(site.who(0, &bob).await.as_deref(), Some(BOB));
        assert!(site.accounts.lock().unwrap().revoked_tokens.is_empty());

        // The queued row keeps tokens sealed, never in plain text.
        let queued: String = sqlx::query_scalar("SELECT token_cipher FROM ended_browser_sessions")
            .fetch_one(&site.db)
            .await?;
        assert!(!queued.contains("access-") && !queued.contains("refresh-"));

        // Give the first background attempt a moment to fail, then bring Accounts back.
        tokio::time::sleep(Duration::from_millis(200)).await;
        site.accounts.lock().unwrap().revoke_down = false;

        let deadline = std::time::Instant::now() + Duration::from_secs(6);
        while site.accounts.lock().unwrap().revoked_tokens.is_empty()
            && std::time::Instant::now() < deadline
        {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(
            site.accounts.lock().unwrap().revoked_tokens.len(),
            1,
            "worker revokes the replaced session once Accounts returns"
        );
        assert_eq!(site.who(0, &bob).await.as_deref(), Some(BOB));

        site.apps[0].stop.send_replace(true);
        let _ = tokio::time::timeout(Duration::from_secs(3), worker).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn a_replaced_sign_in_during_renewal_is_ended_after_it_finishes() -> anyhow::Result<()> {
    Site::run(1, "http://127.0.0.1:8660", |site| async move {
        let (alice, _) = site.sign_in(ALICE, None).await;
        // Force Alice's next request to renew, and make renewal slow so the row stays locked.
        let alice_id = alice.split_once('=').unwrap().1;
        sqlx::query("UPDATE browser_sessions SET access_expires_at=0 WHERE digest=$1")
            .bind(digest(alice_id))
            .execute(&site.db)
            .await?;
        site.accounts.lock().unwrap().refresh_delay = Duration::from_millis(600);

        let renewing = {
            let http = site.http.clone();
            let url = format!("{}/v1/me", site.copies[0]);
            let alice = alice.clone();
            tokio::spawn(async move {
                http.get(url)
                    .header("origin", SITE)
                    .header("cookie", alice)
                    .send()
                    .await
            })
        };
        // Wait until renewal holds the row lock.
        tokio::time::sleep(Duration::from_millis(100)).await;

        // Replace Alice's session with Bob's: must not wait for Alice's slow renewal.
        let started_bob = site.start("/v1/session/start", &alice, BOB).await;
        let begun = std::time::Instant::now();
        let done = site
            .get(
                0,
                &started_bob.back,
                &format!("{alice}; {}", started_bob.cookie()),
            )
            .await;
        let took = begun.elapsed();
        assert_eq!(done.status(), 303);
        let bob = session_cookie(&done).expect("new sign-in succeeds without waiting on renewal");
        assert!(
            took < Duration::from_millis(400),
            "replacing a renewing session waited on renewal ({took:?})"
        );
        let _ = renewing.await;

        // After the renewal commits, the background task deletes the row and revokes the newest token.
        let deadline = std::time::Instant::now() + Duration::from_secs(4);
        while site.accounts.lock().unwrap().revoked_tokens.is_empty()
            && std::time::Instant::now() < deadline
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(site.who(0, &alice).await, None);
        assert_eq!(site.who(0, &bob).await.as_deref(), Some(BOB));
        let a = site.accounts.lock().unwrap();
        assert_eq!(a.revoked_tokens.len(), 1);
        assert!(a.revoked_sessions.contains(&1));
        assert!(!a.revoked_sessions.contains(&2));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn an_invitation_that_replaces_a_session_ends_the_old_one() -> anyhow::Result<()> {
    Site::run(1, "http://127.0.0.1:8660", |site| async move {
        let make_invite = async |db: &PgPool| -> anyhow::Result<String> {
            let [owner, invite] = std::array::from_fn(|_| uuid::Uuid::new_v4().to_string());
            let org_id = format!("inv-{}", &invite[..8]);
            let mut org = Organization::new(org_id.clone(), "Studio".into(), None, now());
            org.members.insert(
                owner.clone(),
                serde_json::from_value(json!({
                    "uuid": owner,
                    "id": "c:owner.example",
                    "kind": "carbon",
                    "display_name": "Owner",
                    "pfp_url": "",
                    "org_id": org_id,
                    "owner": true,
                    "joined_at": now(),
                }))?,
            );
            org.invites.insert(
                invite.clone(),
                serde_json::from_value(json!({
                    "id": invite,
                    "target": "carol@example.test",
                    "handle": "carol",
                    "invited_by": owner,
                    "created_at": now(),
                    "expires_at": now() + 9999,
                    "status": "pending",
                }))?,
            );
            insert_org(db, &org).await?;
            sqlx::query("INSERT INTO invitations VALUES($1,$2,'carol@example.test','pending',$3)")
                .bind(&invite)
                .bind(&org_id)
                .bind(now() + 9999)
                .execute(db)
                .await?;
            Ok(invite)
        };

        // Replacing a session via POST /v1/session/work-invite ends the old one.
        let (alice, _) = site.sign_in(ALICE, None).await;
        let invite = make_invite(&site.db).await?;
        let body = reqwest::Url::parse_with_params(
            "http://a/",
            [("invitation_id", &*invite), ("invitation_proof", "proof-1")],
        )?
        .query()
        .unwrap()
        .to_owned();
        let done = site
            .http
            .post(format!("{}/v1/session/work-invite", site.copies[0]))
            .header("origin", ACCOUNTS_PAGES)
            .header("cookie", &alice)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await?;
        assert_eq!(done.status(), 303);
        let carol_1 = session_cookie(&done).expect("work-invite signs in");
        assert_eq!(site.who(0, &alice).await, None);
        assert_eq!(site.who(0, &carol_1).await.as_deref(), Some(CAROL));

        // Replacing a session via POST /v1/invites/{id}/accept from our page also ends the old one.
        let invite_2 = make_invite(&site.db).await?;
        let accepted = site
            .http
            .post(format!("{}/v1/invites/{invite_2}/accept", site.copies[0]))
            .header("origin", SITE)
            .header("cookie", &carol_1)
            .header("idempotency-key", "accept-replace")
            .json(&json!({"invitation_proof": "proof-2"}))
            .send()
            .await?;
        assert_eq!(accepted.status(), 200);
        let carol_2 = session_cookie(&accepted).expect("accept signs in");
        assert_eq!(site.who(0, &carol_1).await, None);
        assert_eq!(site.who(0, &carol_2).await.as_deref(), Some(CAROL));

        let deadline = std::time::Instant::now() + Duration::from_secs(4);
        while site.accounts.lock().unwrap().revoked_tokens.len() < 2
            && std::time::Instant::now() < deadline
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let a = site.accounts.lock().unwrap();
        assert_eq!(a.revoked_tokens.len(), 2);
        assert!(a.revoked_sessions.contains(&1));
        assert!(a.revoked_sessions.contains(&2));
        assert!(!a.revoked_sessions.contains(&3));
        Ok(())
    })
    .await
}
