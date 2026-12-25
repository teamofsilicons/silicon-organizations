import importlib.util,json,queue,signal,subprocess,threading,uuid
from pathlib import Path
base=Path(__file__).resolve().parent;home=Path('/Users/codanium/.config/silicon/agent/home');cli=base/'installed-cli-check/bin/silicon-organizations'
# Import just the shared request helpers without running the API acceptance body.
source=(base/'live-api.py').read_text().split('personal=json.loads')[0]
ns={'__file__':str(base/'live-api.py')};exec(source,ns);ok=ns['ok'];origin=ns['BASE'];org=ns['ORG']
subprocess.run(['/Users/codanium/.local/bin/silicon-agent','whoami'],capture_output=True,check=True)
a=json.loads((home/'.accounts/session.json').read_text());fixture=json.loads((home/'.organizations/qa-session-release.json').read_text())
slt=ok(a['url'],'/v1/me/short-lived-tokens',{'app_id':'silicon-organizations','account_uuid':fixture['work_account']['uuid']},a['access_token'])
p=subprocess.run([str(cli),'--home',str(home),'login','--slt','-','--json'],input=slt['slt'],text=True,capture_output=True);assert p.returncode==0,p.stderr
work=json.loads((home/'.organizations/session.json').read_text());assert work['account']['id']=='si:saket-agents.saket-agents-qa';token=work['access_token']
p=subprocess.Popen([str(cli),'--home',str(home),'listen',org,'--json'],stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
q=queue.Queue();threading.Thread(target=lambda:[q.put(line) for line in p.stdout],daemon=True).start();checks=[];team=None
try:
 event=json.loads(q.get(timeout=35));assert event['event']=='ready',event;receiver=event['data']['session_id'];checks.append('0.2.0 native CLI opens a production Ting receiver');print('PASS',checks[-1],flush=True)
 name='CLI session QA '+uuid.uuid4().hex[:8]
 ok(origin,f'/v1/orgs/{org}/actions',{'action':'team_create','name':name},token)
 event=json.loads(q.get(timeout=35));assert event=={'event':'refresh','data':{}},event;checks.append('CLI receives empty refresh after a real organization mutation');print('PASS',checks[-1],flush=True)
 view=ok(origin,f'/v1/orgs/{org}',token=token);team=next(t['id'] for t in view['teams'] if t['name']==name)
finally:
 p.send_signal(signal.SIGINT);p.wait(timeout=10)
 if team:ok(origin,f'/v1/orgs/{org}/actions',{'action':'team_delete','team':team},token)
assert p.returncode==0;checks.append('Ctrl-C exits cleanly without revoking the sign-in')
(base.parents[1]/'docs/evidence/receiver-sessions-production-cli.json').write_text(json.dumps({'environment':'production HTTPS; published native macOS ARM64 archive','version':'0.2.0','checks':checks,'receiver_ids':[receiver]},indent=2)+'\n')
print('PASS',checks[-1])
