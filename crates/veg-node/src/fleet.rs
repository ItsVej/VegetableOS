//! LAN discovery is only a duplicate-hub safety check, never an authority.
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::{
    fs,
    io::Read,
    os::unix::fs::MetadataExt,
    path::Path,
    time::{Duration, Instant},
};
use veg_common::{identity, validation::valid_uuid};

pub const SERVICE: &str = "_veg._tcp.local.";
pub const DUPLICATE: &str = "another hub answers for this fleet ID; tunnel refused";
const PUBLIC: &str = "/etc/vegetableos/fleet-public.json";
const STATE: &str = "/var/lib/vegetableos/fleet.json";

/// A fresh challenge can be consumed once, including on a failed verification.
#[derive(Debug)]
pub struct HubChallenge {
    message: Vec<u8>,
}
impl HubChallenge {
    /// # Errors
    /// Rejects invalid fleet IDs and unavailable entropy.
    pub fn new(fleet_id: &str) -> Result<Self, &'static str> {
        if !valid_uuid(fleet_id) {
            return Err("invalid fleet ID");
        }
        let nonce = identity::random_hex(32)?;
        Ok(Self {
            message: format!(
                "VegetableOS hub identity v1\0{fleet_id}\0{}",
                nonce.as_str()
            )
            .into_bytes(),
        })
    }
    #[must_use]
    pub fn message(&self) -> &[u8] {
        &self.message
    }
    /// # Errors
    /// A join credential holder without the pinned private identity is rejected.
    pub fn verify(self, pinned_public_key: &str, signature: &[u8]) -> Result<(), &'static str> {
        identity::verify(pinned_public_key, &self.message, signature)
    }
}
/// Advertise no secrets: fleet ID, hub role, public identity, unique boot instance.
/// The returned daemon owns the advertisement and must remain alive.
/// # Errors
/// Discovery startup or registration failure is fatal.
pub fn advertise(
    daemon: &ServiceDaemon,
    fleet_id: &str,
    public: &str,
    instance: &str,
) -> Result<(), String> {
    if !valid_uuid(fleet_id)
        || !veg_common::install_config::fleet::valid_hex(public, 32)
        || !valid_uuid(instance)
    {
        return Err("invalid hub discovery identifiers".into());
    }
    let info = ServiceInfo::new(
        SERVICE,
        instance,
        &format!("veg-{instance}.local."),
        "",
        443,
        [
            ("fleet", fleet_id),
            ("role", "hub"),
            ("identity", public),
            ("boot", instance),
        ]
        .as_slice(),
    )
    .map_err(|_| "cannot create hub advertisement")?
    .enable_addr_auto();
    daemon
        .register(info)
        .map_err(|_| "cannot register hub advertisement".into())
}
/// Refuse if any other boot instance answers for this fleet, even with the SAME
/// public key (cloned media). mDNS spoofing can cause refusal, never approval.
/// # Errors
/// Discovery failures and duplicate answers stop tunnel activation.
pub fn preflight(
    daemon: &ServiceDaemon,
    fleet_id: &str,
    own_boot: &str,
    timeout: Duration,
) -> Result<(), String> {
    if !valid_uuid(fleet_id) || !valid_uuid(own_boot) {
        return Err("invalid fleet discovery state".into());
    }
    let monitor = daemon
        .monitor()
        .map_err(|_| "hub discovery monitor failed")?;
    let events = daemon
        .browse(SERVICE)
        .map_err(|_| "hub discovery browse failed")?;
    let deadline = Instant::now() + timeout;
    let result = (|| {
        while Instant::now() < deadline {
            if let Ok(mdns_sd::DaemonEvent::Error(_)) = monitor.try_recv() {
                return Err("hub discovery failed; tunnel refused".into());
            }
            if let Ok(ServiceEvent::ServiceResolved(info)) =
                events.recv_timeout(Duration::from_millis(100))
                && info.get_property_val_str("fleet") == Some(fleet_id)
                && info.get_property_val_str("role") == Some("hub")
                && info.get_property_val_str("boot") != Some(own_boot)
            {
                return Err(DUPLICATE.into());
            }
        }
        Ok(())
    })();
    daemon
        .stop_browse(SERVICE)
        .map_err(|_| "hub discovery stop failed")?;
    result
}
fn public_state() -> Result<serde_json::Value, String> {
    let path = Path::new(PUBLIC);
    for p in path.ancestors() {
        let m = fs::symlink_metadata(p).map_err(|_| "missing or unsafe fleet state")?;
        if m.is_symlink() || m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err("unsafe fleet state".into());
        }
    }
    if fs::metadata(path).map_err(|_| "fleet state")?.mode() & 0o777 != 0o644 {
        return Err("fleet public state must be root-owned 0644".into());
    }
    let mut text = zeroize::Zeroizing::new(String::new());
    fs::File::open(path)
        .map_err(|_| "fleet state")?
        .take(16385)
        .read_to_string(&mut text)
        .map_err(|_| "fleet state")?;
    if text.len() > 16384 {
        return Err("oversized fleet state".into());
    }
    serde_json::from_str(&text).map_err(|_| "invalid fleet state".into())
}
// Fail closed without a single LAN uplink. Never join guest bridge multicast.
fn lan_daemon() -> Result<ServiceDaemon, String> {
    let routes = fs::read_to_string("/proc/net/route").map_err(|_| "LAN route unavailable")?;
    let iface = default_interface(&routes).ok_or("LAN default route unavailable or ambiguous")?;
    if Path::new(&format!("/sys/class/net/{iface}/bridge")).exists() || iface == "lo" {
        return Err("default route must use a LAN uplink, not a bridge".into());
    }
    let daemon = ServiceDaemon::new().map_err(|_| "hub discovery unavailable")?;
    daemon
        .disable_interface(mdns_sd::IfKind::All)
        .map_err(|_| "cannot restrict discovery")?;
    daemon
        .enable_interface(iface)
        .map_err(|_| "cannot enable LAN discovery")?;
    Ok(daemon)
}
fn default_interface(routes: &str) -> Option<&str> {
    let mut defaults = routes
        .lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            if fields.len() < 8
                || fields[1] != "00000000"
                || fields[7] != "00000000"
                || u32::from_str_radix(fields[3], 16).ok()? & 1 == 0
            {
                return None;
            }
            Some((fields[6].parse::<u32>().ok()?, fields[0]))
        })
        .collect::<Vec<_>>();
    defaults.sort_unstable();
    let (metric, iface) = *defaults.first()?;
    if defaults.iter().any(|(m, i)| *m == metric && *i != iface) {
        return None;
    }
    Some(iface)
}
fn boot_id() -> Result<String, String> {
    fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .map(|s| s.trim().to_owned())
        .map_err(|_| "boot identity unavailable".into())
}
/// Called by the existing `ExecStartPre` credential check, after Access ack checks.
/// # Errors
/// A configured fleet hub must pass LAN duplicate detection on each tunnel start.
pub fn check_tunnel() -> Result<(), String> {
    if !Path::new(STATE)
        .try_exists()
        .map_err(|_| "fleet state unavailable")?
    {
        return Ok(());
    }
    let state = public_state()?;
    let fleet = state["fleet_id"].as_str().ok_or("missing fleet ID")?;
    let daemon = lan_daemon()?;
    let result = preflight(&daemon, fleet, &boot_id()?, Duration::from_secs(4));
    let shutdown = daemon
        .shutdown()
        .map_err(|_| "hub discovery shutdown failed")?;
    shutdown
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| "hub discovery shutdown failed")?;
    result
}
/// Long-running advertisement used by the installed hub service.
/// # Errors
/// Missing public state or daemon errors terminate the service.
pub fn serve() -> Result<(), String> {
    let state = public_state()?;
    let daemon = lan_daemon()?;
    advertise(
        &daemon,
        state["fleet_id"].as_str().ok_or("missing fleet ID")?,
        state["hub_public_key"]
            .as_str()
            .ok_or("missing hub identity")?,
        &boot_id()?,
    )?;
    let events = daemon
        .monitor()
        .map_err(|_| "hub discovery monitor failed")?;
    loop {
        match events.recv() {
            Ok(mdns_sd::DaemonEvent::Error(_)) | Err(_) => {
                return Err("hub discovery stopped".into());
            }
            Ok(_) => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_default_lan_uplink_is_selected() {
        assert_eq!(
            default_interface(
                "Iface Destination Gateway Flags RefCnt Use Metric Mask\neth0 00000000 0100000A 0003 0 0 100 00000000\nincusbr0 0000010A 00000000 0001 0 0 0 00FFFFFF"
            ),
            Some("eth0")
        );
        assert_eq!(
            default_interface("Iface Destination\nincusbr0 0000010A"),
            None
        );
    }
}
