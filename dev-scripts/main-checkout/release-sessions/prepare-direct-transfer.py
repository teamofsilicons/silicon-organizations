import awscli
import botocore.session
from botocore.config import Config
import json,subprocess,urllib.request,urllib.error
from pathlib import Path
class NoRedirect(urllib.request.HTTPRedirectHandler):
 def redirect_request(self,*args,**kwargs):return None
token=subprocess.check_output(['gh','auth','token'],text=True).strip()
request=urllib.request.Request('https://api.github.com/repos/teamofsilicons/silicon-organizations/actions/artifacts/13767161065/zip',headers={'Authorization':'Bearer '+token,'Accept':'application/vnd.github+json'})
try:urllib.request.build_opener(NoRedirect).open(request,timeout=30);raise RuntimeError('Expected redirect')
except urllib.error.HTTPError as e:
 assert e.code==302,e.code
 download=e.headers['Location']
s=botocore.session.Session(profile='silicon-production');c=s.create_client('s3',region_name='us-east-2',config=Config(signature_version='s3v4',connect_timeout=10,read_timeout=25))
bucket='silicon-organizations-production-backups-r72bmcjvcksr';key='releases/f4a43799de986c113dac7377224ac24db0fd97b6.tar.gz'
upload=c.generate_presigned_url('put_object',Params={'Bucket':bucket,'Key':key},ExpiresIn=900)
plan={'download':download,'upload':upload,'revision':'f4a43799de986c113dac7377224ac24db0fd97b6','sha256':'a33561aa433883251d9004e00fd64f79a3c09696c4c2a43a08ace2e9be56b1c3'}
response=c.put_object(Bucket=bucket,Key='releases/orgs-020-direct-transfer.json',Body=json.dumps(plan).encode(),ServerSideEncryption='AES256')
Path(__file__).with_name('direct-transfer-receipt.json').write_text(json.dumps({'bucket':bucket,'key':'releases/orgs-020-direct-transfer.json','version':response.get('VersionId')}))
print('Private direct-transfer authorization prepared.')
