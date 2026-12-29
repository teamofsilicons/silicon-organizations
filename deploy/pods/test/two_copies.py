#!/usr/bin/env python3
"""The checks of ../two-copies.sh, one phase per start. What the phases share is kept in /tmp."""
import http.client
import json
import pickle
import socket
import sys
import threading
import time
import uuid
from pathlib import Path

import lib
from api import png, upload
from lib import COPIES, DATABASE, RESULT, Database, Live, Org, at_once, call, carbon, check, good, near, received, sign_in, unique, until

STATE, POINTS = Path("/tmp/state"), Path("/tmp/points.json")
TITLES = {"start": "The container: read-only, not root, 128 MB, only its own address", "1": "What one copy saves, the other reads at once",
          "2": "A change through one copy reaches live views on the other", "3": "Work that nobody asked for happens once",
          "4": "A copy that is stopped loses nothing", "5": "After a restart with nothing kept, everything is there"}


def reads_of_events(seconds):
    """How often Accounts is asked for its event list, per minute. Only an older image does that: they are pushed."""
    last = near("received")["last"]
    time.sleep(seconds)
    return len(received("accounts", "/v1/internal/organizations/events", last)) * 60 / seconds


def alone():
    """Only copy 1 runs."""
    until(lambda: near("state")["types"], 60)
    rate = reads_of_events(30)
    print(f"  One copy asks Accounts for events {rate:.0f} times a minute")
    STATE.write_bytes(pickle.dumps({"rate": rate}))


def point_1():
    one, two = 0, 1
    started = time.time()
    founder = carbon("founder")
    account = near("account", kind="carbon", name=unique("signs-in"))
    person = sign_in(account["uuid"], copy=one)
    check("a sign-in through copy 1 counts on copy 2", call("GET", "/v1/me", person, copy=two).status == 200)
    wrong, slowest = [], 0
    org = Org("both", founder)
    for turn in range(25):
        writes, reads = turn % 2, (turn + 1) % 2
        name = f"Name {turn}"
        good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"name": name}, copy=writes))
        begin = time.time()
        read = org.view(org.owner, copy=reads)["org"]["name"]
        slowest = max(slowest, time.time() - begin)
        if read != name:
            wrong.append((turn, read))
    check(f"25 changes, each read at once from the other copy (slowest read {slowest * 1000:.0f} ms)", not wrong, wrong)
    logo = good(upload(org.owner, png(64, 64), copy=one))
    check("a picture uploaded to copy 1 is served by copy 2", call("GET", f"/v1/logos/{logo['id']}", copy=two).raw.startswith(b"\x89PNG"))
    good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"logo_id": logo["id"]}, copy=two))
    key = str(uuid.uuid4())
    first = org.act(org.owner, "team_create", key=key, copy=one, name="Once")
    check("the same key on both copies does it once", org.act(org.owner, "team_create", key=key, copy=two, name="Once").json == first.json)
    names = at_once(20, lambda i: org.act(org.owner, "team_create", copy=i % 2, name=f"Team {i}"))
    teams = org.view(org.owner, copy=one)["teams"]
    check("20 teams made at the same moment through both copies are all there", [getattr(a, "status", a) for a in names] == [200] * 20 and len(teams) == 21, [getattr(a, "status", a) for a in names])
    good(call("POST", "/v1/auth/logout", person, {}, copy=two))
    check("signed out through copy 2, copy 1 refuses at once", call("GET", "/v1/me", person, copy=one).status == 401)
    print(f"  ({time.time() - started:.1f} s)")
    keep(org=org, logo=logo["id"], key=key, first=first.json)


def point_2():
    org = kept()["org"]
    member = org.join("viewer")
    views = [Live(org.id, member, copy=c) for c in (0, 0, 1)]
    check("live views are open on both copies", all(v.wait("ready") for v in views))
    time.sleep(1.5)
    delays = []
    for turn in range(6):
        started = time.time()
        good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"name": f"Seen {turn}"}, copy=1 - turn % 2))
        for view in views:
            hint = view.wait("refresh", 10, started)
            delays.append(hint[2] - started if hint else None)
        time.sleep(1.5)
    told = [d for d in delays if d is not None]
    check(f"6 changes reach all 3 views, on both copies (slowest after {max(told, default=0):.2f} s)", None not in delays, delays)
    check("and not only by the check every 20 seconds", told and max(told) < 5, delays)
    for view in views:
        view.close()
    keep(member=member)


def point_3():
    state, db = kept(), Database(DATABASE)
    org, last = state["org"], near("delivered")["last"]
    rate = reads_of_events(30)
    check(f"two copies ask Accounts for events not more often: {rate:.0f} a minute, one copy {state['rate']:.0f}", rate <= state["rate"] * 1.15 + 2)
    names, started, call_number = [unique("mail") for _ in range(30)], time.time(), near("received")["last"]
    near("rule", service="accounts", path="/mail$", status=503, times=9)
    near("rule", service="accounts", path="/mail$", lose=True, times=2)
    answers = at_once(30, lambda i: org.act(org.owner, "invite", copy=i % 2, target=f"{names[i]}@example.test", handle=names[i]))
    check("30 invitations at once through both copies", [getattr(a, "status", a) for a in answers] == [200] * 30, [a for a in answers if getattr(a, "status", 0) != 200][:3])

    def mails():
        return [d for d in near("delivered", after=last)["items"] if any(f"{n}@example.test" in d.get("to", []) for n in names)]
    until(lambda: len(mails()) >= 30, 60)
    took = time.time() - started
    lib.quiet(db)
    time.sleep(3)
    check(f"each of the 30 mails is sent once, though 11 tries failed (after {took:.0f} s)", len(mails()) == 30 and len({m['key'] for m in mails()}) == 30, len(mails()))
    calls = [c for c in received("accounts", "/mail", call_number) if c["status"] == 202 and not c["lost"]]
    sources = {c["source"] for c in calls}
    check("no mail was accepted twice", not [c for c in calls if c["replayed"] and not any(x["key"] == c["key"] and x["lost"] for x in received("accounts", "/mail", call_number))], len(calls))
    print(f"        {len(sources)} of 2 copies sent mails")
    owners = [org.owner] + [org.new_owner(n) for n in ("ona", "pam", "target")]
    vote = org.do(owners[0], "vote_start", member=owners[3].uuid)["vote"]
    lib.quiet(db)
    before = near("delivered")["last"]
    db.rows("UPDATE organizations SET state=jsonb_set(state,ARRAY['votes',?,'expires_at'],to_jsonb(?::bigint)) WHERE org_id=?", vote, int(time.time()) - 1, org.id)
    started = time.time()
    ended = until(lambda: next(v["status"] for v in org.view(owners[0])["votes"] if v["id"] == vote) == "failed", 20)
    took = time.time() - started
    time.sleep(8)
    entries = [e for e in org.logs(owners[0], kind="vote.failed") if e["data"].get("vote") == vote]
    check(f"an ended vote is counted once (after {took:.0f} s)", ended and len(entries) == 1, entries)
    told = [(d["by"], d["to_uuid"]) for d in near("delivered", after=before)["items"] if vote in str(d)]
    check("each of its three voters is told once by Ting", sorted(u for by, u in told if by == "ting") == sorted(o.uuid for o in owners[:3]), told)
    account = state["member"]
    near("event", uuid=account.uuid, kind="account.photo")
    until(lambda: any(account.uuid in str(e) for e in org.logs(org.owner, order="desc", limit=5)), 15)
    time.sleep(5)
    entries = [e for e in org.logs(org.owner) if e["kind"] == "account.photo"]
    check("an event from Accounts is taken over once", len(entries) == 1, entries)
    keep(org=org)


class Steady:
    """Requests that never pause, spread over both copies as a load balancer would."""

    def __init__(self, org, member):
        self.org, self.member, self.open, self.stop = org, member, [True, True], False
        self.sent, self.wrong, self.slowest, self.lock = [0, 0], [], 0, threading.Lock()
        self.threads = [threading.Thread(target=self.work, args=(i,)) for i in range(8)]
        self.threads.append(threading.Thread(target=self.probe))
        for thread in self.threads:
            thread.start()

    def probe(self):
        """Asks copy 1 every second if it is ready, and then sends it nothing more."""
        while not self.stop and self.open[0]:
            try:
                ready = call("GET", "/readyz", copy=0, timeout=2).status == 200
            except OSError:
                ready = False
            if not ready:
                self.open[0], self.not_ready = False, time.time()
            time.sleep(1)

    not_ready = None

    def work(self, index):
        """Half of the workers keep their connection open, as a load balancer does."""
        turn, connections = index, {}
        while not self.stop:
            turn += 1
            copy = turn % 2 if self.open[0] else 1
            reuse = index % 2 == 0
            connection = connections.pop(copy, None) or http.client.HTTPConnection(COPIES[copy], timeout=60)
            writes = turn % 5 == 0
            body = json.dumps({"action": "member_update", "member": self.member.uuid, "settings": {"extra_apps": ["write"] if turn % 2 else []}}) if writes else None
            path = f"/v1/orgs/{self.org.id}" + ("/actions" if writes else "")
            headers = {"Authorization": f"Bearer {self.org.owner.token}", "Content-Type": "application/json", "Idempotency-Key": str(uuid.uuid4())}
            begin = time.time()
            try:
                connection.request("POST" if writes else "GET", path, body, headers)
                response = connection.getresponse()
                answer, status = response.read(), response.status
            except (OSError, http.client.HTTPException) as error:
                answer, status = repr(error), 0
            with self.lock:
                self.sent[copy] += 1
                self.slowest = max(self.slowest, time.time() - begin)
                if status != 200:
                    self.wrong.append((f"copy {copy + 1}", "POST" if writes else "GET", status, str(answer)[:160], round(time.time() % 1000, 1)))
            if status == 200 and reuse and not response.will_close:
                connections[copy] = connection
            else:
                connection.close()
            time.sleep(0.05)
        for connection in connections.values():
            connection.close()


def stopping():
    """Runs while the host stops copy 1. The host starts it, waits for its message, and sends SIGTERM."""
    state = kept()
    org, member = state["org"], state["member"]
    views = [Live(org.id, who, copy=0) for who in (member, org.owner, member)]
    stays = Live(org.id, member, copy=1)
    check("3 live views are open on copy 1, one on copy 2", all(v.wait("ready") for v in [*views, stays]))
    steady = Steady(org, member)
    time.sleep(3)
    slow, handle = [], unique("slow")
    near("rule", service="accounts", path=f"/organizations/{org.id}/accounts$", method="POST", delay=8)

    def one_slow():
        slow.append(org.act(org.owner, "silicon_create", copy=0, handle=handle, display_name="Slow"))
    long = threading.Thread(target=one_slow)
    long.start()
    time.sleep(1)
    asked = time.time()
    Path("/tmp/running").touch()
    told = [v.wait("reconnect", 25, asked) for v in views]
    check("all 3 live views on copy 1 are told to reconnect", all(told), [v.names(asked) for v in views])
    if all(told):
        again = [Live(org.id, who, copy=1) for who in (member, org.owner, member)]
        check(f"and find copy 2 (the last was told {max(t[2] for t in told) - asked:.1f} s after the signal)", all(v.wait("ready") for v in again))
        started = time.time()
        org.do(org.owner, "update", name="While stopping")
        check("where the next change reaches them", all(v.wait("refresh", 10, started) for v in again))
        for view in again:
            view.close()
    long.join()
    check("a change that was waiting for Accounts for 8 seconds is finished and answered", slow[0].status == 200, slow)
    until(lambda: Path("/tmp/stopped").exists(), 40)
    time.sleep(2)
    steady.stop = True
    for thread in steady.threads:
        thread.join()
    check(f"no request failed: {steady.sent[0]} to copy 1, {steady.sent[1]} to copy 2 (slowest {steady.slowest:.1f} s)", not steady.wrong, steady.wrong[:8])
    check("copy 1 said it is not ready any more", steady.not_ready, "it never answered 503")
    if steady.not_ready:
        print(f"        after {steady.not_ready - asked:.1f} s, by asking once a second")
    check("the live view on copy 2 stays", not stays.ended and "reconnect" not in stays.names(asked), stays.names(asked))
    check("the change is saved", handle in str(org.view(org.owner, copy=1)["members"]))
    stays.close()


def ended(code, seconds):
    check(f"copy 1 ended by itself after {seconds} seconds with code {code}", code == "0" and float(seconds) <= 25)


def killed():
    """The host kills the copy that receives Accounts' events, between saving one and acknowledging it. Which
    one it is stands in /tmp/holder."""
    state = kept()
    org, member = state["org"], state["member"]
    near("rules", clear=True)  # those of before, so that the first one is this
    near("rule", service="accounts", path="/events/ack$", delay=60)
    near("event", uuid=member.uuid, kind="account.photo")
    source = until(lambda: near("rules")["sources"][0], 30)
    addresses = [socket.gethostbyname(copy.split(":")[0]) for copy in COPIES]
    holder = addresses.index(source)
    started = time.time()
    Path("/tmp/holder").write_text(str(holder + 1))
    left = 1 - holder

    def photos():
        return len([e for e in org.logs(org.owner, copy=left) if e["kind"] == "account.photo"])
    time.sleep(1)
    near("event", uuid=member.uuid, kind="account.photo")
    until(lambda: photos() == 3, 80, 1)
    took = time.time() - started
    check(f"copy {holder + 1} is killed while it takes Accounts' events: the other takes over after {took:.0f} s", photos() == 3 and took <= 65, (photos(), took))
    time.sleep(5)
    check("and each event is in the log once", photos() == 3, photos())
    near("rules", clear=True)
    good(org.act(org.owner, "update", copy=left, name="After the kill"))
    check("the other copy goes on working", org.view(org.owner, copy=left)["org"]["name"] == "After the kill")


def too_long():
    """A change that Accounts keeps for longer than a stopping copy may wait."""
    org = kept()["org"]
    handle, key, first = unique("late"), str(uuid.uuid4()), []
    near("rule", service="accounts", path=f"/organizations/{org.id}/accounts$", method="POST", delay=45)

    def ask(copy):
        try:
            return org.act(org.owner, "silicon_create", key=key, copy=copy, handle=handle, display_name="Late")
        except (OSError, http.client.HTTPException) as error:
            return repr(error)
    asking = threading.Thread(target=lambda: first.append(ask(0)))
    asking.start()
    time.sleep(1)
    Path("/tmp/running").touch()
    asking.join()
    print(f"        the cut off request saw: {first[0] if isinstance(first[0], str) else first[0].status}")
    until(lambda: Path("/tmp/stopped").exists(), 60)
    again = until(lambda: (lambda a: a if getattr(a, "status", 0) == 200 else None)(ask(1)), 60, 2)
    made = [a for a in near("state")["accounts"].values() if a["id"] == f"si:{handle}.{org.id}"]
    check("a change of 45 seconds is cut off, and finished by the same key on the other copy", again and str(again["stk"]).startswith("stk_"), again)
    check("Accounts has one account of it", len(made) == 1, made)


def point_5():
    state = kept()
    org, member = state["org"], state["member"]
    for copy in range(len(COPIES)):
        view = org.view(org.owner, copy=copy)
        check(f"copy {copy + 1}: the organization, its teams and people", view["org"]["name"] == "While stopping" and len(view["teams"]) == 21 and len(view["members"]) >= 2, view["org"])
        check(f"copy {copy + 1}: the sign-in from before", call("GET", "/v1/me", member, copy=copy).status == 200)
        check(f"copy {copy + 1}: the picture", call("GET", f"/v1/logos/{state['logo']}", copy=copy).raw.startswith(b"\x89PNG"))
        replay = org.act(org.owner, "team_create", key=state["key"], copy=copy, name="Once")
        check(f"copy {copy + 1}: the old key still knows its answer", replay.status == 200 and replay["team"] == state["first"]["team"], replay)
        view = Live(org.id, member, copy=copy)
        check(f"copy {copy + 1}: live views", view.wait("ready"), view.answer)
        started = time.time()
        org.do(org.owner, "update", name=f"Again {copy}", copy=1 - copy)
        check(f"copy {copy + 1}: and they see changes", view.wait("refresh", 10, started))
        view.close()
        org.do(org.owner, "update", name="While stopping")
    db, last = Database(DATABASE), near("received")["last"]
    waiting = until(lambda: db.rows("SELECT event_key FROM outbox WHERE kind='projection' AND org_id=?", org.id), 15)
    check("Accounts will be told the logo's address once, though both copies started", len(waiting) == 1, waiting)
    db.rows("UPDATE outbox SET next_at=0 WHERE kind='projection'")
    until(lambda: db.one("SELECT status FROM outbox WHERE kind='projection' AND org_id=?", org.id) == "sent", 20)
    time.sleep(3)
    told = [(c["status"], c["replayed"]) for c in received("accounts", f"/organizations/{org.id}", last) if c["method"] == "PUT" and c["path"].endswith(org.id)]
    check("and Accounts takes it", told == [(200, False)] and near("state")["projections"][org.id]["logo_url"] == f"{lib.BACKEND}/v1/logos/{state['logo']}", told)
    keys = [(d["by"], d["key"]) for d in near("delivered")["items"] if d["key"]]
    check(f"over the whole test none of {len(keys)} messages was sent twice", len(keys) == len(set(keys)))


def host(name, passed, detail=""):
    """A check that only the host can make."""
    check(name, passed == "yes", detail)


def kept():
    return pickle.loads(STATE.read_bytes())


def keep(**values):
    STATE.write_bytes(pickle.dumps({**kept(), **values}))


def main():
    what, point, rest = sys.argv[1], sys.argv[2], sys.argv[3:]
    if what == "summary":
        points = json.loads(POINTS.read_text())
        print("\n== The points")
        for key, title in TITLES.items():
            passed, failed = points.get(key, [0, ["did not run"]])
            print(f"  {'PASS' if not failed else 'FAIL'}  {'Point ' + key if key != 'start' else 'Start  '}  {title} ({passed} checks passed, {len(failed)} failed)")
            for name in failed:
                print(f"          {name}")
        passed = sum(points.get(key, [0])[0] for key in TITLES)
        failed = sum(len(points[key][1]) if key in points else 1 for key in TITLES)
        print(f"== Two copies: {passed + failed} checks, {passed} passed, {failed} failed")
        return 1 if failed or not passed else 0
    if what not in ("ended", "host"):
        copies = lib.COPIES[:1] if what == "alone" else lib.COPIES
        lib.COPIES[:] = copies
        lib.wait_until_ready()
    work = {"alone": alone, "1": point_1, "2": point_2, "3": point_3, "stop": stopping, "kill": killed, "late": too_long, "ended": ended, "5": point_5, "host": host}[what]
    title = f"Point {point}" if point != "start" else "Start"
    if what in ("ended", "host"):
        RESULT.section = title
        work(*rest)
    else:
        RESULT.run(f"{title}: {TITLES[point]}" if what != "ended" else title, lambda: work(*rest))
    points = json.loads(POINTS.read_text()) if POINTS.exists() else {}
    passed, failed = points.get(point, [0, []])
    points[point] = [passed + RESULT.passed, failed + RESULT.failed]
    POINTS.write_text(json.dumps(points))
    return 0


if __name__ == "__main__":
    sys.exit(main())
