#!/usr/bin/env python3
"""Package a clean Organizations backend revision and its prebuilt ARM64 production dependencies."""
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
caddy = Path(os.environ['ORGANIZATIONS_CADDY_ARCHIVE'])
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
