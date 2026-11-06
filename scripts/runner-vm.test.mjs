import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import test from "node:test";

test("runner lifecycle and locked image dry run", () => {
  execFileSync("python3", ["templates/runner/test_runner.py"], { stdio: "pipe" });
  execFileSync("python3", ["templates/runner/test_controller.py"], { stdio: "pipe" });
  execFileSync("python3", ["templates/runner/build.py", "--dry-run"], { stdio: "pipe" });
});

test("GARM preserves its socket mount and starts after the runner controller", () => {
  const unit = readFileSync("templates/runner/veg-garm-runner.service", "utf8");
  const container = readFileSync("deploy/garm/garm.container", "utf8");
  assert.match(unit, /^RuntimeDirectoryPreserve=yes$/m);
  assert.ok(Number(unit.match(/^TimeoutStopSec=(\d+)$/m)[1]) >= 660);
  assert.match(container, /^After=.*\bveg-garm-runner\.service$/m);
  assert.match(container, /^Wants=veg-garm-runner\.service$/m);
});
