/** Real browser + site + API + Ting acceptance using private synthetic fixtures. */
import { chromium, expect } from "@playwright/test";
import { readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createCipheriv, createHash, randomBytes } from "node:crypto";

/** Saves a sign-in as crates/server/src/sessions.rs does, and returns what the browser would hold. */
function session(tokens: { access_token: string; refresh_token: string }, key: string) {
  const id = randomBytes(32).toString("base64url");
  const nonce = randomBytes(12);
  const cipher = createCipheriv("aes-256-gcm", createHash("sha256").update(key).digest(), nonce);
  const sealed = Buffer.concat([nonce, cipher.update(JSON.stringify({ access: tokens.access_token,
    refresh: tokens.refresh_token, issuer: "http://localhost:8650" })), cipher.final(), cipher.getAuthTag()]);
  const until = Math.floor(Date.now() / 1000) + 3600;
  execFileSync("psql", ["postgres://postgres@127.0.0.1:5548/organizations", "-v", "ON_ERROR_STOP=1"], {
    input: `INSERT INTO browser_sessions VALUES('\\x${createHash("sha256").update(id).digest("hex")}','${sealed.toString("base64url")}',${until},${until})`,
  });
  return id;
}

async function main() {
const root = resolve("..");
const base = "http://localhost:8661";
const runtime = JSON.parse(await readFile(`${root}/.dev/runtime.json`, "utf8"));
const state = JSON.parse(await readFile(`${root}/.dev/session-acceptance-state.json`, "utf8"));
const backend = "http://localhost:8660";
const cookie = session(state.founder, runtime.organizations_session_key);
const browser = await chromium.launch();
const checks: string[] = [];
try {
  const contexts = await Promise.all([browser.newContext(), browser.newContext()]);
  const pages = [];
  for (const context of contexts) {
    await context.addCookies([{name:"so_session",value:cookie,url:backend,httpOnly:true,sameSite:"Lax"},
      {name:"so_signed_in",value:"1",url:base}]);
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
  checks.push("two real browser views open distinct Ting sessions on the backend with tickets");
  const createTeam = async (name: string) => {
    const response = await fetch(`${backend}/v1/orgs/${state.org}/actions`, {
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
  const forbidden = await contexts[0].request.post(`${backend}/v1/orgs/${state.org}/events/tickets`, {headers:{Origin:"https://untrusted.example"}});
  assert.equal(forbidden.status(),403);
  checks.push("a foreign origin gets no ticket");
  const logout = await contexts[0].request.post(`${backend}/v1/session/sign-out`, {headers:{Origin:base}});
  assert.ok(logout.ok());
  await expect(pages[1].getByText(team,{exact:true})).not.toBeVisible({timeout:30000});
  checks.push("sign-out in one context closes another view and clears private cached data");
  const evidence = {environment:"isolated local real browser/Accounts/Organizations/Ting 0.4", checks, production_tested:false};
  await writeFile(`${root}/docs/evidence/receiver-sessions-browser.json`, JSON.stringify(evidence,null,2)+"\n");
  console.log(JSON.stringify(evidence,null,2));
} finally {
  await browser.close();
}

}
main().catch((error) => { console.error(error); process.exitCode = 1; });
