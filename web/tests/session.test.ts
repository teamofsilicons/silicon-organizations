import test, { after, afterEach, before } from "node:test";
import assert from "node:assert/strict";
import { createServer, type Server } from "node:http";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  dynamoStore,
  fileStore,
  type SessionStore,
} from "../lib/server/session-store";

const realFetch = globalThis.fetch;
let directory = "";
let server: Server;
type Item = Record<string, { S?: string; N?: string }>;
const table = new Map<string, Item>();

/** Just enough DynamoDB to hold the store to its conditions; nothing else of the service is imitated. */
before(async () => {
  directory = await mkdtemp(join(tmpdir(), "orgs-sessions-"));
  server = createServer((request, response) => {
    let body = "";
    request.on("data", (chunk) => (body += chunk));
    request.on("end", () => {
      const input = JSON.parse(body);
      const answer = (status: number, value: unknown) => {
        response.writeHead(status, {
          "Content-Type": "application/x-amz-json-1.0",
        });
        response.end(JSON.stringify(value));
      };
      if (String(request.headers["x-amz-target"]).endsWith("GetItem")) {
        assert.equal(input.ConsistentRead, true);
        return answer(200, { Item: table.get(input.Key.pk.S) });
      }
      const old = table.get(input.Item.pk.S);
      const allowed =
        input.ConditionExpression === "attribute_not_exists(pk)"
          ? !old
          : input.ConditionExpression === "#version = :previous" &&
            old?.version?.N === input.ExpressionAttributeValues[":previous"].N;
      if (!allowed)
        return answer(400, {
          __type:
            "com.amazonaws.dynamodb.v20120810#ConditionalCheckFailedException",
        });
      table.set(input.Item.pk.S, input.Item);
      answer(200, {});
    });
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  Object.assign(process.env, {
    AWS_ENDPOINT_URL_DYNAMODB: `http://127.0.0.1:${(server.address() as { port: number }).port}`,
    AWS_ACCESS_KEY_ID: "test",
    AWS_SECRET_ACCESS_KEY: "test",
    ORGANIZATIONS_SESSION_DIR: directory,
    ORGANIZATIONS_SESSION_KEY: Buffer.alloc(32, 9).toString("base64url"),
    SILICON_ORGANIZATIONS_URL: "http://localhost:8661",
    SILICON_ORGANIZATIONS_BACKEND_URL: "https://backend.orgs.example",
    SILICON_ACCOUNTS_BACKEND_URL: "https://backend.accounts.example",
  });
});
after(async () => {
  server.close();
  await rm(directory, { recursive: true, force: true });
});
afterEach(() => {
  globalThis.fetch = realFetch;
});

for (const [name, open] of [
  ["DynamoDB", async () => dynamoStore("sessions", "us-east-2")],
  ["one host", () => fileStore(directory)],
] as [string, () => Promise<SessionStore>][])
  test(`${name}: a change replaces only the version it read`, async () => {
    const store = await open();
    const later = Date.now() + 60_000;
    assert.equal(await store.read("a"), null);
    assert.equal(await store.write("a", null, "first", later), true);
    assert.equal(await store.write("a", null, "again", later), false);
    const together = await Promise.all(
      ["left", "right"].map((value) => store.write("a", 0, value, later)),
    );
    assert.deepEqual(together.sort(), [false, true]);
    assert.equal((await store.read("a"))!.version, 1);
    assert.equal(await store.write("gone", 0, "no row", later), false);
    assert.equal(await store.write("old", null, "x", Date.now() - 5000), true);
    assert.equal(await store.read("old"), null);
  });

async function expiredSession() {
  const session = await import("../lib/server/session");
  const { cookie } = await session.startSession({
    access_token: "access-1",
    refresh_token: "refresh-1",
    expires_in: 1,
  });
  const { id } = (await session.unseal<{ id: string }>(cookie))!;
  return { ...session, id };
}
const renewed = () =>
  Response.json({
    access_token: "access-2",
    refresh_token: "refresh-2",
    expires_in: 1800,
  });

test("servers that refresh together repeat one operation and agree on the result", async () => {
  const { accessTokenFor, id } = await expiredSession();
  const keys = new Set<string>();
  globalThis.fetch = async (url, init) => {
    assert.equal(url, "https://backend.orgs.example/v1/auth/refresh");
    keys.add(new Headers(init!.headers).get("Idempotency-Key")!);
    await new Promise((done) => setTimeout(done, 10));
    return renewed();
  };
  const tokens = await Promise.all(
    Array.from({ length: 5 }, () => accessTokenFor(id)),
  );
  assert.deepEqual(new Set(tokens), new Set(["access-2"]));
  assert.equal(keys.size, 1);
});
test("a failed exchange keeps the session and retries the same operation", async () => {
  const { accessTokenFor, id } = await expiredSession();
  const keys: string[] = [];
  globalThis.fetch = async (_url, init) => {
    keys.push(new Headers(init!.headers).get("Idempotency-Key")!);
    return keys.length === 1
      ? new Response("bad gateway", { status: 502 })
      : renewed();
  };
  await assert.rejects(accessTokenFor(id));
  assert.equal(await accessTokenFor(id), "access-2");
  assert.equal(keys[0], keys[1]);
});
test("a late refresh cannot bring back a session that signed out", async () => {
  const { accessTokenFor, endSession, id } = await expiredSession();
  globalThis.fetch = async () => {
    await endSession(id);
    return renewed();
  };
  assert.equal(await accessTokenFor(id), null);
  assert.equal(await accessTokenFor(id), null);
});
test("a refused refresh ends the session for good", async () => {
  const { accessTokenFor, id } = await expiredSession();
  globalThis.fetch = async () =>
    Response.json({ error: { code: "invalid_grant" } }, { status: 401 });
  assert.equal(await accessTokenFor(id), null);
  globalThis.fetch = async () => assert.fail("nothing left to refresh");
  assert.equal(await accessTokenFor(id), null);
});
test("another Accounts or Organizations backend never receives these tokens", async () => {
  const { accessTokenFor, id } = await expiredSession();
  globalThis.fetch = async () => assert.fail("no token leaves the site");
  for (const name of [
    "SILICON_ACCOUNTS_BACKEND_URL",
    "SILICON_ORGANIZATIONS_BACKEND_URL",
  ]) {
    const before = process.env[name];
    process.env[name] = "https://backend.other.example";
    assert.equal(await accessTokenFor(id), null);
    process.env[name] = before;
  }
});
