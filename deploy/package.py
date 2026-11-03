#!/usr/bin/env python3
"""Package a clean Organizations revision and its prebuilt ARM64 production dependencies."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile

root = Path(__file__).resolve().parent.parent
os.chdir(root)
if subprocess.check_output(['git', 'status', '--porcelain'], text=True).strip():
    raise SystemExit('Commit the release source before packaging.')
revision = subprocess.check_output(['git', 'rev-parse', 'HEAD'], text=True).strip()
out = root / '.dev/production'
bundle = out / 'bundle'
if bundle.exists():
    shutil.rmtree(bundle)
(bundle / 'bin').mkdir(parents=True)
shutil.copy2(root / 'target/aarch64-unknown-linux-gnu/release/organizations-api', bundle / 'bin/organizations-api')
shutil.copytree(root / 'web/.next/standalone', bundle / 'web', symlinks=True)
shutil.copytree(root / 'web/.next/static', bundle / 'web/.next/static', dirs_exist_ok=True)
if (root / 'web/public').is_dir():
    shutil.copytree(root / 'web/public', bundle / 'web/public', dirs_exist_ok=True)
node = Path(os.environ['ORGANIZATIONS_NODE_ARCHIVE'])
caddy = Path(os.environ['ORGANIZATIONS_CADDY_ARCHIVE'])
with tarfile.open(node) as archive:
    members = archive.getmembers()
    top = {m.name.split('/')[0] for m in members}
    if len(top) != 1:
        raise ValueError('Node archive contains unexpected roots')
    archive.extractall(out, filter='data')
    shutil.copytree(out / top.pop(), bundle / 'node', symlinks=True)
with tarfile.open(caddy) as archive:
    archive.extract('caddy', bundle / 'bin', filter='data')
shutil.copy2(root / 'deploy/install.py', bundle / 'install.py')
(bundle / 'build.json').write_text(json.dumps({'revision': revision, 'architecture': 'aarch64'}) + '\n')
path = out / (revision + '.tar.gz')
with tarfile.open(path, 'w:gz', dereference=False) as archive:
    for item in sorted(bundle.iterdir()):
        archive.add(item, arcname=item.name)
digest = hashlib.file_digest(path.open('rb'), 'sha256').hexdigest()
(out / 'release.json').write_text(json.dumps({'revision': revision, 'sha256': digest, 'archive': str(path)}) + '\n')
print('Package:', path, 'sha256:', digest)
