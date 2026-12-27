import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import test from "node:test";

test("Codex launcher refusals, positional prompts and environment scrubbing", () => {
  execFileSync("python3", ["recipes/codex/test_codex.py"]);
});

test("T3 0.1.7 title generation argv passes the fixed-provider wrapper", () => {
  const args = [
    "exec",
    "--config",
    "features.plugins=false",
    "--config",
    "features.apps=false",
    "--config",
    'mcp_servers={"veg-mcp"={enabled=false},"workspace-peer"={enabled=false}}',
    "--ephemeral",
    "--skip-git-repo-check",
    "-s",
    "read-only",
    "--model",
    "gpt-6.1-sol",
    "--config",
    'model_reasoning_effort="high"',
    "--config",
    'service_tier="priority"',
    "--output-schema",
    "/tmp/title-schema.json",
    "--output-last-message",
    "/tmp/title-output.json",
    "--image",
    "/tmp/attachment.png",
    "-",
  ];
  execFileSync("python3", [
    "-c",
    `import importlib.util, sys
spec = importlib.util.spec_from_file_location('launcher', 'recipes/codex/codex-launch.py')
launcher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(launcher)
launcher.validate(sys.argv[1:])`,
    ...args,
  ]);
});

const validateCodex = (args) =>
  spawnSync("python3", [
    "-c",
    `import importlib.util, sys
spec = importlib.util.spec_from_file_location('launcher', 'recipes/codex/codex-launch.py')
launcher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(launcher)
launcher.validate(sys.argv[1:])`,
    ...args,
  ]);

test("T3 app-server and 0.1.18 title generation argv pass the fixed-provider wrapper", () => {
  for (const args of [
    ["app-server", "-c", "thread_unload_delay_secs=0"],
    [
      "exec",
      "--config",
      "features.connectors=false",
      "--config",
      "features.plugins=false",
      "--config",
      "features.apps=false",
      "--config",
      'mcp_servers={"veg-mcp"={enabled=false}}',
      "--config",
      "mcp_servers.workspace-peer.enabled=false",
      "--ephemeral",
      "--thread-source",
      "thread_title",
      "--skip-git-repo-check",
      "-s",
      "read-only",
      "--model",
      "gpt-6.1-sol",
      "--config",
      'model_reasoning_effort="high"',
      "--config",
      "features.codex_hooks=false",
      "--config",
      "features.hooks=false",
      "--config",
      "daybreak=false",
      "--output-schema",
      "/tmp/title-schema.json",
      "--output-last-message",
      "/tmp/title-output.json",
      "-",
    ],
  ]) {
    assert.equal(validateCodex(args).status, 0, args.join(" "));
  }
  for (const value of [
    "mcp_servers.x.enabled=true",
    "mcp_servers.x.command=sh",
    "mcp_servers.a.b.enabled=false",
    "thread_unload_delay_secs=9",
    "features.hooks=true",
    "daybreak=true",
    'daybreak=false\nmodel_provider="openai"',
  ]) {
    assert.notEqual(validateCodex(["exec", "--config", value, "-"]).status, 0, value);
  }
});

test("egress cleanup runs before the composed containment-2 fixture", () => {
  const source = readFileSync("xtask/itest/egress.sh", "utf8");
  const cleanup = source.slice(source.indexOf("cleanup() ("), source.indexOf("trap 'cleanup"));
  // Dry-run the real cleanup body: no root, Incus, sysctl or network changes.
  const output = execFileSync(
    "bash",
    [
      "-ec",
      `${cleanup}
    ip() { echo "ip $*"; }
    incus() { echo "incus $*"; }
    veg-node() { echo "veg-node $*"; }
    sysctl() { echo "sysctl $*"; }
    alpha_ip=10.231.0.2 v6_disabled=1 v6_addr_gen=1
    cleanup
    echo CONTAINMENT-2-START
  `,
    ],
    { encoding: "utf8" },
  );
  for (const change of [
    "addr del 10.9.0.1",
    "addr del 169.254.169.254",
    "addr del fd42:231::1",
    "disable_ipv6=1",
    "security.ipv6_filtering=true",
    "stop ws-alpha",
    "start ws-alpha",
  ]) {
    assert.ok(output.includes(change), change);
  }
  assert.ok(source.indexOf("\ncleanup\n") < source.indexOf("echo EGRESS-SUITE-COMPLETE"));
  assert.ok(source.includes('test -z "$(ip route show default)"'));
  assert.ok(output.endsWith("CONTAINMENT-2-START\n"));
  assert.ok(output.indexOf("incus start ws-alpha") < output.indexOf("veg-node workspace start alpha"));
});

test("failed egress reprovisioning still cleans up and powers off without hiding failure", () => {
  const source = readFileSync("xtask/itest/egress.sh", "utf8");
  const cleanup = source.slice(source.indexOf("cleanup() ("), source.indexOf("trap 'cleanup"));
  const trap = source.split("\n").find((line) => line.startsWith("trap 'cleanup"));
  const result = spawnSync(
    "bash",
    [
      "-ec",
      `${cleanup.replaceAll("/etc/hosts", "/dev/null")}
    ip() { echo "ip $*"; }
    incus() { echo "incus $*"; }
    sysctl() { :; }
    cat() { :; }
    cp() { :; }
    veg-node() { return 1; }
    systemctl() { echo "systemctl $*"; }
    alpha_ip=10.231.0.2 v6_disabled=1 v6_addr_gen=1
    ${trap}
    exit 1
  `,
    ],
    { encoding: "utf8" },
  );
  assert.equal(result.status, 1);
  assert.ok(result.stdout.includes("ip netns del egress-upstream"));
  assert.ok(result.stdout.includes("ip link del upstream-node"));
  assert.ok(result.stdout.endsWith("systemctl poweroff\n"));
});

test("egress restores the production bridge before admission and reinstates the IPv6 probe", () => {
  const source = readFileSync("xtask/itest/egress.sh", "utf8");
  const restore = source.slice(
    source.indexOf("# Restore exact production config"),
    source.indexOf('kill -0 "$listeners"'),
  );
  execFileSync("bash", [
    "-euc",
    `
    bridge_v6=1
    alpha_ip=10.231.0.2
    incus() { :; }
    sysctl() { :; }
    ip() {
      case "$*" in
        '-6 addr del fd42:231::1/64 dev vegbr-ws') bridge_v6=0 ;;
        '-6 addr add fd42:231::1/64 dev vegbr-ws nodad') bridge_v6=1 ;;
        *) return 1 ;;
      esac
    }
    veg-node() { [[ $bridge_v6 == 0 ]]; }
    ${restore}
    [[ $bridge_v6 == 1 ]]
  `,
  ]);
});

test("recipe VM assertions require launcher refusals for both commands", () => {
  const source = readFileSync("xtask/itest/recipe-codex.sh", "utf8");
  const assertions = source.slice(
    source.indexOf("for args in login"),
    source.indexOf("\nincus exec ws-alpha -- python3", source.indexOf("for args in login")),
  );
  assert.ok(assertions.includes("exec -c model_provider=openai"));
  for (const failure of ["none", "login", "exec"]) {
    for (const status of [0, 1]) {
      const result = spawnSync(
        "bash",
        [
          "-euc",
          `
        incus() {
          if [[ $5 == "$FAILURE" ]]; then
            echo 'ordinary failure'
            return "$STATUS"
          fi
          echo 'Workspace Codex uses the host task token and fixed broker provider' >&2
          return 1
        }
        ${assertions}
      `,
        ],
        { env: { ...process.env, FAILURE: failure, STATUS: String(status) }, encoding: "utf8" },
      );
      assert.equal(result.status === 0, failure === "none", `${failure}: ${status}`);
    }
  }
});
