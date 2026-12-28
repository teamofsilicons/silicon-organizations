//! Links that are saved inside an organization, and how they are shown.
//!
//! Saved data keeps the links it has. The addresses of today appear only when an organization is
//! opened, so an older server can run beside this one: it knows its own logos by the old link, and
//! deletes an upload whose link it does not know.
use super::*;

/// The id of an uploaded logo, from a link in the saved (old) form or in today's form.
pub fn logo_id<'a>(app: &App, url: &'a str) -> Option<&'a str> {
    url.strip_prefix(&saved_logo(app, ""))
        .or_else(|| url.strip_prefix(&logo(app, "")))
}
/// Where an uploaded logo is loaded from.
pub fn logo(app: &App, id: &str) -> String {
    format!("{}/v1/logos/{id}", app.config.backend_url)
}
/// How the database keeps that link, from when pages and backend shared one address.
pub fn saved_logo(app: &App, id: &str) -> String {
    format!("{}/api/orgs/logos/{id}", app.config.public_url)
}
/// Accounts' photos moved from its pages to its backend.
fn photo(app: &App, url: &str) -> Option<String> {
    let pages = app.config.accounts_pages.get()?;
    let id = url.strip_prefix(pages)?.strip_prefix("/v1/photos/")?;
    Some(format!("{}/v1/photos/{id}", app.config.accounts_url))
}
/// Every saved organization is read through this.
pub fn open(app: &App, saved: Value) -> ApiResult<Organization> {
    let mut org: Organization = serde_json::from_value(saved).map_err(internal)?;
    if let Some(id) = org.logo_url.as_deref().and_then(|url| logo_id(app, url)) {
        org.logo_url = Some(logo(app, id));
    }
    for member in org.members.values_mut() {
        if let Some(shown) = photo(app, &member.account.pfp_url) {
            member.account.pfp_url = shown;
        }
    }
    Ok(org)
}
/// Every organization is saved through this. `members` are the saved ones it replaces: a photo that
/// did not change keeps the link it was saved with.
pub fn close(app: &App, org: &Organization, members: Option<&Value>) -> ApiResult<Value> {
    let mut state = serde_json::to_value(org).map_err(internal)?;
    if let Some(id) = org.logo_url.as_deref().and_then(|url| logo_id(app, url)) {
        state["logo_url"] = saved_logo(app, id).into();
    }
    for (uuid, member) in &org.members {
        let saved = members.and_then(|all| all[uuid]["pfp_url"].as_str());
        if let Some(saved) = saved
            && photo(app, saved).as_ref() == Some(&member.account.pfp_url)
        {
            state["members"][uuid]["pfp_url"] = saved.into();
        }
    }
    Ok(state)
}
