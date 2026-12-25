import hashlib,json,os,shutil,urllib.request,zipfile
from pathlib import Path
os.umask(0o077)
plan=json.loads(Path('/var/tmp/orgs-020-transfer.json').read_text());r=plan['revision'];stage=Path('/var/tmp/organizations-'+r);stage.mkdir(parents=True,exist_ok=True)
with urllib.request.urlopen(plan['download'],timeout=90) as response,(stage/'artifact.zip').open('wb') as out:shutil.copyfileobj(response,out)
with zipfile.ZipFile(stage/'artifact.zip') as z:
 assert set(z.namelist())=={r+'.tar.gz','release.json'},z.namelist()
 with z.open(r+'.tar.gz') as src,(stage/'release.tar.gz').open('wb') as out:shutil.copyfileobj(src,out)
 receipt=json.loads(z.read('release.json'));assert receipt['sha256']==plan['sha256']
archive=stage/'release.tar.gz'
assert hashlib.sha256(archive.read_bytes()).hexdigest()==plan['sha256']
with archive.open('rb') as body:
 req=urllib.request.Request(plan['upload'],data=body,method='PUT',headers={'Content-Length':str(archive.stat().st_size)})
 with urllib.request.urlopen(req,timeout=90) as response:assert response.status==200
Path('/var/tmp/orgs-020-transfer.json').unlink()
print(json.dumps({'revision':r,'sha256':plan['sha256'],'bytes':archive.stat().st_size,'downloaded_and_uploaded_to_release_bucket':True}))
