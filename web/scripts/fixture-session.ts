/** A signed-in browser for the fixture scripts: the page is drawn by the server, so it needs a real session. */
import type { BrowserContext } from "@playwright/test";

/**
 * Run the site with SILICON_ORGANIZATIONS_BACKEND_URL on a closed port, so that every answer comes from the script's
 * fixtures, and give the script the same address. Against `next start`, give both the same ORGANIZATIONS_SESSION_KEY.
 */
export async function signIn(context: BrowserContext, base: string) {
  process.env.SILICON_ORGANIZATIONS_URL = base;
  const { startSession, SESSION_COOKIE } = await import(
    "../lib/server/session"
  );
  const { cookie } = await startSession({
    access_token: "fixture",
    refresh_token: "fixture",
    expires_in: 3600,
  });
  await context.addCookies([
    {
      name: SESSION_COOKIE,
      value: cookie,
      url: base,
      httpOnly: true,
      sameSite: "Lax",
    },
  ]);
}
