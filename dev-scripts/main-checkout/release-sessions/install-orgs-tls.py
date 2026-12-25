import fcntl,gzip,hashlib,json,os,shutil,subprocess,time,urllib.request
from pathlib import Path
os.umask(0o077)
lock=Path('/run/lock/organizations-deploy.lock').open('a+');fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
revision='3d6222ff4081f4afafa494cf48b6d83c63da9026';base=Path('/opt/organizations/releases/f4a43799de986c113dac7377224ac24db0fd97b6');current=Path('/opt/organizations/current')
assert current.resolve()==base,'Production changed; inspect the overlay base.'
def digest(p):return hashlib.sha256(Path(p).read_bytes()).hexdigest()
archive=Path('/var/tmp/organizations-api-tls.gz');assert digest(archive)=='7529eca30ef7d4c59a874deae0b7376dc7ade39a3ee85ae4acc514e5adc88900'
release=Path('/opt/organizations/releases')/revision;assert not release.exists()
subprocess.run(['cp','-a',str(base),str(release)],check=True)
with gzip.open(archive,'rb') as src,(release/'bin/organizations-api').open('wb') as out:shutil.copyfileobj(src,out)
os.chmod(release/'bin/organizations-api',0o755);assert digest(release/'bin/organizations-api')=='53580d50be8586029902d799029a42a77bada904a3fc6667f4eba6a7a5e1c59b'
subprocess.run(['ldd',str(release/'bin/organizations-api')],check=True)
count=0
for p in base.rglob('*'):
 rel=p.relative_to(base)
 if str(rel) in ('bin/organizations-api','build.json'):continue
 q=release/rel
 if p.is_symlink():assert q.is_symlink() and os.readlink(p)==os.readlink(q)
 elif p.is_file():assert digest(p)==digest(q);count+=1
(release/'build.json').write_text(json.dumps({'revision':revision,'architecture':'aarch64','web_revision':base.name,'accounts_client_revision':'b9da1f0935c00afb757b569c8993c42276147c64','api_sha256':digest(release/'bin/organizations-api'),'api_overlay':True})+'\n');os.chmod(release/'build.json',0o644)
stamp=time.strftime('%Y%m%dT%H%M%SZ',time.gmtime());backup=Path('/var/lib/organizations/backups')/('pre-tls-'+stamp+'.dump')
with backup.open('wb') as out:subprocess.run(['runuser','-u','postgres','--','pg_dump','-Fc','organizations'],stdout=out,check=True)
subprocess.run(['aws','s3','cp',str(backup),'s3://silicon-organizations-production-backups-r72bmcjvcksr/backups/'+backup.name,'--region','us-east-2','--only-show-errors'],check=True)
assert current.resolve()==base
Path('/opt/organizations/previous-release').write_text(str(base)+'\n')
next_link=Path('/opt/organizations/current.tls-next');next_link.symlink_to(release);os.replace(next_link,current)
subprocess.run(['systemctl','restart','organizations-api'],check=True)
for _ in range(30):
 try:
  with urllib.request.urlopen('http://127.0.0.1:8660/readyz',timeout=3) as r:
   if r.status==200:break
 except Exception:pass
 time.sleep(2)
else:
 subprocess.run(['systemctl','stop','organizations-api'],check=True);raise RuntimeError('Readiness failed; API stopped for inspection.')
print(json.dumps({'revision':revision,'api_sha256':digest(release/'bin/organizations-api'),'preserved_files':count,'backup':backup.name,'ready':True}))
