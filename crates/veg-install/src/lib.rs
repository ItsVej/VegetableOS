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
                "\n  {:<14} {:<5} {:>9.1} GiB  serial {:<20} {state}",
                terminal_text(&d.name),
                terminal_text(&d.kind),
                gib,
                terminal_text(d.serial.as_deref().unwrap_or("-"))
            );
        }
        out
    }
}

// Escape untrusted probe fields without changing the table's own line breaks.
fn terminal_text(value: &str) -> String {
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

/// Smallest disk the installer will target.
const MIN_SIZE: u64 = 64 * 1024_u64.pow(3);

/// RAM, loop and optical devices are never installation targets.
fn is_virtual(device: &Device) -> bool {
    let name = device.name.trim_start_matches("/dev/");
    ["zram", "loop", "ram", "sr", "rom"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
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
            "exact serial match"
        } else {
            "blank eligible disk"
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
        let hint = if match_kind == "blank eligible disk" && holding_data > 0 {
            format!(
                "; {holding_data} eligible disk(s) already hold data and are only installed to when named \
                 explicitly with veg.disk=<serial>"
            )
        } else {
            String::new()
        };
        return Err(fail(format!(
            "expected exactly one {}; found {} (ambiguous or absent){hint}",
            match_kind,
            matches.len()
        )));
    };
    if !eligible(device) {
        return Err(fail(
            "match is a mounted, installer, virtual or undersized disk".into(),
        ));
    }
    Ok((*device).clone())
}

#[cfg(test)]
mod tests;

/// Personal config selection; no fallback to cmdline or automatic mode on error.
/// # Errors
/// Rejects invalid snapshots, unsafe targets and any absent/ambiguous match.
pub fn select_target(
    snapshot: &Snapshot,
    target: &veg_common::install_config::Target,
    boot: &str,
) -> Result<Device, Diagnostic> {
    use veg_common::install_config::{Bus, Target};
    validate_snapshot(snapshot)?;
    let mut candidates = Snapshot {
        blockdevices: snapshot
            .blockdevices
            .iter()
            .filter(|d| d.name != boot)
            .cloned()
            .collect(),
    };
    match target {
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
            finish_selection(&candidates, "bus/size/model rule match", &matches)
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
