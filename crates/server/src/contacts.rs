//! The address book stays in Silicon Contacts. Each call carries a short-lived
//! proof for the selected account after it connects its address book here.
use super::*;
use reqwest::Method;
use silicon_accounts_client::IssueUserVerification;

pub fn routes() -> Router<App> {
    Router::new()
        .route(
            "/v1/contacts/connection",
            get(connection).post(set_connection),
        )
        .route("/v1/contacts", get(list).post(save))
        .route("/v1/contacts/photos/{id}", get(photo))
}

pub fn origin(input: &str) -> anyhow::Result<reqwest::Url> {
    let url = reqwest::Url::parse(input)?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    anyhow::ensure!(
        url.has_host()
            && (url.scheme() == "https" || (local && url.scheme() == "http"))
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none(),
        "Invalid Silicon Contacts origin"
    );
    Ok(url)
}

pub(super) fn unavailable() -> ApiError {
    DomainError::new(
        503,
        "contacts_unavailable",
        "Silicon Contacts is temporarily unavailable.",
        "Retry shortly.",
    )
    .into()
}

pub async fn connected(app: &App, owner: &str) -> ApiResult<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM contacts_connections WHERE account_uuid=$1)",
    )
    .bind(owner)
    .fetch_one(&app.db)
    .await?)
}
fn require_consent(connected: bool) -> ApiResult<()> {
    if !connected {
        return Err(DomainError::new(
            403,
            "contacts_not_connected",
            "Connect Silicon Contacts to use your address book.",
            "Open Contacts in Organizations.",
        )
        .into());
    }
    Ok(())
}

struct Book<'a> {
    app: &'a App,
    proof: silicon_accounts_client::IssuedProof,
}
impl<'a> Book<'a> {
    async fn new(app: &'a App, actor: &Actor, scopes: &[&str]) -> ApiResult<Self> {
        let proof = app
            .app()
            .issue_user_verification(
                &IssueUserVerification {
                    subject_token: actor.token.clone(),
                    receiving_app: "silicon-contacts".into(),
                    scopes: scopes.iter().map(|s| s.to_string()).collect(),
                    access_ttl_seconds: Some(120),
                },
                None,
            )
            .await?;
        Ok(Self { app, proof })
    }
    async fn request(
        &self,
        method: Method,
        segments: &[&str],
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> ApiResult<Vec<u8>> {
        let mut url = self.app.config.contacts_url.clone();
        url.path_segments_mut()
            .map_err(|_| unavailable())?
            .extend(["v1"])
            .extend(segments);
        let mut request = self.app.http.request(method, url).query(query).header(
            "Authorization",
            format!("Proof {}", self.proof.proof_token.expose()),
        );
        if let Some(data) = body {
            request = request.json(data);
        }
        let mut response = request.send().await.map_err(|_| unavailable())?;
        let status = response.status();
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
            if bytes.len() + chunk.len() > 5 * 1024 * 1024 {
                return Err(unavailable());
            }
            bytes.extend_from_slice(&chunk);
        }
        if !status.is_success() {
            let error: Value = serde_json::from_slice(&bytes).unwrap_or_default();
            return Err(match status.as_u16() {
                400 | 404 | 409 | 422 => DomainError::new(
                    status.as_u16(),
                    error["error"]["code"].as_str().unwrap_or("contact_invalid"),
                    error["error"]["message"]
                        .as_str()
                        .unwrap_or("Contacts could not complete this request."),
                    "Check the account and contact details.",
                )
                .into(),
                401 | 403 => DomainError::new(
                    403,
                    "contacts_access_denied",
                    "Contacts refused address-book access.",
                    "Check the account’s access to Silicon Contacts.",
                )
                .into(),
                _ => unavailable(),
            });
        }
        Ok(bytes)
    }
    async fn json(
        &self,
        method: Method,
        path: &[&str],
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> ApiResult<Value> {
        serde_json::from_slice(&self.request(method, path, query, body).await?)
            .map_err(|_| unavailable())
    }
    async fn get(&self, id: &str) -> ApiResult<Option<Value>> {
        match self.json(Method::GET, &["contacts", id], &[], None).await {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.0.code == "contact_not_found" => Ok(None),
            Err(e) => Err(e),
        }
    }
}

pub async fn all(app: &App, a: &Actor) -> ApiResult<Vec<Value>> {
    let book = Book::new(app, a, &["contacts.read"]).await?;
    let mut items = Vec::new();
    loop {
        let page = book
            .json(
                Method::GET,
                &["contacts"],
                &[("limit", "200".into()), ("offset", items.len().to_string())],
                None,
            )
            .await?;
        let batch = page["items"].as_array().ok_or_else(unavailable)?;
        let total = page["total"].as_u64().ok_or_else(unavailable)?;
        if batch.is_empty() && (items.len() as u64) < total {
            return Err(unavailable());
        }
        items.extend(batch.iter().cloned());
        if items.len() as u64 >= total {
            return Ok(items);
        }
    }
}

pub async fn lookup(app: &App, a: &Actor, id: &str) -> ApiResult<(Value, Option<Value>)> {
    let book = Book::new(app, a, &["contacts.read"]).await?;
    let profile = book
        .json(Method::GET, &["lookup"], &[("q", id.into())], None)
        .await?;
    let saved = book.get(field(&profile, "uuid")?).await?;
    Ok((profile, saved))
}
async fn connection(State(app): State<App>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let a = actor(&app, &headers).await?;
    Ok(Json(
        json!({"connected":connected(&app,&a.account.uuid).await?}),
    ))
}
async fn write_lock(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, owner: &str) -> ApiResult<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,6192))")
        .bind(owner)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
async fn set_connection(
    State(app): State<App>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let a = actor(&app, &headers).await?;
    let enabled = body["enabled"]
        .as_bool()
        .ok_or_else(|| DomainError::invalid("Specify enabled as true or false."))?;
    let owner = &a.account.uuid;
    let op = operation(&app, owner, &key(&headers)?, "contacts/connection", &body).await?;
    let mut tx = app.begin_long().await?;
    write_lock(&mut tx, owner).await?;
    if api::lock_operation(&mut tx, &op.id).await?.is_some() {
        let current: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM contacts_connections WHERE account_uuid=$1)",
        )
        .bind(owner)
        .fetch_one(&mut **tx)
        .await?;
        return Ok(Json(json!({"connected":current})));
    }
    if enabled {
        let book = Book::new(&app, &a, &["contacts.read"]).await?;
        book.json(Method::GET, &["me"], &[], None).await?;
        sqlx::query("INSERT INTO contacts_connections VALUES($1) ON CONFLICT DO NOTHING")
            .bind(owner)
            .execute(&mut **tx)
            .await?;
    } else {
        sqlx::query("DELETE FROM contacts_connections WHERE account_uuid=$1")
            .bind(owner)
            .execute(&mut **tx)
            .await?;
    }
    let receipt = json!({"connected":enabled});
    finish(&app, &mut tx, &op.id, &receipt).await?;
    tx.commit().await?;
    Ok(Json(receipt))
}
async fn list(
    State(app): State<App>,
    headers: HeaderMap,
    Query(q): Query<people::PeopleQuery>,
) -> ApiResult<Json<Value>> {
    let a = actor(&app, &headers).await?;
    if !connected(&app, &a.account.uuid).await? {
        return Ok(Json(
            json!({"connected":false,"items":[],"total":0,"next_offset":null}),
        ));
    }
    let mut people = all(&app, &a)
        .await?
        .iter()
        .map(people::Person::from_contact)
        .collect::<ApiResult<Vec<_>>>()?;
    let mut page = people::page(&mut people, &q)?;
    page["connected"] = true.into();
    Ok(Json(page))
}
async fn save(
    State(app): State<App>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let a = actor(&app, &headers).await?;
    let owner = &a.account.uuid;
    let id = people::identifier(field(&body, "id")?)?;
    let name = field(&body, "name")?.trim();
    let trust = body["trust"]
        .as_u64()
        .filter(|n| (1..=255).contains(n))
        .ok_or_else(|| DomainError::invalid("Trust must be an integer from 1 to 255."))?;
    if name.is_empty() || name.len() > 200 {
        return Err(DomainError::invalid("A contact name must contain 1–200 bytes.").into());
    }
    require_consent(connected(&app, owner).await?)?;
    let op = operation(&app, owner, &key(&headers)?, "contacts", &body).await?;
    if let Some(saved) = op.response {
        return Ok(Json(saved));
    }
    let book = Book::new(&app, &a, &["contacts.read", "contacts.write"]).await?;
    // Freeze the resolved UUID across uncertain upstream responses and id changes.
    let peer = if let Some(saved) = prepared_load(&app, &op.id, "contact-peer").await? {
        saved
    } else {
        let profile = book
            .json(Method::GET, &["lookup"], &[("q", id.to_owned())], None)
            .await?;
        prepared(
            &app,
            &op.id,
            "contact-peer",
            &json!({"uuid":field(&profile,"uuid")?}),
        )
        .await?
    };
    let uuid = field(&peer, "uuid")?;
    if owner == uuid {
        return Err(DomainError::invalid("Choose another Carbon or Silicon.").into());
    }
    let mut tx = app.begin_long().await?;
    write_lock(&mut tx, owner).await?;
    let consent = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM contacts_connections WHERE account_uuid=$1)",
    )
    .bind(owner)
    .fetch_one(&mut **tx)
    .await?;
    require_consent(consent)?;
    if let Some(saved) = api::lock_operation(&mut tx, &op.id).await? {
        return Ok(Json(app.unseal(&saved)?));
    }
    let previous = book.get(uuid).await?.unwrap_or_default();
    let mut input = json!({"id":uuid,"name":name,"trust":trust});
    for field in [
        "note",
        "phone",
        "email",
        "birthday_month",
        "birthday_day",
        "birthday_year",
        "photo_id",
    ] {
        if let Some(value) = previous.get(field) {
            input[field] = value.clone();
        }
    }
    let saved = book
        .json(Method::POST, &["contacts"], &[], Some(&input))
        .await?;
    let response = serde_json::to_value(people::Person::from_contact(&saved)?).map_err(internal)?;
    finish(&app, &mut tx, &op.id, &response).await?;
    tx.commit().await?;
    Ok(Json(response))
}
async fn photo(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<uuid::Uuid>,
) -> ApiResult<Response> {
    let a = actor(&app, &headers).await?;
    require_consent(connected(&app, &a.account.uuid).await?)?;
    let book = Book::new(&app, &a, &["contacts.read"]).await?;
    let png = book
        .request(Method::GET, &["photos", &id.to_string()], &[], None)
        .await?;
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(unavailable());
    }
    Ok((
        [
            ("Content-Type", "image/png"),
            ("Cache-Control", "private, no-store"),
            ("X-Content-Type-Options", "nosniff"),
        ],
        png,
    )
        .into_response())
}
