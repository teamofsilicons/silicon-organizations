import json, uuid, urllib.request as h, urllib.parse as u, urllib.error, http.cookiejar, os, subprocess, base64, hashlib, secrets
from pathlib import Path
os.umask(0o077)
A='http://localhost:18759'; O='http://localhost:18760'; C='http://localhost:18762'; APP='silicon-organizations'
pg='/opt/homebrew/opt/postgresql@16/bin/psql'
def sql(db,s):return subprocess.check_output([pg,'postgres://postgres@127.0.0.1:5548/'+db,'-v','ON_ERROR_STOP=1','-Atq'],input=s,text=True).strip()
def req(host,path,body=None,token=None,key=None,jar=None,status=200,headers=None):
 hd={'Content-Type':'application/json',**(headers or {})}
 if token:hd['Authorization']='Bearer '+token
 if body is not None:hd['Idempotency-Key']=key or str(uuid.uuid4())
 if jar:hd['Origin']=host
 data=json.dumps(body).encode() if body is not None else None
 try:
  with (jar.open if jar else h.urlopen)(h.Request(host+path,data=data,headers=hd),timeout=40) as r: code=r.status;raw=r.read()
 except urllib.error.HTTPError as err: code=err.code;raw=err.read()
 try:v=json.loads(raw)
 except ValueError:v=raw
 if code not in (status if isinstance(status,tuple) else (status,)):
  err=v.get('error',{}) if isinstance(v,dict) else {};raise AssertionError((path.split('?')[0],code, err if isinstance(err,str) else (err.get('code'),err.get('message')),status))
 return v
def code(email):
 return next(r['code'] for r in req(A,'/v1/dev/outbox?to='+u.quote(email)+'&limit=10')['items'] if r.get('code'))
def interface(j):
 verifier=secrets.token_urlsafe(48);challenge=base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).decode().strip('=')
 redirect='http://localhost:18763/callback'
 flow=req(A,'/v1/interface-auth/flows',{'interface_id':'orgs-ui-qa','redirect_uri':redirect,'state':'orgs-e2e','code_challenge_method':'S256','code_challenge':challenge},jar=j)
 approved=req(A,'/v1/interface-auth/flows/'+flow['flow_id']+'/decision',{'approve':True},jar=j)
 code_=u.parse_qs(u.urlsplit(approved['redirect_to']).query)['code'][0]
 return req(A,'/v1/interface-auth/token',{'interface_id':'orgs-ui-qa','grant_type':'authorization_code','code':code_,'redirect_uri':redirect,'code_verifier':verifier})
def signin(email,handle):
 j=h.build_opener(h.HTTPCookieProcessor(http.cookiejar.CookieJar()))
 verifier=secrets.token_urlsafe(48)
 start=req(A,'/v1/flows',{'app_id':APP,'redirect_uri':'http://localhost:8661/auth/callback','state':'start','code_challenge':base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).decode().strip('='),'code_challenge_method':'S256'},jar=j,status=(200,201))
 path='/v1/flows/'+start.get('flow',start)['id']
 req(A,path+'/email',{'email':email},jar=j)
 flow=req(A,path+'/verify',{'code':code(email)},jar=j)['flow']
 for _ in range(10):
  step=flow['step']
  if step=='complete':return j
  if step=='signup':sub='signup';body={'display_name':handle.title(),'id':'c:'+handle}
  elif step=='details':sub='details/continue';body={'share_optional':[]}
  elif step=='review':sub='review';body={'approve':True}
  elif step=='select_account':sub='select-account';body={'account_uuid':flow['accounts'][0]['uuid']}
  else:raise AssertionError(('signin step',step))
  flow=req(A,path+'/'+sub,body,jar=j)['flow']
 raise AssertionError('incomplete login')
def orgtoken(session):return session['apps'][APP]['access_token']
def verify():
 sql('accounts_org_iface_people',"""INSERT INTO interface_auth_clients(interface_id,owner_uuid,revision,kind,name,app_ids,redirect_uris,allowed_origins,branding,signin_config,app_descriptions,active,secret_hash)
 SELECT 'orgs-ui-qa',uuid,1,'unverified','Organizations QA',ARRAY['silicon-organizations','silicon-contacts'],ARRAY['http://localhost:18763/callback'],ARRAY['http://localhost:18763'],'{}','{"public_client":true}','{}',true,sha256(gen_random_uuid()::text::bytea) FROM accounts WHERE handle='c:orgs-fixture' ON CONFLICT DO NOTHING""")
 run=uuid.uuid4().hex[:8];org='ui-'+run
 founder=signin('orgs-fixture@example.test','orgs-fixture')
 personal=interface(founder); personal_token=orgtoken(personal)
 me=req(O,'/v1/me',token=personal_token)
 assert me['account']['uuid']==personal['account']['uuid']
 req(O,'/v1/me',token=personal['apps']['silicon-contacts']['access_token'],status=401)
 req(O,'/v1/me',token=personal['refresh_token'],status=401)
 print('PASS Interface PKCE, consent, app-specific token, wrong audience and token class',flush=True)
 out=req(O,'/v1/orgs',{'org_id':org,'name':'Interface QA','handle':'founder'},personal_token)
 owner=out['work_account']['uuid']
 req(A,'/v1/me/linked-accounts/switch',{'account_uuid':owner},jar=founder)
 work=interface(founder);t=orgtoken(work)
 assert work['account']['uuid']==owner
 assert req(O,'/v1/orgs/'+org,token=t)['capabilities']['owner']
 req(O,'/v1/orgs/'+org,token=personal_token,status=403)
 print('PASS personal creation, work-account switch, owner view and role isolation',flush=True)
 peer_j=signin('peer-'+run+'@example.test','peer-'+run)
 peer_session=interface(peer_j);peer=peer_session['account'];peer_t=orgtoken(peer_session)
 third_j=signin('third-'+run+'@example.test','third-'+run)
 third=interface(third_j)['account']
 path='/v1/orgs/'+org+'/actions'
 def act(kind,**v):return req(O,path,dict(action=kind,**v),t)
 team=act('team_create',name='Design')['team']
 assert req(O,'/v1/people',token=t)['contacts_status']=='disconnected'
 req(O,'/v1/contacts/connection',{'enabled':True},t)
 def save(id,name,trust):return req(O,'/v1/contacts',{'id':id,'name':name,'trust':trust},t)
 save(peer['uuid'],'Robin from Design',2);save(third['uuid'],'Robin Research',200)
 assert [p['uuid'] for p in req(O,'/v1/people?q=rboin',token=t)['items']]==[third['uuid'],peer['uuid']]
 assert req(O,'/v1/people/resolve?id='+u.quote(peer['id']),token=t)['display_name']=='Robin from Design'
 body={'action':'invite','target':peer['id'],'target_uuid':peer['uuid'],'handle':'designer','teams':[team]}
 key=str(uuid.uuid4());inv=req(O,path,body,t,key)['invite']
 assert req(O,path,body,t,key)['invite']==inv
 listed=req(O,'/v1/people?q=robin',token=t)['items']
 assert [(p['uuid'],p['sent']) for p in listed]==[(peer['uuid'],1),(third['uuid'],0)]
 got=req(O,'/v1/people',token=peer_t)['items'];assert [(p['uuid'],p['received']) for p in got]==[(owner,1)]
 act('invite_resend',invite=inv);assert req(O,'/v1/people',token=t)['items'][0]['sent']==2
 assert req(O,'/v1/invites/'+inv,token=peer_t)['can_accept']
 req(O,'/v1/invites/'+inv+'/accept',{},peer_t)
 si=act('silicon_create',handle='scout',display_name='Studio Scout');si_uuid=next(m['uuid'] for m in si['members'] if m['id'].startswith('si:scout.'))
 save(si_uuid,'Scout Robot',5)
 act('team_member_add',team=team,member=si_uuid)
 assert any(p['uuid']==si_uuid for p in req(O,'/v1/people?org='+org+'&scope=members&kind=silicon',token=t)['items'])
 assert not req(O,'/v1/people?org='+org+'&scope=members&kind=silicon&exclude_team='+team,token=t)['items']
 act('owner_offer',member=si_uuid)
 assert req(O,'/v1/orgs/'+org+'/logs?kind=invite.',token=t)['events']
 assert req(O,'/v1/contacts',token=peer_t)['connected']==False
 print('PASS canonical Contacts, trust, fuzzy order, distinct invites, replay, inbound history, team eligibility and governance',flush=True)
 req(O,'/v1/contacts/connection',{'enabled':False},t)
 assert req(O,'/v1/people',token=t)['contacts_status']=='disconnected'
 req(O,'/v1/contacts',{'id':peer['uuid'],'name':'Changed','trust':9},t,status=403)
 req(O,'/v1/contacts/connection',{'enabled':True},t)
 assert req(O,'/v1/people/resolve?id='+u.quote(peer['id']),token=t)['display_name']=='Robin from Design'
 req(A,'/v1/interface-auth/revoke',{'interface_id':'orgs-ui-qa','refresh_token':personal['refresh_token']},status=(200,204))
 req(O,'/v1/me',token=personal_token,status=401)
 print('PASS disconnect/reconnect and real Interface revocation',flush=True)
 Path('.dev/browser-fixture.json').write_text(json.dumps({'org':org,'owner':owner,'token':t,'peer':peer['id'],'peer_uuid':peer['uuid'],'third':third['id'],'team':team,'silicon':si_uuid,'refresh':work['refresh_token']}))
if __name__=='__main__':verify()
