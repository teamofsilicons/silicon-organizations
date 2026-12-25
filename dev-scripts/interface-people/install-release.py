#!/usr/bin/env python3
"""Verify/upload the exact release and dispatch its existing production installer."""
import hashlib
import json
from pathlib import Path
import subprocess

REVISION = Path('.dev/package-revision').read_text().strip()
BUCKET = 'silicon-organizations-production-backups-r72bmcjvcksr'
INSTANCE = 'i-009f2243b3b086b68'
AWS = ['aws','--profile','silicon-deployment','--region','us-east-2']
directory = Path('.dev/final-release-artifact')
manifest = json.loads((directory/'release.json').read_text())
assert manifest['revision'] == REVISION, 'Unexpected release revision'
archive = directory/(REVISION+'.tar.gz')
hasher=hashlib.sha256()
with archive.open('rb') as stream:
    for block in iter(lambda:stream.read(1024*1024),b''):
        hasher.update(block)
digest=hasher.hexdigest()
assert digest == manifest['sha256'], 'Release checksum mismatch'
key = 'releases/'+REVISION+'/organizations.tar.gz'
head=subprocess.run(AWS+['s3api','head-object','--bucket',BUCKET,'--key',key],capture_output=True,text=True)
if head.returncode == 0:
    obj=json.loads(head.stdout)
    assert obj['ContentLength']==archive.stat().st_size and obj['Metadata'].get('revision')==REVISION and obj['Metadata'].get('sha256')==digest, 'Existing release object differs from the verified archive'
else:
    assert '404' in head.stderr or 'Not Found' in head.stderr, 'Unable to verify the release object'
    subprocess.run(AWS+['s3','cp',str(archive),'s3://'+BUCKET+'/'+key,'--only-show-errors',
                        '--metadata','revision='+REVISION+',sha256='+digest],check=True)

script = r'''set -eu
python3 - <<'INSTALL'
import hashlib, json, os, pathlib, shlex, subprocess, tarfile, time
os.umask(0o077)
revision=__REVISION__
digest=__DIGEST__
bucket=__BUCKET__
key=__KEY__
stage=pathlib.Path('/var/tmp/organizations-interface-'+revision)
stage.mkdir(mode=0o700,parents=True,exist_ok=True)
archive=stage/'release.tar.gz'
subprocess.run(['aws','s3','cp','s3://'+bucket+'/'+key,str(archive),'--region','us-east-2','--only-show-errors'],check=True)
hasher=hashlib.sha256()
with archive.open('rb') as stream:
    for block in iter(lambda:stream.read(1024*1024),b''):
        hasher.update(block)
assert hasher.hexdigest()==digest, 'Transferred archive checksum mismatch'
with tarfile.open(archive) as bundle:
    for name in ['install.py','bin/organizations-api','build.json']:
        bundle.extract(name,stage,filter='data')
assert json.loads((stage/'build.json').read_text())['revision']==revision
linked=subprocess.run(['ldd',str(stage/'bin/organizations-api')],check=True,capture_output=True,text=True).stdout
assert 'not found' not in linked, 'Missing runtime library'
root=pathlib.Path('/opt/organizations/current')
def environment(path):
    return {line.split('=',1)[0]:shlex.split(line.split('=',1)[1])[0] for line in pathlib.Path(path).read_text().splitlines() if '=' in line}
previous=json.loads((root/'build.json').read_text())['revision']
assert previous=='b93bb5bfd5d208a85cb23a4460b9131ab267ca73', 'Active release changed since preflight'
api_before=environment('/etc/organizations/api.env')
web_before=environment('/etc/organizations/web.env')
session_directory=web_before['ORGANIZATIONS_SESSION_DIR']
session_files=set(pathlib.Path(session_directory).glob('*.json'))
before=set(pathlib.Path('/var/lib/organizations/backups').glob('*.dump'))
subprocess.run(['python3',str(stage/'install.py'),'--archive',str(archive),'--sha256',digest,
    '--revision',revision,'--secret','silicon-organizations/production/runtime','--bucket',bucket,'--region','us-east-2'],check=True)
root=pathlib.Path('/opt/organizations/current')
assert json.loads((root/'build.json').read_text())['revision']==revision
pid=subprocess.check_output(['systemctl','show','organizations-api','--property=MainPID','--value'],text=True).strip()
running_hash=hashlib.sha256(pathlib.Path('/proc/'+pid+'/exe').read_bytes()).hexdigest()
assert running_hash==hashlib.sha256((root/'bin/organizations-api').read_bytes()).hexdigest()
api=environment('/etc/organizations/api.env')
web=environment('/etc/organizations/web.env')
assert api==api_before and web==web_before, 'Existing service configuration changed'
assert api['ORGANIZATIONS_SESSION_KEY']==web['ORGANIZATIONS_SESSION_KEY']
assert web['ORGANIZATIONS_SESSION_DIR']==session_directory
preserved_count=sum(f.is_file() for f in session_files)
after=set(pathlib.Path('/var/lib/organizations/backups').glob('*.dump'))
backups=sorted(after-before,key=lambda p:p.stat().st_mtime)
assert backups, 'No new pre-deployment database backup'
backup=backups[-1]
verify_db='org_release_verify_'+str(os.getpid())
subprocess.run(['runuser','-u','postgres','--','createdb',verify_db],check=True)
try:
    with backup.open('rb') as source:
        subprocess.run(['runuser','-u','postgres','--','pg_restore','--exit-on-error','--no-owner','--no-privileges','-d',verify_db],stdin=source,check=True,capture_output=True)
    count=subprocess.check_output(['runuser','-u','postgres','--','psql','-d',verify_db,'-At','-c','select count(*) from organizations'],text=True).strip()
finally:
    subprocess.run(['runuser','-u','postgres','--','dropdb',verify_db],check=True)
states={}
for name in ['organizations-api','organizations-web','organizations-caddy','organizations-backup.timer']:
    states[name]=subprocess.check_output(['systemctl','is-active',name],text=True).strip()
    assert states[name]=='active'
receipt={'revision':revision,'archive_sha256':digest,'api_sha256':running_hash,'previous_release':previous,
    'session_key_preserved':True,'browser_session_files_preserved':preserved_count,
    'backup':backup.name,'backup_restore_verified':True,'restored_organization_count':int(count),'services':states}
pathlib.Path('/var/lib/organizations/backups/interface-release-'+revision[:7]+'.json').write_text(json.dumps(receipt,indent=2)+'\n')
print(json.dumps(receipt,indent=2))
INSTALL
'''
for label, value in [('__REVISION__',REVISION),('__DIGEST__',digest),('__BUCKET__',BUCKET),('__KEY__',key)]:
    script=script.replace(label,repr(value))
parameters=Path('.dev/interface-install-command.json')
parameters.write_text(json.dumps({'commands':[script],'executionTimeout':['900']}))
result=json.loads(subprocess.check_output(AWS+['ssm','send-command','--instance-ids',INSTANCE,
    '--document-name','AWS-RunShellScript','--parameters','file://'+str(parameters),
    '--timeout-seconds','120','--comment','Deploy Organizations Interface API and contact-aware people selection'],text=True))
receipt={'command_id':result['Command']['CommandId'],'revision':REVISION,'sha256':digest,'bucket':BUCKET,'key':key}
Path('.dev/interface-install-receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
print(json.dumps(receipt,indent=2))
