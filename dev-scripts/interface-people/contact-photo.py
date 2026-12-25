import base64, json, os, struct, urllib.request, urllib.parse, uuid, zlib
from pathlib import Path
from e2e import req, A, O, C
from urllib.request import Request, urlopen
os.umask(0o077)
f=json.loads(Path('.dev/browser-fixture.json').read_text())
registered=json.loads(Path('.dev/apps_fixture.json').read_text())['apps']
app=next(a for a in registered if a['app_id']=='silicon-organizations')
auth=base64.b64encode((app['app_id']+':'+app['secret']).encode()).decode()
proof=req(A,'/v1/proofs/user-verification',{'subject_token':f['token'],'receiving_app':'silicon-contacts','scopes':['contacts.read','contacts.write'],'access_ttl_seconds':120},headers={'Authorization':'Basic '+auth},status=(200,201))
headers={'Authorization':'Proof '+proof['proof_token']}
def chunk(kind,data):return struct.pack('!I',len(data))+kind+data+struct.pack('!I',zlib.crc32(kind+data))
png=b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('!2I5B',3,3,8,2,0,0,0))+chunk(b'IDAT',zlib.compress((b'\0'+b'\x28\xb3\xda'*3)*3))+chunk(b'IEND',b'')
boundary=uuid.uuid4().hex
body=('--'+boundary+'\r\nContent-Disposition: form-data; name="file"; filename="contact.png"\r\nContent-Type: image/png\r\n\r\n').encode()+png+('\r\n--'+boundary+'--\r\n').encode()
with urlopen(Request(C+'/v1/photos',headers={**headers,'Content-Type':'multipart/form-data; boundary='+boundary},data=body)) as response:photo=json.load(response)['id']
mail='saved-'+f['org']+'@example.test'
original={'id':f['peer_uuid'],'name':'Robin from Design','trust':2,'photo_id':photo,'note':'Independent private contact note','email':mail,'phone':'12345','birthday_month':1,'birthday_day':2}
req(C,'/v1/contacts',original,headers=headers)
saved=req(O,'/v1/contacts',{'id':f['peer_uuid'],'name':'Robin from Design','trust':3},f['token'])
assert saved['pfp_url']=='/v1/contacts/photos/'+photo
canonical=req(C,'/v1/contacts/'+f['peer_uuid'],headers=headers)
assert canonical['trust']==3 and all(canonical[k]==original[k] for k in ('note','phone','email','birthday_month','birthday_day','photo_id'))
assert req(O,'/v1/people/resolve?id='+urllib.parse.quote(mail),token=f['token'])['uuid']==f['peer_uuid']
with urlopen(Request(O+saved['pfp_url'],headers={'Authorization':'Bearer '+f['token']})) as r:
 assert r.headers['Content-Type']=='image/png' and 'no-store' in r.headers['Cache-Control'] and r.read()[:8]==png[:8]
req(O,saved['pfp_url'],status=401)
print('PASS canonical custom photo upload, preservation of contact details, exact saved email, authenticated private PNG and cache policy')
