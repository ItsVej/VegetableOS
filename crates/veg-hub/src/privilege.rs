//! Fixed root startup preparation. The serving process never opens node private state.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};
#[derive(Serialize, Deserialize)]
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
    fs::File::open(public)?.sync_all()?;
    Ok(())
}
pub(crate) fn serving() -> Result<veg_common::tls::ServingTls, Box<dyn std::error::Error>> {
    let dir = std::env::var_os("CREDENTIALS_DIRECTORY").ok_or("missing systemd credentials")?;
    let v: Serving = serde_json::from_slice(&fs::read(Path::new(&dir).join("serving"))?)?;
    Ok(veg_common::tls::ServingTls {
        node_id: v.node_id,
        ca: v.ca,
        server: v.server,
        server_key: v.server_key,
        client: v.client,
    })
}
