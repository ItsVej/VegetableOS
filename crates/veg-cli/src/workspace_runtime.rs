//! Owner-side, pinned runtime delivery. The guest never downloads third-party code.
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Seek},
    path::Path,
    process::Command,
};

const URL: &str =
    "https://github.com/pingdotgg/t3code/releases/download/v0.1.6/t3-0.1.6-linux-x64.tar.gz";
const SHA256: &str = "7cf31da90dee41f524dd5b679ebb6d404637ca5d9dc6fd8bc019511d57bb77e6";
const READY: &str = r#"test -x "$HOME/.t3/runtime/versions/0.1.6/t3" && test "$(cat "$HOME/.t3/runtime/versions/0.1.6/.install-complete" 2>/dev/null)" = 0.1.6"#;
const INSTALL: &str = r#"set -eu
[ "$(uname -sm)" = 'Linux x86_64' ] || { echo 'T3 runtime requires Linux x86_64' >&2; exit 1; }
base="$HOME/.t3/runtime/versions"
dest="$base/0.1.6"
ready() { [ -x "$dest/t3" ] && [ "$(cat "$dest/.install-complete" 2>/dev/null)" = '0.1.6' ]; }
if ready; then exit 0; fi
mkdir -p "$base"
lock="$base/.0.1.6.install.lock"
(set -C; printf '%s\n' "$$" > "$lock") 2>/dev/null || { echo "T3 runtime install lock: $lock. If no installation is running, remove this stale lock and retry." >&2; exit 1; }
trap 'rm -f "$lock"' EXIT HUP INT TERM
if ready; then exit 0; fi
# Do not replace a partial or owner-managed installation silently.
[ ! -e "$dest" ] || { echo 'Incomplete T3 runtime exists; move it aside and retry' >&2; exit 1; }
stage=$(mktemp -d "$base/.vegetableos-XXXXXX")
trap 'rm -rf "$stage"; rm -f "$lock"' EXIT HUP INT TERM
tar -xzf - -C "$stage" --strip-components=1
"$stage/t3" --version >/dev/null
printf '0.1.6\n' > "$stage/.install-complete"
mv -T "$stage" "$dest"
"#;

fn verify(mut input: impl Read) -> Result<(), String> {
    let mut digest = Sha256::new();
    let mut buffer = [0; 8192];
    loop {
        let count = input.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    if format!("{:x}", digest.finalize()) != SHA256 {
        return Err("T3 runtime checksum mismatch; nothing was sent to the guest".into());
    }
    Ok(())
}

fn remote_command(script: &str) -> String {
    format!("sh -c '{}'", script.replace('\'', "'\\''"))
}

pub fn install(config: &Path, project: &str) -> Result<(), String> {
    eprintln!(
        "If SSH asks to trust a workspace VM key, verify its fingerprint through the trusted node/vsock procedure before accepting it; see docs/runbooks/t3-code.md."
    );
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
    eprintln!("Fetching pinned T3 Code 0.1.6 on this computer (no guest download)…");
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
        std::fs::write(&binary, "#!/bin/sh\nprintf '0.1.6\\n'\n").unwrap();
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
        let dest = home.path().join(".t3/runtime/versions/0.1.6");
        assert_eq!(
            std::fs::read_to_string(dest.join(".install-complete")).unwrap(),
            "0.1.6\n"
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
