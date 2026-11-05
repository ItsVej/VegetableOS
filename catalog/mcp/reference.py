#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Offline MCP reference tools. No dependencies, filesystem reads or network."""
import datetime
import json
import sys

name = sys.argv[1]
for line in sys.stdin:
    try:
        request = json.loads(line)
        if 'id' not in request:
            continue
        method = request.get('method')
        if method == 'initialize':
            result = {'protocolVersion': request['params']['protocolVersion'],
                      'capabilities': {'tools': {}},
                      'serverInfo': {'name': name, 'version': '1.0.0'}}
        elif method == 'ping':
            result = {}
        elif method == 'tools/list':
            result = {'tools': [{'name': name, 'description': 'Return UTC time' if name == 'clock' else 'Explain workspace isolation',
                                 'inputSchema': {'type': 'object', 'properties': {}, 'additionalProperties': False}}]}
        elif method == 'tools/call' and request.get('params', {}).get('name') == name:
            text = datetime.datetime.now(datetime.timezone.utc).isoformat() if name == 'clock' else 'Work in /workspace. Network access follows owner workspace policy. Restore only covers local disk.'
            result = {'content': [{'type': 'text', 'text': text}]}
        else:
            print(json.dumps({'jsonrpc': '2.0', 'id': request['id'], 'error': {'code': -32601, 'message': 'Unknown method or tool'}}), flush=True)
            continue
        print(json.dumps({'jsonrpc': '2.0', 'id': request['id'], 'result': result}), flush=True)
    except (ValueError, KeyError, TypeError):
        print(json.dumps({'jsonrpc': '2.0', 'id': None, 'error': {'code': -32600, 'message': 'Invalid request'}}), flush=True)
