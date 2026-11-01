#!/usr/bin/env python3
import hashlib
import io
import urllib.error
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch, Mock
from runtime import compose, deployment
from harden import harden
from publish import preflight, signup_refused, cleanup_probe
from prepare import prepare

ROOT = Path(__file__).parent
CONFIG = dict(guest_hostname='bot.example.net',guest_zone='example.net',owner_access_zone='owner.test',owner_hostnames=['fleet.owner.test'])

class RuntimeTests(unittest.TestCase):
    def test_prepare_retry_preserves_secrets_and_refuses_drift(self):
        with tempfile.TemporaryDirectory() as directory:
            output=Path(directory)/'runtime'
            image='sha256:'+'a'*64
            prepare(CONFIG,image,'x'*32,output)
            secrets={name:(output/name).read_bytes() for name in ('db-password','runtime.json')}
            prepare(CONFIG,image,'y'*32,output)
            self.assertEqual((output/'task-token').read_text(),'y'*32)
            for name,value in secrets.items():
                self.assertEqual((output/name).read_bytes(),value)
            for config,digest in [(dict(CONFIG,guest_hostname='other.example.net'),image),
                                  (CONFIG,'sha256:'+'b'*64)]:
                with self.assertRaises(ValueError): prepare(config,digest,'z'*32,output)
            (output/'daemon.json').write_text('{}')
            with self.assertRaises(ValueError): prepare(CONFIG,image,'z'*32,output)
            self.assertEqual((output/'task-token').read_text(),'y'*32)

    def test_prepare_partial_and_symlink_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            output=Path(directory)/'runtime';output.mkdir()
            with self.assertRaises(ValueError): prepare(CONFIG,'sha256:'+'a'*64,'x'*32,output)
        with tempfile.TemporaryDirectory() as directory:
            output=Path(directory)/'runtime'
            prepare(CONFIG,'sha256:'+'a'*64,'x'*32,output)
            (output/'task-token').unlink()
            (output/'task-token').symlink_to(output/'db-password')
            with self.assertRaises(ValueError): prepare(CONFIG,'sha256:'+'a'*64,'x'*32,output)

    def test_prepare_each_persisted_step_refuses_damage(self):
        for name in ('compose.json','daemon.json','deployment.json','start.cjs',
                     'origin.json','data/public/phone.html','data/public/connect-phone.js',
                     'db-password','runtime.json','preparation.json'):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                output=Path(directory)/'runtime'
                prepare(CONFIG,'sha256:'+'a'*64,'x'*32,output)
                (output/name).write_text('{}')
                with self.assertRaises(ValueError):
                    prepare(CONFIG,'sha256:'+'a'*64,'y'*32,output)
                self.assertEqual((output/'task-token').read_text(),'x'*32)

    def test_install_retry_and_drift(self):
        with tempfile.TemporaryDirectory() as directory:
            command=[sys.executable,str(ROOT/'install.py'),directory]
            subprocess.run(command,check=True,capture_output=True)
            subprocess.run(command,check=True,capture_output=True)
            (Path(directory)/'opt/vegetableos/rakazo/runtime.py').write_text('# drift')
            self.assertNotEqual(subprocess.run(command,capture_output=True).returncode,0)

    def test_manifest_pins(self):
        raw = (ROOT / 'manifest.json').read_bytes()
        self.assertEqual(hashlib.sha256(raw).hexdigest(), (ROOT / 'manifest.sha256').read_text().strip())
        manifest = json.loads(raw)
        self.assertEqual(manifest['egress'],['exp.host:443'])
        self.assertTrue(manifest['ports'] and manifest['credential_types'])
        for a in manifest['artifacts']:
            if a['url'] is None:
                self.assertEqual(hashlib.sha256((ROOT / a['name']).read_bytes()).hexdigest(),a['sha256'],a['name'])

    def test_hardening(self):
        stack = compose('sha256:' + 'a'*64)
        self.assertEqual(stack['services']['web']['ports'],['10.231.0.2:8080:8080'])
        self.assertTrue(stack['networks']['data']['internal'])
        mounts=stack['services']['web']['volumes']
        self.assertEqual(mounts,['./data/public:/data/public:ro','./origin.json:/run/rakazo/origin.json:ro','./start.cjs:/run/rakazo/start.cjs:ro'])
        for name, service in stack['services'].items():
            self.assertNotIn('privileged',service)
            self.assertNotIn('network_mode',service)
            self.assertIn('mem_limit',service)
            self.assertIn('cpus',service)
            if name != 'web': self.assertNotIn('ports',service)
            if name in ('api','worker'):
                env=service['environment']
                self.assertEqual(env['SIGNUPS_ENABLED'],'false')
                self.assertEqual(env['MCP_STDIO_ENABLED'],'false')
                self.assertEqual(env['MCP_ALLOW_PRIVATE_ENDPOINT'],'true')
                self.assertNotIn('OPENAI_API_KEY',env)
                self.assertTrue(service['read_only'])
        with self.assertRaises(ValueError): compose('app:latest')
        files=deployment(CONFIG,'sha256:'+'a'*64)
        self.assertIn('phone.html',files)
        self.assertNotIn('token',files['phone.html'])

    def test_publication_refuses_down_stack(self):
        with patch('publish.subprocess.check_output',return_value=b''):
            with patch('publish.subprocess.run',side_effect=subprocess.CalledProcessError(1,'docker')):
                with self.assertRaises(subprocess.CalledProcessError): preflight('/nonexistent',CONFIG)

    def test_signup_classifier(self):
        for code, body, expected in [
            (400,b'{"code":"REGISTRATION_CLOSED"}',True),
            (400,b'{"code":"OTHER"}',False),
            (403,b'{"code":"REGISTRATION_CLOSED"}',False),
            (200,b'{"code":"REGISTRATION_CLOSED"}',False),
            (201,b'{}',False),(302,b'{}',False),(400,b'not json',False),
            (400,b'[]',False)]:
            self.assertEqual(signup_refused(code,body),expected)

    def test_publication_live_responses_and_cleanup(self):
        with tempfile.TemporaryDirectory() as d:
            emails, passwords = [], []
            def accepted(req,timeout):
                payload=json.loads(req.data)
                emails.append(payload['email']); passwords.append(payload['password'])
                return Mock(status=201)
            with patch('publish.subprocess.check_output',return_value=b'api worker'), patch('publish.subprocess.run',return_value=Mock(stdout='0\n')) as run, patch('publish.urllib.request.build_opener') as opener:
                opener.return_value.open.side_effect=accepted
                for _ in range(2):
                    with self.assertRaisesRegex(ValueError,'publication refused'): preflight(d,CONFIG)
                self.assertEqual(len(set(emails)),2); self.assertEqual(len(set(passwords)),2)
                records=[json.loads(line) for line in (Path(d)/'publication-cleanup.jsonl').read_text().splitlines()]
                self.assertEqual([r['email'] for r in records],emails)
                self.assertTrue(all(r['deleted'] and r['remaining']==0 for r in records))
                self.assertIn('DELETE FROM "user"',run.call_args.kwargs['input'])
                for code,body,ok in [(400,b'{"code":"REGISTRATION_CLOSED"}',True),(403,b'{"message":"signup off"}',False),(302,b'{}',False)]:
                    opener.return_value.open.side_effect=urllib.error.HTTPError('local',code,'',{},io.BytesIO(body))
                    if ok: self.assertEqual(preflight(d,CONFIG),'https://bot.example.net')
                    else:
                        with self.assertRaises(ValueError): preflight(d,CONFIG)
                        self.assertTrue((Path(d)/'publication-probe-pending.json').exists())
                        (Path(d)/'publication-probe-pending.json').unlink()
            with patch('publish.subprocess.run',return_value=Mock(stdout='1')):
                with self.assertRaisesRegex(ValueError,'cleanup unverified'):
                    cleanup_probe(Path(d),'publication-probe-'+'a'*32+'@example.invalid')

    def test_private_preparation(self):
        with tempfile.TemporaryDirectory() as d:
            output=Path(d)/'deployment'
            prepare(CONFIG,'sha256:'+'a'*64,'task-capability-123456',output)
            self.assertEqual(json.loads((output/'origin.json').read_text()),{'origin':'https://bot.example.net'})
            self.assertEqual((output/'task-token').stat().st_mode & 0o777,0o600)
            self.assertEqual(output.stat().st_mode & 0o777,0o700)
            self.assertTrue((output/'data/public/connect-phone.js').is_file())
            self.assertNotIn('task-capability', (output/'compose.json').read_text())
            self.assertNotIn('task-capability', (output/'runtime.json').read_text())

    def test_source_restrictions(self):
        # Optional pinned upstream cache: tests do not fetch or redistribute it.
        archive=ROOT.parent.parent / 'target/rakazo-audit/upstream.tar.gz'
        if not archive.exists(): self.skipTest('upstream cache absent; build performs the same patch assertions')
        with tempfile.TemporaryDirectory() as d:
            with tarfile.open(archive) as tar: tar.extractall(d,filter='data')
            source=next(Path(d).iterdir())
            harden(source)
            tools=(source/'packages/adapters/src/builtin-tools.ts').read_text()
            self.assertIn('builtinAgentTools.splice(i, 1)',tools)
            self.assertIn('Broker provider required',(source/'packages/adapters/src/executor.ts').read_text())
            self.assertIn('dispatcherFetch(url, { ...{dispatcher: expoDispatcher},',(source/'packages/adapters/src/expo-push.ts').read_text())
            self.assertIn('10.231.0.1:4750',(source/'packages/adapters/src/expo-push.ts').read_text())
            self.assertIn('provider !== OPENAI_COMPATIBLE_PROVIDER_ID && !credential',(source/'packages/adapters/src/executor.ts').read_text())
            self.assertIn('Broker model required',(source/'packages/adapters/src/model-selection.ts').read_text())
            # Execute the patched upstream selection functions after stripping TS.
            script = r"""
const fs = require('node:fs'), vm = require('node:vm');
const {stripTypeScriptTypes} = require('node:module');
const root = process.argv[1];
const context = vm.createContext({
  OPENAI_COMPATIBLE_PROVIDER_ID:'openai-compatible',
  usableModelId: x => x, deploymentModelRole: () => ({primary:null}),
});
for (const [file,start,end] of [
 ['model-roles.ts','export function selectConfiguredModel(',null],
 ['model-selection.ts','export function pinnedModelCredentialError(','/** A server key'],
 ['model-selection.ts','export async function validateConnectedModelChoice(','export function']]) {
 let text=fs.readFileSync(root+'/packages/adapters/src/'+file,'utf8');
 const from=text.indexOf(start); let to=end ? text.indexOf(end,from+start.length) : -1;
 if (file==='model-selection.ts' && start.includes('validateConnected')) {
   // Isolate by balanced braces after the signature, including the default {}.
   const body=text.indexOf(') {',from)+2; let depth=1; to=body+1;
   for (;depth;to++) { if(text[to]==='{') depth++; else if(text[to]==='}') depth--; }
 }
 text=text.slice(from,to<0?undefined:to).replace(/^export /,'');
 vm.runInContext(stripTypeScriptTypes(text),context);
}
const choice={modelProvider:'openai-compatible',modelId:'gpt-5.4'};
const selected=context.selectConfiguredModel({override:choice,overrideCredential:null,main:null,defaults:{}});
if(selected.provider!=='openai-compatible'||selected.id!=='gpt-5.4') throw Error('headless selection failed');
if(context.pinnedModelCredentialError(choice,null)!==undefined) throw Error('headless pin failed');
if(context.pinnedModelCredentialError({...choice,modelId:'other'},null)===undefined) throw Error('unexpected model accepted');
context.validateConnectedModelChoice(null,null,null,'openai-compatible','gpt-5.4').then(error=>{if(error) throw Error(error)});
"""
            subprocess.run(['node','-e',script,str(source)],check=True)
            subprocess.run(['node', 'scripts/rakazo-expo.mjs', str(source)], check=True, timeout=30)
            # Optimized Python cannot bypass a missing source marker.
            tools_file=source/'packages/adapters/src/builtin-tools.ts'
            tools_file.write_text('no marker')
            result=subprocess.run([sys.executable,'-O',str(ROOT/'harden.py'),str(source)],capture_output=True)
            self.assertNotEqual(result.returncode,0)
            self.assertIn(b'marker missing',result.stderr)
            self.assertIn('Skills are catalog-only',(source/'apps/api/src/agent-skills.ts').read_text())

    def test_every_source_patch_requires_marker(self):
        archive=ROOT.parent.parent/'target/rakazo-audit/upstream.tar.gz'
        if not archive.exists(): self.skipTest('pinned upstream cache absent')
        targets={
            'packages/adapters/src/builtin-tools.ts':'export const agentConnectionTools:',
            'packages/adapters/src/skill-tools.ts':'export async function skillCreateFromTool',
            'apps/api/src/agent-skills.ts':'    async create(',
            'packages/adapters/src/executor.ts':'async function resolveModelKeyMaterial(',
            'packages/adapters/src/model-roles.ts':'Boolean(credential || (provider && provider === input.hostedProvider))',
            'packages/adapters/src/model-selection.ts':'export async function validateConnectedModelChoice(',
            'packages/adapters/src/expo-push.ts':'const EXPO_PUSH_URL =',
            'packages/adapters/src/builtin-skills.ts':'}> = SKILLS.map',
        }
        with tempfile.TemporaryDirectory() as d:
            with tarfile.open(archive) as tar: tar.extractall(d,filter='data')
            source=next(Path(d).iterdir())
            originals={name:(source/name).read_text() for name in targets}
            for name,marker in targets.items():
                with self.subTest(name=name):
                    for other,text in originals.items(): (source/other).write_text(text)
                    self.assertIn(marker,originals[name])
                    (source/name).write_text(originals[name].replace(marker,'MISSING'))
                    result=subprocess.run([sys.executable,'-O',str(ROOT/'harden.py'),str(source)],capture_output=True)
                    self.assertNotEqual(result.returncode,0,name)

if __name__ == '__main__': unittest.main()
