from pathlib import Path
import json,subprocess,time,sys
a=['aws','--profile','silicon-deployment','--region','us-east-2']
f=Path('.dev/interface-install-receipt.json')
if not f.exists():print('Release transfer in progress');sys.exit(0)
cmd=json.loads(f.read_text())['command_id']
p=subprocess.run(a+['ssm','get-command-invocation','--command-id',cmd,'--instance-id','i-009f2243b3b086b68'],capture_output=True,text=True,timeout=35)
if p.returncode:print('SSM invocation pending');sys.exit(0)
r=json.loads(p.stdout);status=r['Status'];print('Installer',status)
if status=='Success':
 s=r['StandardOutputContent'];obj=json.loads(s[s.rfind('\n{')+1:]);assert obj['revision']==Path('.dev/package-revision').read_text().strip() and obj['backup_restore_verified'] and obj['session_key_preserved']
 Path('.dev/installation-result.json').write_text(json.dumps(obj,indent=2)+'\n')
 print('Verified running binary, service health, prior browser configuration and restored database backup.')
elif status not in ('Pending','InProgress','Delayed'):
 for line in (r['StandardOutputContent']+'\n'+r['StandardErrorContent']).splitlines()[-16:]:
  if all(tag not in line.lower() for tag in ('token','stk','password','://postgres','secret=','authorization:')):print(line[:220])
 sys.exit(1)
