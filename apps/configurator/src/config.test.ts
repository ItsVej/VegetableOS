// @vitest-environment node
import { readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { buildConfig } from "./config";

it("form-generated TOML stays identical to the fixture parsed by Rust", async () => {
  const data = new FormData();
  data.set("hostname", "veg-form");
  data.set(
    "ssh_keys",
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA FAKE-public-test-key",
  );
  data.set("erase", "ERASE");
  data.set("wipe", "on");
  const text = await buildConfig(data, { fleet: false, role: "hub", target: "largest", wifi: false });
  const path = new URL("../../../crates/veg-common/tests/fixtures/form-generated.toml", import.meta.url);
  expect(text).toBe(readFileSync(path, "utf8"));
});

it("stores the selected owner username and rejects root", async () => {
  const data = new FormData();
  data.set("hostname", "veg-test");
  data.set("ssh_keys", "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
  data.set("username", "devuser");
  const options = { fleet: false, role: "hub", target: "blank", wifi: false };
  expect(await buildConfig(data, options)).toContain('username = "devuser"');
  data.set("username", "root");
  await expect(buildConfig(data, options)).rejects.toThrow();
});
