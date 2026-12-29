use super::*;
use crate::integrations::tests::{TestServer, insert_org, serve};
use std::sync::Mutex;

const SITE: &str = "http://127.0.0.1";
const ACCOUNTS: &str = "https://accounts.example";
/// Sites that only look like ours, and one without a name.
const OTHERS: [&str; 6] = [
    "null",
    "https://evil.example",
    "http://127.0.0.1.evil.example",
    "http://127.0.0.1:8660",
    "https://127.0.0.1",
    "http://127.0.0.1/",
];

/// Accounts with one sign-in. It ends a sign-in whose refresh token comes twice, except as the same
/// request again.
#[derive(Default)]
struct Accounts {
    uuid: String,
    newest: u32,
    /// The key of each renewal, by the refresh token it used.
    renewals: BTreeMap<String, String>,
    ended: bool,
    stolen: bool,
    /// How long new access tokens last.
    lasts: i64,
    /// Renew, but let the answer get lost.
    lose_answer: bool,
    down: bool,
    calls: Vec<String>,
}
type Shared = Arc<Mutex<Accounts>>;

fn refuse(status: u16, code: &str) -> Response {
    let body = json!({"error":{"code":code,"message":"The stand-in refuses this."}});
    (StatusCode::from_u16(status).unwrap(), Json(body)).into_response()
}
fn grant_refused(code: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({"error":code}))).into_response()
}
impl Accounts {
    fn tokens(&self, number: u32) -> Response {
        Json(json!({
            "access_token":format!("access-{number}"),"token_type":"Bearer","expires_in":self.lasts,
            "refresh_token":format!("refresh-{number}"),
        }))
        .into_response()
    }
    fn answer(&mut self, path: &str, key: &str, body: &str) -> Response {
        self.calls.push(path.rsplit('/').next().unwrap().into());
        if self.down {
            return refuse(503, "unavailable");
        }
        let form: Fields = reqwest::Url::parse(&format!("http://form/?{body}"))
            .map(|url| url.query_pairs().into_owned().collect())
            .unwrap_or_default();
        let sent: Value = serde_json::from_str(body).unwrap_or_default();
        match path {
            "/v1/oauth/token" if form["grant_type"] == "refresh_token" => {
                let token = form["refresh_token"].clone();
                let number: u32 = token.strip_prefix("refresh-").unwrap().parse().unwrap();
                assert!(!key.is_empty(), "a renewal needs a key");
                match self.renewals.get(&token) {
                    Some(first) if first != key => {
                        (self.stolen, self.ended) = (true, true);
                    }
                    Some(_) if !self.ended => return self.tokens(number + 1),
                    _ => {}
                }
                if self.ended {
                    return grant_refused("invalid_grant");
                }
                self.renewals.insert(token, key.into());
                self.newest = number + 1;
                if std::mem::take(&mut self.lose_answer) {
                    return refuse(502, "lost");
                }
                self.tokens(self.newest)
            }
            "/v1/oauth/token" => {
                if form.get("code").is_some_and(|code| code != "right") {
                    return grant_refused("invalid_grant");
                }
                if form.contains_key("code") {
                    assert_eq!(form["redirect_uri"], format!("{SITE}/auth/callback"));
                    assert_eq!(form["code_verifier"].len(), 43);
                }
                self.ended = false;
                self.tokens(self.newest)
            }
            "/v1/oauth/revoke" => {
                assert_eq!(form["token"], format!("refresh-{}", self.newest));
                self.ended = true;
                Json(json!({"revoked":true})).into_response()
            }
            "/v1/internal/organizations/actor" => match sent["access_token"].as_str() {
                Some(token) if token.starts_with("access-") && !self.ended => {
                    Json(json!({"uuid":self.uuid,"id":"c:maya","kind":"carbon","display_name":"Maya"}))
                        .into_response()
                }
                _ => refuse(401, "token_revoked"),
            },
            path if path.ends_with("/accounts") => Json(json!({
                "account":{"uuid":uuid::Uuid::new_v4().to_string(),"id":"c:maya.example","kind":"carbon","display_name":"Maya"},
                "slt":sent["invitation_proof"].is_string().then_some("short-lived"),
            }))
            .into_response(),
            _ => Json(json!({})).into_response(),
        }
    }
}

struct World {
    server: TestServer,
    accounts: Shared,
    http: reqwest::Client,
}
/// None without a database, as in the other tests.
async fn world() -> anyhow::Result<Option<World>> {
    let Ok(database) = std::env::var("ORGANIZATIONS_TEST_DATABASE_URL") else {
        return Ok(None);
    };
    // The tests run together, and a Mac allows a process 256 open files.
    let db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(4)
        .connect(&database)
        .await?;
    sqlx::migrate!("../../migrations").run(&db).await?;
    let accounts = Shared::new(Mutex::new(Accounts {
        uuid: uuid::Uuid::new_v4().to_string(),
        lasts: 1800,
        ..Default::default()
    }));
    let server = serve(db, stand_in(&accounts)).await?;
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    Ok(Some(World {
        server,
        accounts,
        http,
    }))
}
fn stand_in(accounts: &Shared) -> Router {
    let accounts = accounts.clone();
    Router::new().fallback(
        move |uri: axum::http::Uri, headers: HeaderMap, body: String| async move {
            let key = headers.get("idempotency-key").and_then(|k| k.to_str().ok());
            let key = key.unwrap_or_default().to_owned();
            let answer = accounts.lock().unwrap().answer(uri.path(), &key, &body);
            // Time for others to come at the same moment.
            tokio::time::sleep(Duration::from_millis(100)).await;
            answer
        },
    )
}
impl World {
    fn request(&self, method: &str, path: &str) -> reqwest::RequestBuilder {
        let method = reqwest::Method::from_bytes(method.as_bytes()).unwrap();
        self.http
            .request(method, format!("{}{path}", self.server.url))
    }
    /// As our page asks.
    fn page(&self, method: &str, path: &str, cookie: &str) -> reqwest::RequestBuilder {
        self.request(method, path)
            .header("origin", SITE)
            .header("cookie", cookie)
    }
    async fn sign_in(&self) -> anyhow::Result<String> {
        let (cookie, state) = self.start("").await?;
        let path = format!("/v1/session/callback?code=right&state={state}");
        let done = self
            .request("GET", &path)
            .header("cookie", cookie)
            .send()
            .await?;
        assert_eq!(done.headers()["location"], format!("{SITE}/"));
        Ok(given(&done)["so_session"].clone())
    }
    /// The cookie of a sign-in that was started, and its state.
    async fn start(&self, query: &str) -> anyhow::Result<(String, String)> {
        let path = format!("/v1/session/start{query}");
        let started = self.request("GET", &path).send().await?;
        assert_eq!(started.status(), 303);
        let there = reqwest::Url::parse(started.headers()["location"].to_str()?)?;
        let state = there.query_pairs().find(|(name, _)| name == "state");
        let state = state.unwrap().1.into_owned();
        let cookie = given(&started)
            .into_iter()
            .find(|(name, _)| name.starts_with("so_signin_"))
            .unwrap()
            .1;
        Ok((cookie, state))
    }
    async fn sessions(&self, cookie: &str) -> anyhow::Result<i64> {
        let id = cookie.split_once('=').unwrap().1;
        Ok(
            sqlx::query_scalar("SELECT count(*) FROM browser_sessions WHERE digest=$1")
                .bind(digest(id))
                .fetch_one(&self.server.app.db)
                .await?,
        )
    }
    async fn change(&self, cookie: &str, sql: &'static str) -> anyhow::Result<()> {
        let id = cookie.split_once('=').unwrap().1;
        let changed = sqlx::query(sql)
            .bind(digest(id))
            .execute(&self.server.app.db);
        assert_eq!(changed.await?.rows_affected(), 1);
        Ok(())
    }
    /// The access token is about to end.
    async fn age(&self, cookie: &str) -> anyhow::Result<()> {
        self.change(
            cookie,
            "UPDATE browser_sessions SET access_expires_at=0 WHERE digest=$1",
        )
        .await
    }
}
/// `name=value` of each cookie an answer sets, by name. An ended one is `name=`.
fn given(response: &reqwest::Response) -> Fields {
    let cookies = response.headers().get_all("set-cookie").iter();
    cookies
        .map(|cookie| {
            let cookie = cookie.to_str().unwrap();
            assert!(cookie.contains("; HttpOnly; SameSite=Lax"), "{cookie}");
            let pair = cookie.split(';').next().unwrap();
            (pair.split_once('=').unwrap().0.into(), pair.into())
        })
        .collect()
}

#[tokio::test]
async fn a_browser_signs_in_and_gets_only_a_random_id() -> anyhow::Result<()> {
    let Some(world) = world().await? else {
        return Ok(());
    };
    let path = "/v1/session/start?switch=1&return_to=%2F%3Forg%3Dstudio";
    let started = world.request("GET", path).send().await?;
    let there = reqwest::Url::parse(started.headers()["location"].to_str()?)?;
    assert_eq!(there.origin().ascii_serialization(), ACCOUNTS);
    let asked: Fields = there.query_pairs().into_owned().collect();
    assert_eq!(asked["client_id"], APP_ID);
    assert_eq!(asked["redirect_uri"], format!("{SITE}/auth/callback"));
    assert_eq!(asked["prompt"], "login");
    assert_eq!(asked["code_challenge_method"], "S256");
    let flow = given(&started)
        .into_iter()
        .find(|(name, _)| name.starts_with("so_signin_"))
        .unwrap()
        .1;

    let finish = async |query: String, cookie: &str| -> anyhow::Result<reqwest::Response> {
        let request = world.request("GET", &format!("/v1/session/callback?{query}"));
        Ok(request.header("cookie", cookie).send().await?)
    };
    let state = &asked["state"];
    // Another browser, another sign-in, a refusal, and a code that Accounts does not know.
    for (query, cookie, reason) in [
        (format!("code=right&state={state}"), "", "expired"),
        (
            format!("code=right&state={state}"),
            "so_signin=forged",
            "expired",
        ),
        ("code=right&state=other".into(), &*flow, "expired"),
        ("code=right".into(), &*flow, "expired"),
        (
            format!("error=access_denied&state={state}"),
            &*flow,
            "cancelled",
        ),
        (format!("state={state}"), &*flow, "missing"),
        (format!("code=wrong&state={state}"), &*flow, "failed"),
    ] {
        let answer = finish(query, cookie).await?;
        assert_eq!(
            answer.headers()["location"],
            format!("{SITE}/?signin={reason}")
        );
        assert!(!given(&answer).contains_key("so_session"));
    }
    world.accounts.lock().unwrap().down = true;
    let answer = finish(format!("code=right&state={state}"), &flow).await?;
    assert_eq!(
        answer.headers()["location"],
        format!("{SITE}/?signin=unavailable")
    );
    world.accounts.lock().unwrap().down = false;

    let answer = finish(format!("code=right&state={state}"), &flow).await?;
    assert_eq!(answer.headers()["location"], format!("{SITE}/?org=studio"));
    assert_eq!(answer.headers()["cache-control"], "no-store");
    let cookies = given(&answer);
    assert_eq!(cookies["so_signed_in"], "so_signed_in=1");
    let session = &cookies["so_session"];
    assert_eq!(session.len(), "so_session=".len() + 43);
    assert_eq!(world.sessions(session).await?, 1);
    let saved: String =
        sqlx::query_scalar("SELECT token_cipher FROM browser_sessions WHERE digest=$1")
            .bind(digest(session.split_once('=').unwrap().1))
            .fetch_one(&world.server.app.db)
            .await?;
    assert!(!saved.contains("access-") && !saved.contains("refresh-"));

    let me = world.page("GET", "/v1/me", session).send().await?;
    assert_eq!(me.status(), 200);
    let me: Value = me.json().await?;
    assert_eq!(me["account"]["id"], "c:maya");
    // A picture or a download names no origin.
    let plain = world.request("GET", "/v1/me").header("cookie", session);
    assert_eq!(plain.send().await?.status(), 200);
    // The cookie is no bearer token, and routes for other apps know nothing of it.
    let id = session.split_once('=').unwrap().1;
    let bearer = world
        .request("GET", "/v1/me")
        .bearer_auth(id)
        .send()
        .await?;
    assert_eq!(bearer.status(), 401);
    let other = world.page("GET", "/v1/integrations/briefcase/me", session);
    assert_eq!(other.send().await?.status(), 401);
    Ok(())
}

#[tokio::test]
async fn a_sign_in_returns_only_to_our_site() -> anyhow::Result<()> {
    let Some(world) = world().await? else {
        return Ok(());
    };
    let app = &world.server.app;
    for path in [
        "https://evil.example/",
        "//evil.example/",
        "/\\evil.example/",
        "/\n/evil.example/",
        "/\t/evil.example/",
        "\\\\evil.example",
        "javascript:alert(1)",
        "evil.example",
        "@evil.example",
        "",
    ] {
        assert_eq!(page_address(app, path), format!("{SITE}/"), "{path:?}");
        let (cookie, state) = world
            .start(&format!(
                "?{}",
                reqwest::Url::parse_with_params("http://a/", [("return_to", path)])?
                    .query()
                    .unwrap()
            ))
            .await?;
        let done = world
            .request(
                "GET",
                &format!("/v1/session/callback?code=right&state={state}"),
            )
            .header("cookie", cookie)
            .send()
            .await?;
        assert_eq!(done.headers()["location"], format!("{SITE}/"), "{path:?}");
    }
    for path in [
        "/?org=studio&section=teams",
        "/invites/abc",
        "/..//evil.example",
    ] {
        let address = reqwest::Url::parse(&page_address(app, path))?;
        assert_eq!(address.origin().ascii_serialization(), SITE);
    }
    Ok(())
}

#[tokio::test]
async fn a_session_is_renewed_once_whoever_asks() -> anyhow::Result<()> {
    let Some(world) = world().await? else {
        return Ok(());
    };
    let session = world.sign_in().await?;
    // Tokens belong to the Accounts that issued them. This server has another address for it.
    let other = serve(world.server.app.db.clone(), stand_in(&world.accounts)).await?;
    let ask = world.http.get(format!("{}/v1/me", other.url));
    let refused = ask.header("cookie", &session).send().await?;
    assert_eq!(refused.status(), 401);

    // A second server with the same settings.
    let copy = App {
        db: PgPool::connect(&std::env::var("ORGANIZATIONS_TEST_DATABASE_URL")?).await?,
        turns: Arc::new(tokio::sync::Semaphore::new(3)),
        ..world.server.app.clone()
    };
    for round in 1..=3 {
        world.age(&session).await?;
        let id = session.split_once('=').unwrap().1.to_owned();
        let many = (0..30).map(|n| {
            let app = if n % 2 == 0 {
                world.server.app.clone()
            } else {
                copy.clone()
            };
            let id = id.clone();
            tokio::spawn(async move { access_token(&app, &id).await })
        });
        for token in futures_util::future::join_all(many).await {
            let token = token?.map_err(|e| anyhow::anyhow!("{:?}", e.0))?;
            assert_eq!(token.as_deref(), Some(&*format!("access-{round}")));
        }
    }
    let accounts = world.accounts.lock().unwrap();
    assert!(!accounts.stolen);
    assert_eq!(accounts.renewals.len(), 3);
    let asked = accounts
        .calls
        .iter()
        .filter(|call| *call == "token")
        .count();
    assert_eq!(asked, 4, "one sign-in and one renewal each round");
    Ok(())
}

#[tokio::test]
async fn a_lost_or_late_renewal_never_costs_the_sign_in() -> anyhow::Result<()> {
    let Some(world) = world().await? else {
        return Ok(());
    };
    let session = world.sign_in().await?;
    let me = async || -> anyhow::Result<reqwest::Response> {
        Ok(world.page("GET", "/v1/me", &session).send().await?)
    };
    world.age(&session).await?;
    world.accounts.lock().unwrap().lose_answer = true;
    let lost = me().await?;
    assert_eq!(lost.status(), 503);
    assert_eq!(lost.headers()["access-control-allow-origin"], SITE);
    assert!(given(&lost).is_empty());
    // The next request sends the same renewal again.
    assert_eq!(me().await?.status(), 200);
    assert!(!world.accounts.lock().unwrap().stolen);

    // A browser that goes away in the middle leaves the new tokens behind.
    world.age(&session).await?;
    let gone = world
        .page("GET", "/v1/me", &session)
        .timeout(Duration::from_millis(40));
    assert!(gone.send().await.is_err());
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(me().await?.status(), 200);
    assert_eq!(world.accounts.lock().unwrap().renewals.len(), 2);

    world.age(&session).await?;
    world.accounts.lock().unwrap().down = true;
    assert_eq!(me().await?.status(), 503);
    assert_eq!(world.sessions(&session).await?, 1);
    world.accounts.lock().unwrap().down = false;
    assert_eq!(me().await?.status(), 200);
    Ok(())
}

#[tokio::test]
async fn an_ended_session_is_forgotten() -> anyhow::Result<()> {
    let Some(world) = world().await? else {
        return Ok(());
    };
    let refused = async |session: &str| -> anyhow::Result<()> {
        let cookies = format!("so_signed_in=1; {session}");
        let answer = world.page("GET", "/v1/me", &cookies).send().await?;
        assert_eq!(answer.status(), 401);
        assert_eq!(answer.headers()["access-control-allow-credentials"], "true");
        let cookies = given(&answer);
        assert_eq!(cookies["so_session"], "so_session=");
        assert_eq!(cookies["so_signed_in"], "so_signed_in=");
        Ok(())
    };
    // Accounts ended the sign-in while its access token still had time left.
    let session = world.sign_in().await?;
    world.accounts.lock().unwrap().ended = true;
    refused(&session).await?;
    assert_eq!(world.sessions(&session).await?, 0);

    // It ended, and the next renewal finds out.
    let session = world.sign_in().await?;
    world.age(&session).await?;
    world.accounts.lock().unwrap().ended = true;
    refused(&session).await?;
    assert_eq!(world.sessions(&session).await?, 0);

    // Its 900 days are over. The next sign-in clears it away.
    let session = world.sign_in().await?;
    world
        .change(
            &session,
            "UPDATE browser_sessions SET expires_at=0 WHERE digest=$1",
        )
        .await?;
    refused(&session).await?;
    world.sign_in().await?;
    assert_eq!(world.sessions(&session).await?, 0);

    refused("so_session=made-up").await?;
    // A visitor who never signed in keeps every other cookie, and gets none.
    let answer = world.page("GET", "/v1/me", "theme=dark").send().await?;
    assert_eq!(answer.status(), 401);
    assert!(given(&answer).is_empty());
    // What everybody may read stays readable.
    let open = world.page("GET", "/v1/orgs/availability/studio", "so_session=made-up");
    assert_eq!(open.send().await?.status(), 200);
    Ok(())
}

#[tokio::test]
async fn signing_out_ends_it_here_and_at_accounts() -> anyhow::Result<()> {
    let Some(world) = world().await? else {
        return Ok(());
    };
    let session = world.sign_in().await?;
    let path = "/v1/session/sign-out";
    for origin in OTHERS {
        let request = world.request("POST", path).header("origin", origin);
        assert_eq!(
            request.header("cookie", &session).send().await?.status(),
            403
        );
    }
    let request = world.request("POST", path).header("cookie", &session);
    assert_eq!(request.send().await?.status(), 403);
    assert_eq!(world.sessions(&session).await?, 1);

    world.accounts.lock().unwrap().down = true;
    let kept = world.page("POST", path, &session).send().await?;
    assert_eq!(kept.status(), 503);
    assert!(given(&kept).is_empty());
    assert_eq!(world.sessions(&session).await?, 1);
    world.accounts.lock().unwrap().down = false;

    // Also with an access token that has ended.
    world.age(&session).await?;
    let done = world.page("POST", path, &session).send().await?;
    assert_eq!(done.status(), 200);
    assert_eq!(given(&done)["so_session"], "so_session=");
    assert_eq!(given(&done)["so_signed_in"], "so_signed_in=");
    assert_eq!(world.sessions(&session).await?, 0);
    assert!(world.accounts.lock().unwrap().ended);
    let after = world.page("GET", "/v1/me", &session).send().await?;
    assert_eq!(after.status(), 401);
    // Twice is no mistake.
    assert_eq!(
        world.page("POST", path, &session).send().await?.status(),
        200
    );
    Ok(())
}

#[tokio::test]
async fn a_cookie_changes_things_only_from_our_page() -> anyhow::Result<()> {
    let Some(world) = world().await? else {
        return Ok(());
    };
    let session = world.sign_in().await?;
    let connect = |request: reqwest::RequestBuilder| {
        request
            .header("idempotency-key", uuid::Uuid::new_v4().to_string())
            .json(&json!({"enabled":false}))
    };
    let path = "/v1/contacts/connection";
    let page = connect(world.page("POST", path, &session)).send().await?;
    assert_eq!(page.status(), 200);
    let mut origins: Vec<Option<&str>> = OTHERS.map(Some).to_vec();
    origins.push(None);
    for origin in origins {
        let from = |request: reqwest::RequestBuilder| match origin {
            Some(origin) => request.header("origin", origin),
            None => request,
        };
        let cookie = from(world.request("POST", path)).header("cookie", &session);
        let answer = connect(cookie).send().await?;
        assert_eq!(answer.status(), 403, "{origin:?}");
        let answer: Value = answer.json().await?;
        assert_eq!(answer["error"]["code"], "invalid_origin");
        // A bearer token works from anywhere, as before.
        let bearer = from(world.request("POST", path)).bearer_auth("access-0");
        assert_eq!(connect(bearer).send().await?.status(), 200, "{origin:?}");
        // Reading from another site: the cookie counts for nothing.
        if origin.is_some() {
            let read = from(world.request("GET", path)).header("cookie", &session);
            assert_eq!(read.send().await?.status(), 401, "{origin:?}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn only_our_page_may_send_cookies_across_origins() -> anyhow::Result<()> {
    let Some(world) = world().await? else {
        return Ok(());
    };
    let header = |answer: &reqwest::Response, name: &str| {
        let value = answer.headers().get(name);
        value.map(|value| value.to_str().unwrap().to_owned())
    };
    let allowed = |answer: &reqwest::Response| {
        assert_eq!(header(answer, "vary").as_deref(), Some("origin"));
        (
            header(answer, "access-control-allow-origin"),
            header(answer, "access-control-allow-credentials"),
        )
    };
    let ours = (Some(SITE.into()), Some("true".into()));
    let everybody = (Some("*".into()), None);
    // An answer, a refusal, an unknown path, a wrong method and a refused origin.
    for (method, path) in [
        ("GET", "/v1/meta"),
        ("GET", "/v1/me"),
        ("GET", "/v1/session/nothing"),
        ("GET", "/v1/session/sign-out"),
        ("POST", "/v1/session/work-invite"),
        ("GET", "/v1/logos/nothing"),
    ] {
        let page = world.request(method, path).header("origin", SITE);
        assert_eq!(allowed(&page.send().await?), ours, "{path}");
        for origin in OTHERS {
            let other = world.request(method, path).header("origin", origin);
            assert_eq!(allowed(&other.send().await?), everybody, "{path} {origin}");
        }
        assert_eq!(
            allowed(&world.request(method, path).send().await?),
            everybody
        );
    }
    for (origin, expected) in [(SITE, &ours), (OTHERS[1], &everybody), ("null", &everybody)] {
        let asked = world
            .request("OPTIONS", "/v1/orgs/studio/actions")
            .header("origin", origin)
            .header("access-control-request-method", "POST")
            .header(
                "access-control-request-headers",
                "content-type,idempotency-key",
            )
            .send()
            .await?;
        assert_eq!(asked.status(), 200);
        assert_eq!(&allowed(&asked), expected);
        assert_eq!(
            header(&asked, "access-control-max-age").as_deref(),
            Some("7200")
        );
        let headers = header(&asked, "access-control-allow-headers");
        assert_eq!(
            headers.as_deref(),
            Some("authorization,content-type,idempotency-key")
        );
        let methods = header(&asked, "access-control-allow-methods");
        assert_eq!(methods.as_deref(), Some("GET,POST,PATCH,PUT,DELETE"));
    }
    Ok(())
}

#[tokio::test]
async fn an_invitation_from_accounts_signs_the_browser_in() -> anyhow::Result<()> {
    let Some(world) = world().await? else {
        return Ok(());
    };
    let invited = async || -> anyhow::Result<(String, String)> {
        let [owner, invite] = std::array::from_fn(|_| uuid::Uuid::new_v4().to_string());
        let id = format!("inv-{}", &invite[..8]);
        let mut org = Organization::new(id.clone(), "Studio".into(), None, now());
        org.members.insert(owner.clone(), serde_json::from_value(json!({"uuid":owner,"id":"c:owner.example","kind":"carbon","display_name":"Owner","pfp_url":"","org_id":id,"owner":true,"joined_at":now()}))?);
        org.invites.insert(invite.clone(), serde_json::from_value(json!({"id":invite,"target":"new@example.test","handle":"maya","invited_by":owner,"created_at":now(),"expires_at":now()+9999,"status":"pending"}))?);
        insert_org(&world.server.app.db, &org).await?;
        sqlx::query("INSERT INTO invitations VALUES($1,$2,'new@example.test','pending',$3)")
            .bind(&invite)
            .bind(&id)
            .bind(now() + 9999)
            .execute(&world.server.app.db)
            .await?;
        Ok((id, invite))
    };
    let (org, invite) = invited().await?;
    let post = async |origin: Option<&str>,
                      page: Option<&str>,
                      proof: &str|
           -> anyhow::Result<reqwest::Response> {
        let mut request = world.request("POST", "/v1/session/work-invite");
        for (name, value) in [("origin", origin), ("referer", page)] {
            if let Some(value) = value {
                request = request.header(name, value);
            }
        }
        let body = reqwest::Url::parse_with_params(
            "http://a/",
            [("invitation_id", &*invite), ("invitation_proof", proof)],
        )?;
        Ok(request
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.query().unwrap().to_owned())
            .send()
            .await?)
    };
    let there = format!("{ACCOUNTS}/");
    for (origin, page) in [
        (None, None),
        (None, Some(&*there)),
        (Some("null"), None),
        (Some("null"), Some("https://accounts.example.evil.example/")),
        (
            Some("null"),
            Some("https://evil.example/https://accounts.example/"),
        ),
        (Some(SITE), Some(&*there)),
        (Some("https://evil.example"), Some(&*there)),
        (Some("https://accounts.example.evil.example"), None),
    ] {
        let refused = post(origin, page, "proof").await?;
        assert_eq!(refused.status(), 403, "{origin:?} {page:?}");
        assert!(given(&refused).is_empty());
    }
    assert_eq!(post(Some(ACCOUNTS), None, "").await?.status(), 400);

    // As it arrives through the site's address, and straight from Accounts. Both are the same request.
    for (origin, page) in [("null", Some(&*there)), (ACCOUNTS, None)] {
        let done = post(Some(origin), page, "proof").await?;
        assert_eq!(done.status(), 303);
        assert_eq!(done.headers()["location"], format!("{SITE}/?org={org}"));
        let session = given(&done)["so_session"].clone();
        assert_eq!(
            world.page("GET", "/v1/me", &session).send().await?.status(),
            200
        );
    }
    let failed = post(Some(ACCOUNTS), None, "another proof").await?;
    assert_eq!(
        failed.headers()["location"],
        format!("{SITE}/invites/{invite}?accept=failed")
    );

    // A page gets the new sign-in as its session. Whoever keeps their own tokens gets those.
    for page in [true, false] {
        let (_, invite) = invited().await?;
        let mut request = world
            .request("POST", &format!("/v1/invites/{invite}/accept"))
            .header("idempotency-key", "accept")
            .json(&json!({"invitation_proof":format!("proof of {invite}")}));
        if page {
            request = request.header("origin", SITE);
        }
        let done = request.send().await?;
        assert_eq!(done.status(), 200);
        assert_eq!(given(&done).contains_key("so_session"), page);
        let body: Value = done.json().await?;
        assert_eq!(body["accepted"], true);
        assert_eq!(body["switch_account_required"], false);
        assert_eq!(body.get("tokens").is_none(), page);
    }
    Ok(())
}

#[tokio::test]
async fn accounts_is_asked_once_about_a_token_and_every_time() -> anyhow::Result<()> {
    let Some(world) = world().await? else {
        return Ok(());
    };
    let ask = async |token: &str| -> anyhow::Result<(u16, Value)> {
        world.accounts.lock().unwrap().calls.clear();
        let path = "/v1/contacts/connection";
        let answer = world.request("GET", path).bearer_auth(token).send().await?;
        Ok((answer.status().as_u16(), answer.json().await?))
    };
    assert_eq!(ask("access-0").await?.0, 200);
    let calls = world.accounts.lock().unwrap().calls.clone();
    assert_eq!(calls.iter().filter(|call| *call == "actor").count(), 1);
    assert!(!calls.contains(&"introspect".into()));
    // Outages are not blamed on the person.
    world.accounts.lock().unwrap().down = true;
    let (status, answer) = ask("access-0").await?;
    assert_eq!(
        (status, &answer["error"]["code"]),
        (503, &json!("accounts_unavailable"))
    );
    world.accounts.lock().unwrap().down = false;
    // Accounts takes this one for its last 30 seconds of patience. We don't.
    let token = |until: i64| {
        let claims = URL_SAFE_NO_PAD.encode(json!({"exp":until}).to_string());
        format!("access-header.{claims}.signature")
    };
    assert_eq!(ask(&token(now() + 60)).await?.0, 200);
    assert_eq!(ask(&token(now() - 1)).await?.0, 401);
    // Revoked a moment ago: refused at the next request.
    world.accounts.lock().unwrap().ended = true;
    let (status, answer) = ask("access-0").await?;
    assert_eq!(
        (status, &answer["error"]["code"]),
        (401, &json!("invalid_access_token"))
    );
    Ok(())
}

#[tokio::test]
async fn only_a_refusal_of_the_person_ends_a_sign_in() -> anyhow::Result<()> {
    for (status, code, expected) in [
        (401, "invalid_token", 401),
        (401, "token_wrong_audience", 401),
        (401, "account_archived", 401),
        (403, "organization_app_not_allowed", 401),
        // Accounts refuses this server.
        (401, "invalid_app_credentials", 503),
        (403, "organizations_service_required", 503),
        (429, "rate_limited", 503),
    ] {
        let accounts = Router::new().fallback(move || async move { refuse(status, code) });
        let db = PgPool::connect_lazy("postgres://postgres@127.0.0.1:1/unused")?;
        let server = serve(db, accounts).await?;
        let answer = reqwest::Client::new()
            .get(format!("{}/v1/me", server.url))
            .bearer_auth("access-0")
            .send()
            .await?;
        assert_eq!(answer.status(), expected, "{code}");
    }
    Ok(())
}

#[test]
fn the_site_sees_the_hint_only_when_this_backend_is_below_it() {
    let config = |site: &str, backend: &str| Config {
        accounts_url: String::new(),
        accounts_pages: tokio::sync::OnceCell::new(),
        app_secret: String::new(),
        public_url: site.into(),
        backend_url: backend.into(),
        apps_url: String::new(),
        contacts_url: reqwest::Url::parse("http://127.0.0.1").unwrap(),
        ting_url: String::new(),
        ting_app_id: String::new(),
        delivery: String::new(),
        environment: String::new(),
    };
    let site = "https://organizations.example";
    let below = config(site, "https://backend.organizations.example");
    assert_eq!(
        hint_domain(&below).as_deref(),
        Some("organizations.example")
    );
    assert!(site_sees_hint(&below));
    let local = config("http://localhost:8661", "http://localhost:8660");
    assert_eq!(hint_domain(&local), None);
    assert!(site_sees_hint(&local));
    for backend in ["https://api.example", "https://evilorganizations.example"] {
        let apart = config(site, backend);
        assert_eq!(hint_domain(&apart), None);
        assert!(!site_sees_hint(&apart));
    }
}
