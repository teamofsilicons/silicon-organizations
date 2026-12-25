import { chromium } from "@playwright/test";
import assert from "node:assert/strict";
const source=[];for await(const chunk of process.stdin)source.push(chunk);
const {token,uuid,photos}=JSON.parse(Buffer.concat(source).toString());
const origin="https://organizations.teamofsilicons.com";
const browser=await chromium.launch();
try{
  const page=await browser.newPage({viewport:{width:390,height:844}});
  const response=await page.goto(origin+"/docs/interfaces",{waitUntil:"domcontentloaded"});
  assert.equal(response.status(),200);
  await page.getByRole("heading",{name:"Build an Interface with Silicon Organizations",exact:true}).waitFor();
  await page.getByRole("heading",{name:"Report an integration problem",exact:true}).waitFor();
  assert.equal(await page.getByRole("link",{name:"Download the OpenAPI contract"}).getAttribute("href"),"/v1/openapi.json");
  await page.route("http://127.0.0.1:18769/**",r=>r.fulfill({contentType:"text/html",body:"<!doctype html><title>Interface API verification</title>"}));
  await page.goto("http://127.0.0.1:18769");
  const result=await page.evaluate(async ({origin,token})=>{
    const init={headers:{Authorization:"Bearer "+token},credentials:"omit",cache:"no-store"};
    const [res,people]=await Promise.all([fetch(origin+"/v1/me",init),fetch(origin+"/v1/people?limit=1",init)]);
    return {statuses:[res.status,people.status],uuid:(await res.json()).account.uuid,rows:Array.isArray((await people.json()).items)};
  },{origin,token});
  assert.deepEqual(result,{statuses:[200,200],uuid,rows:true});
  const loaded=await page.evaluate(async ({photos,origin,token})=>{
    return await Promise.all(photos.map(async path=>{
      const target=new URL(path,origin);
      let source=target.href;
      let blob;
      if(target.origin===origin && target.pathname.startsWith("/v1/contacts/photos/")){
        const r=await fetch(source,{headers:{Authorization:"Bearer "+token},credentials:"omit"});
        if(!r.ok)return false;
        blob=URL.createObjectURL(await r.blob());source=blob;
      }else if(target.protocol!=="https:" || target.username || target.password)return false;
      const img=new Image();img.referrerPolicy="no-referrer";img.src=source;
      try{await img.decode();return img.naturalWidth>0;}finally{if(blob)URL.revokeObjectURL(blob);}
    }));
  },{photos,origin,token});
  assert.deepEqual(loaded,[true,true]);
  console.log("PASS live mobile guide, cross-origin authenticated Interface calls and rendered Carbon and Silicon photos");
}finally{await browser.close();}
