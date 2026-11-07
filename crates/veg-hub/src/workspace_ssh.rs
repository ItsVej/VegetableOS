//! The hub generates the shared identity; only enrolled mTLS nodes get its private half.
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
    sync::Mutex,
};
use veg_common::workspace_ssh::KeyPair;
const ROOT: &str = "/var/lib/vegetableos-hub";
static LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn key() -> Result<KeyPair, String> {
    load_or_create(Path::new(ROOT))
}
fn load_or_create(root: &Path) -> Result<KeyPair, String> {
    let _lock = LOCK
        .lock()
        .map_err(|_| "workspace SSH key lock unavailable")?;
    let directory = root.join("workspace-ssh");
    if !directory
        .try_exists()
        .map_err(|_| "workspace SSH key unavailable")?
    {
        let temporary = tempfile::Builder::new()
            .prefix(".workspace-ssh-")
            .tempdir_in(root)
            .map_err(|_| "workspace SSH key unavailable")?;
        fs::set_permissions(temporary.path(), fs::Permissions::from_mode(0o700))
            .map_err(|_| "workspace SSH key directory unavailable")?;
        let status = std::process::Command::new("/usr/bin/ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "VegetableOS", "-f"])
            .arg(temporary.path().join("id_ed25519"))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|_| "workspace SSH key generation failed")?;
        if !status.success() {
            return Err("workspace SSH key generation failed".into());
        }
        for name in ["id_ed25519", "id_ed25519.pub"] {
            fs::File::open(temporary.path().join(name))
                .and_then(|file| file.sync_all())
                .map_err(|_| "workspace SSH key persistence failed")?;
        }
        fs::File::open(temporary.path())
            .and_then(|file| file.sync_all())
            .map_err(|_| "workspace SSH key persistence failed")?;
        fs::rename(temporary.path(), &directory)
            .map_err(|_| "workspace SSH key persistence failed")?;
    }
    fs::File::open(root)
        .and_then(|file| file.sync_all())
        .map_err(|_| "workspace SSH key persistence failed")?;
    let owner = rustix::process::geteuid().as_raw();
    let metadata = fs::symlink_metadata(&directory).map_err(|_| "workspace SSH key unavailable")?;
    if !metadata.is_dir() || metadata.uid() != owner || metadata.mode() & 0o777 != 0o700 {
        return Err("unsafe workspace SSH key directory".into());
    }
    for name in ["id_ed25519", "id_ed25519.pub"] {
        let m = fs::symlink_metadata(directory.join(name))
            .map_err(|_| "workspace SSH key unavailable")?;
        if !m.is_file()
            || m.uid() != owner
            || m.nlink() != 1
            || m.len() > 8192
            || m.mode() & 0o022 != 0
            || name == "id_ed25519" && m.mode() & 0o777 != 0o600
        {
            return Err("unsafe workspace SSH key file".into());
        }
    }
    let pair = KeyPair {
        private_key: fs::read_to_string(directory.join("id_ed25519"))
            .map_err(|_| "workspace SSH key unavailable")?,
        public_key: fs::read_to_string(directory.join("id_ed25519.pub"))
            .map_err(|_| "workspace SSH key unavailable")?,
    };
    pair.validate()?;
    Ok(pair)
}

pub(crate) async fn public()
-> Result<axum::Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    tokio::task::spawn_blocking(key)
        .await
        .ok()
        .and_then(Result::ok)
        .map(|pair| axum::Json(serde_json::json!({"public_key":pair.public_key})))
        .ok_or((
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "Workspace SSH key unavailable".into(),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_key_survives_repeated_reads_and_refuses_unsafe_files() {
        let root = tempfile::tempdir().unwrap();
        let first = load_or_create(root.path()).unwrap();
        first.validate().unwrap();
        assert_eq!(
            first.public_key,
            load_or_create(root.path()).unwrap().public_key
        );
        let path = root.path().join("workspace-ssh/id_ed25519");
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink("id_ed25519.pub", path).unwrap();
        assert!(load_or_create(root.path()).is_err());
    }
}
