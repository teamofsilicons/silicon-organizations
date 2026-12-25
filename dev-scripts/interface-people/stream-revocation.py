from e2e import *
import time
f=json.loads(Path('.dev/browser-fixture.json').read_text());j=signin('orgs-fixture@example.test','orgs-fixture')
req(A,'/v1/me/linked-accounts/switch',{'account_uuid':f['owner']},jar=j)
session=interface(j);token=orgtoken(session)
stream='http://localhost:18767/v1/orgs/'+f['org']+'/events'
with h.urlopen(h.Request(stream,headers={'Accept':'text/event-stream','Authorization':'Bearer '+token}),timeout=35) as r:
 def event():
  for raw in iter(r.readline,b''):
   if raw.startswith(b'event:'):return raw.decode().split(':',1)[1].strip()
  return 'end'
 assert event()=='ready'
 req(A,'/v1/interface-auth/revoke',{'interface_id':'orgs-ui-qa','refresh_token':session['refresh_token']},status=(200,204))
 assert event()=='closed'
 req('http://localhost:18767','/v1/me',token=token,status=401)
print('PASS active SSE view closes when its real Interface session is revoked')
