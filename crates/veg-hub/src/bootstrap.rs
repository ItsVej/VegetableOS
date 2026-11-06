//! Local installer-to-adoption configuration; no media means no bootstrap listener.
use serde_json::{Value, json};
use std::io::Write;
use std::{fs, os::unix::fs::MetadataExt, path::Path, process::Command};
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let state = Path::new("/var/lib/vegetableos");
    cleanup_on_failure(state, || bootstrap(state))
}
fn cleanup_on_failure(
    state: &Path,
    run: impl FnOnce() -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let result = run();
    if result.is_err() {
        match fs::remove_file(state.join("adoption.json")) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    result
}
#[allow(clippy::too_many_lines)] // Root bootstrap validates before changing configuration.
fn bootstrap(state: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if !state.join("fleet.json").exists() {
        return Ok(());
    }
    if !rustix::process::geteuid().is_root() {
        return Err("bootstrap requires root".into());
    }
    if fs::read_to_string("/etc/vegetableos/role")?.trim() != "hub"
        || !state.join("fleet.json").exists()
    {
        return Ok(());
    }
    let meta = fs::symlink_metadata(state.join("fleet.json"))?;
    if !meta.is_file() || meta.uid() != 0 || meta.mode() & 0o777 != 0o600 {
        return Err("unsafe fleet media state".into());
    }
    let media: Value = serde_json::from_slice(&fs::read(state.join("fleet.json"))?)?;
    let hostname = fs::read_to_string("/etc/hostname")?;
    let store = veg_common::authz::Store::open(&state.join("authorization"), hostname.trim())
        .map_err(|e| e.to_string())?;
    if !store.has_owner().map_err(|e| e.to_string())? {
        return Ok(());
    }
    let owner = store.export_owner().map_err(|e| e.to_string())?;
    if let Some(pin) = media.get("owner_passkey").filter(|v| !v.is_null()) {
        let pin = serde_json::from_value(pin.clone())?;
        store
            .matches_bootstrap_media(&pin)
            .map_err(|e| e.to_string())?;
    }
    let routes = fs::read_to_string("/proc/net/route")?;
    let interfaces: Vec<_> = routes
        .lines()
        .skip(1)
        .filter_map(|line| {
            let p: Vec<_> = line.split_whitespace().collect();
            (p.get(1) == Some(&"00000000")).then(|| p[0])
        })
        .collect();
    if interfaces.len() != 1 {
        return Err("ambiguous physical LAN uplink".into());
    }
    let interface = interfaces[0];
    if !interface
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        || !Path::new("/sys/class/net")
            .join(interface)
            .join("device")
            .exists()
    {
        return Err("adoption requires a physical LAN interface".into());
    }
    let output = Command::new("/usr/sbin/ip")
        .args(["-j", "-4", "address", "show", "dev", interface])
        .output()?;
    if !output.status.success() {
        return Err("LAN address unavailable".into());
    }
    let addresses: Value = serde_json::from_slice(&output.stdout)?;
    let address = addresses[0]["addr_info"]
        .as_array()
        .ok_or("LAN address unavailable")?
        .iter()
        .find(|v| v["scope"] == "global")
        .and_then(|v| v["local"].as_str())
        .ok_or("LAN address unavailable")?;
    let ip: std::net::Ipv4Addr = address.parse()?;
    let keys = fs::read_to_string("/etc/ssh/vegetableos-owner.keys")
        .or_else(|error| {
            if veg_common::owner_user::configured(Path::new("/")).is_none() {
                fs::read_to_string("/var/roothome/.ssh/authorized_keys")
            } else {
                Err(error)
            }
        })?
        .lines()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    veg_common::validation::owner_keys(&keys)?;
    let config = json!({"fleet_id":media["fleet_id"],"owner":owner,"owner_ssh_keys":keys,"owner_username":veg_common::owner_user::configured(Path::new("/")),"listen":format!("{ip}:443"),"interface":interface});
    // nft batches apply atomically; all non-uplink ingress is dropped, including guest bridges.
    let rules = firewall_rules(interface);
    let mut child = Command::new("/usr/sbin/nft")
        .args(["-f", "-"])
        .stdin(std::process::Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or("nft stdin")?
        .write_all(rules.as_bytes())?;
    if !child.wait()?.success() {
        return Err("adoption firewall failed".into());
    }
    let mut temp = tempfile::NamedTempFile::new_in(state)?;
    temp.write_all(&serde_json::to_vec(&config)?)?;
    temp.as_file().sync_all()?;
    let changed = fs::read(state.join("adoption.json")).ok().as_deref()
        != Some(serde_json::to_vec(&config)?.as_slice());
    temp.persist(state.join("adoption.json"))?;
    fs::File::open(state)?.sync_all()?;
    if changed
        && !Command::new("/usr/bin/systemctl")
            .arg("daemon-reload")
            .status()?
            .success()
    {
        return Err("adoption socket generation failed".into());
    }
    if changed
        && !Command::new("/usr/bin/systemctl")
            .args([
                "--no-block",
                "restart",
                "vegetableos-adoption.socket",
                "vegetableos-hub-prepare.service",
                "vegetableos-hub.service",
            ])
            .status()?
            .success()
    {
        return Err("adoption listener restart failed".into());
    }
    Ok(())
}

fn firewall_rules(interface: &str) -> String {
    format!(
        "add table inet veg_adoption\nflush table inet veg_adoption\nadd chain inet veg_adoption input {{ type filter hook input priority -200; policy accept; }}\nadd rule inet veg_adoption input iifname != \"{interface}\" ip daddr != 127.0.0.1 tcp dport {{ 443, 9443 }} drop\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bootstrap_without_media_does_nothing() {
        let dir = tempfile::tempdir().unwrap();
        cleanup_on_failure(dir.path(), || bootstrap(dir.path())).unwrap();
        assert!(!dir.path().join("adoption.json").exists());
    }
    #[test]
    fn failed_bootstrap_removes_stale_config() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("adoption.json"), "{}").unwrap();
        assert!(cleanup_on_failure(dir.path(), || Err("no LAN uplink".into())).is_err());
        assert!(!dir.path().join("adoption.json").exists());
    }
    #[test]
    fn nft_rules_are_exact() {
        assert_eq!(
            firewall_rules("eth0"),
            concat!(
                "add table inet veg_adoption\n",
                "flush table inet veg_adoption\n",
                "add chain inet veg_adoption input { type filter hook input priority -200; policy accept; }\n",
                "add rule inet veg_adoption input iifname != \"eth0\" ip daddr != 127.0.0.1 tcp dport { 443, 9443 } drop\n"
            )
        );
    }
}
