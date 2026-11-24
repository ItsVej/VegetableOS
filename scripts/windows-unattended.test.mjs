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
  assert.match(finish, /Copy-Item[\s\S]*CreateShortcut[\s\S]*VEGETABLEOS_SETUP_COMPLETE/);
  const launcher = readFileSync("templates/windows-11/start-t3.ps1", "utf8");
  assert.match(launcher, /install-tools\.ps1.*-CurrentUser.*-T3Only/);
  assert.match(launcher, /up --connect --no-lan --yes --headless/);
  assert.doesNotMatch(answer, /AcceptEula|SkipMachineOOBE|SkipUserOOBE|ProductKey/);
});

test("Windows context sync starts without an interactive terminal window", () => {
  const enable = readFileSync("templates/windows-11/enable-context.ps1", "utf8");
  assert.match(enable, /conhost\.exe/);
  assert.match(enable, /--headless.*-NonInteractive/);
  assert.match(enable, /New-ScheduledTaskAction -Execute \$consoleHost/);
});

test("Windows browser shell key stays restricted to veg and keeps owner SSH unchanged", () => {
  const access = readFileSync("templates/windows-11/configure-access.ps1", "utf8");
  const enable = readFileSync("templates/windows-11/enable-ssh.ps1", "utf8");
  const finish = readFileSync("templates/windows-11/finish-setup.ps1", "utf8");
  const check = readFileSync("templates/windows-11/check-access.ps1", "utf8");
  const bare = "'^ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI[A-Za-z0-9+/]{43}$'";
  assert.match(
    access,
    /\[Parameter\(Mandatory\)\]\[string\]\$OwnerPublicKeys,\s+#[^\n]*\n\s+\[string\]\$BrowserPublicKey\n\)/,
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
