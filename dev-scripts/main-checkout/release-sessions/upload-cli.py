import hashlib,json,subprocess
from pathlib import Path
base=Path(__file__).resolve().parent
for target in ['linux-x86_64','linux-aarch64','macos-aarch64','macos-x86_64','windows-x86_64']:
 files=list(base.rglob(f'silicon-organizations-0.2.0-{target}.tar.gz'))
 assert len(files)==1,(target,len(files))
 p=files[0];ev=json.loads(Path(str(p)+'.verification.json').read_text())
 assert ev['native_verified'] and not ev['source_dirty'] and ev['source_commit']=='f4a43799de986c113dac7377224ac24db0fd97b6'
 assert hashlib.sha256(p.read_bytes()).hexdigest()==ev['sha256']
 receipt=base/f'upload-{target}.json'
 if receipt.exists():continue
 cmd=['/Users/codanium/.apps/bin/silicon-apps','--home','/Users/codanium/.config/silicon/agent/home','--json','--idempotency-key',f'orgs-cli-020-{target}-f4a43799','upload','--target',target]
 if not target.startswith('linux-'):cmd+=['--confirm-platform-checks']
 cmd+=['silicon-organizations',str(p)]
 print('Uploading verified',target,flush=True)
 r=subprocess.run(cmd,capture_output=True,text=True)
 if r.returncode:print('Upload failed',r.returncode,r.stdout[:1200],r.stderr[:500]);raise SystemExit(r.returncode)
 x=json.loads(r.stdout);receipt.write_text(json.dumps(x,indent=2)+'\n')
 print('Uploaded',target,'response fields',list(x),flush=True)
