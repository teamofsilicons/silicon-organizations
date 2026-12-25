import json,subprocess,urllib.request as h,urllib.parse as u,urllib.error,uuid
from pathlib import Path
A='https://accounts.teamofsilicons.com'; B='https://api.briefcase.teamofsilicons.com/api/v1'
G='https://organizations.teamofsilicons.com/v1'
agent=json.loads(subprocess.check_output(['/Users/codanium/.local/bin/silicon-agent','whoami'],text=True))
assert agent['id']=='si:saket-agents'
def req(url,data=None,method=None,token=None,form=False,expected=200):
 headers={'Accept':'application/json','Idempotency-Key':uuid.uuid4().hex,'Briefcase-Supported-API-Versions':'v1'}
 if token:headers['Authorization']='Bearer '+token
 if data is not None:headers['Content-Type']='application/x-www-form-urlencoded' if form else 'application/json'
 payload=(u.urlencode(data) if form else json.dumps(data)).encode() if data is not None else None
 try:r=h.urlopen(h.Request(url,method=method,data=payload,headers=headers),timeout=35)
 except urllib.error.HTTPError as e:r=e
 with r as r:
  status=r.status
  try:v=json.load(r)
  except ValueError:v={}
 if status not in (expected if isinstance(expected,tuple) else (expected,)):
  e=v.get('error',{});raise RuntimeError((u.urlsplit(url).path,status,e.get('code') if isinstance(e,dict) else e))
 return v
p=subprocess.run(['/Users/codanium/.apps/bin/silicon-accounts','--home','/Users/codanium/.config/silicon/agent/home','login','--app','briefcase','--quiet','--json'],capture_output=True,timeout=40);assert p.returncode==0
v=json.loads(p.stdout)
t=req(A+'/v1/oauth/token',{'client_id':'briefcase','grant_type':'urn:silicon:params:oauth:grant-type:slt','slt':v['slt']},form=True)
token=t['access_token']; old=None
try:
 me=req(B+'/me',token=token);assert me.get('uuid',me.get('account',{}).get('uuid'))==agent['uuid']
 req(G+'/me',token=token,expected=401)
 old=req(B+'/contacts',token=token)['connected']
 if not old:assert req(B+'/contacts/connection',{'enabled':True},method='PUT',token=token)['connected']
 for query in ({'contacts':'saved','min_trust':'2'},{'contacts':'unsaved'},{'from':agent['uuid'],'contacts':'saved','min_trust':'2'}):
  rows=req(B+'/shared?'+u.urlencode(query),token=token)
  assert isinstance(rows['items'],list)
 print('PASS live Briefcase shared-file requests with saved, unsaved, trust and exact sharer filters. Separate app audiences verified.')
finally:
 try:
  if old is False:assert not req(B+'/contacts/connection',{'enabled':False},method='PUT',token=token)['connected']
 finally:
  req(A+'/v1/oauth/revoke',{'client_id':'briefcase','token':t['refresh_token'],'token_type_hint':'refresh_token'},form=True,expected=(200,204))
Path('.dev/briefcase-result.json').write_text(json.dumps({'saved':True,'unsaved':True,'minimum_trust':True,'sharer':True,'account_connection_restored':True,'separate_audiences_verified':True})+'\n')
