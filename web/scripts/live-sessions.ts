/** Real browser + BFF + API + Ting acceptance using private synthetic fixtures. */
import { chromium, expect } from "@playwright/test";
import { readFile, mkdir, writeFile, unlink } from "node:fs/promises";
import { randomBytes } from "node:crypto";
import { resolve } from "node:path";
import assert from "node:assert/strict";

async function main() {
const root = resolve("..");
const base = "http://localhost:8661";
const runtime = JSON.parse(await readFile(`${root}/.dev/runtime.json`, "utf8"));
const state = JSON.parse(await readFile(`${root}/.dev/session-acceptance-state.json`, "utf8"));
process.env.ORGANIZATIONS_SESSION_KEY = runtime.web_session_secret;
process.env.ORGANIZATIONS_PUBLIC_URL = base;
const { seal } = await import("../lib/server/session");
const id = randomBytes(32).toString("hex");
const dir = `${root}/.dev/web-sessions`;
await mkdir(dir, { recursive: true, mode: 0o700 });
const expires = Date.now() + 3600_000;
await writeFile(`${dir}/${id}.json`, await seal({ ...state.founder,
  expires_at: expires, refresh_expires_at: expires }), {mode:0o600});
const cookie = await seal({id, expires});
const browser = await chromium.launch();
const checks: string[] = [];
try {
  const contexts = await Promise.all([browser.newContext(), browser.newContext()]);
  const pages = [];
  for (const context of contexts) {
    await context.addCookies([{name:"so_session",value:cookie,url:base,httpOnly:true,sameSite:"Lax"}]);
    await context.addInitScript(() => {
      const original = window.EventSource;
      const observed: {event:string; data:Record<string, unknown>}[] = [];
      Object.assign(window, { __liveEvents: observed });
      window.EventSource = class extends original {
        constructor(url: string | URL, init?: EventSourceInit) {
          super(url, init);
          for (const event of ["ready", "refresh", "closed"]) {
            this.addEventListener(event, (message) => observed.push({event, data:JSON.parse((message as MessageEvent).data)}));
          }
        }
      };
    });
    const page = await context.newPage();
    await page.goto(`${base}/?org=${state.org}&section=teams`);
    await page.waitForFunction(() => (window as unknown as {__liveEvents:{event:string}[]}).__liveEvents.some(e=>e.event==="ready"));
    pages.push(page);
  }
  const ids = await Promise.all(pages.map(page => page.evaluate(() =>
    (window as unknown as {__liveEvents:{event:string;data:{session_id:string}}[]}).__liveEvents.find(e=>e.event==="ready")!.data.session_id)));
  assert.notEqual(ids[0], ids[1]);
  checks.push("two real browser views open distinct Ting sessions through the cookie-authenticated BFF");
  const createTeam = async (name: string) => {
    const response = await fetch(`http://localhost:8660/v1/orgs/${state.org}/actions`, {
      method:"POST", headers:{"Content-Type":"application/json",Authorization:`Bearer ${state.founder.access_token}`,"Idempotency-Key":crypto.randomUUID()},
      body:JSON.stringify({action:"team_create",name}),
    });
    assert.ok(response.ok, `Local mutation HTTP ${response.status}`);
  };
  const team = `Browser live ${Date.now()}`;
  await createTeam(team);
  for (const page of pages) await expect(page.getByText(team, {exact:true})).toBeVisible({timeout:15000});
  checks.push("a mutation outside both pages updates both team lists without reload");
  await contexts[0].setOffline(true);
  const missed = `While offline ${Date.now()}`;
  await createTeam(missed);
  await expect(pages[1].getByText(missed, {exact:true})).toBeVisible({timeout:15000});
  await contexts[0].setOffline(false);
  await expect(pages[0].getByText(missed, {exact:true})).toBeVisible({timeout:35000});
  checks.push("a disconnected view recovers missed changes after reconnect");
  const forbidden = await contexts[0].request.get(`${base}/api/orgs/orgs/${state.org}/events`, {headers:{Origin:"https://untrusted.example"}});
  assert.equal(forbidden.status(),403);
  checks.push("the BFF rejects a foreign-origin receiver request");
  const logout = await contexts[0].request.post(`${base}/auth/sign-out`, {headers:{Origin:base}});
  assert.ok(logout.ok());
  await expect(pages[1].getByText(team,{exact:true})).not.toBeVisible({timeout:30000});
  checks.push("sign-out in one context closes another view and clears private cached data");
  const evidence = {environment:"isolated local real browser/Accounts/Organizations/Ting 0.4", checks, production_tested:false};
  await writeFile(`${root}/docs/evidence/receiver-sessions-browser.json`, JSON.stringify(evidence,null,2)+"\n");
  console.log(JSON.stringify(evidence,null,2));
} finally {
  await browser.close();
  await unlink(`${dir}/${id}.json`).catch(()=>{});
}

}
main().catch((error) => { console.error(error); process.exitCode = 1; });
