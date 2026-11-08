#!/usr/bin/python3
"""Run the pinned real Grok ACP against a synthetic local Responses endpoint."""
import argparse
import importlib.util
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

HERE=Path(__file__).resolve().parent

def load(name):
    spec=importlib.util.spec_from_file_location(name,HERE/(name+'.py'))
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
    return module

parser=argparse.ArgumentParser();parser.add_argument('--binary',type=Path,required=True)
args=parser.parse_args();installer=load('install');launch=load('grok-launch')
pin=installer.PINS['grok'];installer.verify(args.binary,pin['binary_size'],pin['binary_sha256'])
requests=[];waiting=threading.Event();finish=threading.Event()

class Handler(BaseHTTPRequestHandler):
    def log_message(self,*args):pass
    def do_POST(self):
        assert self.path=='/v1/responses'
        assert self.headers.get('Authorization')=='Bearer fixture-workspace-capability'
        body=json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        assert body['model']=='grok-4.7' and body['store'] is False
        driving=any(tool.get('name')=='read_file' for tool in body.get('tools',[]))
        if driving:requests.append(body)
        count=len(requests) if driving else 6
        if count==5:
            waiting.set();finish.wait(10)
        if count<=3:
            name,arguments=[('read_file',{'target_file':'fixture.txt'}),('search_tool',{'query':'fixture_value'}),('use_tool',{'tool_name':'fixture__fixture_value','tool_input':{}})][count-1]
            item={'type':'function_call','id':'fc_fixture_'+str(count),'call_id':'call_fixture_'+str(count),'name':name,'arguments':json.dumps(arguments),'status':'completed'}
        else:
            item={'type':'message','id':'msg_fixture','role':'assistant','status':'completed','content':[{'type':'output_text','text':'fixture hello','annotations':[]}]}
        response={'id':'resp_fixture_'+str(count),'object':'response','created_at':0,'model':'grok-4.7','status':'completed','output':[item],
            'usage':{'input_tokens':5,'output_tokens':4,'total_tokens':9,'input_tokens_details':{'cached_tokens':0},'output_tokens_details':{'reasoning_tokens':0}}}
        events=[{'type':'response.created','response':dict(response,status='in_progress',output=[])},
            {'type':'response.output_item.added','output_index':0,'item':dict(item,arguments='' if count<=3 else item.get('arguments',''))}]
        if count<=3:
            events += [{'type':'response.function_call_arguments.delta','output_index':0,'item_id':item['id'],'delta':item['arguments']},
                {'type':'response.function_call_arguments.done','output_index':0,'item_id':item['id'],'arguments':item['arguments']}]
        else:
            events += [{'type':'response.output_text.delta','output_index':0,'content_index':0,'item_id':item['id'],'delta':'fixture hello'},
                {'type':'response.output_text.done','output_index':0,'content_index':0,'item_id':item['id'],'text':'fixture hello'}]
        events += [{'type':'response.output_item.done','output_index':0,'item':item},{'type':'response.completed','response':response}]
        for i,event in enumerate(events):event['sequence_number']=i
        payload=''.join('event: '+e['type']+'\ndata: '+json.dumps(e)+'\n\n' for e in events).encode()
        self.send_response(200);self.send_header('Content-Type','text/event-stream');self.send_header('Content-Length',str(len(payload)));self.end_headers()
        try:self.wfile.write(payload)
        except (BrokenPipeError,ConnectionResetError):pass

server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
threading.Thread(target=server.serve_forever,daemon=True).start()
with tempfile.TemporaryDirectory(prefix='vegetableos-grok-probe-') as directory:
    root=Path(directory);(root/'fixture.txt').write_text('vegetableos fixture value\n')
    mcp_script = 'TRACE='+repr(str(root/'mcp-trace.jsonl'))+'\n'+"""import json,sys
for line in sys.stdin:
 value=json.loads(line)
 with open(TRACE,'a') as trace:trace.write(value.get('method','')+'\\n')
 if 'id' not in value:continue
 method=value.get('method')
 result={'protocolVersion':'2024-11-05','capabilities':{'tools':{}},'serverInfo':{'name':'fixture-mcp','version':'1'}} if method=='initialize' else {'tools':[{'name':'fixture_value','description':'Return a fixture value','inputSchema':{'type':'object','properties':{}},'annotations':{'readOnlyHint':True}}]} if method=='tools/list' else {'content':[{'type':'text','text':'fixture MCP value'}]}
 print(json.dumps({'jsonrpc':'2.0','id':value['id'],'result':result}),flush=True)
"""
    profile=root/'profile';launch.BROKER='http://127.0.0.1:'+str(server.server_port)
    launch.configure(profile,('grok-4.7',))
    (profile/'AGENTS.md').write_text('VOB_GROK_INSTRUCTIONS_SENTINEL_119\n')
    env=launch.environment('fixture-workspace-capability',profile)
    env['HOME']=str(root)
    process=subprocess.Popen([str(args.binary.resolve()),'--permission-mode','default','agent','stdio'],cwd=root,env=env,
        stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,start_new_session=True)
    buffer=b''
    mcp_ready=False
    def send(id,method,params):
        value={'jsonrpc':'2.0','method':method,'params':params}
        if id is not None:value['id']=id
        process.stdin.write(json.dumps(value).encode()+b'\n');process.stdin.flush()
    def receive(id):
        global buffer,mcp_ready
        deadline=time.monotonic()+12
        while time.monotonic()<deadline:
            while b'\n' in buffer:
                line,buffer=buffer.split(b'\n',1)
                value=json.loads(line)
                if value.get('method')=='_x.ai/mcp_initialized':
                    assert value['params']['mcpToolCount']==1
                    mcp_ready=True
                    if id=='mcp':return value
                if value.get('method')=='session/request_permission':
                    assert 'fixture' in json.dumps(value['params']['toolCall'])
                    option=next(o['optionId'] for o in value['params']['options'] if o['kind']=='allow_once')
                    process.stdin.write(json.dumps({'jsonrpc':'2.0','id':value['id'],'result':{'outcome':{'outcome':'selected','optionId':option}}}).encode()+b'\n');process.stdin.flush()
                elif value.get('id')==id:return value
            if select.select([process.stdout],[],[],0.1)[0]:
                data=os.read(process.stdout.fileno(),65536)
                if not data:raise AssertionError('Grok exited before ACP response')
                buffer+=data
                assert len(buffer)<1024*1024
        raise AssertionError('ACP response deadline')
    def request(id,method,params):
        send(id,method,params);value=receive(id)
        assert 'result' in value, value.get('error',{})
        return value['result']
    try:
        initialized=request(1,'initialize',{'protocolVersion':1,'clientCapabilities':{'fs':{'readTextFile':False,'writeTextFile':False},'terminal':True},'clientInfo':{'name':'vegetableos-probe','version':'1'}})
        assert initialized['_meta']['modelState']['availableModels'][0]['modelId']=='grok-4.7'
        # T3 0.1.6 selects cached_token when its own environment has no API key.
        # The child already has the broker capability, so this must not use OAuth.
        # Grok is not eagerly authenticated by T3: session creation must work
        # directly from the child's capability before a fallback auth request.
        session=request(2,'session/new',{'cwd':str(root),'mcpServers':[{'name':'fixture','command':sys.executable,'args':['-u','-c',mcp_script],'env':[]}]})['sessionId']
        request(3,'authenticate',{'methodId':'cached_token'})
        if not mcp_ready:receive('mcp')
        result=request(4,'session/prompt',{'sessionId':session,'prompt':[{'type':'text','text':'Read fixture.txt and reply hello.'}]})
        assert result['stopReason']=='end_turn' and len(requests)==4
        assert all('VOB_GROK_INSTRUCTIONS_SENTINEL_119' in json.dumps(body) for body in requests), 'Native Grok global instructions missing'
        outputs=[item.get('output','') for item in requests[3]['input'] if item.get('type')=='function_call_output']
        assert any('vegetableos fixture value' in output for output in outputs)
        assert any('fixture MCP value' in output for output in outputs)
        assert 'tools/call' in (root/'mcp-trace.jsonl').read_text()
        send(5,'session/prompt',{'sessionId':session,'prompt':[{'type':'text','text':'Wait for a response.'}]})
        assert waiting.wait(5)
        send(None,'session/cancel',{'sessionId':session})
        cancelled=receive(5)
        assert cancelled.get('result',{}).get('stopReason')=='cancelled', cancelled
        assert 'VOB_GROK_INSTRUCTIONS_SENTINEL_119' in json.dumps(requests[-1]), 'Native Grok continuation instructions missing'
        print('GROK-ACP PASS: pinned binary; initialize; cached-token capability auth; native model; session MCP discovery and tool call; streamed tool/result/follow-up; cancellation')
    finally:
        finish.set();os.killpg(process.pid,signal.SIGKILL);process.communicate(timeout=5)
        server.shutdown();server.server_close()
