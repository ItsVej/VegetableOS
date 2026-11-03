import { execFileSync } from "node:child_process";
import { test } from "node:test";

test("operator recipe pins, guest configuration and host-only credentials", () => {
  execFileSync("python3", ["recipes/opencode-operator/test_operator.py"], {
    stdio: "pipe",
  });
});

test("Assistant acceptance probes the real fleet and existing Codex route before ingress", () => {
  execFileSync("python3", ["crates/veg-node/test_assistant_check.py"], { stdio: "pipe" });
});
