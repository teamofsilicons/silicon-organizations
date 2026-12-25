import subprocess,json
from pathlib import Path
aws=['aws','--profile','silicon-deployment','--region','us-east-2']
script="""set -eu
python3 - <<'REMOTE'
import json, pathlib, subprocess, shutil
root=pathlib.Path('/opt/organizations/current').resolve()
services=['organizations-api','organizations-web','organizations-caddy','organizations-backup.timer']
result={'current':str(root),'revision':json.loads((root/'build.json').read_text())['revision'],'free_mib':shutil.disk_usage(root).free//1048576}
for name in services:
 result[name]=subprocess.check_output(['systemctl','is-active',name],text=True).strip()
p=subprocess.check_output(['systemctl','show','organizations-api','--property=MainPID','--value'],text=True).strip()
result['api_binary']=str(pathlib.Path('/proc/'+p+'/exe').resolve())
result['api_env_names']=sorted(line.partition('=')[0] for line in pathlib.Path('/etc/organizations/api.env').read_text().splitlines() if '=' in line)
print(json.dumps(result))
REMOTE"""
out=json.loads(subprocess.check_output(aws+['ssm','send-command','--instance-ids','i-009f2243b3b086b68','--document-name','AWS-RunShellScript','--parameters',json.dumps({'commands':[script]}),'--comment','Check Organizations current release before Interface API deployment'],text=True))
Path('.dev/ssm-preflight-id').write_text(out['Command']['CommandId'])
