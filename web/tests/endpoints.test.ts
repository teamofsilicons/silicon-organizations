import test, { afterEach } from "node:test";
import assert from "node:assert/strict";
import * as endpoints from "../lib/server/endpoints";

const environment = { ...process.env };
const realFetch = globalThis.fetch;
afterEach(() => {
  process.env = { ...environment };
  globalThis.fetch = realFetch;
});
const set = (values: Record<string, string>) =>
  Object.assign(process.env, values);

test("each address comes from the running environment", () => {
  set({ NODE_ENV: "production" });
  assert.equal(
    endpoints.organizationsBackend(),
    "https://backend.organizations.teamofsilicons.com",
  );
  set({ SILICON_ORGANIZATIONS_BACKEND_URL: "https://backend.orgs.example/" });
  assert.equal(
    endpoints.organizationsBackend(),
    "https://backend.orgs.example",
  );
});
test("tokens never travel over plain HTTP to another machine", () => {
  for (const value of [
    "http://backend.orgs.example",
    "http://localhost.example",
    "backend.orgs.example",
    "https://user:secret@orgs.example",
  ]) {
    set({ SILICON_ORGANIZATIONS_BACKEND_URL: value });
    assert.throws(
      () => endpoints.organizationsBackend(),
      /SILICON_ORGANIZATIONS_BACKEND_URL must be an HTTPS address/,
    );
  }
});
test("a company with its own Accounts sets only the backend", async () => {
  set({ NODE_ENV: "production" });
  globalThis.fetch = async () => assert.fail("the hosted pages are known");
  assert.equal(
    await endpoints.accountsPages(),
    "https://accounts.teamofsilicons.com",
  );
  set({ SILICON_ACCOUNTS_BACKEND_URL: "https://backend.accounts.example" });
  let asked = "";
  globalThis.fetch = async (url) => {
    asked = String(url);
    return Response.json({
      issuer: "https://a-name-not-an-address.example",
      authorization_endpoint: "https://accounts.example/authorize",
    });
  };
  assert.equal(await endpoints.accountsPages(), "https://accounts.example");
  assert.equal(
    asked,
    "https://backend.accounts.example/.well-known/openid-configuration",
  );
  set({ SILICON_ACCOUNTS_BACKEND_URL: "https://backend.other.example" });
  globalThis.fetch = async () => new Response(null, { status: 502 });
  await assert.rejects(endpoints.accountsPages());
  set({ SILICON_ACCOUNTS_URL: "https://accounts.set.example" });
  assert.equal(await endpoints.accountsPages(), "https://accounts.set.example");
});
