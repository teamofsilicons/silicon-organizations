import shlex, base64, json, os, secrets, subprocess, time, urllib.request, sys
from pathlib import Path
os.umask(0o077)
root=Path.cwd(); ws=Path('/Users/codanium/Documents/silicon'); source=ws/'silicon-organizations'; dev=root/'.dev'
cfg=json.loads((source/'.dev/runtime.json').read_text())
dbbase='postgres://postgres@127.0.0.1:5548/'
pg=Path('/opt/homebrew/opt/postgresql@16/bin')
def sql(db,query):
 return subprocess.check_output([pg/'psql',dbbase+db,'-v','ON_ERROR_STOP=1','-Atq'],input=query,text=True).strip()
for name in ['organizations_iface_people','contacts_org_iface_people','organizations_iface_unit']:
 if sql('postgres',"SELECT 1 FROM pg_database WHERE datname='"+name+"'")!='1':subprocess.run([pg/'createdb','-h','127.0.0.1','-p','5548','-U','postgres',name],check=True)
accountdb='accounts_org_iface_people'
runenv=next((ws/'silicon-accounts/.dev').glob('**/8650/accounts-api.env'))
raw=subprocess.check_output(['/bin/bash','-c','source "$1" && env -0','qa',runenv])
baseenv=dict(v.decode().split('=',1) for v in raw.split(b'\0') if v.startswith(b'ACCOUNTS_'))
accountenv={**os.environ,**baseenv,'ACCOUNTS_DATABASE_URL':dbbase+accountdb,'ACCOUNTS_BIND_ADDR':'127.0.0.1:18759',
 'ACCOUNTS_PUBLIC_URL':'http://localhost:18759','ACCOUNTS_ENVIRONMENT':'development',
 'ACCOUNTS_WORKER_ENABLED':'false','ACCOUNTS_PROFILE_DIRECTORY_APP_IDS':'silicon-contacts,silicon-organizations',
 'ACCOUNTS_ORGANIZATIONS_URL':'http://localhost:8661'}
if sql('postgres',"SELECT 1 FROM pg_database WHERE datname='"+accountdb+"'")!='1':
 subprocess.run([pg/'createdb','-h','127.0.0.1','-p','5548','-U','postgres',accountdb],check=True)
migrate=subprocess.run([ws/'silicon-accounts/target/debug/accounts-migrate'],env=accountenv,cwd=ws/'silicon-accounts',capture_output=True)
if migrate.returncode: raise RuntimeError("Dedicated Accounts migration "+migrate.stderr.decode()[-500:])
book_path=dev/'contacts_fixture.json'
if not book_path.exists():
 assert sql(accountdb,"SELECT app_id FROM apps WHERE app_id='silicon-contacts'")=='', 'Existing local Contacts registration requires its own fixture'
 contact_app=json.loads((source/'.dev/apps.json').read_text())['apps'][0]
 contact_app.update(app_id='silicon-contacts',name='Silicon Contacts',secret='sa_app_'+secrets.token_urlsafe(32),homepage_url='http://localhost:18762')
 book_path.write_text(json.dumps({'version':1,'apps':[contact_app]}))
if sql(accountdb,"SELECT app_id FROM apps WHERE app_id='silicon-contacts'")=='':
 apps=json.loads((source/'.dev/apps.json').read_text())['apps']+json.loads(book_path.read_text())['apps']
 (dev/'apps_fixture.json').write_text(json.dumps({'apps':apps}))
 cp=subprocess.run([ws/'silicon-accounts/target/debug/accounts-seed','--fake-apps',dev/'apps_fixture.json'],env=accountenv,cwd=ws/'silicon-accounts',capture_output=True)
 if cp.returncode:
  import re
  print(re.sub(r'sa_app_[\w-]+','[redacted]',cp.stderr.decode())[-1200:]);sys.exit(1)
book=json.loads(book_path.read_text())['apps'][0]
def start(name,bin,env,work,url):
 try:
  with urllib.request.urlopen(url,timeout=2) as r:
   if r.status==200:return
 except OSError:pass
 with (dev/(name+'.log')).open('ab') as log:
  p=subprocess.Popen(bin,cwd=work,env={**os.environ,**env},start_new_session=True,stdin=subprocess.DEVNULL,stdout=log,stderr=log)
 (dev/(name+'.pid')).write_text(str(p.pid))
 for i in range(80):
  try:
   with urllib.request.urlopen(url,timeout=1) as r:
    if r.status==200:print(name,'ready');return
  except OSError:time.sleep(.25)
  if p.poll() is not None: break
 raise RuntimeError(name+' did not start')
start('accounts',[ws/'silicon-accounts/target/debug/accounts-api'],accountenv,ws/'silicon-accounts','http://localhost:18759/readyz')
start('contacts',[ws/'silicon-contacts/target/debug/contacts-api'],{'DATABASE_URL':dbbase+'contacts_org_iface_people','CONTACTS_BIND':'127.0.0.1:18762','CONTACTS_PUBLIC_URL':'http://localhost:18762','CONTACTS_APP_SECRET':book['secret'],'CONTACTS_ENCRYPTION_KEY':base64.b64encode(bytes(range(32))).decode(),'ACCOUNTS_URL':'http://localhost:18759','TING_URL':'http://localhost:8662'},root,'http://localhost:18762/health')
start('org',[source/'target/debug/organizations-api'],{'ORGANIZATIONS_BIND':'127.0.0.1:18760','ORGANIZATIONS_DATABASE_URL':dbbase+'organizations_iface_people','ORGANIZATIONS_ACCOUNTS_URL':'http://localhost:18759','ORGANIZATIONS_APP_SECRET':cfg['organizations_secret'],'ORGANIZATIONS_CONTACTS_URL':'http://localhost:18762','ORGANIZATIONS_PUBLIC_URL':'http://localhost:8661','ORGANIZATIONS_SESSION_KEY':cfg['organizations_session_key'],'ORGANIZATIONS_DELIVERY':'local','ORGANIZATIONS_TING_URL':'http://localhost:8662','ORGANIZATIONS_APPS_URL':'http://localhost:8656'},root,'http://localhost:18760/healthz')
start('web',['pnpm','dev'],{'PORT':'18761','NEXT_TELEMETRY_DISABLED':'1','ORGANIZATIONS_PUBLIC_URL':'http://localhost:18761','ORGANIZATIONS_API_URL':'http://localhost:18760','ACCOUNTS_PUBLIC_URL':'http://localhost:18759','ORGANIZATIONS_SESSION_KEY':cfg['web_session_secret'],'ORGANIZATIONS_SESSION_DIR':str(dev/'sessions')},root/'web','http://localhost:18761')
