//! Organization reads and management through another app's Accounts session.
use super::*;

/// An app-scoped view of the Organizations API. The parent client's bearer
/// token must have been issued by Accounts for this exact app and account.
/// The caller continues to own that app's token storage and refresh flow.
pub struct AppIntegration<'a> {
    client: &'a OrganizationsClient,
    root: String,
}

impl OrganizationsClient {
    /// Use an existing app session without obtaining an Organizations session.
    /// Call `with_token` with the app's current access token before this method.
    pub fn integration(&self, app_id: &str) -> Result<AppIntegration<'_>> {
        let app_id = silicon_organizations_core::integration_app_id(app_id).map_err(Error::Api)?;
        Ok(AppIntegration {
            client: self,
            root: format!("/v1/integrations/{app_id}"),
        })
    }
}

impl AppIntegration<'_> {
    /// Direct organization memberships, capabilities, groups and sharing
    /// targets for the signed-in account. Linked accounts confer no authority.
    pub async fn me(&self) -> Result<Value> {
        self.client
            .request(Method::GET, &format!("{}/me", self.root), None, None)
            .await
    }

    /// The current role-filtered organization, including visible members/teams.
    pub async fn organization(&self, org: &str) -> Result<Value> {
        let org = silicon_organizations_core::handle(org).map_err(Error::Api)?;
        self.client
            .request(
                Method::GET,
                &format!("{}/orgs/{org}", self.root),
                None,
                None,
            )
            .await
    }

    /// Run a supported organization action with current membership, role and
    /// app-policy checks. Use a stable idempotency key for retries. Credential
    /// issuance and ownership governance require the Organizations app.
    pub async fn action(&self, org: &str, input: &Value, key: &str) -> Result<Value> {
        let org = silicon_organizations_core::handle(org).map_err(Error::Api)?;
        self.client
            .request(
                Method::POST,
                &format!("{}/orgs/{org}/actions", self.root),
                Some(input),
                Some(key),
            )
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_paths_cannot_escape_the_integration() {
        let client = OrganizationsClient::new("http://127.0.0.1").unwrap();
        for app_id in ["briefcase", "write", "calc", "dm", "my_app", "2fa-tool"] {
            assert!(client.integration(app_id).is_ok());
        }
        for app_id in [
            "",
            "../orgs",
            "a/b",
            "a?x=y",
            "a#fragment",
            "%2f",
            "Write",
            " write",
            "write ",
        ] {
            assert!(client.integration(app_id).is_err(), "{app_id}");
        }
        assert!(client.integration(&"x".repeat(81)).is_err());
    }
}
