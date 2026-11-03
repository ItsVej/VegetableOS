//! Persistent local development bench; no remote hosts or host reconfiguration.
use crate::itest::{self, SUITE_IMAGE, execute, output};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command, thread, time::Duration};

fn offline(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n == "pool-devvm")
}

fn container_name(dir: &Path) -> String {
    if offline(dir) {
        format!(
            "vegetableos-devvm-pool-{}",
            &veg_common::identity::digest_hex(dir.as_os_str().as_encoded_bytes())[..12]
        )
    } else {
        "vegetableos-devvm-t14".into()
    }
}
const USAGE: &str = "usage: cargo xtask devvm <up [--iso <path>]|down|status|ssh [command ...]>\n  up      Install once, then boot in Docker/KVM (11 GiB, 4 vCPUs, SSH 127.0.0.1:2222)\n  down    Shut down the VM; retain disk, firmware, key and logs\n  status  Show container state, disk path and host nested-KVM setting\n  ssh     Open an SSH session or run a command in the dev VM";

fn directory() -> Result<std::path::PathBuf, String> {
    itest::workspace()?;
    let agent = itest::agent_root()?;
    let dir = itest::directory(&agent.join("vegetableos/devvm"), &agent)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn nested() -> String {
    fs::read_to_string("/sys/module/kvm_intel/parameters/nested")
        .map_or_else(|e| format!("unknown ({e})"), |s| s.trim().into())
}

fn state(dir: &Path) -> Result<String, String> {
    let name = container_name(dir);
    let record = output(Command::new("docker").args([
        "container",
        "ls",
        "-a",
        "--filter",
        &format!("name=^/{name}$"),
        "--format",
        "{{.State}}\t{{.Label \"vegetableos.workspace\"}}\t{{.Label \"vegetableos.devvm\"}}",
    ]))?;
    if record.is_empty() {
        return Ok("stopped".into());
    }
    let fields: Vec<_> = record.split('\t').collect();
    if fields.len() != 3
        || fields[1] != itest::workspace()?.to_string_lossy()
        || fields[2] != dir.to_string_lossy()
    {
        return Err(format!(
            "container {name} belongs to another workspace; refusing to touch it"
        ));
    }
    Ok(fields[0].into())
}

fn ssh(dir: &Path) -> Command {
    let mut cmd = Command::new("ssh");
    cmd.args(["-F", "/dev/null", "-i"])
        .arg(dir.join("id_ed25519"))
        .args([
            "-o",
            "IdentitiesOnly=yes",
            "-o",
            "BatchMode=yes",
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-o",
        ])
        .arg(format!(
            "UserKnownHostsFile={}",
            dir.join("known_hosts").display()
        ))
        .args([
            "-o",
            "ConnectTimeout=3",
            "-o",
            "LogLevel=ERROR",
            "-p",
            "2222",
            "root@127.0.0.1",
        ]);
    cmd
}

fn container(root: &Path, dir: &Path, iso: Option<&Path>, owner: &str) -> Command {
    let mut cmd = Command::new("docker");
    cmd.args([
        "run",
        "--rm",
        "--init",
        "--env",
        "TINI_KILL_PROCESS_GROUP=1",
        "--name",
        &container_name(dir),
        "--device",
        "/dev/kvm",
        "--label",
    ])
    .arg(format!("vegetableos.workspace={}", root.display()))
    .arg("--label")
    .arg(format!("vegetableos.devvm={}", dir.display()))
    .arg("--mount")
    .arg(format!("type=bind,src={},dst=/work", dir.display()))
    .arg("--mount")
    .arg(format!(
        "type=bind,src={},dst=/suite,readonly",
        root.join("xtask/itest/installer").display()
    ))
    .arg("--env")
    .arg(format!("OWNER={owner}"));
    if offline(dir) {
        cmd.args(["--env", "POOL_DISK=1", "--network", "none"]);
        if dir
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|n| n == "operator")
        {
            cmd.args(["--env", "OPERATOR_SUITE=1"]);
        }
    }
    if let Some(iso) = iso {
        cmd.arg("--mount").arg(format!(
            "type=bind,src={},dst=/iso/installer.iso,readonly",
            iso.display()
        ));
    } else {
        cmd.arg("--detach");
        if !offline(dir) {
            cmd.args(["--publish", "127.0.0.1:2222:2222"]);
        }
    }
    cmd.args([
        SUITE_IMAGE,
        "bash",
        "/suite/devvm.sh",
        if iso.is_some() { "install" } else { "boot" },
        "/work",
    ]);
    cmd
}

fn ready(dir: &Path) -> Result<(), String> {
    for _ in 0..120 {
        if ssh(dir)
            .arg("true")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            println!("DEVVM-SSH PASS: root@127.0.0.1:2222");
            return Ok(());
        }
        if state(dir)? != "running" {
            return Err("dev VM stopped before SSH became ready; inspect boot.serial.log".into());
        }
        thread::sleep(Duration::from_secs(1));
    }
    Err("dev VM SSH did not become ready; inspect boot.serial.log".into())
}

fn up(dir: &Path, args: &[String]) -> Result<(), String> {
    if !(args.is_empty() || matches!(args, [flag, value] if flag == "--iso" && !value.is_empty())) {
        return Err(USAGE.into());
    }
    docker_server_version(&output(Command::new("docker").args([
        "version",
        "--format",
        "{{.Server.Version}}",
    ]))?)?;
    if state(dir)? == "running" {
        return ready(dir);
    }
    if state(dir)? != "stopped" {
        return Err("dev VM container is not running; inspect it before reuse".into());
    }
    let root = itest::workspace()?;
    if dir.parent().and_then(Path::file_name).is_some_and(|n| {
        n == "guest-mcp"
            || n == "worktree"
            || n == "restore"
            || n == "containment-1"
            || n == "egress"
            || n == "owner-plane"
            || n == "t3-access"
            || n == "operator"
    }) {
        // Only the offline worktree suite requires the prebuilt image.
        output(Command::new("docker").args([
            "image",
            "inspect",
            "--format",
            "{{.Id}}",
            SUITE_IMAGE,
        ]))?;
    } else {
        itest::build_suite(&root)?;
    }
    fs::write(dir.join(".devvm-output"), root.to_string_lossy().as_bytes())
        .map_err(|e| e.to_string())?;
    if !offline(dir) && !dir.join("id_ed25519").exists() {
        execute(
            Command::new("ssh-keygen")
                .args([
                    "-q",
                    "-t",
                    "ed25519",
                    "-N",
                    "",
                    "-C",
                    "vegetableos-dev-only",
                    "-f",
                ])
                .arg(dir.join("id_ed25519")),
        )?;
    }
    let owner = format!(
        "{}:{}",
        output(Command::new("id").arg("-u"))?,
        output(Command::new("id").arg("-g"))?
    );
    if let Some(iso) = install_iso(&root, dir.join("installed").exists(), args)? {
        execute(&mut container(&root, dir, Some(&iso), &owner))?;
    }
    execute(&mut container(&root, dir, None, &owner))?;
    if !offline(dir) {
        ready(dir)?;
    }
    println!(
        "DEVVM-UP PASS: {} (nested KVM: {})",
        dir.display(),
        nested()
    );
    Ok(())
}

fn docker_server_version(version: &str) -> Result<(), String> {
    if version
        .split('.')
        .next()
        .and_then(|v| v.parse::<u32>().ok())
        .is_some_and(|major| major >= 28)
    {
        Ok(())
    } else {
        Err(format!(
            "devvm up requires Docker server >= 28 for 127.0.0.1 port publishing isolation; got {version:?}"
        ))
    }
}

fn install_iso(
    root: &Path,
    installed: bool,
    args: &[String],
) -> Result<Option<std::path::PathBuf>, String> {
    if installed {
        Ok(None)
    } else {
        itest::iso_path(root, args).map(Some)
    }
}

fn down(dir: &Path) -> Result<(), String> {
    let current_state = state(dir)?;
    if current_state == "running" {
        execute(ssh(dir).arg("systemctl poweroff"))?;
        for _ in 0..60 {
            if state(dir)? == "stopped" {
                println!("DEVVM-DOWN PASS: stopped; persistent disk retained");
                return Ok(());
            }
            thread::sleep(Duration::from_secs(1));
        }
        return Err("VM did not power off; container retained for inspection".into());
    }
    if current_state != "stopped" {
        return Err(format!(
            "dev VM container has unexpected state {current_state}; inspect it before cleanup"
        ));
    }
    println!("DEVVM-DOWN PASS: already stopped");
    Ok(())
}

pub fn smoke() -> Result<(), String> {
    let dir = directory()?;
    let _lock = itest::lock(&dir)?;
    if state(&dir)? != "running" {
        return Err("dev VM is stopped; run cargo xtask devvm up first".into());
    }
    execute(ssh(&dir).arg("true"))?;
    println!("SMOKE-SSH PASS: dev VM reachable over SSH at 127.0.0.1:2222");
    let kvm =
        output(ssh(&dir).arg("if test -c /dev/kvm; then echo present; else echo absent; fi"))?;
    let nested = nested();
    println!("Host kvm_intel nested={nested}");
    if kvm == "present" {
        println!("SMOKE-KVM PASS: /dev/kvm present inside dev VM");
        return Ok(());
    }
    if kvm == "absent" && matches!(nested.as_str(), "N" | "0") {
        println!(
            "SMOKE-KVM OWNER-ACTION: host nesting is off; owner must enable kvm_intel nested=1 persistently and reboot the bench in a maintenance window. No settings changed."
        );
        return Ok(());
    }
    Err(
        "SMOKE-KVM FAIL: /dev/kvm absent despite host nesting; inspect guest kernel/module support"
            .into(),
    )
}

pub fn run(args: &[String]) -> Result<(), String> {
    if args.is_empty()
        || matches!(args, [flag] if matches!(flag.as_str(), "--help" | "-h" | "help"))
    {
        println!("{USAGE}");
        return Ok(());
    }
    let dir = directory()?;
    let _lock = itest::lock(&dir)?;
    match args.first().map(String::as_str) {
        Some("up") => up(&dir, &args[1..]),
        Some("down") if args.len() == 1 => down(&dir),
        Some("status") if args.len() == 1 => {
            println!(
                "Dev VM: {}\nDirectory: {}\nSSH: 127.0.0.1:2222\nHost kvm_intel nested={}",
                state(&dir)?,
                dir.display(),
                nested()
            );
            Ok(())
        }
        Some("ssh") => {
            if state(&dir)? != "running" {
                return Err("dev VM is stopped; run cargo xtask devvm up first".into());
            }
            let mut command = ssh(&dir);
            let tail = &args[1..];
            command.args(tail.strip_prefix(&["--".into()]).unwrap_or(tail));
            execute(&mut command)
        }
        _ => Err(USAGE.into()),
    }
}

/// A disposable devvm profile: preserves the ordinary bench's disks and keys.
/// The guest has no outbound access. Only the root test script sees its disk.
pub fn pool_test() -> Result<(), String> {
    offline_test("pool")
}

pub fn template_test() -> Result<(), String> {
    offline_test("template")
}

pub fn guest_mcp_test() -> Result<(), String> {
    offline_test("guest-mcp")
}

pub fn worktree_test() -> Result<(), String> {
    offline_test("worktree")
}

pub fn owner_plane_test() -> Result<(), String> {
    offline_test("owner-plane")
}

pub fn restore_test() -> Result<(), String> {
    offline_test("restore")
}

pub fn workspace_test() -> Result<(), String> {
    offline_test("workspace")
}

pub fn t3_access_test() -> Result<(), String> {
    offline_test("t3-access")
}

pub fn egress_test() -> Result<(), String> {
    offline_test("egress")
}

pub fn containment_test() -> Result<(), String> {
    offline_test("containment-1")
}

pub fn containment2_test() -> Result<(), String> {
    offline_test("containment-2")
}

pub(super) fn offline_test(drill: &str) -> Result<(), String> {
    let suite = match drill {
        "drills-disk" => "egress",
        "drills-hub" => "owner-plane",
        "drills-restore" => "restore",
        "drills-stopped" => "guest-mcp",
        other => other,
    };
    offline_drill(suite, drill)
}

fn offline_drill(suite: &str, drill: &str) -> Result<(), String> {
    let root = itest::workspace()?;
    let template = matches!(
        suite,
        "template"
            | "workspace"
            | "guest-mcp"
            | "worktree"
            | "restore"
            | "containment-1"
            | "egress"
            | "containment-2"
            | "owner-plane"
            | "t3-access"
            | "recipe-codex"
            | "operator"
            | "changeset"
    );
    let dir = itest::directory(
        &root.join(format!("target/itest/{suite}/pool-devvm")),
        &root,
    )?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    let _lock = itest::lock(&dir)?;
    if state(&dir)? != "stopped" || dir.join("base.qcow2").exists() {
        return Err(format!(
            "{suite} test VM already exists; inspect its state before cleanup/retry"
        ));
    }
    let iso = root.join("target/iso/vegetableos-live.iso");
    prepare_offline_test(&root, &dir, suite, template, drill)?;
    let result = up(&dir, &["--iso".into(), iso.to_string_lossy().into_owned()]);
    // The existing offline boot-drill service runs the real CLI and powers off
    // even on assertion failure. QEMU also has a 20-minute outer deadline.
    for _ in 0..610 {
        if state(&dir)? == "stopped" {
            break;
        }
        thread::sleep(Duration::from_secs(2));
    }
    if state(&dir)? != "stopped" {
        return Err(format!(
            "{suite} VM still active; disks retained for inspection"
        ));
    }
    let log = fs::read_to_string(dir.join("pool.drill.log")).unwrap_or_default();
    print!("{log}");
    for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name() != ".lock"
            && entry.file_name() != "install.serial.log"
            && entry.file_name() != "boot.serial.log"
            && entry.file_name() != "pool.drill.log"
        {
            fs::remove_file(entry.path()).map_err(|e| e.to_string())?;
        }
    }
    result?;
    // Firmware/serial output is bytes, not necessarily UTF-8. Keep the exact
    // ASCII shutdown marker check without rejecting an otherwise valid drill.
    if !fs::read(dir.join("boot.serial.log"))
        .map_err(|e| e.to_string())?
        .windows(b"reboot: Power down".len())
        .any(|window| window == b"reboot: Power down")
    {
        return Err(format!(
            "{suite} VM did not confirm graceful poweroff; inspect serial logs"
        ));
    }
    let marker = if suite == "changeset" {
        "CHANGESET-SUITE-COMPLETE"
    } else if suite == "operator" {
        "OPERATOR-SUITE-COMPLETE"
    } else if suite == "recipe-codex" {
        "RECIPE-CODEX-SUITE-COMPLETE"
    } else if suite == "containment-2" {
        "CONTAINMENT-2-SUITE-COMPLETE"
    } else if suite == "owner-plane" {
        "OWNER-PLANE-SUITE-COMPLETE"
    } else if suite == "guest-mcp" {
        "GUEST-MCP-SUITE-COMPLETE"
    } else if suite == "t3-access" {
        "T3-ACCESS-SUITE-COMPLETE"
    } else if suite == "egress" {
        "EGRESS-SUITE-COMPLETE"
    } else if suite == "containment-1" {
        "CONTAINMENT-1-SUITE-COMPLETE"
    } else if suite == "restore" {
        "RESTORE-SUITE-COMPLETE"
    } else if suite == "worktree" {
        "WORKTREE-SUITE-COMPLETE"
    } else if suite == "workspace" {
        "WORKSPACE-SUITE-COMPLETE"
    } else if template {
        "TEMPLATE-SUITE-COMPLETE"
    } else {
        "POOL-SUITE-COMPLETE"
    };
    if !log.lines().any(|l| l.trim() == marker) {
        return Err(format!(
            "{suite} guest assertions failed; inspect pool.drill.log"
        ));
    }
    println!("{suite} PASS: disposable dev VM and scratch disks removed");
    Ok(())
}

#[allow(clippy::too_many_lines)] // Keep the complete suite input and binary preparation in one place.
fn prepare_offline_test(
    root: &Path,
    dir: &Path,
    suite: &str,
    template: bool,
    drill: &str,
) -> Result<(), String> {
    let drill_script = itest::drills::script(drill)?;
    let operator_script = format!(
        "{}\n{}",
        include_str!("../itest/egress.sh"),
        include_str!("../itest/operator.sh")
    );
    let recipe_script = format!(
        "{}\n{}",
        include_str!("../itest/egress.sh"),
        include_str!("../itest/recipe-codex.sh")
    );
    let combined = String::from_utf8_lossy(include_bytes!("../itest/egress.sh")).replace(
        "echo EGRESS-SUITE-COMPLETE",
        concat!(
            // The next fixture refuses pre-existing broker state. Stop only the
            // broker launched by broker-fixture.sh in this disposable VM.
            "kill \"$fixture_broker\"\n",
            "wait \"$fixture_broker\" || [[ $? == 143 ]]\n",
            "rm -f /etc/vegetableos/broker/config.json\n",
            "rm -rf /var/lib/vegetableos/broker\n",
            "bash /run/workspace-input/containment-2.sh"
        ),
    );
    let script: &[u8] = if let Some(script) = drill_script.as_ref() {
        script.as_bytes()
    } else if suite == "changeset" {
        include_bytes!("../itest/changeset.sh")
    } else if suite == "operator" {
        operator_script.as_bytes()
    } else if suite == "recipe-codex" {
        recipe_script.as_bytes()
    } else if suite == "containment-2" {
        combined.as_bytes()
    } else if suite == "owner-plane" {
        include_bytes!("../itest/owner-plane.sh")
    } else if suite == "guest-mcp" {
        include_bytes!("../itest/guest-mcp.sh")
    } else if suite == "egress" {
        include_bytes!("../itest/egress.sh")
    } else if suite == "containment-1" {
        include_bytes!("../itest/containment-1.sh")
    } else if suite == "restore" {
        include_bytes!("../itest/restore.sh")
    } else if suite == "worktree" {
        include_bytes!("../itest/worktree.sh")
    } else if suite == "workspace" {
        include_bytes!("../itest/workspace.sh")
    } else if template {
        include_bytes!("../itest/template.sh")
    } else {
        include_bytes!("../itest/pool.sh")
    };
    let t3_script;
    let script = if suite == "t3-access" {
        // Preserve every egress assertion. Initialize the current hub policy
        // immediately after the suite installs the current node binary.
        t3_script = format!(
            "{}\n{}",
            include_str!("../itest/egress.sh").replace(
                "export PATH=/run/workspace-bin:/usr/sbin:/usr/bin",
                concat!(
                    "export PATH=/run/workspace-bin:/usr/sbin:/usr/bin\n",
                    include_str!("../itest/t3-access-setup.sh")
                )
            ),
            include_str!("../itest/t3-access.sh")
        );
        t3_script.as_bytes()
    } else {
        script
    };
    fs::write(dir.join("pool-test.sh"), script).map_err(|e| e.to_string())?;
    if matches!(
        suite,
        "workspace"
            | "guest-mcp"
            | "worktree"
            | "restore"
            | "containment-1"
            | "egress"
            | "containment-2"
            | "owner-plane"
            | "t3-access"
            | "recipe-codex"
            | "operator"
            | "changeset"
    ) {
        execute(Command::new("cargo").args(["build", "--locked", "--offline", "-p", "veg-node"]))?;
    }
    // Every suite that starts a real broker (or hub) needs the current binaries, not the ISO's.
    if matches!(
        suite,
        "egress"
            | "restore"
            | "workspace"
            | "worktree"
            | "containment-1"
            | "containment-2"
            | "owner-plane"
            | "guest-mcp"
            | "t3-access"
            | "recipe-codex"
            | "operator"
            | "changeset"
    ) {
        execute(Command::new("cargo").args([
            "build",
            "--locked",
            "--offline",
            "-p",
            "veg-broker",
            "-p",
            "veg-hub",
        ]))?;
    }
    if suite == "owner-plane" {
        let output = Command::new("cargo")
            .args([
                "test",
                "--no-run",
                "--locked",
                "--offline",
                "-p",
                "veg-hub",
                "--message-format=json",
            ])
            .stderr(std::process::Stdio::inherit())
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err("hub HTTP test build failed".into());
        }
        let executable = String::from_utf8(output.stdout)
            .map_err(|e| e.to_string())?
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .find_map(|v| {
                if v["reason"] == "compiler-artifact"
                    && v["target"]["name"] == "veg-hub"
                    && v["profile"]["test"] == true
                {
                    v["executable"].as_str().map(str::to_owned)
                } else {
                    None
                }
            })
            .ok_or("hub HTTP test artifact missing")?;
        fs::write(dir.join("hub-http-test-path"), executable).map_err(|e| e.to_string())?;
    }
    if matches!(suite, "restore" | "owner-plane" | "changeset") {
        execute(Command::new("cargo").args([
            "build",
            "--locked",
            "--offline",
            "-p",
            "xtask",
            "--features",
            "itest-authenticator",
            "--bin",
            "restore-authenticator",
        ]))?;
        execute(Command::new("cargo").args(["build", "--locked", "--offline", "-p", "veg-cli"]))?;
        execute(Command::new("cargo").args([
            "build",
            "--locked",
            "--offline",
            "--release",
            "-p",
            "veg-node",
        ]))?;
    }
    if template {
        execute(
            Command::new("python3")
                .current_dir(root)
                .arg(root.join("templates/ubuntu-26.04/test-input.py"))
                .arg(dir)
                .args(
                    if matches!(
                        suite,
                        "workspace"
                            | "guest-mcp"
                            | "worktree"
                            | "restore"
                            | "containment-1"
                            | "egress"
                            | "containment-2"
                            | "owner-plane"
                            | "t3-access"
                            | "recipe-codex"
                            | "operator"
                            | "changeset"
                    ) {
                        vec![if suite == "operator" {
                            "--operator"
                        } else if suite == "guest-mcp" {
                            "--guest-mcp"
                        } else if suite == "containment-1" {
                            "--containment"
                        } else if suite == "t3-access" {
                            "--t3-access"
                        } else if suite == "egress"
                            || suite == "containment-2"
                            || suite == "recipe-codex"
                        {
                            "--egress"
                        } else if suite == "owner-plane" || suite == "changeset" {
                            "--owner-plane"
                        } else if suite == "restore" {
                            "--restore"
                        } else {
                            "--workspace"
                        }]
                    } else {
                        vec![]
                    },
                ),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_policy_denies_rebinding_and_non_public_destinations() {
        let result = Command::new("python3")
            .current_dir(super::super::image::workspace_root())
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .args([
                "-m",
                "unittest",
                "discover",
                "-s",
                "deploy/smokescreen",
                "-p",
                "test_*.py",
            ])
            .status()
            .expect("proxy policy tests");
        assert!(result.success());
    }

    #[test]
    fn containment_rejects_false_passes_without_wire_evidence() {
        execute(
            Command::new("python3")
                .arg(super::super::image::workspace_root().join("xtask/itest/containment.py"))
                .arg("self-test"),
        )
        .expect("containment false-pass guards");
    }

    #[test]
    fn requires_docker_server_28_for_loopback_isolation() {
        for version in ["28.0.0", "29.9.2", "30.0.0-rc.1"] {
            assert!(docker_server_version(version).is_ok());
        }
        for version in ["27.9.9", "20.10.0", "", "<no value>"] {
            assert!(
                docker_server_version(version)
                    .unwrap_err()
                    .contains("127.0.0.1 port publishing isolation")
            );
        }
    }

    #[test]
    fn installed_disk_ignores_iso_even_if_missing() {
        assert_eq!(
            install_iso(
                Path::new("/nonexistent-t14"),
                true,
                &["--iso".into(), "missing.iso".into()]
            ),
            Ok(None)
        );
    }

    #[test]
    fn boot_uses_loopback_only_docker_forward_and_only_kvm_device() {
        let cmd = container(Path::new("/repo"), Path::new("/bench"), None, "1000:1000");
        let args = cmd
            .get_args()
            .map(|s| s.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert!(
            args.windows(2)
                .any(|p| p == ["--publish", "127.0.0.1:2222:2222"])
        );
        assert!(args.windows(2).any(|p| p == ["--device", "/dev/kvm"]));
        assert!(args.windows(2).any(|p| p == ["--env", "OWNER=1000:1000"]));
        assert!(
            !args
                .iter()
                .any(|s| s == "--privileged" || s.contains("docker.sock") || s == "--network=host")
        );
        assert_eq!(
            &args[args.len() - 5..],
            [SUITE_IMAGE, "bash", "/suite/devvm.sh", "boot", "/work"]
        );
        let script = include_str!("../itest/installer/devvm.sh");
        for expected in [
            "-cpu host",
            "memory=11264",
            "-smp 4",
            "ssh.authorized_keys.root",
            "id_ed25519.pub",
        ] {
            assert!(script.contains(expected));
        }
        assert!(!script.contains("base64 -w0 id_ed25519)"));
        assert!(script.contains("memory=8192"));
        assert!(script.contains("-m \"$memory\""));
    }
    #[test]
    fn pool_profile_publishes_no_network_or_ssh_credentials() {
        let first = Path::new("/first/target/itest/pool/pool-devvm");
        let second = Path::new("/second/target/itest/pool/pool-devvm");
        assert_eq!(
            container_name(first),
            format!(
                "vegetableos-devvm-pool-{}",
                &veg_common::identity::digest_hex(first.as_os_str().as_encoded_bytes())[..12]
            )
        );
        assert_ne!(container_name(first), container_name(second));
        assert_ne!(container_name(first), "vegetableos-devvm-pool");
        assert_eq!(container_name(Path::new("/bench")), "vegetableos-devvm-t14");
        let cmd = container(
            Path::new("/repo"),
            Path::new("/repo/target/pool-devvm"),
            None,
            "1000:1000",
        );
        let args: Vec<_> = cmd.get_args().map(|s| s.to_string_lossy()).collect();
        assert!(args.windows(2).any(|p| p == ["--network", "none"]));
        assert!(args.windows(2).any(|p| p == ["--env", "POOL_DISK=1"]));
        assert!(
            !args
                .iter()
                .any(|s| s == "--publish" || s.contains("id_ed25519"))
        );
    }

    #[test]
    fn operator_profile_reserves_memory_without_network_publication() {
        let cmd = container(
            Path::new("/repo"),
            Path::new("/repo/target/itest/operator/pool-devvm"),
            None,
            "1000:1000",
        );
        let args: Vec<_> = cmd.get_args().map(|s| s.to_string_lossy()).collect();
        assert!(args.windows(2).any(|p| p == ["--env", "OPERATOR_SUITE=1"]));
        assert!(args.windows(2).any(|p| p == ["--network", "none"]));
        assert!(!args.iter().any(|s| s == "--publish"));
    }

    #[test]
    fn install_has_readonly_iso_no_port_and_explicit_owner() {
        let cmd = container(
            Path::new("/repo"),
            Path::new("/bench"),
            Some(Path::new("/repo/target/os.iso")),
            "1000:1000",
        );
        let args = cmd
            .get_args()
            .map(|s| s.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert!(
            args.iter()
                .any(|s| s == "type=bind,src=/repo/target/os.iso,dst=/iso/installer.iso,readonly")
        );
        assert!(args.iter().any(|s| s == "OWNER=1000:1000"));
        assert!(
            !args
                .iter()
                .any(|s| s == "--publish" || s == "--detach" || s == "--privileged")
        );
        assert_eq!(
            &args[args.len() - 5..],
            [SUITE_IMAGE, "bash", "/suite/devvm.sh", "install", "/work"]
        );
    }

    #[test]
    fn ssh_is_pinned_to_bench_loopback_and_dev_key() {
        let cmd = ssh(Path::new("/bench"));
        assert_eq!(cmd.get_program(), "ssh");
        let args = cmd
            .get_args()
            .map(|s| s.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert!(args.iter().any(|s| s == "/bench/id_ed25519"));
        assert_eq!(args.last().map(String::as_str), Some("root@127.0.0.1"));
        assert!(args.iter().any(|s| s == "IdentitiesOnly=yes"));
    }
}
