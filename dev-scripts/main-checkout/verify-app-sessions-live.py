#!/usr/bin/env python3
"""Read-only production checks. Tokens stay in memory and never enter output."""
import json
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen

ORIGIN = 'https://organizations.teamofsilicons.com'
PROFILE = Path('/Users/codanium/.config/silicon/agent/home')
IDENTITY = 'si:saket-agents'

def get(url, token=None):
    request = Request(url, headers={'Authorization': 'Bearer ' + token} if token else {})
    try:
        response = urlopen(request, timeout=25)
    except HTTPError as error:
        response = error
    with response:
        data = response.read()
        try:
            body = json.loads(data)
        except ValueError:
            body = {}
        return response.status, response.headers, body, data

def session(name):
    value = json.loads((PROFILE/name/'session.json').read_text())
    assert value['account']['id'] == IDENTITY, 'Unexpected shared-session identity'
    return value

def main():
    write = session('.write')
    accounts = session('.accounts')
    account_uuid = write['account']['uuid']
    assert account_uuid == accounts['account']['uuid']
    checks = []
    for app_id, saved in [('write', write), ('silicon-accounts', accounts)]:
        status, _, body, _ = get('https://accounts.teamofsilicons.com/v1/userinfo', saved['access_token'])
        assert status == 200 and body['membership_id'] == app_id + ':' + account_uuid
        checks.append({'check':'real Accounts verifies ' + app_id + ' session', 'passed':True})

    cases = [
        ('write session reads its organization context', '/v1/integrations/write/me', write['access_token'], 200, None),
        ('Accounts session uses the same generic integration', '/v1/integrations/silicon-accounts/me', accounts['access_token'], 200, None),
        ('missing app session', '/v1/integrations/write/me', None, 401, 'authentication_required'),
        ('Briefcase integration route exists', '/v1/integrations/briefcase/me', None, 401, 'authentication_required'),
        ('Calc integration route exists', '/v1/integrations/calc/me', None, 401, 'authentication_required'),
        ('DM integration route exists', '/v1/integrations/dm/me', None, 401, 'authentication_required'),
        ('custom app integration route exists', '/v1/integrations/custom_app/me', None, 401, 'authentication_required'),
        ('Write token cannot impersonate Briefcase', '/v1/integrations/briefcase/me', write['access_token'], 401, 'app_session_required'),
        ('Accounts token cannot impersonate Write', '/v1/integrations/write/me', accounts['access_token'], 401, 'app_session_required'),
        ('invalid session rejected', '/v1/integrations/write/me', 'invalid-production-check-token', 401, 'app_session_ended'),
        ('ordinary Organizations audience preserved', '/v1/me', write['access_token'], 401, 'token_wrong_audience'),
    ]
    for label, path, token, expected, code in cases:
        status, headers, body, _ = get(ORIGIN + path, token)
        assert status == expected, f'{label}: HTTP {status}'
        if code:
            assert body.get('error',{}).get('code') == code, f'{label}: unexpected error code'
        if '/integrations/' in path:
            assert headers.get('Cache-Control') == 'no-store', f'{label}: response cache policy'
        result = {'check':label, 'status':status, 'passed':True}
        if status == 200:
            assert body['account_uuid'] == account_uuid, 'Context identifies another account'
            for key in ['organizations', 'groups', 'share_targets']:
                assert isinstance(body[key], list)
                result[key + '_count'] = len(body[key])
        checks.append(result)
    for path in ['/readyz', '/', '/docs/app-integrations']:
        status, _, body, raw = get(ORIGIN + path)
        assert status == 200, f'Public route {path}: HTTP {status}'
        if path == '/readyz':
            assert body['ready'] is True
        if path == '/docs/app-integrations':
            assert b'Organizations inside other apps' in raw
        checks.append({'check':'public ' + path, 'status':status, 'passed':True})
    result = {'identity':IDENTITY,'scope':'Read-only HTTPS production with real Accounts and Write sessions', 'checks':checks,
              'work_account_management':'Tested with real isolated PostgreSQL and an Accounts stand-in; no production organization membership or roles were mutated.'}
    Path('.dev/app-sessions-live-checks.json').write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps(result, indent=2))

if __name__ == '__main__':
    main()
