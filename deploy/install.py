#!/usr/bin/env python3
"""Install a verified Organizations release on its dedicated AL2023 host via SSM."""
import argparse
import base64
import fcntl
import hashlib
import json
import os
from pathlib import Path
import pwd
import re
import shutil
import subprocess
import tarfile
import time
from urllib.parse import unquote, urlsplit
from urllib.request import urlopen

P = Path

# This host answers only the backend. The pages run on Vercel; their address is here for links in mail and answers.
BACKEND = 'backend.organizations.teamofsilicons.com'
PAGES = 'organizations.teamofsilicons.com'
ACCOUNTS_BACKEND = 'backend.accounts.teamofsilicons.com'

def run(*cmd, **kwargs):
    kwargs.setdefault('check', True)
    return subprocess.run(cmd, **kwargs)

def write(path, data, mode=0o644):
    path = P(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(data)
    path.chmod(mode)

def environment(path, values):
    def quote(value):
        value = str(value)
        if any(c in value for c in '\n\r\0'):
            raise ValueError('Invalid environment value')
        return '"' + value.replace('\\', '\\\\').replace('"', '\\"') + '"'
    write(path, ''.join(k + '=' + quote(v) + '\n' for k, v in values.items()), 0o600)

def sql(query, database='postgres'):
    if database not in ('postgres', 'organizations'):
        raise ValueError('Unexpected database')
    return run('runuser', '-u', 'postgres', '--', 'psql', '-d', database, '-v', 'ON_ERROR_STOP=1', '-At', input=query, text=True, capture_output=True).stdout.strip()

def wait_ready(url):
    for _ in range(45):
        try:
            with urlopen(url, timeout=3) as response:
                if response.status == 200:
                    return
        except Exception:
            pass
        time.sleep(2)
    raise RuntimeError('Readiness check failed: ' + url)

def main():
    parser = argparse.ArgumentParser()
    for flag in ('archive', 'sha256', 'revision', 'secret', 'bucket'):
        parser.add_argument('--' + flag, required=True)
    parser.add_argument('--region', default='us-east-2')
    args = parser.parse_args()
    if os.geteuid() != 0 or not re.fullmatch(r'[0-9a-f]{40}', args.revision):
        raise ValueError('Root and a full revision are required')
    os.umask(0o077)
    lock_path = P('/run/lock/organizations-deploy.lock')
    lock_path.parent.mkdir(parents=True, exist_ok=True)
    with lock_path.open('a+') as lock:
        try:
            fcntl.flock(lock.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise RuntimeError('Another Organizations deployment is already running') from error
        install(args)

def install(args):
    with P(args.archive).open('rb') as archive_file:
        digest = hashlib.sha256()
        for block in iter(lambda: archive_file.read(1024 * 1024), b''):
            digest.update(block)
        if digest.hexdigest() != args.sha256:
            raise ValueError('Archive checksum mismatch')
    run('cloud-init', 'status', '--wait')
    release = P('/opt/organizations/releases') / args.revision
    if release.exists():
        raise ValueError('Immutable release already exists; choose a new revision')
    release.mkdir(parents=True)
    with tarfile.open(args.archive) as archive:
        archive.extractall(release, filter='data')
    if json.loads((release / 'build.json').read_text())['revision'] != args.revision:
        raise ValueError('Archive revision mismatch')
    run('chmod', '-R', 'a+rX', str(release))
    run('chmod', '755', '/opt/organizations', '/opt/organizations/releases')
    for user in ('organizations', 'organizations-caddy'):
        try:
            pwd.getpwnam(user)
        except KeyError:
            run('useradd', '--system', '--home-dir', '/var/lib/' + user, '--create-home', '--shell', '/sbin/nologin', user)
    secret = json.loads(json.loads(subprocess.check_output(['aws', 'secretsmanager', 'get-secret-value', '--region', args.region, '--secret-id', args.secret]))['SecretString'])
    required = ('ORGANIZATIONS_DATABASE_URL', 'ORGANIZATIONS_APP_SECRET', 'ORGANIZATIONS_SESSION_KEY')
    if any(not secret.get(k) for k in required):
        raise ValueError('Runtime secret is missing required fields')
    if len(base64.urlsafe_b64decode(secret['ORGANIZATIONS_SESSION_KEY'] + '===')) != 32:
        raise ValueError('Session key must be 32 bytes encoded as base64url')
    db = urlsplit(secret['ORGANIZATIONS_DATABASE_URL'])
    if db.scheme not in ('postgres', 'postgresql') or db.hostname != '127.0.0.1' or db.path != '/organizations' or db.username != 'organizations' or not db.password:
        raise ValueError('Expected the dedicated loopback Organizations database')
    password = unquote(db.password).replace("'", "''")
    api = dict(ORGANIZATIONS_BIND='127.0.0.1:8660', ORGANIZATIONS_DATABASE_URL=secret['ORGANIZATIONS_DATABASE_URL'], ORGANIZATIONS_APP_SECRET=secret['ORGANIZATIONS_APP_SECRET'], ORGANIZATIONS_SESSION_KEY=secret['ORGANIZATIONS_SESSION_KEY'], ORGANIZATIONS_ENVIRONMENT='production', ORGANIZATIONS_DELIVERY='live', SILICON_ORGANIZATIONS_URL='https://' + PAGES, SILICON_ORGANIZATIONS_BACKEND_URL='https://' + BACKEND, SILICON_ACCOUNTS_BACKEND_URL='https://' + ACCOUNTS_BACKEND)
    environment('/etc/organizations/api.env', api)
    if not P('/var/lib/pgsql/data/PG_VERSION').exists():
        run('postgresql-setup', '--initdb')
    write('/var/lib/pgsql/data/pg_hba.conf', 'local all all peer\nhost all all 127.0.0.1/32 scram-sha-256\nhost all all ::1/128 scram-sha-256\n', 0o600)
    run('systemctl', 'enable', '--now', 'postgresql')
    run('systemctl', 'reload', 'postgresql')
    if sql("SELECT 1 FROM pg_roles WHERE rolname='organizations'") != '1':
        sql("CREATE ROLE organizations LOGIN PASSWORD '" + password + "'")
    if sql("SELECT 1 FROM pg_database WHERE datname='organizations'") != '1':
        run('runuser', '-u', 'postgres', '--', 'createdb', '-O', 'organizations', 'organizations')
    backups = P('/var/lib/organizations/backups')
    backups.mkdir(parents=True, exist_ok=True)
    backups.chmod(0o700)
    stamp = time.strftime('%Y%m%dT%H%M%SZ', time.gmtime())
    with (backups / (stamp + '.dump')).open('wb') as file:
        run('runuser', '-u', 'postgres', '--', 'pg_dump', '-Fc', 'organizations', stdout=file)
    run('aws', 's3', 'cp', str(backups / (stamp + '.dump')), 's3://' + args.bucket + '/backups/predeploy-' + stamp + '.dump', '--region', args.region, '--only-show-errors')
    current = P('/opt/organizations/current')
    previous = current.resolve() if current.is_symlink() else None
    if previous:
        write('/opt/organizations/previous-release', str(previous) + '\n', 0o600)
    next_link = P('/opt/organizations/current.next')
    next_link.unlink(missing_ok=True)
    next_link.symlink_to(release)
    os.replace(next_link, current)
    try:
        activate(args)
    except Exception:
        # Compatibility depends on data as well as schema. Never start old code
        # automatically or overwrite newer data after a failed deployment.
        run('systemctl', 'stop', 'organizations-api', 'organizations-caddy', check=False)
        print('Deployment failed; services stopped. Assess schema, data, and the pre-deploy backup before recovery.')
        raise

def activate(args):
    write('/etc/systemd/system/organizations-api.service', '''[Unit]\nDescription=Silicon Organizations api\nAfter=network-online.target postgresql.service\nWants=network-online.target\n[Service]\nUser=organizations\nGroup=organizations\nWorkingDirectory=/opt/organizations/current\nEnvironmentFile=/etc/organizations/api.env\nExecStart=/opt/organizations/current/bin/organizations-api serve\nRestart=on-failure\nRestartSec=3\nTimeoutStopSec=45\nNoNewPrivileges=true\nPrivateTmp=true\nProtectHome=true\nProtectSystem=strict\nUMask=0077\n[Install]\nWantedBy=multi-user.target\n''')
    write('/etc/systemd/system/organizations-migrate.service', '''[Unit]\nDescription=Silicon Organizations database changes\nAfter=network-online.target postgresql.service\nWants=network-online.target\n[Service]\nType=oneshot\nUser=organizations\nGroup=organizations\nWorkingDirectory=/opt/organizations/current\nEnvironmentFile=/etc/organizations/api.env\nExecStart=/opt/organizations/current/bin/organizations-api migrate\nNoNewPrivileges=true\nPrivateTmp=true\nProtectHome=true\nProtectSystem=strict\nUMask=0077\n''')
    run('install', '-d', '-m', '755', '/etc/organizations-caddy')
    write('/etc/organizations-caddy/Caddyfile', '''{\n    email lords@teamofsilicons.com\n}\n''' + BACKEND + ''' {\n    # Only JSON is compressed. Live event streams stay as they are.\n    encode {\n        gzip\n        match header Content-Type application/json*\n    }\n    @api path /v1/* /healthz /readyz\n    handle @api {\n        reverse_proxy 127.0.0.1:8660 {\n            header_up X-Forwarded-For {remote_host}\n        }\n    }\n    handle {\n        respond "This address answers the Organizations API. The site is https://''' + PAGES + '''" 404\n    }\n}\n''')
    write('/etc/systemd/system/organizations-caddy.service', '''[Unit]\nDescription=Silicon Organizations HTTPS\nAfter=network-online.target\nWants=network-online.target\n[Service]\nUser=organizations-caddy\nGroup=organizations-caddy\nEnvironment=HOME=/var/lib/organizations-caddy\nExecStart=/opt/organizations/current/bin/caddy run --config /etc/organizations-caddy/Caddyfile --adapter caddyfile\nExecReload=/opt/organizations/current/bin/caddy reload --config /etc/organizations-caddy/Caddyfile --adapter caddyfile\nRestart=on-failure\nAmbientCapabilities=CAP_NET_BIND_SERVICE\nCapabilityBoundingSet=CAP_NET_BIND_SERVICE\nNoNewPrivileges=true\nPrivateTmp=true\nProtectSystem=strict\nReadWritePaths=/var/lib/organizations-caddy\n[Install]\nWantedBy=multi-user.target\n''')
    if not re.fullmatch(r'[a-z0-9.-]+', args.bucket) or not re.fullmatch(r'[a-z0-9-]+', args.region):
        raise ValueError('Invalid bucket or region')
    write('/usr/local/sbin/organizations-backup', f'''#!/bin/sh\nset -eu\numask 077\nstamp=$(date -u +%Y%m%dT%H%M%SZ)\npath=/var/lib/organizations/backups/$stamp.dump\nrunuser -u postgres -- pg_dump -Fc organizations > "$path"\naws s3 cp "$path" s3://{args.bucket}/backups/$stamp.dump --region {args.region} --only-show-errors\nfind /var/lib/organizations/backups -name '*.dump' -mtime +3 -delete\n''', 0o700)
    write('/etc/systemd/system/organizations-backup.service', '''[Unit]\nDescription=Back up Silicon Organizations database\nAfter=postgresql.service\n[Service]\nType=oneshot\nExecStart=/usr/local/sbin/organizations-backup\n''')
    write('/etc/systemd/system/organizations-backup.timer', '''[Unit]\nDescription=Hourly Silicon Organizations backup\n[Timer]\nOnCalendar=hourly\nPersistent=true\n[Install]\nWantedBy=timers.target\n''')
    run('systemctl', 'daemon-reload')
    run('systemctl', 'enable', '--now', 'organizations-backup.timer')
    # The site runs on Vercel. Its old service stops here; its files and saved sessions stay on the disk.
    run('systemctl', 'disable', '--now', 'organizations-web', check=False)
    run('systemctl', 'enable', 'organizations-api', 'organizations-caddy')
    # The server itself never changes the tables. This waits, and fails when the change fails.
    run('systemctl', 'start', 'organizations-migrate')
    run('systemctl', 'restart', 'organizations-api')
    wait_ready('http://127.0.0.1:8660/readyz')
    run('systemctl', 'restart', 'organizations-caddy')
    print('Organizations services installed; verify public HTTPS and end-to-end flows.')

if __name__ == '__main__':
    main()
