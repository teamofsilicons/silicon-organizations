import test from "node:test";
import assert from "node:assert/strict";
import { api, ApiError } from "../lib/api";
import { setBackend } from "../lib/backend";

test("a page calls the backend itself, with its sign-in and the key of the change", async (t) => {
  setBackend("https://backend.orgs.example");
  const sent = t.mock.method(globalThis, "fetch", async () =>
    Response.json({ done: true }),
  );
  await api("/orgs/a/actions", { method: "POST", body: { a: 1 }, key: "once" });
  const [url, init] = sent.mock.calls[0]!.arguments as unknown as [
    string,
    RequestInit,
  ];
  assert.equal(url, "https://backend.orgs.example/v1/orgs/a/actions");
  assert.equal(init.credentials, "include");
  const headers = new Headers(init.headers);
  assert.equal(headers.get("Idempotency-Key"), "once");
  assert.equal(headers.get("Content-Type"), "application/json");
});
test("a backend that cannot be reached reads as a passing problem", async (t) => {
  t.mock.method(globalThis, "fetch", async () => {
    throw new TypeError("Failed to fetch");
  });
  await assert.rejects(
    api("/me"),
    (error) => error instanceof ApiError && error.status === 503,
  );
  t.mock.method(globalThis, "fetch", async () => {
    throw new DOMException("Stopped", "AbortError");
  });
  await assert.rejects(api("/me"), { name: "AbortError" });
});
