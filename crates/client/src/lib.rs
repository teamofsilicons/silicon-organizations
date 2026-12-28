//! Stateless Silicon Organizations client. The caller owns token storage and refresh decisions.
//! All public organization actions are available here; internal service bridges are deliberately absent.
use reqwest::{Client as Http, Method};
use serde_json::{Value, json};
mod integrations;
mod live;
pub use integrations::AppIntegration;
pub use live::{LiveEvent, LiveSession};
pub use silicon_organizations_core::endpoints;
pub use silicon_organizations_core::{
    APP_ID, Access, Account, Capabilities, DomainError, Invite, Member, Mode, Organization,
    OwnerOffer, Team, TeamPermissions, Vote,
};
/// The hosted Organizations backend.
pub const DEFAULT_URL: &str = endpoints::ORGANIZATIONS_BACKEND.default;
/// Maximum original logo size accepted by the public upload API (2 MiB).
pub const MAX_LOGO_BYTES: usize = 2 * 1024 * 1024;
/// Product and API documentation distributed inside the Rust package.
pub mod docs {
    pub const INDEX: &str = include_str!("../docs/index.md");
    pub const GUIDE: &str = include_str!("../docs/guide.md");
    pub const MODEL: &str = include_str!("../docs/model.md");
    pub const API: &str = include_str!("../docs/api.md");
    pub const INTEGRATIONS: &str = include_str!("../docs/app-integrations.md");
    pub const TOPICS: &[&str] = &["index", "guide", "model", "api", "integrations"];
    pub fn get(topic: &str) -> Option<&'static str> {
        match topic {
            "index" => Some(INDEX),
            "guide" => Some(GUIDE),
            "model" => Some(MODEL),
            "api" => Some(API),
            "integrations" => Some(INTEGRATIONS),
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
        let mut base = url::Url::parse(&endpoints::address(base).map_err(Error::Api)?)?;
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
        response(r.send().await?).await
    }
    /// Where people sign in to a company's own Accounts, as its backend describes it.
    pub async fn accounts_pages(accounts_backend: &str) -> Result<String> {
        let accounts = Self::new(accounts_backend)?;
        let url = accounts.base.join(".well-known/openid-configuration")?;
        let found = response(accounts.http.get(url).send().await?).await?;
        let page = url::Url::parse(found["authorization_endpoint"].as_str().unwrap_or(""))?;
        endpoints::address(&page.origin().ascii_serialization()).map_err(Error::Api)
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
    /// Upload a PNG, JPEG or WebP as a draft using the public raw-body API.
    /// Pass the returned `id` as `logo_id` when creating or updating an organization.
    /// Reuse this key and the same bytes to recover a lost upload response; keep a
    /// separate stable key for the parent organization operation. The server fully
    /// decodes, validates and sanitizes the image, and unattached drafts expire in 24h.
    pub async fn upload_logo(&self, bytes: &[u8], key: &str) -> Result<Value> {
        let content_type = logo_content_type(bytes)?;
        let mut request = self
            .http
            .post(self.base.join("v1/logos")?)
            .header("Content-Type", content_type)
            .header("Idempotency-Key", key)
            .body(bytes.to_vec());
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        response(request.send().await?).await
    }
    pub async fn organization(&self, org: &str) -> Result<Value> {
        let org = silicon_organizations_core::handle(org).map_err(Error::Api)?;
        self.request(Method::GET, &format!("/v1/orgs/{org}"), None, None)
            .await
    }
    /// Open a server-owned Ting receiver for this account's organization view.
    /// Each ready/reconnect requires a fresh authorized read; events are hints,
    /// not an audit stream or a replacement for durable account notifications.
    pub async fn listen(&self, org: &str) -> Result<LiveSession> {
        let org = silicon_organizations_core::handle(org).map_err(Error::Api)?;
        let mut request = self
            .http
            .get(self.base.join(&format!("v1/orgs/{org}/events"))?)
            .header("Accept", "text/event-stream")
            .timeout(std::time::Duration::from_secs(325));
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        let response = request.send().await?;
        if !response.status().is_success() {
            return match crate::response(response).await {
                Err(e) => Err(e),
                Ok(_) => unreachable!(),
            };
        }
        if !response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/event-stream"))
        {
            return Err(Error::Api(DomainError::invalid(
                "Expected a live event stream.",
            )));
        }
        Ok(LiveSession::new(response))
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
async fn response(response: reqwest::Response) -> Result<Value> {
    let status = response.status();
    let value: Value = response.json().await?;
    if !status.is_success() {
        let error = value.get("error").unwrap_or(&value);
        return Err(Error::Api(DomainError {
            status: status.as_u16(),
            code: error["code"].as_str().unwrap_or("request_failed").into(),
            message: error["message"]
                .as_str()
                .unwrap_or("Organizations refused this request.")
                .into(),
            hint: error["hint"]
                .as_str()
                .unwrap_or("Check your sign-in and current permissions.")
                .into(),
        }));
    }
    Ok(value)
}
fn logo_content_type(bytes: &[u8]) -> Result<&'static str> {
    if bytes.len() > MAX_LOGO_BYTES {
        return Err(Error::Api(DomainError::invalid(
            "The logo must be 2 MB or smaller.",
        )));
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Ok("image/jpeg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Ok("image/webp")
    } else {
        Err(Error::Api(DomainError::invalid(
            "Choose a PNG, JPEG or WebP logo file. The file's contents must match its image type.",
        )))
    }
}
fn segment(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

#[cfg(test)]
mod logo_tests {
    use super::{MAX_LOGO_BYTES, logo_content_type};

    #[test]
    fn logo_upload_uses_content_and_bounds_bytes_before_network() {
        assert_eq!(
            logo_content_type(b"\x89PNG\r\n\x1a\n").unwrap(),
            "image/png"
        );
        assert_eq!(logo_content_type(b"\xff\xd8\xff").unwrap(), "image/jpeg");
        assert_eq!(logo_content_type(b"RIFF1234WEBP").unwrap(), "image/webp");
        for invalid in [
            b"".as_slice(),
            b"<svg/>",
            b"GIF89a",
            b"RIFF",
            b"private-token",
        ] {
            let error = logo_content_type(invalid).unwrap_err().to_string();
            assert!(error.contains("PNG, JPEG or WebP"));
            assert!(!error.contains("private-token"));
        }
        let mut oversized = vec![0; MAX_LOGO_BYTES + 1];
        oversized[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        assert!(
            logo_content_type(&oversized)
                .unwrap_err()
                .to_string()
                .contains("2 MB")
        );
    }
}
