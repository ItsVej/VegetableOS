//! Credential-free, start-time MCP registration; guest status is untrusted data.
use serde_json::Value;
use std::{fs, io::Write, os::unix::fs::PermissionsExt, path::PathBuf};
fn path(project: &str) -> Result<PathBuf, String> {
    crate::workspace::validate_name(project)?;
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return Ok(root.join(format!("mcp-{project}.json")));
    }
    Ok(PathBuf::from(format!(
        "/var/lib/vegetableos/mcp-{project}.json"
    )))
}
pub(crate) fn status(project: &str) -> String {
    path(project)
        .and_then(|p| {
            safe_path(&p)?;
            fs::read(p).map_err(|e| e.to_string())
        })
        .and_then(|b| serde_json::from_slice::<String>(&b).map_err(|e| e.to_string()))
        .and_then(|s| {
            if matches!(s.as_str(), "ready" | "error" | "template-refresh-required") {
                Ok(s)
            } else {
                Err("invalid MCP status".into())
            }
        })
        .unwrap_or_else(|_| "unchecked".into())
}
pub(crate) fn provision(project: &str) -> Result<(), String> {
    crate::workspace::validate_name(project)?;
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("workspace-mcp", serde_json::json!(project)) {
        return result.map(|_| ());
    }
    deliver(project);
    Ok(())
}
fn deliver(project: &str) {
    if let Err(error) = deliver_status(project) {
        eprintln!("workspace MCP status unavailable: {error}");
        // Never leave an older status claiming success; readers report unchecked.
        if let Ok(stale) = path(project)
            && safe_path(&stale).is_ok()
        {
            let _ = fs::remove_file(stale);
        }
    }
}
fn deliver_status(project: &str) -> Result<(), String> {
    let destination = path(project)?;
    let result = crate::workspace::command_status(
        "/usr/bin/incus",
        &[
            "exec",
            &format!("ws-{project}"),
            "--",
            "/usr/bin/python3",
            "-c",
            include_str!("../../../templates/ubuntu-26.04/fleet-instructions.py"),
            "--mcp",
        ],
        None,
    );
    let state = result
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|v| v["state"].as_str().map(str::to_owned))
        .filter(|s| matches!(s.as_str(), "ready" | "error" | "template-refresh-required"))
        .unwrap_or_else(|| "error".into());
    safe_path(&destination)?;
    let mut temp = tempfile::NamedTempFile::new_in(destination.parent().ok_or("missing parent")?)
        .map_err(|e| e.to_string())?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    temp.write_all(
        serde_json::to_string(&state)
            .map_err(|e| e.to_string())?
            .as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    temp.persist(destination).map_err(|e| e.to_string())?;
    Ok(())
}

fn safe_path(path: &std::path::Path) -> Result<(), String> {
    #[cfg(test)]
    if crate::panic::test_root().is_some_and(|root| path.starts_with(root)) {
        return Ok(());
    }
    crate::init::safe_path(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_status_failure_does_not_abort_provision() {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        fs::create_dir(root.path().join("mcp-demo.json")).unwrap();
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, _| {
                assert_eq!(name, "workspace-command");
                Ok(serde_json::json!({"success":true,"stdout":"{}"}))
            }));
        });
        assert!(deliver_status("demo").is_err());
        deliver("demo");
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
    #[test]
    fn start_delivery_uses_shared_runner_and_persists_only_closed_status() {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = Some(Box::new(|name, value| {
            assert_eq!(name, "workspace-command");
            assert_eq!(value[0], "/usr/bin/incus");
            assert_eq!(value[1][1], "ws-demo");
            assert_eq!(value[1][3], "/usr/bin/python3");
            assert_eq!(value[1][6], "--mcp");
            assert!(value[1][5].as_str().unwrap().contains("O_NOFOLLOW"));
            Ok(serde_json::json!({"success":true,"stdout":"{\"state\":\"ready\"}","stderr":"warning"}))
        })));
        deliver("demo");
        assert_eq!(status("demo"), "ready");
        assert!(provision("../bad").is_err());
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
}
