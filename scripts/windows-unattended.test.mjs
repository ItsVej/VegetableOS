import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

test("Windows setup applies networking before first sign-in and clears autologon afterwards", () => {
  const answer = readFileSync("templates/windows-11/desktop-unattend.xml", "utf8");
  const reference = readFileSync("templates/windows-11/reference-unattend.xml", "utf8");
  assert.match(reference, /pass="specialize"[\s\S]*configure-network\.ps1/);
  const command = reference.match(/<Path>([^<]+)<\/Path>/)?.[1];
  assert.ok(command && command.replaceAll("&amp;", "&").length <= 259);
  assert.doesNotMatch(reference, /Password|AutoLogon/);
  assert.match(answer, /pass="oobeSystem"/);
  assert.match(answer, /<HideEULAPage>VEGETABLEOS_LICENSE_REVIEWED<\/HideEULAPage>/);
  assert.match(answer, /<Name>veg<\/Name>/);
  assert.match(answer, /<Username>veg<\/Username>/);
  assert.equal(answer.match(/VEGETABLEOS_GENERATED_PASSWORD/g)?.length, 2);
  assert.match(answer, /<LogonCount>1<\/LogonCount>/);
  assert.match(answer, /<FirstLogonCommands>[\s\S]*finish-setup\.ps1/);
  const finish = readFileSync("templates/windows-11/finish-setup.ps1", "utf8");
  assert.match(finish, /AutoLogonCount[\s\S]*DefaultPassword[\s\S]*VEGETABLEOS_SETUP_COMPLETE/);
  // Canopy starts T3 over SSH, so first sign-in adds no desktop launcher.
  assert.doesNotMatch(finish, /CreateShortcut|start-t3/);
  const connect = readFileSync("templates/windows-11/connect-t3.ps1", "utf8");
  assert.match(connect, /^param\(\[Parameter\(Mandatory\)\]\[ValidateSet\('login', 'up'\)\]/m);
  assert.equal(connect.match(/VEGETABLEOS_TOOLS/g)?.length, 1);
  assert.match(connect, /Get-FileHash[\s\S]*-ine \$tool\.sha256/);
  assert.match(connect, /connect login --headless/);
  // PowerShell names ignore case: reassigning $stage would break the validated $Stage.
  assert.equal(connect.match(/\$stage\b/gi)?.length, 2);
  assert.doesNotMatch(connect, /\$stage\s*=/i);
  assert.match(
    connect,
    /\$env:USERDOMAIN, \$env:USERNAME = \[Security\.Principal\.WindowsIdentity\]::GetCurrent\(\)\.Name -split '\\\\', 2[\s\S]*& \$t3 up --connect --no-lan --yes \| Out-Null/,
  );
  assert.ok(connect.includes('$task = "t3code-$env:USERDOMAIN-$env:USERNAME"'));
  assert.ok(connect.includes("Join-Path $env:LOCALAPPDATA 't3code\\t3code-task.xml'"));
  assert.doesNotMatch(connect, /--lan\b(?!-)|--host|0\.0\.0\.0/);
  assert.ok(
    [...connect].every((c) => c.charCodeAt(0) < 128),
    "connect-t3.ps1 must stay ASCII",
  );
  assert.doesNotMatch(readFileSync("templates/windows-11/tools.json", "utf8"), /'@/);
  assert.doesNotMatch(answer, /AcceptEula|SkipMachineOOBE|SkipUserOOBE|ProductKey/);
});

test("Windows T3 service keeps running at boot without a desktop sign-in", () => {
  const connect = readFileSync("templates/windows-11/connect-t3.ps1", "utf8");
  // T3 keeps owning its task: VegetableOS edits T3's unit file and lets T3 register it.
  assert.ok(connect.includes("$text = $original.Replace($desktop, $unattended)"));
  assert.ok(connect.includes("$desktop = '<LogonType>InteractiveToken</LogonType>'"));
  assert.ok(connect.includes("$unattended = '<LogonType>S4U</LogonType>'"));
  assert.match(connect, /<BootTrigger>`n\s+<Delay>PT30S<\/Delay>`n\s+<\/BootTrigger>/);
  assert.ok(connect.includes("$principal.RunLevel -in $null, 'LeastPrivilege'"));
  assert.ok(connect.includes("[IO.File]::WriteAllText($temporary, $text, [Text.Encoding]::Unicode)"));
  assert.ok(connect.includes("[IO.File]::Replace($temporary, $unit, [NullString]::Value)"));
  assert.match(connect, /Restore-ServiceTask \$original/);
  assert.match(
    connect,
    /& \$t3 service restart 2>\$null \| Out-Null\s+if \(\$LASTEXITCODE -ne 0 -or -not \(Get-UnattendedTask\)\)/,
  );
  // No second server task, stored password or autologon.
  assert.doesNotMatch(
    connect,
    /Register-ScheduledTask|schtasks(\.exe)? \/Create|-Password|\/RP\b|AutoLogon|DefaultPassword/,
  );
  // A healthy repeat sign-in does not restart T3; success needs relay reachability.
  assert.match(
    connect,
    /\$previous = Get-UnattendedTask\s+if \(\$previous -and \(Test-Pinned \$previous\) -and \(Get-Connect\) -eq 'reachable'\) \{\s+\$saved = Get-Content -LiteralPath \$unit -Raw -ErrorAction SilentlyContinue\s+if \(-not \(Test-UnattendedTask \$saved\)\) \{\s+try \{ Write-ServiceTask \$previous \}/,
  );
  assert.match(connect, /connect status --json/);
  assert.match(connect, /\$status\.reachability\.status -eq 'reachable'/);
  assert.doesNotMatch(connect, /(?:Disable|Unregister)-ScheduledTask/);
});

test("Windows context sync starts without an interactive terminal window", () => {
  const enable = readFileSync("templates/windows-11/enable-context.ps1", "utf8");
  assert.match(enable, /conhost\.exe/);
  assert.match(enable, /--headless.*-NonInteractive/);
  assert.match(enable, /New-ScheduledTaskAction -Execute \$consoleHost/);
  assert.match(enable, /Register-ScheduledTask -TaskName 'VegetableOS workspace toolkit'[\s\S]*\n& \$script/);
});

test("Windows browser shell key stays restricted to veg and keeps owner SSH unchanged", () => {
  const access = readFileSync("templates/windows-11/configure-access.ps1", "utf8");
  const enable = readFileSync("templates/windows-11/enable-ssh.ps1", "utf8");
  const finish = readFileSync("templates/windows-11/finish-setup.ps1", "utf8");
  const check = readFileSync("templates/windows-11/check-access.ps1", "utf8");
  const bare = "'^ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI[A-Za-z0-9+/]{43}$'";
  assert.match(
    access,
    /\[Parameter\(Mandatory\)\]\[string\]\$OwnerPublicKeys,\s+#[^\n]*\n\s+\[string\]\$BrowserPublicKey,\s+#[^\n]*\n\s+\[string\]\$HostKeyDirectory\n\)/,
  );
  assert.ok(access.includes(`$lines.Count -ne 1 -or $lines[0] -cnotmatch ${bare}`));
  assert.match(access, /\$browserUser = 'veg'/);
  assert.match(access, /"restrict,pty \$browserKey"/);
  assert.match(access, /The browser shell key must differ from the owner keys/);
  // The owner policy, including its RDP tunnel, is unchanged when no browser key is supplied.
  assert.match(access, /AllowTcpForwarding local\nPermitOpen 127\.0\.0\.1:3389\n/);
  assert.match(access, /\$allowUsers = @\(if \(\$keys\.Count\) \{ \$OwnerUser \}\)/);
  assert.match(access, /\$browserPolicy = ''/);
  assert.match(access, /Match User \$browserUser`n {4}AuthorizedKeysFile/);
  assert.match(access, /if \(\$keys\.Count -and \$OwnerUser -eq \$browserUser\)/);
  assert.match(
    access,
    /elseif \(\$null -ne \$oldBrowser\) \{ Remove-Item -LiteralPath \$browserFile -Force \}/,
  );
  assert.match(
    access,
    /if \(\$null -ne \$oldBrowser\) \{ \[IO\.File\]::WriteAllBytes\(\$browserFile, \$oldBrowser\) \}/,
  );
  assert.match(
    enable,
    /browser-key\.txt[\s\S]*BrowserPublicKey = \$browser[\s\S]*elseif[\s\S]*Configure an Ed25519 owner public key/,
  );
  assert.match(
    finish,
    /owner-keys\.txt'\) -Raw\) -or\s+\(Test-Path -LiteralPath \(Join-Path \$drive 'browser-key\.txt'\)/,
  );
  assert.match(check, /vegetableos_browser_keys[\s\S]*\^restrict,pty ssh-ed25519/);
  const context = readFileSync("crates/veg-node/src/windows_context.rs", "utf8");
  assert.match(
    context,
    /if !browser_key\.is_empty\(\) \{\s*windows_setup::private_file\(&disc\.join\("browser-key\.txt"\), browser_key\.as_bytes\(\)\)/,
  );
  assert.doesNotMatch(context, /\("[^"]*", [^)]*private/);
});

test("Windows SSH uses the host key the node pinned and hands it over before the setup disc goes", () => {
  const setup = readFileSync("crates/veg-node/src/windows_setup.rs", "utf8");
  const finish = readFileSync("templates/windows-11/finish-setup.ps1", "utf8");
  const enable = readFileSync("templates/windows-11/enable-ssh.ps1", "utf8");
  const access = readFileSync("templates/windows-11/configure-access.ps1", "utf8");
  // The node pins the public half before the disc carrying the pair exists.
  assert.match(setup, /pin_host_key\(instance, &public\)\?;\s*private_file\(&disc\.join\(HOST_KEY\)/);
  assert.match(
    finish,
    /HostKeyDirectory = \$PSScriptRoot[\s\S]*-Background @hostKeys[\s\S]*VEGETABLEOS_SETUP_COMPLETE/,
  );
  assert.match(
    enable,
    /\$HostKeyDirectory[\s\S]*\[IO\.File\]::Create\(\$pending, 4096, \[IO\.FileOptions\]::None, \$fileAcl\)/,
  );
  assert.match(
    enable,
    /Set-Content -LiteralPath \$stamp[\s\S]*Remove-Item -LiteralPath \$hostKey, "\$hostKey\.pub"/,
  );
  assert.match(
    access,
    /'O:BAG:BAD:P\(A;;FA;;;SY\)\(A;;FA;;;BA\)'[\s\S]*\[IO\.File\]::Create\(\$target, 4096, \[IO\.FileOptions\]::None, \$hostAcl\)[\s\S]*ssh-keygen\.exe'\) -A/,
  );
  assert.ok(
    access.includes("$hostPublic[0] -cnotmatch '^ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI[A-Za-z0-9+/]{43}$'"),
  );
  // VEGINSTR stays attached for the workspace's life and never carries a private key.
  const context = readFileSync("crates/veg-node/src/windows_context.rs", "utf8");
  assert.doesNotMatch(context, /ssh_host_ed25519_key"/);
});
test("Windows provisioning installs the native development toolkit and mise", () => {
  const tools = JSON.parse(readFileSync("templates/windows-11/tools.json", "utf8"));
  for (const command of [
    "mise",
    "git",
    "gh",
    "codex",
    "opencode",
    "pi",
    "t3",
    "rg",
    "fd",
    "ast-grep",
    "jq",
    "yq",
    "uv",
    "ruff",
    "node",
    "pnpm",
    "bun",
    "dotnet",
    "kubectl",
    "helm",
    "tofu",
    "terraform",
  ]) {
    const entries = tools.filter(({ name }) => name === command);
    assert.equal(entries.length, 1, command);
    assert.match(entries[0].sha256, /^[a-f0-9]{64}$/, command);
    assert.match(entries[0].url, /^https:\/\//, command);
  }
  const codex = tools.find(({ name }) => name === "codex");
  assert.equal(codex.version, "0.180.0");
  assert.ok(codex.url.includes(`/rust-v${codex.version}/`));
  assert.deepEqual(codex.companions, ["codex-code-mode-host.exe"]);
  assert.deepEqual(tools.find(({ name }) => name === "mise").companions, ["mise-shim.exe"]);
  assert.deepEqual(tools.find(({ name }) => name === "uv").companions, ["uvx.exe"]);
  assert.deepEqual(tools.find(({ name }) => name === "node").companions, ["npm.cmd", "npx.cmd"]);

  const context = readFileSync("crates/veg-node/src/windows_context.rs", "utf8");
  for (const file of ["install-tools.ps1", "tools.json", "check-tools.ps1", "prepare-toolkit.ps1"]) {
    assert.ok(context.includes(`include_str!("../../../templates/windows-11/${file}")`), file);
  }
  for (const name of ["claude", "grok", "agy", "muse"]) {
    assert.match(tools.find((tool) => tool.name === name)?.installer ?? "", /^https:\/\//, name);
  }
  for (const name of ["docker-buildx", "docker-compose"]) {
    assert.equal(tools.find((tool) => tool.name === name)?.dockerPlugin, true, name);
  }
  const sync = readFileSync("templates/windows-11/sync-toolkit.ps1", "utf8");
  assert.match(sync, /& \(Join-Path \$drive 'install-tools.ps1'\) -CurrentUser/);
  assert.match(readFileSync("image/checks/boot.sh", "utf8"), /mise --version/);
});

test("Windows vendor provisioning retries a broken Muse shim and publishes Grok PATH first", () => {
  const installer = readFileSync("templates/windows-11/install-tools.ps1", "utf8");
  assert.match(
    installer,
    /function Test-VendorTool[\s\S]*& \$Executable --version[\s\S]*\$global:LASTEXITCODE -eq 0/,
  );
  assert.match(installer, /if \(\$existing -and \(Test-VendorTool \$tool \$existing\.Source\)\)/);
  assert.match(installer, /if \(-not \(Test-VendorTool \$tool \$executable\)\)/);
  assert.match(
    installer,
    /\$tool\.name -eq 'grok'[\s\S]*Set-ToolkitPath \$root \$scope @\(\$directory\) @\(\)[\s\S]*& \$powershell/,
  );
  assert.match(installer, /\$tool\.name -eq 'agy'.*'--skip-path'.*\n.*-File \$script @vendorArguments/);
});

test("Windows toolkit checks the application selected when multiple PATH entries match", () => {
  for (const script of ["check-tools.ps1", "install-tools.ps1"]) {
    const source = readFileSync(`templates/windows-11/${script}`, "utf8");
    for (const lookup of source.matchAll(/Get-Command[^\n]*-CommandType Application[^\n]*/g)) {
      assert.match(lookup[0], /-TotalCount 1/);
    }
  }
});

test("Windows toolkit passes version flags as whole PowerShell arguments", () => {
  const checker = readFileSync("templates/windows-11/check-tools.ps1", "utf8");
  assert.match(checker, /\$arguments = @\(if \(\$tool\.versionArgs\).*'--version' \}\)/);
  assert.match(
    checker,
    /function Assert-ToolStarts[\s\S]*\$ErrorActionPreference = 'Continue'[\s\S]*& \$Executable @Arguments[\s\S]*\$global:LASTEXITCODE -ne 0/,
  );
});

test("Windows T3 gets the toolkit directories before the service starts", () => {
  const connect = readFileSync("templates/windows-11/connect-t3.ps1", "utf8");
  assert.match(
    connect,
    /Set-ToolkitPath \$root 'User' @\(Get-ToolkitDirectories \$root \$tools\)[\s\S]*& \$t3 up --connect --no-lan --yes/,
  );
});

test("Windows managed first sign-in opts in to machine toolkit preparation", () => {
  const finish = readFileSync("templates/windows-11/finish-setup.ps1", "utf8");
  const enable = readFileSync("templates/windows-11/enable-context.ps1", "utf8");
  const prepare = readFileSync("templates/windows-11/prepare-toolkit.ps1", "utf8");
  assert.match(finish, /'enable-context.ps1'\) -PrepareToolkit/);
  assert.match(
    enable,
    /if \(\$PrepareToolkit\) \{\s+try \{\s+& \(Join-Path \$PSScriptRoot 'prepare-toolkit\.ps1'\)/,
  );
  assert.match(prepare, /\$identity\.Name -ine "\$env:COMPUTERNAME\\veg"[\s\S]*IsInRole/);
  assert.match(
    prepare,
    /DoNotExpandEnvironmentNames[\s\S]*Set-ToolkitPath \$root 'User' \$legacy @\(\) -Append[\s\S]*SetValue\('Path', \(\$kept -join ';'\), \$registry.GetValueKind\('Path'\)\)[\s\S]*::SendMessageTimeout/,
  );
  assert.match(prepare, /Get-FileHash[\s\S]*SHA-256 mismatch[\s\S]*Start-Process[\s\S]*'\/norestart'/);
});
