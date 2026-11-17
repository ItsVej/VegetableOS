//! Provision the founder-approved shared SSH identity into every workspace.
use serde_json::json;
use std::{fs, path::Path};
use veg_common::workspace_ssh::KeyPair;
const CACHE: &str = "/var/lib/vegetableos/workspace-ssh.json";
fn key() -> Result<KeyPair, String> {
    let path = Path::new(CACHE);
    crate::init::safe_path(path.parent().ok_or("workspace SSH store")?)?;
    let pair: KeyPair = match fs::symlink_metadata(path) {
        Ok(metadata) => {
            use std::os::unix::fs::MetadataExt;
            if !metadata.is_file()
                || metadata.uid() != 0
                || metadata.mode() & 0o777 != 0o600
                || metadata.nlink() != 1
                || metadata.len() > 16384
            {
                return Err("unsafe workspace SSH key cache".into());
            }
            serde_json::from_slice(&fs::read(path).map_err(|_| "workspace SSH key unavailable")?)
                .map_err(|_| "invalid workspace SSH key cache")?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let pair: KeyPair = serde_json::from_value(crate::telemetry::workspace_ssh_key()?)
                .map_err(|_| "workspace SSH key unavailable from hub")?;
            pair.validate()?;
            let encoded = zeroize::Zeroizing::new(
                serde_json::to_string(&pair).map_err(|_| "workspace SSH key encoding failed")?,
            );
            crate::init::write_changed(path, &encoded, 0o600, false)?;
            pair
        }
        Err(_) => return Err("workspace SSH key cache unavailable".into()),
    };
    pair.validate()?;
    Ok(pair)
}
/// The fleet workspace identity's public half, authorized by every workspace sshd.
pub(crate) fn public_key() -> Result<String, String> {
    Ok(key()?.public_key.clone())
}
pub(crate) fn provision(project: &str) -> Result<(), String> {
    crate::workspace::validate_name(project)?;
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("workspace-ssh-provision", json!(project)) {
        return result.map(|_| ());
    }
    let pair = key()?;
    let payload = zeroize::Zeroizing::new(
        json!({
            "private_key":pair.private_key,"public_key":pair.public_key,
            "proxy":include_str!("../../../templates/ubuntu-26.04/ssh-connect.py"),
            "known_hosts":include_str!("../../../templates/ubuntu-26.04/github_known_hosts"),
        })
        .to_string(),
    );
    crate::workspace::command_status(
        "/usr/bin/incus",
        &[
            "exec",
            &format!("ws-{project}"),
            "--",
            "/usr/bin/python3",
            "-I",
            "-c",
            include_str!("../../../templates/ubuntu-26.04/workspace-ssh.py"),
        ],
        Some(&payload),
    )
    .map_err(|_| "workspace SSH key installation failed")?;
    Ok(())
}
