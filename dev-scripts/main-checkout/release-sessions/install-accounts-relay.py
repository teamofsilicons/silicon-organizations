import fcntl,hashlib,json,os,shutil,subprocess,time,urllib.request
from pathlib import Path
os.umask(0o077)
lock=Path('/opt/accounts/orgs-ting-relay.lock').open('w');fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
base=Path('/opt/accounts/releases/user-storage-dev-72369a005618-76411478a999')
current=Path('/opt/accounts/current')
assert current.resolve()==base,'Production changed; rebase this overlay first.'
def digest(p):return hashlib.sha256(Path(p).read_bytes()).hexdigest()
assert digest(base/'bin/accounts-api')=='27c2a78dcf8ead75f85d46863b4398235e7864656f766f102d64b45d2749f7b9'
binary=Path('/var/tmp/orgs-ting-relay-7f1aa7c/accounts-api')
assert digest(binary)=='c0db8bbb81b49c23002886cd7208d126899f3dc49647942a148d4290609df0b6'
subprocess.run(['ldd',str(binary)],check=True)
release=Path('/opt/accounts/releases/orgs-ting-relay-7f1aa7c-c0db8bbb81b4')
assert not release.exists(),'Release already exists; inspect rather than overwrite.'
subprocess.run(['cp','-a',str(base),str(release)],check=True)
shutil.copy2(binary,release/'bin/accounts-api');os.chmod(release/'bin/accounts-api',0o755)
metadata=json.loads((base/'build.json').read_text())
metadata['accounts_revision']='7f1aa7c'
metadata['binaries']['accounts-api']=digest(binary)
metadata['api_overlay']={'baseline_release':base.name,'revision':'7f1aa7c','sha256':digest(binary),'database_migrations':False}
(release/'build.json').write_text(json.dumps(metadata,sort_keys=True)+'\n');os.chmod(release/'build.json',0o644)
# Require identical non-API files, including both frontends and all migration binaries.
count=0
for p in base.rglob('*'):
 rel=p.relative_to(base)
 if str(rel) in ('bin/accounts-api','build.json'):continue
 q=release/rel
 if p.is_symlink():assert q.is_symlink() and os.readlink(p)==os.readlink(q)
 elif p.is_file():assert digest(p)==digest(q);count+=1
stamp=time.strftime('%Y%m%dT%H%M%SZ',time.gmtime())
backup=Path('/var/lib/accounts/backups')/('pre-orgs-ting-'+stamp+'.dump')
with backup.open('wb') as f:subprocess.run(['runuser','-u','postgres','--','pg_dump','-Fc','silicon_accounts'],stdout=f,check=True)
subprocess.run(['aws','s3','cp',str(backup),'s3://silicon-accounts-production-backups-zgctnskyqqre/backups/'+backup.name,'--region','us-east-2','--only-show-errors'],check=True)
assert current.resolve()==base,'Concurrent production update; activation refused.'
Path('/opt/accounts/previous-release').write_text(str(base)+'\n')
next_link=Path('/opt/accounts/current.orgs-ting-next');next_link.symlink_to(release);os.replace(next_link,current)
subprocess.run(['systemctl','restart','accounts-api'],check=True)
for _ in range(45):
 try:
  with urllib.request.urlopen('http://127.0.0.1:8589/readyz',timeout=3) as r:
   if r.status==200:break
 except Exception:pass
 time.sleep(2)
else:
 subprocess.run(['systemctl','stop','accounts-api'],check=True)
 raise RuntimeError('Readiness failed; API stopped for inspection.')
print(json.dumps({'release':release.name,'api_sha256':digest(release/'bin/accounts-api'),'preserved_files':count,'backup':backup.name,'ready':True}))
