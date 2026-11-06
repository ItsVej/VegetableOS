import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { satisfiable } from "./lib/licenses.mjs";

test("Pi wrapper and offline installer", () => {
  execFileSync("python3", ["templates/ubuntu-26.04/test-pi.py"], { stdio: "pipe" });
});

test("every Pi package has an integrity pin and an allowed licence", () => {
  const { artifacts } = JSON.parse(readFileSync("templates/ubuntu-26.04/downloads.json", "utf8"));
  const packages = artifacts.filter((a) => a.pi_path);
  assert.equal(packages.length, 144);
  for (const p of packages) {
    assert.match(p.integrity, /^sha512-[A-Za-z0-9+/]{86}==$/);
    assert.match(p.sha256, /^[a-f0-9]{64}$/);
    assert.ok(satisfiable(p.license), `${p.pi_path}: ${p.license}`);
    assert.ok(p.url.startsWith("https://registry.npmjs.org/"));
  }
  const pi = packages.find((p) => p.pi_path === "node_modules/@earendil-works/pi-coding-agent");
  assert.equal(pi.version, "0.84.1");
});
