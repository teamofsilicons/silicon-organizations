use super::*;
use futures_util::{StreamExt, TryStreamExt, stream};
use serde::{Deserialize, Serialize};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/v1/people", get(suggestions))
        .route("/v1/people/resolve", get(resolve))
}

pub fn check_selection(body: &Value, uuid: &str) -> ApiResult<()> {
    if let Some(selected) = body.get("target_uuid") {
        if selected.as_str() != Some(uuid) {
            return Err(DomainError::conflict(
                "This ID now identifies a different account. Select the recipient again.",
            )
            .into());
        }
    }
    Ok(())
}

pub async fn record(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    key: &str,
    invite: Option<&str>,
    sender: &str,
    recipient: Option<&str>,
) -> ApiResult<()> {
    sqlx::query("INSERT INTO people_invitations(event_key,invitation_id,sender,recipient,sent_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING")
        .bind(key).bind(invite).bind(sender).bind(recipient).bind(now()).execute(&mut **tx).await?;
    Ok(())
}
pub async fn record_events(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: &Organization,
    out: &Outcome,
    op: &str,
) -> ApiResult<()> {
    for (i, e) in out.events.iter().enumerate() {
        let (id, peer) = match e.kind.as_str() {
            "invite.sent" | "invite.resent" => {
                let id = field(&e.data, "invite")?;
                (
                    Some(id),
                    org.invites.get(id).and_then(|v| v.target_uuid.as_deref()),
                )
            }
            "owner.offered" => (None, e.member.as_deref()),
            _ => continue,
        };
        record(tx, &format!("{op}:event:{i}"), id, &e.actor, peer).await?;
    }
    Ok(())
}

#[derive(Clone, Serialize)]
pub struct Person {
    pub uuid: String,
    id: String,
    kind: String,
    display_name: String,
    account_name: String,
    pfp_url: Option<String>,
    account_pfp_url: Option<String>,
    trust: Option<u8>,
    blocked: bool,
    sent: i64,
    received: i64,
    last_invited_at: Option<i64>,
}
fn picture(value: &Value) -> Option<String> {
    let s = value.as_str()?;
    let url = reqwest::Url::parse(s).ok()?;
    (url.scheme() == "https"
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| s.to_owned())
}
impl Person {
    fn profile(v: &Value) -> ApiResult<Self> {
        let id = v["id"].as_str().unwrap_or_default().to_owned();
        let name = v["display_name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(&id)
            .to_owned();
        let photo = picture(&v["pfp_url"]);
        Ok(Self {
            uuid: field(v, "uuid")?.into(),
            id,
            kind: field(v, "kind")?.into(),
            display_name: name.clone(),
            account_name: name,
            pfp_url: photo.clone(),
            account_pfp_url: photo,
            trust: None,
            blocked: false,
            sent: 0,
            received: 0,
            last_invited_at: None,
        })
    }
    fn overlay(&mut self, row: &Value) {
        if let Some(name) = row["name"].as_str().filter(|s| !s.is_empty()) {
            self.display_name = name.into();
        }
        self.trust = row["trust"].as_u64().and_then(|v| u8::try_from(v).ok());
        self.blocked = row["blocked"].as_bool().unwrap_or(false);
        if let Some(photo) = row["photo_id"]
            .as_str()
            .and_then(|x| uuid::Uuid::parse_str(x).ok())
        {
            self.pfp_url = Some(format!("/v1/contacts/photos/{photo}"));
        }
    }
    pub fn from_contact(row: &Value) -> ApiResult<Self> {
        let mut p = Self::profile(&row["account"])?;
        if row["uuid"].as_str() != Some(&p.uuid) {
            return Err(contacts::unavailable());
        }
        p.overlay(row);
        Ok(p)
    }
    fn weight(&self) -> i64 {
        self.sent.saturating_mul(2).saturating_add(self.received)
    }
}

pub fn identifier(input: &str) -> ApiResult<&str> {
    let id = input.trim();
    let legacy = (3..=12).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric());
    let public = id.split_once(':').is_some_and(|(kind, name)| {
        (kind.eq_ignore_ascii_case("c") || kind.eq_ignore_ascii_case("si"))
            && !name.is_empty()
            && name.len() <= 80
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    });
    if public || legacy || uuid::Uuid::parse_str(id).is_ok() {
        return Ok(id);
    }
    Err(DomainError::invalid("Enter a Carbon or Silicon ID or account UUID.").into())
}

async fn directory_person(app: &App, id: &str) -> ApiResult<Person> {
    let mut p = app.app().resolve(id).await?;
    if p.id.is_empty() || p.status == "deleted" {
        return Err(DomainError::missing("This account is unavailable.").into());
    }
    if p.display_name.is_empty() && p.pfp_url.is_empty() {
        match app.app().user(&p.uuid).await {
            Ok(m)
                if m.uuid == p.uuid
                    && m.status == "active"
                    && m.granted_scopes.iter().any(|s| s == "profile") =>
            {
                p.display_name = m.display_name;
                p.pfp_url = m.pfp_url.unwrap_or_default();
            }
            Ok(_) => {}
            Err(e) if e.status() == Some(404) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Person::profile(&serde_json::to_value(p).map_err(internal)?)
}

#[derive(Deserialize)]
struct Lookup {
    id: String,
}
async fn resolve(
    State(app): State<App>,
    headers: HeaderMap,
    Query(q): Query<Lookup>,
) -> ApiResult<Json<Person>> {
    let a = actor(&app, &headers).await?;
    let connected = contacts::connected(&app, &a.account.uuid).await?;
    if q.id.contains('@') {
        if q.id.len() > 320 {
            return Err(DomainError::invalid("Email is too long.").into());
        }
        if connected {
            let rows = contacts::all(&app, &a).await?;
            let mut matches = rows.iter().filter(|v| {
                v["email"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(q.id.trim()))
            });
            if let Some(row) = matches.next()
                && matches.next().is_none()
            {
                return Ok(Json(Person::from_contact(row)?));
            }
        }
        return Err(DomainError::missing("No saved contact matches this email.").into());
    }
    let id = identifier(&q.id)?;
    if connected {
        let (profile, saved) = contacts::lookup(&app, &a, id).await?;
        let mut p = Person::profile(&profile)?;
        if let Some(row) = saved {
            p.overlay(&row);
        }
        return Ok(Json(p));
    }
    Ok(Json(directory_person(&app, id).await?))
}

#[derive(Default, Deserialize)]
pub struct PeopleQuery {
    #[serde(default)]
    q: String,
    kind: Option<String>,
    org: Option<String>,
    scope: Option<String>,
    exclude_team: Option<String>,
    #[serde(default)]
    exclude_owners: bool,
    #[serde(default)]
    personal: bool,
    limit: Option<usize>,
    #[serde(default)]
    offset: usize,
}
fn matches(query: &str, p: &Person) -> bool {
    let text = format!("{} {} {} {}", p.id, p.display_name, p.account_name, p.uuid).to_lowercase();
    query.to_lowercase().split_whitespace().all(|needle| {
        if text.contains(needle) {
            return true;
        }
        let n = needle.chars().count();
        n >= 3
            && text.split(|c: char| !c.is_alphanumeric()).any(|word| {
                let len = word.chars().count();
                let tolerance = if n >= 6 { 2 } else { 1 };
                len.abs_diff(n) <= tolerance && strsim::osa_distance(needle, word) <= tolerance
            })
    })
}
pub fn page(people: &mut Vec<Person>, q: &PeopleQuery) -> ApiResult<Value> {
    let limit = q.limit.unwrap_or(50);
    if !(1..=200).contains(&limit)
        || q.q.len() > 320
        || q.kind
            .as_deref()
            .is_some_and(|k| !matches!(k, "carbon" | "silicon"))
    {
        return Err(DomainError::invalid(
            "Use a limit of 1–200, a query up to 320 bytes, and carbon or silicon for kind.",
        )
        .into());
    }
    people.retain(|p| {
        q.kind.as_ref().is_none_or(|k| k == &p.kind)
            && (!q.personal || !p.id.contains('.'))
            && matches(&q.q, p)
    });
    people.sort_by_cached_key(|p| {
        (
            std::cmp::Reverse(p.weight()),
            std::cmp::Reverse(p.last_invited_at),
            std::cmp::Reverse(p.trust.unwrap_or(0)),
            p.display_name.to_lowercase(),
            p.uuid.clone(),
        )
    });
    let total = people.len();
    let end = q.offset.saturating_add(limit).min(total);
    Ok(
        json!({"items":&people[q.offset.min(total)..end],"total":total,"next_offset":(end<total).then_some(end)}),
    )
}
async fn suggestions(
    State(app): State<App>,
    headers: HeaderMap,
    Query(q): Query<PeopleQuery>,
) -> ApiResult<Json<Value>> {
    let a = actor(&app, &headers).await?;
    let owner = &a.account.uuid;
    let members_only = q.scope.as_deref() == Some("members");
    if q.scope
        .as_deref()
        .is_some_and(|s| !matches!(s, "members" | "all"))
        || (q.org.is_none() && members_only)
        || (!members_only && (q.exclude_team.is_some() || q.exclude_owners))
    {
        return Err(DomainError::invalid(
            "Use an organization ID and scope=members for member filters.",
        )
        .into());
    }
    let mut people = BTreeMap::new();
    if let Some(org_id) = &q.org {
        let org = load(&app, &handle(org_id)?).await?;
        let visible = org.visible(owner)?;
        let team = q
            .exclude_team
            .as_ref()
            .map(|id| {
                visible["teams"]
                    .as_array()
                    .and_then(|teams| teams.iter().find(|t| t["id"].as_str() == Some(id)))
                    .ok_or_else(|| DomainError::missing("Team is unavailable."))
            })
            .transpose()?;
        for m in visible["members"].as_array().into_iter().flatten() {
            if !m["removed_at"].is_null()
                || (q.exclude_owners && m["owner"] == true)
                || team.is_some_and(|t| {
                    t["members"]
                        .as_array()
                        .is_some_and(|ids| ids.contains(&m["uuid"]))
                })
            {
                continue;
            }
            let p = Person::profile(m)?;
            people.insert(p.uuid.clone(), p);
        }
    }
    let mut status = "disconnected";
    if contacts::connected(&app, owner).await? {
        match contacts::all(&app, &a).await {
            Ok(rows) => {
                status = "connected";
                for row in rows {
                    let p = Person::from_contact(&row)?;
                    if let Some(member) = people.get_mut(&p.uuid) {
                        if member.account_pfp_url.is_none() {
                            member.account_pfp_url = p.account_pfp_url.clone();
                            member.pfp_url = p.account_pfp_url;
                        }
                        member.overlay(&row);
                    } else if !members_only {
                        people.insert(p.uuid.clone(), p);
                    }
                }
            }
            Err(_) => status = "unavailable",
        }
    }
    let history: Vec<(String,i64,i64,i64)> = sqlx::query_as(
        "SELECT peer,count(*) FILTER (WHERE outgoing),count(*) FILTER (WHERE NOT outgoing),max(sent_at)
         FROM (SELECT recipient AS peer,true AS outgoing,sent_at FROM people_invitations WHERE sender=$1 AND recipient IS NOT NULL
               UNION ALL SELECT sender,false,sent_at FROM people_invitations WHERE recipient=$1) e
         WHERE peer<>$1 GROUP BY peer").bind(owner).fetch_all(&app.db).await?;
    // Look up missing peers by immutable UUID, including old invitations after ID changes.
    let missing: Vec<_> = history
        .iter()
        .filter(|(id, ..)| !members_only && !people.contains_key(id))
        .map(|r| r.0.clone())
        .collect();
    let profiles: Vec<_> = stream::iter(missing)
        .map(|id| {
            let app = &app;
            async move {
                match directory_person(app, &id).await {
                    Ok(p) => Ok(Some(p)),
                    Err(e) if e.0.status == 404 => Ok(None),
                    Err(e) => Err(e),
                }
            }
        })
        .buffer_unordered(6)
        .try_collect()
        .await?;
    for p in profiles.into_iter().flatten() {
        people.insert(p.uuid.clone(), p);
    }
    for (id, sent, received, last) in history {
        if let Some(p) = people.get_mut(&id) {
            p.sent = sent;
            p.received = received;
            p.last_invited_at = Some(last);
        }
    }
    people.retain(|id, p| !p.blocked && !p.id.is_empty() && (members_only || id != owner));
    let mut items = people.into_values().collect();
    let mut response = page(&mut items, &q)?;
    response["contacts_status"] = status.into();
    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: &str, sent: i64, received: i64, last: Option<i64>, trust: Option<u8>) -> Person {
        let mut p = Person::profile(&json!({"uuid":id,"id":format!("si:{id}"),"kind":"silicon","display_name":format!("Studio {id}")})).unwrap();
        p.sent = sent;
        p.received = received;
        p.last_invited_at = last;
        p.trust = trust;
        p
    }

    #[test]
    fn fuzzy_filter_and_page_after_weight_recency_and_trust() {
        let mut candidates = vec![
            person("old", 1, 0, Some(1), Some(100)),
            person("late", 0, 2, Some(2), None),
            person("favorite", 1, 1, Some(1), None),
            person("trusted", 0, 0, None, Some(255)),
            person("contact", 0, 0, None, Some(2)),
        ];
        let q = PeopleQuery {
            q: "stduio".into(),
            limit: Some(3),
            ..Default::default()
        };
        let first = page(&mut candidates, &q).unwrap();
        assert_eq!(first["next_offset"], 3);
        assert_eq!(first["total"], 5);
        assert_eq!(
            first["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["uuid"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["favorite", "late", "old"]
        );
        let next = page(&mut candidates, &PeopleQuery { offset: 3, ..q }).unwrap();
        assert_eq!(next["items"][0]["uuid"], "trusted");
        assert_eq!(next["items"][1]["uuid"], "contact");
        assert!(next["next_offset"].is_null());
    }

    #[test]
    fn private_photo_and_alias_preserve_public_fallback() {
        let row = json!({"uuid":"caseSensitive","name":"My colleague","trust":5,
            "photo_id":"00000000-0000-4000-8000-000000000001",
            "account":{"uuid":"caseSensitive","id":"c:alex","kind":"carbon","display_name":"Alex","pfp_url":"https://example.com/avatar.png"}});
        let p = Person::from_contact(&row).unwrap();
        assert!(matches("colleauge", &p));
        assert!(matches("alex", &p));
        assert_eq!(
            p.pfp_url.as_deref(),
            Some("/v1/contacts/photos/00000000-0000-4000-8000-000000000001")
        );
        assert_eq!(
            p.account_pfp_url.as_deref(),
            Some("https://example.com/avatar.png")
        );
        assert!(identifier("caseSensitive").is_err()); // Legacy IDs are at most 12 characters.
        assert_eq!(identifier("AbCde9").unwrap(), "AbCde9");
        assert!(check_selection(&json!({"target_uuid":"old-peer"}), "new-peer").is_err());
    }
}
