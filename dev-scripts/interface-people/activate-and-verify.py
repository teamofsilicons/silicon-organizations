from pathlib import Path
import hashlib,subprocess,sys,time,json
run='44212237242'
revision=Path('.dev/package-revision').read_text().strip()
def stdout(args):return subprocess.check_output(args,text=True,timeout=45)
for _ in range(120):
 p=subprocess.run(['gh','run','view',run,'--json','status,conclusion,headSha,attempt'],capture_output=True,text=True,timeout=35)
 if p.returncode:
  time.sleep(12);continue
 info=json.loads(p.stdout);assert info['headSha']==revision
 if info['status']=='completed':
  assert info['conclusion']=='success', info['conclusion'];break
 time.sleep(12)
else:raise RuntimeError('Production package is still pending')
print('Final production package built:',revision[:7],flush=True)
directory=Path('.dev/final-release-artifact')
repo='repos/teamofsilicons/silicon-organizations'
art=json.loads(stdout(['gh','api',repo+'/actions/runs/'+run+'/artifacts']))['artifacts']
expected=None
if any(a['name']=='organizations-production-'+revision for a in art):
 subprocess.run(['gh','run','download',run,'-n','organizations-production-'+revision,'-D',str(directory)],check=True,timeout=300)
else:
 tag='production-build-'+run+'-'+str(info['attempt'])
 release=json.loads(stdout(['gh','release','view',tag,'--json','assets,tagName,isDraft']));assert release['isDraft']
 expected=next(a['digest'] for a in release['assets'] if a['name']==revision+'.tar.gz')
 subprocess.run(['gh','release','download',tag,'--dir',str(directory)],check=True,timeout=300)
manifest=json.loads((directory/'release.json').read_text())
with (directory/(revision+'.tar.gz')).open('rb') as f:digest=hashlib.file_digest(f,'sha256').hexdigest()
assert manifest['revision']==revision and digest==manifest['sha256'] and (expected is None or expected=='sha256:'+digest)
print('Final archive checksum verified',flush=True)
subprocess.run([sys.executable,'.dev/install-release.py'],check=True,timeout=420)
for _ in range(65):
 data=subprocess.check_output([sys.executable,'.dev/check-release.py'],text=True,timeout=45)
 if 'Installer Success' in data:
  print(data,flush=True);break
 time.sleep(4)
else:raise RuntimeError('The final installer is still pending')
subprocess.run([sys.executable,'.dev/production-smoke.py'],check=True,timeout=220)
subprocess.run([sys.executable,'.dev/publish-catalog.py'],check=True,timeout=90)
print('Final HTTPS endpoints, browser integration and public catalog verified',flush=True)
