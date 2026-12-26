mod help;
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use fs2::FileExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use silicon_organizations_client::{
    MAX_LOGO_BYTES, OrganizationsClient,
    endpoints::{ACCOUNTS, ACCOUNTS_BACKEND, ORGANIZATIONS, ORGANIZATIONS_BACKEND, address},
};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
#[derive(Parser)]
#[command(
    name = "silicon-organizations",
    version,
    about = "Run organizations with your work account. Create from a personal account, then select its linked work account in Silicon Accounts.",
    long_about = "Manage Silicon Organizations through the official Rust package. Commands follow the same owner, admin and team-admin permissions as the site. Use --help at every branch. Every mutation accepts --idempotency-key for safe retries; reuse that key only with the original input."
)]
struct Cli {
    #[arg(long, global = true)]
    json: bool,
    /// Organizations backend to call [env: SILICON_ORGANIZATIONS_BACKEND_URL]
    #[arg(long, global = true, value_name = "URL")]
    organizations_backend_url: Option<String>,
    /// Your company's own Accounts backend [env: SILICON_ACCOUNTS_BACKEND_URL]
    #[arg(long, global = true, value_name = "URL")]
    accounts_backend_url: Option<String>,
    #[arg(long, global = true, env = "SILICON_HOME")]
    home: Option<PathBuf>,
    #[arg(long, global = true)]
    idempotency_key: Option<String>,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Show the Accounts app ID and connection metadata before obtaining a single-use token.
    Accounts,
    /// Sign in using a Silicon Accounts single-use token; use status to inspect the saved session.
    Login {
        #[arg(long)]
        slt: Option<String>,
        #[command(subcommand)]
        command: Option<Login>,
    },
    /// End this Organizations app session without signing out of other apps.
    Logout,
    /// Inspect your selected personal/work identity, organizations and invitations.
    Whoami,
    /// Keep an org view current through its own Ting receiver. Emits ready/refresh hints; Ctrl-C closes it.
    Listen { org: String },
    /// Store service addresses or a different existing home directory.
    Config {
        #[command(subcommand)]
        command: Config,
    },
    /// Create and inspect organizations; organization administration requires its work account.
    Orgs {
        #[command(subcommand)]
        command: Orgs,
    },
    /// Invite Carbons, resend/cancel pending invites, or accept/decline one addressed to you.
    Invites {
        #[command(subcommand)]
        command: Invites,
    },
    /// Inspect, update, rename, remove or leave the current organization's membership.
    Members {
        #[command(subcommand)]
        command: Members,
    },
    /// Create org-custodied Silicons and rotate their STKs. Secrets print only on successful creation/rotation.
    Silicons {
        #[command(subcommand)]
        command: Silicons,
    },
    /// Offer and accept ownership, step down, and govern owner removals.
    Owners {
        #[command(subcommand)]
        command: Owners,
    },
    /// Start, inspect, vote on or cancel private owner-removal votes.
    Votes {
        #[command(subcommand)]
        command: Votes,
    },
    /// Appoint/remove admins. Only owners can grant Manage admins.
    Admins {
        #[command(subcommand)]
        command: Admins,
    },
    /// Manage teams, membership, team admins and admin-team status.
    Teams {
        #[command(subcommand)]
        command: Teams,
    },
    /// Set org, team or member app access; exclusions always win.
    Access {
        #[command(subcommand)]
        command: AccessCmd,
    },
    /// Search Silicon Apps by app ID, name, description or tag.
    Apps { query: String },
    /// Read/export organization logs. Team admins see only their teams' members.
    Logs {
        org: String,
        #[arg(long)]
        member: Option<String>,
        #[arg(long)]
        team: Option<String>,
        #[arg(long)]
        app: Option<String>,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: Option<String>,
        #[arg(long)]
        output: Option<PathBuf>,
        #[arg(long, default_value = "json")]
        format: String,
    },
    /// Report a bug; delivered to the three maintainers specified by the product contract.
    Report {
        message: String,
        #[arg(long)]
        pr: Option<String>,
    },
    /// Read bundled instructions and reference material.
    Docs {
        #[arg(default_value = "index")]
        topic: String,
    },
    /// Call a documented public organization action with JSON (all actions available in the Rust package).
    Action {
        org: String,
        action: String,
        #[arg(long, default_value = "{}", allow_hyphen_values = true)]
        data: String,
    },
}
#[derive(Subcommand)]
enum Login {
    Status,
}
#[derive(Subcommand)]
enum Config {
    Home {
        location: PathBuf,
    },
    /// Save the Organizations backend to call.
    OrganizationsBackendUrl {
        url: String,
    },
    /// Save your company's own Accounts backend.
    AccountsBackendUrl {
        url: String,
    },
    Show,
}
#[derive(Subcommand)]
enum Orgs {
    List,
    Available {
        org: String,
    },
    Show {
        org: String,
    },
    Create {
        org: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        handle: String,
        /// Use an HTTPS logo URL instead of uploading a local file.
        #[arg(long, conflicts_with = "logo_file")]
        logo: Option<String>,
        /// Upload a still PNG, JPEG or WebP file, up to 2 MB.
        #[arg(long, value_name = "PATH", conflicts_with = "logo")]
        logo_file: Option<PathBuf>,
    },
    Update {
        org: String,
        #[arg(long)]
        name: Option<String>,
        /// Use an HTTPS logo URL; an empty string clears the logo.
        #[arg(long, conflicts_with = "logo_file")]
        logo: Option<String>,
        /// Upload a still PNG, JPEG or WebP file, up to 2 MB.
        #[arg(long, value_name = "PATH", conflicts_with = "logo")]
        logo_file: Option<PathBuf>,
    },
    TeamPermissions {
        org: String,
        #[arg(long)]
        enabled: bool,
        #[arg(long)]
        structure: bool,
        #[arg(long)]
        members: bool,
        #[arg(long)]
        admins: bool,
        #[arg(long)]
        settings: bool,
    },
}
#[derive(Args)]
struct InviteArgs {
    org: String,
    target: String,
    #[arg(long)]
    handle: String,
    #[arg(long, value_delimiter = ',')]
    teams: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    team_admins: Vec<String>,
    #[arg(long)]
    admin: bool,
    #[arg(long)]
    manage_admins: bool,
    #[arg(long, value_delimiter = ',')]
    extra_apps: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    excluded_apps: Vec<String>,
}
#[derive(Subcommand)]
enum Invites {
    List {
        org: Option<String>,
    },
    Show {
        invite: String,
    },
    Create(InviteArgs),
    Resend {
        org: String,
        invite: String,
    },
    Cancel {
        org: String,
        invite: String,
    },
    Accept {
        invite: String,
        #[arg(long)]
        proof: Option<String>,
    },
    Decline {
        invite: String,
    },
}
#[derive(Subcommand)]
enum Members {
    List {
        org: String,
    },
    Rename {
        org: String,
        member: String,
        handle: String,
    },
    Remove {
        org: String,
        member: String,
    },
    Leave {
        org: String,
    },
    Settings {
        org: String,
        member: String,
        #[arg(long, value_delimiter = ',')]
        extra_apps: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        excluded_apps: Vec<String>,
    },
}
#[derive(Subcommand)]
enum Silicons {
    Create {
        org: String,
        handle: String,
        #[arg(long)]
        name: String,
        #[arg(long, value_delimiter = ',')]
        teams: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        team_admins: Vec<String>,
        #[arg(long)]
        admin: bool,
        #[arg(long)]
        manage_admins: bool,
    },
    Rotate {
        org: String,
        member: String,
    },
    Link {
        org: String,
        member: String,
        target: String,
    },
    Update {
        org: String,
        member: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        timezone: Option<String>,
        /// HTTPS image URL; an empty string resets the default photo.
        #[arg(long, alias = "photo")]
        pfp_url: Option<String>,
    },
}
#[derive(Subcommand)]
enum Owners {
    List { org: String },
    Offer { org: String, member: String },
    Accept { org: String, offer: String },
    Decline { org: String, offer: String },
    StepDown { org: String },
}
#[derive(Subcommand)]
enum Votes {
    List {
        org: String,
    },
    Start {
        org: String,
        member: String,
        #[arg(long)]
        keep_member: bool,
    },
    Cast {
        org: String,
        vote: String,
        #[arg(long,action=clap::ArgAction::Set)]
        yes: bool,
    },
    Cancel {
        org: String,
        vote: String,
    },
}
#[derive(Subcommand)]
enum Admins {
    Set {
        org: String,
        member: String,
        #[arg(long,action=clap::ArgAction::Set)]
        admin: bool,
        #[arg(long,action=clap::ArgAction::Set)]
        manage_admins: Option<bool>,
    },
}
#[derive(Subcommand)]
enum Teams {
    List {
        org: String,
    },
    Create {
        org: String,
        name: String,
        #[arg(long)]
        description: Option<String>,
    },
    Update {
        org: String,
        team: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        description: Option<String>,
        #[arg(long,action=clap::ArgAction::Set)]
        admin_team: Option<bool>,
    },
    Delete {
        org: String,
        team: String,
    },
    Add {
        org: String,
        team: String,
        member: String,
    },
    Remove {
        org: String,
        team: String,
        member: String,
    },
    Admin {
        org: String,
        team: String,
        member: String,
        #[arg(long,action=clap::ArgAction::Set)]
        admin: bool,
    },
}
#[derive(Subcommand)]
enum AccessCmd {
    Org {
        org: String,
        #[arg(long, default_value = "everywhere")]
        mode: String,
        #[arg(long, value_delimiter = ',')]
        apps: Vec<String>,
    },
    Team {
        org: String,
        team: String,
        #[arg(long, value_delimiter = ',')]
        extra_apps: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        excluded_apps: Vec<String>,
    },
    Member {
        org: String,
        member: String,
        #[arg(long, value_delimiter = ',')]
        extra_apps: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        excluded_apps: Vec<String>,
    },
}
type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn load(p: &Path) -> Value {
    fs::read(p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(json!({}))
}
fn save(p: &Path, v: &Value) -> AnyResult<()> {
    let tmp = p.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp)?;
    f.write_all(&serde_json::to_vec_pretty(v)?)?;
    f.sync_all()?;
    fs::rename(tmp, p)?;
    Ok(())
}
fn dir(home: &Path) -> AnyResult<PathBuf> {
    if !home.is_dir() {
        return Err(format!(
            "{}: not a directory. Create it first or choose an existing home.",
            home.display()
        )
        .into());
    }
    let p = home.join(".organizations");
    fs::create_dir_all(&p)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&p, fs::Permissions::from_mode(0o700))?;
    }
    Ok(p)
}
fn clean(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.retain(|_, v| !v.is_null());
    }
    v
}
fn read_logo(path: &Path) -> AnyResult<Vec<u8>> {
    // Check before opening so a named pipe or device cannot make file loading hang.
    let metadata = fs::metadata(path)
        .map_err(|_| "Could not read the logo file. Check its path and permissions.")?;
    if !metadata.is_file() {
        return Err("The logo path must be a regular PNG, JPEG or WebP file.".into());
    }
    if metadata.len() > MAX_LOGO_BYTES as u64 {
        return Err("The logo must be 2 MB or smaller.".into());
    }
    let file = fs::File::open(path)
        .map_err(|_| "Could not open the logo file. Check its path and permissions.")?;
    let mut bytes = Vec::new();
    file.take(MAX_LOGO_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(
            |_| "Could not finish reading the logo file. Retry with an accessible local file.",
        )?;
    if bytes.len() > MAX_LOGO_BYTES {
        return Err("The logo must be 2 MB or smaller.".into());
    }
    Ok(bytes)
}
fn logo_upload_key(parent_key: &str) -> String {
    // Content is deliberately not part of the key: changing the file during a
    // retry must conflict, rather than create another upload for the same action.
    format!(
        "{:x}",
        Sha256::digest(format!("organizations:logo-upload:v1:{parent_key}"))
    )
}
async fn with_uploaded_logo(
    client: &OrganizationsClient,
    mut input: Value,
    bytes: Option<&[u8]>,
    parent_key: &str,
) -> AnyResult<Value> {
    if let Some(bytes) = bytes {
        let result = client
            .upload_logo(bytes, &logo_upload_key(parent_key))
            .await?;
        let id = result["id"]
            .as_str()
            .ok_or("The logo upload response did not contain an ID. Retry the same command.")?;
        uuid::Uuid::parse_str(id).map_err(
            |_| "The logo upload response contained an invalid ID. Retry the same command.",
        )?;
        input
            .as_object_mut()
            .ok_or("The logo's parent request must be an object.")?
            .remove("logo_url");
        input["logo_id"] = id.into();
    }
    Ok(input)
}
async fn action(
    c: &OrganizationsClient,
    org: &str,
    a: &str,
    data: Value,
    key: &str,
) -> AnyResult<Value> {
    if !data.is_object() {
        return Err("Action --data must be a JSON object.".into());
    }
    let mut data = clean(data);
    data["action"] = a.into();
    Ok(c.action(org, &data, key).await?)
}
#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
async fn run() -> AnyResult<()> {
    let cli = Cli::from_arg_matches(&help::command(Cli::command()).get_matches())?;
    if let Command::Docs { topic } = &cli.command {
        let document = silicon_organizations_client::docs::get(topic).ok_or_else(|| {
            format!(
                "Unknown documentation topic. Available topics: {}.",
                silicon_organizations_client::docs::TOPICS.join(", ")
            )
        })?;
        println!("{document}");
        return Ok(());
    }
    let logo_bytes = match &cli.command {
        Command::Orgs {
            command: Orgs::Create { logo_file, .. } | Orgs::Update { logo_file, .. },
        } => logo_file.as_deref().map(read_logo).transpose()?,
        _ => None,
    };
    let base_home = cli.home.clone().unwrap_or_else(|| {
        PathBuf::from(
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .unwrap_or_default(),
        )
    });
    let initial_dir = dir(&base_home)?;
    let settings = load(&initial_dir.join("config.json"));
    let selected = if cli.home.is_none() {
        settings["home"]
            .as_str()
            .map(PathBuf::from)
            .unwrap_or(base_home.clone())
    } else {
        base_home.clone()
    };
    let store = dir(&selected)?;
    let config_path = store.join("config.json");
    let config = load(&config_path);
    let url = ORGANIZATIONS_BACKEND
        .resolve(
            cli.organizations_backend_url.as_deref(),
            config["organizations_backend_url"].as_str(),
        )
        .map_err(|e| e.message)?;
    let accounts = ACCOUNTS_BACKEND
        .resolve(
            cli.accounts_backend_url.as_deref(),
            config["accounts_backend_url"].as_str(),
        )
        .map_err(|e| e.message)?;
    let client = OrganizationsClient::new(&url)?;
    let lock = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(store.join("session.lock"))?;
    lock.lock_exclusive()?;
    let session_path = store.join("session.json");
    let mut session = load(&session_path);
    if !issued_by(&session, &url, &accounts) {
        session = json!({});
    }
    let needs_auth = !matches!(
        cli.command,
        Command::Accounts
            | Command::Config { .. }
            | Command::Login { command: None, .. }
            | Command::Docs { .. }
            | Command::Orgs {
                command: Orgs::Available { .. }
            }
            | Command::Invites {
                command: Invites::Show { .. }
            }
    );
    if needs_auth
        && session["access_token"].as_str().is_some()
        && (session["expires_at"].as_u64().unwrap_or(0) <= now() + 60
            || session["refresh_key"].is_string())
    {
        let refresh=session["refresh_token"].as_str().ok_or("The saved session has expired and has no refresh token. Sign in again with login --slt.")?.to_owned();
        let refresh_key = session["refresh_key"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        session["refresh_key"] = refresh_key.clone().into();
        save(&session_path, &session)?;
        let mut refreshed = client.refresh(&refresh, &refresh_key).await?;
        refreshed["expires_at"] = (now() + refreshed["expires_in"].as_u64().unwrap_or(1800)).into();
        refreshed["server_url"] = url.clone().into();
        refreshed["accounts_backend_url"] = accounts.clone().into();
        save(&session_path, &refreshed)?;
        session = refreshed;
    }
    let c = session["access_token"]
        .as_str()
        .map(|t| client.with_token(t))
        .unwrap_or(client.clone());
    if let Command::Listen { org } = &cli.command {
        drop(lock);
        return listen(&url, &accounts, &store, org).await;
    }
    let pending_path = store.join("pending.json");
    let mut pending = load(&pending_path);
    let arguments: Vec<String> = std::env::args()
        .skip(1)
        .filter(|arg| arg != "--json")
        .collect();
    let fingerprint = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(
            &json!({"server":url,"actor":session["account"]["uuid"],"arguments":arguments})
        )?)
    );
    let mutating = is_mutation(&cli.command);
    let key = cli
        .idempotency_key
        .clone()
        .or_else(|| pending[&fingerprint].as_str().map(str::to_owned))
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    if mutating && cli.idempotency_key.is_none() {
        pending[&fingerprint] = key.clone().into();
        save(&pending_path, &pending)?;
    }
    let result:AnyResult<Value>=async {
        let value = match cli.command {
        Command::Accounts => json!({
        "app_id":"silicon-organizations",
        "accounts_url":accounts_pages(&accounts).await?,
        "accounts_backend_url":accounts,
        "api_url":url,
        "repository_url":"https://github.com/teamofsilicons/silicon-organizations",
        "docs_url":format!("{}/docs", ORGANIZATIONS.resolve(None, None).map_err(|e| e.message)?),
        "rust_package":"silicon-organizations-client"}
        ),
        Command::Whoami => c.me().await?,
        Command::Listen { .. } => unreachable!(),
        Command::Logout => {
            let answer = c.logout(&key).await?;
            if session_path.exists() {
                fs::remove_file(&session_path)?;
            }
            answer
        }
        Command::Login { slt, command } => match command {
            Some(Login::Status) => {
                if session["access_token"].is_string() {
                    match c.me().await {
                        Ok(v) => json!({
                        "authenticated":true,
                        "account":v["account"]}
                        ),
                        Err(silicon_organizations_client::Error::Api(e)) if e.status == 401 => {
                            json!({
                            "authenticated":false,
                            "reason":e.message}
                            )
                        }
                        Err(e) => return Err(e.into()),
                    }
                } else {
                    json!({
                    "authenticated":false}
                    )
                }
            }
            None => {
                let mut slt = slt.ok_or(
                    "Supply --slt TOKEN, or --slt - to read the token privately from stdin.",
                )?;
                if slt == "-" {
                    slt.clear();
                    std::io::stdin().read_to_string(&mut slt)?;
                    slt = slt.trim().into();
                }
                let mut tokens = client.login_slt(&slt, &key).await?;
                tokens["expires_at"] =
                    (now() + tokens["expires_in"].as_u64().unwrap_or(1800)).into();
                tokens["server_url"] = url.clone().into();
                tokens["accounts_backend_url"] = accounts.clone().into();
                save(&session_path, &tokens)?;
                json!({
                "authenticated":true,
                "account":tokens["account"]}
                )
            }
        },
        Command::Config { command } => {
            let mut config = config;
            match command {
                Config::Home { location } => {
                    dir(&location)?;
                    config["home"] = location.display().to_string().into();
                    save(&initial_dir.join("config.json"), &config)?;
                    json!({
                    "home":location}
                    )
                }
                Config::OrganizationsBackendUrl { url } => {
                    config["organizations_backend_url"] = address(&url).map_err(|e| e.message)?.into();
                    save(&config_path, &config)?;
                    config
                }
                Config::AccountsBackendUrl { url } => {
                    config["accounts_backend_url"] = address(&url).map_err(|e| e.message)?.into();
                    save(&config_path, &config)?;
                    config
                }
                Config::Show => json!({
                "home":selected,
                "organizations_backend_url":url,
                "accounts_backend_url":accounts}
                ),
            }
        }
        Command::Orgs { command } => match command {
            Orgs::List => c.organizations().await?,
            Orgs::Available { org } => client.available(&org).await?,
            Orgs::Show { org } => c.organization(&org).await?,
            Orgs::Create {
                org,
                name,
                handle,
                logo,
                logo_file: _,
            } => {
                let input = with_uploaded_logo(&c,json!({
                    "org_id":org,
                    "name":name,
                    "handle":handle,
                    "logo_url":logo}),logo_bytes.as_deref(),&key).await?;
                c.create(&input,&key).await?
            }
            Orgs::Update { org, name, logo, logo_file: _ } => {
                let mut input = json!({});
                if let Some(name) = name {
                    input["name"] = name.into();
                }
                // Absence keeps the current logo; an explicit empty URL clears it.
                if let Some(logo) = logo {
                    input["logo_url"] = logo.into();
                }
                let input = with_uploaded_logo(&c,input,logo_bytes.as_deref(),&key).await?;
                action(
                    &c,
                    &org,
                    "update",
                    input,
                    &key,
                )
                .await?
            }
            Orgs::TeamPermissions {
                org,
                enabled,
                structure,
                members,
                admins,
                settings,
            } => {
                action(
                    &c,
                    &org,
                    "update",
                    json!({
                    "admin_team_permissions":{
                    "enabled":enabled,
                    "structure":structure,
                    "members":members,
                    "admins":admins,
                    "settings":settings}
                    }
                    ),
                    &key,
                )
                .await?
            }
        },
        Command::Invites { command } => match command {
            Invites::List { org } => {
                if let Some(org) = org {
                    c.organization(&org).await?["invites"].clone()
                } else {
                    c.me().await?["invites"].clone()
                }
            }
            Invites::Show { invite } => client.invitation(&invite).await?,
            Invites::Create(a) => {
                action(
                    &c,
                    &a.org,
                    "invite",
                    json!({
                    "target":a.target,
                    "handle":a.handle,
                    "teams":a.teams,
                    "team_admins":a.team_admins,
                    "admin":a.admin,
                    "manage_admins":a.manage_admins,
                    "settings":{
                    "extra_apps":a.extra_apps,
                    "excluded_apps":a.excluded_apps}
                    }
                    ),
                    &key,
                )
                .await?
            }
            Invites::Resend { org, invite } => {
                action(
                    &c,
                    &org,
                    "invite_resend",
                    json!({
                    "invite":invite}
                    ),
                    &key,
                )
                .await?
            }
            Invites::Cancel { org, invite } => {
                action(
                    &c,
                    &org,
                    "invite_cancel",
                    json!({
                    "invite":invite}
                    ),
                    &key,
                )
                .await?
            }
            Invites::Accept { invite, proof } => {
                c.answer_invitation(&invite, true, proof.as_deref(), &key)
                    .await?
            }
            Invites::Decline { invite } => c.answer_invitation(&invite, false, None, &key).await?,
        },
        Command::Members { command } => match command {
            Members::List { org } => c.organization(&org).await?["members"].clone(),
            Members::Rename {
                org,
                member,
                handle,
            } => {
                action(
                    &c,
                    &org,
                    "member_rename",
                    json!({
                    "member":member,
                    "handle":handle}
                    ),
                    &key,
                )
                .await?
            }
            Members::Remove { org, member } => {
                action(
                    &c,
                    &org,
                    "member_remove",
                    json!({
                    "member":member}
                    ),
                    &key,
                )
                .await?
            }
            Members::Leave { org } => action(&c, &org, "leave", json!({}), &key).await?,
            Members::Settings {
                org,
                member,
                extra_apps,
                excluded_apps,
            } => {
                action(
                    &c,
                    &org,
                    "policy_update",
                    json!({
                    "scope":"member",
                    "member":member,
                    "settings":{
                    "extra_apps":extra_apps,
                    "excluded_apps":excluded_apps}
                    }
                    ),
                    &key,
                )
                .await?
            }
        },
        Command::Silicons { command } => match command {
            Silicons::Create {
                org,
                handle,
                name,
                teams,
                team_admins,
                admin,
                manage_admins,
            } => {
                action(
                    &c,
                    &org,
                    "silicon_create",
                    json!({
                    "handle":handle,
                    "display_name":name,
                    "teams":teams,
                    "team_admins":team_admins,
                    "admin":admin,
                    "manage_admins":manage_admins}
                    ),
                    &key,
                )
                .await?
            }
            Silicons::Rotate { org, member } => {
                action(
                    &c,
                    &org,
                    "silicon_rotate",
                    json!({
                    "member":member}
                    ),
                    &key,
                )
                .await?
            }
            Silicons::Link {
                org,
                member,
                target,
            } => {
                action(
                    &c,
                    &org,
                    "silicon_link",
                    json!({"member":member,"target_id":target}),
                    &key,
                )
                .await?
            }
            Silicons::Update {
                org,
                member,
                name,
                timezone,
                pfp_url,
            } => {
                action(
                    &c,
                    &org,
                    "silicon_update",
                    json!({
                    "member":member,
                    "display_name":name,
                    "timezone":timezone,
                    "pfp_url":pfp_url}
                    ),
                    &key,
                )
                .await?
            }
        },
        Command::Owners { command } => match command {
            Owners::List { org } => {
                let v = c.organization(&org).await?;
                json!({
                "owners":v["members"].as_array().unwrap_or(&vec![]).iter().filter(|m|m["owner"]==true).collect::<Vec<_>>(),
                "offers":v["owner_offers"]}
                )
            }
            Owners::Offer { org, member } => {
                action(
                    &c,
                    &org,
                    "owner_offer",
                    json!({
                    "member":member}
                    ),
                    &key,
                )
                .await?
            }
            Owners::Accept { org, offer } => {
                action(
                    &c,
                    &org,
                    "owner_accept",
                    json!({
                    "offer":offer}
                    ),
                    &key,
                )
                .await?
            }
            Owners::Decline { org, offer } => {
                action(
                    &c,
                    &org,
                    "owner_decline",
                    json!({
                    "offer":offer}
                    ),
                    &key,
                )
                .await?
            }
            Owners::StepDown { org } => {
                action(&c, &org, "owner_step_down", json!({}), &key).await?
            }
        },
        Command::Votes { command } => match command {
            Votes::List { org } => c.organization(&org).await?["votes"].clone(),
            Votes::Start {
                org,
                member,
                keep_member,
            } => {
                action(
                    &c,
                    &org,
                    "vote_start",
                    json!({
                    "member":member,
                    "also_remove":!keep_member}
                    ),
                    &key,
                )
                .await?
            }
            Votes::Cast { org, vote, yes } => {
                action(
                    &c,
                    &org,
                    "vote_cast",
                    json!({
                    "vote":vote,
                    "yes":yes}
                    ),
                    &key,
                )
                .await?
            }
            Votes::Cancel { org, vote } => {
                action(
                    &c,
                    &org,
                    "vote_cancel",
                    json!({
                    "vote":vote}
                    ),
                    &key,
                )
                .await?
            }
        },
        Command::Admins {
            command:
                Admins::Set {
                    org,
                    member,
                    admin,
                    manage_admins,
                },
        } => {
            action(
                &c,
                &org,
                "admin_set",
                json!({
                "member":member,
                "admin":admin,
                "manage_admins":manage_admins}
                ),
                &key,
            )
            .await?
        }

        Command::Teams { command } => match command {
            Teams::List { org } => c.organization(&org).await?["teams"].clone(),
            Teams::Create {
                org,
                name,
                description,
            } => {
                action(
                    &c,
                    &org,
                    "team_create",
                    json!({
                    "name":name,
                    "description":description}
                    ),
                    &key,
                )
                .await?
            }
            Teams::Update {
                org,
                team,
                name,
                description,
                admin_team,
            } => {
                action(
                    &c,
                    &org,
                    "team_update",
                    json!({
                    "team":team,
                    "name":name,
                    "description":description,
                    "admin_team":admin_team}
                    ),
                    &key,
                )
                .await?
            }
            Teams::Delete { org, team } => {
                action(
                    &c,
                    &org,
                    "team_delete",
                    json!({
                    "team":team}
                    ),
                    &key,
                )
                .await?
            }
            Teams::Add { org, team, member } => {
                action(
                    &c,
                    &org,
                    "team_member_add",
                    json!({
                    "team":team,
                    "member":member}
                    ),
                    &key,
                )
                .await?
            }
            Teams::Remove { org, team, member } => {
                action(
                    &c,
                    &org,
                    "team_member_remove",
                    json!({
                    "team":team,
                    "member":member}
                    ),
                    &key,
                )
                .await?
            }
            Teams::Admin {
                org,
                team,
                member,
                admin,
            } => {
                action(
                    &c,
                    &org,
                    "team_admin_set",
                    json!({
                    "team":team,
                    "member":member,
                    "admin":admin}
                    ),
                    &key,
                )
                .await?
            }
        },
        Command::Access { command } => match command {
            AccessCmd::Org { org, mode, apps } => {
                action(
                    &c,
                    &org,
                    "policy_update",
                    json!({
                    "scope":"org",
                    "settings":{
                    "mode":mode,
                    "apps":apps}
                    }
                    ),
                    &key,
                )
                .await?
            }
            AccessCmd::Team {
                org,
                team,
                extra_apps,
                excluded_apps,
            } => {
                action(
                    &c,
                    &org,
                    "policy_update",
                    json!({
                    "scope":"team",
                    "team":team,
                    "settings":{
                    "extra_apps":extra_apps,
                    "excluded_apps":excluded_apps}
                    }
                    ),
                    &key,
                )
                .await?
            }
            AccessCmd::Member {
                org,
                member,
                extra_apps,
                excluded_apps,
            } => {
                action(
                    &c,
                    &org,
                    "policy_update",
                    json!({
                    "scope":"member",
                    "member":member,
                    "settings":{
                    "extra_apps":extra_apps,
                    "excluded_apps":excluded_apps}
                    }
                    ),
                    &key,
                )
                .await?
            }
        },
        Command::Apps { query } => c.apps(&query).await?,
        Command::Logs {
            org,
            member,
            team,
            app,
            kind,
            from,
            to,
            output,
            format,
        } => {
            let mut filters = Vec::new();
            for (k, v) in [
                ("member", member),
                ("team", team),
                ("app", app),
                ("kind", kind),
                ("from", from),
                ("to", to),
            ] {
                if let Some(v) = v {
                    filters.push((k.into(), v));
                }
            }
            let value = if output.is_some() {
                c.logs_all(&org, &filters).await?
            } else {
                c.logs(&org, &filters).await?
            };
            if let Some(path) = output {
                let bytes = if format == "csv" {
                    csv(&value).into_bytes()
                } else if format == "json" {
                    serde_json::to_vec_pretty(&value)?
                } else {
                    return Err("Log format must be json or csv.".into());
                };
                let mut f = OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(&path)?;
                f.write_all(&bytes)?;
                json!({
                "exported":path,
                "format":format}
                )
            } else {
                value
            }
        }
        Command::Report { message, pr } => c.report(&message, pr.as_deref(), &key).await?,
        Command::Action {
            org,
            action: a,
            data,
        } => action(&c, &org, &a, serde_json::from_str(&data)?, &key).await?,
        Command::Docs { .. } => unreachable!(),
    };

        Ok(value)
    }.await;
    let value = match result {
        Ok(value) => {
            if mutating {
                pending.as_object_mut().unwrap().remove(&fingerprint);
                save(&pending_path, &pending)?;
            }
            value
        }
        Err(error) => {
            if mutating {
                eprintln!(
                    "Retry this command to resume its saved operation, or pass --idempotency-key {key} explicitly."
                );
            }
            return Err(error);
        }
    };
    drop(lock);
    if cli.json {
        println!("{}", serde_json::to_string(&value)?);
    } else {
        println!("{}", serde_json::to_string_pretty(&value)?);
    }
    Ok(())
}
/// A saved sign-in goes only to the services that issued it.
fn issued_by(session: &Value, url: &str, accounts: &str) -> bool {
    session["server_url"] == url && session["accounts_backend_url"] == accounts
}
/// The page where people sign in. Only a company's own Accounts backend has to be asked.
async fn accounts_pages(backend: &str) -> AnyResult<String> {
    let page = ACCOUNTS.resolve(None, None).map_err(|e| e.message)?;
    if page != ACCOUNTS.default || backend == ACCOUNTS_BACKEND.default {
        return Ok(page);
    }
    Ok(OrganizationsClient::accounts_pages(backend).await?)
}
/// Never hold the shared profile lock while a receiver is running.
async fn listen(url: &str, accounts: &str, store: &Path, org: &str) -> AnyResult<()> {
    let task = async {
        let client = OrganizationsClient::new(url)?;
        let session_path = store.join("session.json");
        let mut expected = None;
        let mut failures = 0u32;
        loop {
            let lock = OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .truncate(false)
                .open(store.join("session.lock"))?;
            lock.lock_exclusive()?;
            let mut session = load(&session_path);
            if !issued_by(&session, url, accounts) {
                return Err("The saved Organizations server changed. Start a new listener.".into());
            }
            if session["expires_at"].as_u64().unwrap_or(0) <= now() + 60
                || session["refresh_key"].is_string()
            {
                let refresh = session["refresh_token"]
                    .as_str()
                    .ok_or("Sign in before listening.")?
                    .to_owned();
                let key = session["refresh_key"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                session["refresh_key"] = key.clone().into();
                save(&session_path, &session)?;
                let mut refreshed = client.refresh(&refresh, &key).await?;
                refreshed["expires_at"] =
                    (now() + refreshed["expires_in"].as_u64().unwrap_or(1800)).into();
                refreshed["server_url"] = url.into();
                refreshed["accounts_backend_url"] = accounts.into();
                save(&session_path, &refreshed)?;
                session = refreshed;
            }
            let c = client.with_token(
                session["access_token"]
                    .as_str()
                    .ok_or("Sign in before listening.")?,
            );
            drop(lock);
            let started = std::time::Instant::now();
            let result: silicon_organizations_client::Result<()> = async {
                let mut stream = c.listen(org).await?;
                while let Some(event) = stream.next_event().await? {
                    if event.event == "ready" {
                        let account = event.data["account_uuid"].as_str().unwrap_or("").to_owned();
                        if expected
                            .as_ref()
                            .is_some_and(|previous| previous != &account)
                        {
                            return Err(silicon_organizations_client::Error::Api(
                                silicon_organizations_client::DomainError::forbidden(
                                    "The selected account changed. Start a new listener.",
                                ),
                            ));
                        }
                        expected = Some(account);
                    }
                    println!(
                        "{}",
                        serde_json::to_string(&event).expect("Live event serializes")
                    );
                    std::io::stdout().flush().ok();
                    if event.event == "closed" {
                        return Err(silicon_organizations_client::Error::Api(
                            silicon_organizations_client::DomainError::forbidden(
                                "Your authority ended. Sign in and reopen the organization.",
                            ),
                        ));
                    }
                    if event.event == "reconnect" || event.event == "unavailable" {
                        break;
                    }
                }
                Ok(())
            }
            .await;
            if let Err(silicon_organizations_client::Error::Api(error)) = &result
                && matches!(error.status, 400 | 401 | 403 | 404)
            {
                return Err(error.message.clone().into());
            }
            if started.elapsed().as_secs() >= 60 {
                failures = 0;
            }
            let wait = if result.is_ok() && started.elapsed().as_secs() >= 60 {
                1
            } else {
                1u64 << failures.min(5)
            };
            failures = failures.saturating_add(1);
            tokio::time::sleep(std::time::Duration::from_millis(
                // Up to two seconds more, so that listeners sent away together do not all return at once.
                wait.min(30) * 1000 + 8 * u64::from(uuid::Uuid::new_v4().as_bytes()[0]),
            ))
            .await;
        }
    };
    tokio::select! { result = task => result, _ = tokio::signal::ctrl_c() => Ok(()) }
}

fn is_mutation(command: &Command) -> bool {
    !matches!(
        command,
        Command::Accounts
            | Command::Whoami
            | Command::Listen { .. }
            | Command::Docs { .. }
            | Command::Apps { .. }
            | Command::Logs { .. }
            | Command::Config { .. }
            | Command::Login {
                command: Some(Login::Status),
                ..
            }
            | Command::Orgs {
                command: Orgs::List | Orgs::Available { .. } | Orgs::Show { .. }
            }
            | Command::Invites {
                command: Invites::List { .. } | Invites::Show { .. }
            }
            | Command::Members {
                command: Members::List { .. }
            }
            | Command::Owners {
                command: Owners::List { .. }
            }
            | Command::Votes {
                command: Votes::List { .. }
            }
            | Command::Teams {
                command: Teams::List { .. }
            }
    )
}
fn csv(v: &Value) -> String {
    let columns = [
        "id",
        "occurred_at",
        "kind",
        "actor",
        "member",
        "team",
        "app",
        "data",
    ];
    let mut s = columns.join(",") + "\n";
    if let Some(rows) = v["events"].as_array() {
        for row in rows {
            s.push_str(
                &columns
                    .iter()
                    .map(|c| {
                        let x = row[*c]
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| row[*c].to_string());
                        format!("\"{}\"", x.replace('"', "\"\""))
                    })
                    .collect::<Vec<_>>()
                    .join(","),
            );
            s.push('\n');
        }
    }
    s
}
#[cfg(test)]
mod address_tests {
    use super::*;

    #[test]
    fn a_saved_sign_in_is_used_only_where_it_was_issued() {
        let (url, accounts) = ("https://orgs.example", "https://accounts.example");
        let saved = json!({"server_url":url,"accounts_backend_url":accounts});
        assert!(issued_by(&saved, url, accounts));
        assert!(!issued_by(&saved, "https://other.example", accounts));
        assert!(!issued_by(&saved, url, "https://other.example"));
        assert!(!issued_by(&json!({"server_url":url}), url, accounts));
        assert!(!issued_by(&json!({}), url, accounts));
    }

    #[test]
    fn each_address_has_one_flag_and_one_setting() {
        let parse = |args: &[&str]| {
            Cli::try_parse_from(["silicon-organizations"].iter().chain(args)).is_ok()
        };
        for name in ["organizations-backend-url", "accounts-backend-url"] {
            assert!(parse(&[
                &format!("--{name}"),
                "https://a.example",
                "whoami"
            ]));
            assert!(parse(&["config", name, "https://a.example"]));
        }
        assert!(!parse(&["--url", "https://a.example", "whoami"]));
        assert!(!parse(&["config", "url", "https://a.example"]));
    }
}
#[cfg(test)]
mod logo_tests {
    use super::*;

    #[test]
    fn file_and_url_are_mutually_exclusive_for_create_and_update() {
        for args in [
            vec![
                "orgs", "create", "example", "--name", "Example", "--handle", "owner",
            ],
            vec!["orgs", "update", "example"],
        ] {
            let mut file = vec!["silicon-organizations"];
            file.extend(args);
            file.extend(["--logo-file", "local.png"]);
            assert!(Cli::try_parse_from(&file).is_ok());
            file.extend(["--logo", "https://example.test/logo.png"]);
            assert!(Cli::try_parse_from(&file).is_err());
        }
    }

    #[test]
    fn upload_key_is_stable_distinct_and_bounded() {
        let parent = "parent-operation";
        assert_eq!(logo_upload_key(parent), logo_upload_key(parent));
        assert_ne!(logo_upload_key(parent), parent);
        assert_ne!(
            logo_upload_key(parent),
            logo_upload_key("another-operation")
        );
        assert_eq!(logo_upload_key(&"a".repeat(1000)).len(), 64);
    }

    #[test]
    fn logo_file_read_is_bounded_and_does_not_echo_private_paths() {
        let directory =
            std::env::temp_dir().join(format!("orgs-logo-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("private-input.png");
        let missing = read_logo(&path).unwrap_err().to_string();
        assert!(!missing.contains("private-input"));
        assert!(read_logo(&directory).is_err());
        fs::write(&path, b"\x89PNG\r\n\x1a\n").unwrap();
        assert_eq!(read_logo(&path).unwrap(), b"\x89PNG\r\n\x1a\n");
        fs::File::create(&path)
            .unwrap()
            .set_len(MAX_LOGO_BYTES as u64 + 1)
            .unwrap();
        assert!(read_logo(&path).unwrap_err().to_string().contains("2 MB"));
        fs::remove_dir_all(directory).unwrap();
    }
}
