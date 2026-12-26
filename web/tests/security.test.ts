import test from "node:test";
import assert from "node:assert/strict";
import { safeReturn, sameOrigin } from "../lib/server/config";
import {
  refreshDeadline,
  refreshFailureIsFinal,
} from "../lib/server/refresh-policy";

test("sign-in return paths cannot leave this site", () => {
  for (const value of [
    "https://evil.example/",
    "//evil.example/",
    "/\n/evil.example/",
    "/\t/evil.example/",
    "/\\evil.example/",
    "javascript:alert(1)",
    null,
  ])
    assert.equal(safeReturn(value), "/");
  assert.equal(safeReturn("/?org=example"), "/?org=example");
});
test("mutating BFF actions require the configured exact origin", () => {
  process.env.SILICON_ORGANIZATIONS_URL = "http://localhost:8661";
  assert.equal(
    sameOrigin(
      new Request("http://localhost:8661", {
        headers: { origin: "http://localhost:8661" },
      }),
    ),
    true,
  );
  for (const origin of [
    "https://evil.example",
    "http://localhost:8661.evil.example",
    "null",
  ])
    assert.equal(
      sameOrigin(new Request("http://localhost:8661", { headers: { origin } })),
      false,
    );
  assert.equal(sameOrigin(new Request("http://localhost:8661")), false);
});
test("temporary and malformed refresh failures preserve the session", () => {
  for (const value of [
    null,
    { error: "temporarily_unavailable" },
    { error: { code: "invalid_request" } },
    { error: { code: "accounts_request_failed" } },
    { error: { message: "Network failed" } },
  ])
    assert.equal(refreshFailureIsFinal(value), false);
  for (const value of [
    { error: "invalid_grant" },
    { error: { code: "refresh_token_expired" } },
    { error: { code: "account_deleted" } },
  ])
    assert.equal(refreshFailureIsFinal(value), true);
});
test("refresh respects the original and earlier token expiry", () => {
  const original = Date.parse("2026-12-01T00:00:00Z");
  assert.equal(refreshDeadline(original, "2027-01-01T00:00:00Z"), original);
  assert.equal(refreshDeadline(original, null), original);
  assert.equal(refreshDeadline(original, "invalid"), original);
  assert.equal(
    refreshDeadline(original, "2026-11-15T00:00:00Z"),
    Date.parse("2026-11-15T00:00:00Z"),
  );
});
test("server session ciphertext is authenticated and opaque", async () => {
  process.env.ORGANIZATIONS_SESSION_KEY = Buffer.alloc(32, 17).toString(
    "base64url",
  );
  const { seal, unseal } = await import("../lib/server/session");
  const data = { access_token: "fake-local-test-token", account: "qa" };
  const sealed = await seal(data);
  assert.ok(!sealed.includes(data.access_token));
  assert.deepEqual(await unseal(sealed), data);
  const bytes = Buffer.from(sealed, "base64url");
  bytes[30] ^= 1;
  assert.equal(await unseal(bytes.toString("base64url")), null);
  assert.equal(await unseal("invalid"), null);
});
