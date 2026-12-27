import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";

// A workspace keeps its original egress policy across template upgrades, so the
// host image must keep shipping every policy that was ever shipped.
test("the host image ships every workspace egress policy", () => {
  const containerfile = readFileSync("image/Containerfile", "utf8");
  const policies = readdirSync("deploy/smokescreen").filter((f) =>
    /^ubuntu-[\d.]+-\d+\.\d+\.\d+\.json$/.test(f),
  );
  // Every version ever shipped; append new ones, never remove any.
  const shipped = [
    "3.0.0",
    "3.1.0",
    "3.2.0",
    "3.3.0",
    "3.4.0",
    "3.5.0",
    "3.5.1",
    "3.6.0",
    "3.6.1",
    "3.6.2",
    "3.7.0",
  ].map((v) => `ubuntu-26.04-${v}.json`);
  for (const policy of shipped) assert.ok(policies.includes(policy), `${policy} must not be deleted`);
  for (const policy of policies)
    assert.match(
      containerfile,
      new RegExp(`^COPY deploy/smokescreen/${policy.replaceAll(".", "\\.")} /etc/vegetableos/egress/$`, "m"),
      `${policy} must stay in the image`,
    );
});
