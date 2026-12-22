//! Disk selection from a complete lsblk snapshot. No probes or writes here.

pub mod firstboot;

use std::fmt::{self, Write as _};

use serde::{Deserialize, Deserializer};

/// Failure that must abort installation, never trigger a fallback disk.
#[derive(Debug, PartialEq, Eq)]
pub struct Diagnostic(pub String);

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Diagnostic {}

// Nullable lsblk fields must still be present. Ordinary Option deserialization
// would silently accept a missing probe field as null.
fn nullable<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::deserialize(d)
}

/// One lsblk node, including the descendants of whole disks.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Device {
    #[serde(default)]
    pub ro: bool,
    /// Required to opt into largest-SSD selection; absent facts never imply safe.
    #[serde(default)]
    pub rota: Option<bool>,
    #[serde(default)]
    pub rm: Option<bool>,
    #[serde(default)]
    pub hotplug: Option<bool>,
    /// Live probe verifies sysfs ancestry independently of transport labels.
    #[serde(default)]
    pub internal: Option<bool>,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub size: u64,
    #[serde(default, rename = "maj:min")]
    pub major_minor: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub serial: Option<String>,
    #[serde(default)]
    pub tran: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub fstype: Option<String>,
    /// Partition-table type (gpt/dos). A disk with any table holds data.
    #[serde(deserialize_with = "nullable")]
    pub pttype: Option<String>,
    pub mountpoints: Vec<Option<String>>,
    #[serde(default)]
    pub children: Vec<Device>,
}

/// The exact tree requested with lsblk --json --bytes --paths --tree.
#[derive(Debug, Deserialize)]
pub struct Snapshot {
    /// Live sysfs check; unknown or attached external routers forbid largest selection.
    #[serde(default)]
    pub thunderbolt_attached: Option<bool>,
    pub blockdevices: Vec<Device>,
}

impl Snapshot {
    /// Parse strictly: missing/null/wrongly typed safety fields abort.
    ///
    /// # Errors
    /// Returns a diagnostic for malformed or incomplete JSON.
    pub fn parse(json: &str) -> Result<Self, Diagnostic> {
        serde_json::from_str(json).map_err(|e| Diagnostic(format!("invalid disk snapshot: {e}")))
    }

    #[must_use]
    pub fn candidates(&self) -> String {
        if self.blockdevices.is_empty() {
            return "(none)".into();
        }
        // One readable line per device: an owner at a monitor needs serials, not JSON.
        let mut out = String::new();
        for d in &self.blockdevices {
            let state = if d.kind != "disk" || is_virtual(d) {
                "not a disk target"
            } else if d.size < MIN_SIZE {
                "too small (< 64 GiB)"
            } else if in_use(d) {
                "in use (mounted or installer medium)"
            } else if blank(d) {
                "blank"
            } else {
                "holds data"
            };
            #[allow(clippy::cast_precision_loss)]
            let gib = d.size as f64 / 1024_f64.powi(3);
            let _ = write!(
                out,
                "\n  {:<14} {:<5} {:>9.1} GiB serial={} size={} bytes bus={} internal={} rotational={} removable={} hotplug={} {state}; largest: {}",
                terminal_text(&d.name),
                terminal_text(&d.kind),
                gib,
                terminal_text(d.serial.as_deref().unwrap_or("-")),
                d.size,
                terminal_text(d.tran.as_deref().unwrap_or("unknown")),
                fact(d.internal),
                fact(d.rota),
                fact(d.rm),
                fact(d.hotplug),
                largest_exclusion(d)
                    .unwrap_or("eligible (subject to boot-media, Thunderbolt and 2% tie checks)")
            );
        }
        out
    }
}

impl Snapshot {
    /// The drives as an owner at the screen knows them; `candidates` has every fact.
    #[must_use]
    pub fn drives(&self) -> String {
        let mut out = String::new();
        for d in &self.blockdevices {
            if d.kind != "disk" || is_virtual(d) || d.size == 0 {
                continue;
            }
            let state = if in_use(d) {
                "in use, or the installer stick"
            } else if d.size < MIN_SIZE {
                "too small"
            } else if blank(d) {
                "empty"
            } else {
                "holds data"
            };
            let _ = write!(
                out,
                "\n  {} GB, {}, serial {}: {state}",
                d.size / 1_000_000_000,
                terminal_text(d.model.as_deref().map_or("unknown model", str::trim)),
                terminal_text(d.serial.as_deref().unwrap_or("unknown")),
            );
        }
        if out.is_empty() {
            out.push_str("\n  none found");
        }
        out
    }
}

fn fact(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "true",
        Some(false) => "false",
        None => "unknown",
    }
}

/// Excluded for a positively known reason (not a disk, too small, in use, USB,
/// removable or rotational). Any other exclusion only means a fact could not be
/// proved, so such a disk may still be the real largest internal SSD.
fn known_exclusion(d: &Device) -> bool {
    d.kind != "disk"
        || is_virtual(d)
        || d.size < MIN_SIZE
        || in_use(d)
        || d.tran.as_deref() == Some("usb")
        || d.rm == Some(true)
        || d.rota == Some(true)
}

/// One shared predicate keeps the selection and the owner's diagnostics consistent.
fn largest_exclusion(d: &Device) -> Option<&'static str> {
    if d.kind != "disk" || is_virtual(d) {
        Some("excluded: not a physical whole disk")
    } else if d.size < MIN_SIZE {
        Some("excluded: too small (< 64 GiB)")
    } else if in_use(d) {
        Some("excluded: mounted or live installer medium")
    } else if d.name.starts_with("/dev/mmcblk") || d.tran.as_deref() == Some("mmc") {
        Some("excluded: eMMC internal/hotplug status cannot be proved")
    } else if d.internal != Some(true) {
        Some("excluded: internal sysfs ancestry not confirmed")
    } else if d.rota != Some(false) {
        Some("excluded: non-rotational status not confirmed")
    } else if d.rm != Some(false) {
        Some("excluded: non-removable status not confirmed")
    } else if d.hotplug != Some(false) {
        Some("excluded: non-hotplug status not confirmed")
    } else if d.tran.as_deref() == Some("usb") {
        Some("excluded: USB transport")
    } else {
        None
    }
}

/// Escape untrusted probe fields without changing the table's own line breaks.
#[must_use]
pub fn terminal_text(value: &str) -> String {
    value
        .chars()
        .flat_map(|c| {
            if c.is_control() {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}

/// Read an optional, literal, case-sensitive veg.disk serial.
///
/// # Errors
/// Empty values, bare parameters and repeated parameters are rejected.
pub fn parse_cmdline(cmdline: &str) -> Result<Option<&str>, Diagnostic> {
    let mut serial = None;
    for arg in cmdline.split_ascii_whitespace() {
        if arg == "veg.disk" {
            return Err(Diagnostic(
                "veg.disk must occur once with a nonempty serial".into(),
            ));
        }
        if let Some(value) = arg.strip_prefix("veg.disk=") {
            if value.is_empty() || serial.is_some() {
                return Err(Diagnostic(
                    "veg.disk must occur once with a nonempty serial".into(),
                ));
            }
            serial = Some(value);
        }
    }
    Ok(serial)
}

fn valid_name(device: &Device) -> bool {
    let Some(name) = device.name.strip_prefix("/dev/") else {
        return false;
    };
    // Device-mapper descendants can be printed as /dev/mapper/<name>.
    let name = if device.kind == "disk" {
        name
    } else {
        name.strip_prefix("mapper/").unwrap_or(name)
    };
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && device.children.iter().all(valid_name)
}

/// Mounted anywhere in its tree, or carrying installer media (ISO9660/UDF).
fn in_use(device: &Device) -> bool {
    device.mountpoints.iter().flatten().any(|m| !m.is_empty())
        || matches!(device.fstype.as_deref(), Some("iso9660" | "udf"))
        || device.children.iter().any(in_use)
}

/// No partition table, no filesystem signature and no children: nothing to lose.
fn blank(device: &Device) -> bool {
    device.children.is_empty() && device.fstype.is_none() && device.pttype.is_none()
}

const EMPTY_DISK: &str = "empty disk of at least 64 GiB";

/// Smallest disk the installer will target.
const MIN_SIZE: u64 = 64 * 1024_u64.pow(3);

/// RAM, loop and optical devices are never installation targets.
fn is_virtual(device: &Device) -> bool {
    let name = device.name.trim_start_matches("/dev/");
    ["zram", "loop", "ram", "sr", "rom"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        || name.starts_with("mmcblk") && name.contains("boot")
}

/// Safe to target at all: a real, large enough, unused whole disk.
fn eligible(device: &Device) -> bool {
    device.kind == "disk" && !is_virtual(device) && device.size >= MIN_SIZE && !in_use(device)
}

/// Choose exactly one disk. Explicit serials never bypass eligibility checks.
///
/// Automatic mode (no `veg.disk`) only ever selects a **blank** disk, so a disk
/// holding data (an internal OS, a previous install) is never wiped unless the
/// owner names it by serial.
///
/// # Errors
/// Invalid names, absent/ambiguous matches and unsafe targets abort.
pub fn select(snapshot: &Snapshot, serial: Option<&str>) -> Result<Device, Diagnostic> {
    validate_snapshot(snapshot)?;
    let matches: Vec<_> = snapshot
        .blockdevices
        .iter()
        .filter(|d| match serial {
            Some(s) => d.kind == "disk" && d.serial.as_deref() == Some(s),
            None => eligible(d) && blank(d),
        })
        .collect();
    finish_selection(
        snapshot,
        if serial.is_some() {
            "disk with the chosen serial number"
        } else {
            EMPTY_DISK
        },
        &matches,
    )
}

fn validate_snapshot(snapshot: &Snapshot) -> Result<(), Diagnostic> {
    let fail = |message: String| {
        Diagnostic(format!(
            "{message}\nCandidate disks: {}",
            snapshot.candidates()
        ))
    };
    if !snapshot.blockdevices.iter().all(valid_name) {
        return Err(fail("invalid disk snapshot: unsafe device name".into()));
    }
    for (i, disk) in snapshot.blockdevices.iter().enumerate() {
        if snapshot.blockdevices[..i]
            .iter()
            .any(|d| d.name == disk.name)
        {
            return Err(fail("invalid disk snapshot: repeated device name".into()));
        }
    }
    Ok(())
}

fn finish_selection(
    snapshot: &Snapshot,
    match_kind: &str,
    matches: &[&Device],
) -> Result<Device, Diagnostic> {
    let fail = |message: String| {
        Diagnostic(format!(
            "{message}\nCandidate disks: {}",
            snapshot.candidates()
        ))
    };
    let [device] = matches else {
        let holding_data = snapshot
            .blockdevices
            .iter()
            .filter(|d| eligible(d) && !blank(d))
            .count();
        let mut message = match matches.len() {
            0 => format!("found no {match_kind}"),
            n => format!("found {n} disks where only one may match: {match_kind}"),
        };
        if match_kind == EMPTY_DISK && holding_data > 0 {
            let _ = write!(
                message,
                ". Disks that already hold data: {holding_data}. They are never erased unless you choose them"
            );
        }
        return Err(fail(message));
    };
    if !eligible(device) {
        return Err(fail(
            "the chosen disk is a mounted, installer, virtual or undersized disk".into(),
        ));
    }
    Ok((*device).clone())
}

#[cfg(test)]
mod tests;

// Swap is released later, after proving all storage belongs to the wipe
// target. Real mounts and installer media remain ineligible.
fn allow_swap(device: &mut Device) {
    device
        .mountpoints
        .retain(|m| m.as_deref() != Some("[SWAP]"));
    for child in &mut device.children {
        allow_swap(child);
    }
}

/// Personal config selection; no fallback to cmdline or automatic mode on error.
/// # Errors
/// Rejects invalid snapshots, unsafe targets and any absent/ambiguous match.
#[allow(clippy::too_many_lines)]
pub fn select_target(
    snapshot: &Snapshot,
    target: &veg_common::install_config::Target,
    boot: &str,
) -> Result<Device, Diagnostic> {
    use veg_common::install_config::{Bus, Target};
    validate_snapshot(snapshot)?;
    let mut candidates = Snapshot {
        thunderbolt_attached: snapshot.thunderbolt_attached,
        blockdevices: snapshot
            .blockdevices
            .iter()
            .filter(|d| d.name != boot)
            .cloned()
            .collect(),
    };
    if matches!(target, Target::Serial(_))
        || matches!(target, Target::Rule(t) if t.wipe)
        || matches!(target, Target::Largest(t) if t.wipe)
    {
        for disk in &mut candidates.blockdevices {
            let matches = match target {
                Target::Serial(t) => disk.serial.as_deref() == Some(t.serial.as_str()),
                Target::Rule(t) => {
                    disk.model.as_deref().map(str::trim) == Some(t.rule.model.as_str())
                        && disk.size >= t.rule.min_size
                        && disk.size <= t.rule.max_size
                }
                Target::Largest(_) => {
                    let mut probe = disk.clone();
                    allow_swap(&mut probe);
                    !known_exclusion(&probe)
                }
                Target::Blank(_) => false,
            };
            if matches {
                allow_swap(disk);
            }
        }
    }
    match target {
        Target::Largest(t) => {
            if t.version != 1 || !t.wipe {
                return Err(Diagnostic(
                    "largest target requires version = 1 and wipe = true".into(),
                ));
            }
            if snapshot.thunderbolt_attached != Some(false) {
                return Err(Diagnostic(format!(
                    "the largest internal SSD cannot be chosen safely while a Thunderbolt/USB4 device is attached\n\
                     What to do: unplug all external storage and docks, then start this PC from the stick again.\n\
                     Candidate disks: {}",
                    snapshot.candidates()
                )));
            }
            let ssds: Vec<_> = candidates
                .blockdevices
                .iter()
                .filter(|d| largest_exclusion(d).is_none())
                .collect();
            let max = ssds.iter().map(|d| d.size).max().unwrap_or(0);
            // A disk that could not be proved internal and is at least as large
            // (within 2%) might be the real largest internal SSD: never pick a
            // smaller one instead.
            if let Some(unproved) = candidates.blockdevices.iter().find(|d| {
                largest_exclusion(d).is_some()
                    && !known_exclusion(d)
                    && u128::from(d.size) * 100 >= u128::from(max) * 98
            }) {
                return Err(Diagnostic(format!(
                    "the largest internal SSD cannot be chosen safely: {} is as large as the best candidate, \
                     but its internal, non-removable SSD status could not be proved\nCandidate disks: {}",
                    terminal_text(&unproved.name),
                    snapshot.candidates()
                )));
            }
            // Inclusive 2% of the largest; u128 avoids overflow or rounding gaps.
            let largest: Vec<_> = ssds
                .into_iter()
                .filter(|d| u128::from(d.size) * 100 >= u128::from(max) * 98)
                .collect();
            finish_selection(
                snapshot,
                "largest internal SSD of at least 64 GiB (sizes within 2% count as equal)",
                &largest,
            )
        }
        Target::Blank(_) => select(&candidates, None),
        Target::Serial(t) => select(&candidates, Some(&t.serial)),
        Target::Rule(t) => {
            if !t.wipe {
                return Err(Diagnostic("disk rule requires wipe = true".into()));
            }
            let bus =
                match t.rule.bus {
                    Bus::Usb => return Err(Diagnostic(
                        "disk rules require an internal disk; select external USB disks by serial"
                            .into(),
                    )),
                    Bus::Sata => "sata",
                    Bus::Nvme => "nvme",
                    Bus::Scsi => "scsi",
                    Bus::Virtio => "virtio",
                };
            candidates.blockdevices.retain(|d| {
                let transport = d
                    .tran
                    .as_deref()
                    .or_else(|| d.name.starts_with("/dev/vd").then_some("virtio"));
                d.kind == "disk"
                    && transport == Some(bus)
                    && d.size >= t.rule.min_size
                    && d.size <= t.rule.max_size
                    && d.model.as_deref().map(str::trim) == Some(t.rule.model.as_str())
            });
            let matches: Vec<_> = candidates.blockdevices.iter().collect();
            finish_selection(&candidates, "disk for the bus/size/model rule", &matches)
        }
    }
}

/// Find the whole device backing dracut's live mount, never by config label.
/// # Errors
/// Missing or ambiguous live-media ancestry aborts before config or selection.
pub fn boot_device(snapshot: &Snapshot) -> Result<&Device, Diagnostic> {
    fn live(d: &Device) -> bool {
        d.mountpoints
            .iter()
            .flatten()
            .any(|m| m == "/run/initramfs/live")
            || d.children.iter().any(live)
    }
    let matches: Vec<_> = snapshot.blockdevices.iter().filter(|d| live(d)).collect();
    match matches.as_slice() {
        [d] if valid_name(d) => Ok(d),
        _ => Err(Diagnostic(
            "cannot uniquely identify whole live boot device".into(),
        )),
    }
}

pub mod fleet;

/// Apply at most one disk-serial or DMI override before ordinary safe selection.
/// # Errors
/// Ambiguous overrides or unsafe/ambiguous targets abort.
pub fn select_fleet(
    snapshot: &Snapshot,
    c: &veg_common::install_config::fleet::FleetConfig,
    dmi: &str,
    boot: &str,
) -> Result<Device, Diagnostic> {
    let found = fleet_override(snapshot, c, dmi, boot)?;
    let target = found
        .and_then(|o| o.target.as_ref())
        .unwrap_or(&c.fleet.install.target);
    let disk = select_target(snapshot, target, boot)?;
    if found
        .and_then(|o| o.serial.as_deref())
        .is_some_and(|serial| disk.serial.as_deref() != Some(serial))
    {
        return Err(Diagnostic(
            "serial override target does not match its selector".into(),
        ));
    }
    Ok(disk)
}

/// Resolve the override for selection and console reporting using the same rules.
/// # Errors
/// More than one matching machine selector aborts.
pub fn fleet_override<'a>(
    snapshot: &Snapshot,
    c: &'a veg_common::install_config::fleet::FleetConfig,
    dmi: &str,
    boot: &str,
) -> Result<Option<&'a veg_common::install_config::fleet::Override>, Diagnostic> {
    let mut found = None;
    for o in &c.fleet.overrides {
        if o.dmi
            .as_deref()
            .is_some_and(|id| !dmi.is_empty() && id == dmi)
            || o.serial.as_deref().is_some_and(|serial| {
                snapshot
                    .blockdevices
                    .iter()
                    .any(|d| d.name != boot && d.serial.as_deref() == Some(serial))
            })
        {
            if found.is_some() {
                return Err(Diagnostic("ambiguous machine overrides".into()));
            }
            found = Some(o);
        }
    }
    Ok(found)
}
