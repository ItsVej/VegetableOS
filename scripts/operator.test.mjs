import { execFileSync } from "node:child_process";
import { test } from "node:test";

test("operator recipe pins, guest configuration and host-only credentials", () => {
  execFileSync("python3", ["recipes/opencode-operator/test_operator.py"], {
    stdio: "pipe",
  });
});
