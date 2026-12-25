import http.client,json,os,queue,socket,subprocess,threading,time,uuid,urllib.request,urllib.error
from pathlib import Path
BASE='https://organizations.teamofsilicons.com';ORG='saket-agents-qa'
HOME=Path('/Users/codanium/.config/silicon/agent/home');ROOT=Path(__file__).resolve().parents[2]
checks=[]
def check(name,ok=True):
 assert ok,name
 checks.append(name);print('PASS',name,flush=True)
def request(base,path,body=None,token=None):
 headers={'Content-Type':'application/json','Idempotency-Key':str(uuid.uuid4())}
 if token:headers['Authorization']='Bearer '+token
 req=urllib.request.Request(base+path,data=None if body is None else json.dumps(body).encode(),headers=headers)
 try:
  with urllib.request.urlopen(req,timeout=35) as r:return r.status,json.load(r)
 except urllib.error.HTTPError as e:return e.code,json.load(e)
def ok(base,path,body=None,token=None):
 status,result=request(base,path,body,token);assert 200<=status<300,(status,result.get('error'));return result
class Stream:
 def __init__(self,token):
  self.q=queue.Queue();self.c=http.client.HTTPSConnection('organizations.teamofsilicons.com',timeout=40)
  self.c.request('GET',f'/v1/orgs/{ORG}/events',headers={'Authorization':'Bearer '+token})
  self.r=self.c.getresponse();assert self.r.status==200,self.r.status
  assert self.r.getheader('content-type').startswith('text/event-stream')
  self.stopped=False;self.t=threading.Thread(target=self.read,daemon=True);self.t.start();self.ready=self.wait('ready')
 def read(self):
  event='';data=[]
  try:
   while not self.stopped:
    line=self.r.readline().decode().rstrip('\r\n')
    if not line:
     if data:self.q.put((event,json.loads('\n'.join(data))))
     event='';data=[]
     if self.r.isclosed():break
    elif line.startswith('event:'):event=line[6:].strip()
    elif line.startswith('data:'):data.append(line[5:].strip())
  except (OSError,ValueError,http.client.HTTPException):pass
 def wait(self,wanted,timeout=35):
  end=time.monotonic()+timeout
  while time.monotonic()<end:
   event,data=self.q.get(timeout=max(.1,end-time.monotonic()))
   if event==wanted:return data
   assert event not in ('closed','unavailable'),event
  raise AssertionError('No '+wanted)
 def close(self):
  self.stopped=True
  if self.c.sock:
   try:self.c.sock.shutdown(socket.SHUT_RDWR)
   except OSError:pass
  self.c.close()
personal=json.loads((HOME/'.organizations/session.json').read_text());work=json.loads((HOME/'.organizations/qa-work-tokens.json').read_text());token=work['access_token']
check('public API readiness',ok(BASE,'/readyz') is not None)
status,_=request(BASE,f'/v1/orgs/{ORG}/events',token=personal['access_token']);check('personal identity denied org receiver',status==403)
s1=Stream(token);s2=Stream(token);receiver_ids=[s1.ready['session_id'],s2.ready['session_id']];team=None
try:
 check('two simultaneous views have separate Ting receiver IDs',s1.ready['session_id']!=s2.ready['session_id'])
 name='Session release QA '+uuid.uuid4().hex[:8]
 ok(BASE,f'/v1/orgs/{ORG}/actions',{'action':'team_create','name':name},token)
 check('first live view receives an empty refresh',s1.wait('refresh')=={})
 check('second live view receives an empty refresh',s2.wait('refresh')=={})
 view=ok(BASE,f'/v1/orgs/{ORG}',token=token);team=next(t['id'] for t in view['teams'] if t['name']==name)
 old=s2.ready['session_id'];s2.close();s2=Stream(token)
 receiver_ids.append(s2.ready['session_id'])
 check('reconnection allocates a fresh receiver',s2.ready['session_id']!=old)
 subprocess.run(['/Users/codanium/.local/bin/silicon-agent','whoami'],capture_output=True,check=True)
 account=json.loads((HOME/'.accounts/session.json').read_text())
 slt=ok(account['url'],'/v1/me/short-lived-tokens',{'app_id':'ting','account_uuid':work['account']['uuid']},account['access_token'])
 ting=ok('https://ting.teamofsilicons.com','/v1/session',{'slt':slt['slt']})
 ok(BASE,f'/v1/orgs/{ORG}/actions',{'action':'team_member_add','team':team,'member':work['account']['uuid']},token)
 found=None
 for _ in range(20):
  inbox=ok('https://ting.teamofsilicons.com','/v1/inbox?app_id=silicon-organizations',token=ting['session_token'])
  for item in inbox['items']:
   if item['type']=='silicon-organizations.teamAdded':
    detail=ok('https://ting.teamofsilicons.com','/v1/inbox/'+item['id'],token=ting['session_token'])
    if team in json.dumps(detail):found=detail;break
  if found:break
  time.sleep(1)
 check('real lifecycle notification delivered to QA work inbox without receiver constraint',found is not None and found.get('session_id') is None)
finally:
 s1.close();s2.close()
 if team:ok(BASE,f'/v1/orgs/{ORG}/actions',{'action':'team_delete','team':team},token)
(ROOT/'docs/evidence/receiver-sessions-production-api.json').write_text(json.dumps({'environment':'production HTTPS Accounts/Organizations/Ting','identity':work['account']['id'],'checks':checks,'receiver_ids':receiver_ids},indent=2)+'\n')
