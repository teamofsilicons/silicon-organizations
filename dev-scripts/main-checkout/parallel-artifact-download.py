import concurrent.futures, json, os, subprocess, urllib.request, urllib.error, zipfile
from pathlib import Path
repo='teamofsilicons/silicon-organizations'
artifact='13278321027'
token=subprocess.check_output(['gh','auth','token'],text=True).strip()
class NoRedirect(urllib.request.HTTPRedirectHandler):
 def redirect_request(self,req,fp,code,msg,headers,newurl): return None
opener=urllib.request.build_opener(NoRedirect())
request=urllib.request.Request('https://api.github.com/repos/'+repo+'/actions/artifacts/'+artifact+'/zip', headers={'Authorization':'Bearer '+token,'Accept':'application/vnd.github+json','X-GitHub-Api-Version':'2022-11-28'})
try:
 opener.open(request,timeout=20)
 raise RuntimeError('Expected a redirect')
except urllib.error.HTTPError as error:
 if error.code != 302: raise RuntimeError('Artifact request rejected') from None
 url=error.headers['Location']
size=92028652
root=Path('.dev/production-41732166985-parallel');root.mkdir(exist_ok=True)
count=8

def fetch(i):
 start=size*i//count; end=size*(i+1)//count-1
 req=urllib.request.Request(url, headers={'Range':f'bytes={start}-{end}'})
 try:
  with urllib.request.urlopen(req,timeout=90) as response:
   if response.status!=206: raise RuntimeError('Range unsupported')
   with (root/f'part-{i}').open('wb') as out:
    while block:=response.read(1024*1024):out.write(block)
  if (root/f'part-{i}').stat().st_size!=end-start+1: raise RuntimeError('Incomplete range')
  print('Completed chunk',i+1,flush=True)
 except Exception as exc:
  print('Chunk failed:',i+1,type(exc).__name__,flush=True);raise RuntimeError('Download failed') from None
with concurrent.futures.ThreadPoolExecutor(max_workers=count) as pool:
 list(pool.map(fetch,range(count)))
with (root/'artifact.zip').open('wb') as out:
 for i in range(count):
  with (root/f'part-{i}').open('rb') as part:
   while block:=part.read(1024*1024):out.write(block)
with zipfile.ZipFile(root/'artifact.zip') as archive:
 if archive.testzip(): raise RuntimeError('Corrupt archive')
 archive.extractall(root/'artifact')
print('Artifact downloaded and archive checked',flush=True)
