#!/usr/bin/env python3
"""Real local Accounts + Organizations + Ting 0.4 receiver isolation checks.

Uses only synthetic local identities. Keeps credentials in private .dev files,
and records sanitized results. Start the isolated stack from docs/development.md.
"""
import http.client
import importlib.util
import json
import os
from pathlib import Path
import queue
import signal
import socket
import subprocess
import threading
import time
import uuid

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("acceptance", ROOT / "scripts/acceptance-api.py")
a = importlib.util.module_from_spec(spec)
spec.loader.exec_module(a)
RESULTS = []


def check(name, condition=True):
    assert condition, name
    RESULTS.append({"check": name, "passed": True})
    print("PASS", name, flush=True)


class Stream:
    def __init__(self, org, token):
        self.events = queue.Queue()
        self.connection = http.client.HTTPConnection("localhost", 8660, timeout=45)
        self.connection.request("GET", f"/v1/orgs/{org}/events", headers={"Authorization": "Bearer " + token})
        self.response = self.connection.getresponse()
        assert self.response.status == 200, f"Stream HTTP {self.response.status}"
        self.stopped = False
        self.thread = threading.Thread(target=self.read, daemon=True)
        self.thread.start()
        self.ready = self.wait("ready")

    def read(self):
        event, data = "", []
        try:
            while not self.stopped:
                line = self.response.readline().decode().rstrip("\r\n")
                if not line:
                    if data:
                        self.events.put((event, json.loads("\n".join(data))))
                    event, data = "", []
                    if self.response.isclosed():
                        break
                elif line.startswith("event:"):
                    event = line[6:].strip()
                elif line.startswith("data:"):
                    data.append(line[5:].strip())
        except (OSError, ValueError, http.client.HTTPException):
            pass

    def wait(self, expected, timeout=15):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            event, data = self.events.get(timeout=max(.01, end-time.monotonic()))
            if event == expected:
                return data
            assert event not in ("closed", "unavailable"), f"Stream ended with {event}"
        raise AssertionError(f"No {expected} event")

    def drain(self):
        items = []
        while not self.events.empty():
            items.append(self.events.get_nowait())
        return items

    def close(self):
        self.stopped = True
        if self.connection.sock:
            self.connection.sock.shutdown(socket.SHUT_RDWR)
        self.thread.join(timeout=2)
        self.connection.close()


def create_org(personal, direct, name):
    org = "qa-live-" + uuid.uuid4().hex[:8]
    a.ok(a.O, "/v1/orgs", {"org_id":org,"name":name,"handle":"founder"}, personal["access_token"])
    linked = a.ok(a.A, "/v1/me/linked-accounts", token=direct["access_token"])
    work = next(x for x in linked["accounts"] if (x.get("org") or {}).get("org_id") == org)
    return org, a.app_login(direct["access_token"], work["uuid"])


def run():
    direct = a.login_carbon("orgs-fixture@example.test")
    personal = a.app_login(direct["access_token"])
    org, founder = create_org(personal, direct, "Live Session Acceptance")
    other_org, other = create_org(personal, direct, "Isolated Other Organization")
    owner = founder["access_token"]
    bots = []
    for handle in ("alpha", "bravo", "member"):
        result = a.action(org, owner, "silicon_create", handle=handle, display_name=handle.title())
        stk = result.get("stk") or result.get("account", {}).get("stk")
        bot = a.ok(a.A, "/v1/silicons/login", {"id":f"si:{handle}.{org}","stk":stk})
        tokens = a.app_login(bot["access_token"])
        account = a.ok(a.O, "/v1/me", token=tokens["access_token"])["account"]
        bots.append({"direct":bot,"tokens":tokens,"account":account})
        if handle != "member":
            a.action(org, owner, "owner_offer", member=account["uuid"])
            detail = a.ok(a.O, f"/v1/orgs/{org}", token=tokens["access_token"])
            offer = next(o["id"] for o in detail["owner_offers"] if o["member"] == account["uuid"] and o["status"] == "pending")
            a.action(org, tokens["access_token"], "owner_accept", offer=offer)
    target, _, member = bots
    # Keep fresh local browser/CLI fixtures private, never in receipts or output.
    a.private_state(ROOT/".dev/session-acceptance-state.json", {"org":org,"founder":founder,"personal":personal,"bots":bots,"other_org":other_org,"other":other})
    for token in (personal["access_token"], other["access_token"]):
        status, _ = a.request(a.O, f"/v1/orgs/{org}/events", token=token)
        check("personal or other-org identity cannot open this receiver", status == 403)
    streams = []
    try:
        first = Stream(org, owner); streams.append(first)
        second = Stream(org, owner); streams.append(second)
        hidden = Stream(org, target["tokens"]["access_token"]); streams.append(hidden)
        restricted = Stream(org, member["tokens"]["access_token"]); streams.append(restricted)
        separate = Stream(other_org, other["access_token"]); streams.append(separate)
        check("each simultaneous view owns a different Ting receiver", len({s.ready["session_id"] for s in streams}) == len(streams))
        # Let Accounts finish importing the fixture sign-in/profile events.
        time.sleep(4)
        for s in streams: s.drain()
        a.action(org, owner, "team_create", name="Session Team", description="Local acceptance")
        for s in (first, second, hidden):
            check("authorized views receive empty targeted refreshes", s.wait("refresh") == {})
        time.sleep(1)
        check("another org and a member outside the team receive no hint", not separate.drain() and not restricted.drain())
        time.sleep(2)
        for s in streams: s.drain()
        a.action(org, owner, "vote_start", member=target["account"]["uuid"], also_remove=False)
        first.wait("refresh"); second.wait("refresh")
        time.sleep(2)
        check("open removal vote produces no hint to its target or unrelated member", not hidden.drain() and not restricted.drain())
        previous = second.ready["session_id"]
        second.close(); streams.remove(second)
        second = Stream(org, owner); streams.append(second)
        check("reconnect creates a new receiver and an explicit resync event", second.ready["session_id"] != previous)
        a.action(org, owner, "admin_set", member=member["account"]["uuid"], admin=True)
        restricted.wait("refresh")
        check("permission changes refresh the member's authorized view")
        # Verify the durable role notification still reaches the work inbox and
        # has no receiver constraint, even while multiple live views exist.
        slt = a.ok(a.A, "/v1/me/short-lived-tokens", {"app_id":"ting"}, member["direct"]["access_token"])
        ting = a.ok("http://localhost:8662", "/v1/session", {"slt":slt["slt"]})
        found = None
        for _ in range(30):
            inbox = a.ok("http://localhost:8662", "/v1/inbox?app_id=silicon-organizations", token=ting["session_token"])
            for item in inbox["items"]:
                if item["type"] == "silicon-organizations.roleChanged":
                    found = a.ok("http://localhost:8662", f"/v1/inbox/{item['id']}", token=ting["session_token"])
                    break
            if found: break
            time.sleep(1)
        check("Ting 0.4 accepts durable account-wide role notifications", found is not None and found.get("session_id") is None)
        # Revoke one app session without logging out or interrupting another.
        fresh = a.app_login(direct["access_token"], first.ready["account_uuid"])
        revocable = Stream(org, fresh["access_token"]); streams.append(revocable)
        a.ok(a.O, "/v1/auth/logout", {}, fresh["access_token"])
        check("revoked app session closes its receiver", revocable.wait("closed", 30) == {})
        a.action(org, owner, "team_create", name="Still Connected")
        first.wait("refresh")
        check("revoking one sign-in leaves other active receivers working")
        a.action(org, owner, "member_remove", member=member["account"]["uuid"])
        check("removing a member closes its receiver", restricted.wait("closed", 30) == {})
        # The published client/CLI must really consume the streamed events.
        home = ROOT / ".dev/live-cli-home"
        (home/".organizations").mkdir(parents=True, exist_ok=True, mode=0o700)
        a.private_state(home/".organizations/session.json", {**founder,"server_url":a.O,"expires_at":int(time.time())+founder["expires_in"]})
        proc = subprocess.Popen([str(ROOT/"target/debug/silicon-organizations"),"--home",str(home),"--organizations-backend-url",a.O,"listen",org,"--json"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        try:
            event = json.loads(proc.stdout.readline())
            check("CLI/Rust client opens a real Ting-backed stream", event["event"] == "ready")
            a.action(org, owner, "team_create", name="CLI Refresh")
            event = json.loads(proc.stdout.readline())
            check("CLI/Rust client receives live refreshes", event == {"event":"refresh","data":{}})
        finally:
            proc.send_signal(signal.SIGINT)
            proc.wait(timeout=10)
        check("Ctrl-C closes the CLI listener cleanly", proc.returncode == 0)
    finally:
        for stream in streams: stream.close()
    receipt = {"environment":"isolated local real Accounts/Organizations/Ting 0.4", "checks":RESULTS, "production_tested":False}
    (ROOT/"docs/evidence/receiver-sessions.json").write_text(json.dumps(receipt, indent=2)+"\n")


if __name__ == "__main__":
    run()
