//! Local installer-to-adoption configuration; no media means no bootstrap listener.
use serde_json::{Value, json};
use std::io::Write;
use std::{
    fs,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    process::Command,
};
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
/// Seconds bootstrap waits at boot for the first default route.
const UPLINK_WAIT_SECONDS: u32 = 60;
/// Distinct interfaces holding a default route in `/proc/net/route`. One interface with
/// several default routes (for example during a DHCP renewal) is still one uplink.
fn default_interfaces(routes: &str) -> Vec<&str> {
    let mut interfaces = Vec::new();
    for line in routes.lines().skip(1) {
        let p: Vec<_> = line.split_whitespace().collect();
        if p.get(1) == Some(&"00000000") && !interfaces.contains(&p[0]) {
            interfaces.push(p[0]);
        }
    }
    interfaces
}
#[allow(clippy::too_many_lines)] // Root bootstrap validates before changing configuration.
fn bootstrap(state: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if !rustix::process::geteuid().is_root() {
        return Err("bootstrap requires root".into());
    }
    if fs::read_to_string("/etc/vegetableos/role")?.trim() != "hub" {
        return Ok(());
    }
    let hostname = fs::read_to_string("/etc/hostname")?;
    let store = veg_common::authz::Store::open(&state.join("authorization"), hostname.trim())
        .map_err(|e| e.to_string())?;
    if !store.has_owner().map_err(|e| e.to_string())? {
        return Ok(());
    }
    let owner = store.export_owner().map_err(|e| e.to_string())?;
    let media = discovery_identity(state)?;
    if let Some(pin) = media.get("owner_passkey").filter(|v| !v.is_null()) {
        let pin = serde_json::from_value(pin.clone())?;
        store
            .matches_bootstrap_media(&pin)
            .map_err(|e| e.to_string())?;
    }
    // network-online.target can be reached before Wi-Fi has its default route.
    let mut routes = fs::read_to_string("/proc/net/route")?;
    for _ in 0..UPLINK_WAIT_SECONDS {
        if !default_interfaces(&routes).is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        routes = fs::read_to_string("/proc/net/route")?;
    }
    let fence_missing = !Command::new("/usr/sbin/nft")
        .args(["list", "table", "inet", "veg_adoption"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?
        .success();
    let listening = service_active("vegetableos-adoption.socket");
    let interfaces = default_interfaces(&routes);
    match interfaces.len() {
        // The network of a working hub is away. A restart when it returns would help nobody.
        0 if listening && !fence_missing => return Ok(()),
        0 => return Err("no physical LAN uplink with a default route yet".into()),
        1 => {}
        _ => return Err("ambiguous physical LAN uplink".into()),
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
    let old = fs::read(state.join("adoption.json")).unwrap_or_default();
    // Every restart signs the owner out and interrupts an update.
    let restart = fence_missing || !listening || !same_setup(&old, &config);
    temp.persist(state.join("adoption.json"))?;
    fs::File::open(state)?.sync_all()?;
    // Publish only the public identity for the unprivileged LAN advertiser.
    let public_dir = Path::new("/etc/vegetableos");
    let mut public = tempfile::NamedTempFile::new_in(public_dir)?;
    public.write_all(
        serde_json::to_string(
            &json!({"fleet_id":media["fleet_id"],"hub_public_key":media["hub_public_key"]}),
        )?
        .as_bytes(),
    )?;
    public
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))?;
    public.as_file().sync_all()?;
    public.persist(public_dir.join("fleet-public.json"))?;
    fs::File::open(public_dir)?.sync_all()?;
    if !Command::new("/usr/bin/systemctl")
        .args(["--no-block", "start", "vegetableos-fleet-discovery.service"])
        .status()?
        .success()
    {
        return Err("hub discovery startup failed".into());
    }
    if restart
        && !Command::new("/usr/bin/systemctl")
            .arg("daemon-reload")
            .status()?
            .success()
    {
        return Err("adoption socket generation failed".into());
    }
    if restart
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

/// The owner's record also counts how often the passkey was used, which changes nothing here.
fn same_setup(old: &[u8], new: &Value) -> bool {
    let owner = |config: &mut Value| {
        serde_json::from_value::<veg_common::authz::Owner>(config["owner"].take()).ok()
    };
    let (Ok(mut old), mut new) = (serde_json::from_slice::<Value>(old), new.clone()) else {
        return false;
    };
    match (owner(&mut old), owner(&mut new)) {
        (Some(a), Some(b)) => a.same_passkey(&b) && old == new,
        _ => false,
    }
}
fn service_active(unit: &str) -> bool {
    Command::new("/usr/bin/systemctl")
        .args(["is-active", "--quiet", unit])
        .status()
        .is_ok_and(|s| s.success())
}

/// Generic hubs need discovery too, but never synthesize a media join credential.
pub(crate) fn discovery_identity(state: &Path) -> Result<Value, Box<dyn std::error::Error>> {
    let media = state.join("fleet.json");
    let path = if media.exists() {
        media
    } else {
        state.join("discovery.json")
    };
    if !path.exists() {
        let secret_path = state.join("hub-identity.pkcs8");
        if !secret_path.exists() {
            let (key, _) = veg_common::identity::generate()?;
            let mut secret = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&secret_path)?;
            secret.write_all(key.as_bytes())?;
            secret.sync_all()?;
        }
        let meta = fs::symlink_metadata(&secret_path)?;
        if !meta.is_file()
            || meta.uid() != rustix::process::geteuid().as_raw()
            || meta.mode() & 0o777 != 0o600
        {
            return Err("unsafe discovery identity".into());
        }
        let key = zeroize::Zeroizing::new(fs::read_to_string(secret_path)?);
        let public = veg_common::identity::public_key(key.trim())?;
        let uuid = fs::read_to_string("/proc/sys/kernel/random/uuid")?;
        let value = json!({"fleet_id":uuid.trim(), "hub_public_key":public});
        let mut file = tempfile::NamedTempFile::new_in(state)?;
        file.write_all(serde_json::to_string(&value)?.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist_noclobber(&path)?;
        fs::File::open(state)?.sync_all()?;
    }
    let meta = fs::symlink_metadata(&path)?;
    if !meta.is_file()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o777 != 0o600
    {
        return Err("unsafe discovery state".into());
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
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
    fn default_interfaces_are_distinct() {
        let header = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\n";
        assert!(default_interfaces(header).is_empty());
        let one = format!(
            "{header}wlp59s0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\nwlp59s0\t00000000\t0101A8C0\t0003\t0\t0\t20600\t00000000\nwlp59s0\t0001A8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\n"
        );
        assert_eq!(default_interfaces(&one), ["wlp59s0"]);
        let two = format!("{one}enp0s31f6\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\n");
        assert_eq!(default_interfaces(&two), ["wlp59s0", "enp0s31f6"]);
    }
    #[test]
    fn generic_discovery_identity_is_stable_without_a_join_credential() {
        let dir = tempfile::tempdir().unwrap();
        let first = discovery_identity(dir.path()).unwrap();
        assert_eq!(discovery_identity(dir.path()).unwrap(), first);
        assert!(veg_common::validation::valid_uuid(
            first["fleet_id"].as_str().unwrap()
        ));
        assert!(first.get("verifier").is_none());
        assert!(!dir.path().join("fleet.json").exists());
    }
    #[test]
    fn failed_bootstrap_removes_stale_config() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("adoption.json"), "{}").unwrap();
        assert!(cleanup_on_failure(dir.path(), || Err("no LAN uplink".into())).is_err());
        assert!(!dir.path().join("adoption.json").exists());
    }
    #[test]
    fn using_the_passkey_does_not_restart_the_hub() {
        let vector: Value =
            serde_json::from_str(include_str!("../../veg-common/fixtures/adoption-v1.json"))
                .unwrap();
        let config = json!({"owner":vector["owner"],"listen":"192.0.2.1:443","interface":"eth0"});
        let old = |change: fn(&mut Value)| {
            let mut old = config.clone();
            change(&mut old);
            old.to_string()
        };
        assert!(same_setup(old(|_| ()).as_bytes(), &config));
        // Synced passkeys always report zero, but a security key counts.
        assert!(same_setup(
            old(|v| v["owner"]["credential"]["counter"] = json!(41)).as_bytes(),
            &config
        ));
        for change in [
            |v: &mut Value| v["listen"] = json!("192.0.2.2:443"),
            |v: &mut Value| v["owner"]["origin"] = json!("https://other.example"),
            |v: &mut Value| v["owner"]["credential"]["cred_id"] = json!("AAAA"),
            |v: &mut Value| v["owner"] = Value::Null,
        ] {
            assert!(!same_setup(old(change).as_bytes(), &config));
        }
        assert!(!same_setup(b"", &config));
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
