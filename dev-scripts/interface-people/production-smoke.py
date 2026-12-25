from pathlib import Path
import json,urllib.request as h,urllib.error,urllib.parse as u,subprocess,uuid,hashlib,sys
ORG='https://organizations.teamofsilicons.com'
APPS='https://apps.teamofsilicons.com'
SHARED='/Users/codanium/.config/silicon/agent/home'
ORG_ID='silicon-organizations'
EVIDENCE={}
def fetch(url,body=None,token=None,method=None,expected=200,headers=None):
 hd={**(headers or {})}
 if token:hd['Authorization']='Bearer '+token
 if body is not None:hd.update({'Idempotency-Key':uuid.uuid4().hex,'Content-Type':'application/json'})
 r=h.Request(url, data=json.dumps(body).encode() if body is not None else None, headers=hd, method=method)
 try:response=h.urlopen(r,timeout=35)
 except urllib.error.HTTPError as err:response=err
 with response as response:
  code=response.status;raw=response.read();headers=response.headers
 if code != expected:
  try:e=json.loads(raw).get('error');c=e.get('code') if isinstance(e,dict) else e
  except Exception:c='unavailable'
  raise RuntimeError((r.get_method(),u.urlsplit(url).path,code,c,'expected',expected))
 try: data=json.loads(raw)
 except ValueError:data=raw
 return data,headers
def api(path,**opts):return fetch(ORG+'/v1'+path,**opts)[0]
def cli_slt(app):
 p=subprocess.run(['/Users/codanium/.apps/bin/silicon-accounts','--home',SHARED,'login','--app',app,'--quiet','--json'],capture_output=True,timeout=30)
 if p.returncode:raise RuntimeError('Shared Accounts app login failed')
 v=json.loads(p.stdout)
 value=v if isinstance(v,str) else v.get('slt') or v.get('token')
 if not value:raise RuntimeError(('SLT missing from Accounts result',list(v) if isinstance(v,dict) else type(v).__name__))
 return value
assert fetch(ORG+'/healthz')[0] is not None and fetch(ORG+'/readyz')[0] is not None
meta=api('/meta');assert meta['app_id']==ORG_ID and meta['interface_api_documentation_url']==ORG+'/docs/interfaces' and meta['openapi_url']==ORG+'/v1/openapi.json'
spec=api('/openapi.json');assert spec==json.loads(Path('docs/openapi.json').read_text())
assert api('/orgs/availability/INVALID!')=={'available':False}
assert isinstance(api('/apps?q=briefcase'),(dict,list))
EVIDENCE['live_contract']={'paths':len(spec['paths']),'operations':sum(map(len,spec['paths'].values())),'management_actions':len(spec['components']['schemas']['Action']['oneOf'])}
api('/people',expected=401);api('/contacts/connection',expected=401)
for path in ['/me','/contacts']:
 _,headers=fetch(ORG+'/v1'+path,method='OPTIONS',headers={'Origin':'https://interface.example','Access-Control-Request-Method':'POST','Access-Control-Request-Headers':'authorization,content-type,idempotency-key'})
 assert headers.get('Access-Control-Allow-Origin')=='*' and not headers.get('Access-Control-Allow-Credentials')
summary,_=fetch(APPS+'/v1/apps/silicon-organizations');app=summary.get('app',summary)
assert app['published']
t=api('/auth/slt',body={'slt':cli_slt(ORG_ID)})
T=t['access_token'];refresh=t['refresh_token']
agent=json.loads(subprocess.check_output(['/Users/codanium/.local/bin/silicon-agent','whoami'],text=True))
assert agent['id']=='si:saket-agents'
initial=None
try:
 me=api('/me',token=T);assert me['account']['uuid']==agent['uuid'] and me['account']['id']==agent['id'];assert isinstance(api('/orgs',token=T)['organizations'],list)
 _,hdr=fetch(ORG+'/v1/me',token=T);assert 'no-store' in hdr.get('Cache-Control','')
 api('/me',token=refresh,expected=401)
 # The contact owner remains the shared test identity throughout this probe.
 initial=api('/contacts/connection',token=T)['connected']
 initial_profile=api('/people/resolve?id='+u.quote(agent['id']),token=T)
 assert initial_profile['uuid']==agent['uuid']
 if not initial:assert api('/contacts/connection',body={'enabled':True},token=T)['connected']
 assert api('/contacts?limit=1',token=T)['connected']
 resolved=api('/people/resolve?id='+u.quote(agent['id']),token=T)
 assert resolved['uuid']==agent['uuid'] and resolved['id']==agent['id'] and resolved['kind']=='silicon'
 second=api('/people/resolve?id=c%3Asaket',token=T);assert second['id']=='c:saket' and second['kind']=='carbon'
 assert api('/people?limit=2',token=T)['contacts_status']=='connected'
 code=subprocess.run(['node','.screens/verify-live-browser.mjs'],cwd='web',input=json.dumps({'token':T,'uuid':agent['uuid'],'photos':[resolved['pfp_url'],second['pfp_url']]}),text=True,timeout=75).returncode
 assert code==0
 EVIDENCE['live_authenticated']={'account':agent['id'],'workspace':True,'account_scoped_contacts':True,'carbon_and_silicon_profile_lookup':True,'silicon_has_photo':bool(resolved['pfp_url']),'carbon_has_photo':bool(second['pfp_url']),'cross_origin_browser':True,'carbon_and_silicon_photos_rendered':True,'refresh_token_rejected':True}
finally:
 try:
  if initial is False:
   assert api('/contacts/connection',body={'enabled':False},token=T)['connected']==False
  if initial is not None:assert api('/contacts/connection',token=T)['connected']==initial
 finally:
  assert api('/auth/logout',body={},token=T)['signed_out']
  api('/me',token=T,expected=401)
EVIDENCE['live_authenticated']['contact_connection_restored']=True
EVIDENCE['live_authenticated']['ended_session_rejected']=True
Path('.dev/live-smoke-result.json').write_text(json.dumps(EVIDENCE,indent=2)+'\n')
print(json.dumps(EVIDENCE))
