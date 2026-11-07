import { execFileSync } from "node:child_process";
import test from "node:test";

test("Antigravity verifies both runtime members and forwards native gateway auth", () => {
  execFileSync("python3", ["deploy/workspace-clis/test-antigravity.py"], { stdio: "pipe" });
});
