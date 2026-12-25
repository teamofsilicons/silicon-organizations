from local import start, source, root, dev, cfg, pg, sql, dbbase
from e2e import req,O,A
from pathlib import Path
from urllib.request import Request,urlopen
from urllib.error import HTTPError
import io,json,time,subprocess,os,uuid
f=json.loads((dev/'browser-fixture.json').read_text())
db='organizations_iface_sse'
if sql('postgres',"SELECT 1 FROM pg_database WHERE datname='"+db+"'")!='1':
 subprocess.run([pg/'createdb','-h','127.0.0.1','-p','5548','-U','postgres',db],check=True)
tg='http://localhost:18766';al='http://localhost:18767';ts=source/'.dev/ting-sessions'
start('qatings',[ts/'target/debug/ting-server'],{'TING_BIND':'127.0.0.1:18766','TING_DATABASE_PATH':str(dev/'qa-ting.sqlite'),'TING_ENCRYPTION_KEY':cfg['ting_encryption_key'],'TING_ACCOUNTS_APP_SECRET':cfg['ting_secret'],'TING_ACCOUNTS_URL':A,'TING_APPS_URL':'http://localhost:8656','TING_PUBLIC_ORIGIN':tg,'TING_FRONTEND_ORIGIN':tg,'TING_DOCS_URL':tg+'/docs'},ts,tg+'/healthz')
start('qastream',[source/'target/debug/organizations-api'],{'ORGANIZATIONS_BIND':'127.0.0.1:18767','ORGANIZATIONS_DATABASE_URL':dbbase+db,'ORGANIZATIONS_ACCOUNTS_URL':A,'ORGANIZATIONS_APP_SECRET':cfg['organizations_secret'],'ORGANIZATIONS_CONTACTS_URL':'http://localhost:18762','ORGANIZATIONS_PUBLIC_URL':'http://localhost:8661','ORGANIZATIONS_SESSION_KEY':cfg['organizations_session_key'],'ORGANIZATIONS_DELIVERY':'live','ORGANIZATIONS_TING_URL':tg,'ORGANIZATIONS_APPS_URL':'http://localhost:8656'},root,al+'/healthz')
org=f['org'];assert org.isascii() and org.replace('-','').isalnum()
if not sql(db,"select org_id from organizations where org_id='"+org+"'"):
 p=subprocess.run([pg/'psql',dbbase+'organizations_iface_people','-Atq','-c',"COPY (SELECT org_id,state,created_at,updated_at FROM organizations WHERE org_id='"+org+"') TO STDOUT"],capture_output=True,check=True)
 subprocess.run([pg/'psql',dbbase+db,'-v','ON_ERROR_STOP=1','-Atq','-c','COPY organizations(org_id,state,created_at,updated_at) FROM STDIN'],input=p.stdout,capture_output=True,check=True)
for tries in range(35):
 try:
  r=urlopen(Request(al+'/v1/orgs/'+org+'/events',headers={'Authorization':'Bearer '+f['token'],'Accept':'text/event-stream'}),timeout=25)
  break
 except HTTPError as e:
  if e.code!=503:raise
  time.sleep(1)
else:raise RuntimeError('Dedicated Ting catalog not ready')
def event():
 for raw in iter(r.readline,b''):
  if raw.startswith(b'event:'):return raw.decode().split(':',1)[1].strip()
 raise RuntimeError('stream ended')
with r:
 assert event()=='ready'
 req(al,'/v1/orgs/'+org+'/actions',{'action':'team_create','name':'Live '+uuid.uuid4().hex[:6]},f['token'])
 assert event()=='refresh'
 print('PASS standalone Interface SSE ready and refresh for an authorized view, using isolated real Ting',flush=True)
