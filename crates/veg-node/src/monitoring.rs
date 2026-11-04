//! Read host counters and the fixed local Incus socket; no guest listener.
use std::{collections::BTreeMap, fs, io::Read, process::Command};
use veg_common::monitoring::{Metrics, Sample};
fn read(path: &str) -> Result<String, String> {
    let mut text = String::new();
    fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(1_048_577)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() > 1_048_576 {
        return Err("oversized collector input".into());
    }
    Ok(text)
}
pub(crate) fn psi(text: &str) -> Result<f64, String> {
    let line = text
        .lines()
        .find(|l| l.starts_with("some "))
        .ok_or("missing PSI some")?;
    let value = line
        .split_whitespace()
        .find_map(|s| s.strip_prefix("avg10="))
        .ok_or("missing PSI avg10")?;
    let n: f64 = value.parse().map_err(|_| "invalid PSI")?;
    if !n.is_finite() || !(0.0..=100.0).contains(&n) {
        return Err("invalid PSI".into());
    }
    Ok(n)
}
fn number(text: &str) -> Result<f64, String> {
    text.trim().parse().map_err(|_| "invalid counter".into())
}
pub(crate) fn lvm(text: &str) -> Result<(f64, f64), String> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let rows = value["report"][0]["lv"]
        .as_array()
        .ok_or("missing LVM report")?;
    let pools: Vec<_> = rows
        .iter()
        .filter(|v| {
            v["lv_name"]
                .as_str()
                .is_some_and(|s| s.trim() == "IncusThinPool")
        })
        .collect();
    if pools.len() != 1 {
        return Err("ambiguous LVM pool".into());
    }
    let parse = |key: &str| number(pools[0][key].as_str().ok_or("missing LVM counter")?);
    let (data, meta) = (parse("data_percent")?, parse("metadata_percent")?);
    crate::admission::evaluate(data, meta)?;
    Ok((data, meta))
}
/// Parse quoted `OpenMetrics` labels, including commas, equals and escaped quotes.
/// Arbitrary device labels are validated but never copied into the sample.
fn labels(mut text: &str) -> Option<BTreeMap<&str, String>> {
    let mut map = BTreeMap::new();
    while !text.is_empty() {
        let (key, rest) = text.trim_start().split_once('=')?;
        let key = key.trim();
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        let rest = rest.trim_start().strip_prefix('"')?;
        let mut value = String::new();
        let mut chars = rest.char_indices();
        let end = loop {
            let (i, ch) = chars.next()?;
            match ch {
                '"' => break i + 1,
                '\\' => value.push(match chars.next()?.1 {
                    '\\' => '\\',
                    '"' => '"',
                    'n' => '\n',
                    _ => return None,
                }),
                '\n' => return None,
                _ => value.push(ch),
            }
        };
        if map.insert(key, value).is_some() {
            return None;
        }
        text = rest[end..].trim_start();
        if !text.is_empty() {
            text = text.strip_prefix(',')?.trim_start();
            if text.is_empty() {
                return None;
            }
        }
    }
    Some(map)
}
/// Bad lines are isolated; finite guest counters and sums saturate at the wire bound.
pub(crate) fn openmetrics(text: &str) -> Result<BTreeMap<String, Metrics>, String> {
    if text.len() > 1_048_576 {
        return Err("oversized OpenMetrics".into());
    }
    let mut result = BTreeMap::<String, Metrics>::new();
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
    {
        let Some((name, rest)) = line.split_once('{') else {
            continue;
        };
        let key = match name {
            "incus_cpu_seconds_total" => "cpu_seconds",
            "incus_memory_MemTotal_bytes" => "memory_total_bytes",
            "incus_memory_MemAvailable_bytes" => "memory_bytes",
            "incus_network_receive_bytes_total" => "network_received_bytes",
            "incus_network_transmit_bytes_total" => "network_sent_bytes",
            "incus_disk_read_bytes_total" => "disk_read_bytes",
            "incus_disk_written_bytes_total" => "disk_written_bytes",
            _ => continue,
        };
        let Some((raw, value)) = rest.rsplit_once('}') else {
            continue;
        };
        let Some(map) = labels(raw) else {
            continue;
        };
        if map.get("project").map(String::as_str) != Some("default")
            || map.get("type").map(String::as_str) != Some("virtual-machine")
        {
            continue;
        }
        if name == "incus_cpu_seconds_total"
            && map
                .get("mode")
                .is_some_and(|m| m == "idle" || m == "iowait")
        {
            continue;
        }
        let Some(vm) = map.get("name") else {
            continue;
        };
        if crate::workspace::validate_name(vm).is_err() {
            continue;
        }
        let Some(n) = value
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<f64>().ok())
        else {
            continue;
        };
        if !n.is_finite() || n < 0.0 {
            continue;
        }
        if !result.contains_key(vm) && result.len() >= 32 {
            continue;
        }
        let counter = result
            .entry(vm.clone())
            .or_default()
            .entry(key.into())
            .or_default();
        *counter = (*counter + n.min(1e20)).min(1e20);
    }
    for m in result.values_mut() {
        if let (Some(total), Some(available)) = (
            m.get("memory_total_bytes").copied(),
            m.get("memory_bytes").copied(),
        ) {
            let used = (total - available).max(0.0);
            m.insert("memory_bytes".into(), used);
            if total > 0.0 {
                m.insert(
                    "memory_percent".into(),
                    (used / total * 100.0).clamp(0.0, 100.0),
                );
            }
        }
    }
    Ok(result)
}
/// Count uplink devices only: loopback, Linux bridges and virtual guest links
/// (including Incus veth/tap devices) have no physical `device` in sysfs.
fn host_interface(name: &str) -> bool {
    name != "lo"
        && std::path::Path::new("/sys/class/net")
            .join(name)
            .join("device")
            .exists()
}
fn command(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() || output.stdout.len() > 1_048_576 {
        return Err("collector command failed".into());
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}
fn cpu() -> Result<(f64, f64), String> {
    let stat = read("/proc/stat")?;
    let values = stat
        .lines()
        .next()
        .ok_or("missing cpu")?
        .split_whitespace()
        .skip(1)
        .take(8)
        .map(number)
        .collect::<Result<Vec<_>, _>>()?;
    if values.len() != 8 {
        return Err("missing cpu fields".into());
    }
    Ok((values.iter().sum(), values[3] + values[4]))
}
/// Optional sysfs counters; missing or malformed files never fail host collection.
fn battery_metrics(root: &std::path::Path) -> Metrics {
    let mut metrics = Metrics::new();
    let Ok(entries) = fs::read_dir(root) else {
        return metrics;
    };
    let mut batteries = Vec::new();
    let mut online = false;
    let mut supply_present = false;
    let mut supply_unknown = false;
    for entry in entries.flatten() {
        let path = entry.path();
        let text = |name: &str| {
            fs::read_to_string(path.join(name))
                .ok()
                .map(|s| s.trim().to_owned())
        };
        let kind = text("type");
        if kind.as_deref() == Some("Battery")
            && entry.file_name().to_string_lossy().starts_with("BAT")
        {
            if text("present").as_deref() == Some("0") {
                continue;
            }
            batteries.push((text("capacity"), text("status")));
        } else if kind
            .as_deref()
            .is_some_and(|k| k == "Mains" || k.starts_with("USB"))
        {
            supply_present = true;
            match text("online").as_deref() {
                Some("1") => online = true,
                Some("0") => {}
                _ => supply_unknown = true,
            }
        }
    }
    if batteries.is_empty() {
        return metrics;
    }
    // Use the lowest reported battery level on machines with multiple batteries.
    if let Some(percent) = batteries
        .iter()
        .filter_map(|(capacity, _)| {
            capacity
                .as_ref()?
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
        })
        .reduce(f64::min)
    {
        metrics.insert("battery_percent".into(), percent);
    }
    if batteries
        .iter()
        .any(|(_, s)| s.as_deref() == Some("Discharging"))
    {
        metrics.insert("on_battery".into(), 1.0);
    } else if batteries
        .iter()
        .any(|(_, s)| s.as_deref() == Some("Charging"))
    {
        metrics.insert("on_battery".into(), 0.0);
    } else if supply_present
        && !supply_unknown
        && batteries
            .iter()
            .all(|(_, s)| matches!(s.as_deref(), Some("Charging" | "Full" | "Not charging")))
    {
        metrics.insert("on_battery".into(), if online { 0.0 } else { 1.0 });
    }
    metrics
}
#[allow(clippy::cast_precision_loss)] // Advisory byte percentages tolerate floating-point rounding.
pub(crate) fn collect() -> Result<Sample, String> {
    let mut host = Metrics::new();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let uptime = read("/proc/uptime")?
        .split_whitespace()
        .next()
        .ok_or("missing uptime")?
        .parse::<f64>()
        .map_err(|e| e.to_string())?;
    host.insert(
        "snapshot_tick_age_seconds".into(),
        snapshot_tick_age(
            fs::read_to_string("/var/lib/vegetableos/snapshots/last-successful-tick")
                .ok()
                .as_deref(),
            now,
            uptime,
        ),
    );
    let (a, idle_a) = cpu()?;
    std::thread::sleep(std::time::Duration::from_millis(200));
    let (b, idle_b) = cpu()?;
    if b > a {
        host.insert(
            "cpu_percent".into(),
            ((1.0 - (idle_b - idle_a) / (b - a)) * 100.0).clamp(0.0, 100.0),
        );
    }
    let mem = read("/proc/meminfo")?;
    let field = |name: &str| -> Result<f64, String> {
        number(
            mem.lines()
                .find(|l| l.starts_with(name))
                .and_then(|l| l.split_whitespace().nth(1))
                .ok_or("missing memory field")?,
        )
    };
    let (total, available) = (
        field("MemTotal:")? * 1024.0,
        field("MemAvailable:")? * 1024.0,
    );
    host.insert("memory_total_bytes".into(), total);
    host.insert("memory_bytes".into(), total - available);
    host.insert("memory_percent".into(), (total - available) / total * 100.0);
    for kind in ["cpu", "memory", "io"] {
        host.insert(
            format!("{kind}_psi"),
            psi(&read(&format!("/proc/pressure/{kind}"))?)?,
        );
    }
    let disk = rustix::fs::statvfs("/var/lib/incus").map_err(|e| e.to_string())?;
    if disk.f_blocks > 0 {
        host.insert(
            "disk_percent".into(),
            (1.0 - disk.f_bavail as f64 / disk.f_blocks as f64) * 100.0,
        );
    }
    let mut received = 0.0;
    let mut sent = 0.0;
    for line in read("/proc/net/dev")?.lines().skip(2) {
        let (interface, counters) = line.split_once(':').ok_or("invalid network counters")?;
        if !host_interface(interface.trim()) {
            continue;
        }
        let values: Vec<_> = counters.split_whitespace().collect();
        received += number(values.first().ok_or("missing network counter")?)?;
        sent += number(values.get(8).ok_or("missing network counter")?)?;
    }
    host.insert("network_received_bytes".into(), received);
    host.insert("network_sent_bytes".into(), sent);
    let (data, metadata) = lvm(&command(
        "/usr/sbin/lvs",
        &[
            "--reportformat",
            "json",
            "-o",
            "lv_name,data_percent,metadata_percent",
            "veg-workspaces",
        ],
    )?)?;
    host.insert("pool_data_percent".into(), data);
    host.insert("pool_metadata_percent".into(), metadata);
    if let Ok(Some(percent)) = spend() {
        host.insert("spend_percent".into(), percent);
    }
    host.extend(battery_metrics(std::path::Path::new(
        "/sys/class/power_supply",
    )));
    let workspaces = optional_workspaces(workspace_metrics());
    let sample = Sample { host, workspaces };
    sample.validate()?;
    Ok(sample)
}
fn optional_workspaces(
    result: Result<BTreeMap<String, Metrics>, String>,
) -> BTreeMap<String, Metrics> {
    result.unwrap_or_else(|error| {
        eprintln!("veg-node monitoring: workspace measurements unknown: {error}");
        BTreeMap::new()
    })
}
// An empty map means unknown workspace measurements, never missing guest metrics.
fn workspace_metrics() -> Result<BTreeMap<String, Metrics>, String> {
    let parsed = crate::incus::metrics().and_then(|text| openmetrics(&text));
    let scrape_ok = parsed.is_ok();
    let mut workspaces = parsed.unwrap_or_default();
    // Host-owned inventory distinguishes a stopped VM from a running VM with no agent data.
    let inventory = crate::incus::api("GET", "/instances?recursion=1", None, false)?
        .ok_or("missing inventory")?;
    for instance in inventory.as_array().ok_or("invalid inventory")? {
        if instance["type"] != "virtual-machine" || instance["status"] != "Running" {
            continue;
        }
        let name = instance["name"].as_str().ok_or("missing instance name")?;
        crate::workspace::validate_name(name)?;
        if !scrape_ok || (!workspaces.contains_key(name) && workspaces.len() >= 32) {
            continue;
        }
        let metrics = workspaces.entry(name.into()).or_default();
        metrics.insert(
            "metrics_missing".into(),
            if metrics.contains_key("memory_total_bytes") && metrics.contains_key("cpu_seconds") {
                0.0
            } else {
                1.0
            },
        );
    }
    Ok(workspaces)
}

// Root-only broker control socket exposes a read-only quota summary, including reservations.
fn spend() -> Result<Option<f64>, String> {
    let path = "/etc/vegetableos/broker/config.json";
    if !std::path::Path::new(path).exists() {
        return Ok(None);
    }
    let config: serde_json::Value =
        serde_json::from_str(&read(path)?).map_err(|e| e.to_string())?;
    let state = config["state_dir"].as_str().ok_or("missing broker state")?;
    // Nonblocking connect fails immediately if the broker backlog is full.
    let fd = rustix::net::socket_with(
        rustix::net::AddressFamily::UNIX,
        rustix::net::SocketType::STREAM,
        rustix::net::SocketFlags::NONBLOCK,
        None,
    )
    .map_err(|e| e.to_string())?;
    let address =
        rustix::net::SocketAddrUnix::new(std::path::Path::new(state).join("control.sock"))
            .map_err(|e| e.to_string())?;
    rustix::net::connect(&fd, &address).map_err(|e| e.to_string())?;
    let socket = std::os::unix::net::UnixStream::from(fd);
    socket.set_nonblocking(false).map_err(|e| e.to_string())?;
    spend_socket(socket, std::time::Duration::from_secs(2))
}
fn spend_socket(
    mut socket: std::os::unix::net::UnixStream,
    timeout: std::time::Duration,
) -> Result<Option<f64>, String> {
    use std::io::Write;
    let deadline = std::time::Instant::now() + timeout;
    socket
        .set_write_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    writeln!(socket, "{{\"command\":\"monitoring\"}}").map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    loop {
        let remaining = deadline
            .checked_duration_since(std::time::Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or("broker metrics timeout")?;
        socket
            .set_read_timeout(Some(remaining))
            .map_err(|e| e.to_string())?;
        let mut byte = [0];
        if socket.read(&mut byte).map_err(|e| e.to_string())? == 0 {
            return Err("incomplete broker metrics".into());
        }
        if byte[0] == b'\n' {
            break;
        }
        bytes.push(byte[0]);
        if bytes.len() >= 1024 {
            return Err("oversized broker metrics".into());
        }
    }
    let line = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    let response: serde_json::Value =
        serde_json::from_str(&line).map_err(|_| "invalid broker response")?;
    let percent = number(
        response["result"]
            .as_str()
            .ok_or("broker metrics unavailable")?,
    )?;
    if !percent.is_finite() || !(0.0..=100.0).contains(&percent) {
        return Err("invalid broker usage".into());
    }
    Ok(Some(percent))
}
pub(crate) fn run() -> Result<(), String> {
    if crate::init::effective_uid()? != "0" {
        return Err("monitoring requires root".into());
    }
    let sample = collect()?;
    crate::telemetry::push(&sample)
}
#[cfg(test)]
#[allow(clippy::float_cmp)] // Fixtures use exactly representable values.
mod tests {
    use super::*;
    #[test]
    fn incus_failure_preserves_host_sample_without_missing_workspace_signals() {
        let host = [("cpu_percent".into(), 12.0)].into();
        let sample = Sample {
            host,
            workspaces: optional_workspaces(Err("socket unreachable".into())),
        };
        sample.validate().unwrap();
        assert_eq!(sample.host["cpu_percent"], 12.0);
        assert!(sample.workspaces.is_empty());
    }
    #[test]
    fn broker_timeout_is_bounded_and_optional() {
        use std::io::Write;
        let (client, _server) = std::os::unix::net::UnixStream::pair().unwrap();
        assert!(spend_socket(client, std::time::Duration::from_millis(20)).is_err());
        let (client, mut server) = std::os::unix::net::UnixStream::pair().unwrap();
        server.write_all(b"{\"result\":\"90\"}\n").unwrap();
        assert_eq!(
            spend_socket(client, std::time::Duration::from_secs(1)).unwrap(),
            Some(90.0)
        );
        assert!(!host_interface("lo"));
        assert!(!host_interface("tap-nonexistent"));
    }
    #[test]
    fn parsers() {
        assert_eq!(
            psi("some avg10=10.00 avg60=2 total=4\nfull avg10=0").unwrap(),
            10.0
        );
        for s in ["full avg10=0", "some avg10=NaN", "some avg10=101"] {
            assert!(psi(s).is_err());
        }
        assert_eq!(lvm(r#"{"report":[{"lv":[{"lv_name":" IncusThinPool ","data_percent":"80.0","metadata_percent":" 90 "}]}]}"#).unwrap(),(80.0,90.0));
        assert!(lvm("{}").is_err());
        let fixture = include_str!("../tests/fixtures/metrics.txt");
        let parsed = openmetrics(fixture).unwrap();
        assert_eq!(parsed["vm"]["cpu_seconds"], 5.0);
        assert_eq!(parsed["hostile"]["network_received_bytes"], 1e20);
        assert_eq!(parsed["neighbor"]["cpu_seconds"], 1.0);
        assert_eq!(parsed["neighbor"]["memory_total_bytes"], 1000.0);
        Sample {
            host: Metrics::new(),
            workspaces: parsed.clone(),
        }
        .validate()
        .unwrap();
        let long = format!(
            "incus_network_receive_bytes_total{{device=\"{}\",name=\"hostile\",project=\"default\",type=\"virtual-machine\"}} 2\n{fixture}",
            "a,=\\\"".repeat(10000)
        );
        assert_eq!(openmetrics(&long).unwrap()["neighbor"]["cpu_seconds"], 1.0);
        assert_eq!(parsed["vm"]["memory_percent"], 75.0);
        assert_eq!(
            openmetrics(&fixture.replace(" 3\n", " NaN\n")).unwrap()["vm"]["cpu_seconds"],
            2.0
        );
    }
}

#[cfg(test)]
mod battery_tests {
    use super::*;
    #[test]
    fn battery_status_without_supply_device() {
        let dir = tempfile::tempdir().unwrap();
        let bat = dir.path().join("BAT0");
        fs::create_dir(&bat).unwrap();
        fs::write(bat.join("type"), "Battery").unwrap();
        for status in ["Charging", "Full", "Not charging"] {
            fs::write(bat.join("status"), status).unwrap();
            let metrics = battery_metrics(dir.path());
            assert_eq!(
                metrics.get("on_battery"),
                if status == "Charging" {
                    Some(&0.0)
                } else {
                    None
                }
            );
        }
    }
    #[test]
    fn sysfs_fixtures() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |device: &str, key: &str, value: &str| {
            fs::create_dir_all(root.join(device)).unwrap();
            fs::write(root.join(device).join(key), value).unwrap();
        };
        write("AC", "type", "Mains\n");
        write("AC", "online", "1\n");
        assert!(battery_metrics(root).is_empty());
        write("BAT0", "type", "Battery\n");
        write("BAT0", "capacity", "1\n");
        write("BAT0", "status", "Charging\n");
        assert_eq!(
            battery_metrics(root),
            [("battery_percent".into(), 1.0), ("on_battery".into(), 0.0)].into()
        );
        write("BAT0", "status", "Discharging");
        assert_eq!(battery_metrics(root).get("on_battery"), Some(&1.0));
        fs::remove_file(root.join("BAT0/status")).unwrap();
        assert!(!battery_metrics(root).contains_key("on_battery"));
        write("BAT0", "status", "Discharging");
        write("AC", "online", "0");
        assert_eq!(battery_metrics(root).get("on_battery"), Some(&1.0));
        write("ucsi-source", "type", "USB_PD");
        write("ucsi-source", "online", "1");
        assert_eq!(battery_metrics(root).get("on_battery"), Some(&1.0));
        write("BAT0", "status", "Charging");
        assert_eq!(battery_metrics(root).get("on_battery"), Some(&0.0));
        fs::remove_file(root.join("ucsi-source/online")).unwrap();
        assert_eq!(battery_metrics(root).get("on_battery"), Some(&0.0));
        write("ucsi-source", "online", "0");
        fs::remove_file(root.join("BAT0/capacity")).unwrap();
        fs::remove_file(root.join("BAT0/status")).unwrap();
        assert!(battery_metrics(root).is_empty());
        for invalid in ["NaN", "-1", "101", "invalid"] {
            write("BAT0", "capacity", invalid);
            assert!(!battery_metrics(root).contains_key("battery_percent"));
        }
        write("BAT0", "present", "0");
        assert!(battery_metrics(root).is_empty());
    }
}

// A node with no successful tick gets one bound from boot, never a silent omission.
#[allow(clippy::cast_precision_loss)]
fn snapshot_tick_age(stamp: Option<&str>, now: u64, uptime: f64) -> f64 {
    stamp
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|s| *s <= now)
        .map_or(uptime, |s| now.saturating_sub(s) as f64)
}
#[test]
#[allow(clippy::float_cmp)]
fn snapshot_tick_age_tracks_missing_stale_and_successful_ticks() {
    assert_eq!(snapshot_tick_age(None, 10000, 7201.0), 7201.0);
    assert_eq!(snapshot_tick_age(Some("1000"), 10000, 1.0), 9000.0);
    assert_eq!(snapshot_tick_age(Some("9990"), 10000, 1.0), 10.0);
}
