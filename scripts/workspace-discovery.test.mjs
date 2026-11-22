import { execFileSync } from "node:child_process";
import test from "node:test";

test("installed skills include direct installs, de-duplicate client links and tolerate unreadable entries", () => {
  execFileSync("python3", [
    "-c",
    `
import importlib.util, pathlib, tempfile
spec=importlib.util.spec_from_file_location('skills','templates/ubuntu-26.04/installed-skills.py')
m=importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
with tempfile.TemporaryDirectory() as temporary:
 home=pathlib.Path(temporary)
 skill=home/'.agents/skills/hello-world'; skill.mkdir(parents=True)
 (skill/'SKILL.md').write_text('---\\nname: hello-world\\ndescription: Example skill\\n---\\nBody')
 other=home/'.claude/skills'; other.mkdir(parents=True); (other/'hello-world').symlink_to(skill)
 (other/'broken').symlink_to(home/'missing')
 assert m.inventory(home)=={'state':'running','skills':[{'name':'hello-world','description':'Example skill','location':'~/.agents/skills/hello-world'}]}
 project=home/'project'; local=project/'.opencode/skills/local-review'; local.mkdir(parents=True)
 (local/'SKILL.md').write_text('---\\nname: local-review\\ndescription: >\\n  Review a change\\n  in this project.\\n---\\nBody')
 rows=m.inventory(home,project)['skills']
 assert len(rows)==2 and rows[1]['description']=='Review a change in this project.'
`,
  ]);
});

test("OpenCode free and Go models use separate host credentials and aliases", () => {
  execFileSync("python3", [
    "-c",
    `
import importlib.util, pathlib, tempfile, json
from unittest.mock import patch
spec=importlib.util.spec_from_file_location('accounts','deploy/cliproxyapi/accounts.py')
m=importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
catalog=json.loads(pathlib.Path('deploy/cliproxyapi/opencode-models.json').read_text())
with tempfile.TemporaryDirectory() as temporary:
 root=pathlib.Path(temporary); root.chmod(0o700); (root/'broker-key').write_text('a'*64)
 groups=m.configuration(root,{'access':{}},catalog)['api-keys']['openai-compatibility']
 assert len(groups)==1 and groups[0]['keys']==[{'api-key':'public'}]
 assert any(v['alias']=='opencode/big-pickle' for v in groups[0]['models'])
 assert all(catalog['opencode']['models'][v['name']]['free'] for v in groups[0]['models'])
 with patch.object(m.subprocess,'run'):
  response=m.set_key(root,'opencode-go','SECRET-FIXTURE')
 assert 'SECRET' not in json.dumps(response) and response['configured'] is True
 assert (root/'opencode-keys.json').stat().st_mode & 0o777==0o600
 groups=m.configuration(root,{'access':{}},catalog)['api-keys']['openai-compatibility']
 assert groups[0]['keys']==[{'api-key':'public'}]
 assert groups[1]['keys']==[{'api-key':'SECRET-FIXTURE'}]
 assert all(v['alias'].startswith('opencode-go/') for v in groups[1]['models'])
 assert groups[1]['base-url']=='https://opencode.ai/inference/go/openai/v1'
 assert groups[1]['headers']['x-opencode-session']=='$x-opencode-session'
 (root/'opencode-keys.json').unlink(); (root/'opencode-keys.json').symlink_to(root/'broker-key')
 try: m.opencode_keys(root)
 except ValueError: pass
 else: raise AssertionError('followed credential symlink')
`,
  ]);
});
