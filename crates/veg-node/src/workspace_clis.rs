//! Vendor installers own workspace CLIs and their updates. The node only keeps
//! root broker wrappers current and runs a missing CLI's native installer.
use std::io::Write;
use std::time::{Duration, Instant};

const ACP_LAUNCHER: &str = "/home/ubuntu/.local/share/vegetableos/antigravity-acp/launch.py";
const CODEX_CONFIG: &str = include_str!("../../../recipes/codex/codex.toml");
const NATIVE_INSTALL_BUDGET: Duration = Duration::from_secs(120);

/// (CLI, root wrapper path, wrapper). Antigravity's ACP launcher lives beside
/// its user-owned runtime instead; the root path is only a link to it.
pub(crate) const CLIS: [(&str, &str, &str); 8] = [
    (
        "pi",
        "/usr/local/bin/pi",
        include_str!("../../../templates/ubuntu-26.04/pi-launch.py"),
    ),
    (
        "claude",
        "/usr/local/bin/claude",
        include_str!("../../../deploy/workspace-clis/claude-launch.py"),
    ),
    (
        "codex",
        "/usr/local/bin/codex",
        include_str!("../../../recipes/codex/codex-launch.py"),
    ),
    (
        "grok",
        "/usr/local/bin/grok",
        include_str!("../../../deploy/workspace-clis/grok-launch.py"),
    ),
    (
        "antigravity",
        "/usr/local/bin/agy_acp_server.par",
        include_str!("../../../deploy/workspace-clis/antigravity-launch.py"),
    ),
    (
        "agy",
        "/usr/local/bin/agy",
        include_str!("../../../deploy/workspace-clis/agy-launch.py"),
    ),
    (
        "muse",
        "/usr/local/bin/muse",
        include_str!("../../../deploy/workspace-clis/muse-launch.py"),
    ),
    (
        "opencode",
        "/usr/local/bin/opencode",
        include_str!("../../../templates/ubuntu-26.04/opencode-launch.py"),
    ),
];

pub(crate) fn status(project: &str) -> &'static str {
    delivery(project, "claude")
}
pub(crate) fn delivery(project: &str, name: &str) -> &'static str {
    let Ok(dir) = crate::snapshot::directory(project) else {
        return "unchecked";
    };
    match std::fs::read_to_string(dir.join(format!("{name}-install.json"))).as_deref() {
        Ok("ready") => "ready",
        Ok("unavailable") => "unavailable",
        _ => "unchecked",
    }
}
pub(crate) fn provision(project: &str) -> Result<(), String> {
    crate::workspace::validate_name(project)?;
    // Optional downloads share two minutes, leaving time for core startup within
    // the node-control deadline. Broker wrappers still refresh after it expires.
    let deadline = Instant::now() + NATIVE_INSTALL_BUDGET;
    for (name, path, launcher) in CLIS {
        let installed = install(project, name, path, launcher, deadline);
        let state = if installed.is_ok() {
            "ready"
        } else {
            "unavailable"
        };
        if let Ok(dir) = crate::snapshot::directory(project) {
            crate::snapshot::durable(&dir, &format!("{name}-install.json"), state.as_bytes())?;
        }
        if let Err(error) = installed {
            eprintln!("{name} unavailable: {error}; other agents remain available");
        }
    }
    Ok(())
}

fn install(
    project: &str,
    name: &str,
    path: &str,
    launcher: &str,
    deadline: Instant,
) -> Result<(), String> {
    crate::workspace::validate_name(project)?;
    #[cfg(test)]
    if let Some(result) = crate::panic::effect(
        "workspace-clis",
        serde_json::json!({"workspace":project,"cli":name}),
    ) {
        return result.map(|_| ());
    }
    let instance = format!("ws-{project}");
    if name == "antigravity" {
        // Swap the link only once the runtime is ready, so a failed download
        // keeps an earlier working runtime.
        native(&instance, name, launcher, deadline)?;
        return run(
            &instance,
            &["--", "/usr/bin/ln", "-sfn", ACP_LAUNCHER, path],
            "",
            "30",
        )
        .map_err(|_| "Antigravity launcher link unavailable".into());
    }
    root_file(&instance, path, launcher, "755")?;
    if name == "codex" {
        root_file(
            &instance,
            "/etc/vegetableos/codex.toml",
            CODEX_CONFIG,
            "644",
        )?;
    }
    native(&instance, name, "", deadline)
}

/// Atomically replace one root-owned file without following guest links.
fn root_file(instance: &str, path: &str, content: &str, mode: &str) -> Result<(), String> {
    run(
        instance,
        &[
            "--",
            "/usr/bin/python3",
            "-I",
            "-c",
            r"
import os,pathlib,sys,tempfile
path=pathlib.Path(sys.argv[1]);mode=int(sys.argv[2],8)
path.parent.mkdir(parents=True,exist_ok=True)
assert not path.parent.is_symlink() and path.parent.stat().st_uid==0
with tempfile.NamedTemporaryFile(dir=path.parent,prefix='.veg-',delete=False) as file:
 temporary=pathlib.Path(file.name)
 try:
  file.write(sys.stdin.buffer.read(65537));file.flush();os.fchmod(file.fileno(),mode);os.fsync(file.fileno());os.replace(temporary,path)
 finally:temporary.unlink(missing_ok=True)
",
            path,
            mode,
        ],
        content,
        "30",
    )
    .map_err(|_| format!("{path} update unavailable"))
}

/// The vendor's own installer, as ubuntu, only when the CLI is missing.
fn native(instance: &str, name: &str, input: &str, deadline: Instant) -> Result<(), String> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(
            "startup install budget exhausted; install the CLI in the workspace or retry start"
                .into(),
        );
    }
    let timeout = remaining.as_secs_f64().to_string();
    let outer_timeout = (remaining + Duration::from_secs(5))
        .as_secs_f64()
        .to_string();
    run(
        instance,
        &[
            "--user",
            "1000",
            "--group",
            "1000",
            "--cwd",
            "/home/ubuntu",
            "--",
            "/usr/bin/env",
            "-i",
            "HOME=/home/ubuntu",
            "USER=ubuntu",
            "LOGNAME=ubuntu",
            // Bound the installer inside the VM too: killing the Incus client
            // alone does not guarantee its guest process has stopped.
            "/usr/bin/timeout",
            "--signal=KILL",
            &timeout,
            "/bin/bash",
            "-c",
            include_str!("../../../deploy/workspace-clis/install.sh"),
            "install.sh",
            name,
        ],
        input,
        &outer_timeout,
    )
    .map_err(|_| "native install failed; check workspace internet access and retry start".into())
}

fn run(instance: &str, args: &[&str], input: &str, timeout: &str) -> Result<(), String> {
    let mut child = std::process::Command::new("/usr/bin/timeout")
        .args(["--signal=KILL", timeout, "/usr/bin/incus", "exec", instance])
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", "/root")
        .env(
            crate::workspace::INCUS_CONF.0,
            crate::workspace::INCUS_CONF.1,
        )
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|_| "incus unavailable")?;
    // Dropping stdin after writing gives the guest end-of-file.
    child
        .stdin
        .take()
        .ok_or("incus stdin unavailable")?
        .write_all(input.as_bytes())
        .map_err(|_| "incus stdin unavailable")?;
    if child.wait().map_err(|_| "incus unavailable")?.success() {
        Ok(())
    } else {
        Err("guest command failed".into())
    }
}

#[test]
fn exhausted_install_budget_skips_guest_commands() {
    assert!(
        native("unused", "claude", "", Instant::now())
            .unwrap_err()
            .contains("budget exhausted")
    );
}

#[test]
fn failed_install_is_visible_and_does_not_abort_workspace_provisioning() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    crate::panic::EFFECT.with(|e| {
        *e.borrow_mut() = Some(Box::new(|name, _| {
            assert_eq!(name, "workspace-clis");
            Err("offline".into())
        }));
    });
    assert!(provision("demo").is_ok());
    assert_eq!(status("demo"), "unavailable");
    assert_eq!(delivery("demo", "grok"), "unavailable");
    assert_eq!(delivery("demo", "antigravity"), "unavailable");
    assert_eq!(delivery("demo", "muse"), "unavailable");
    crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}
