import json,re
from pathlib import Path
S={'type':'string'}; N={'type':'integer'}; B={'type':'boolean'}; O={'type':'object'}; NS={'type':['string','null']}; NI={'type':['integer','null']}
def arr(t):return {'type':'array','items':t}
def obj(props={},req=()):
 r={'type':'object','properties':props}
 if req:r['required']=list(req)
 return r
def enum(*items):return {'type':'string','enum':list(items)}
def ref(t):return {'$ref':'#/components/schemas/'+t}
def add(name,props,req=None):schemas[name]=obj(props, list(props) if req is None else req);return ref(name)
schemas={};paths={}; ids=arr(S); token='OrganizationsAccess'
key={'name':'Idempotency-Key','in':'header','required':True,'schema':{'type':'string','minLength':1,'maxLength':200},'description':'Reuse the same key and body for retries.'}
account=add('Account',dict(uuid=S,id=S,kind=enum('carbon','silicon'),display_name=S,pfp_url=NS,timezone=NS,org_id=NS),['uuid','id','kind'])
settings=add('AccessSettings',dict(mode=enum('everywhere','only','except'),apps=ids,extra_apps=ids,excluded_apps=ids),[])
perms=add('AdminTeamPermissions',{k:B for k in ['enabled','structure','members','admins','settings']})
member=add('Member',{**schemas['Account']['properties'],'owner':B,'admin':B,'manage_admins':B,'effective_admin':B,'settings':settings,'joined_at':N,'removed_at':NI},['uuid','id','kind','owner','admin'])
team=add('Team',dict(id=S,name=S,description=S,members=ids,admins=ids,admin_team=B,settings=settings))
invite=add('Invite',dict(id=S,target=S,target_uuid=NS,handle=S,status=S,teams=ids,team_admins=ids,admin=B,manage_admins=B,invited_by=S,settings=settings,expires_at=N,created_at=N,acceptance_url=NS,accepted_by=NS),['id','target','handle','status','expires_at'])
offer=add('OwnerOffer',dict(id=S,member=S,offered_by=S,created_at=N,status=S))
vote=add('RemovalVote',dict(id=S,target=S,started_by=S,also_remove=B,electorate=ids,ballots={'type':'object','additionalProperties':B},created_at=N,expires_at=N,status=S))
caps=add('Capabilities',{**{s:B for s in ['owner','admin','manage_admins','team_structure','team_members','team_admins_manage','team_settings']},'team_admins':ids})
org=add('Organization',dict(org_id=S,name=S,logo_url=NS,created_at=N,version=N,settings=settings,admin_team_permissions=perms))
view=add('OrganizationView',dict(org=org,members=arr(member),teams=arr(team),invites=arr(invite),owner_offers=arr(offer),votes=arr(vote),capabilities=caps))
ps=add('Person',dict(uuid=S,id=S,kind=enum('carbon','silicon'),display_name=S,account_name=S,pfp_url=NS,account_pfp_url=NS,trust=NI,blocked=B,sent=N,received=N,last_invited_at=NI))
props=dict(items=arr(ps),total=N,next_offset=NI)
page=add('PeoplePage',{**props,'contacts_status':enum('connected','disconnected','unavailable')})
contacts=add('ContactsPage',{**props,'connected':B})
connection=add('Connection',{'connected':B})
subject=add('Subject',{'type':enum('account','team'),'id':S})
grant=add('PublishingGrant',dict(subject=subject,resources=arr(enum('apps','interfaces','cells')),permissions=arr(enum('create','read','edit','publish','manage'))),['subject','permissions'])
policy=add('PublishingPolicy',dict(grants=arr(grant)))
me=add('Workspace',dict(account=account,organizations=arr(obj(dict(org_id=S,name=S,logo_url=NS,work_account=account,owner=B,admin=B))),invites=arr(obj(dict(id=S,org_id=S,org_name=S,handle=S,expires_at=N,acceptance_url=NS)))))
error=add('Problem',dict(error=obj(dict(code=S,message=S,hint=S),['code','message'])))
fields=dict(member=S,team=S,settings=settings,scope=enum('org','member','team'),name=S,description=S,admin_team=B,
            admin=B,manage_admins=B,also_remove=B,yes=B,vote=S,offer=S,invite=S,logo_id=S,logo_url=NS,admin_team_permissions=perms,
            handle=S,target=S,target_id=S,target_uuid=S,teams=ids,team_admins=ids,display_name=S,pfp_url=NS,timezone=S,publishing_policy=policy)
actions={}
def action(names,required='',optional=''):
 for n in names.split():
  a=add('Action_'+n,{'action':{'const':n},**{f:fields[f] for f in (required+' '+optional).split()}},['action']+required.split()); actions[n]=a
action('update','','name logo_id logo_url admin_team_permissions')
action('invite','target handle','target_uuid teams team_admins admin manage_admins settings')
action('invite_cancel invite_resend','invite')
action('silicon_create','handle display_name','teams team_admins admin manage_admins settings')
action('silicon_update','member','display_name timezone pfp_url')
action('silicon_link','member target_id','target_uuid')
action('member_rename','member handle')
action('silicon_rotate member_remove owner_offer','member')
action('member_update','member','settings')
action('admin_set','member admin','manage_admins')
action('owner_accept owner_decline','offer')
action('owner_step_down leave')
action('vote_start','member','also_remove')
action('vote_cast','vote yes')
action('vote_cancel','vote')
action('team_create','name','description')
action('team_update','team','name description admin_team settings')
action('team_delete','team')
action('team_member_add team_member_remove','member team')
action('team_admin_set','member team admin')
action('policy_update','scope settings','member team')
action('publishing_policy_update','publishing_policy')
schemas['Action']={'oneOf':list(actions.values()),'discriminator':{'propertyName':'action','mapping':{k:v['$ref'] for k,v in actions.items()}}}
action_result={'anyOf':[view,obj({'left':{'const':True},'org_id':S},['left','org_id'])],'description':'Authorized view, with extra receipt fields such as team, invite, acceptance_url, offer, vote, request_id, or stk depending on the action.'}
queryprops=dict(q=S,kind=enum('carbon','silicon'),org=S,scope=enum('all','members'),exclude_owners=B,exclude_team=S,personal=B,offset={'type':'integer','minimum':0},limit={'type':'integer','minimum':1,'maximum':200})
def endpoint(path,method,op,summ,result,body=None,*,public=False,optional=False,params={},keyed=False,media='application/json',bodytypes=None):
 doc={'operationId':op,'summary':summ}
 if public:doc['security']=[]
 if optional:doc['security']=[{}, {token:[]}]
 parameters=[{'name':k,'in':'path','required':True,'schema':S} for k in re.findall(r'{(\w+)}',path)]
 parameters.extend({'name':k,'in':'query','required':k in ['key','id'],'schema':v} for k,v in params.items())
 if keyed:parameters.append(key)
 if parameters:doc['parameters']=parameters
 if body is not None:doc['requestBody']={'required':True,'content':{t:{'schema':body} for t in (bodytypes or ['application/json'])}}
 doc['responses']={'200':{'description':'Success','content':{media:{'schema':result}}},'default':{'description':'Domain error, or plain text for invalid transport input','content':{'application/json':{'schema':error},'text/plain':{'schema':S}}}}
 paths.setdefault(path,{})[method]=doc
endpoint('/meta','get','metadata','Discover service and documentation',obj(dict(app_id=S,accounts_url=S,public_url=S,openapi_url=S,interface_api_documentation_url=S,version=S)),public=True)
endpoint('/openapi.json','get','openapi','Download this OpenAPI document',O,public=True)
endpoint('/me','get','me','Get the signed-in workspace',me)
endpoint('/orgs','get','organizations','Get selectable organizations and invitations',me)
endpoint('/orgs/availability/{org}','get','availability','Check a proposed permanent organization ID',obj({'available':B}),public=True)
endpoint('/orgs','post','createOrganization','Create from a personal account',obj(dict(org=O,work_account=account,switch_account_required=B,stk=S)),obj(dict(org_id=S,name=S,handle=S,logo_id=S,logo_url=NS),['org_id','name','handle']),keyed=True)
endpoint('/creations/status','get','creationStatus','Recover a pending organization creation',obj(dict(status=enum('none','pending','complete'),org_id=S)),params={'key':S})
endpoint('/orgs/{org}','get','organization','Read the current role-filtered view',view)
endpoint('/orgs/{org}','patch','updateOrganization','Update organization identity or permissions',view,obj({k:fields[k] for k in ['name','logo_id','logo_url','admin_team_permissions']}),keyed=True)
endpoint('/orgs/{org}/actions','post','organizationAction','Perform an authorized organization action',action_result,ref('Action'),keyed=True)
endpoint('/orgs/{org}/publishing-policy','get','publishingPolicy','Read current organization publishing grants as an admin',obj(dict(org_id=S,publishing_policy=policy)))
binary={'type':'string','format':'binary'}
endpoint('/logos','post','uploadLogo','Upload a still logo of at most 2 MiB',obj(dict(id=S,logo_url=S,width=N,height=N,expires_at=N)),binary,keyed=True,bodytypes=['image/png','image/jpeg','image/webp'])
endpoint('/logos/{id}','get','logo','Read a logo as PNG',binary,media='image/png',public=True)
invctx=obj(dict(id=S,org_id=S,org_name=S,logo_url=NS,handle=S,status=S,expires_at=N,acceptance_url=NS,can_accept={'type':['boolean','null']},linking_notice=S))
endpoint('/invites/{id}','get','invitation','Review invitation and optional signed-in eligibility',invctx,optional=True)
for answer in ['accept','decline']:
 endpoint('/invites/{id}/'+answer,'post',answer+'Invitation','Answer an invitation as its verified recipient',obj(dict(accepted=B,declined=B,org_id=S,work_account=account,switch_account_required=B,tokens=O)),obj({'invitation_proof':S}),optional=True,keyed=True)
endpoint('/orgs/{org}/events','get','listen','Subscribe to ready, refresh, reconnect, unavailable and closed hints',S,media='text/event-stream')
endpoint('/orgs/{org}/logs','get','logs','Read visible events or export filtered CSV',obj(dict(events=arr(obj(dict(id=N,actor=S,member=NS,kind=S,occurred_at=N,team=NS,app=NS,data=O))),next_cursor=N,has_more=B)),params={**{k:S for k in ['member','team','app','kind','from','to']},'after':N,'limit':N,'format':enum('csv')})
paths['/orgs/{org}/logs']['get']['responses']['200']['content']['text/csv']={'schema':S}
endpoint('/apps','get','appSuggestions','Find apps for policies',O,public=True,params={'q':S})
endpoint('/reports','post','report','Queue a support report',obj(dict(report_id=S,queued=B)),obj(dict(message=S,pr=S),['message']),keyed=True)
endpoint('/people','get','people','Rank and fuzzy-filter visible people for this account',page,params=queryprops)
endpoint('/people/resolve','get','resolvePerson','Get a precise recipient preview',ps,params={'id':S})
endpoint('/contacts/connection','get','contactConnection','Check address-book consent',connection)
endpoint('/contacts/connection','post','connectContacts','Connect or disconnect this account’s canonical address book',connection,obj({'enabled':B},['enabled']),keyed=True)
endpoint('/contacts','get','contacts','Page through saved contacts by trust',contacts,params={k:queryprops[k] for k in ['q','kind','limit','offset']})
endpoint('/contacts','post','saveContact','Save name and trust in Silicon Contacts',ps,obj({'id':S,'name':S,'trust':{'type':'integer','minimum':1,'maximum':255}},['id','name','trust']),keyed=True)
endpoint('/contacts/photos/{id}','get','contactPhoto','Read a private saved photo as its owner',binary,media='image/png')
for name,fs in [('slt',['slt']),('code',['code','redirect_uri','code_verifier']),('refresh',['refresh_token']),('logout',[])]:
 endpoint('/auth/'+name,'post','directAuth'+name.title(),'Direct app session '+name, O,obj({k:S for k in fs},[k for k in fs if k!='code_verifier']),public=name!='logout',keyed=True)
spec={'openapi':'3.1.0','info':{'title':'Silicon Organizations Interface API','version':'1.0.0','description':'Full frontend API for the selected personal or work account. See the Interface guide for permissions, workflows, limits and recovery.'},'servers':[{'url':'https://organizations.teamofsilicons.com/v1'}],'externalDocs':{'url':'https://organizations.teamofsilicons.com/docs/interfaces'},'security':[{token:[]}],'paths':paths,'components':{'securitySchemes':{token:{'type':'http','scheme':'bearer','description':'Active Silicon Accounts access token issued for silicon-organizations.'}},'schemas':schemas}}
Path('docs/openapi.json').write_text(json.dumps(spec,ensure_ascii=False,indent=2)+'\n')
