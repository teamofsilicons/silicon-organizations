#!/usr/bin/env python3
"""The checks of going-back.sh. Only one copy runs at a time."""
import json
import pickle
import sys
import time
from pathlib import Path

import lib
from api import png, upload
from lib import BACKEND, DATABASE, PAGES, RESULT, Database, Live, Org, call, check, good, near, saved, unique, until

STATE, COUNTS = Path("/tmp/state"), Path("/tmp/counts.json")
OLD_LINK, NEW_LINK = f"{PAGES}/api/orgs/logos/", f"{BACKEND}/v1/logos/"


def kept():
    return pickle.loads(STATE.read_bytes())


def keep(**values):
    STATE.write_bytes(pickle.dumps({**(kept() if STATE.exists() else {}), **values}))


def logo_is(org, logo, link):
    """Shown with this version's address, saved with the old one, and the picture is there."""
    shown, table = org.view(org.owner)["org"]["logo_url"], saved(Database(DATABASE), org.id)["logo_url"]
    picture = call("GET", f"/v1/logos/{logo}")
    check("the logo: its link and its picture", shown == link + logo and table == OLD_LINK + logo and picture.raw.startswith(b"\x89PNG"), (shown, table, picture.status))


def new_logo(org, size):
    logo = good(upload(org.owner, png(size, size)))["id"]
    good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"logo_id": logo}))
    return logo


def unsent(db):
    return db.rows("SELECT kind,attempts,last_error FROM outbox WHERE status='pending' AND kind<>'projection'")


def old():
    until(lambda: near("state")["types"], 60)
    org = Org("before")
    keep(org=org, member=org.join("early"), logo=new_logo(org, 50), first=good(org.act(org.owner, "team_create", key="old-key", name="From the old one"))["team"])
    logo_is(org, kept()["logo"], OLD_LINK)


def new():
    state = kept()
    org = state["org"]
    logo_is(org, state["logo"], NEW_LINK)
    check("the sign-in from before counts", call("GET", "/v1/me", state["member"]).status == 200)
    good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"name": "By the new one"}))
    logo_is(org, state["logo"], NEW_LINK)
    logo = new_logo(org, 51)
    logo_is(org, logo, NEW_LINK)
    owners = [org.owner] + [org.new_owner(n) for n in ("ona", "pam", "quin")]
    votes = [org.do(owners[0], "vote_start", member=owners[i].uuid)["vote"] for i in (3, 2)]
    until(lambda: not unsent(Database(DATABASE)), 60)
    # These messages have to wait until the old version runs again.
    last = near("delivered")["last"]
    near("rule", service="accounts", path="/mail$", status=503, times=1000)
    near("rule", service="ting", path="/v1/tings$", status=503, times=1000)
    names = [unique("wait") for _ in range(5)]
    for name in names:
        org.do(org.owner, "invite", target=f"{name}@example.test", handle=name)
    org.do(org.owner, "admin_set", member=state["member"].uuid, admin=True)
    waiting = until(lambda: len(unsent(Database(DATABASE))) >= 6 and unsent(Database(DATABASE)), 10)
    check("6 messages wait", waiting, waiting)
    team = good(org.act(org.owner, "team_create", key="new-key", name="From the new one"))["team"]
    keep(logo=logo, owners=owners, votes=votes, names=names, last=last, second=team)


def everything_is_there(org, state, link):
    view = org.view(org.owner)
    names = {t["name"] for t in view["teams"]}
    check("the organization, its people and teams", {"From the old one", "From the new one"} <= names and len(view["members"]) == 5, (names, len(view["members"])))
    check("sign-ins from both", all(call("GET", "/v1/me", p).status == 200 for p in [state["member"], *state["owners"]]))
    for key, name, team in (("old-key", "From the old one", state["first"]), ("new-key", "From the new one", state["second"])):
        again = org.act(org.owner, "team_create", key=key, name=name)
        check(f"a repeated request, {name.lower()}, gets its old answer", again.status == 200 and again["team"] == team, again)
    logo_is(org, state["logo"], link)


def messages(state):
    sent = near("delivered", after=state["last"])["items"]
    mails = [m for m in sent if any(f"{n}@example.test" in m.get("to", []) for n in state["names"])]
    told = [m for m in sent if m["by"] == "ting" and m["to_uuid"] == state["member"].uuid]
    return len(mails), len(told)


def back():
    state, db = kept(), Database(DATABASE)
    org, owners = state["org"], state["owners"]
    everything_is_there(org, state, OLD_LINK)
    near("rules", clear=True)
    check("the waiting messages go out", until(lambda: not unsent(db), 330, 2), unsent(db))
    time.sleep(3)
    check("each of them once", messages(state) == (5, 1), messages(state))
    good(org.act(owners[1], "vote_cast", vote=state["votes"][0], yes=False))
    good(org.act(owners[2], "vote_cast", vote=state["votes"][0], yes=False))
    db.rows("UPDATE organizations SET state=jsonb_set(state,ARRAY['votes',?,'expires_at'],to_jsonb(?::bigint)) WHERE org_id=?", state["votes"][1], int(time.time()) - 1, org.id)

    def ends():
        return {v["id"]: v["status"] for v in org.view(owners[0])["votes"]}
    until(lambda: "open" not in ends().values(), 20)
    check("open votes go on and end, one by its votes, one by its time", ends() == {v: "failed" for v in state["votes"]}, ends())
    check("each is counted once", len(org.logs(owners[0], kind="vote.failed")) == 2)
    good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"name": "By the old one again"}))
    logo_is(org, state["logo"], OLD_LINK)
    logo = new_logo(org, 52)
    logo_is(org, logo, OLD_LINK)
    view = Live(org.id, state["member"])
    check("a live view opens", view.wait("ready"), view.answer)
    started = time.time()
    org.do(org.owner, "update", name="Once more")
    check("and is told of a change", view.wait("refresh", 25, started))
    view.close()
    near("event", uuid=state["member"].uuid, kind="account.photo")
    check("Accounts' events arrive", until(lambda: org.logs(org.owner, kind="account.photo"), 60, 1))
    keep(logo=logo)


def again():
    state = kept()
    org = state["org"]
    everything_is_there(org, state, NEW_LINK)
    check("the last name", org.view(org.owner)["org"]["name"] == "Once more")
    good(call("PATCH", f"/v1/orgs/{org.id}", org.owner, {"name": "Forward"}))
    logo_is(org, state["logo"], NEW_LINK)
    time.sleep(5)
    check("no message came again", messages(state) == (5, 1), messages(state))
    check("no event came again", len(org.logs(org.owner, kind="account.photo")) == 1)
    keys = [(d["by"], d["key"]) for d in near("delivered")["items"] if d["key"]]
    check(f"none of {len(keys)} messages was sent twice", len(keys) == len(set(keys)))


def main():
    what = sys.argv[1]
    lib.COPIES[:] = lib.COPIES[:1]
    passed, failed = json.loads(COUNTS.read_text()) if COUNTS.exists() else (0, [])
    if what == "summary":
        print(f"\n== Going back: {passed + len(failed)} checks, {passed} passed, {len(failed)} failed")
        for name in failed:
            print(f"  FAILED  {name}")
        return 1 if failed or not passed else 0
    lib.wait_until_ready()
    title, part = {"old": ("Today's version", old), "new": ("The new version", new),
                   "back": ("Back to today's version", back), "again": ("The new version once more", again)}[what]
    RESULT.run(title, part)
    COUNTS.write_text(json.dumps([passed + RESULT.passed, failed + RESULT.failed]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
