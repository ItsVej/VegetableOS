#!/usr/bin/env python3
"""Render a restricted Compose deployment; never grants node capabilities."""
import json
import re
from pathlib import Path
from configure import BROKER, render

POSTGRES = 'postgres:16@sha256:e17e86066e5ef83e0952a9347f5c792b7ece00972e2aa787a6986f471b3dd3d5'
# The locally built app is addressed by its Docker content ID, never a mutable tag.
def compose(image):
    if not re.fullmatch(r'sha256:[0-9a-f]{64}', image):
        raise ValueError('a locally built app image content digest is required')
    common = dict(image=image, init=True, user='1000:1000', read_only=True,
                  cap_drop=['ALL'], security_opt=['no-new-privileges:true'],
                  pids_limit=256, mem_limit='2g', cpus=1.5, restart='unless-stopped',
                  tmpfs=['/tmp:rw,noexec,nosuid,size=256m'],
                  volumes=['./data:/data', './runtime.json:/run/rakazo/runtime.json:ro',
                           './task-token:/run/rakazo/task-token:ro', './start.cjs:/run/rakazo/start.cjs:ro', './api-guard.cjs:/run/rakazo/api-guard.cjs:ro'],
                  networks=['app', 'data'])
    env = {'NODE_ENV':'production', 'DATA_DIR':'/data', 'SIGNUPS_ENABLED':'false',
           'MCP_STDIO_ENABLED':'false', 'MCP_ALLOW_PRIVATE_ENDPOINT':'true',
           'RAKAZO_OPENAI_COMPAT_PRIVATE_HOSTS':'10.231.0.1',
           'RAKAZO_OPENAI_COMPAT_ALLOW_PUBLIC':'0', 'ANALYTICS_PROVIDER':'none',
           'RAKAZO_LIVE_MODEL_CATALOG':'false', 'CLOUD_AGENT_PROVIDER':'none',
           'MESSAGING_OPEN_SIGNUP':'false', 'PHONE_CALLS_ENABLED':'false',
           'INTEGRATIONS_CATALOG_URL':'', 'SENTRY_DSN':'', 'OTEL_EXPORTER_OTLP_ENDPOINT':'',
           'CONTENT_ENCRYPTION':'off', 'WAKEUP_DRIVER':'graphile', 'AGENT_RUNTIME':'pi',
           'PI_DEFAULT_PROVIDER':'openai-compatible', 'PI_DEFAULT_MODEL':'gpt-5.4',
           'AUTH_BREACHED_PASSWORD_CHECK_ENABLED':'false'}
    services = {}
    for name, entry in [('api','/app/apps/api/dist/index.js'), ('worker','/app/apps/worker/dist/index.js')]:
        services[name] = {**common, 'environment':dict(env),
                          'command':['node','/run/rakazo/start.cjs',entry],
                          'depends_on':{'postgres':{'condition':'service_healthy'}}}
    services['api']['environment'].update(API_HOST='0.0.0.0', API_PORT='3100')
    services['web'] = {**common, 'mem_limit':'512m', 'cpus':0.5,
                       'environment':{'NODE_ENV':'production'}, 'networks':['app'],
                       'volumes':['./data/public:/data/public:ro',
                                  './origin.json:/run/rakazo/origin.json:ro',
                                  './start.cjs:/run/rakazo/start.cjs:ro'],
                       'command':['node','/run/rakazo/start.cjs','web'],
                       'ports':['10.231.0.2:8080:8080'], 'depends_on':['api']}
    services['postgres'] = dict(image=POSTGRES, restart='unless-stopped',
        security_opt=['no-new-privileges:true'], pids_limit=128, mem_limit='2g', cpus=0.5,
        environment={'POSTGRES_USER':'rakazo','POSTGRES_DB':'rakazo','POSTGRES_PASSWORD_FILE':'/run/secrets/db-password'},
        volumes=['./postgres:/var/lib/postgresql/data','./db-password:/run/secrets/db-password:ro'],
        networks=['data'], healthcheck={'test':['CMD','pg_isready','-U','rakazo'], 'interval':'5s','timeout':'5s','retries':30})
    return {'name':'rakazo','services':services,'networks':{'app':{},'data':{'internal':True}}}


def deployment(config, image):
    files = render(config)
    files['compose.json'] = json.dumps(compose(image), indent=2) + '\n'
    files['daemon.json'] = json.dumps({'bridge':'none', 'ip-forward':False, 'ip-masq':False, 'iptables':True, 'ip6tables':False, 'userland-proxy':False,
                                       'ip':'10.231.0.2', 'live-restore':True}) + '\n'
    return files
