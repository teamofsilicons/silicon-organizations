from e2e import *
f=json.loads(Path('.dev/browser-fixture.json').read_text())
photo=req(O,'/v1/people/resolve?id='+u.quote(f['peer']),token=f['token'])['pfp_url']
assert photo.startswith('/v1/contacts/photos/')
peer=f['peer'].removeprefix('c:');j=signin(peer+'@example.test',peer);i=interface(j);t=orgtoken(i)
assert i['account']['uuid']==f['peer_uuid']
before=req(O,'/v1/contacts/connection',token=t)['connected']
try:
 if not before:
  req(O,photo,token=t,status=403)
  req(O,'/v1/contacts/connection',{'enabled':True},t)
 req(O,photo,token=t,status=404)
finally:
 if not before:req(O,'/v1/contacts/connection',{'enabled':False},t)
 req(A,'/v1/interface-auth/revoke',{'interface_id':'orgs-ui-qa','refresh_token':i['refresh_token']},status=(200,204))
print('PASS contact photo is confined to its owner for two real Interface sessions')
