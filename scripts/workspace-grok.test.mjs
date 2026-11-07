import { execFileSync } from "node:child_process";
import test from "node:test";

test("Grok runtime verifies bounded guest extraction and capability-only profile", () => {
  execFileSync("python3", ["deploy/workspace-clis/test-runtime.py"], { stdio: "pipe" });
});
