#!/usr/bin/env python3
"""Local CLI logo and lost-response acceptance; secrets stay in memory/temp homes."""
import hashlib, http.client, http.server, json, secrets, socket, struct, subprocess, tempfile, threading, time, urllib.request, zlib
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
# Existing public Accounts signup helper only; do not execute its test scenario.
helpers=(ROOT/'scripts/acceptance-silicon.py').read_text().split('public=Browser();carbon=Browser();')[0]
exec(compile(helpers, str(ROOT/'scripts/acceptance-silicon.py'), 'exec'))
SUFFIX=secrets.token_hex(4); ORG='qalog-'+SUFFIX; RESULTS=[]; TRACE=[]; DROP=set()
class Forward(http.server.BaseHTTPRequestHandler):
 def log_message(self,*args):pass
 def do_GET(self):self.forward()
 def do_POST(self):self.forward()
 def forward(self):
  body=self.rfile.read(int(self.headers.get('Content-Length','0')))
  headers={k:v for k,v in self.headers.items() if k.lower() not in ('host','content-length','connection')}
  upstream=http.client.HTTPConnection('localhost',8660,timeout=90)
  upstream.request(self.command,self.path,body=body,headers=headers)
  reply=upstream.getresponse();status=reply.status;data=reply.read();mime=reply.getheader('Content-Type','application/json');upstream.close()
  observed={'path':self.path,'status':status,'key':self.headers.get('Idempotency-Key')}
  if self.path=='/v1/logos':
   observed['digest']=hashlib.sha256(body).hexdigest()
   if status==200:observed['logo_id']=json.loads(data)['id']
  if self.path.startswith('/v1/orgs/') and self.path.endswith('/actions'):
   observed['fields']=sorted(json.loads(body))
  TRACE.append(observed)
  if self.path in DROP and 200<=status<300:
   DROP.remove(self.path);self.close_connection=True
   try:self.connection.shutdown(socket.SHUT_RDWR)
   except OSError:pass
   self.connection.close();return
  self.send_response(status);self.send_header('Content-Type',mime);self.send_header('Content-Length',str(len(data)));self.end_headers();self.wfile.write(data)
server=http.server.ThreadingHTTPServer(('127.0.0.1',0),Forward)
threading.Thread(target=server.serve_forever,daemon=True).start()
PROXY='http://127.0.0.1:'+str(server.server_port)
def image_bytes(red):
 def chunk(kind,data):return struct.pack('!I',len(data))+kind+data+struct.pack('!I',zlib.crc32(kind+data)&0xffffffff)
 return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('!2I5B',2,2,8,2,0,0,0))+chunk(b'IDAT',zlib.compress((b'\0'+bytes([red,40,90])*2)*2))+chunk(b'IEND',b'')
def run(home,args,secret=None,ok=True,key=None):
 cmd=[str(ROOT/'target/debug/silicon-organizations'),'--organizations-backend-url',PROXY,'--home',str(home),'--json']
 if key:cmd+=['--idempotency-key',key]
 r=subprocess.run(cmd+args,input=secret,text=True,capture_output=True,timeout=100)
 assert (r.returncode==0)==ok,('unexpected CLI status',r.returncode,args[:2],r.stderr[:500])
 return json.loads(r.stdout) if ok else r.stderr
try:
 with tempfile.TemporaryDirectory(prefix='orgs-logo-cli-') as tmp:
  tmp=Path(tmp);home=tmp/'personal';home.mkdir();owner=tmp/'owner';owner.mkdir();logo=tmp/'synthetic.png';first=image_bytes(120);logo.write_bytes(first)
  carbon=Browser();signup(carbon,f'{ORG}@example.test')
  grant=must(carbon.request('/v1/me/short-lived-tokens',{'app_id':'silicon-organizations'}),201)['slt']
  run(home,['login','--slt','-'],grant)
  args=['orgs','create',ORG,'--name','Logo CLI '+SUFFIX,'--handle','founder','--logo-file',str(logo)]
  DROP.add('/v1/logos');error=run(home,args,ok=False)
  pending=json.loads((home/'.organizations/pending.json').read_text());assert len(pending)==1;parent_key=next(iter(pending.values()))
  uploaded=[x for x in TRACE if x['path']=='/v1/logos' and x['status']==200][-1]
  assert uploaded['key']!=parent_key
  check('Lost upload response retains parent key and separate stable upload key')
  logo.write_bytes(image_bytes(121));error=run(home,args,ok=False)
  assert 'idempotency' in error.lower() and not any(x['path']=='/v1/orgs' for x in TRACE)
  check('Changed file under the pending operation is rejected before organization creation')
  logo.write_bytes(first);created=run(home,args);work=created['work_account'];logo_url=created['org']['logo_url'];id=logo_url.rsplit('/',1)[-1]
  assert id==uploaded['logo_id'];assert json.loads((home/'.organizations/pending.json').read_text())=={}
  again=run(home,args,key=parent_key);assert again['work_account']['uuid']==work['uuid'] and again['org']['logo_url']==logo_url
  with urllib.request.urlopen('http://localhost:8660/v1/logos/'+id) as response:assert response.headers['Content-Type']=='image/png' and response.read().startswith(b'\x89PNG')
  check('CLI create resumes the same uploaded logo and explicit-key replay returns the same work account')
  grant=must(carbon.request('/v1/me/short-lived-tokens',{'app_id':'silicon-organizations','account_uuid':work['uuid']}),201)['slt'];run(owner,['login','--slt','-'],grant)
  logo.write_bytes(image_bytes(180));args=['orgs','update',ORG,'--name','Logo CLI updated '+SUFFIX,'--logo-file',str(logo)]
  DROP.add(f'/v1/orgs/{ORG}/actions');run(owner,args,ok=False)
  before=run(owner,['orgs','show',ORG]);updated_url=before['org']['logo_url'];assert updated_url!=logo_url
  recovered=run(owner,args);after=run(owner,['orgs','show',ORG]);assert after['org']['logo_url']==updated_url
  upload_ids=[x['logo_id'] for x in TRACE if x['path']=='/v1/logos' and x['status']==200];assert upload_ids[-1]==upload_ids[-2]
  check('Lost parent update response recovers without replacing its logo or duplicating the action')
  run(owner,['orgs','update',ORG,'--name','Logo retained '+SUFFIX])
  retained=run(owner,['orgs','show',ORG]);assert retained['org']['logo_url']==updated_url and retained['org']['name']=='Logo retained '+SUFFIX
  last_action=[x for x in TRACE if x['path']==f'/v1/orgs/{ORG}/actions'][-1]
  assert 'logo_url' not in last_action['fields'] and 'logo_id' not in last_action['fields']
  check('Name-only CLI updates omit both logo fields and retain the uploaded logo')
  before_requests=len(TRACE);bad=tmp/'private-file-name.svg';bad.write_text('<svg>private-test-contents</svg>')
  error=run(owner,['orgs','update',ORG,'--logo-file',str(bad)],ok=False);assert 'PNG, JPEG or WebP' in error and 'private-test-contents' not in error and len(TRACE)==before_requests
  with bad.open('wb') as f:f.truncate(2*1024*1024+1)
  error=run(owner,['orgs','update',ORG,'--logo-file',str(bad)],ok=False);assert '2 MB' in error and len(TRACE)==before_requests
  error=run(owner,['orgs','update',ORG,'--logo-file',str(logo),'--logo','https://example.test/logo.png'],ok=False);assert 'cannot be used' in error and len(TRACE)==before_requests
  check('Unsupported files, oversized files and conflicting URL/file flags are rejected before requests')
  run(owner,['orgs','update',ORG,'--logo','https://example.test/logo.png']);assert run(owner,['orgs','show',ORG])['org']['logo_url']=='https://example.test/logo.png'
  run(owner,['orgs','update',ORG,'--logo','']);assert run(owner,['orgs','show',ORG])['org']['logo_url'] is None
  check('Existing HTTPS URL and clear-logo CLI behavior remains available')
  result={'checked_at':time.strftime('%Y-%m-%dT%H:%M:%SZ',time.gmtime()),'environment':'isolated localhost Accounts8649 / Organizations8660; ephemeral forwarding proxy drops successful responses','organization':ORG,'interface':'official CLI and Rust client, public APIs only','checks':RESULTS,'passed':len(RESULTS)}
  (ROOT/'.dev/logo-cli-results.json').write_text(json.dumps(result,indent=2)+'\n')
  print('Passed '+str(len(RESULTS))+' checks; sanitized evidence .dev/logo-cli-results.json')
finally:server.shutdown();server.server_close()
