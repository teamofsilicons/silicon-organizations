#!/usr/bin/env python3
"""The checks of old-and-new.sh. Copy 1 is today's version, copy 2 the new one."""
import pickle
import sys
import time
import uuid

import lib
from api import png, upload
from lib import BACKEND, DATABASE, PAGES, RESULT, Database, Live, Org, at_once, call, check, good, near, saved, unique, until
from two_copies import STATE, keep, kept

OLD, NEW = 0, 1


def old():
    until(lambda: near("state")["types"], 60)
    org = Org("before")
    member = org.join("early")
    logo = good(upload(org.owner, png(50, 50)))
    good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"logo_id": logo["id"]}))
    check("the old version shows and saves the old link", org.view(org.owner)["org"]["logo_url"] == f"{PAGES}/api/orgs/logos/{logo['id']}")
    STATE.write_bytes(pickle.dumps({"org": org, "member": member, "logo": logo["id"]}))


def both():
    state, db = kept(), Database(DATABASE)
    org, member, logo = state["org"], state["member"], state["logo"]
    old_link, new_link = f"{PAGES}/api/orgs/logos/{logo}", f"{BACKEND}/v1/logos/{logo}"

    def picture():
        return [call("GET", f"/v1/logos/{logo}", copy=c).status for c in (OLD, NEW)]
    check("each shows its own link to the same logo", [org.view(org.owner, copy=c)["org"]["logo_url"] for c in (OLD, NEW)] == [old_link, new_link])
    check("the sign-in counts on both", [call("GET", "/v1/me", member, copy=c).status for c in (OLD, NEW)] == [200, 200])
    wrong = []
    for turn in range(10):
        good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"name": f"Turn {turn}"}, copy=turn % 2))
        if org.view(org.owner, copy=1 - turn % 2)["org"]["name"] != f"Turn {turn}" or saved(db, org.id)["logo_url"] != old_link or picture() != [200, 200]:
            wrong.append(turn)
    check("ten changes, in turns through both: the other reads each, link and picture stay", not wrong, wrong)
    for copy, title in ((OLD, "old"), (NEW, "new")):
        good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"logo_url": org.view(org.owner, copy=copy)["org"]["logo_url"]}, copy=copy))
        check(f"the {title} one gets its own link back: the logo stays", picture() == [200, 200] and saved(db, org.id)["logo_url"] == old_link, saved(db, org.id)["logo_url"])
    second = good(upload(org.owner, png(51, 51), copy=NEW))["id"]
    good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"logo_id": second}, copy=NEW))
    good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"name": "After the new logo"}, copy=OLD))
    check("a logo set by the new one survives a change by the old one", [call("GET", f"/v1/logos/{second}", copy=c).status for c in (OLD, NEW)] == [200, 200]
          and saved(db, org.id)["logo_url"].endswith(second))
    key = str(uuid.uuid4())
    first = org.act(org.owner, "team_create", key=key, copy=OLD, name="Once")
    again = org.act(org.owner, "team_create", key=key, copy=NEW, name="Once")
    check("a key used at the old one is known to the new one", first.status == again.status == 200 and first["team"] == again["team"], (first, again))
    views = [Live(org.id, member, copy=c) for c in (OLD, NEW)]
    check("live views open on both", all(v.wait("ready") for v in views))
    for copy in (OLD, NEW):
        time.sleep(1)
        started = time.time()
        good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"name": f"Seen from {copy}"}, copy=copy))
        check(f"a change through the {('old', 'new')[copy]} one reaches both live views", all(v.wait("refresh", 10, started) for v in views))
    for view in views:
        view.close()
    names, last = [unique("mail") for _ in range(20)], near("delivered")["last"]
    at_once(20, lambda i: org.act(org.owner, "invite", copy=i % 2, target=f"{names[i]}@example.test", handle=names[i]))
    until(lambda: db.one("SELECT count(*) FROM outbox WHERE status='pending' AND kind<>'projection'") == "0", 60)
    time.sleep(3)
    mails = [d for d in near("delivered", after=last)["items"] if any(f"{n}@example.test" in d.get("to", []) for n in names)]
    check("20 mails are sent once each", len(mails) == 20 and len({m["key"] for m in mails}) == 20, len(mails))
    for _ in range(5):
        near("event", uuid=member.uuid, kind="account.photo")
        time.sleep(1)
    until(lambda: len([e for e in org.logs(org.owner) if e["kind"] == "account.photo"]) >= 5, 60)
    time.sleep(5)
    seen = [e for e in org.logs(org.owner) if e["kind"] == "account.photo"]
    check("5 events from Accounts are taken over once each", len(seen) == 5, len(seen))
    owners = [org.owner] + [org.new_owner(n) for n in ("ona", "pam", "target")]
    vote = org.do(owners[0], "vote_start", member=owners[3].uuid)["vote"]
    db.rows("UPDATE organizations SET state=jsonb_set(state,ARRAY['votes',?,'expires_at'],to_jsonb(?::bigint)) WHERE org_id=?", vote, int(time.time()) - 1, org.id)
    until(lambda: next(v["status"] for v in org.view(owners[0])["votes"] if v["id"] == vote) == "failed", 20)
    time.sleep(6)
    check("an ended vote is counted once", len([e for e in org.logs(owners[0], kind="vote.failed") if e["data"].get("vote") == vote]) == 1)
    keep(logo=second)


def new():
    state = kept()
    org, logo = state["org"], state["logo"]
    for copy in (0, 1):
        view = org.view(org.owner, copy=copy)
        check(f"copy {copy + 1}: everything is still there", view["org"]["logo_url"] == f"{BACKEND}/v1/logos/{logo}" and len(view["members"]) == 5
              and call("GET", f"/v1/logos/{logo}", copy=copy).status == 200, view["org"])
    keys = [(d["by"], d["key"]) for d in near("delivered")["items"] if d["key"]]
    check(f"none of {len(keys)} messages was sent twice", len(keys) == len(set(keys)))


if __name__ == "__main__":
    what = sys.argv[1]
    if what == "old":
        lib.COPIES[:] = lib.COPIES[:1]
    lib.wait_until_ready()
    RESULT.run({"old": "Only today's version", "both": "Today's version and the new one", "new": "Only the new one"}[what], {"old": old, "both": both, "new": new}[what])
    sys.exit(RESULT.finish(what))
