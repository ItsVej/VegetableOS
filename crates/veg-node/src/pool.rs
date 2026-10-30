//! One Incus-owned VG on an explicitly named, otherwise unused partition.
//! No discovery-based target selection and no force/reuse/repair path.
use crate::{
    admission::{self, Admission},
    incus,
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    os::unix::fs::{FileTypeExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
    process::Command,
};

const VG: &str = "veg-workspaces";
const THIN: &str = "IncusThinPool";
const METADATA: &str = "1GiB";
const MIN_BYTES: u64 = 16 * 1024 * 1024 * 1024;
const USAGE: &str = "usage: veg-node pool ensure --device /dev/disk/by-partuuid/<uuid>|/dev/disk/by-id/<partition-id> | veg-node pool admit";

fn output(program: &str, args: &[&str]) -> Result<String, String> {
    let result = Command::new("/usr/bin/timeout")
        .args(["--signal=KILL", "15", program])
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if !result.status.success() {
        return Err(format!(
            "{program} failed ({}): {}",
            result.status,
            String::from_utf8_lossy(&result.stderr).trim()
        ));
    }
    String::from_utf8(result.stdout).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
struct Devices {
    blockdevices: Vec<Device>,
}
#[derive(Debug, Deserialize)]
struct Device {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    pkname: Option<String>,
    size: u64,
    ro: bool,
    mountpoints: Vec<Option<String>>,
    #[serde(default)]
    children: Vec<Device>,
}
fn mounted(device: &Device) -> bool {
    device.mountpoints.iter().any(Option::is_some) || device.children.iter().any(mounted)
}
fn find<'a>(devices: &'a [Device], path: &str) -> Option<&'a Device> {
    devices.iter().find_map(|d| {
        if d.path == path {
            Some(d)
        } else {
            find(&d.children, path)
        }
    })
}
fn explicit(device: &str) -> Result<(), String> {
    let path = Path::new(device);
    let parent = path
        .parent()
        .ok_or("device requires an explicit stable partition identity")?;
    if ![
        Path::new("/dev/disk/by-partuuid"),
        Path::new("/dev/disk/by-id"),
    ]
    .contains(&parent)
        || path
            .components()
            .any(|c| !matches!(c, Component::RootDir | Component::Normal(_)))
        || path.file_name().is_none_or(std::ffi::OsStr::is_empty)
        || !device
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_-.:".contains(&b))
    {
        return Err(
            "device must be explicitly named by partition UUID or by-id partition path".into(),
        );
    }
    Ok(())
}
fn resolve_device(device: &str) -> Result<PathBuf, String> {
    explicit(device)?;
    let canonical =
        fs::canonicalize(device).map_err(|e| format!("explicit partition {device}: {e}"))?;
    if !fs::metadata(&canonical)
        .map_err(|e| e.to_string())?
        .file_type()
        .is_block_device()
    {
        return Err("device is not a block partition".into());
    }
    validate_identity(
        &devices()?.blockdevices,
        canonical.to_str().ok_or("invalid device path")?,
    )?;
    Ok(canonical)
}
fn devices() -> Result<Devices, String> {
    serde_json::from_str(&output(
        "/usr/bin/lsblk",
        &[
            "--json",
            "--bytes",
            "--paths",
            "--output",
            "PATH,TYPE,PKNAME,SIZE,RO,MOUNTPOINTS",
        ],
    )?)
    .map_err(|e| format!("lsblk: {e}"))
}
fn validate_identity<'a>(devices: &'a [Device], path: &str) -> Result<&'a Device, String> {
    let partition = find(devices, path).ok_or("explicit partition absent from lsblk")?;
    if partition.kind != "part" {
        return Err("device is not a block partition".into());
    }
    Ok(partition)
}
fn validate_blank(devices: &[Device], path: &str) -> Result<(), String> {
    let partition = validate_identity(devices, path)?;
    if partition.ro || partition.size < MIN_BYTES || mounted(partition) {
        return Err("require an unmounted writable dedicated partition of at least 16 GiB".into());
    }
    let parent = partition
        .pkname
        .as_deref()
        .and_then(|p| find(devices, p))
        .ok_or("cannot identify partition's physical disk; refusing")?;
    // Conservative: reject the whole disk if ANY sibling is mounted, including
    // bootc's /sysroot, /var, ESP, swap and mounts reached through dm/LVM/crypt.
    if parent.kind != "disk" || parent.ro || mounted(parent) {
        return Err("refusing boot disk or disk with mounted/in-use partitions".into());
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct Report<T> {
    report: Vec<T>,
}
#[derive(Debug, Deserialize)]
struct PvReport {
    pv: Vec<Pv>,
}
#[derive(Debug, Deserialize)]
struct Pv {
    pv_name: String,
    vg_name: String,
}
#[derive(Debug, Deserialize)]
struct VgReport {
    vg: Vec<Vg>,
}
#[derive(Debug, Deserialize)]
struct Vg {
    vg_name: String,
}
#[derive(Debug, Deserialize)]
struct LvReport {
    lv: Vec<LogicalVolume>,
}
#[derive(Debug, Deserialize)]
struct LogicalVolume {
    lv_name: String,
    segtype: String,
    data_percent: String,
    metadata_percent: String,
    lv_metadata_size: String,
    lv_size: String,
}
fn pvs() -> Result<Vec<Pv>, String> {
    let r: Report<PvReport> = serde_json::from_str(&output(
        "/usr/sbin/pvs",
        &["--reportformat", "json", "--options", "pv_name,vg_name"],
    )?)
    .map_err(|e| format!("pvs: {e}"))?;
    Ok(r.report.into_iter().flat_map(|r| r.pv).collect())
}
fn unused(path: &Path) -> Result<(), String> {
    validate_blank(
        &devices()?.blockdevices,
        path.to_str().ok_or("invalid device path")?,
    )?;
    let r: Report<VgReport> = serde_json::from_str(&output(
        "/usr/sbin/vgs",
        &["--reportformat", "json", "--options", "vg_name"],
    )?)
    .map_err(|e| format!("vgs: {e}"))?;
    if r.report
        .iter()
        .flat_map(|r| &r.vg)
        .any(|v| v.vg_name.trim() == VG)
    {
        return Err("conflicting existing VG; refusing to modify or adopt it".into());
    }
    if pvs()?.iter().any(|p| Path::new(p.pv_name.trim()) == path) {
        return Err("partition is already an LVM PV; refusing reuse".into());
    }
    // Kernel-enforced busy/writable probe also catches mounts outside our
    // namespace. Close before Incus needs its own exclusive PV creation open.
    drop(
        rustix::fs::open(
            path,
            rustix::fs::OFlags::RDWR | rustix::fs::OFlags::EXCL | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )
        .map_err(|_| "partition is busy or not writable; refusing reuse")?,
    );
    let name = path.file_name().ok_or("device name unavailable")?;
    let sys =
        fs::canonicalize(Path::new("/sys/class/block").join(name)).map_err(|e| e.to_string())?;
    for holders in [
        sys.join("holders"),
        sys.parent().ok_or("device parent")?.join("holders"),
    ] {
        if fs::read_dir(holders)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
        {
            return Err(
                "partition or its disk has device-mapper/RAID holders; refusing reuse".into(),
            );
        }
    }
    let signatures: serde_json::Value = serde_json::from_str(&output(
        "/usr/sbin/wipefs",
        &["--no-act", "--json", path.to_str().ok_or("invalid path")?],
    )?)
    .map_err(|e| format!("wipefs: {e}"))?;
    if !signatures["signatures"]
        .as_array()
        .ok_or("wipefs signatures unavailable")?
        .is_empty()
    {
        return Err("partition contains signatures; refusing to erase it".into());
    }
    Ok(())
}
fn local_server() -> Result<(), String> {
    check_local(&incus::server()?)
}
fn check_local(server: &incus::Server) -> Result<(), String> {
    if server.environment.server_clustered
        || server.environment.server_name.is_empty()
        || !server.environment.addresses.is_empty()
        || [
            "core.https_address",
            "cluster.https_address",
            "core.debug_address",
            "core.metrics_address",
            "core.bgp_address",
            "core.dns_address",
            "core.trust_password",
        ]
        .iter()
        .any(|key| {
            server
                .config
                .get(*key)
                .is_some_and(|v| v.as_str() != Some(""))
        })
    {
        return Err("Incus must be local-only with no TCP listener or trust password".into());
    }
    Ok(())
}
fn config(device: &str) -> BTreeMap<String, String> {
    [
        ("source", device),
        ("lvm.vg_name", VG),
        ("lvm.thinpool_name", THIN),
        ("lvm.use_thinpool", "true"),
        ("lvm.thinpool_metadata_size", METADATA),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect()
}
fn matching(pool: &incus::StoragePool, path: &Path) -> Result<(), String> {
    let cfg = &pool.config;
    let source = cfg
        .get("volatile.initial_source")
        .or_else(|| cfg.get("source"))
        .ok_or("pool has no initial source identity")?;
    let source_matches = cfg
        .get("source")
        .is_some_and(|s| s == VG || fs::canonicalize(s).is_ok_and(|p| p == path));
    if pool.name != "workspaces"
        || pool.driver != "lvm"
        || pool.status != "Created"
        || !source_matches
        || cfg
            .get("lvm.vg.force_reuse")
            .is_some_and(|v| !v.is_empty() && v != "false")
        || fs::canonicalize(source).map_err(|e| format!("existing source: {e}"))? != path
        || config("")
            .iter()
            .filter(|(k, _)| k.as_str() != "source")
            .any(|(k, v)| cfg.get(k) != Some(v))
    {
        return Err("conflicting existing Incus pool; refusing to modify it".into());
    }
    let members: Vec<_> = pvs()?
        .into_iter()
        .filter(|p| p.vg_name.trim() == VG)
        .collect();
    if members.len() != 1
        || fs::canonicalize(members[0].pv_name.trim()).map_err(|e| e.to_string())? != path
    {
        return Err("pool VG must contain exactly the explicitly named partition".into());
    }
    usage()?;
    Ok(())
}
fn usage() -> Result<(f64, f64), String> {
    let r: Report<LvReport> = serde_json::from_str(&output(
        "/usr/sbin/lvs",
        &[
            "--all",
            "--reportformat",
            "json",
            "--units",
            "b",
            "--nosuffix",
            "--options",
            "lv_name,segtype,data_percent,metadata_percent,lv_metadata_size,lv_size",
            VG,
        ],
    )?)
    .map_err(|e| format!("lvs: {e}"))?;
    let volumes: Vec<_> = r.report.into_iter().flat_map(|r| r.lv).collect();
    let pools: Vec<_> = volumes
        .iter()
        .filter(|l| l.lv_name.trim() == THIN && l.segtype.trim() == "thin-pool")
        .collect();
    if pools.len() != 1 {
        return Err("expected exactly one active workspace thin pool".into());
    }
    let parse = |s: &str| {
        s.trim()
            .parse::<f64>()
            .map_err(|_| "missing or invalid live thin-pool metrics".to_owned())
    };
    if !volumes.iter().any(|v| {
        v.lv_name
            .trim()
            .trim_matches(['[', ']'])
            .ends_with("_pmspare")
            && parse(&v.lv_size).is_ok_and(|n| n.is_finite() && n >= 1024.0 * 1024.0 * 1024.0)
    }) {
        return Err(
            "required 1 GiB LVM metadata spare is missing; refusing admission or reuse".into(),
        );
    }
    let pool = &pools[0];
    let metadata_size = parse(&pool.lv_metadata_size)?;
    if !metadata_size.is_finite() || metadata_size < 1024.0 * 1024.0 * 1024.0 {
        return Err(
            "thin-pool metadata is smaller than the required 1 GiB reserve allocation".into(),
        );
    }
    let metrics = (parse(&pool.data_percent)?, parse(&pool.metadata_percent)?);
    admission::evaluate(metrics.0, metrics.1)?;
    Ok(metrics)
}
fn ensure(requested: &str) -> Result<(), String> {
    let path = resolve_device(requested)?;
    local_server()?;
    if let Some(pool) = incus::pool()? {
        matching(&pool, &path)?;
        println!("POOL-UNCHANGED: workspaces; no changes");
        return Ok(());
    }
    unused(&path)?;
    // Re-resolve immediately before the only destructive request. An error or
    // interruption leaves any partial Incus/VG state for operator inspection.
    if resolve_device(requested)? != path {
        return Err("partition identity changed".into());
    }
    incus::create(&incus::NewStoragePool {
        name: "workspaces".into(),
        driver: "lvm".into(),
        config: config(requested),
    })?;
    matching(
        &incus::pool()?.ok_or("Incus did not create the pool")?,
        &path,
    )?;
    println!("POOL-CREATED: workspaces");
    Ok(())
}
fn admit() -> Result<(), String> {
    local_server()?;
    let pool = incus::pool()?.ok_or("workspace pool has not been provisioned")?;
    let source = pool
        .config
        .get("volatile.initial_source")
        .or_else(|| pool.config.get("source"))
        .ok_or("pool has no source")?;
    matching(&pool, &resolve_device(source)?)?;
    let resource = incus::resources()?;
    if resource.space.total == 0 || resource.space.used > resource.space.total {
        return Err("invalid Incus storage resources; admission refused".into());
    }
    // Incus space resources do not expose thin metadata pressure. Always use
    // both live LVM counters; free bytes alone must never admit a VM.
    let (data, metadata) = usage()?;
    match admission::evaluate(data, metadata)? {
        Admission::Ready => println!("POOL-ADMIT: data={data:.2}% metadata={metadata:.2}%"),
        Admission::Alert => println!(
            "POOL-ALERT: data={data:.2}% metadata={metadata:.2}%; new VM allowed below 85%"
        ),
        Admission::Refused => {
            return Err(format!(
                "POOL-REFUSED: data={data:.2}% metadata={metadata:.2}%; threshold 85%"
            ));
        }
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<(), String> {
    if crate::init::effective_uid()? != "0" {
        return Err("pool requires effective uid 0".into());
    }
    if !matches!(args, [a] if a == "admit")
        && !matches!(args, [a,b,_] if a == "ensure" && b == "--device")
    {
        return Err(USAGE.into());
    }
    let dir = Path::new("/run/vegetableos");
    crate::init::safe_path(dir)?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let lock = dir.join("pool.lock");
    crate::init::safe_path(&lock)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(lock)
        .map_err(|e| e.to_string())?;
    lock.try_lock()
        .map_err(|e| format!("pool operation already running: {e}"))?;
    if args[0] == "ensure" {
        ensure(&args[2])
    } else {
        admit()
    }
}

/// Snapshot admission includes headroom for the pair's config disk and thin
/// metadata, in addition to P2T1's live gate. Snapshot data extents are shared.
/// As for VM admission, unrelated running writers can consume space later.
pub(crate) fn snapshot_admit() -> Result<(), String> {
    run(&["admit".into()])?;
    let v: serde_json::Value = serde_json::from_str(&output(
        "/usr/sbin/lvs",
        &[
            "--reportformat",
            "json",
            "--units",
            "b",
            "--nosuffix",
            "--options",
            "lv_name,lv_size,lv_metadata_size,data_percent,metadata_percent",
            VG,
        ],
    )?)
    .map_err(|e| e.to_string())?;
    let rows = v["report"][0]["lv"]
        .as_array()
        .ok_or("missing snapshot metrics")?;
    let row = rows
        .iter()
        .find(|r| r["lv_name"].as_str().is_some_and(|s| s.trim() == THIN))
        .ok_or("missing thin pool")?;
    let n = |key: &str| -> Result<f64, String> {
        row[key]
            .as_str()
            .ok_or("missing pool metric")?
            .trim()
            .parse::<f64>()
            .map_err(|_| "invalid pool metric".into())
    };
    let data_size = n("lv_size")?;
    let meta_size = n("lv_metadata_size")?;
    if !data_size.is_finite() || !meta_size.is_finite() || data_size <= 0.0 || meta_size <= 0.0 {
        return Err("invalid pool size".into());
    }
    admission::evaluate(n("data_percent")?, n("metadata_percent")?)?;
    let data = n("data_percent")? + 256.0 * 1024.0 * 1024.0 / data_size * 100.0;
    let meta = n("metadata_percent")? + 32.0 * 1024.0 * 1024.0 / meta_size * 100.0;
    if admission::evaluate(data, meta)? == Admission::Refused {
        return Err("POOL-REFUSED: snapshot pair headroom would reach 85%".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_identity_only() {
        for bad in [
            "/dev/sdb1",
            "/dev/disk/by-id/../sda",
            "/dev/disk/by-uuid/abc",
            "",
            "/dev/disk/by-id/x/y",
            "/dev/disk/by-id/",
            "/tmp/disk",
        ] {
            assert!(explicit(bad).is_err(), "{bad}");
        }
        for good in [
            "/dev/disk/by-id/ata-SSD-part1",
            "/dev/disk/by-partuuid/00000000-0000-4000-8000-000000000001",
        ] {
            assert!(explicit(good).is_ok());
        }
    }
    #[test]
    fn existing_pool_identity_accepts_a_mounted_dm_child() {
        let devices: Devices = serde_json::from_value(serde_json::json!({"blockdevices":[{
            "path":"/dev/vdb","type":"disk","pkname":null,"size":34_359_738_368_u64,"ro":false,"mountpoints":[null],
            "children":[{"path":"/dev/vdb1","type":"part","pkname":"/dev/vdb","size":21_474_836_480_u64,"ro":false,"mountpoints":[null],
                "children":[{"path":"/dev/dm-2","type":"lvm","pkname":"/dev/vdb1","size":1_073_741_824_u64,"ro":false,"mountpoints":["/var/lib/incus/storage-pools/workspaces/virtual-machines/test"]}]}]
        }]})).unwrap();
        // Existing-pool paths resolve identity, then matching() verifies the pool.
        assert!(validate_identity(&devices.blockdevices, "/dev/vdb1").is_ok());
        // Creation still refuses the exact same partition while its child is mounted.
        assert!(validate_blank(&devices.blockdevices, "/dev/vdb1").is_err());
    }

    #[test]
    fn boot_disk_mounted_readonly_and_whole_disk_are_refused() {
        let mut devices: Devices = serde_json::from_value(serde_json::json!({"blockdevices":[{
            "path":"/dev/vdb","type":"disk","pkname":null,"size":34_359_738_368_u64,"ro":false,"mountpoints":[null],
            "children":[{"path":"/dev/vdb1","type":"part","pkname":"/dev/vdb","size":21_474_836_480_u64,"ro":false,"mountpoints":[null]}]
        }]})).unwrap();
        assert!(validate_blank(&devices.blockdevices, "/dev/vdb1").is_ok());
        assert!(validate_identity(&devices.blockdevices, "/dev/vdb").is_err());
        devices.blockdevices[0].mountpoints = vec![Some("/sysroot".into())];
        assert!(validate_blank(&devices.blockdevices, "/dev/vdb1").is_err());
        devices.blockdevices[0].mountpoints = vec![None];
        devices.blockdevices[0].children.push(Device {
            path: "/dev/vdb2".into(),
            kind: "part".into(),
            pkname: Some("/dev/vdb".into()),
            size: MIN_BYTES,
            ro: false,
            mountpoints: vec![Some("/sysroot".into())],
            children: vec![],
        });
        assert!(validate_blank(&devices.blockdevices, "/dev/vdb1").is_err());
        devices.blockdevices[0].children.pop();
        devices.blockdevices[0].children[0].ro = true;
        assert!(validate_blank(&devices.blockdevices, "/dev/vdb1").is_err());
        devices.blockdevices[0].children[0].ro = false;
        devices.blockdevices[0].children[0].mountpoints = vec![Some("[SWAP]".into())];
        assert!(validate_blank(&devices.blockdevices, "/dev/vdb1").is_err());
    }

    #[test]
    fn local_server_refuses_every_listener_cluster_and_non_string_config() {
        let local = serde_json::json!({
            "config": {},
            "environment": {"server_name": "node", "server_clustered": false, "addresses": []}
        });
        assert!(check_local(&serde_json::from_value(local.clone()).unwrap()).is_ok());
        for key in [
            "core.https_address",
            "cluster.https_address",
            "core.debug_address",
            "core.metrics_address",
            "core.bgp_address",
            "core.dns_address",
            "core.trust_password",
        ] {
            for value in [
                serde_json::json!("127.0.0.1:8443"),
                serde_json::json!(false),
            ] {
                let mut server = local.clone();
                server["config"][key] = value;
                assert!(
                    check_local(&serde_json::from_value(server).unwrap()).is_err(),
                    "{key}"
                );
            }
            let mut server = local.clone();
            server["config"][key] = serde_json::json!("");
            assert!(
                check_local(&serde_json::from_value(server).unwrap()).is_ok(),
                "{key}"
            );
        }
        for (key, value) in [
            ("addresses", serde_json::json!(["127.0.0.1:8443"])),
            ("server_clustered", serde_json::json!(true)),
            ("server_name", serde_json::json!("")),
        ] {
            let mut server = local.clone();
            server["environment"][key] = value;
            assert!(
                check_local(&serde_json::from_value(server).unwrap()).is_err(),
                "{key}"
            );
        }
    }
}
