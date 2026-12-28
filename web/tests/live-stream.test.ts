import test from "node:test";
import assert from "node:assert/strict";
import { setBackend } from "../lib/backend";
import { startLiveStream, type LiveSource } from "../lib/live-stream";

class Source implements LiveSource {
  listeners = new Map<string, (event: MessageEvent) => void>();
  closed = false;
  addEventListener(type: string, listener: (event: MessageEvent) => void) { this.listeners.set(type, listener); }
  close() { this.closed = true; }
  emit(type: string, data: unknown = {}) { this.listeners.get(type)?.({ data: JSON.stringify(data) } as MessageEvent); }
}
function setup() {
  const sources: Source[] = [];
  let refreshed = 0, closed = 0, switched = 0;
  const stop = startLiveStream({ org: "example", account: "work-1",
    refresh: () => refreshed++, closed: () => closed++, accountChanged: () => switched++,
    source: async (org) => {
      assert.equal(org, "example");
      const source = new Source(); sources.push(source); return source;
    } });
  return { sources, stop, counts: () => ({refreshed, closed, switched}) };
}
/** Let the stream's address arrive; the timers in these tests are mocked. */
const opened = () => new Promise((resolve) => setImmediate(resolve));
const ready = { session_id: "recv_1", org_id: "example", account_uuid: "work-1" };

test("fresh sessions resync and duplicate hints are coalesced", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval"] });
  const run = setup(); t.after(run.stop); await opened();
  run.sources[0].emit("ready", ready);
  run.sources[0].emit("refresh"); run.sources[0].emit("refresh");
  t.mock.timers.tick(150);
  assert.equal(run.counts().refreshed, 1);
  t.mock.timers.tick(30000);
  assert.equal(run.counts().refreshed, 1);
});
test("reconnect gets a new session, ignores old events, and cleanup prevents reconnect", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval"] });
  const run = setup(); t.after(run.stop); await opened();
  run.sources[0].emit("ready", ready); t.mock.timers.tick(150);
  run.sources[0].emit("error"); t.mock.timers.tick(1300); await opened();
  assert.equal(run.sources.length, 2);
  assert.ok(run.sources[0].closed);
  run.sources[0].emit("closed");
  assert.equal(run.counts().closed, 0);
  run.sources[1].emit("ready", {...ready, session_id:"recv_2"});
  t.mock.timers.tick(150);
  assert.equal(run.counts().refreshed, 2);
  run.sources[1].emit("error"); run.stop(); t.mock.timers.tick(60000); await opened();
  assert.equal(run.sources.length, 2);
});
test("viewers sent away together come back spread out, and wait longer each time", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval"] });
  const random = t.mock.method(Math, "random", () => 0);
  const waits = async (value: number) => {
    random.mock.mockImplementation(() => value);
    const run = setup(); await opened();
    const found: number[] = [];
    for (let i = 0; i < 4; i++) {
      run.sources[i].emit("ready", ready);
      run.sources[i].emit("reconnect");
      let waited = 0;
      while (run.sources.length === i + 1) { t.mock.timers.tick(50); waited += 50; await opened(); }
      found.push(waited);
    }
    run.stop();
    return found;
  };
  assert.deepEqual(await waits(0), [250, 2000, 4000, 8000]);
  assert.deepEqual(await waits(1), [3000, 2500, 5000, 10000]);
});
test("revocation and account switches stop without reusing cached authority", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval"] });
  const first = setup(); t.after(first.stop); await opened();
  first.sources[0].emit("closed");
  t.mock.timers.tick(60000);
  assert.deepEqual(first.counts(), {refreshed:0, closed:1, switched:0});
  assert.equal(first.sources.length, 1);
  const second = setup(); t.after(second.stop); await opened();
  second.sources[0].emit("ready", {...ready, account_uuid:"other-account"});
  t.mock.timers.tick(60000);
  assert.deepEqual(second.counts(), {refreshed:0, closed:0, switched:1});
  assert.equal(second.sources.length, 1);
});
test("disconnected views fall back to ordinary reads", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval"] });
  const run = setup(); t.after(run.stop); await opened();
  t.mock.timers.tick(30000); t.mock.timers.tick(150);
  assert.equal(run.counts().refreshed, 1);
});
test("a page asks the backend for the address with its sign-in, then listens there", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval"] });
  const real = { fetch: globalThis.fetch, EventSource: globalThis.EventSource };
  t.after(() => Object.assign(globalThis, real));
  setBackend("https://backend.orgs.example");
  const asked: string[] = [], listened: string[] = [];
  let status = 503;
  const url = "https://backend.orgs.example/v1/orgs/example/events?ticket=once";
  Object.assign(globalThis, {
    fetch: async (path: string, init: RequestInit) => {
      asked.push(`${init.method} ${path} ${init.credentials}`);
      return Response.json({ url }, { status });
    },
    EventSource: class extends Source {
      constructor(address: string) { super(); listened.push(address); }
    },
  });
  const stop = startLiveStream({ org: "example", account: "work-1",
    refresh: () => {}, closed: () => {}, accountChanged: () => {} });
  t.after(stop);
  for (let i = 0; i < 4; i++) await opened();
  assert.deepEqual(listened, []);
  status = 201;
  t.mock.timers.tick(1300);
  for (let i = 0; i < 4; i++) await opened();
  assert.deepEqual(asked, Array(2).fill("POST https://backend.orgs.example/v1/orgs/example/events/tickets include"));
  assert.deepEqual(listened, [url]);
});
