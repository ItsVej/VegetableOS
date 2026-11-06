//! Proprietary CLI artifacts stay node-local; no guest download or provider secret.
use std::io::Write;
pub(crate) fn status(project: &str) -> &'static str {
    let Ok(dir) = crate::snapshot::directory(project) else {
        return "unchecked";
    };
    match std::fs::read_to_string(dir.join("claude-install.json")).as_deref() {
        Ok("ready") => "ready",
        Ok("unavailable") => "unavailable",
        _ => "unchecked",
    }
}
pub(crate) fn provision(project: &str) -> Result<(), String> {
    crate::workspace::validate_name(project)?;
    let installed = install(project).is_ok();
    let state = if installed { "ready" } else { "unavailable" };
    if let Ok(dir) = crate::snapshot::directory(project) {
        crate::snapshot::durable(&dir, "claude-install.json", state.as_bytes())?;
    }
    if !installed {
        eprintln!(
            "Claude Code unavailable: node artifact or guest install failed; other agents remain available"
        );
    }
    Ok(())
}
fn install(project: &str) -> Result<(), String> {
    crate::workspace::validate_name(project)?;
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("workspace-clis", serde_json::json!(project)) {
        return result.map(|_| ());
    }
    let mut child = std::process::Command::new("/usr/bin/timeout")
        .args([
            "--signal=KILL",
            "300",
            "/usr/bin/python3",
            "-I",
            "-c",
            include_str!("../../../deploy/workspace-clis/claude-install.py"),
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
        .map_err(|_| "Claude installer unavailable")?;
    child
        .stdin
        .take()
        .ok_or("Claude installer stdin unavailable")?
        .write_all(include_str!("../../../deploy/workspace-clis/claude-launch.py").as_bytes())
        .map_err(|_| "Claude installer unavailable")?;
    if child
        .wait()
        .map_err(|_| "Claude installer unavailable")?
        .success()
    {
        Ok(())
    } else {
        Err("Claude installation unavailable; verify node connectivity and artifact pin".into())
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
    crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    crate::snapshot::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}
