"""Run inside the approved operator; never print tokens, responses or diagnostics."""
import json
from pathlib import Path
import time
import urllib.request


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
for attempt in range(25):
    try:
        with opener.open('http://127.0.0.1:4096/global/health', timeout=1) as response:
            assert json.load(response)['version'] == '1.19.5'
        with opener.open('http://127.0.0.1:4096/doc', timeout=1) as response:
            doc = json.load(response)
            assert doc['openapi'] == '3.1.0' and doc['info']['version'] == '1.0.0'
        break
    except Exception:
        if attempt == 24:
            raise SystemExit(1)
        time.sleep(0.5)

# Exercise the actual scoped host proxies before publishing chat ingress.
for url, body, headers in (
    ('http://10.232.0.1:4750/mcp',
     {'jsonrpc': '2.0', 'id': 1, 'method': 'initialize', 'params': {
         'protocolVersion': '2025-03-26', 'capabilities': {},
         'clientInfo': {'name': 'vegetableos-assistant-check', 'version': '1'}}},
     {'Accept': 'application/json, text/event-stream'}),
    ('http://10.232.0.1:8444/v1/responses',
     {'model': 'gpt-6.1-sol', 'input': 'Reply OK.', 'max_output_tokens': 16},
     {'Authorization': 'Bearer ' + Path('/run/veg-task-token').read_text().strip()}),
):
    request = urllib.request.Request(url, data=json.dumps(body).encode(),
                                     headers={'Content-Type': 'application/json', **headers})
    try:
        with opener.open(request, timeout=15) as response:
            assert response.status == 200
            data = response.read(4 * 1024 * 1024 + 1)
            assert 0 < len(data) <= 4 * 1024 * 1024
            if url.endswith('/mcp'):
                assert b'serverInfo' in data and b'"error"' not in data
            else:
                result = json.loads(data)
                assert result['status'] in ('completed', 'incomplete') and not result.get('error')
    except Exception:
        raise SystemExit(1) from None
