/** A signed-in browser for the fixture scripts: the page is drawn by the server, so it needs a real session file. */
import { randomBytes } from "node:crypto";
import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { BrowserContext } from "@playwright/test";

/**
 * Run the site with ORGANIZATIONS_API_URL on a closed port, so that every answer comes from the script's fixtures.
 * Against `next start`, give the site and the script the same ORGANIZATIONS_SESSION_KEY.
 */
export async function signIn(context: BrowserContext, base: string) {
  process.env.ORGANIZATIONS_PUBLIC_URL = base;
  const { seal, SESSION_COOKIE } = await import("../lib/server/session");
  const id = randomBytes(32).toString("hex");
  const expires = Date.now() + 3600_000;
  const directory =
    process.env.ORGANIZATIONS_SESSION_DIR || join(process.cwd(), ".sessions");
  await mkdir(directory, { recursive: true, mode: 0o700 });
  await writeFile(
    join(directory, `${id}.json`),
    await seal({
      access_token: "fixture",
      refresh_token: "fixture",
      expires_in: 3600,
      expires_at: expires,
      refresh_expires_at: expires,
    }),
    { mode: 0o600 },
  );
  await context.addCookies([
    {
      name: SESSION_COOKIE,
      value: await seal({ id, expires }),
      url: base,
      httpOnly: true,
      sameSite: "Lax",
    },
  ]);
}
