import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";

test("image check rejects wildcard binding, auto-start and missing config", () => {
  const root = mkdtempSync(join(tmpdir(), "veg-cliproxy-check-"));
  const put = (path, content, mode = 0o644) => {
    const full = join(root, path);
    mkdirSync(dirname(full), { recursive: true });
    writeFileSync(full, content);
    chmodSync(full, mode);
  };
  const config = JSON.parse(execFileSync("cat", ["deploy/cliproxyapi/config.json"], { encoding: "utf8" }));
  try {
    for (const path of [
      "usr/libexec/cli-proxy-api",
      "usr/libexec/vegetableos-cliproxyapi-check",
      "usr/sbin/veg-model-login",
    ])
      put(path, "#!/bin/sh\n", 0o755);
    mkdirSync(join(root, "usr/share/containers/systemd"), { recursive: true });
    copyFileSync(
      "deploy/cliproxyapi/cliproxyapi.container",
      join(root, "usr/share/containers/systemd/cliproxyapi.container"),
    );
    put("usr/share/vegetableos/cliproxyapi/config.json", JSON.stringify(config));
    put("usr/share/vegetableos/cliproxyapi/base.oci.tar", "fixture archive");
    put(
      "usr/lib/systemd/system/vegetableos-model-route.service",
      readFileSync("image/rootfs/usr/lib/systemd/system/vegetableos-model-route.service", "utf8"),
    );
    put(
      "usr/lib/systemd/system/veg-broker.service",
      readFileSync("image/rootfs/usr/lib/systemd/system/veg-broker.service", "utf8"),
    );
    put(
      "usr/lib/tmpfiles.d/vegetableos.conf",
      readFileSync("image/rootfs/usr/lib/tmpfiles.d/vegetableos.conf", "utf8"),
    );
    put("bin/matchpathcon", "#!/bin/sh\necho system_u:object_r:container_ro_file_t:s0\n", 0o755);
    put(
      "bin/systemctl",
      '#!/bin/sh\nif [ "$1" = --version ]; then echo systemd 259; elif [ "$1" = is-enabled ]; then echo generated; fi\n',
      0o755,
    );
    const run = () =>
      spawnSync("sh", ["image/checks/cliproxyapi.sh"], {
        env: { ...process.env, VEG_IMAGE_ROOT: root, PATH: `${root}/bin:${process.env.PATH}` },
        encoding: "utf8",
      }).status;
    assert.equal(run(), 0);
    const systemctl = readFileSync(join(root, "bin/systemctl"), "utf8");
    put("bin/systemctl", systemctl.replace("systemd 259", "systemd 256"), 0o755);
    assert.notEqual(run(), 0);
    put("bin/systemctl", systemctl, 0o755);
    // The container must keep CLIProxyAPI error logs out of the token store.
    const containerPath = "usr/share/containers/systemd/cliproxyapi.container";
    const container = readFileSync(join(root, containerPath), "utf8");
    for (const unsafe of [
      container.replace("Environment=WRITABLE_PATH=/tmp\n", ""),
      container.replace("ReadOnly=true\n", ""),
      container.replace(" --read-only-tmpfs=false", ""),
    ]) {
      put(containerPath, unsafe);
      assert.notEqual(run(), 0, `container log confinement: ${unsafe.length}`);
    }
    put(containerPath, container);
    const routePath = "usr/lib/systemd/system/vegetableos-model-route.service";
    const routeUnit = readFileSync(join(root, routePath), "utf8");
    assert.ok(routeUnit.split("\n").includes("ConditionPathExists=!/var/lib/vegetableos/panic.json"));
    for (const directive of routeUnit.split("\n").filter((line) => line.includes("="))) {
      put(routePath, routeUnit.replace(directive, ""));
      assert.notEqual(run(), 0, `route missing ${directive}`);
    }
    put(routePath, routeUnit);
    const brokerPath = "usr/lib/systemd/system/veg-broker.service";
    const brokerUnit = readFileSync(join(root, brokerPath), "utf8");
    for (const unsafe of [
      brokerUnit.replace("PrivatePIDs=yes\n", ""),
      brokerUnit + "\nPrivatePIDs=no\n",
      brokerUnit + "\nPrivatePIDs=\n",
      brokerUnit.replace("/var/lib/vegetableos:ro", ""),
      brokerUnit.replace(" /var/lib/vegetableos/cliproxyapi/broker-key", ""),
      brokerUnit.replace(
        "/var/lib/vegetableos/cliproxyapi/broker-key",
        "-/var/lib/vegetableos/cliproxyapi/broker-key",
      ),
      brokerUnit + "\nBindReadOnlyPaths=/var/lib/vegetableos/cliproxyapi/auth\n",
      brokerUnit + "\nBindReadOnlyPaths=/var/lib/vegetableos\n",
      brokerUnit + "\nBindPaths=/var/lib/vegetableos/cliproxyapi\n",
      brokerUnit + "\nTemporaryFileSystem=\n",
      brokerUnit + "\nStateDirectory=vegetableos/cliproxyapi/auth\n",
      brokerUnit + "\n  BindReadOnlyPaths = /var/lib/vegetableos/cliproxyapi/config.json\n",
    ]) {
      put(brokerPath, unsafe);
      assert.notEqual(run(), 0, unsafe);
    }
    // Split directives have the same effective confinement.
    put(
      brokerPath,
      brokerUnit.replace(
        " /var/lib/vegetableos/cliproxyapi/broker-key",
        "\nBindReadOnlyPaths=/var/lib/vegetableos/cliproxyapi/broker-key",
      ),
    );
    assert.equal(run(), 0);
    put(brokerPath, brokerUnit);
    const tmpfilesPath = "usr/lib/tmpfiles.d/vegetableos.conf";
    const tmpfiles = readFileSync(join(root, tmpfilesPath), "utf8");
    put(
      tmpfilesPath,
      tmpfiles.replace(
        "d /var/lib/vegetableos/cliproxyapi/auth 0700",
        "d /var/lib/vegetableos/cliproxyapi/auth 0755",
      ),
    );
    assert.notEqual(run(), 0);
    put(tmpfilesPath, tmpfiles);
    config.server.host = "0.0.0.0";
    put("usr/share/vegetableos/cliproxyapi/config.json", JSON.stringify(config));
    assert.notEqual(run(), 0);
    config.server.host = "127.0.0.1";
    put("usr/share/vegetableos/cliproxyapi/config.json", JSON.stringify(config));
    put("bin/systemctl", "#!/bin/sh\necho enabled\n", 0o755);
    assert.notEqual(run(), 0);
    rmSync(join(root, "usr/share/vegetableos/cliproxyapi/config.json"));
    assert.notEqual(run(), 0);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("check and login fail closed against credential/config fixtures", () => {
  const fixture = mkdtempSync(join(tmpdir(), "veg-cliproxy-helpers-"));
  const root = join(fixture, "store");
  const template = join(fixture, "template.json");
  const bin = join(fixture, "bin");
  const put = (path, content, mode = 0o600) => {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, content);
    chmodSync(path, mode);
  };
  const rewrite = (path) =>
    readFileSync(path, "utf8")
      .replaceAll("/var/lib/vegetableos/cliproxyapi", root)
      .replaceAll("/usr/share/vegetableos/cliproxyapi/config.json", template)
      .replaceAll("/usr/libexec/vegetableos-cliproxyapi-check", join(bin, "check"))
      .replaceAll("/usr/libexec/vegetableos-model-accounts", join(bin, "accounts"))
      .replaceAll("/usr/libexec/cli-proxy-api", join(bin, "adapter"))
      .replaceAll("/run/vegetableos/model-login.lock", join(fixture, "login.lock"));
  const config = JSON.parse(readFileSync("deploy/cliproxyapi/config.json", "utf8"));
  const key = "a".repeat(64);
  try {
    mkdirSync(join(root, "auth"), { recursive: true, mode: 0o700 });
    chmodSync(root, 0o700);
    put(template, JSON.stringify(config));
    put(join(root, "broker-key"), key);
    put(join(bin, "id"), "#!/bin/sh\necho 0\n", 0o755);
    // Mock only ownership: retain actual fixture modes and symlink/file checks.
    put(
      join(bin, "stat"),
      '#!/bin/sh\nmode=$(/usr/bin/stat -c %a "$3")\nprintf "0:0:%s\\n" "$mode"\n',
      0o755,
    );
    // These credential fixtures exercise the stopped/first-time adapter path.
    put(join(bin, "systemctl"), '#!/bin/sh\n[ "$1" != is-active ]\n', 0o755);
    put(join(bin, "adapter"), "#!/bin/sh\nexit 0\n", 0o755);
    put(join(bin, "catalog.json"), "{}");
    put(
      join(bin, "accounts"),
      readFileSync("deploy/cliproxyapi/accounts.py", "utf8")
        .replaceAll("/var/lib/vegetableos/cliproxyapi", root)
        .replaceAll("/usr/share/vegetableos/cliproxyapi/opencode-models.json", join(bin, "catalog.json")),
      0o755,
    );
    put(join(bin, "check"), rewrite("deploy/cliproxyapi/check.sh"), 0o755);
    put(join(bin, "login"), rewrite("deploy/cliproxyapi/login.sh"), 0o755);
    const run = (helper, ...args) =>
      spawnSync("sh", [join(bin, helper), ...args], {
        env: { ...process.env, PATH: `${bin}:${process.env.PATH}` },
        encoding: "utf8",
      });
    const valid = () => {
      config.access["api-keys"] = [key];
      // Match jq's canonical formatting used by the checker.
      put(join(root, "config.json"), execFileSync("jq", ["."], { input: JSON.stringify(config) }));
      put(join(root, "auth/codex.json"), JSON.stringify({ type: "codex", access_token: "fixture" }));
    };
    valid();
    assert.equal(run("check").status, 0);
    // Upstream device login leaves an empty lock beside the token it wrote.
    put(join(root, "auth/codex.json.lock"), "");
    assert.equal(run("check").status, 0, "empty lock beside its token");
    // The browser path runs finish with the upstream lock still present.
    assert.equal(run("login", "finish").status, 0, "finish accepts the upstream lock");
    rmSync(join(root, "auth/codex.json.lock"));
    assert.equal(run("login").status, 0);
    assert.ok(existsSync(join(root, "ready")));
    assert.equal(run("login", "prepare").status, 0);
    assert.ok(!existsSync(join(root, "ready")));
    assert.equal(run("login", "finish").status, 0);
    assert.ok(existsSync(join(root, "ready")));
    // Template drift after an OS update is repaired from the image, not treated as failure.
    put(join(root, "config.json"), "{}");
    const servedInode = statSync(join(root, "config.json")).ino;
    assert.equal(run("check").status, 0, "drift is regenerated");
    assert.equal(
      statSync(join(root, "config.json")).ino,
      servedInode,
      "config watcher and container bind keep the same inode",
    );
    config.access["api-keys"] = [key];
    assert.deepEqual(JSON.parse(readFileSync(join(root, "config.json"), "utf8")), {
      ...config,
      "api-keys": { ...config["api-keys"], "openai-compatibility": [] },
    });
    assert.equal(statSync(join(root, "config.json")).mode & 0o777, 0o600, "regenerated config is 0600");
    assert.deepEqual(
      readdirSync(root).filter((name) => name.startsWith("expected")),
      [],
      "drift leaves no temporary file",
    );
    // The repair never replaces a config that fails the earlier type and mode checks.
    put(join(root, "config.json"), "{}", 0o644);
    assert.notEqual(run("check").status, 0, "wrong-mode config still fails closed");
    assert.equal(readFileSync(join(root, "config.json"), "utf8"), "{}");
    rmSync(join(root, "config.json"));
    symlinkSync(template, join(root, "config.json"));
    assert.notEqual(run("check").status, 0, "symlinked config still fails closed");
    rmSync(join(root, "config.json"));
    for (const failure of [
      "provider",
      "mode",
      "empty",
      "hidden",
      "hidden-link",
      "hidden-dir",
      "double-dot",
      "lock-content",
      "lock-orphan",
      "lock-link",
    ]) {
      rmSync(join(root, "auth"), { recursive: true, force: true });
      mkdirSync(join(root, "auth"), { mode: 0o700 });
      valid();
      if (failure === "hidden") put(join(root, "auth/.other.json"), '{"type":"other"}');
      if (failure === "double-dot") put(join(root, "auth/..other.json"), '{"type":"other"}');
      if (failure === "hidden-link") symlinkSync("missing", join(root, "auth/.link"));
      if (failure === "hidden-dir") mkdirSync(join(root, "auth/.dir"));
      if (failure === "provider")
        put(join(root, "auth/codex.json"), '{"type":"other","access_token":"fixture"}');
      if (failure === "mode") chmodSync(join(root, "auth/codex.json"), 0o644);
      if (failure === "empty") rmSync(join(root, "auth/codex.json"));
      if (failure === "lock-content") put(join(root, "auth/codex.json.lock"), "not empty");
      if (failure === "lock-orphan") put(join(root, "auth/other.json.lock"), "");
      if (failure === "lock-link") symlinkSync("codex.json", join(root, "auth/codex.json.lock"));
      assert.notEqual(run("check").status, 0, failure);
      assert.ok(!existsSync(join(root, "expected.json")), failure);
      const result = run("login");
      // Login deliberately repairs modes and regenerates config before checking.
      assert.equal(result.status === 0, failure === "mode", failure);
      assert.equal(existsSync(join(root, "ready")), result.status === 0, failure);
    }
  } finally {
    rmSync(fixture, { recursive: true, force: true });
  }
});
