import { readFileSync, readdirSync, existsSync } from "node:fs";
import assert from "node:assert/strict";
import { test } from "node:test";

const read = (p) => readFileSync(new URL(`../${p}`, import.meta.url), "utf8");
const environment = "Environment=INCUS_CONF=/usr/share/vegetableos/incus-client";

function needsConfig(unit, script) {
  // Any of these leaves /root/.config unwritable for the Incus client.
  if (
    !/^\s*(ProtectHome\s*=\s*(yes|true|on|1|y|t|read-only|tmpfs)|ProtectSystem\s*=\s*strict)\s*$/im.test(unit)
  )
    return false;
  return [...unit.matchAll(/^ExecStart(?:Pre|Post)?=(.+)$/gm)].some(([, command]) => {
    if (/^[-+!:@]*\/usr\/bin\/veg-node(?:\s|$)/.test(command)) return false;
    return (
      command.includes("/usr/bin/incus") ||
      [...command.matchAll(/\/usr\/libexec\/[\w.-]+/g)].some(([path]) =>
        script(path).includes("/usr/bin/incus"),
      )
    );
  });
}

test("ProtectHome Incus callers use the shipped read-only client config", () => {
  for (const dir of ["image/rootfs/usr/lib/systemd/system", "deploy"]) {
    for (const file of readdirSync(new URL(`../${dir}`, import.meta.url), { recursive: true })) {
      if (!/\.(service|socket|timer)$/.test(file)) continue;
      const path = `${dir}/${file}`;
      // Ignore symlinks to external units (e.g. /dev/null).
      if (!existsSync(new URL(`../${path}`, import.meta.url))) continue;
      const unit = read(path);
      if (
        needsConfig(unit, (p) => {
          const shipped = `image/rootfs${p}`;
          if (existsSync(new URL(`../${shipped}`, import.meta.url))) return read(shipped);
          const copy = read("image/Containerfile")
            .split("\n")
            .find((l) => l.startsWith("COPY ") && l.endsWith(` ${p}`));
          // Compiled binaries have no script source to scan.
          return copy && !copy.includes("--from=") ? read(copy.split(/\s+/)[1]) : "";
        })
      )
        assert(unit.split("\n").includes(environment), path);
    }
  }
  assert(
    read("image/rootfs/usr/share/vegetableos/incus-client/config.yml").includes("default-remote: local"),
  );
});

test("sandbox audit catches direct and script callers, exempting veg-node", () => {
  const unit = "ProtectHome=yes\nExecStart=/usr/bin/python3 /usr/libexec/channel\n";
  assert(needsConfig(unit, () => 'run("/usr/bin/incus")'));
  assert(needsConfig("ProtectHome=yes\nExecStart=/usr/bin/incus list\n", () => ""));
  assert(!needsConfig("ProtectHome=yes\nExecStart=/usr/bin/veg-node operator-check\n", () => ""));
  for (const setting of [
    "ProtectHome=true",
    "ProtectHome = on",
    "ProtectHome=1",
    "ProtectHome=Yes",
    "ProtectHome=read-only",
    "ProtectHome=tmpfs",
    "ProtectSystem=strict",
  ])
    assert(
      needsConfig(`${setting}\nExecStart=/usr/bin/incus list\n`, () => ""),
      setting,
    );
  for (const setting of ["ProtectHome=no", "ProtectSystem=full", ""])
    assert(!needsConfig(`${setting}\nExecStart=/usr/bin/incus list\n`, () => ""), setting);
});
