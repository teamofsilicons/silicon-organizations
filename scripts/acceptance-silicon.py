#!/usr/bin/env python3
"""Public API + official CLI local acceptance. No service credentials or SQL."""
import base64,hashlib,http.cookiejar,json,secrets,subprocess,tempfile,time
import urllib.request,urllib.error,urllib.parse
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]; API='http://localhost:8649';SITE='http://localhost:8650';ORGAPI='http://localhost:8660'
SUFFIX=secrets.token_hex(4);ORG='qasil-'+SUFFIX;RESULTS=[]
class Browser:
 def __init__(self):self.http=urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
 def request(self,path,body=None,method=None,bearer=None,key=None):
  headers={'Origin':SITE,'Accept':'application/json'}
  if bearer:headers['Authorization']='Bearer '+bearer
  if key:headers['Idempotency-Key']=key
  data=None
  if body is not None:data=json.dumps(body).encode();headers['Content-Type']='application/json'
  req=urllib.request.Request(API+path,data=data,headers=headers,method=method or ('POST' if data else 'GET'))
  try:
   with self.http.open(req,timeout=45) as r:
    raw=r.read();return r.status,json.loads(raw) if raw else {}
  except urllib.error.HTTPError as e:
   raw=e.read();return e.code,json.loads(raw) if raw else {}
def must(r,status=200):
 code,v=r
 assert code==status,(code,v.get('error',{}).get('code','unexpected status'))
 return v
def check(text):RESULTS.append(text);print('PASS '+text,flush=True)
def signup(b,email):
 verifier=secrets.token_urlsafe(48)
 f=must(b.request('/v1/flows',{'app_id':'silicon-accounts','redirect_uri':SITE+'/','state':secrets.token_urlsafe(20),'code_challenge':base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).decode().rstrip('='),'code_challenge_method':'S256','timezone':'UTC','prompt':'login'}),201)['flow'];fid=f['id']
 must(b.request(f'/v1/flows/{fid}/email',{'email':email}))
 with urllib.request.urlopen('http://localhost:8652/_messages/wait?'+urllib.parse.urlencode({'to':email,'timeout_ms':10000}),timeout=15) as r:code=json.loads(r.read())['code']
 f=must(b.request(f'/v1/flows/{fid}/verify',{'code':code}))['flow'];assert f['step']=='signup'
 must(b.request(f'/v1/flows/{fid}/signup',{'display_name':'Silicon acceptance custodian','dob':'1990-05-01'}))
 return must(b.request('/v1/me'))
def login_silicon(account,stk):return must(public.request('/v1/silicons/login',{'id':account['id'],'stk':stk}))
def slt(token,target=None):return must(public.request('/v1/me/short-lived-tokens',{'app_id':'silicon-organizations',**({'account_uuid':target} if target else {})},bearer=token),201)['slt']
def cli(home,args,secret=None,expected=0,key=None):
 command=[str(ROOT/'target/debug/silicon-organizations'),'--organizations-backend-url',ORGAPI,'--home',str(home),'--json']
 if key:command+=['--idempotency-key',key]
 result=subprocess.run(command+args,input=secret,text=True,capture_output=True,timeout=90)
 assert result.returncode==expected,('CLI status',result.returncode,'expected',expected,'command',args[:2],'error',result.stderr[:350])
 return json.loads(result.stdout) if result.returncode==0 else None
public=Browser();carbon=Browser();custodian=signup(carbon,f'qasil-{SUFFIX}@example.test')
created=must(public.request('/v1/silicons',{'id':'si:qasil-founder-'+SUFFIX,'display_name':'Silicon org founder','custodian':custodian['id'],'timezone':'UTC'},key=ORG+'-selfcreate'),201)
assert public.request('/v1/silicons/login',{'id':created['silicon']['id'],'stk':created['stk']})[0]==403
must(carbon.request('/v1/me/custodian-requests/'+created['request']['id']+'/accept',{},key=ORG+'-custody'),204)
founder=login_silicon(created['silicon'],created['stk']);founder_account=must(public.request('/v1/me',bearer=founder['access_token']))
assert founder_account['custodian']['uuid']==custodian['uuid'] and not founder_account.get('org')
check('Personal Silicon self-creation requires explicit Carbon custody acceptance before sign-in')
with tempfile.TemporaryDirectory(prefix='orgs-silicon-acceptance-') as temp:
 home=Path(temp)/'personal';home.mkdir();ownerhome=Path(temp)/'owner';ownerhome.mkdir();targethome=Path(temp)/'target';targethome.mkdir()
 cli(home,['login','--slt','-'],slt(founder['access_token']))
 created_org=cli(home,['orgs','create',ORG,'--name','Silicon acceptance '+SUFFIX,'--handle','founder'],key=ORG+'-create')
 work=created_org['work_account'];assert work['uuid']!=founder_account['uuid'] and work['kind']=='silicon'
 assert created_org['org']['members'][work['uuid']]['owner'] is True
 own=must(public.request('/v1/me/linked-accounts/switch',{'account_uuid':work['uuid']},bearer=founder['access_token']))
 assert own['account']['org_custodian']['org_id']==ORG and own['account'].get('custodian') is None
 check('Official Organizations CLI creates an org from a personal Silicon and a distinct linked org-custodied owner')
 cli(home,['orgs','show',ORG],expected=1)
 cli(ownerhome,['login','--slt','-'],slt(founder['access_token'],work['uuid']))
 ownerstatus=cli(ownerhome,['whoami']);assert ownerstatus['account']['uuid']==work['uuid']
 snapshot=cli(ownerhome,['orgs','show',ORG]);assert snapshot['capabilities']['owner'] is True
 check('Personal-to-linked-work SLT signs the owner into Organizations; personal identity cannot administer directly')
 org_silicon=cli(ownerhome,['silicons','create',ORG,'worker','--name','Linked worker'],key=ORG+'-worker')['account']
 personal=must(carbon.request('/v1/me/silicons',{'id':'si:qasil-target-'+SUFFIX,'display_name':'Personal link target','timezone':'UTC'},key=ORG+'-personal-target'),201)
 target=personal['silicon'];target_tokens=login_silicon(target,personal['stk'])
 requested=cli(ownerhome,['silicons','link',ORG,org_silicon['uuid'],target['id']],key=ORG+'-link')
 request=requested['request_id']
 assert public.request('/v1/me/short-lived-tokens',{'app_id':'silicon-organizations','account_uuid':org_silicon['uuid']},bearer=target_tokens['access_token'])[0]==403
 assert public.request('/v1/me/linked-accounts/requests/'+request+'/accept',{},bearer=own['tokens']['access_token'])[0]==403
 pending=must(carbon.request('/v1/me/linked-accounts/requests'));assert any(i['id']==request for i in pending['items'])
 must(carbon.request('/v1/me/linked-accounts/requests/'+request+'/accept',{}))
 cli(targethome,['login','--slt','-'],slt(target_tokens['access_token'],org_silicon['uuid']))
 assert cli(targethome,['whoami'])['account']['uuid']==org_silicon['uuid']
 check('Org Silicon link request grants nothing until current personal custodian accepts; linked-target SLT then signs in correctly')
 # Exercise the alternative recipient authority: the personal Silicon itself.
 org_other=cli(ownerhome,['silicons','create',ORG,'self-approved','--name','Self approved worker'],key=ORG+'-other')['account']
 direct=cli(ownerhome,['silicons','link',ORG,org_other['uuid'],target['id']],key=ORG+'-self-link')['request_id']
 must(public.request('/v1/me/linked-accounts/requests/'+direct+'/accept',{},bearer=target_tokens['access_token']))
 cli(targethome,['login','--slt','-'],slt(target_tokens['access_token'],org_other['uuid']))
 assert cli(targethome,['whoami'])['account']['uuid']==org_other['uuid']
 group=must(public.request('/v1/me/linked-accounts',bearer=target_tokens['access_token']));assert group['main_uuid']==target['uuid'] and len(group['accounts'])==3
 check('Personal Silicon may also approve its own link; several work identities retain one personal main')
 visible=cli(ownerhome,['orgs','show',ORG]);logs=cli(ownerhome,['logs',ORG]);serialized=json.dumps([visible,logs])
 assert target['uuid'] not in serialized and target['id'] not in serialized and founder_account['uuid'] not in serialized
 check('Org member views and logs do not reveal the linked personal Silicon identities')
path=ROOT/'docs/evidence/silicon-interop.json';path.write_text(json.dumps({'checked_at':time.strftime('%Y-%m-%dT%H:%M:%SZ',time.gmtime()),'environment':'isolated localhost Accounts8649 / Organizations8660 / messaging8652','organization':ORG,'interface':'public Accounts API and official Organizations CLI/Rust client; no internal bridge calls, SQL or service credentials','checks':RESULTS,'passed':len(RESULTS)},indent=2)+'\n')
print('Evidence: '+str(path))
