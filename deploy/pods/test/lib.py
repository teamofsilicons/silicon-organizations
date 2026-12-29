"""What all tests share: requests to a chosen copy, live views, the database, the stand-ins, the result."""
import http.client
import json
import os
import re
import socket
import struct
import sys
import threading
import time
import traceback
import urllib.parse
import uuid

COPIES = os.environ["COPIES"].split(",")  # host:port of each copy
NEIGHBOURS = os.environ["NEIGHBOURS"]
DATABASE = os.environ["DATABASE"]
PAGES = os.environ["ORGANIZATIONS_PAGES"]  # the site, https://...
BACKEND = os.environ["ORGANIZATIONS_BACKEND"]  # this backend as others see it, https://...
APP = "silicon-organizations"
NEW_KEY = object()


# ---- The result ---------------------------------------------------------------------------------

class Result:
    def __init__(self):
        self.passed, self.failed, self.section, self.lock = 0, [], "", threading.Lock()

    def check(self, name, good, detail=""):
        with self.lock:
            if good:
                self.passed += 1
                print(f"  ok    {name}", flush=True)
            else:
                self.failed.append(f"{self.section}: {name}")
                print(f"  FAIL  {name}   {str(detail)[:600]}", flush=True)
        return bool(good)

    def run(self, title, part):
        """One part that breaks must not hide the others."""
        self.section = title
        print(f"\n== {title}", flush=True)
        started = time.time()
        try:
            part()
        except Exception as error:  # noqa: BLE001
            self.check("this part ran to its end", False, f"{type(error).__name__}: {error}")
            traceback.print_exc(file=sys.stdout)
        print(f"  ({time.time() - started:.0f} s)", flush=True)

    def finish(self, title):
        print(f"\n== {title}: {self.passed + len(self.failed)} checks, {self.passed} passed, {len(self.failed)} failed")
        for name in self.failed:
            print(f"  FAILED  {name}")
        sys.stdout.flush()
        return 1 if self.failed or not self.passed else 0


RESULT = Result()
check = RESULT.check


# ---- Requests -------------------------------------------------------------------------------------

class Answer:
    def __init__(self, copy, status, headers, raw):
        self.copy, self.status, self.headers, self.raw = copy, status, headers, raw
        try:
            self.json = json.loads(raw)
        except ValueError:
            self.json = None

    @property
    def code(self):
        error = self.json.get("error") if isinstance(self.json, dict) else None
        return error.get("code") if isinstance(error, dict) else None

    def __repr__(self):
        return f"{self.status} {self.raw[:400]!r}"

    def __getitem__(self, name):
        if not isinstance(self.json, dict) or name not in self.json:
            raise AssertionError(f"no '{name}' in {self!r}")
        return self.json[name]


SEEN = []  # (method, path, status) of every request, for the list of covered calls
_turn = [0]


def token_of(who):
    return who if who is None or isinstance(who, str) else who.token


def call(method, path, who=None, body=None, key=NEW_KEY, copy=None, raw=None, headers=None, timeout=60):
    """`who` is a Person, a token or nobody. Without `copy` the copies take turns."""
    if copy is None:
        _turn[0] += 1
        copy = _turn[0] % len(COPIES)
    sent = dict(headers or {})
    if who is not None:
        sent.setdefault("Authorization", f"Bearer {token_of(who)}")
    if raw is None and body is not None:
        raw = json.dumps(body).encode()
        sent.setdefault("Content-Type", "application/json")
    if method != "GET" and key is not None:
        sent["Idempotency-Key"] = str(uuid.uuid4()) if key is NEW_KEY else key
    connection = http.client.HTTPConnection(COPIES[copy], timeout=timeout)
    try:
        connection.request(method, urllib.parse.quote(path, safe="/?&=%:,+-._~"), raw, sent)
        response = connection.getresponse()
        answer = Answer(copy, response.status, response.headers, response.read())
    finally:
        connection.close()
    SEEN.append((method, path.split("?")[0], answer.status))
    return answer


def other(answer):
    return (answer.copy + 1) % len(COPIES)


def good(answer, status=200):
    if answer.status != status:
        raise AssertionError(f"expected {status}, got {answer!r}")
    return answer


def refused(name, answer, statuses, code=None):
    """A refusal has the right status and the documented form: error.code, error.message."""
    statuses = (statuses,) if isinstance(statuses, int) else statuses
    error = answer.json.get("error") if isinstance(answer.json, dict) else None
    formed = isinstance(error, dict) and isinstance(error.get("code"), str) and isinstance(error.get("message"), str)
    wanted = answer.status in statuses and formed and (code is None or error["code"] == code)
    return check(name, wanted, f"expected {statuses} {code or ''}, got {answer!r}")


def at_once(count, work):
    """Runs work(0), work(1), ... at the same moment and gives their results."""
    results, gate = [None] * count, threading.Barrier(count)

    def run(index):
        gate.wait()
        try:
            results[index] = work(index)
        except Exception as error:  # noqa: BLE001
            results[index] = error
    threads = [threading.Thread(target=run, args=(i,)) for i in range(count)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    return results


def until(condition, seconds=20, pause=0.2):
    """The first true answer of condition(), or its last answer when the time is over."""
    end = time.time() + seconds
    while True:
        value = condition()
        if value or time.time() > end:
            return value
        time.sleep(pause)


# ---- Live views -----------------------------------------------------------------------------------

class Live:
    """An open event stream. Notes each event and when it came."""

    def __init__(self, org=None, who=None, copy=0, path=None, headers=None):
        self.events, self.changed, self.ended, self.last_byte = [], threading.Condition(), None, time.time()
        self.connection = http.client.HTTPConnection(COPIES[copy], timeout=60)
        path = path or f"/v1/orgs/{org}/events"
        sent = {"Accept": "text/event-stream", **(headers or {})}
        if who is not None:
            sent["Authorization"] = f"Bearer {token_of(who)}"
        self.connection.request("GET", path, headers=sent)
        self.response = self.connection.getresponse()
        self.status, self.headers = self.response.status, self.response.headers
        SEEN.append(("GET", path.split("?")[0], self.status))
        self.answer = None
        if self.status == 200:
            threading.Thread(target=self._read, daemon=True).start()
        else:
            self.answer = Answer(copy, self.status, self.headers, self.response.read())
            self.connection.close()

    def _read(self):
        name, data = "message", []
        try:
            while line := self.response.readline():
                self.last_byte = time.time()
                line = line.decode().rstrip("\r\n")
                if line.startswith("event:"):
                    name = line[6:].strip()
                elif line.startswith("data:"):
                    data.append(line[5:].strip())
                elif not line and (data or name != "message"):
                    with self.changed:
                        self.events.append((name, "\n".join(data), time.time()))
                        self.changed.notify_all()
                    name, data = "message", []
        except (OSError, http.client.HTTPException, ValueError, AttributeError):
            pass
        with self.changed:
            self.ended = time.time()
            self.changed.notify_all()

    def wait(self, name, seconds=10, after=0):
        """The first event of this name that came after this time, as (name, data, time)."""
        def found():
            return next((e for e in self.events if e[0] == name and e[2] > after), None)
        with self.changed:
            self.changed.wait_for(lambda: found() or self.ended, seconds)
            return found()

    def names(self, after=0):
        return [e[0] for e in self.events if e[2] > after]

    def close(self):
        try:
            self.connection.sock and self.connection.sock.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass


# ---- The stand-ins ----------------------------------------------------------------------------------

def near(what, **body):
    connection = http.client.HTTPConnection(NEIGHBOURS, 9009, timeout=30)
    try:
        connection.request("POST", f"/{what}", json.dumps(body), {"Content-Type": "application/json"})
        response = connection.getresponse()
        answer = json.loads(response.read())
    finally:
        connection.close()
    if response.status != 200:
        raise AssertionError(f"the stand-in refused {what}: {answer}")
    return answer


def received(service, path, after=0):
    return near("received", service=service, path=path, after=after)["calls"]


# ---- The database -----------------------------------------------------------------------------------

class Database:
    """Enough of PostgreSQL's protocol to ask simple questions, so that no package is needed."""

    def __init__(self, address):
        parts = urllib.parse.urlparse(address)
        self.socket = socket.create_connection((parts.hostname, parts.port or 5432), timeout=30)
        self.stream = self.socket.makefile("rb")
        start = struct.pack("!I", 196608) + b"".join(
            f"{k}\0{v}\0".encode() for k, v in (("user", parts.username), ("database", parts.path[1:]))) + b"\0"
        self.socket.sendall(struct.pack("!I", len(start) + 4) + start)
        self._answer()

    def _answer(self):
        rows, names, wrong = [], [], None
        while True:
            kind, size = struct.unpack("!cI", self.stream.read(5))
            data = self.stream.read(size - 4)
            if kind == b"R" and struct.unpack("!I", data[:4])[0]:
                raise RuntimeError("The test database asks for a password.")
            if kind == b"T":
                names, at = [], 2
                for _ in range(struct.unpack("!H", data[:2])[0]):
                    end = data.index(b"\0", at)
                    names.append(data[at:end].decode())
                    at = end + 19
            elif kind == b"D":
                row, at = {}, 2
                for name in names:
                    length = struct.unpack("!i", data[at:at + 4])[0]
                    at += 4
                    row[name] = None if length < 0 else data[at:at + length].decode()
                    at += max(length, 0)
                rows.append(row)
            elif kind == b"E":
                wrong = data.decode(errors="replace").replace("\0", " ")
            elif kind == b"Z":
                if wrong:
                    raise RuntimeError(wrong)
                return rows

    def rows(self, question, *values):
        """Each ? in the question is replaced by a quoted value."""
        parts = question.split("?")
        text = parts[0] + "".join(quoted(v) + p for v, p in zip(values, parts[1:], strict=True))
        self.socket.sendall(b"Q" + struct.pack("!I", len(text.encode()) + 5) + text.encode() + b"\0")
        return self._answer()

    def one(self, question, *values):
        rows = self.rows(question, *values)
        return next(iter(rows[0].values())) if rows else None


def quoted(value):
    if value is None:
        return "NULL"
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return str(value)
    return "'" + (value if isinstance(value, str) else json.dumps(value)).replace("'", "''") + "'"


# A notification waits until its recipient has opened Organizations once, because that registers the
# recipient with Ting. A logo's address, told 10 minutes after a start, may wait too.
SENDABLE = """FROM outbox WHERE status='pending' AND NOT (kind='projection' AND next_at>extract(epoch FROM now())+60)
 AND NOT (kind IN ('notification','invite_notification') AND payload->>'recipient' IS NOT NULL
          AND NOT EXISTS(SELECT 1 FROM subscriptions s WHERE s.uuid=payload->>'recipient'))
 AND NOT (kind='invite_notification' AND NOT EXISTS(
          SELECT 1 FROM invitations i
          WHERE i.id=payload->>'invite' AND i.status='pending' AND i.expires_at>extract(epoch FROM now())))"""


def waiting(db):
    return db.rows(f"SELECT kind,attempts,last_error,payload->>'recipient' recipient {SENDABLE} ORDER BY id LIMIT 20")


def quiet(db, seconds=60):
    """Until every message that can go out now has been sent."""
    return until(lambda: not waiting(db), seconds)


def told(db, events=None):
    """Whether everything that happened at Accounts until now has arrived and is worked through."""
    events = near("state")["events"] if events is None else events
    return (int(db.one("SELECT value FROM service_state WHERE key='accounts_cursor'") or 0) >= events
            and db.one("SELECT count(*) FROM accounts_event_inbox i WHERE NOT processed AND EXISTS(SELECT 1 FROM organizations o WHERE o.org_id=i.org_id)") == "0")


def settled(db):
    """Until Accounts has been quiet for a moment after its events are recorded."""
    state = [None, 0]
    def done():
        events = near("state")["events"]
        if not told(db, events):
            state[:] = [events, 0]
            return False
        if state[0] == events:
            state[1] += 1
        else:
            state[:] = [events, 0]
        return state[1] >= 15
    return until(done, 60)


def saved(db, org):
    """An organization as the table holds it."""
    return json.loads(db.one("SELECT state FROM organizations WHERE org_id=?", org))


# ---- People and organizations -----------------------------------------------------------------------

class Person:
    def __init__(self, account, tokens):
        self.uuid, self.id, self.kind, self.account = account["uuid"], account["id"], account["kind"], account
        self.token, self.refresh = tokens["access_token"], tokens["refresh_token"]


def sign_in(account_uuid, copy=None):
    """The way everybody takes: a short-lived token from Accounts, exchanged at Organizations."""
    slt = near("slt", uuid=account_uuid)["slt"]
    tokens = good(call("POST", "/v1/auth/slt", body={"slt": slt}, copy=copy)).json
    return Person(near("change", uuid=account_uuid, fields={}), tokens)


def app_session(person, app):
    """The same account, signed in to another app."""
    return near("session", uuid=person.uuid, app=app)["access_token"]


def unique(name):
    return f"{name}-{uuid.uuid4().hex[:6]}"


def carbon(name="alex", **fields):
    account = near("account", kind="carbon", name=unique(name), **fields)
    return sign_in(account["uuid"])


class Org:
    """An organization with its first owner, made through the public API."""

    def __init__(self, name="linden", founder=None, handle="alex", **fields):
        self.personal = founder or carbon("founder", emails=[f"{unique('founder')}@example.test"])
        self.id = unique(name)
        body = {"org_id": self.id, "name": f"{name.title()} Studio", "handle": handle, **fields}
        self.created = good(call("POST", "/v1/orgs", self.personal, body))
        self.owner = sign_in(self.created["work_account"]["uuid"])

    def act(self, who, action, key=NEW_KEY, copy=None, **fields):
        return call("POST", f"/v1/orgs/{self.id}/actions", who, {"action": action, **fields}, key, copy)

    def do(self, who, action, **fields):
        return good(self.act(who, action, **fields))

    def view(self, who, copy=None):
        return good(call("GET", f"/v1/orgs/{self.id}", who, copy=copy)).json

    def member(self, person, who=None, copy=None):
        everybody = self.view(who or self.owner, copy)["members"]
        return next((m for m in everybody if m["uuid"] == person.uuid and not m.get("removed_at")), None)

    def team(self, name="design", who=None, **settings):
        made = self.do(who or self.owner, "team_create", name=unique(name), description="A test team")
        found = made.json.get("team")
        found = found["id"] if isinstance(found, dict) else found
        if settings:
            self.do(who or self.owner, "team_update", team=found, **settings)
        return found

    def join(self, handle="blake", who=None, personal=None, **fields):
        """Invites a person and accepts for them. Gives the work account, signed in."""
        personal = personal or carbon(handle, emails=[f"{unique(handle)}@example.test"])
        invite = self.do(who or self.owner, "invite", target=personal.id, handle=unique(handle), **fields)["invite"]
        answer = good(call("POST", f"/v1/invites/{invite}/accept", personal, {}))
        work = sign_in(answer["work_account"]["uuid"])
        work.personal = personal
        return work

    def silicon(self, handle="scout", who=None, **fields):
        made = self.do(who or self.owner, "silicon_create", handle=unique(handle), display_name=handle.title(), **fields)
        work = sign_in(made["account"]["uuid"])
        work.stk = made["stk"]
        return work

    def new_owner(self, handle="casey"):
        person = self.join(handle)
        offer = self.do(self.owner, "owner_offer", member=person.uuid)["offer"]
        self.do(person, "owner_accept", offer=offer)
        return person

    def logs(self, who, copy=None, **filters):
        query = urllib.parse.urlencode(filters)
        return good(call("GET", f"/v1/orgs/{self.id}/logs?{query}", who, copy=copy)).json["events"]


def wait_until_ready(seconds=90):
    for copy in range(len(COPIES)):
        def ready(copy=copy):
            try:
                return call("GET", "/readyz", copy=copy, timeout=3).status == 200
            except OSError:
                return False
        if not until(ready, seconds):
            raise SystemExit(f"Copy {copy + 1} did not become ready in {seconds} seconds.")


def templates():
    """All calls of the API: the ones in openapi.json and the ones for other apps."""
    described = good(call("GET", "/v1/openapi.json")).json["paths"]
    calls = [(method.upper(), "/v1" + path) for path, methods in described.items() for method in methods
             if method in ("get", "post", "patch", "put", "delete")]
    root = "/v1/integrations/{app}"
    return calls, [("GET", f"{root}/me"), ("GET", f"{root}/publishing"), ("GET", f"{root}/publishers/{{org}}"),
                   ("GET", f"{root}/publishing/accounts/{{uuid}}"), ("GET", f"{root}/orgs/{{org}}/publishing-policy"),
                   ("POST", f"{root}/orgs/{{org}}/publishing-policy/validate"), ("GET", f"{root}/orgs/{{org}}"),
                   ("POST", f"{root}/orgs/{{org}}/actions")]


def requests_to(method, template):
    """How this call was answered in all tests, by status."""
    exact = {path for m, path in templates.known if m == method and "{" not in path}
    pattern = re.compile(re.sub(r"\\\{[a-z_]+\\\}", "[^/]+", re.escape(template)) + "$")
    return [status for m, path, status in SEEN
            if m == method and (path == template or (path not in exact and pattern.match(path)))]


templates.known = []
