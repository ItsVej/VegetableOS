//! Owner-side, pinned runtime delivery. The guest never downloads third-party code.
use std::{io::Seek, path::Path, process::Command};
use veg_common::t3_runtime::{INSTALL, READY, URL, verify};

fn remote_command(script: &str) -> String {
    format!("sh -c '{}'", script.replace('\'', "'\\''"))
}

pub fn install(config: &Path, project: &str) -> Result<(), String> {
    let ready = Command::new("ssh")
        .arg("-F")
        .arg(config)
        .args([
            "-o",
            "ForwardAgent=no",
            &format!("veg-workspace-{project}"),
            &remote_command(READY),
        ])
        .status()
        .map_err(|e| e.to_string())?;
    if ready.success() {
        return Ok(());
    }
    if ready.code() != Some(1) {
        return Err(
            "Cannot check the workspace T3 runtime over SSH; verify the connection and retry"
                .into(),
        );
    }
    let archive = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
    eprintln!(
        "Fetching pinned T3 Code {} on this computer (no guest download)…",
        veg_common::t3_runtime::VERSION
    );
    let status = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "30",
            "--max-time",
            "600",
            "--output",
        ])
        .arg(archive.path())
        .arg(URL)
        .status()
        .map_err(|e| format!("cannot download T3 runtime with curl: {e}"))?;
    if !status.success() {
        return Err("T3 runtime download failed; SSH config saved, rerun --write to retry".into());
    }
    let mut verified = archive.reopen().map_err(|e| e.to_string())?;
    verify(&mut verified)?;
    verified.rewind().map_err(|e| e.to_string())?;
    // The remote command is constant; neither names nor local paths enter a shell.
    let command = remote_command(INSTALL);
    let status = Command::new("ssh")
        .arg("-F")
        .arg(config)
        .args([
            "-o",
            "ForwardAgent=no",
            &format!("veg-workspace-{project}"),
            &command,
        ])
        .stdin(verified)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(
            "T3 runtime transfer/install failed; SSH config saved, rerun --write to retry".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installs_upstream_cache_layout_and_reuses_without_network() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let source = home.path().join("release");
        std::fs::create_dir(&source).unwrap();
        let binary = source.join("t3");
        std::fs::write(&binary, "#!/bin/sh\nprintf '0.1.11\\n'\n").unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        let archive = home.path().join("release.tar.gz");
        assert!(
            Command::new("tar")
                .arg("-czf")
                .arg(&archive)
                .arg("-C")
                .arg(home.path())
                .arg("release")
                .status()
                .unwrap()
                .success()
        );
        let run = || {
            Command::new("sh")
                .args(["-c", &remote_command(INSTALL)])
                .env("HOME", home.path())
                .stdin(std::fs::File::open(&archive).unwrap())
                .status()
                .unwrap()
        };
        assert!(run().success());
        let dest = home.path().join(".t3/runtime/versions/0.1.11");
        assert_eq!(
            std::fs::read_to_string(dest.join(".install-complete")).unwrap(),
            "0.1.11\n"
        );
        std::fs::write(dest.join("owner-state"), "keep").unwrap();
        assert!(run().success());
        assert_eq!(
            std::fs::read_to_string(dest.join("owner-state")).unwrap(),
            "keep"
        );
        std::fs::remove_file(dest.join(".install-complete")).unwrap();
        assert!(!run().success());
        assert!(dest.join("owner-state").exists());
    }

    #[test]
    fn corrupt_artifact_is_never_delivered() {
        assert!(
            verify(&b"wrong archive"[..])
                .unwrap_err()
                .contains("nothing was sent")
        );
        assert!(INSTALL.contains(".install-complete"));
        assert!(!INSTALL.contains("curl"));
        assert!(!INSTALL.contains("wget"));
    }
}
