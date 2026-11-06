import { execFileSync } from "node:child_process";
import test from "node:test";

test("bench PID tree exclusions and exact snapshot record parser", () => {
  execFileSync("python3", ["xtask/itest/test-bench-probes.py"]);
});

test("credential exceptions require pinned bytes and preserve all rejection guards", () => {
  execFileSync("python3", ["xtask/itest/test-credential-scan.py"]);
});
