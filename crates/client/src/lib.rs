//! Stateless Silicon Organizations client. The caller owns token storage and refresh decisions.
//! All public organization actions are available here; internal service bridges are deliberately absent.
use reqwest::{Client as Http, Method};
use serde_json::{Value, json};
pub use silicon_organizations_core::{
    APP_ID, Access, Account, Capabilities, DomainError, Invite, Member, Mode, Organization,
    OwnerOffer, Team, TeamPermissions, Vote,
};
pub const DEFAULT_URL: &str = "https://organizations.teamofsilicons.com";
/// Product and API documentation distributed inside the Rust package.
pub mod docs {
    pub const INDEX: &str = include_str!("../docs/index.md");
    pub const GUIDE: &str = include_str!("../docs/guide.md");
    pub const MODEL: &str = include_str!("../docs/model.md");
    pub const API: &str = include_str!("../docs/api.md");
    pub const TOPICS: &[&str] = &["index", "guide", "model", "api"];
    pub fn get(topic: &str) -> Option<&'static str> {
        match topic {
            "index" => Some(INDEX),
            "guide" => Some(GUIDE),
            "model" => Some(MODEL),
            "api" => Some(API),
            _ => None,
        }
    }
}
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Api(DomainError),
    #[error(
        "The Organizations connection failed: {0}. Retry the same action with the same idempotency key."
    )]
    Network(#[from] reqwest::Error),
    #[error("The Organizations URL is invalid: {0}")]
    Url(#[from] url::ParseError),
}
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Clone)]
pub struct OrganizationsClient {
    http: Http,
    base: url::Url,
    token: Option<String>,
}
impl OrganizationsClient {
    pub fn new(base: &str) -> Result<Self> {
        let mut base = url::Url::parse(base)?;
        if !matches!(base.scheme(), "https" | "http") || base.host_str().is_none() {
            return Err(Error::Api(DomainError::invalid(
                "The service URL must be an HTTP or HTTPS origin.",
            )));
        }
        base.set_path(&format!("{}/", base.path().trim_end_matches('/')));
        Ok(Self {
            http: Http::builder()
                .timeout(std::time::Duration::from_secs(60))
                .build()?,
            base,
            token: None,
        })
    }
    pub fn with_token(&self, token: &str) -> Self {
        let mut c = self.clone();
        c.token = Some(token.into());
        c
    }
    /// Perform a public API request. `path` is an Organizations API path, never a service bridge.
    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
        key: Option<&str>,
    ) -> Result<Value> {
        if !path.starts_with("/v1/") || path.contains("internal") || path.starts_with("//") {
            return Err(Error::Api(DomainError::invalid(
                "Only public /v1/ Organizations paths can be requested.",
            )));
        }
        let url = self.base.join(path.trim_start_matches('/'))?;
        let mut r = self.http.request(method, url);
        if let Some(token) = &self.token {
            r = r.bearer_auth(token);
        }
        if let Some(body) = body {
            r = r.json(body);
        }
        if let Some(key) = key {
            r = r.header("Idempotency-Key", key);
        }
        let r = r.send().await?;
        let status = r.status();
        let value: Value = r.json().await?;
        if !status.is_success() {
            let e = value.get("error").unwrap_or(&value);
            let error = DomainError {
                status: status.as_u16(),
                code: e["code"].as_str().unwrap_or("request_failed").into(),
                message: e["message"]
                    .as_str()
                    .unwrap_or("Organizations refused this request.")
                    .into(),
                hint: e["hint"]
                    .as_str()
                    .unwrap_or("Check your sign-in and current permissions.")
                    .into(),
            };
            return Err(Error::Api(error));
        }
        Ok(value)
    }
    pub async fn meta(&self) -> Result<Value> {
        self.request(Method::GET, "/v1/meta", None, None).await
    }
    pub async fn me(&self) -> Result<Value> {
        self.request(Method::GET, "/v1/me", None, None).await
    }
    pub async fn login_slt(&self, slt: &str, key: &str) -> Result<Value> {
        self.request(
            Method::POST,
            "/v1/auth/slt",
            Some(&json!({"slt":slt})),
            Some(key),
        )
        .await
    }
    pub async fn exchange_code(
        &self,
        code: &str,
        redirect_uri: &str,
        verifier: &str,
        key: &str,
    ) -> Result<Value> {
        self.request(
            Method::POST,
            "/v1/auth/code",
            Some(&json!({"code":code,"redirect_uri":redirect_uri,"code_verifier":verifier})),
            Some(key),
        )
        .await
    }
    pub async fn refresh(&self, token: &str, key: &str) -> Result<Value> {
        self.request(
            Method::POST,
            "/v1/auth/refresh",
            Some(&json!({"refresh_token":token})),
            Some(key),
        )
        .await
    }
    pub async fn logout(&self, key: &str) -> Result<Value> {
        self.request(Method::POST, "/v1/auth/logout", Some(&json!({})), Some(key))
            .await
    }
    pub async fn organizations(&self) -> Result<Value> {
        self.request(Method::GET, "/v1/orgs", None, None).await
    }
    pub async fn available(&self, org: &str) -> Result<Value> {
        let org = silicon_organizations_core::handle(org).map_err(Error::Api)?;
        self.request(
            Method::GET,
            &format!("/v1/orgs/availability/{org}"),
            None,
            None,
        )
        .await
    }
    pub async fn create(&self, input: &Value, key: &str) -> Result<Value> {
        self.request(Method::POST, "/v1/orgs", Some(input), Some(key))
            .await
    }
    pub async fn organization(&self, org: &str) -> Result<Value> {
        let org = silicon_organizations_core::handle(org).map_err(Error::Api)?;
        self.request(Method::GET, &format!("/v1/orgs/{org}"), None, None)
            .await
    }
    /// Complete public action interface: members, invitations, Silicons, teams, policies and governance.
    pub async fn action(&self, org: &str, input: &Value, key: &str) -> Result<Value> {
        let org = silicon_organizations_core::handle(org).map_err(Error::Api)?;
        self.request(
            Method::POST,
            &format!("/v1/orgs/{org}/actions"),
            Some(input),
            Some(key),
        )
        .await
    }
    pub async fn invitation(&self, id: &str) -> Result<Value> {
        self.request(
            Method::GET,
            &format!("/v1/invites/{}", segment(id)),
            None,
            None,
        )
        .await
    }
    pub async fn answer_invitation(
        &self,
        id: &str,
        accept: bool,
        proof: Option<&str>,
        key: &str,
    ) -> Result<Value> {
        self.request(
            Method::POST,
            &format!(
                "/v1/invites/{}/{}",
                segment(id),
                if accept { "accept" } else { "decline" }
            ),
            Some(&json!({"invitation_proof":proof})),
            Some(key),
        )
        .await
    }
    pub async fn logs(&self, org: &str, filters: &[(String, String)]) -> Result<Value> {
        let org = silicon_organizations_core::handle(org).map_err(Error::Api)?;
        let q: url::form_urlencoded::Serializer<'_, String> =
            url::form_urlencoded::Serializer::new(String::new());
        let mut q = q;
        for (k, v) in filters {
            q.append_pair(k, v);
        }
        self.request(
            Method::GET,
            &format!("/v1/orgs/{org}/logs?{}", q.finish()),
            None,
            None,
        )
        .await
    }
    /// Read every authorized matching log page, including pages containing only hidden events.
    pub async fn logs_all(&self, org: &str, filters: &[(String, String)]) -> Result<Value> {
        let mut rows = Vec::new();
        let mut cursor = 0;
        loop {
            let mut query: Vec<_> = filters
                .iter()
                .filter(|(k, _)| k != "after" && k != "limit" && k != "format")
                .cloned()
                .collect();
            query.push(("after".into(), cursor.to_string()));
            query.push(("limit".into(), "10000".into()));
            let page = self.logs(org, &query).await?;
            rows.extend(page["events"].as_array().cloned().unwrap_or_default());
            let next = page["next_cursor"].as_i64().unwrap_or(cursor);
            if page["has_more"] != true || next <= cursor {
                break;
            }
            cursor = next;
        }
        Ok(json!({"events":rows}))
    }
    pub async fn apps(&self, q: &str) -> Result<Value> {
        let mut s = url::form_urlencoded::Serializer::new(String::new());
        s.append_pair("q", q);
        self.request(Method::GET, &format!("/v1/apps?{}", s.finish()), None, None)
            .await
    }
    pub async fn report(&self, message: &str, pr: Option<&str>, key: &str) -> Result<Value> {
        self.request(
            Method::POST,
            "/v1/reports",
            Some(&json!({"message":message,"pr":pr})),
            Some(key),
        )
        .await
    }
}
fn segment(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}
