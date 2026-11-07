#!/usr/bin/python3
"""Opt-in pinned CLIProxyAPI OpenCode routing/reload check; loopback fixtures only.
Run from the repo: python3 deploy/cliproxyapi/probe-opencode.py /path/to/cli-proxy-api
Uses fake credentials, no owner store or internet. The argument must be the
reviewed v8.0.48 no-plugin Linux amd64 binary; its digest is checked before exec.
"""
import sys,http.server,threading,json,tempfile,pathlib,subprocess,socket,time,urllib.request,os,hashlib
binary=pathlib.Path(sys.argv[1]).resolve()
assert hashlib.sha256(binary.read_bytes()).hexdigest()=='56952cf09ee26994e2485f91bf6fab3ed4cf59300da6fb96f1f1823c938e0437'
calls=[]
class Handler(http.server.BaseHTTPRequestHandler):
 def log_message(self,*args): pass
 def do_POST(self):
  body=json.loads(self.rfile.read(int(self.headers['Content-Length'])))
  calls.append((self.headers.get('Authorization'),self.headers.get('x-opencode-session'),self.headers.get('User-Agent'),body.get('model')))
  raw=json.dumps({'id':'fixture','object':'chat.completion','created':0,'model':body['model'],'choices':[{'index':0,'message':{'role':'assistant','content':'ok'},'finish_reason':'stop'}],'usage':{'prompt_tokens':1,'completion_tokens':1,'total_tokens':2}}).encode()
  self.send_response(200);self.send_header('Content-Type','application/json');self.send_header('Content-Length',str(len(raw)));self.end_headers();self.wfile.write(raw)
server=http.server.ThreadingHTTPServer(('127.0.0.1',0),Handler);threading.Thread(target=server.serve_forever,daemon=True).start()
with tempfile.TemporaryDirectory(prefix='vob-t110-capi-',dir=pathlib.Path.home()/'.cache') as work:
 root=pathlib.Path(work)
 with socket.socket() as sock:sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
 config=json.loads(pathlib.Path('deploy/cliproxyapi/config.json').read_text());config['server']['port']=port;config['access']['api-keys']=['fixture-client'];config['oauth']['auth-dir']=str(root/'auth');(root/'auth').mkdir()
 config['api-keys']['openai-compatibility']=[{'name':p,'base-url':f'http://127.0.0.1:{server.server_port}/v1','headers':{'User-Agent':'$User-Agent','x-opencode-session':'$x-opencode-session'},'keys':[{'api-key':key}], 'models':[{'name':model,'alias':p+'/'+model}]} for p,key,model in [('opencode','fixture-console','big-pickle'),('opencode-go','fixture-go','glm-5.3')]]
 file=root/'config.json';file.write_text(json.dumps(config))
 proc=subprocess.Popen([str(binary),'--config',str(file),'--local-model'],cwd=root,env={'HOME':str(root),'PATH':'/usr/bin:/bin'},stdout=(root/"probe.log").open("w"),stderr=subprocess.STDOUT)
 opener=urllib.request.build_opener(urllib.request.ProxyHandler({}))
 def request(model=None):
  data=None if model is None else json.dumps({'model':model,'messages':[{'role':'user','content':'fixture'}]}).encode()
  req=urllib.request.Request(f'http://127.0.0.1:{port}/v1/'+('models' if model is None else 'chat/completions'),data=data,headers={'Authorization':'Bearer fixture-client','Content-Type':'application/json','User-Agent':'OpenCode/fixture','x-opencode-session':'fixture-session'})
  with opener.open(req,timeout=3) as response:return json.load(response)
 try:
  for attempt in range(100):
   try:models=request();break
   except OSError:
    assert proc.poll() is None,'adapter exited';time.sleep(.05)
  assert {'opencode/big-pickle','opencode-go/glm-5.3'}<=set(r['id'] for r in models['data'])
  request('opencode/big-pickle');request('opencode-go/glm-5.3')
  assert calls[0]==('Bearer fixture-console','fixture-session','OpenCode/fixture','big-pickle'),calls[0]
  assert calls[1]==('Bearer fixture-go','fixture-session','OpenCode/fixture','glm-5.3'),calls[1]
  time.sleep(1)
  config['api-keys']['openai-compatibility'][1]['keys'][0]['api-key']='fixture-go-rotated';file.write_text(json.dumps(config))
  for attempt in range(60):
   time.sleep(.1);request('opencode-go/glm-5.3')
   if calls[-1][0]=='Bearer fixture-go-rotated':break
  else:
   print((root/'probe.log').read_text()[-12000:]);raise AssertionError('key update not loaded')
  print(json.dumps({'pinned_adapter':'8.0.48','console_and_go_aliases':True,'distinct_credentials':True,'native_headers':True,'in_place_config_reload':True}))
 finally:
  proc.terminate()
  try:proc.wait(timeout=5)
  except subprocess.TimeoutExpired:proc.kill();proc.wait()
server.shutdown();server.server_close()
