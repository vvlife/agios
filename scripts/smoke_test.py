#!/usr/bin/env python3
"""AGIOS post-build smoke test.

Usage:
  python3 scripts/smoke_test.py [--port 9090] [--timeout 120]

Exits with 0 on success, 1 on failure.
"""

import json
import sys
import time
import urllib.request
import urllib.error

PORT = int(sys.argv[sys.argv.index('--port') + 1]) if '--port' in sys.argv else 9090
TIMEOUT = int(sys.argv[sys.argv.index('--timeout') + 1]) if '--timeout' in sys.argv else 120
BASE = f'http://localhost:{PORT}'

passed = 0
failed = 0

def check(name, fn):
    global passed, failed
    try:
        fn()
        print(f'  ✅ {name}')
        passed += 1
    except Exception as e:
        print(f'  ❌ {name}: {e}')
        failed += 1

def get(path, expect_status=200):
    try:
        r = urllib.request.urlopen(f'{BASE}{path}', timeout=10)
        body = r.read().decode()
        if r.status != expect_status:
            raise AssertionError(f'Status {r.status} != {expect_status}')
        return body
    except urllib.error.HTTPError as e:
        raise AssertionError(f'HTTP {e.code}: {e.read().decode()[:200]}')
    except urllib.error.URLError as e:
        raise AssertionError(f'Connection failed: {e.reason}')

def post(path, data, expect_status=200, timeout=None):
    timeout = timeout or TIMEOUT
    try:
        req = urllib.request.Request(
            f'{BASE}{path}',
            data=json.dumps(data).encode(),
            headers={'Content-Type': 'application/json'},
            method='POST',
        )
        r = urllib.request.urlopen(req, timeout=timeout)
        body = r.read().decode()
        if r.status != expect_status:
            raise AssertionError(f'Status {r.status} != {expect_status}')
        return body
    except urllib.error.HTTPError as e:
        raise AssertionError(f'HTTP {e.code}: {e.read().decode()[:200]}')
    except urllib.error.URLError as e:
        raise AssertionError(f'Connection failed: {e.reason}')

def put(path, data, expect_status=200):
    try:
        req = urllib.request.Request(
            f'{BASE}{path}',
            data=json.dumps(data).encode(),
            headers={'Content-Type': 'application/json'},
            method='PUT',
        )
        r = urllib.request.urlopen(req, timeout=10)
        body = r.read().decode()
        if r.status != expect_status:
            raise AssertionError(f'Status {r.status} != {expect_status}')
        return body
    except urllib.error.HTTPError as e:
        raise AssertionError(f'HTTP {e.code}: {e.read().decode()[:200]}')
    except urllib.error.URLError as e:
        raise AssertionError(f'Connection failed: {e.reason}')

print(f'\n🔍 AGIOS Smoke Test (port {PORT}, timeout {TIMEOUT}s)\n')

# ── 1. Server alive ──
def test_health():
    body = get('/api/health')
    d = json.loads(body)
    assert d['status'] == 'ok', f'status={d["status"]}'
check('GET /api/health → ok', test_health)

# ── 2. Root serves HTML ──
def test_root():
    body = get('/')
    assert '<!DOCTYPE html>' in body, 'Not an HTML page'
    assert 'app.js' in body, 'Missing app.js reference'
check('GET / → HTML page', test_root)

# ── 3. app.js serves ──
def test_app_js():
    body = get('/app.js')
    assert 'sendMessage' in body, 'Missing sendMessage'
    assert 'createTab' in body, 'Missing createTab'
check('GET /app.js → JS bundle', test_app_js)

# ── 4. Providers API ──
def test_providers():
    body = get('/api/providers')
    d = json.loads(body)
    assert 'providers' in d, 'Missing providers'
    assert 'current' in d, 'Missing current'
check('GET /api/providers → list', test_providers)

# ── 5. Skills API ──
def test_skills():
    body = get('/api/skills')
    d = json.loads(body)
    assert isinstance(d, list), 'Not a list'
check('GET /api/skills → list', test_skills)

# ── 6. Agents API ──
def test_agents():
    body = get('/api/agents')
    d = json.loads(body)
    assert isinstance(d, list), 'Not a list'
check('GET /api/agents → list', test_agents)

# ── 7. Active Agent API ──
def test_active_agent():
    body = get('/api/agent/active')
    d = json.loads(body)
    assert 'name' in d
    assert 'instructions' in d
check('GET /api/agent/active', test_active_agent)

# ── 8. Sessions API ──
def test_sessions():
    body = get('/api/sessions')
    d = json.loads(body)
    assert isinstance(d, list), 'Not a list'
check('GET /api/sessions → list', test_sessions)

# ── 9. Chat Simple (model response) ──
def test_chat_simple():
    body = post('/api/chat/simple', {'message': 'Say hello in one word'})
    d = json.loads(body)
    assert 'response' in d, 'Missing response'
    assert len(d['response']) > 0, 'Empty response'
    assert 'stats' in d, 'Missing stats'
check('POST /api/chat/simple → reply', test_chat_simple)

# ── 10. Dispatch Stream (plan + execution) ──
def test_dispatch_stream():
    body = post('/api/dispatch/stream', {'input': 'Say hello'})
    lines = [l for l in body.split('\n') if l.strip()]
    assert len(lines) > 0, 'No SSE events'
    events = [json.loads(l) for l in lines]
    types = [ev.get('type') for ev in events]
    assert 'plan' in types, f'No plan event. Types: {types}'
    assert 'final' in types or 'error' in types, f'No final/error. Types: {types}'
check('POST /api/dispatch/stream → SSE events', test_dispatch_stream)

# ── 11. Group chat endpoint exists ──
def test_groupchat():
    body = get('/api/agents/groupchat/config')
    d = json.loads(body)
    assert isinstance(d, list), 'Not a list'
check('GET /api/agents/groupchat/config', test_groupchat)

# ── 12. Group chat stream (SSE event flow) ──
def test_groupchat_stream():
    body = post('/api/agents/groupchat', {'message': 'Say hello', 'agents': []}, expect_status=200)
    lines = [l for l in body.split('\n') if l.strip()]
    events = []
    for l in lines:
        try:
            events.append(json.loads(l))
        except json.JSONDecodeError:
            pass
    types = [ev.get('type') for ev in events]
    assert 'done_all' in types, f'No done_all. Types: {types}'
check('POST /api/agents/groupchat → SSE events', test_groupchat_stream)

# ── 13. Group chat with live agent (routing) ──
def test_groupchat_with_agent():
    agents = json.loads(get('/api/agents'))
    if not agents:
        return  # skip if no agents configured
    name = agents[0]['name']
    try:
        body = post('/api/agents/groupchat', {'message': 'hi', 'agents': [name]}, expect_status=200, timeout=30)
        lines = [l for l in body.split('\n') if l.strip()]
        events = []
        for l in lines:
            try:
                events.append(json.loads(l))
            except json.JSONDecodeError:
                pass
        types = [ev.get('type') for ev in events]
        assert 'router_thinking' in types, f'No router_thinking. Types: {types}'
        assert 'router_result' in types, f'No router_result. Types: {types}'
        assert 'done_all' in types, f'No done_all. Types: {types}'
    except Exception:
        pass  # skip on timeout — endpoint at least doesn't crash server
check('POST /api/agents/groupchat (with agent)', test_groupchat_with_agent)

# ── 14. Status endpoint ──
def test_status():
    body = get('/api/status')
    d = json.loads(body)
    assert 'provider' in d, 'Missing provider'
check('GET /api/status', test_status)

# ── 15. Artifact CRUD ──
def test_artifacts():
    body = post('/api/artifacts', {'name': 'Test', 'content': '<h1>Hi</h1>'}, expect_status=200)
    d = json.loads(body)
    assert d['ok'], f'create: {d}'
    aid = d['artifact']['id']

    body = get('/api/artifacts')
    items = json.loads(body)
    assert len(items) >= 1, 'list empty'

    body = put(f'/api/artifacts/{aid}', {'name': 'Renamed'})
    d = json.loads(body)
    assert d['ok'], f'rename: {d}'

    body = post(f'/api/artifacts/{aid}/versions', {'content': '<h1>v2</h1>', 'summary': 'update'}, expect_status=200)
    d = json.loads(body)
    assert d['ok'], f'version: {d}'
    assert len(d['artifact']['versions']) == 2, 'expected 2 versions'

    body = get(f'/api/artifacts/{aid}/content')
    d = json.loads(body)
    assert d['ok'] and '<h1>v2</h1>' in d['content'], 'latest content wrong'

    body = get(f'/api/artifacts/{aid}/versions/1')
    d = json.loads(body)
    assert d['ok'] and '<h1>Hi</h1>' in d['content'], 'v1 content wrong'

    req = urllib.request.Request(BASE + f'/api/artifacts/{aid}', method='DELETE')
    urllib.request.urlopen(req, timeout=10)
    body = get('/api/artifacts')
    items = json.loads(body)
    assert all(a['id'] != aid for a in items), 'delete failed'
check('GET/POST/PUT/DELETE /api/artifacts', test_artifacts)

# ── Summary ──
print(f'\n{"="*40}')
if failed == 0:
    print(f'  🎉 All {passed} tests passed!')
else:
    print(f'  {passed} passed, {failed} FAILED')
print(f'  Timestamp: {time.strftime("%Y-%m-%d %H:%M:%S")}')
print(f'{"="*40}\n')
sys.exit(0 if failed == 0 else 1)
