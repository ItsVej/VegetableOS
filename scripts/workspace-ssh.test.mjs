import { execFileSync } from "node:child_process";
import { test } from "node:test";

test("shared workspace SSH installation preserves personal keys and refuses symlinks", () => {
  execFileSync(
    "python3",
    ["-B", "-m", "unittest", "discover", "-s", "templates/ubuntu-26.04", "-p", "test_workspace_ssh.py"],
    { stdio: "pipe" },
  );
});
