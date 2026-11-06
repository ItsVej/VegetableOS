//! Fixed root startup preparation. The serving process never opens node private state.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Serving {
    node_id: String,
    ca: Vec<u8>,
    server: Vec<u8>,
    server_key: Vec<u8>,
    client: Vec<u8>,
}
const PUBLIC: &str = "/var/lib/vegetableos-hub-public";
pub(crate) fn prepare() -> Result<(), Box<dyn std::error::Error>> {
    if !rustix::process::geteuid().is_root() {
        return Err("prepare-state requires root".into());
    }
    if fs::read_to_string("/etc/vegetableos/role")?.trim() != "hub" {
        return Err("hub role required".into());
    }
    let root = Path::new("/var/lib/vegetableos");
    let mut adoption = serde_json::Value::Null;
    let mut verifier = serde_json::json!({});
    if root.join("adoption.json").exists() {
        let bytes = fs::read(root.join("adoption.json"))?;
        adoption = serde_json::from_slice(&bytes)?;
        let installed: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("fleet.json"))?)?;
        let key = zeroize::Zeroizing::new(fs::read_to_string(root.join("hub-identity.pkcs8"))?);
        if installed["fleet_id"] != adoption["fleet_id"]
            || installed["hub_public_key"] != veg_common::identity::public_key(key.trim())?
        {
            return Err("adoption identity mismatch".into());
        }
        verifier =
            serde_json::json!({"fleet_id":installed["fleet_id"],"verifier":installed["verifier"]});
    }
    let hostname = fs::read_to_string("/etc/hostname")?;
    let tls = crate::nodeapi::enroll(root, hostname.trim())?.serving();
    let public = Path::new(PUBLIC);
    if !public.exists() {
        fs::create_dir(public)?;
    }
    let meta = fs::symlink_metadata(public)?;
    if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
        return Err("unsafe hub public directory".into());
    }
    fs::set_permissions(public, fs::Permissions::from_mode(0o755))?;
    for name in ["owner-access.json", "fleet-mcp.json"] {
        let source = Path::new("/etc/vegetableos").join(name);
        match fs::symlink_metadata(&source) {
            Ok(m) => {
                if !m.is_file() || m.uid() != 0 || m.mode() & 0o022 != 0 {
                    return Err("unsafe hub config".into());
                }
                let mut temp = tempfile::NamedTempFile::new_in(public)?;
                temp.write_all(&fs::read(source)?)?;
                temp.as_file()
                    .set_permissions(fs::Permissions::from_mode(0o640))?;
                let group = std::process::Command::new("/usr/bin/id")
                    .args(["-g", "veg-hub"])
                    .output()?;
                if !group.status.success() {
                    return Err("hub group missing".into());
                }
                let gid = std::str::from_utf8(&group.stdout)?.trim().parse()?;
                std::os::unix::fs::fchown(temp.as_file(), Some(0), Some(gid))?;
                temp.as_file().sync_all()?;
                temp.persist(public.join(name))?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let _ = fs::remove_file(public.join(name));
            }
            Err(e) => return Err(e.into()),
        }
    }
    if root.join("authorization/owner.sqlite3").exists() {
        let status = std::process::Command::new("/usr/bin/veg-node")
            .args(["approve", "sync-owner"])
            .status()?;
        if !status.success() {
            return Err("owner pin publication failed".into());
        }
    }
    let material = Serving {
        node_id: tls.node_id.clone(),
        ca: tls.ca.clone(),
        server: tls.server.clone(),
        server_key: tls.server_key.clone(),
        client: tls.client.clone(),
    };
    // systemd LoadCredential gives only this leaf key to the unprivileged process.
    let mut temp = tempfile::NamedTempFile::new_in(public)?;
    temp.write_all(&serde_json::to_vec(&material)?)?;
    temp.as_file().sync_all()?;
    temp.persist(public.join("serving.json"))?;
    let mut temp = tempfile::NamedTempFile::new_in(public)?;
    temp.write_all(&serde_json::to_vec(
        &serde_json::json!({"node_id":tls.node_id}),
    )?)?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))?;
    temp.as_file().sync_all()?;
    temp.persist(public.join("identity.json"))?;
    for (name, value) in [("adoption", adoption), ("join-verifier", verifier)] {
        let mut temp = tempfile::NamedTempFile::new_in(public)?;
        temp.write_all(&serde_json::to_vec(&value)?)?;
        temp.as_file().sync_all()?;
        temp.persist(public.join(name))?;
    }
    fs::File::open(public)?.sync_all()?;
    Ok(())
}
pub(crate) fn serving() -> Result<veg_common::tls::ServingTls, Box<dyn std::error::Error>> {
    let dir = std::env::var_os("CREDENTIALS_DIRECTORY").ok_or("missing systemd credentials")?;
    serving_from(Path::new(&dir))
}
fn serving_from(dir: &Path) -> Result<veg_common::tls::ServingTls, Box<dyn std::error::Error>> {
    let v: Serving = serde_json::from_slice(&fs::read(dir.join("serving"))?)?;
    Ok(veg_common::tls::ServingTls {
        node_id: v.node_id,
        ca: v.ca,
        server: v.server,
        server_key: v.server_key,
        client: v.client,
    })
}

/// The serving process has no filesystem fallback to root secrets.
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn control(verb: &str, body: &serde_json::Value) -> Result<serde_json::Value, String> {
    use std::io::Read;
    let mut socket = std::os::unix::net::UnixStream::connect("/run/vegetableos/node-control.sock")
        .map_err(|e| e.to_string())?;
    socket
        .set_read_timeout(Some(std::time::Duration::from_secs(9)))
        .map_err(|e| e.to_string())?;
    socket
        .set_write_timeout(Some(std::time::Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let args = if body.is_null() {
        vec![verb.to_owned()]
    } else {
        vec![verb.to_owned(), body.to_string()]
    };
    let bytes = serde_json::to_vec(&args).map_err(|e| e.to_string())?;
    if bytes.len() > 1024 * 1024 {
        return Err("control request too large".into());
    }
    socket.write_all(&bytes).map_err(|e| e.to_string())?;
    socket
        .shutdown(std::net::Shutdown::Write)
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    socket
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 1024 * 1024 {
        return Err("control response too large".into());
    }
    let response: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    response
        .get("result")
        .cloned()
        .ok_or_else(|| "control operation refused".into())
}
pub(crate) fn adoption_listener(
    address: std::net::SocketAddr,
) -> Result<tokio::net::TcpListener, Box<dyn std::error::Error>> {
    let fd = rustix::io::dup(std::io::stdin())?;
    let listener = std::net::TcpListener::from(fd);
    if listener.local_addr()? != address || address.port() != 443 {
        return Err("adoption requires the configured activated socket".into());
    }
    listener.set_nonblocking(true)?;
    Ok(tokio::net::TcpListener::from_std(listener)?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn root_keys_are_rejected_by_serving_credential_grammar() {
        let base =
            serde_json::json!({"node_id":"hub","ca":[],"server":[],"server_key":[],"client":[]});
        assert!(serde_json::from_value::<Serving>(base.clone()).is_ok());
        for key in ["ca_key", "identity_key", "hub-identity.pkcs8"] {
            let mut value = base.clone();
            value[key] = serde_json::json!([1, 2, 3]);
            assert!(serde_json::from_value::<Serving>(value).is_err());
        }
        let unit =
            include_str!("../../../image/rootfs/usr/lib/systemd/system/vegetableos-hub.service");
        assert!(!unit.contains("LoadCredential=ca"));
        assert!(!unit.contains("LoadCredential=identity"));
        assert!(unit.contains("CapabilityBoundingSet=\n"));
    }
    #[test]
    fn serving_loader_never_falls_back_to_root_private_keys() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["ca_key", "hub-identity.pkcs8", "tls/local.json"] {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "private material must not be loaded").unwrap();
        }
        assert!(serving_from(dir.path()).is_err());
        fs::write(
            dir.path().join("serving"),
            r#"{"node_id":"hub","ca":[],"server":[],"server_key":[],"client":[],"ca_key":[1]}"#,
        )
        .unwrap();
        assert!(serving_from(dir.path()).is_err());
        fs::write(dir.path().join("serving"), r#"{"node_id":"hub","ca":[],"server":[],"server_key":[],"client":[],"identity_key":"private"}"#).unwrap();
        assert!(serving_from(dir.path()).is_err());
    }
    #[test]
    fn bootstrap_requires_activated_socket() {
        assert!(adoption_listener("127.0.0.1:443".parse().unwrap()).is_err());
    }
}
