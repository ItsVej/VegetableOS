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
