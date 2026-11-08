import { execFileSync } from "node:child_process";
import { test } from "node:test";
test("account routing defaults, saved overrides and native configuration stay aligned", () => {
  execFileSync("python3", ["-B", "deploy/cliproxyapi/test-routing.py"], { stdio: "pipe" });
});
