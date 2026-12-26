#!/usr/bin/env python3
"""The checks of one-copy.sh."""
import http.client
import json
import pickle
import sys
import threading
import time
import uuid
from pathlib import Path

import lib
from api import png, upload
from lib import DATABASE, RESULT, Database, Live, Org, call, carbon, check, good, near, quiet, unique, until

STATE, COUNTS = Path("/tmp/state"), Path("/tmp/counts.json")


class Client:
    """Somebody who repeats a request with the same key until it is answered, as every client should."""

    def __init__(self, method, path, who, body, seconds=150):
        self.path, self.key, self.answer, self.tries, self.saw = path, str(uuid.uuid4()), None, 0, []
        self.asked, self.took = time.time(), None

        def run():
            while time.time() - self.asked < seconds:
                self.tries += 1
                try:
                    answer = call(method, path, who, body, self.key, copy=0)
                except (OSError, http.client.HTTPException) as error:
                    answer = None
                    self.saw.append(type(error).__name__)
                if answer is not None:
                    self.answer = answer
                    if answer.status not in (502, 503, 504):
                        break
                    self.saw.append(f"{answer.status} {answer.code}")
                time.sleep(0.5)
            self.took = time.time() - self.asked
        self.thread = threading.Thread(target=run)
        self.thread.start()

    def finish(self):
        self.thread.join()
        return self.answer if self.answer is not None and self.answer.status == 200 else None

    def __repr__(self):
        return f"{self.path}: {self.answer!r} after {self.tries} tries, {self.took and round(self.took)} s, saw {sorted(set(self.saw))}"


def act(org, who, action, **fields):
    return Client("POST", f"/v1/orgs/{org.id}/actions", who, {"action": action, **fields})


def before():
    until(lambda: near("state")["types"], 60)
    org = Org("anchor")
    member = org.join("stays")
    logo = good(upload(org.owner, png(60, 60)))
    good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"logo_id": logo["id"]}))
    first = good(org.act(org.owner, "team_create", key="kept-key", name="Kept"))
    check("one copy alone works", org.view(member)["org"]["org_id"] == org.id)
    STATE.write_bytes(pickle.dumps({"org": org, "member": member, "logo": logo["id"], "team": first["team"]}))


def round_(signal, away):
    db, kept = Database(DATABASE), pickle.loads(STATE.read_bytes())
    near("rules", clear=True)
    # Each kind of work in an organization of its own, so that they really run at the same time.
    new, steady, access, ballot = Org("new"), Org("steady"), Org("access"), Org("ballot")
    blocked, removed, helper = access.join("blocked"), access.join("removed"), steady.join("helper")
    owners = [ballot.owner] + [ballot.new_owner(n) for n in ("ona", "pam", "target")]
    votes = [ballot.do(owners[0], "vote_start", member=owners[3].uuid)["vote"]]
    founder = carbon("founder")
    quiet(db)
    live = Live(steady.id, helper, copy=0)
    check("a live view is open", live.wait("ready"))

    # Accounts and Ting do what they are asked, but answer late. The server is ended in between, so it
    # never learns that it was done.
    accounts = "/organizations/"
    near("rule", service="accounts", path=f"{accounts}{new.id}/accounts$", method="POST", after=8)
    near("rule", service="accounts", path=f"{accounts}fresh-[^/]+/accounts$", method="POST", after=8)
    near("rule", service="accounts", path="/policy$", after=6)
    near("rule", service="accounts", path="/close$", after=6)
    near("rule", service="accounts", path=f"{accounts}events$", after=8, times=2)
    near("rule", service="accounts", path=f"{accounts}{steady.id}/mail$", after=2, times=6)
    near("rule", service="ting", path="/v1/tings$", after=2, times=3)
    last, teams, invites, turn = near("delivered")["last"], [], [], 0
    for _ in range(3):
        near("event", uuid=helper.uuid, kind="account.photo")
    slow = {"a new Silicon": act(new, new.owner, "silicon_create", handle="scout", display_name="Scout"),
            "a new organization": Client("POST", "/v1/orgs", founder, {"org_id": unique("fresh"), "name": "Fresh", "handle": "fresh"}),
            "app access": act(access, access.owner, "policy_update", scope="member", member=blocked.uuid, settings={"excluded_apps": ["write"]})}
    roles = []
    begun, signalled = time.time(), None
    while time.time() - begun < 45:
        turn += 1
        name = unique("team")
        teams.append((name, act(steady, steady.owner, "team_create", name=name)))
        if turn <= 12:
            handle = unique("mail")
            invites.append((handle, act(steady, steady.owner, "invite", target=f"{handle}@example.test", handle=handle)))
        if turn <= 4:
            roles.append(act(steady, steady.owner, "admin_set", member=helper.uuid, admin=turn % 2 == 1))
        used = near("rules")["used"]
        if not signalled and time.time() - begun > 3 and (used[4] and used[5] and (used[0] or used[1])) or time.time() - begun > 20 and not signalled:
            slow["a removed member"] = act(access, access.owner, "member_remove", member=removed.uuid)
            db.rows("UPDATE organizations SET state=jsonb_set(state,ARRAY['votes',?,'expires_at'],to_jsonb(?::bigint)) WHERE org_id=?", votes[0], int(time.time()) + 1, ballot.id)
            time.sleep(1.2)
            Path("/tmp/running").touch()
            signalled = time.time()
        if Path("/tmp/started").exists():
            break
        time.sleep(0.7)
    print(f"        Accounts and Ting were in the middle of: {dict(zip(('silicon', 'organization', 'access', 'removal', 'events', 'mails', 'tings'), used))}")
    check("the new copy started", until(lambda: Path("/tmp/started").exists(), 60))
    started, arrived = time.time(), []

    def photos():
        return [e for e in steady.logs(steady.owner) if e["kind"] == "account.photo"]

    def watch():
        """Notes when Accounts' events are in the log. The new copy may not answer yet."""
        while time.time() - started < 90 and not arrived:
            try:
                if len(photos()) >= 3:
                    arrived.append(time.time() - started)
            except (OSError, http.client.HTTPException, AssertionError):
                pass
            time.sleep(0.5)
    watching = threading.Thread(target=watch)
    watching.start()
    if signal == "TERM":
        check("the live view was told to reconnect", live.wait("reconnect", 1), live.names())
    for title, client in slow.items():
        check(f"{title}: finished by repeating it", client.finish(), client)
    clients = [c for _, c in teams + invites] + roles
    unanswered = [c for c in clients if not c.finish()]
    check(f"all {len(clients)} other changes too, the slowest after {max(c.took for c in clients):.0f} s", not unanswered, unanswered[:3])

    state, view = near("state"), steady.view(steady.owner)
    names = [t["name"] for t in view["teams"]]
    check(f"each of the {len(teams)} teams is there once", sorted(names) == sorted(n for n, _ in teams), (len(names), len(set(names))))
    check("and in the log once", len([e for e in steady.logs(steady.owner) if e["kind"] == "team.created"]) == len(teams))
    check("each invitation is there once", sorted(i["handle"] for i in view["invites"] if "@example.test" in i["target"]) == sorted(h for h, _ in invites))
    scouts = [a for a in state["accounts"].values() if a["id"] == f"si:scout.{new.id}"]
    members = [m for m in new.view(new.owner)["members"] if m["kind"] == "silicon"]
    check("the new Silicon exists once, here and at Accounts, with its STK", len(scouts) == len(members) == 1 and members[0]["uuid"] == scouts[0]["uuid"]
          and str(slow["a new Silicon"].answer.json.get("stk")).startswith("stk_"), (scouts, members))
    check("and is in the log once", len([e for e in new.logs(new.owner) if e["kind"] == "silicon.created"]) == 1)
    made = slow["a new organization"].answer.json["org"]["org_id"]
    check("the new organization exists once, with one work account", len([a for a in state["accounts"].values() if a["org_id"] == made]) == 1
          and db.one("SELECT count(*) FROM organizations WHERE org_id=?", made) == "1")
    check("the app access is the same at Accounts", "write" in state["policies"][blocked.uuid]["excluded_apps"], state["policies"][blocked.uuid])
    check("the removed member is closed at Accounts and refused here", state["accounts"][removed.uuid]["status"] == "deleted"
          and call("GET", f"/v1/orgs/{access.id}", removed).status in (401, 403, 404))
    check("every waiting message goes out", quiet(db, 90), lib.waiting(db))
    time.sleep(3)
    sent = near("delivered", after=last)["items"]
    mails = [m for m in sent if any(f"{h}@example.test" in m.get("to", []) for h, _ in invites)]
    check(f"each of the {len(invites)} invitations is mailed once", len(mails) == len(invites) == len({m["key"] for m in mails}), len(mails))
    told = [m for m in sent if m["to_uuid"] == helper.uuid and m["by"] == "ting"]
    check("each of the 4 role changes is told once", len(told) == len({m["key"] for m in told}) == 4, [m["key"] for m in told])
    keys = [(m["by"], m["key"]) for m in near("delivered")["items"] if m["key"]]
    check("no message at all went out twice", len(keys) == len(set(keys)))
    ended = until(lambda: next(v["status"] for v in ballot.view(owners[0])["votes"] if v["id"] == votes[0]) == "failed", 30)
    check("the vote that ended meanwhile is counted once", ended and len([e for e in ballot.logs(owners[0], kind="vote.failed") if e["data"].get("vote") == votes[0]]) == 1)
    voters = until(lambda: (lambda u: u if len(u) >= 3 else None)([m["to_uuid"] for m in near("delivered", after=last)["items"] if m["by"] == "ting" and votes[0] in str(m)]), 20)
    check("and each voter is told once", sorted(voters or []) == sorted(o.uuid for o in owners[:3]), voters)
    watching.join()
    check(f"Accounts' three events arrive, {arrived[0]:.0f} s after the start" if arrived else "Accounts' three events arrive", arrived and arrived[0] <= 50, arrived)
    time.sleep(3)
    check("each of them once", len(photos()) == 3, len(photos()))
    check_kept(kept)
    check("live views open again", Live(steady.id, helper, copy=0).wait("ready"))
    near("rules", clear=True)


def check_kept(kept):
    org = kept["org"]
    replay = org.act(org.owner, "team_create", key="kept-key", copy=0, name="Kept")
    check("what was saved before is still there: people, team, picture, sign-in, old answers",
          call("GET", "/v1/me", kept["member"]).status == 200 and len(org.view(org.owner)["members"]) == 2 and [t["name"] for t in org.view(org.owner)["teams"]] == ["Kept"]
          and call("GET", f"/v1/logos/{kept['logo']}").raw.startswith(b"\x89PNG") and replay.status == 200 and replay["team"] == kept["team"], replay)


def ended(signal, code, seconds):
    if signal == "TERM":
        check(f"after SIGTERM it ended by itself, after {seconds} s with code {code}", code == "0" and int(seconds) <= 25)
    else:
        check(f"docker kill ended it (code {code})", code == "137")


def after():
    check_kept(pickle.loads(STATE.read_bytes()))


def main():
    what, rest = sys.argv[1], sys.argv[2:]
    lib.COPIES[:] = lib.COPIES[:1]
    if what != "ended":
        lib.wait_until_ready()
    if what == "round":
        RESULT.run(f"Ended by {rest[0]} in the middle of work, away for {rest[1]} s", lambda: round_(*rest))
    elif what == "ended":
        RESULT.section = f"Ended by {rest[0]}"
        ended(*rest)
    else:
        RESULT.run({"before": "Before", "after": "At the end"}[what], {"before": before, "after": after}[what])
    passed, failed = json.loads(COUNTS.read_text()) if COUNTS.exists() else (0, [])
    passed, failed = passed + RESULT.passed, failed + RESULT.failed
    COUNTS.write_text(json.dumps([passed, failed]))
    if what != "after":
        return 0
    print(f"\n== One copy: {passed + len(failed)} checks, {passed} passed, {len(failed)} failed")
    for name in failed:
        print(f"  FAILED  {name}")
    return 1 if failed or not passed else 0


if __name__ == "__main__":
    sys.exit(main())
