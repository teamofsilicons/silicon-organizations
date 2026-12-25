from e2e import *
from urllib.request import Request,urlopen
from collections import Counter
f=json.loads(Path('.dev/browser-fixture.json').read_text())
owner=f['token']; org=f['org']; path='/v1/orgs/'+org
run=uuid.uuid4().hex[:7]
checks=set()
def action(kind,token=owner,**body):
 v=req(O,path+'/actions',dict(action=kind,**body),token);checks.add(kind);return v
def work_carbon(handle):
 public=handle+'-'+run
 j=signin(public+'@example.test',public);personal=interface(j)
 p=personal['account']
 invited=action('invite',target=p['id'],target_uuid=p['uuid'],handle=handle+run)
 work=req(O,'/v1/invites/'+invited['invite']+'/accept',{},orgtoken(personal))['work_account']
 req(A,'/v1/me/linked-accounts/switch',{'account_uuid':work['uuid']},jar=j)
 return work['uuid'],orgtoken(interface(j))
def offer(member,token,accept=True):
 o=action('owner_offer',member=member)['offer']
 action('owner_accept' if accept else 'owner_decline',token,offer=o)
def same_photo(url):
 with urlopen(Request(url,headers={'Authorization':'Bearer '+owner})) as r:return r.read()
def request_raw(method,url,body,key=None,ctype='application/json'):
 with urlopen(Request(url,data=body,method=method,headers={'Authorization':'Bearer '+owner,'Content-Type':ctype,'Idempotency-Key':key or str(uuid.uuid4())})) as r:
  return json.load(r)
doc=json.load(open('docs/openapi.json'))
assert req(O,'/v1/openapi.json')['paths']==doc['paths']
assert req(O,'/v1/orgs/availability/'+org)=={'available':False}
assert req(O,'/v1/creations/status?key='+run,token=owner)['status']=='none'
photo=req(O,'/v1/people/resolve?id='+u.quote(f['peer']),token=owner)['pfp_url']
logo=request_raw('POST',O+'/v1/logos',same_photo(O+photo),ctype='image/png')
assert same_photo(O+'/v1/logos/'+logo['id']).startswith(b'\x89PNG')
request_raw('PATCH',O+path,json.dumps({'logo_id':logo['id'],'name':'Interface QA Studio'}).encode())
action('update',name='Interface QA Studio')
policy={'grants':[{'subject':{'type':'team','id':f['team']},'resources':['interfaces'],'permissions':['read']}]}
action('publishing_policy_update',publishing_policy=policy)
assert req(O,path+'/publishing-policy',token=owner)['publishing_policy']==policy
team=action('team_create',name='Ops '+run)['team']
action('team_update',team=team,description='Daily operations')
settings={'mode':'everywhere','apps':[],'extra_apps':[],'excluded_apps':[]}
action('policy_update',scope='team',team=team,settings=settings)
si=action('silicon_create',handle='bot'+run,display_name='Browser Test Silicon')
bot=next(m for m in si['members'] if m['id'].startswith('si:bot'+run+'.'))['uuid']
action('member_rename',member=bot,handle='helper'+run)
action('silicon_update',member=bot,display_name='Helper',timezone='Asia/Kolkata')
assert action('silicon_rotate',member=bot)['stk']
j=signin('orgs-fixture@example.test','orgs-fixture')
silicon=req(A,'/v1/me/silicons',{'id':'si:personal-'+run,'display_name':'Personal Studio Assistant'},jar=j,status=(200,201))['silicon']
r=action('silicon_link',member=bot,target_id=silicon['id'],target_uuid=silicon['uuid'])
assert r.get('request_id') and str(silicon['uuid']) not in json.dumps(req(O,path+'/logs?kind=silicon.',token=owner))
assert req(O,'/v1/people?kind=silicon&personal=true&q=personal-'+run,token=owner)['items'][0]['sent']==1
print('PASS discovery, logo, creation recovery, publishing policy, Silicon create/rename/edit/rotate/link and private history',flush=True)
first,t1=work_carbon('member');second,t2=work_carbon('partner')
action('team_member_add',team=team,member=first)
action('team_admin_set',team=team,member=first,admin=True)
action('team_admin_set',team=team,member=first,admin=False)
action('team_member_remove',team=team,member=first)
action('member_update',member=first,settings=settings)
action('admin_set',member=first,admin=True)
action('admin_set',member=first,admin=False)
offer(first,t1,False);offer(first,t1);offer(second,t2)
vote=action('vote_start',member=first,also_remove=False)['vote']
action('vote_cancel',vote=vote)
vote=action('vote_start',member=first,also_remove=False)['vote']
action('vote_cast',t2,vote=vote,yes=True)
action('owner_step_down',t2)
action('leave',t1)
action('member_remove',member=second)
action('team_delete',team=team)
inv=action('invite',target='cancel-'+run+'@example.test',handle='cancel'+run)['invite']
action('invite_resend',invite=inv);action('invite_cancel',invite=inv)
decline=signin('decline-'+run+'@example.test','decline-'+run)
d=interface(decline);invite=action('invite',target=d['account']['id'],handle='decline'+run)['invite']
assert req(O,'/v1/invites/'+invite+'/decline',{},orgtoken(d))['declined']
assert isinstance(req(O,path+'/logs?format=csv&limit=20',token=owner),bytes)
assert req(O,'/v1/reports',{'message':'Isolated API acceptance '+run},owner)['queued']
required={v.split('Action_')[1] for v in doc['components']['schemas'] if v.startswith('Action_')}
assert checks==required,(checks^required)
print('PASS all '+str(len(checks))+' documented management actions with Interface tokens, invite acceptance/decline, CSV and local report delivery',flush=True)
