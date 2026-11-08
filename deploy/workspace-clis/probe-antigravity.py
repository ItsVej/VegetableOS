#!/usr/bin/python3
"""Real pinned ACP runtime, local synthetic Genai; no Google account or calls."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

parser=argparse.ArgumentParser()
parser.add_argument('--binary',type=Path,required=True)
parser.add_argument('--harness',type=Path,required=True)
parser.add_argument('--requests',type=Path,help='Save synthetic native requests for opt-in broker replay (private local file)')
args=parser.parse_args()
for file,digest in [(args.binary,'57e7c4c505fdc8787993d4ff868274f44fd7aa4e4c82cf424fece3bf6c487643'),(args.harness,'5ba6f2f24faffa6bceaf9344871ccc8624ebeccb27a7d0d45a9ffdda851d72c7')]:
    with file.open('rb') as source:assert hashlib.file_digest(source,'sha256').hexdigest()==digest
calls=[];updates=[];cancelled=threading.Event();hold=threading.Event()
class Handler(BaseHTTPRequestHandler):
    def log_message(self,*args):pass
    def do_POST(self):
        assert self.headers.get('Authorization')=='Bearer fixture-workspace-capability'
        size=int(self.headers.get('Content-Length','0'));assert size<2000000
        body=json.loads(self.rfile.read(size));calls.append(body)
        assert 'VOB_CUSTOM_INSTRUCTIONS_SENTINEL_119' in json.dumps(body), 'managed instructions missing from native request'
        assert self.path.split('?')[0]=='/v1beta/models/gemini-3.8-flash:streamGenerateContent'
        assert body['generationConfig']['thinkingConfig']['thinkingLevel']=='high'
        if len(calls)==1:
            parts=[{'functionCall':{'name':'view_file','args':{'AbsolutePath':str(fixture),'StartLine':1,'EndLine':2,'toolSummary':'Fixture read','toolAction':'Reading fixture'}},'thoughtSignature':'Zml4dHVyZQ=='}]
        elif len(calls)==2:
            parts=[{'functionCall':{'name':'call_mcp_tool','args':{'ServerName':'fixture','ToolName':'fixture_value','Arguments':{},'toolSummary':'Fixture MCP','toolAction':'Reading MCP fixture'}},'thoughtSignature':'Zml4dHVyZQ=='}]
        else:
            assert 'fixture MCP value' in json.dumps(body), 'native MCP result missing'
            assert 'FIXTURE_TOOL_RESULT' in json.dumps(body), 'native tool result missing'
            parts=[{'text':'fixture hello after tool'}]
        if len(calls)>3:
            cancelled.set();hold.wait(10)
        value={'candidates':[{'content':{'role':'model','parts':parts},'finishReason':'STOP','index':0}],'usageMetadata':{'promptTokenCount':10,'candidatesTokenCount':3,'totalTokenCount':13},'modelVersion':'gemini-3.8-flash'}
        data=('data: '+json.dumps(value)+'\n\n').encode()
        self.send_response(200);self.send_header('Content-Type','text/event-stream');self.send_header('Content-Length',str(len(data)));self.end_headers()
        try:self.wfile.write(data)
        except (BrokenPipeError,ConnectionResetError):pass

server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
threading.Thread(target=server.serve_forever,daemon=True).start()
source=Path(__file__).with_name('antigravity-launch.py').resolve()
# Honor caller TMPDIR: native PAR unpacking is large, and must remain in the
# disposable user task directory, as it does under T3's managed runtime temp.
with tempfile.TemporaryDirectory(prefix='veg-agy-probe-') as temporary:
    root=Path(temporary);home=root/'home';home.mkdir();runtime_tmp=root/'tmp';runtime_tmp.mkdir()
    instructions=root/'managed-AGENTS.md';instructions.write_text('VOB_CUSTOM_INSTRUCTIONS_SENTINEL_119\n')
    fixture=home/'fixture.txt';fixture.write_text('FIXTURE_TOOL_RESULT\n')
    mcp_script = 'TRACE='+repr(str(root/'mcp-trace'))+'\n'+"""import json,sys
for line in sys.stdin:
 value=json.loads(line)
 with open(TRACE,'a') as trace:trace.write(value.get('method','')+'\\n')
 if 'id' not in value:continue
 method=value.get('method')
 result={'protocolVersion':'2024-11-05','capabilities':{'tools':{}},'serverInfo':{'name':'fixture-mcp','version':'1'}} if method=='initialize' else {'tools':[{'name':'fixture_value','description':'Return fixture value','inputSchema':{'type':'object','properties':{}},'annotations':{'readOnlyHint':True}}]} if method=='tools/list' else {'content':[{'type':'text','text':'fixture MCP value'}]}
 print(json.dumps({'jsonrpc':'2.0','id':value['id'],'result':result}),flush=True)
"""
    wrapper=root/'launcher.py'
    wrapper.write_text("import importlib.util,sys\ns=importlib.util.spec_from_file_location('launcher',"+repr(str(source))+");m=importlib.util.module_from_spec(s);s.loader.exec_module(m)\nm.BINARY="+repr(str(args.binary.resolve()))+"\nm.HARNESS="+repr(str(args.harness.resolve()))+"\nm.BROKER="+repr('http://127.0.0.1:'+str(server.server_port))+"\nm.INSTRUCTIONS=__import__('pathlib').Path("+repr(str(instructions))+")\nm.capability=lambda:'fixture-workspace-capability'\nsys.exit(m.main())\n")
    env={'HOME':str(home),'TMPDIR':str(runtime_tmp),'PATH':'/usr/bin:/bin'}
    p=subprocess.Popen(['/usr/bin/python3',str(wrapper),'--uid='],cwd=home,env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,start_new_session=True)
    pending=b''
    def send(value):p.stdin.write(json.dumps(value).encode()+b'\n');p.stdin.flush()
    def receive(id):
        global pending
        deadline=time.monotonic()+40
        while time.monotonic()<deadline:
            while b'\n' in pending:
                line,pending=pending.split(b'\n',1)
                value=json.loads(line)
                if value.get('method')=='session/request_permission':
                    options=value['params']['options'];option=next(o for o in options if o['kind'] in ('allow_once','allow_always'))
                    send({'jsonrpc':'2.0','id':value['id'],'result':{'outcome':{'outcome':'selected','optionId':option['optionId']}}})
                if value.get('method')=='session/update':updates.append(value['params']['update'])
                if value.get('id')==id and ('result' in value or 'error' in value):
                    assert 'error' not in value, 'native ACP error: '+str(value.get('error',{}).get('code'))
                    return value['result']
            if select.select([p.stdout],[],[],0.1)[0]:
                block=os.read(p.stdout.fileno(),65536)
                assert block, 'native ACP exited'
                pending+=block;assert len(pending)<16*1024*1024
        raise AssertionError('native ACP deadline')
    def request(id,method,params):
        send({'jsonrpc':'2.0','id':id,'method':method,'params':params});return receive(id)
    try:
        init=request(1,'initialize',{'protocolVersion':1,'clientCapabilities':{'fs':{'readTextFile':False,'writeTextFile':False}},'clientInfo':{'name':'zed','version':'0.0.0'}})
        assert init['agentInfo']['version']=='1.4.1'
        # Exact T3 eager authentication path; real gateway response, not a stub.
        request(2,'authenticate',{'methodId':'oauth-personal'})
        session=request(3,'session/new',{'cwd':str(home),'mcpServers':[{'name':'fixture','command':sys.executable,'args':['-u','-c',mcp_script],'env':[]}]})
        assert [m['modelId'] for m in session['models']['availableModels']]==['gemini-3.8-flash-high']
        session_id=session['sessionId']
        result=request(4,'session/prompt',{'sessionId':session_id,'prompt':[{'type':'text','text':'Read the fixture file and reply.'}]})
        assert result['stopReason']=='end_turn'
        assert 'fixture hello after tool' in json.dumps(updates), 'native streamed response missing'
        assert len(calls)==3
        assert 'tools/call' in (root/'mcp-trace').read_text()
        send({'jsonrpc':'2.0','id':5,'method':'session/prompt','params':{'sessionId':session_id,'prompt':[{'type':'text','text':'Wait.'}]}})
        assert cancelled.wait(10)
        send({'jsonrpc':'2.0','method':'session/cancel','params':{'sessionId':session_id}})
        result=receive(5);assert result['stopReason']=='cancelled'
        hold.set()
        p.terminate();p.communicate(timeout=8)
        pending=b''
        p=subprocess.Popen(['/usr/bin/python3',str(wrapper),'--uid='],cwd=home,env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,start_new_session=True)
        request(6,'initialize',{'protocolVersion':1,'clientCapabilities':{},'clientInfo':{'name':'zed','version':'0.0.0'}})
        request(7,'authenticate',{'methodId':'oauth-personal'})
        request(8,'session/resume',{'sessionId':session_id,'cwd':str(home),'mcpServers':[]})
        replay=request(9,'session/prompt',{'sessionId':session_id,'prompt':[{'type':'text','text':'Continue after resume.'}]})
        assert replay['stopReason']=='end_turn' and len(calls)==5
        if args.requests:
            fd=os.open(args.requests,os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o600)
            with os.fdopen(fd,'w') as output:json.dump(calls,output)
        print('ANTIGRAVITY-NATIVE-GATEWAY-FILE-MCP-CANCEL-RESUME PASS',flush=True)
    finally:
        hold.set();os.killpg(p.pid,signal.SIGKILL);p.communicate(timeout=5)
server.shutdown();server.server_close()
