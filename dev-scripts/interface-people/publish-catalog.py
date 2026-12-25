from pathlib import Path
import json,urllib.request as h,subprocess,uuid,time
app="silicon-organizations"; docs="https://organizations.teamofsilicons.com/docs/interfaces"
cat="https://apps.teamofsilicons.com/v1/apps/"+app
cli=['/Users/codanium/.apps/bin/silicon-apps','--home','/Users/codanium/.config/silicon/agent/home']
def listing():
 with h.urlopen(h.Request(cat,headers={'Cache-Control':'no-cache'}),timeout=20) as r:v=json.load(r)
 return v.get('app',v)
def run(args):
 p=subprocess.run(cli+args+['--json'],capture_output=True,timeout=80)
 try:v=json.loads(p.stdout)
 except ValueError:v={}
 if p.returncode:
  e=v.get('error',{});raise RuntimeError(('Apps CLI',e.get('code') if isinstance(e,dict) else e,p.returncode))
 return v
status=run(['login','status']);assert status['authenticated'] and status['account']['id']=='si:saket-agents'
with h.urlopen(docs,timeout=20) as r:assert r.status==200 and b'Build an Interface with Silicon Organizations' in r.read()
with h.urlopen('https://organizations.teamofsilicons.com/v1/openapi.json',timeout=20) as r:assert json.load(r)['openapi']=='3.1.0'
before=listing();assert before['app_id']==app and before['published']
if before['interface_api_documentation_url']!=docs:
 p=Path('.dev/catalog-operation-id')
 if not p.exists():p.write_text(str(uuid.uuid4()))
 run(['setup',app,'interface','--api-docs',docs,'--idempotency-key',p.read_text().strip()])
for i in range(8):
 after=listing()
 if after.get('interface_api_documentation_url')==docs:break
 time.sleep(2)
assert after.get('interface_api_documentation_url')==docs and after['published']
assert all(before[k]==after[k] for k in ['app_id','interface_use_cases','interface_license'])
print(json.dumps({'catalog':cat,'app':app,'published':True,'interface_api_documentation_url':docs}))
