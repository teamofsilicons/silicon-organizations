//! Every address the Organizations server, client and CLI use.
//!
//! People open pages on `<app>.teamofsilicons.com`. Programs call backends on
//! `backend.<app>.teamofsilicons.com`. `web/lib/server/endpoints.ts` is the site's list.
use crate::{DomainError, Result};

pub struct Endpoint {
    pub default: &'static str,
    pub env: &'static str,
}

pub const ORGANIZATIONS: Endpoint = Endpoint {
    default: "https://organizations.teamofsilicons.com",
    env: "SILICON_ORGANIZATIONS_URL",
};
pub const ORGANIZATIONS_BACKEND: Endpoint = Endpoint {
    default: "https://backend.organizations.teamofsilicons.com",
    env: "SILICON_ORGANIZATIONS_BACKEND_URL",
};
/// Accounts' pages. Without a setting, a company's own Accounts backend says where they are.
pub const ACCOUNTS: Endpoint = Endpoint {
    default: "https://accounts.teamofsilicons.com",
    env: "SILICON_ACCOUNTS_URL",
};
pub const ACCOUNTS_BACKEND: Endpoint = Endpoint {
    default: "https://backend.accounts.teamofsilicons.com",
    env: "SILICON_ACCOUNTS_BACKEND_URL",
};
pub const APPS_BACKEND: Endpoint = Endpoint {
    default: "https://backend.apps.teamofsilicons.com",
    env: "SILICON_APPS_BACKEND_URL",
};
pub const CONTACTS_BACKEND: Endpoint = Endpoint {
    default: "https://backend.contacts.teamofsilicons.com",
    env: "SILICON_CONTACTS_BACKEND_URL",
};
pub const TING_BACKEND: Endpoint = Endpoint {
    default: "https://backend.ting.teamofsilicons.com",
    env: "SILICON_TING_BACKEND_URL",
};

impl Endpoint {
    /// The first of these that is set: command-line flag, environment, saved setting, default.
    pub fn resolve(&self, flag: Option<&str>, saved: Option<&str>) -> Result<String> {
        let environment = std::env::var(self.env)
            .ok()
            .filter(|value| !value.trim().is_empty());
        self.choose(flag, environment.as_deref(), saved)
    }
    fn choose(
        &self,
        flag: Option<&str>,
        environment: Option<&str>,
        saved: Option<&str>,
    ) -> Result<String> {
        address(flag.or(environment).or(saved).unwrap_or(self.default))
    }
}

/// Whether an address belongs to one of our live services, by its backend or its page. Before the
/// backends had their own names they answered on the page's, and some still do.
pub fn is_live(value: &str) -> bool {
    let host = |value: &str| {
        let url = url::Url::parse(value.trim()).ok()?;
        let host = url.host_str()?.trim_end_matches('.').to_owned();
        Some(host.strip_prefix("backend.").unwrap_or(&host).to_owned())
    };
    let asked = host(value);
    asked.is_some()
        && [
            &ORGANIZATIONS_BACKEND,
            &ACCOUNTS_BACKEND,
            &APPS_BACKEND,
            &CONTACTS_BACKEND,
            &TING_BACKEND,
        ]
        .iter()
        .any(|service| host(service.default) == asked)
}

/// Checks a service address and drops its trailing slash. Sign-ins and app secrets travel to these
/// addresses, so plain HTTP is accepted only on this machine.
pub fn address(value: &str) -> Result<String> {
    let value = value.trim();
    let valid = url::Url::parse(value).is_ok_and(|url| {
        let local = match url.host() {
            Some(url::Host::Domain(host)) => host == "localhost" || host.ends_with(".localhost"),
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            None => return false,
        };
        (url.scheme() == "https" || (local && url.scheme() == "http"))
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
    });
    if !valid {
        return Err(DomainError::invalid(
            "A service address must use HTTPS (HTTP only on localhost) and hold no sign-in details, query or fragment.",
        ));
    }
    Ok(value.trim_end_matches('/').into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flag_beats_the_environment_then_the_saved_setting_then_the_default() {
        let (flag, environment, saved) = (
            Some("https://flag.example"),
            Some("https://environment.example"),
            Some("https://saved.example/"),
        );
        let choose = |f, e, s| ACCOUNTS_BACKEND.choose(f, e, s).unwrap();
        assert_eq!(choose(flag, environment, saved), "https://flag.example");
        assert_eq!(
            choose(None, environment, saved),
            "https://environment.example"
        );
        assert_eq!(choose(None, None, saved), "https://saved.example");
        assert_eq!(choose(None, None, None), ACCOUNTS_BACKEND.default);
    }

    #[test]
    fn secrets_only_travel_over_https_or_inside_this_machine() {
        for value in [
            "https://backend.example",
            "http://localhost:8660",
            "http://127.0.0.1:8660",
            "http://[::1]:8660",
        ] {
            assert_eq!(address(&format!(" {value}/ ")).unwrap(), value);
        }
        for value in [
            "",
            "backend.example",
            "http://backend.example",
            "http://localhost.example",
            "ftp://localhost",
            "https://user:pass@backend.example",
            "https://backend.example?a=b",
            "https://backend.example#a",
        ] {
            assert!(address(value).is_err(), "{value}");
        }
    }

    #[test]
    fn live_services_are_known_by_either_name() {
        for live in [
            TING_BACKEND.default,
            ACCOUNTS.default,
            "https://ting.teamofsilicons.com/",
            " https://BACKEND.Contacts.teamofsilicons.com.:443/v1 ",
        ] {
            assert!(is_live(live), "{live}");
        }
        for other in [
            "",
            "http://ting.localhost:8080",
            "https://backend.ting.practice.example",
            "https://ting.teamofsilicons.com.example",
        ] {
            assert!(!is_live(other), "{other}");
        }
    }

    #[test]
    fn backends_and_pages_are_told_apart_by_name() {
        for backend in [
            &ORGANIZATIONS_BACKEND,
            &ACCOUNTS_BACKEND,
            &APPS_BACKEND,
            &CONTACTS_BACKEND,
            &TING_BACKEND,
        ] {
            assert!(backend.default.starts_with("https://backend."));
            assert!(backend.env.ends_with("_BACKEND_URL"));
        }
        for page in [&ORGANIZATIONS, &ACCOUNTS] {
            assert!(!page.default.contains("backend."));
        }
    }
}
