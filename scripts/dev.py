#!/usr/bin/env python3
"""Isolated local Organizations dependencies. No production account credentials are read."""
import argparse
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import time
import urllib.request
import urllib.error

ROOT = Path(__file__).resolve().parents[1]
ACCOUNTS = Path(os.environ.get("SILICON_ACCOUNTS_DIR", ROOT.parent / "silicon-accounts"))
DEV = ROOT / ".dev"
PG = Path(os.environ.get("PG_BIN", "/opt/homebrew/opt/postgresql@16/bin"))
PORTS = {"postgres": 5548, "accounts_api": 8649, "accounts": 8650,
         "api": 8660, "web": 8661, "ting": 8662}


def run(args, cwd=ROOT, env=None):
    return subprocess.run([str(arg) for arg in args], cwd=cwd, env=env, check=True)


def private_json(path, value):
    temporary = path.with_suffix(path.suffix + ".tmp")
    with open(temporary, "w", opener=lambda name, flags: os.open(name, flags, 0o600)) as out:
        json.dump(value, out, indent=2)
        out.write("\n")
    os.chmod(temporary, 0o600)
    temporary.replace(path)


def config():
    DEV.mkdir(mode=0o700, exist_ok=True)
    path = DEV / "runtime.json"
    if not path.exists():
        private_json(path, {
            "organizations_secret": "sa_app_" + secrets.token_urlsafe(32),
            "ting_secret": "sa_app_" + secrets.token_urlsafe(32),
            "organizations_session_key": secrets.token_urlsafe(32),
            "ting_encryption_key": secrets.token_hex(32),
            "web_session_secret": secrets.token_urlsafe(32),
        })
    os.chmod(path, 0o600)
    return json.loads(path.read_text())


def accounts_env():
    return {**os.environ, "ACCOUNTS_PGDATA": str(DEV / "pg"),
            "ACCOUNTS_PGPORT": "5548", "ACCOUNTS_DB_NAME": "organizations_accounts",
            "ACCOUNTS_DATABASE_URL": "postgres://postgres@127.0.0.1:5548/organizations_accounts",
            "ACCOUNTS_PORT": "8650", "ACCOUNTS_API_PORT": "8649",
            "MOCK_OIDC_PORT": "8651", "MOCK_MESSAGING_PORT": "8652",
            "FAKE_APPS_PORT": "8653", "MOCK_IRIS_PORT": "8654",
            "DEVELOPER_PORT": "8655", "APPS_API_PORT": "8656",
            "ACCOUNTS_PUBLIC_URL": "http://localhost:8650",
            "SILICON_ORGANIZATIONS_URL": "http://localhost:8661",
            "SILICON_ORGANIZATIONS_BACKEND_URL": "http://localhost:8660",
            "SILICON_TING_BACKEND_URL": "http://localhost:8662",
            "NEXT_TELEMETRY_DISABLED": "1"}


def prepare():
    cfg = config()
    run([ACCOUNTS / "scripts/dev-db.sh"], cwd=ACCOUNTS, env=accounts_env())
    exists = subprocess.check_output([str(PG / "psql"), "-h", "127.0.0.1", "-p", "5548",
        "-U", "postgres", "-d", "postgres", "-Atc", "select 1 from pg_database where datname='organizations'"], text=True).strip()
    if exists != "1":
        run([PG / "createdb", "-h", "127.0.0.1", "-p", "5548", "-U", "postgres", "organizations"])
    apps = []
    for app_id, name, port, key in [
        ("silicon-organizations", "Silicon Organizations", 8661, "organizations_secret"),
        ("ting", "Silicon Ting", 8662, "ting_secret"),
    ]:
        apps.append({"app_id": app_id, "name": name,
            "description": "Isolated Organizations acceptance fixture",
            "homepage_url": f"http://localhost:{port}", "owner_id": "c:orgs-fixture",
            "owner_email": "orgs-fixture@example.test", "secret": cfg[key], "status": "active",
            "signin_defaults": {"methods": {"email": True, "phone": True, "google": True, "apple": True},
                "required_fields": [], "optional_fields": ["email"], "allow_signup": True,
                "redirect_uris": [f"http://localhost:{port}/auth/callback", f"http://localhost:{port}/v1/session/callback"],
                "allowed_origins": [f"http://localhost:{port}"]}})
    private_json(DEV / "apps.json", {"version": 1, "apps": apps})
    print("Local databases and private app fixture file are ready.")


def seed():
    binary = ACCOUNTS / "target/debug/accounts-seed"
    env = {**accounts_env(), "ACCOUNTS_ENVIRONMENT": "development",
           "ACCOUNTS_IRIS_BASE_URL": "http://127.0.0.1:8654"}
    run([binary, "--fake-apps", DEV / "apps.json"], cwd=ACCOUNTS, env=env)


def endpoint(url):
    try:
        with urllib.request.urlopen(url, timeout=2) as response:
            return response.status < 400
    except (OSError, urllib.error.URLError):
        return False


def launch(name, args, env, cwd, health):
    if endpoint(health):
        print(f"{name}: already healthy at {health}")
        return
    pid_file = DEV / f"{name}.pid"
    if pid_file.exists():
        try:
            os.kill(int(pid_file.read_text()), 0)
        except ProcessLookupError:
            pass
        else:
            raise RuntimeError(f"{name} still runs but is not ready. Inspect .dev/{name}.log before restarting.")
    log_path = DEV / f"{name}.log"
    with open(log_path, "ab", opener=lambda name, flags: os.open(name, flags, 0o600)) as log:
        proc = subprocess.Popen([str(arg) for arg in args], cwd=cwd, env=env,
            stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True)
    pid_file.write_text(str(proc.pid))
    for _ in range(100):
        if endpoint(health):
            print(f"{name}: ready at {health}")
            return
        if proc.poll() is not None:
            raise RuntimeError(f"{name} exited with {proc.returncode}; inspect {log_path}.")
        time.sleep(0.3)
    raise RuntimeError(f"{name} is still running but not ready; inspect {log_path}. Do not start a duplicate.")


def start_ting():
    cfg = config()
    source = Path(os.environ.get("SILICON_TING_DIR", DEV / "ting-sessions"))
    binary = source / "target/debug/ting-server"
    if not binary.exists():
        raise RuntimeError("Build current Accounts-compatible Ting in .dev/ting-acceptance first; see docs/development.md.")
    env = {**os.environ, "TING_BIND": "127.0.0.1:8662", "TING_DATABASE_PATH": str(DEV / "ting.sqlite"),
        "TING_ENCRYPTION_KEY": cfg["ting_encryption_key"], "TING_ACCOUNTS_APP_SECRET": cfg["ting_secret"],
        "TING_ACCOUNTS_URL": "http://localhost:8650", "TING_APPS_URL": "http://localhost:8656",
        "TING_PUBLIC_ORIGIN": "http://localhost:8662", "TING_FRONTEND_ORIGIN": "http://localhost:8662",
        "TING_DOCS_URL": "http://localhost:8662/docs"}
    launch("ting", [binary], env, source, "http://localhost:8662/healthz")


def start_api():
    cfg = config()
    env = {**os.environ, "ORGANIZATIONS_BIND": "127.0.0.1:8660",
        "ORGANIZATIONS_DATABASE_URL": "postgres://postgres@127.0.0.1:5548/organizations",
        "SILICON_ACCOUNTS_BACKEND_URL": "http://localhost:8650",
        "ORGANIZATIONS_APP_SECRET": cfg["organizations_secret"],
        "SILICON_ORGANIZATIONS_URL": "http://localhost:8661", "SILICON_TING_BACKEND_URL": "http://localhost:8662",
        "SILICON_ORGANIZATIONS_BACKEND_URL": "http://localhost:8660",
        "ORGANIZATIONS_SESSION_KEY": cfg["organizations_session_key"], "ORGANIZATIONS_DELIVERY": "live"}
    run([ROOT / "target/debug/organizations-api", "migrate"], env=env)
    launch("organizations-api", [ROOT / "target/debug/organizations-api"], env, ROOT, "http://localhost:8660/healthz")


def start_web():
    cfg = config()
    env = {**os.environ, "PORT": "8661", "NEXT_TELEMETRY_DISABLED": "1",
        "SILICON_ACCOUNTS_BACKEND_URL": "http://localhost:8650",
        "SILICON_ORGANIZATIONS_URL": "http://localhost:8661",
        "SILICON_ORGANIZATIONS_BACKEND_URL": "http://127.0.0.1:8660",
        "ORGANIZATIONS_SESSION_KEY": cfg["web_session_secret"],
        "ORGANIZATIONS_SESSION_DIR": str(DEV / "web-sessions")}
    launch("organizations-web", ["pnpm", "dev"], env, ROOT / "web", "http://localhost:8661")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["prepare", "accounts", "seed", "ting", "api", "web", "status"])
    parser.add_argument("--no-build", action="store_true", help="Use existing Accounts binaries")
    args = parser.parse_args()
    if args.action == "prepare":
        prepare()
    elif args.action == "accounts":
        prepare()
        command = [ACCOUNTS / "scripts/dev.sh", "--detach", "--developer=off"]
        if args.no_build:
            command.append("--no-build")
        run(command, cwd=ACCOUNTS, env=accounts_env())
        seed()
    elif args.action == "seed":
        seed()
    elif args.action == "ting":
        start_ting()
    elif args.action == "api":
        start_api()
    elif args.action == "web":
        start_web()
    else:
        for name, url in [("Accounts API", "http://localhost:8649/readyz"), ("Accounts site", "http://localhost:8650/v1/meta"),
                          ("Organizations API", "http://localhost:8660/healthz"), ("Organizations site", "http://localhost:8661"),
                          ("Ting", "http://localhost:8662/healthz")]:
            print(f"{name}: {'ready' if endpoint(url) else 'not ready'} ({url})")


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, subprocess.CalledProcessError, OSError) as error:
        print(f"error: {error}", file=sys.stderr)
        sys.exit(1)
