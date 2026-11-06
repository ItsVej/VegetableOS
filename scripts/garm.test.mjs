import { execFileSync } from "node:child_process";
import { test } from "node:test";

test("GARM provider admission protocol", () => {
  execFileSync("python3", ["deploy/garm/test_provider.py"], { stdio: "pipe" });
});
