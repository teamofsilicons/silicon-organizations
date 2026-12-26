"""Exercise the release installer using fake system services and a temporary filesystem."""
import base64
import fcntl
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('organizations_install', Path(__file__).with_name('install.py'))
installer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(installer)

class InstallTest(unittest.TestCase):
    def test_installs_units_routing_backups_without_exposing_secrets(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            revision = 'a' * 40
            archive = root / 'release.tar.gz'
            with tarfile.open(archive, 'w:gz') as tar:
                data = json.dumps({'revision': revision}).encode()
                info = tarfile.TarInfo('build.json')
                info.size = len(data)
                tar.addfile(info, io.BytesIO(data))
            digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            key = base64.urlsafe_b64encode(bytes(range(32))).decode().rstrip('=')
            value = {'ORGANIZATIONS_APP_SECRET': 'secret-not-for-output', 'ORGANIZATIONS_DATABASE_URL': 'postgresql://organizations:test-private-password@127.0.0.1:5432/organizations', 'ORGANIZATIONS_SESSION_KEY': key}
            commands = []
            def fake_path(value):
                value = str(value)
                return root / value.lstrip('/') if not value.startswith(str(root)) and value.startswith(('/etc/', '/opt/', '/var/', '/usr/', '/run/')) else Path(value)
            def fake_run(*args, **kwargs):
                commands.append(args)
                return None
            args = ['install.py', '--archive', str(archive), '--sha256', digest, '--revision', revision, '--secret', 'arn:test', '--bucket', 'orgs-bucket', '--region', 'us-east-2']
            with patch.object(installer, 'P', side_effect=fake_path), patch.object(installer, 'run', side_effect=fake_run), patch.object(installer, 'sql', return_value='1'), patch.object(installer, 'wait_ready'), patch.object(installer.os, 'geteuid', return_value=0), patch.object(installer.pwd, 'getpwnam'), patch.object(installer.subprocess, 'check_output', return_value=json.dumps({'SecretString': json.dumps(value)}).encode()), patch.object(sys, 'argv', args):
                installer.main()
            config = (root / 'etc/organizations-caddy/Caddyfile').read_text()
            self.assertIn('@api path /v1/* /healthz /readyz', config)
            self.assertIn('\nbackend.organizations.teamofsilicons.com {\n', config)
            self.assertEqual(config.count('reverse_proxy'), 1)
            self.assertFalse((root / 'etc/organizations/web.env').exists())
            self.assertIn(('systemctl', 'disable', '--now', 'organizations-web'), commands)
            unit = (root / 'etc/systemd/system/organizations-api.service').read_text()
            self.assertIn('User=organizations\n', unit)
            self.assertIn('ExecStart=/opt/organizations/current/bin/organizations-api serve\n', unit)
            migrate = (root / 'etc/systemd/system/organizations-migrate.service').read_text()
            self.assertIn('Type=oneshot\n', migrate)
            self.assertIn('User=organizations\n', migrate)
            self.assertIn('ExecStart=/opt/organizations/current/bin/organizations-api migrate\n', migrate)
            env = (root / 'etc/organizations/api.env').read_text()
            for name in ('SILICON_ORGANIZATIONS_URL', 'SILICON_ORGANIZATIONS_BACKEND_URL', 'SILICON_ACCOUNTS_BACKEND_URL'):
                self.assertIn(name + '=', env)
            self.assertIn('match header Content-Type application/json*', config)
            self.assertIn('OnCalendar=hourly', (root / 'etc/systemd/system/organizations-backup.timer').read_text())
            self.assertEqual((root / 'etc/organizations/api.env').stat().st_mode & 0o777, 0o600)
            self.assertTrue((root / 'opt/organizations/current').is_symlink())
            self.assertNotIn('secret-not-for-output', repr(commands))
            self.assertNotIn('test-private-password', repr(commands))
            self.assertIn(('systemctl', 'restart', 'organizations-api'), commands)
            self.assertLess(commands.index(('systemctl', 'start', 'organizations-migrate')), commands.index(('systemctl', 'restart', 'organizations-api')))
            self.assertIn(('systemctl', 'restart', 'organizations-caddy'), commands)


    def test_readiness_failure_never_automatically_restores_previous_code(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            revision = 'b' * 40
            archive = root / 'release.tar.gz'
            with tarfile.open(archive, 'w:gz') as tar:
                data = json.dumps({'revision': revision}).encode()
                info = tarfile.TarInfo('build.json')
                info.size = len(data)
                tar.addfile(info, io.BytesIO(data))
            digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            value = {'ORGANIZATIONS_APP_SECRET': 'secret', 'ORGANIZATIONS_DATABASE_URL': 'postgresql://organizations:password@127.0.0.1:5432/organizations', 'ORGANIZATIONS_SESSION_KEY': base64.urlsafe_b64encode(bytes(32)).decode().rstrip('=')}
            old = root / 'opt/organizations/releases/old'
            old.mkdir(parents=True)
            (root / 'opt/organizations/current').symlink_to(old)
            def fake_path(value):
                value = str(value)
                return root / value.lstrip('/') if not value.startswith(str(root)) and value.startswith(('/etc/', '/opt/', '/var/', '/usr/', '/run/')) else Path(value)
            args = ['install.py', '--archive', str(archive), '--sha256', digest, '--revision', revision, '--secret', 'arn:test', '--bucket', 'orgs-bucket']
            with patch.object(installer, 'P', side_effect=fake_path), patch.object(installer, 'run'), patch.object(installer, 'sql', return_value='1'), patch.object(installer, 'wait_ready', side_effect=RuntimeError('failed')), patch.object(installer.os, 'geteuid', return_value=0), patch.object(installer.pwd, 'getpwnam'), patch.object(installer.subprocess, 'check_output', return_value=json.dumps({'SecretString': json.dumps(value)}).encode()), patch.object(sys, 'argv', args):
                with self.assertRaisesRegex(RuntimeError, 'failed'):
                    installer.main()
            self.assertEqual((root / 'opt/organizations/current').resolve(), (root / 'opt/organizations/releases' / revision).resolve())

    def test_setup_failure_after_switch_stops_services(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            revision = 'b' * 40
            archive = root / 'release.tar.gz'
            with tarfile.open(archive, 'w:gz') as tar:
                data = json.dumps({'revision': revision}).encode()
                info = tarfile.TarInfo('build.json')
                info.size = len(data)
                tar.addfile(info, io.BytesIO(data))
            digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            value = {'ORGANIZATIONS_APP_SECRET': 'secret', 'ORGANIZATIONS_DATABASE_URL': 'postgresql://organizations:password@127.0.0.1:5432/organizations', 'ORGANIZATIONS_SESSION_KEY': base64.urlsafe_b64encode(bytes(32)).decode().rstrip('=')}
            old = root / 'opt/organizations/releases/old'
            old.mkdir(parents=True)
            (root / 'opt/organizations/current').symlink_to(old)
            def fake_path(value):
                value = str(value)
                return root / value.lstrip('/') if not value.startswith(str(root)) and value.startswith(('/etc/', '/opt/', '/var/', '/usr/', '/run/')) else Path(value)
            args = ['install.py', '--archive', str(archive), '--sha256', digest, '--revision', revision, '--secret', 'arn:test', '--bucket', 'orgs-bucket']
            commands = []
            def fake_run(*cmd, **kwargs):
                commands.append(cmd)
                if cmd == ('systemctl', 'daemon-reload'):
                    raise RuntimeError('setup failed')
            with patch.object(installer, 'P', side_effect=fake_path), patch.object(installer, 'run', side_effect=fake_run), patch.object(installer, 'sql', return_value='1'), patch.object(installer, 'wait_ready'), patch.object(installer.os, 'geteuid', return_value=0), patch.object(installer.pwd, 'getpwnam'), patch.object(installer.subprocess, 'check_output', return_value=json.dumps({'SecretString': json.dumps(value)}).encode()), patch.object(sys, 'argv', args):
                with self.assertRaisesRegex(RuntimeError, 'setup failed'):
                    installer.main()
            self.assertEqual((root / 'opt/organizations/current').resolve(), (root / 'opt/organizations/releases' / revision).resolve())
            self.assertIn(('systemctl', 'stop', 'organizations-api', 'organizations-caddy'), commands)

    def test_concurrent_installer_fails_before_mutation(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock_path = Path(tmp) / 'organizations-deploy.lock'
            args = ['install.py', '--archive', 'unused', '--sha256', 'unused', '--revision', 'c' * 40, '--secret', 'arn:test', '--bucket', 'orgs-bucket']
            with lock_path.open('a+') as lock:
                fcntl.flock(lock.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
                with patch.object(installer, 'P', return_value=lock_path), patch.object(installer.os, 'geteuid', return_value=0), patch.object(installer, 'install') as execute, patch.object(sys, 'argv', args):
                    with self.assertRaisesRegex(RuntimeError, 'already running'):
                        installer.main()
                    execute.assert_not_called()

if __name__ == '__main__':
    unittest.main()
