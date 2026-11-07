import { execFileSync } from "node:child_process";
import test from "node:test";

test("Muse uses private capability-only profiles and verifies raw guest delivery", () => {
  execFileSync("python3", ["deploy/workspace-clis/test-muse.py"], { stdio: "pipe" });
});
