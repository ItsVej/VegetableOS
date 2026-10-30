#!/bin/bash
# Offline correctness, synthetic scale and benchmark fixtures, run as ubuntu in the workspace created by veg-node.
set -Eeuo pipefail
trap 'echo "WORKTREE-GUEST-ERROR line=$LINENO"' ERR
[[ $(id -u) != 0 && $(findmnt -rn --mountpoint /workspace -o FSTYPE) == btrfs ]]
set -a
source /etc/environment
set +a
export CARGO_NET_OFFLINE=true UV_OFFLINE=true
[[ $(source /etc/os-release; echo "$VERSION_ID") == 26.04 ]]
cat /etc/os-release
id
uname -a
file /usr/local/bin/veg-guest
veg-guest --version
btrfs --version
cargo --version
printf 'BENCH-ENVIRONMENT guest_vcpus=%s; outer dev VM has 4 vCPUs; workspace memory=2GiB\n' "$(nproc)"
mkdir -p /home/ubuntu/offline-js /home/ubuntu/offline-python /home/ubuntu/ext4
cd /home/ubuntu/offline-js
printf '{"name":"warm-dep","version":"0.1.0","main":"index.js","bin":{"warm-js":"bin.js"}}\n' > package.json
printf 'module.exports = {value: 42, path: __filename};\n' > index.js
printf '#!/usr/bin/env node\nconsole.log(require("warm-dep").path);\n' > bin.js
chmod +x bin.js
pnpm pack --pack-destination /home/ubuntu/offline-js
python3 - <<'PY'
from pathlib import Path
from zipfile import ZipFile
base = 'warm_dep-0.1.0.dist-info/'
files = {'warm_dep/__init__.py': 'VALUE = 42\ndef main():\n print(__file__)\n',
         base+'METADATA': 'Metadata-Version: 2.1\nName: warm-dep\nVersion: 0.1.0\n',
         base+'WHEEL': 'Wheel-Version: 1.0\nGenerator: VegetableOS-offline-fixture\nRoot-Is-Purelib: true\nTag: py3-none-any\n',
         base+'entry_points.txt': '[console_scripts]\nwarm-python = warm_dep:main\n'}
files[base+'RECORD'] = ''.join(name+',,\n' for name in [*files, base+'RECORD'])
with ZipFile('/home/ubuntu/offline-python/warm_dep-0.1.0-py3-none-any.whl','w') as archive:
    for name, content in files.items(): archive.writestr(name,content)
PY
veg-guest worktree init fixture
cd /workspace/fixture/main
git config user.name Fixture
git config user.email fixture@example.invalid
mkdir -p lib/src app/src outside/src vendor packages/nested fuzz/src configured/src .cargo editable/editable_source
cp /home/ubuntu/offline-js/warm-dep-0.1.0.tgz vendor/
cat > Cargo.toml <<'TOML'
[workspace]
resolver = "3"
members = ["lib", "app", "outside", "manifest", "manifest-app", "generated"]
exclude = ["fuzz", "configured"]
TOML
printf '[package]\nname="warm-lib"\nversion="0.1.0"\nedition="2024"\n' > lib/Cargo.toml
printf 'pub fn answer() -> u32 { 42 }\n' > lib/src/lib.rs
printf '[package]\nname="warm-app"\nversion="0.1.0"\nedition="2024"\n[dependencies]\nwarm-lib={path="../lib"}\n' > app/Cargo.toml
printf '[package]\nname="warm-outside"\nversion="0.1.0"\nedition="2024"\n' > outside/Cargo.toml
printf 'fn main() { print!("{}", include_str!("../../README.md")); }\n' > outside/src/main.rs
printf 'original outside input\n' > README.md
# Manifest-directory runtime fixtures, a dependent, and build-script output.
mkdir -p manifest/src manifest-app/src generated/src
printf '[package]\nname="warm-manifest"\nversion="0.1.0"\nedition="2024"\n' > manifest/Cargo.toml
printf 'original manifest fixture\n' > manifest/fixture.txt
cat > manifest/src/lib.rs <<'RUST'
pub fn fixture() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/fixture.txt")).unwrap()
}
#[test]
fn fixture_path() {
    assert_eq!(option_env!("CARGO_MANIFEST_DIR"), Some(env!("CARGO_MANIFEST_DIR")));
    print!("MANIFEST-FIXTURE: {}", fixture());
}
RUST
printf '[package]\nname="warm-manifest-app"\nversion="0.1.0"\nedition="2024"\n[dependencies]\nwarm-manifest={path="../manifest"}\n' > manifest-app/Cargo.toml
printf 'fn main() { print!("{}", warm_manifest::fixture()); }\n' > manifest-app/src/main.rs
printf '[package]\nname="warm-generated"\nversion="0.1.0"\nedition="2024"\n' > generated/Cargo.toml
printf 'original generated fixture\n' > generated/fixture.txt
cat > generated/build.rs <<'RUST'
fn main() {
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(output.join("fixture-path"), concat!(env!("CARGO_MANIFEST_DIR"), "/fixture.txt")).unwrap();
    println!("cargo::rerun-if-changed=build.rs");
}
RUST
cat > generated/src/main.rs <<'RUST'
fn main() {
    print!("{}", std::fs::read_to_string(include_str!(concat!(env!("OUT_DIR"), "/fixture-path"))).unwrap());
}
RUST
# Independent nested workspaces: default, config-selected and env-selected targets.
for name in fuzz configured; do
    printf '[workspace]\n[package]\nname="warm-%s"\nversion="0.1.0"\nedition="2024"\n' "$name" > "$name/Cargo.toml"
    printf 'fn main() { print!("{}", include_str!("../../README.md")); }\n' > "$name/src/main.rs"
done
mkdir -p configured/.cargo
printf '[build]\ntarget-dir="custom-cache"\n' > configured/.cargo/config.toml
cat > editable/pyproject.toml <<'EDITABLE'
[build-system]
requires = ["setuptools"]
build-backend = "setuptools.build_meta"
[project]
name = "warm-editable"
version = "0.1.0"
[tool.setuptools]
packages = ["warm_editable"]
[tool.setuptools.package-dir]
warm_editable = "editable_source"
EDITABLE
printf 'VALUE = "original"\n' > editable/editable_source/__init__.py

printf 'fn main() { println!("{}", warm_lib::answer()); }\n' > app/src/main.rs
printf '{"name":"warm-fixture","version":"0.1.0","private":true,"dependencies":{"warm-dep":"file:./vendor/warm-dep-0.1.0.tgz"}}\n' > package.json
cp package.json packages/nested/package.json
python3 - <<'NESTED'
import json
from pathlib import Path
p=Path('packages/nested/package.json'); d=json.loads(p.read_text()); d['name']='nested-fixture'; d['dependencies']['warm-dep']='file:../../vendor/warm-dep-0.1.0.tgz'; p.write_text(json.dumps(d)+'\n')
NESTED
printf 'packages:\n  - packages/*\n' > pnpm-workspace.yaml
printf 'target/\ncustom-cache/\nenv-cache/\nnode_modules/\n.venv/\n__pycache__/\n*.egg-info/\n' > .gitignore
cat > /home/ubuntu/install-deps.sh <<'INSTALL'
#!/bin/bash
set -euo pipefail
if [[ $(findmnt -rn -T "$PWD" -o FSTYPE) == btrfs ]]; then
    store=/workspace/.pnpm-store; method=clone
    export UV_CACHE_DIR=/workspace/.uv-cache
else
    store=/home/ubuntu/offline-store; method=copy
    export UV_CACHE_DIR=/home/ubuntu/.cache/uv
fi
pnpm install --offline --frozen-lockfile --store-dir "$store" --package-import-method "$method" >/dev/null
uv venv --offline --python /usr/bin/python3 .venv >/dev/null
uv pip install --offline --link-mode "$method" --python .venv/bin/python /home/ubuntu/offline-python/warm_dep-0.1.0-py3-none-any.whl >/dev/null
# Use the cached distro wheel, without indexes, build isolation or downloads.
uv pip install --offline --link-mode "$method" --python .venv/bin/python /usr/share/python-wheels/setuptools-*.whl >/dev/null
uv pip install --offline --no-build-isolation --link-mode "$method" --python .venv/bin/python --editable ./editable >/dev/null
/home/ubuntu/build-fixture.sh
INSTALL
cat > /home/ubuntu/build-fixture.sh <<'BUILD'
#!/bin/bash
set -euo pipefail
cargo build --offline >/dev/null
(cd fuzz; cargo build --offline >/dev/null)
(cd configured; cargo build --offline >/dev/null)
(cd fuzz; CARGO_TARGET_DIR=../env-cache cargo build --offline >/dev/null)
cargo test --offline --workspace --no-run >/dev/null
BUILD
chmod +x /home/ubuntu/build-fixture.sh
chmod +x /home/ubuntu/install-deps.sh
pnpm install --offline --store-dir /workspace/.pnpm-store --package-import-method clone
/home/ubuntu/install-deps.sh
# Force import-hook editable mode and warm its bytecode cache before snapshot.
.venv/bin/python -c 'import warm_editable; assert warm_editable.VALUE == "original"'
compgen -G '.venv/lib/python*/site-packages/__editable__*finder.py' >/dev/null
# Absolute source-internal links exercise relocation; pnpm itself uses relative links.
ln -s /workspace/fixture/main/node_modules/.pnpm node_modules/absolute-store
git add .
git commit -m initial
printf '// history\n' >> app/src/main.rs
git commit -am history
cargo build --offline -vv
sync
# Control: demonstrate Cargo's unprotected outside-root false-Fresh behavior.
btrfs subvolume snapshot . ../raw-outside
printf 'edited raw outside input\n' > ../raw-outside/README.md
(cd ../raw-outside; cargo build --offline -vv > /home/ubuntu/raw-outside.log 2>&1; [[ $(target/debug/warm-outside) == 'original outside input' ]])
grep 'Fresh warm-outside' /home/ubuntu/raw-outside.log
printf 'CARGO-OUTSIDE-CONTROL: false Fresh, old output after editing snapshot README.md\n'
printf 'edited raw manifest fixture\n' > ../raw-outside/manifest/fixture.txt
printf 'edited raw generated fixture\n' > ../raw-outside/generated/fixture.txt
(cd ../raw-outside
 cargo test --offline -p warm-manifest -- --nocapture > /home/ubuntu/raw-manifest.log 2>&1
 cat /home/ubuntu/raw-manifest.log
 if grep -q 'Compiling warm-manifest' /home/ubuntu/raw-manifest.log; then exit 1; fi
 grep 'MANIFEST-FIXTURE: original manifest fixture' /home/ubuntu/raw-manifest.log
 [[ $(target/debug/warm-manifest-app) == 'original manifest fixture' ]]
 cargo build --offline -p warm-generated -vv > /home/ubuntu/raw-generated.log 2>&1
 grep 'Fresh warm-generated' /home/ubuntu/raw-generated.log
 [[ $(target/debug/warm-generated) == 'original generated fixture' ]])
printf 'CARGO-MANIFEST-CONTROL: old test binary stays Fresh and reads main fixture; old dependent binary and Fresh build-script output read main too\n'
btrfs subvolume delete ../raw-outside
python3 - <<'PY'
import json,subprocess,time
start=time.perf_counter()
r=json.loads(subprocess.check_output(['veg-guest','worktree','new','feature','--json']))
elapsed=time.perf_counter()-start
print('WORKTREE-NEW elapsed_seconds=%.6f output=%s' % (elapsed,json.dumps(r)),flush=True)
assert elapsed < 1, elapsed
assert r['schema_version']==1 and r['worktrees'][0]['branch']=='feature'
PY
cd ../feature
[[ -z $(git status --porcelain) ]]
git worktree prune --expire now
git worktree list --porcelain
[[ $(git worktree list --porcelain | grep -c '^branch ') == 2 ]]
[[ $(git branch --show-current) == feature ]]
[[ $(readlink node_modules/absolute-store) == /workspace/fixture/feature/node_modules/.pnpm ]]
node -e 'const d=require("warm-dep"); if(d.value!==42 || !d.path.startsWith(process.cwd()+"/")) throw Error(JSON.stringify(d)); console.log("NODE-RESOLVE",d.path)'
.venv/bin/python -c 'import warm_dep,os; assert warm_dep.VALUE==42 and warm_dep.__file__.startswith(os.getcwd()+"/"); print("PYTHON-RESOLVE", warm_dep.__file__)'
[[ $(.venv/bin/warm-python) == /workspace/fixture/feature/.venv/* ]]
.venv/bin/python - <<'EDITABLE'
from pathlib import Path
import importlib, json, warm_editable
source=Path('editable/editable_source/__init__.py')
source.write_text('VALUE = "feature edit"\n')
importlib.invalidate_caches()
importlib.reload(warm_editable)
assert warm_editable.VALUE == 'feature edit', warm_editable.__file__
assert warm_editable.__file__.startswith('/workspace/fixture/feature/'), warm_editable.__file__
assert Path('../main/editable/editable_source/__init__.py').read_text() == 'VALUE = "original"\n'
record=next(Path('.venv').glob('lib/python*/site-packages/warm_editable-*.dist-info/direct_url.json'))
assert json.loads(record.read_text())['url'] == 'file:///workspace/fixture/feature/editable'
print('PYTHON-EDITABLE PASS: setuptools finder imports edited feature source; main unchanged; direct_url relocated', flush=True)
EDITABLE

source .venv/bin/activate
[[ $VIRTUAL_ENV == /workspace/fixture/feature/.venv ]]
deactivate
python3 - <<'PY'
import subprocess,time
start=time.perf_counter()
r=subprocess.run(['cargo','build','--offline','-vv'],text=True,capture_output=True,check=True)
print('CARGO-SNAPSHOT elapsed_seconds=%.6f\n%s%s' % (time.perf_counter()-start,r.stdout,r.stderr),flush=True)
assert all('Compiling '+name in r.stderr for name in ['warm-lib','warm-app','warm-outside','warm-manifest','warm-manifest-app','warm-generated'])
PY
printf 'edited feature manifest fixture\n' > manifest/fixture.txt
printf 'edited feature generated fixture\n' > generated/fixture.txt
cargo test --offline -p warm-manifest -- --nocapture > /home/ubuntu/feature-manifest.log 2>&1
grep 'MANIFEST-FIXTURE: edited feature manifest fixture' /home/ubuntu/feature-manifest.log
[[ $(target/debug/warm-manifest-app) == 'edited feature manifest fixture' ]]
[[ $(target/debug/warm-generated) == 'edited feature generated fixture' ]]
[[ $(../main/target/debug/warm-manifest-app) == 'original manifest fixture' ]]
[[ $(../main/target/debug/warm-generated) == 'original generated fixture' ]]
(cd ../main; cargo test --offline -p warm-manifest -- --nocapture) > /home/ubuntu/main-manifest.log 2>&1
grep 'MANIFEST-FIXTURE: original manifest fixture' /home/ubuntu/main-manifest.log
printf 'CARGO-MANIFEST-FIXED PASS: rebuilt test, dependent and build-script paths read feature fixtures; main unchanged\n'
[[ $(node_modules/.bin/warm-js) == /workspace/fixture/feature/* ]]
[[ $(packages/nested/node_modules/.bin/warm-js) == /workspace/fixture/feature/* ]]
python3 - <<'PNPM'
from pathlib import Path
import json
state=json.loads(Path('node_modules/.pnpm-workspace-state-v1.json').read_text())
assert set(state['projects'])=={'/workspace/fixture/feature','/workspace/fixture/feature/packages/nested'},state
for name in ['node_modules/.bin/warm-js','packages/nested/node_modules/.bin/warm-js']:
    shim=Path(name).read_text()
    assert '/workspace/fixture/main/' not in shim,(name,shim)
    print('PNPM-SHIM',name,*[line for line in shim.splitlines() if 'NODE_PATH' in line],sep='\n',flush=True)
print('PNPM-RELOCATE PASS: root/nested bin output and workspace-state projects point at feature',flush=True)
PNPM
python3 - <<'EDIT'
from pathlib import Path
import subprocess,time

def build():
    r=subprocess.run(['cargo','build','--offline','-vv'], text=True,capture_output=True,check=True)
    print(r.stderr,flush=True)
    return r.stderr

def main_fresh():
    r=subprocess.run(['cargo','build','--offline','-vv'],cwd='../main',text=True,capture_output=True,check=True)
    assert 'Compiling' not in r.stderr and all('Fresh '+n in r.stderr for n in ['warm-lib','warm-app','warm-outside']),r.stderr
    assert subprocess.check_output(['../main/target/debug/warm-app'],text=True).strip()=='42'
    print('CARGO-MAIN: all three crates Fresh; output=42',flush=True)

time.sleep(1.1)
Path('lib/src/lib.rs').write_text('pub fn answer() -> u32 { 43 }\n')
log=build()
assert 'Compiling warm-lib' in log and 'Compiling warm-app' in log and 'Fresh warm-outside' in log
assert subprocess.check_output(['target/debug/warm-app'],text=True).strip()=='43'
main_fresh()
time.sleep(1.1)
Path('README.md').write_text('edited feature outside input\n')
log=build()
assert 'Compiling warm-outside' in log and 'Fresh warm-lib' in log and 'Fresh warm-app' in log
assert subprocess.check_output(['target/debug/warm-outside'],text=True).strip()=='edited feature outside input'
main_fresh()
print('CARGO-EDIT PASS: lib+app only rebuild, output=43; outside-root rebuild, new output; main stays Fresh',flush=True)
EDIT
python3 - <<'NESTED_CARGO'
from pathlib import Path
import os, subprocess
for directory, target, env in [
    ('fuzz', 'fuzz/target', {}),
    ('configured', 'configured/custom-cache', {}),
    ('fuzz', 'env-cache', {'CARGO_TARGET_DIR':'../env-cache'}),
]:
    crate='warm-configured' if directory=='configured' else 'warm-fuzz'
    r=subprocess.run(['cargo','build','--offline','-vv'],cwd=directory,env={**os.environ,**env},text=True,capture_output=True,check=True)
    print(r.stderr,flush=True)
    assert 'Compiling '+crate in r.stderr,(target,r.stderr)
    assert subprocess.check_output([target+'/debug/'+crate],text=True).strip() == 'edited feature outside input'
    # The source cache remains untouched and still returns its original include.
    assert subprocess.check_output(['../main/'+target+'/debug/'+crate],text=True).strip() == 'original outside input'
print('CARGO-NESTED PASS: independent workspace default target, configured custom-cache and CARGO_TARGET_DIR; outside-root edit returns feature output; main unchanged',flush=True)
NESTED_CARGO
# Return tracked source to the fixture commit before later dirty-state checks.
git restore lib/src/lib.rs README.md editable/editable_source/__init__.py manifest/fixture.txt generated/fixture.txt
mkdir -p /home/ubuntu/fault-bin
cat > /home/ubuntu/fault-bin/git <<'FAULT'
#!/bin/bash
for arg in "$@"; do
    if [[ $arg == update-index ]]; then echo 'injected update-index failure' >&2; exit 97; fi
done
exec /usr/bin/git "$@"
FAULT
chmod +x /home/ubuntu/fault-bin/git
if PATH=/home/ubuntu/fault-bin:$PATH veg-guest worktree new failed --from feature > /home/ubuntu/fault.log 2>&1; then exit 1; fi
cat /home/ubuntu/fault.log
grep 'injected update-index failure' /home/ubuntu/fault.log
[[ ! -e ../failed && ! -e ../.git/worktrees/failed && ! -e ../.register/failed ]]
if git show-ref --verify refs/heads/failed; then exit 1; fi
echo 'REGISTER-FAULT PASS: failure after gitdir rewrite leaves no branch, admin directory or snapshot'
# A simulated crash leftover is reported while list remains usable.
git worktree add --no-checkout -b interrupted ../.register/interrupted HEAD
veg-guest worktree list --json > /home/ubuntu/leftover.json 2> /home/ubuntu/leftover.err
grep 'incomplete registration:' /home/ubuntu/leftover.err
python3 -c 'import json; assert {w["name"] for w in json.load(open("/home/ubuntu/leftover.json"))["worktrees"]} == {"main","feature"}'
git worktree remove --force ../.register/interrupted
git branch -D interrupted
python3 - <<'REFUSAL'
from pathlib import Path
import subprocess
admin=Path(subprocess.check_output(['git','rev-parse','--absolute-git-dir'],text=True).strip())
markers=['MERGE_HEAD','rebase-apply','rebase-merge','CHERRY_PICK_HEAD','REVERT_HEAD','BISECT_LOG','info/sparse-checkout']
for marker in markers:
    path=admin/marker; path.parent.mkdir(parents=True,exist_ok=True); path.write_text('fixture')
    r=subprocess.run(['veg-guest','worktree','new','refused','--from','feature'],capture_output=True,text=True)
    path.unlink()
    assert r.returncode!=0 and not Path('../refused').exists() and ('operation in progress' in r.stderr or 'sparse checkout' in r.stderr),(marker,r)
blob=subprocess.check_output(['git','rev-parse','HEAD:lib/src/lib.rs'],text=True).strip()
subprocess.run(['git','update-index','--index-info'],input=f'0 {"0"*40}\tlib/src/lib.rs\n100644 {blob} 1\tlib/src/lib.rs\n100644 {blob} 2\tlib/src/lib.rs\n100644 {blob} 3\tlib/src/lib.rs\n',text=True,check=True)
r=subprocess.run(['veg-guest','worktree','new','refused','--from','feature'],capture_output=True,text=True)
assert r.returncode!=0 and 'unmerged' in r.stderr,r
subprocess.run(['git','reset','--hard','HEAD'],check=True)
assert not subprocess.check_output(['git','status','--porcelain'],text=True).strip()
print('SOURCE-REFUSAL PASS: seven operation/sparse markers and unmerged index',flush=True)
REFUSAL
python3 - <<'LIST_JSON'
import json, subprocess
r=json.loads(subprocess.check_output(['veg-guest','worktree','list','--json']))
assert r['schema_version']==1 and r['elapsed_seconds'] is None
assert {w['name'] for w in r['worktrees']}=={'main','feature'}
assert all(len(w['head'])==40 and w['branch']==w['name'] for w in r['worktrees'])
print('WORKTREE-LIST',json.dumps(r),flush=True)
LIST_JSON
# Existing branches, reserved names and nested subvolumes are refused.
if veg-guest worktree new feature; then exit 1; fi
git branch used HEAD
if veg-guest worktree new used; then exit 1; fi
if veg-guest worktree new ../escape; then exit 1; fi
if veg-guest worktree rm main --force; then exit 1; fi
btrfs subvolume create nested
if veg-guest worktree new nested-check --from feature; then exit 1; fi
btrfs subvolume delete nested
printf 'feature branch commit\n' > branch-proof
git add branch-proof
git commit -m feature-only
printf staged > staged
git add staged
printf unstaged >> staged
printf untracked > untracked
veg-guest worktree new dirty --from feature --json
[[ $(git -C ../dirty status --porcelain) == $'AM staged\n?? untracked' ]]
[[ $(git -C ../dirty rev-parse HEAD) == $(git rev-parse HEAD) ]]
[[ $(git -C ../main rev-parse HEAD) != $(git rev-parse HEAD) ]]
if veg-guest worktree rm dirty; then echo 'dirty removal unexpectedly succeeded'; exit 1; fi
veg-guest worktree rm dirty --force
# Clearing this fixture's dirty state is local to the disposable guest.
git reset --hard HEAD
rm untracked
cd ../main
veg-guest worktree rm feature
[[ $(git worktree list --porcelain | grep -c '^branch ') == 1 ]]
python3 - <<'RACY'
from pathlib import Path
import os, subprocess

def git(*args):
    return subprocess.check_output(['git', *args], text=True).strip()

git('config', 'core.trustctime', 'false')
git('config', 'core.checkStat', 'minimal')
tracked=Path('racy'); stamp=1_700_000_000_000_000_000
for name, split in [('racy-full', False), ('racy-split', True)]:
    tracked.write_text('before\n'); os.utime(tracked, ns=(stamp,stamp))
    git('add', 'racy')
    if split: git('update-index', '--split-index')
    admin=Path(git('rev-parse', '--absolute-git-dir'))
    for index in [admin/'index', *admin.glob('sharedindex.*')]: os.utime(index, ns=(stamp,stamp))
    tracked.write_text('after!\n'); os.utime(tracked, ns=(stamp,stamp))
    subprocess.run(['veg-guest','worktree','new',name],check=True)
    target=Path('..')/name/'racy'
    assert tracked.stat().st_ino == target.stat().st_ino
    status=git('-C','../'+name,'status','--porcelain')
    assert status == 'AM racy', status
    assert '+after!' in git('-C','../'+name,'diff')
    subprocess.run(['veg-guest','worktree','rm',name,'--force'],check=True)
    git('branch','-D',name)
git('reset','--','racy'); tracked.unlink()
print('GIT-RACY PASS: full/split copied index clock detects same-size same-second edits on btrfs with preserved inode',flush=True)
RACY
# Synthetic scale: 100,000 payload entries, 1,000 package directories and
# 512 MiB of non-sparse target artifacts, all inside the same 4 GiB volume.
python3 - <<'SCALE'
from pathlib import Path
import json,os,subprocess,time,shutil
base=Path('node_modules/.pnpm/scale'); base.mkdir()
for i in range(1000):
    package=base/str(i); package.mkdir()
    for j in range(100): (package/str(j)).write_bytes(b'fixture payload\n')
    shims=package/'node_modules/.bin'; shims.mkdir(parents=True)
    for j in range(3):
        (shims/str(j)).write_text('#!/bin/sh\nNODE_PATH=/workspace/fixture/main/node_modules\n')
fingerprints=Path('target/debug/.fingerprint')
for i in range(400):
    unit=fingerprints/f'scale-{i}'; unit.mkdir()
    (unit/'dep-lib-scale').write_bytes(b'\0/workspace/fixture/main/outside/src/../../README.md\0')
    (unit/'lib-scale.json').write_text('{"path":"/workspace/fixture/main/input"}')
artifacts=Path('target/debug/incremental/scale'); artifacts.mkdir(parents=True)
for i in range(512): (artifacts/str(i)).write_bytes(os.urandom(1024*1024))
subprocess.run(['sync'],check=True)
start=time.perf_counter()
r=json.loads(subprocess.check_output(['veg-guest','worktree','new','scaled','--json']))
elapsed=time.perf_counter()-start
print('WORKTREE-SCALE entries=100000 package_directories=1000 bin_shims=3000 cargo_units=400 target_payload_bytes=536870912 elapsed_seconds=%.6f helper_seconds=%.6f target_under_1s=%s' % (elapsed,r['elapsed_seconds'],elapsed<1),flush=True)
assert len(list(Path('../scaled/node_modules/.pnpm/scale').glob('*/node_modules/.bin/*')))==3000
assert all('/workspace/fixture/scaled/' in p.read_text() and '/workspace/fixture/main/' not in p.read_text() for p in Path('../scaled/node_modules/.pnpm/scale').glob('*/node_modules/.bin/*'))
assert not list(Path('../scaled/target/debug/.fingerprint').glob('scale-*'))
assert len(list(fingerprints.glob('scale-*')))==400
subprocess.run(['veg-guest','worktree','rm','scaled'],check=True)
subprocess.run(['git','branch','-D','scaled'],check=True)
shutil.rmtree(base); shutil.rmtree(artifacts)
for unit in fingerprints.glob('scale-*'): shutil.rmtree(unit)
SCALE
# ext4 comparisons rebuild dependencies and target/ from the same local inputs.
[[ $(findmnt -rn -T /home/ubuntu/ext4 -o FSTYPE) == ext4 ]]
git clone --no-hardlinks . /home/ubuntu/ext4/origin
cat > /home/ubuntu/bench.sh <<'BENCH'
#!/bin/bash
set -euo pipefail
case "$1" in
snapshot)
    cd /workspace/fixture/main
    veg-guest worktree new bench --json
    cd ../bench
    /home/ubuntu/build-fixture.sh
    ;;
clone)
    git clone --local /home/ubuntu/ext4/origin /home/ubuntu/ext4/clone
    cd /home/ubuntu/ext4/clone
    /home/ubuntu/install-deps.sh
    ;;
worktree)
    git -C /home/ubuntu/ext4/origin worktree add --detach /home/ubuntu/ext4/linked HEAD
    cd /home/ubuntu/ext4/linked
    /home/ubuntu/install-deps.sh
    ;;
cleanup)
    cd /workspace/fixture/main
    if [[ -d ../bench ]]; then veg-guest worktree rm bench; git branch -D bench; fi
    rm -rf /home/ubuntu/ext4/clone
    if [[ -d /home/ubuntu/ext4/linked ]]; then git -C /home/ubuntu/ext4/origin worktree remove --force /home/ubuntu/ext4/linked; fi
    ;;
esac
BENCH
chmod +x /home/ubuntu/bench.sh
printf 'BENCH-COMMANDS BEGIN\n'
cat /home/ubuntu/bench.sh /home/ubuntu/install-deps.sh /home/ubuntu/build-fixture.sh
printf 'BENCH-COMMANDS END\n'
hyperfine --warmup 1 --runs 5 --prepare '/home/ubuntu/bench.sh cleanup' --cleanup '/home/ubuntu/bench.sh cleanup' --export-json /home/ubuntu/hyperfine.json --show-output \
    '/home/ubuntu/bench.sh snapshot' '/home/ubuntu/bench.sh clone' '/home/ubuntu/bench.sh worktree'
cat /home/ubuntu/hyperfine.json
echo 'BENCH-CAVEATS: warm OS/package caches; small offline eight-crate fixture plus setuptools editable install (separate 100k-entry/3000-shim/400-fingerprint/512MiB scale point above); two guest vCPUs inside a four-vCPU dev VM; CPU contention and nested KVM; ext4 --local clone has hardlinked Git objects; every timed row builds all Rust workspaces/targets and test binaries, including units invalidated by snapshot; snapshot retains dependencies while ext4 reconstructs them with copy import (ext4 has no reflinks); no network timing.'
echo 'WORKTREE-GUEST PASS: clean snapshot <1s; manifest-dir test/dependent/build-script freshness; full/split same-second btrfs indexes; edited incremental cargo + nested/config/env outside-root freshness; pnpm bin/nested + python editable paths; registration fault; refusal checks; scale point; dirty staged/unstaged/untracked copy; list/prune/rm; no sudo'
