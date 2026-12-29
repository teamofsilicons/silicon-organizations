/**
 * Every address this site uses. People open pages on `<app>.teamofsilicons.com`; the pages call this app's backend on
 * `backend.organizations.teamofsilicons.com`. `crates/core/src/endpoints.rs` is the list for the server and the CLI.
 *
 * Each one is read from the environment when it is needed, never while building, so one build works for any company.
 */
const hosted = {
  organizationsBackend: "https://backend.organizations.teamofsilicons.com",
  accounts: "https://accounts.teamofsilicons.com",
  accountsBackend: "https://backend.accounts.teamofsilicons.com",
};
const local: typeof hosted = {
  organizationsBackend: "http://localhost:8660",
  accounts: "http://localhost:8650",
  accountsBackend: "http://localhost:8650",
};
const defaults = () =>
  process.env.NODE_ENV === "production" ? hosted : local;

/** Sign-ins travel to these addresses, so plain HTTP is accepted only on this machine. */
function origin(name: string, value: string): string {
  const url = URL.canParse(value) ? new URL(value) : null;
  const here =
    url && /^(localhost|.+\.localhost|127(\.\d+){3}|\[::1\])$/.test(url.hostname);
  if (
    !url ||
    !(url.protocol === "https:" || (here && url.protocol === "http:")) ||
    url.username ||
    url.password
  )
    throw new Error(`${name} must be an HTTPS address (HTTP only on localhost).`);
  return url.origin;
}
function setting(name: string): string | undefined {
  const value = process.env[name]?.trim();
  return value ? origin(name, value) : undefined;
}

export const organizationsBackend = () =>
  setting("SILICON_ORGANIZATIONS_BACKEND_URL") ??
  defaults().organizationsBackend;
export const accountsBackend = () =>
  setting("SILICON_ACCOUNTS_BACKEND_URL") ?? defaults().accountsBackend;

let discovered: { backend: string; pages: string } | undefined;
/** Where people sign in. A company with its own Accounts sets only the backend, which says where its pages are. */
export async function accountsPages(): Promise<string> {
  const set = setting("SILICON_ACCOUNTS_URL");
  if (set) return set;
  const backend = accountsBackend();
  if (backend === defaults().accountsBackend) return defaults().accounts;
  if (discovered?.backend !== backend) {
    const response = await fetch(`${backend}/.well-known/openid-configuration`, {
      cache: "no-store",
      redirect: "error",
      signal: AbortSignal.timeout(4000),
    });
    if (!response.ok)
      throw new Error(`Silicon Accounts answered ${response.status}.`);
    const { authorization_endpoint } = await response.json();
    discovered = {
      backend,
      pages: origin("authorization_endpoint", String(authorization_endpoint)),
    };
  }
  return discovered.pages;
}

/** Sends the browser on to the backend, which does the work. A form post arrives there as the same post. */
export const toBackend = (path: string, request?: Request) =>
  new Response(null, {
    status: 307,
    headers: {
      Location: `${organizationsBackend()}${path}${request ? new URL(request.url).search : ""}`,
      "Cache-Control": "no-store",
    },
  });

export const briefcasePages = () =>
  setting("SILICON_BRIEFCASE_URL") ?? "https://briefcase.teamofsilicons.com";
export const developersPages = () =>
  setting("SILICON_DEVELOPERS_URL") ?? "https://developers.teamofsilicons.com";
export const companyPages = () =>
  setting("SILICON_WWW_URL") ?? "https://teamofsilicons.com";
