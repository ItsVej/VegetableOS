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
// Route absence/ambiguity is transient; an unsafe selected uplink is fatal.
pub(crate) fn lan_interface() -> Result<Option<String>, String> {
    let routes = fs::read_to_string("/proc/net/route").map_err(|_| "LAN route unavailable")?;
    select_lan_interface(&routes, |iface| {
        Path::new(&format!("/sys/class/net/{iface}/bridge")).exists()
    })
}
fn select_lan_interface(
    routes: &str,
    is_bridge: impl FnOnce(&str) -> bool,
) -> Result<Option<String>, String> {
    let Some(iface) = default_interface(routes) else {
        return Ok(None);
    };
    if iface == "lo" || is_bridge(iface) {
        return Err("default route must use a LAN uplink, not a bridge or loopback".into());
    }
    Ok(Some(iface.to_owned()))
}
fn wait_for_lan_interface(
    mut read: impl FnMut() -> Result<Option<String>, String>,
    mut wait: impl FnMut(),
) -> Result<String, String> {
    loop {
        if let Some(iface) = read()? {
            return Ok(iface);
        }
        wait();
    }
}
// Never join guest bridge multicast, including while waiting for a LAN route.
pub(crate) fn lan_daemon(iface: &str) -> Result<ServiceDaemon, String> {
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
    let iface = lan_interface()?.ok_or("LAN default route unavailable or ambiguous")?;
    let daemon = lan_daemon(&iface)?;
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
/// Missing public state, unsafe uplinks or daemon errors terminate the service.
/// Absent/ambiguous default routes are polled each second without advertising.
pub fn serve() -> Result<(), String> {
    let state = public_state()?;
    let iface = wait_for_lan_interface(lan_interface, || {
        std::thread::sleep(Duration::from_secs(1));
    })?;
    let daemon = lan_daemon(&iface)?;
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

/// Where the hub is, when this machine runs inside another PC and hears no announcements. That PC
/// writes it at every start. Like an announcement it is only a hint: TLS authenticates the hub.
const HINT: &str = "/run/vegetableos/hub-hint";
pub(crate) fn hinted_hub() -> Option<std::net::Ipv4Addr> {
    fs::read_to_string(HINT).ok()?.trim().parse().ok()
}
/// Whether this machine runs inside a PC that its owner keeps using, and that sleeps when they do.
#[must_use]
pub fn inside_a_pc() -> bool {
    Path::new(HINT).exists()
}

/// Resolve candidate hub addresses on the physical uplink; TLS authenticates them.
/// # Errors
/// Missing or ambiguous discovery fails closed.
pub fn hub_addresses(fleet: &str) -> Result<Vec<std::net::SocketAddr>, String> {
    if let Some(hub) = hinted_hub() {
        return Ok(vec![(hub, 9443).into()]);
    }
    let iface = lan_interface()?.ok_or("no LAN uplink")?;
    let daemon = lan_daemon(&iface)?;
    let result = if fleet.is_empty() {
        crate::adopt::fleet::discover_telemetry(&daemon, Duration::from_secs(4))
    } else {
        crate::adopt::fleet::discover(&daemon, fleet, Duration::from_secs(4))
    }
    .map_err(str::to_owned);
    let _ = daemon.shutdown();
    result.map(|v| {
        v.into_iter()
            .map(|mut a| {
                a.set_port(9443);
                a
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const ROUTE_HEADER: &str = "Iface Destination Gateway Flags RefCnt Use Metric Mask\n";
    const LAN_ROUTE: &str = "eth0 00000000 0100000A 0003 0 0 100 00000000\n";

    // Exercise serve's polling barrier with a changing route source. Nothing can
    // reach daemon creation/advertisement until the barrier returns an uplink.
    fn delayed_route(initial: &str) {
        use std::sync::{Mutex, mpsc};
        let routes = Mutex::new(initial.to_owned());
        let (waiting_tx, waiting_rx) = mpsc::channel();
        let (advertise_tx, advertise_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut first_wait = Some(waiting_tx);
                let result = wait_for_lan_interface(
                    || select_lan_interface(&routes.lock().unwrap(), |_| false),
                    || {
                        if let Some(tx) = first_wait.take() {
                            tx.send(()).unwrap();
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    },
                );
                advertise_tx.send(result).unwrap();
            });
            waiting_rx.recv_timeout(Duration::from_secs(1)).unwrap();
            std::thread::sleep(Duration::from_millis(20));
            assert!(matches!(
                advertise_rx.try_recv(),
                Err(mpsc::TryRecvError::Empty)
            ));
            *routes.lock().unwrap() = format!("{ROUTE_HEADER}{LAN_ROUTE}");
            assert_eq!(
                advertise_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
                Ok("eth0".to_owned())
            );
        });
    }
    #[test]
    fn discovery_waits_without_exiting_or_advertising_until_route_appears() {
        delayed_route(ROUTE_HEADER);
    }
    #[test]
    fn discovery_waits_until_ambiguous_routes_resolve() {
        delayed_route(&format!(
            "{ROUTE_HEADER}{LAN_ROUTE}eth1 00000000 0100000A 0003 0 0 100 00000000\n"
        ));
    }
    #[test]
    fn bridge_and_loopback_fail_immediately_without_waiting() {
        for iface in ["incusbr0", "lo"] {
            let routes = format!("{ROUTE_HEADER}{iface} 00000000 0100000A 0003 0 0 100 00000000\n");
            let result = wait_for_lan_interface(
                || select_lan_interface(&routes, |name| name == "incusbr0"),
                || panic!("unsafe uplink must fail immediately"),
            );
            assert!(result.unwrap_err().contains("not a bridge or loopback"));
        }
    }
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
