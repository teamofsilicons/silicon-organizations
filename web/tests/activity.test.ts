import test from "node:test";
import assert from "node:assert/strict";
import { byDay, eventName } from "../lib/activity";

test("events are named in words", () => {
  assert.equal(eventName("invite.sent"), "Invite sent");
  assert.equal(eventName("account.signin"), "Signed in");
  assert.equal(eventName("silicon.stk_rotated"), "Silicon STK rotated");
});
test("events are grouped by local day, in the order they came", () => {
  const now = new Date(2026, 2, 1, 9);
  const at = (day: number, hour: number) => ({
    occurred_at: new Date(2026, 2, day, hour).getTime() / 1000,
  });
  const days = byDay([at(1, 8), at(1, 0), at(0, 23), at(-1, 12)], now);
  assert.deepEqual(
    days.map((d) => [d.label, d.events.length]).slice(0, 2),
    [
      ["Today", 2],
      ["Yesterday", 1],
    ],
  );
  assert.equal(days.length, 3);
});
