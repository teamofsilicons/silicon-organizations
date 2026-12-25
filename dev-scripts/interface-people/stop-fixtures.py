from pathlib import Path
import subprocess,os,signal,time,sys,json
from e2e import req,A
f=json.loads(Path('.dev/browser-fixture.json').read_text())
req(A,'/v1/interface-auth/revoke',{'interface_id':'orgs-ui-qa','refresh_token':f['refresh']},status=(200,204))
stopped=[]
for name,port in [('qastream',18767),('qatings',18766),('web',18761),('org',18760),('contacts',18762),('accounts',18759)]:
 pf=Path('.dev')/(name+'.pid')
 if not pf.exists():continue
 pid=int(pf.read_text())
 probe=subprocess.run(['lsof','-nP','-iTCP:'+str(port),'-sTCP:LISTEN','-t'],text=True,capture_output=True)
 listeners=[int(v) for v in probe.stdout.split()]
 if not listeners:continue
 assert os.getpgid(pid)==pid and all(os.getpgid(l)==pid for l in listeners),(name,'not the disposable listener')
 os.killpg(pid,signal.SIGTERM);stopped.append(name)
print('Stopped dedicated local fixtures:',', '.join(stopped))
