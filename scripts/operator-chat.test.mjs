import { execFileSync } from "node:child_process";
import { test } from "node:test";

test("Operator chat channel refuses configuration and keeps ingress auth on the host", () => {
  execFileSync("python3", ["crates/veg-hub/operator-chat/test_channel.py"], { stdio: "pipe" });
});
