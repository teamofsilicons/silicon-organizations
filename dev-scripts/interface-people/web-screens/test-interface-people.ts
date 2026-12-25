import { chromium, expect, type Page } from "@playwright/test";
import { mkdir, readFile, writeFile, unlink } from "node:fs/promises";
import { randomBytes } from "node:crypto";
import { createServer } from "node:http";
import assert from "node:assert/strict";
const base = "http://localhost:18761";
const api = "http://localhost:18760";
async function main() {
  const root = "../.dev";
  const f = JSON.parse(await readFile(root+"/browser-fixture.json","utf8"));
  const runtime = JSON.parse(await readFile("/Users/codanium/Documents/silicon/silicon-organizations/.dev/runtime.json","utf8"));
  process.env.ORGANIZATIONS_SESSION_KEY = runtime.web_session_secret;
  process.env.ORGANIZATIONS_PUBLIC_URL = base;
  const { seal } = await import("../lib/server/session");
  const sid = randomBytes(32).toString("hex"), expires = Date.now() + 3_600_000;
  const sessions = root+"/sessions"; await mkdir(sessions,{mode:0o700,recursive:true});
  const path = sessions+"/"+sid+".json";
  await writeFile(path,await seal({access_token:f.token,refresh_token:"unused-local-fixture",expires_in:3600,expires_at:expires,refresh_expires_at:expires}),{mode:0o600});
  const cookie = await seal({id:sid,expires});
  const browser = await chromium.launch();
  const external = createServer((_,res)=>{res.setHeader("Content-Type","text/html");res.end("<!doctype html><title>Standalone Interface QA</title>");});
  const imageLoaded = (page:Page) => expect.poll(()=>page.locator('img[src*="/api/orgs/contacts/photos/"]').evaluateAll(imgs=>imgs.some(i=>(i as HTMLImageElement).naturalWidth>0)),{timeout:15000}).toBe(true);
  try {
    await new Promise<void>(resolve=>external.listen(18763,"127.0.0.1",resolve));
    const ext = await browser.newPage();
    await ext.goto("http://127.0.0.1:18763");
    const externalResult = await ext.evaluate(async ({api,token})=>{
      const headers = { Authorization: "Bearer "+token };
      const [me,p]=await Promise.all([fetch(api+"/v1/me",{headers,credentials:"omit"}),fetch(api+"/v1/people?q=rboin",{headers,credentials:"omit"})]);
      const results=await p.json();const photo=await fetch(api+results.items[0].pfp_url,{headers,credentials:"omit"});
      return {account:(await me.json()).account.uuid, statuses:[me.status,p.status,photo.status],photo:photo.headers.get("content-type"),first:results.items[0].uuid};
    },{api,token:f.token});
    assert.deepEqual(externalResult,{account:f.owner,statuses:[200,200,200],photo:"image/png",first:f.peer_uuid});await ext.close();
    console.log("PASS standalone browser reads workspace, ranked suggestions and protected PNG cross-origin");
    for(const mobile of [false,true]){
      const ctx=await browser.newContext({ viewport: mobile?{width:390,height:844}:{width:1280,height:900},isMobile:mobile,hasTouch:mobile });
      await ctx.addCookies([{name:"so_session",value:cookie,url:base,httpOnly:true,sameSite:"Lax"}]);
      const page=await ctx.newPage();page.setDefaultTimeout(15000);
      try{
        await page.goto(base+"/?org="+f.org+"&section=members");
        await page.getByRole("button",{name:"Invite Carbon",exact:true}).click();
        const dialog=page.getByRole("dialog");
        const target=dialog.getByRole("combobox",{name:"Email or c:id"});
        await target.focus();await target.fill("rboin");
        const opts=dialog.getByRole("option");
        await expect(opts).toHaveCount(2);
        await expect(opts.first()).toContainText("Robin from Design");
        if(mobile)await opts.first().tap();else{await target.press("ArrowDown");await target.press("Enter");}
        await expect(target).toHaveValue(f.peer);
        await expect(dialog.getByText("Robin from Design",{exact:true})).toBeVisible();
        await imageLoaded(page);
        await dialog.getByRole("button",{name:"Continue"}).click();
        await dialog.getByRole("button",{name:"Continue"}).click();
        await expect(dialog.getByRole("heading",{name:"Review before you finish"})).toBeVisible();
        await expect(dialog.getByText("Robin from Design",{exact:true})).toBeVisible();
        await imageLoaded(page);
        if(!mobile) {
          await page.goto(base+"/?org="+f.org+"&section=teams");
          const design=page.locator("section").filter({has:page.getByRole("heading",{name:"Design",exact:true})});
          await design.getByRole("button",{name:"Open team"}).click();
          const teamInput=page.getByRole("combobox",{name:"Add an org member"});
          await teamInput.click();await teamInput.fill("founder");await expect(page.getByRole("option").first()).toContainText("founder");
          await teamInput.press("ArrowDown");await teamInput.press("Enter");
          await expect(page.getByRole("button",{name:"Add to team",exact:true})).toBeEnabled();
          await page.goto(base+"/?org="+f.org+"&section=governance");
          const who=page.getByRole("combobox",{name:"Member",exact:true});await who.fill("Scout");
          await page.getByRole("option").filter({hasText:"Scout Robot"}).click();
          await expect(page.getByRole("button",{name:"Invite to become an owner",exact:true})).toBeEnabled();
          await page.goto(base+"/?org="+f.org+"&section=members");
          const managed=page.getByRole("listitem").filter({hasText:"Scout Robot"});
          await managed.getByRole("button",{name:"Manage"}).click();
          const link=page.getByRole("combobox",{name:"Personal Silicon ID"});await link.fill("personal-");
          const option=page.getByRole("option").filter({hasText:"Personal Studio Assistant"}).first();
          await expect(option).toBeVisible();await option.click();
          await expect(link).toHaveValue(/^si:personal-/);
          await expect(page.getByRole("button",{name:"Request account link"})).toBeEnabled();
          console.log("PASS team and ownership selectors enforce eligibility and the Silicon link picker resolves a personal Silicon");
        }
        await page.goto(base+"/?org="+f.org+"&section=contacts");
        await expect(page.getByRole("heading",{name:"Saved contacts"})).toBeVisible();
        await expect(page.getByText("Scout Robot",{exact:true})).toBeVisible();
        const sender=page.getByRole("combobox",{name:"Shared by"});
        await sender.fill("rboin");await page.getByRole("option").filter({hasText:"Robin from Design"}).click();
        await page.getByLabel("Minimum trust").fill("3");
        const shared=page.getByRole("link",{name:"View files in Briefcase"});
        const url=new URL((await shared.getAttribute("href"))!);
        assert.equal(url.origin,"https://briefcase.teamofsilicons.com");assert.equal(url.pathname,"/shared");
        assert.deepEqual(Object.fromEntries(url.searchParams),{from:f.peer_uuid,contacts:"saved",min_trust:"3"});
        if(!mobile){
          const row=page.getByRole("listitem").filter({has:page.getByRole("link",{name:"Files shared by Robin from Design"})});
          await row.getByRole("button",{name:"Edit"}).click();
          await page.getByLabel("Trust level").fill("7");
          await page.getByRole("button",{name:"Save contact"}).click();
          await expect(row).toContainText("Trust 7");
          await page.getByRole("button",{name:"Add contact"}).click();
          const account=page.getByRole("combobox",{name:"Carbon or Silicon"});
          await account.fill("Scout Robot");
          await page.getByRole("option").filter({hasText:"Scout Robot"}).click();
          await page.getByLabel("Trust level").fill("10");
          await page.getByRole("button",{name:"Save contact"}).click();
          await expect(page.getByText("Trust 10",{exact:true})).toBeVisible();
          await sender.fill(f.peer);await sender.press("Tab");
          await imageLoaded(page);
        }
        await page.screenshot({path:root+(mobile?"/contacts-mobile.png":"/contacts-desktop.png")});
        console.log("PASS "+(mobile?"mobile":"desktop")+" fuzzy ranked picker, selected profile photo, review and contact-filtered shared files");
      }catch(error){console.error("Browser page",page.url().replace(/\?.*/,""),(await page.locator("body").innerText()).slice(0,1000));throw error;}
      finally{await ctx.close();}
    }
  }finally{await browser.close();external.close();await unlink(path);}
}
main().catch(e=>{console.error(e);process.exitCode=1;});
