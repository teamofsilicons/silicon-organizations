import test from "node:test";
import assert from "node:assert/strict";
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
    source: (url) => {
      assert.equal(url, "/api/orgs/orgs/example/events");
      const source = new Source(); sources.push(source); return source;
    } });
  return { sources, stop, counts: () => ({refreshed, closed, switched}) };
}
const ready = { session_id: "recv_1", org_id: "example", account_uuid: "work-1" };

test("fresh sessions resync and duplicate hints are coalesced", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval"] });
  const run = setup(); t.after(run.stop);
  run.sources[0].emit("ready", ready);
  run.sources[0].emit("refresh"); run.sources[0].emit("refresh");
  t.mock.timers.tick(150);
  assert.equal(run.counts().refreshed, 1);
  t.mock.timers.tick(30000);
  assert.equal(run.counts().refreshed, 1);
});
test("reconnect gets a new session, ignores old events, and cleanup prevents reconnect", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval"] });
  const run = setup(); t.after(run.stop);
  run.sources[0].emit("ready", ready); t.mock.timers.tick(150);
  run.sources[0].emit("error"); t.mock.timers.tick(1300);
  assert.equal(run.sources.length, 2);
  assert.ok(run.sources[0].closed);
  run.sources[0].emit("closed");
  assert.equal(run.counts().closed, 0);
  run.sources[1].emit("ready", {...ready, session_id:"recv_2"});
  t.mock.timers.tick(150);
  assert.equal(run.counts().refreshed, 2);
  run.sources[1].emit("error"); run.stop(); t.mock.timers.tick(60000);
  assert.equal(run.sources.length, 2);
});
test("revocation and account switches stop without reusing cached authority", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval"] });
  const first = setup(); t.after(first.stop);
  first.sources[0].emit("closed");
  t.mock.timers.tick(60000);
  assert.deepEqual(first.counts(), {refreshed:0, closed:1, switched:0});
  assert.equal(first.sources.length, 1);
  const second = setup(); t.after(second.stop);
  second.sources[0].emit("ready", {...ready, account_uuid:"other-account"});
  t.mock.timers.tick(60000);
  assert.deepEqual(second.counts(), {refreshed:0, closed:0, switched:1});
  assert.equal(second.sources.length, 1);
});
test("disconnected views fall back to ordinary reads", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval"] });
  const run = setup(); t.after(run.stop);
  t.mock.timers.tick(30000); t.mock.timers.tick(150);
  assert.equal(run.counts().refreshed, 1);
});
