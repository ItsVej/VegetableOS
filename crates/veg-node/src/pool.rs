//! One Incus-owned VG on an unused dedicated partition. Default discovery is
//! restricted to the installer reservation on the running root disk.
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
use veg_common::install_config::{MIN_POOL_BYTES, POOL_LABEL, POOL_TYPE};

const VG: &str = "veg-workspaces";
const THIN: &str = "IncusThinPool";
const METADATA: &str = "1GiB";
const MIN_BYTES: u64 = 16 * 1024 * 1024 * 1024;
const USAGE: &str = "usage: veg-node pool ensure [--device /dev/disk/by-partuuid/<uuid>|/dev/disk/by-id/<partition-id>] | veg-node pool admit";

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
    partlabel: Option<String>,
    parttype: Option<String>,
    partuuid: Option<String>,
    fstype: Option<String>,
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
// bootc composefs mounts the physical root at /sysroot. Refuse indirect
// (LVM/crypt/RAID) roots and ambiguous topology instead of guessing a disk.
fn reserved(devices: &[Device]) -> Result<&Device, String> {
    let roots: Vec<_> = devices
        .iter()
        .flat_map(|d| &d.children)
        .filter(|p| {
            p.mountpoints
                .iter()
                .flatten()
                .any(|m| m == "/sysroot" || m == "/")
        })
        .collect();
    let [root] = roots.as_slice() else {
        return Err("cannot uniquely identify running physical root partition".into());
    };
    let disk = root
        .pkname
        .as_deref()
        .and_then(|p| find(devices, p))
        .ok_or("cannot identify root disk")?;
    if root.kind != "part"
        || root.fstype.as_deref() != Some("ext4")
        || disk.kind != "disk"
        || disk.ro
    {
        return Err("root must be a direct ext4 partition on a writable disk".into());
    }
    let pools: Vec<_> = disk
        .children
        .iter()
        .filter(|p| p.partlabel.as_deref() == Some(POOL_LABEL))
        .collect();
    let [pool] = pools.as_slice() else {
        return Err("no unique vegetableos-pool partition on root disk; provision separate storage explicitly".into());
    };
    if pool.kind != "part"
        || pool.path == root.path
        || pool.pkname.as_deref() != Some(&disk.path)
        || !pool
            .parttype
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case(POOL_TYPE))
        || pool.size < MIN_POOL_BYTES
        || pool.ro
        || pool.partuuid.as_deref().is_none_or(str::is_empty)
    {
        return Err("invalid reserved workspace partition identity, type or size".into());
    }
    Ok(pool)
}
/// Whether this machine holds workspaces at all. Small disks install without a pool, and
/// Incus never starts there.
pub(crate) fn exists() -> bool {
    let root = PathBuf::from("/");
    #[cfg(test)]
    let root = crate::panic::test_root().unwrap_or(root);
    root.join("var/lib/incus/storage-pools/workspaces").is_dir()
}
fn discover() -> Result<String, String> {
    let snapshot = devices()?;
    let pool = reserved(&snapshot.blockdevices)?;
    let requested = format!(
        "/dev/disk/by-partuuid/{}",
        pool.partuuid.as_deref().ok_or("missing pool PARTUUID")?
    );
    if resolve_device(&requested)? != Path::new(&pool.path) {
        return Err("reserved partition identity changed".into());
    }
    Ok(requested)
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
            "--tree",
            "--output",
            "PATH,TYPE,PKNAME,SIZE,RO,MOUNTPOINTS,PARTLABEL,PARTTYPE,PARTUUID,FSTYPE",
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
    if partition.ro
        || partition.size < MIN_BYTES
        || mounted(partition)
        || partition.fstype.is_some()
    {
        return Err("require an unmounted writable dedicated partition of at least 16 GiB".into());
    }
    let parent = partition
        .pkname
        .as_deref()
        .and_then(|p| find(devices, p))
        .ok_or("cannot identify partition's physical disk; refusing")?;
    // Only the exact installer reservation may share the mounted root disk.
    // Every other explicit device retains P2T1's conservative sibling check.
    let reservation = reserved(devices).is_ok_and(|p| p.path == path);
    if parent.kind != "disk" || parent.ro || (mounted(parent) && !reservation) {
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
    /// With `--binary`, "1" when the thin pool zeroes newly provisioned chunks.
    #[serde(default)]
    zero: String,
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
    validate_signatures(&signatures)
}

fn validate_signatures(signatures: &serde_json::Value) -> Result<(), String> {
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
            "--binary",
            "--options",
            "lv_name,segtype,data_percent,metadata_percent,lv_metadata_size,lv_size,zero",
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
    // The pool reuses a disk tail that `bootc --wipe` only cleared of signatures, so a guest must
    // never be handed unzeroed chunks that could still hold the previous system's data.
    if pool.zero.trim() != "1" {
        return Err(
            "workspace thin pool must zero new chunks (lvm thin_pool_zero); refusing".into(),
        );
    }
    let metadata_size = parse(&pool.lv_metadata_size)?;
    if !metadata_size.is_finite() || metadata_size < 1024.0 * 1024.0 * 1024.0 {
        return Err(
            "thin-pool metadata is smaller than the required 1 GiB reserve allocation".into(),
        );
    }
    // Reserve the full receiver ceilings, conservatively in addition to allocated extents.
    let reserve: f64 = volumes
        .iter()
        .filter(|v| v.lv_name.trim().starts_with("veg-publisher-"))
        .map(|v| parse(&v.lv_size))
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .sum();
    let metrics = (
        parse(&pool.data_percent)? + reserve / parse(&pool.lv_size)? * 100.0,
        parse(&pool.metadata_percent)?,
    );
    admission::evaluate(metrics.0, metrics.1)?;
    Ok(metrics)
}
fn ensure(requested: Option<&str>) -> Result<(), String> {
    let automatic = requested.is_none();
    let discovered;
    let requested = if let Some(requested) = requested {
        requested
    } else {
        discovered = discover()?;
        &discovered
    };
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
    if resolve_device(requested)? != path || (automatic && discover()? != requested) {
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

// OpenOptions sets CLOEXEC atomically; explicit unlock also covers fork-before-exec.
#[derive(Debug)]
struct FileLock(fs::File);
impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}
fn file_lock(path: &Path) -> Result<FileLock, String> {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| e.to_string())?;
    lock.try_lock()
        .map_err(|e| format!("pool operation already running: {e}"))?;
    Ok(FileLock(lock))
}

pub fn run(args: &[String]) -> Result<(), String> {
    if crate::init::effective_uid()? != "0" {
        return Err("pool requires effective uid 0".into());
    }
    if !matches!(args, [a] if a == "admit")
        && !matches!(args, [a] if a == "ensure")
        && !matches!(args, [a,b,_] if a == "ensure" && b == "--device")
    {
        return Err(USAGE.into());
    }
    let dir = crate::workspace::runtime_directory()?;
    let lock = dir.join("pool.lock");
    crate::init::safe_path(&lock)?;
    let _lock = file_lock(&lock)?;
    if args[0] == "ensure" {
        ensure(args.get(2).map(String::as_str))
    } else {
        admit()
    }
}

/// Snapshot admission includes headroom for the pair's config disk and thin
/// metadata, in addition to P2T1's live gate. Snapshot data extents are shared.
/// As for VM admission, unrelated running writers can consume space later.
pub(crate) fn snapshot_admit() -> Result<(), String> {
    headroom_admit(256.0 * 1024.0 * 1024.0)
}

// Reserve the requested data volume and config headroom, not the virtual root
// ceiling. Roots are thin-provisioned; charging another 15 GiB would reject small
// pools despite no corresponding allocation. Live usage gates remain authoritative.
pub(crate) fn workspace_admit(size_gib: u64) -> Result<(), String> {
    let size = u32::try_from(size_gib).map_err(|_| "workspace size overflow")?;
    headroom_admit(f64::from(size) * 1024.0 * 1024.0 * 1024.0 + 256.0 * 1024.0 * 1024.0)
}
fn headroom_admit(data_bytes: f64) -> Result<(), String> {
    storage_size(Some(data_bytes)).map(|_| ())
}
pub(crate) fn whole_machine_size() -> Result<u64, String> {
    storage_size(None)
}
fn storage_size(requested: Option<f64>) -> Result<u64, String> {
    run(&["admit".into()])?;
    storage_projection(requested)
}
/// Advisory sizing for status polls. Never acquire the pool operation lock:
/// actual preparation/application still run the authoritative admission gate.
pub(crate) fn available_workspace_size() -> Result<u64, String> {
    storage_projection(None)
}
fn storage_projection(requested: Option<f64>) -> Result<u64, String> {
    project_storage_report(
        requested,
        &output(
            "/usr/sbin/lvs",
            &[
                "--reportformat",
                "json",
                "--units",
                "b",
                "--nosuffix",
                "--options",
                "lv_name,lv_size,lv_metadata_size,data_percent,metadata_percent,chunk_size",
                VG,
            ],
        )?,
    )
}
fn project_storage_report(requested: Option<f64>, report: &str) -> Result<u64, String> {
    let v: serde_json::Value = serde_json::from_str(report).map_err(|e| e.to_string())?;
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
    let data = n("data_percent")?;
    let meta = n("metadata_percent")?;
    let receivers = rows
        .iter()
        .filter(|v| {
            v["lv_name"]
                .as_str()
                .is_some_and(|s| s.trim().starts_with("veg-publisher-"))
        })
        .map(|v| {
            v["lv_size"]
                .as_str()
                .ok_or("missing receiver size")
                .and_then(|s| s.trim().parse::<f64>().map_err(|_| "invalid receiver size"))
        })
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .sum::<f64>();
    let chunk = row["chunk_size"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            s.trim()
                .parse::<f64>()
                .map_err(|_| "invalid pool chunk size")
        })
        .transpose()?
        .unwrap_or(65536.0);
    let fits = |bytes| {
        projected_admission(data, meta, data_size, meta_size, bytes + receivers, chunk)
            .map(|v| v != Admission::Refused)
    };
    if let Some(bytes) = requested {
        if !fits(bytes)? {
            return Err("POOL-REFUSED: requested storage headroom would reach 85%".into());
        }
        return Ok(0);
    }
    largest_workspace(fits)
}
fn largest_workspace(fits: impl Fn(f64) -> Result<bool, String>) -> Result<u64, String> {
    let gib = 1024.0_f64.powi(3);
    let mut low = 0_u32;
    // Same representable ceiling as workspace_admit; every candidate uses the live projection.
    let mut high = u32::MAX;
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        if fits(f64::from(mid) * gib + 256.0 * 1024.0 * 1024.0)? {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    if low == 0 {
        return Err("Host reserve leaves less than the minimum 1 GiB workspace disk.".into());
    }
    Ok(u64::from(low))
}

fn projected_admission(
    data: f64,
    meta: f64,
    data_size: f64,
    meta_size: f64,
    bytes: f64,
    chunk_size: f64,
) -> Result<Admission, String> {
    admission::evaluate(data, meta)?;
    if !chunk_size.is_finite() || chunk_size < 512.0 {
        return Err("invalid pool chunk size".into());
    }
    if ![data_size, meta_size, bytes]
        .iter()
        .all(|v| v.is_finite() && *v > 0.0)
    {
        return Err("invalid pool projection".into());
    }
    // Charge all requested extents at 64 bytes per mapping, plus a 32 MiB floor.
    // Unknown chunk sizes use 64 KiB, the conservative LVM default minimum.
    let metadata_bytes = (bytes / chunk_size).ceil() * 64.0 + 32.0 * 1024.0 * 1024.0;
    admission::evaluate(
        (data + bytes / data_size * 100.0).min(100.0),
        (meta + metadata_bytes / meta_size * 100.0).min(100.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    // lsblk normally rejects known filesystems earlier. Exercise the final
    // wipefs guard independently, including unknown/malformed reports.
    #[test]
    fn wipefs_signatures_refuse_erasure() {
        assert_eq!(
            validate_signatures(&serde_json::json!({"signatures": []})),
            Ok(())
        );
        assert_eq!(
            validate_signatures(&serde_json::json!({"signatures": [{"type": "ext4"}]})),
            Err("partition contains signatures; refusing to erase it".into())
        );
        for report in [
            serde_json::json!({}),
            serde_json::json!({"signatures": null}),
        ] {
            assert_eq!(
                validate_signatures(&report),
                Err("wipefs signatures unavailable".into())
            );
        }
    }

    #[test]
    fn file_lock_releases_with_inherited_description_and_is_cloexec() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("test.lock");
        let held = file_lock(&path).unwrap();
        assert!(
            rustix::io::fcntl_getfd(&held.0)
                .unwrap()
                .contains(rustix::io::FdFlags::CLOEXEC)
        );
        let inherited = held.0.try_clone().unwrap();
        let probe = fs::File::open(&path).unwrap();
        assert!(matches!(
            probe.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        drop(held);
        assert!(probe.try_lock().is_ok());
        drop(inherited);
    }

    #[test]
    fn large_workspace_metadata_scales_with_chunk_size() {
        let gib = 1024.0 * 1024.0 * 1024.0;
        assert_eq!(
            projected_admission(0.0, 40.0, 4096.0 * gib, 2.0 * gib, 1024.0 * gib, 65536.0).unwrap(),
            Admission::Refused
        );
        assert_eq!(
            projected_admission(0.0, 40.0, 4096.0 * gib, 2.0 * gib, 1024.0 * gib, 262_144.0)
                .unwrap(),
            Admission::Ready
        );
    }
    #[test]
    fn requested_size_counts_against_admission() {
        let gib = 1024.0 * 1024.0 * 1024.0;
        let project =
            |size| projected_admission(70.0, 0.0, 100.0 * gib, gib, f64::from(size) * gib, 65536.0);
        assert_eq!(project(4).unwrap(), Admission::Ready);
        assert_eq!(project(15).unwrap(), Admission::Refused);
        assert_eq!(project(1024).unwrap(), Admission::Refused);
    }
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
            partlabel: None,
            parttype: None,
            partuuid: None,
            fstype: None,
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

#[cfg(test)]
mod discovery_tests {
    use super::*;
    fn snapshot() -> Devices {
        serde_json::from_value(serde_json::json!({"blockdevices":[
            {"path":"/dev/vda","type":"disk","size":214_748_364_800_u64,"ro":false,"mountpoints":[null],"children":[
                {"path":"/dev/vda1","pkname":"/dev/vda","type":"part","size":1_073_741_824,"ro":false,"mountpoints":["/boot"],"partlabel":"EFI System"},
                {"path":"/dev/vda2","pkname":"/dev/vda","type":"part","size":107_374_182_400_u64,"ro":false,"mountpoints":["/sysroot"],"fstype":"ext4"},
                {"path":"/dev/vda3","pkname":"/dev/vda","type":"part","size":106_300_440_576_u64,"ro":false,"mountpoints":[null],"partlabel":"vegetableos-pool","parttype":"e6d6d379-f507-44c2-a23c-238f2a3df928","partuuid":"00000000-0000-4000-8000-000000000003"}
            ]},
            {"path":"/dev/vdb","type":"disk","size":214_748_364_800_u64,"ro":false,"mountpoints":[null],"children":[
                {"path":"/dev/vdb1","pkname":"/dev/vdb","type":"part","size":107_374_182_400_u64,"ro":false,"mountpoints":[null],"partlabel":"vegetableos-pool","parttype":"e6d6d379-f507-44c2-a23c-238f2a3df928","partuuid":"00000000-0000-4000-8000-000000000004"}
            ]}
        ]})).unwrap()
    }
    #[test]
    fn reserved_partition_is_exactly_on_root_disk_and_blank_before_creation() {
        let mut d = snapshot();
        assert_eq!(reserved(&d.blockdevices).unwrap().path, "/dev/vda3");
        assert!(validate_blank(&d.blockdevices, "/dev/vda3").is_ok());
        d.blockdevices[0].children[2].partlabel = Some("vegetableos-pool-copy".into());
        assert!(reserved(&d.blockdevices).is_err()); // never fall back to /dev/vdb1
        assert!(validate_blank(&d.blockdevices, "/dev/vda3").is_err());
        d.blockdevices[0].children[2].partlabel = Some("vegetableos-pool".into());
        d.blockdevices[0].children[2].fstype = Some("ext4".into());
        assert!(validate_blank(&d.blockdevices, "/dev/vda3").is_err());
    }
    #[test]
    fn reserved_discovery_refuses_ambiguous_missing_or_indirect_root_and_wrong_type() {
        let mut d = snapshot();
        d.blockdevices[0].children[2].parttype = Some("linux".into());
        assert!(reserved(&d.blockdevices).is_err());
        let mut d = snapshot();
        d.blockdevices[0].children[1].mountpoints = vec![Some("/var".into())];
        assert!(reserved(&d.blockdevices).is_err());
        let mut d = snapshot();
        d.blockdevices[1].children[0].mountpoints = vec![Some("/sysroot".into())];
        assert!(reserved(&d.blockdevices).is_err());
        let mut d = snapshot();
        let duplicate: Device = serde_json::from_value(serde_json::json!({"path":"/dev/vda4","type":"part","pkname":"/dev/vda","size":68_719_476_736_u64,"ro":false,"mountpoints":[null],"partlabel":"vegetableos-pool","parttype":"e6d6d379-f507-44c2-a23c-238f2a3df928","partuuid":"duplicate"})).unwrap();
        d.blockdevices[0].children.push(duplicate);
        assert!(reserved(&d.blockdevices).is_err());
    }
}

/// Full receiver ceiling is admitted before creating any node-owned LV.
pub(crate) fn publisher_admit() -> Result<(), String> {
    headroom_admit(4.0 * 1024.0 * 1024.0 * 1024.0)
}

#[test]
fn whole_size_is_maximal_below_both_thresholds() {
    let gib = 1024.0_f64.powi(3);
    let fits = |size| {
        projected_admission(10.0, 0.0, 100.0 * gib, gib, size, 65536.0)
            .map(|a| a != Admission::Refused)
    };
    let size = largest_workspace(fits).unwrap();
    assert_eq!(size, 74);
    assert!(fits(f64::from(u32::try_from(size).unwrap()) * gib + 256.0 * 1024.0 * 1024.0).unwrap());
    assert!(
        !fits(f64::from(u32::try_from(size + 1).unwrap()) * gib + 256.0 * 1024.0 * 1024.0).unwrap()
    );
    assert!(largest_workspace(|_| Ok(false)).is_err());
}

#[test]
fn advisory_storage_projection_works_while_operation_lock_is_held() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pool.lock");
    let _held = file_lock(&path).unwrap();
    assert!(file_lock(&path).is_err());
    let gib = 1024_u64.pow(3);
    let mut report = serde_json::json!({"report":[{"lv":[{"lv_name":THIN,"lv_size":(100*gib).to_string(),"lv_metadata_size":gib.to_string(),"data_percent":"10","metadata_percent":"0","chunk_size":"65536"}]}]});
    assert_eq!(
        project_storage_report(None, &report.to_string()).unwrap(),
        74
    );
    assert!(
        project_storage_report(Some(75.0 * f64::from(1024_u32.pow(3))), &report.to_string())
            .is_err()
    );
    for key in ["data_percent", "metadata_percent"] {
        report["report"][0]["lv"][0][key] = "85".into();
        assert!(project_storage_report(None, &report.to_string()).is_err());
        report["report"][0]["lv"][0][key] = "0".into();
    }
    assert!(project_storage_report(None, "{}").is_err());
    assert!(file_lock(&path).is_err());
}
