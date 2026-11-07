//! Vendor CLI artifacts stay node-local; no guest download or provider secret.
use std::io::Write;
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
    for (name, launcher) in [
        (
            "claude",
            include_str!("../../../deploy/workspace-clis/claude-launch.py"),
        ),
        (
            "grok",
            include_str!("../../../deploy/workspace-clis/grok-launch.py"),
        ),
        (
            "antigravity",
            include_str!("../../../deploy/workspace-clis/antigravity-launch.py"),
        ),
        (
            "muse",
            include_str!("../../../deploy/workspace-clis/muse-launch.py"),
        ),
        (
            "opencode",
            include_str!("../../../templates/ubuntu-26.04/opencode-launch.py"),
        ),
    ] {
        let installed = install(project, name, launcher).is_ok();
        let state = if installed { "ready" } else { "unavailable" };
        if let Ok(dir) = crate::snapshot::directory(project) {
            crate::snapshot::durable(&dir, &format!("{name}-install.json"), state.as_bytes())?;
        }
        if !installed {
            eprintln!(
                "{name} unavailable: node artifact or guest install failed; other agents remain available"
            );
        }
    }
    Ok(())
}
fn install(project: &str, name: &str, launcher: &str) -> Result<(), String> {
    crate::workspace::validate_name(project)?;
    #[cfg(test)]
    if let Some(result) = crate::panic::effect(
        "workspace-clis",
        serde_json::json!({"workspace":project,"cli":name}),
    ) {
        return result.map(|_| ());
    }
    if name == "opencode" {
        return crate::workspace::command_status("/usr/bin/incus", &["exec", &format!("ws-{project}"), "--", "/usr/bin/python3", "-I", "-c", r"
import os,pathlib,sys,tempfile
path=pathlib.Path('/usr/local/bin/opencode')
assert path.parent.is_dir() and not path.parent.is_symlink() and path.parent.stat().st_uid==0
assert not path.is_symlink() and pathlib.Path('/usr/local/libexec/opencode').is_file()
with tempfile.NamedTemporaryFile(dir=path.parent,prefix='.opencode-',delete=False) as file:
 temporary=pathlib.Path(file.name)
 try:
  file.write(sys.stdin.buffer.read(65537));file.flush();os.fchmod(file.fileno(),0o755);os.fsync(file.fileno());os.replace(temporary,path)
 finally:temporary.unlink(missing_ok=True)
"], Some(launcher)).map(|_| ()).map_err(|_| "OpenCode launcher update unavailable".into());
    }
    let mut child = std::process::Command::new("/usr/bin/timeout")
        .args([
            "--signal=KILL",
            if name == "antigravity" { "600" } else { "300" },
            "/usr/bin/python3",
            "-I",
            "-c",
            include_str!("../../../deploy/workspace-clis/install.py"),
            name,
            project,
        ])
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
        .map_err(|_| "CLI installer unavailable")?;
    child
        .stdin
        .take()
        .ok_or("CLI installer stdin unavailable")?
        .write_all(launcher.as_bytes())
        .map_err(|_| "CLI installer unavailable")?;
    if child
        .wait()
        .map_err(|_| "CLI installer unavailable")?
        .success()
    {
        Ok(())
    } else {
        Err("CLI installation unavailable; verify node connectivity and artifact pin".into())
    }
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
