import { execFileSync } from "node:child_process";
import test from "node:test";

test("mise permits explicit installs and upgrades retained runtime defaults", () => {
  execFileSync("python3", ["templates/ubuntu-26.04/test_mise_environment.py"], { stdio: "pipe" });
  execFileSync(
    "python3",
    ["-m", "unittest", "discover", "-s", "templates/ubuntu-26.04", "-p", "test_cache.py"],
    { stdio: "pipe" },
  );
});
