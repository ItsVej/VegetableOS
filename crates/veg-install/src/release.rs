//! Release only storage proven to belong wholly to the selected wipe target.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

const IN_USE: &str =
    "the disk is in use by existing storage; this target does not authorise releasing it";

/// Only config targets can authorise releasing existing storage; a cmdline
/// serial hint (None) and blank selection never grant that authority.
pub fn wipe_authorised(target: Option<&veg_common::install_config::Target>) -> bool {
    use veg_common::install_config::Target;
    target.is_some_and(|target| match target {
        Target::Serial(_) => true,
        Target::Rule(t) => t.wipe,
        Target::Largest(t) => t.wipe,
        Target::Blank(_) => false,
    })
}

/// Target authorises force wiping despite inactive multi-device/RAID/LUKS signatures.
pub fn force_authorised(target: Option<&veg_common::install_config::Target>) -> bool {
    target.is_some_and(veg_common::install_config::Target::force)
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("cannot inspect {}: {e}", path.display()))
}

fn entries(path: &Path) -> Result<Vec<String>, String> {
    fs::read_dir(path)
        .map_err(|e| format!("cannot inspect {}: {e}", path.display()))?
        .map(|e| {
            e.map_err(|e| e.to_string())?
                .file_name()
                .into_string()
                .map_err(|_| "non-UTF-8 storage device".into())
        })
        .collect()
}

fn device_name(path: &str) -> Result<String, String> {
    fs::canonicalize(path)
        .map_err(|e| format!("cannot resolve storage device {path}: {e}"))?
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::to_owned)
        .ok_or_else(|| "invalid storage device path".into())
}

fn contained_groups(
    json: &str,
    physical: &BTreeSet<String>,
) -> Result<BTreeMap<String, String>, String> {
    let json: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let rows = json["report"][0]["pv"]
        .as_array()
        .ok_or("invalid physical volume report")?;
    let field = |row: &serde_json::Value, key: &str| -> Result<String, String> {
        row[key]
            .as_str()
            .map(|s| s.trim().to_owned())
            .ok_or_else(|| format!("missing {key} in physical volume report"))
    };
    let mut groups = BTreeMap::new();
    for row in rows {
        if device_name(&field(row, "pv_name")?).is_ok_and(|pv| physical.contains(&pv)) {
            let uuid = field(row, "vg_uuid")?;
            if !uuid.is_empty() {
                groups.insert(uuid, field(row, "vg_name")?);
            }
        }
    }
    for uuid in groups.keys() {
        for row in rows {
            if field(row, "vg_uuid")? == *uuid
                && !device_name(&field(row, "pv_name")?).is_ok_and(|pv| physical.contains(&pv))
            {
                return Err(format!(
                    "volume group {} spans another disk or has a missing physical volume; refusing to release storage\n\
                     What to do: this disk was used together with another one. Choose another disk, or erase both yourself first.",
                    field(row, "vg_name")?
                ));
            }
        }
    }
    Ok(groups)
}

fn refuse_mounted(block: &Path, proc: &Path, devices: &BTreeSet<String>) -> Result<(), String> {
    let ids = devices
        .iter()
        .map(|d| read(&block.join(d).join("dev")).map(|s| s.trim().to_owned()))
        .collect::<Result<BTreeSet<_>, _>>()?;
    for line in read(&proc.join("self/mountinfo"))?.lines() {
        if line
            .split_whitespace()
            .nth(2)
            .is_some_and(|id| ids.contains(id))
            || line
                .split_once(" - ")
                .and_then(|(_, tail)| tail.split_whitespace().nth(1))
                .is_some_and(|source| device_name(source).is_ok_and(|name| devices.contains(&name)))
        {
            return Err(
                "a partition or storage volume on the target disk is mounted; refusing to install"
                    .into(),
            );
        }
    }
    Ok(())
}

/// Inspect everything before issuing any mutating command. sysfs and proc roots,
/// and the command runner, are supplied explicitly so tests never touch host storage.
#[allow(clippy::too_many_lines)]
pub fn release(
    sys: &Path,
    proc: &Path,
    disk: &str,
    wipe: bool,
    force: bool,
    mut log: impl FnMut(&str),
    mut run: impl FnMut(&str, &[&str]) -> Result<String, String>,
) -> Result<(), String> {
    let name = device_name(disk)?;
    let block = sys.join("class/block");
    let disk_dir = sys.join("block").join(&name);
    let mut physical = BTreeSet::from([name.clone()]);
    for child in entries(&disk_dir)? {
        if disk_dir.join(&child).join("partition").exists() {
            physical.insert(child);
        }
    }
    let mut devices = physical.clone();
    let mut pending: Vec<_> = physical.iter().cloned().collect();
    while let Some(device) = pending.pop() {
        for holder in entries(&block.join(&device).join("holders"))? {
            if devices.insert(holder.clone()) {
                pending.push(holder);
            }
        }
    }
    refuse_mounted(&block, proc, &devices)?;
    let mut swaps = Vec::new();
    for line in read(&proc.join("swaps"))?.lines().skip(1) {
        let mut fields = line.split_whitespace();
        let path = fields.next().ok_or("invalid swap table")?;
        // An active swap file keeps its filesystem mounted. Target filesystems
        // were refused above; never mistake an unrelated filename for a device.
        if fields.next() == Some("file") {
            continue;
        }
        // /proc/swaps escapes whitespace; reject rather than misidentify a device.
        if path.contains('\\') {
            return Err("cannot safely identify an active swap path".into());
        }
        if devices.contains(&device_name(path)?) {
            swaps.push(path.to_owned());
        }
    }
    let holders: Vec<_> = devices.difference(&physical).cloned().collect();
    log(&format!(
        "Target storage found: holders=[{}], swaps=[{}]",
        holders.join(", "),
        swaps.join(", ")
    ));
    // Every erase path, including attended serial selection, consults LVM: an inactive volume group that also spans
    // another disk must be refused rather than silently broken by the wipe.
    let json = run(
        "pvs",
        &[
            "--reportformat",
            "json",
            "--options",
            "pv_name,vg_name,vg_uuid",
        ],
    )?;
    let groups = preserve_publishers(&json, &physical, &mut run)?;
    for (uuid, name) in &groups {
        log(&format!("Found target volume group {name} (uuid={uuid})"));
    }
    // Inactive RAID/encryption can hide dependencies that sysfs cannot prove.
    // Refuse these signatures even when no mapping is active.
    for device in &physical {
        let signatures = run(
            "wipefs",
            &[
                "--no-act",
                "--noheadings",
                "--output",
                "TYPE",
                &format!("/dev/{device}"),
            ],
        )?;
        if signatures.lines().any(|s| {
            matches!(
                s.trim(),
                "crypto_LUKS" | "btrfs" | "zfs_member" | "bcache" | "drbd"
            ) || s.contains("raid")
        }) {
            if force {
                log(&format!(
                    "Multi-device, RAID or encrypted signature on /dev/{device}; force wipe authorised"
                ));
            } else {
                return Err(
                    "RAID or encrypted target storage or multi-device filesystem cannot be proved contained; refusing\n\
                     What to do: to erase this disk anyway, start this PC from the stick again, press `e` in the boot menu, \
                     add veg.force to the end of the line and press Enter.".into(),
                );
            }
        }
    }
    if !wipe && (!holders.is_empty() || !swaps.is_empty()) {
        return Err(IN_USE.into());
    }
    if holders.is_empty() && swaps.is_empty() {
        log("Nothing needed releasing on the target disk");
        return Ok(());
    }
    // Unknown device-mapper/RAID holders are never stopped speculatively. Each
    // LVM holder must match a fully contained VG and have no outside slaves.
    for device in devices.difference(&physical) {
        let uuid = read(&block.join(device).join("dm/uuid"))
            .map_err(|_| format!("unrecognised storage holder {device}; refusing"))?;
        if !groups.keys().any(|vg| {
            uuid.trim()
                .starts_with(&format!("LVM-{}", vg.replace('-', "")))
        }) {
            return Err(format!(
                "unrecognised storage holder {device}; refusing to release storage"
            ));
        }
        for slave in entries(&block.join(device).join("slaves"))? {
            if !devices.contains(&slave) {
                return Err(format!(
                    "storage holder {device} spans another disk; refusing to release storage"
                ));
            }
        }
    }
    for swap in swaps {
        run("swapoff", &[&swap])?;
    }
    for (uuid, name) in groups {
        log(&format!(
            "Deactivating target volume group {name} (uuid={uuid})"
        ));
        // LVM orders deactivation of thin volumes, thin pools and hidden LVs
        // by their dependencies; do not remove dm devices behind LVM's back.
        run("vgchange", &["-an", "--select", &format!("vg_uuid={uuid}")])?;
    }
    run("udevadm", &["settle", "--timeout=30"])?;
    for device in physical {
        if !entries(&block.join(&device).join("holders"))?.is_empty() {
            return Err(
                "target disk still has storage holders after release; refusing to install".into(),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    struct Fixture {
        dir: TempDir,
        disk: String,
        pv: String,
    }
    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            for device in ["sda", "sda1", "dm-0"] {
                fs::create_dir_all(root.join(format!("sys/class/block/{device}/holders"))).unwrap();
                fs::create_dir_all(root.join(format!("sys/class/block/{device}/slaves"))).unwrap();
                fs::write(
                    root.join(format!("sys/class/block/{device}/dev")),
                    if device == "dm-0" {
                        "253:0"
                    } else if device == "sda" {
                        "8:0"
                    } else {
                        "8:1"
                    },
                )
                .unwrap();
            }
            fs::create_dir_all(root.join("sys/block/sda/sda1")).unwrap();
            fs::write(root.join("sys/block/sda/sda1/partition"), "1").unwrap();
            fs::write(root.join("sys/class/block/sda1/holders/dm-0"), "").unwrap();
            fs::write(root.join("sys/class/block/dm-0/slaves/sda1"), "").unwrap();
            fs::create_dir_all(root.join("sys/class/block/dm-0/dm")).unwrap();
            fs::write(root.join("sys/class/block/dm-0/dm/uuid"), "LVM-abc123LV").unwrap();
            fs::create_dir_all(root.join("proc/self")).unwrap();
            fs::write(root.join("proc/self/mountinfo"), "").unwrap();
            fs::write(
                root.join("proc/swaps"),
                "Filename Type Size Used Priority\n",
            )
            .unwrap();
            let disk = root.join("sda").to_str().unwrap().to_owned();
            let pv = root.join("sda1").to_str().unwrap().to_owned();
            fs::write(&disk, "").unwrap();
            fs::write(&pv, "").unwrap();
            fs::write(root.join("sdb1"), "").unwrap();
            Self { dir, disk, pv }
        }
        fn run(&self, wipe: bool, other: bool) -> (Result<(), String>, Vec<String>) {
            let mut rows = vec![
                serde_json::json!({"pv_name":self.dir.path().join("sdb1"), "vg_uuid":"other-456", "vg_name":"unrelated"}),
                serde_json::json!({"pv_name":self.pv,"vg_uuid":"abc-123","vg_name":"old-pool"}),
            ];
            if other {
                rows.push(serde_json::json!({"pv_name":"/missing/other-disk","vg_uuid":"abc-123","vg_name":"old-pool"}));
            }
            let mut actions = Vec::new();
            let result = release(
                &self.dir.path().join("sys"),
                &self.dir.path().join("proc"),
                &self.disk,
                wipe,
                false,
                |_| {},
                |cmd, args| {
                    if cmd == "pvs" {
                        return Ok(serde_json::json!({"report":[{"pv":rows}]}).to_string());
                    }
                    if cmd == "lvs" || cmd == "wipefs" {
                        return Ok(String::new());
                    }
                    actions.push(format!("{cmd} {}", args.join(" ")));
                    if cmd == "vgchange" {
                        fs::remove_file(self.dir.path().join("sys/class/block/sda1/holders/dm-0"))
                            .unwrap();
                    }
                    Ok(String::new())
                },
            );
            (result, actions)
        }
    }
    #[test]
    fn releases_only_a_fully_contained_group_leaving_unrelated_vg_untouched() {
        let f = Fixture::new();
        let (result, actions) = f.run(true, false);
        result.unwrap();
        assert_eq!(
            actions,
            [
                "vgchange -an --select vg_uuid=abc-123",
                "udevadm settle --timeout=30"
            ]
        );
    }
    #[test]
    fn spanning_group_refuses_before_actions() {
        let f = Fixture::new();
        let (result, actions) = f.run(true, true);
        assert!(result.unwrap_err().contains("spans another disk"));
        assert!(actions.is_empty());
    }
    #[test]
    fn mounted_volume_refuses_before_actions() {
        let f = Fixture::new();
        fs::write(
            f.dir.path().join("proc/self/mountinfo"),
            "1 0 253:0 / /mnt rw - ext4 /dev/dm-0 rw\n",
        )
        .unwrap();
        let (result, actions) = f.run(true, false);
        assert!(result.unwrap_err().contains("mounted"));
        assert!(actions.is_empty());
    }
    #[test]
    fn target_swap_stops_before_group_but_other_swap_is_untouched() {
        let f = Fixture::new();
        let other = f.dir.path().join("zram0");
        fs::write(&other, "").unwrap();
        fs::write(
            f.dir.path().join("proc/swaps"),
            format!(
                "Filename Type Size Used Priority\n{} partition 1 0 -2\n{} partition 1 0 -3\n",
                f.pv,
                other.display()
            ),
        )
        .unwrap();
        let elsewhere = f.dir.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        let swapfile = elsewhere.join("sda1");
        fs::write(&swapfile, "").unwrap();
        writeln!(
            fs::OpenOptions::new()
                .append(true)
                .open(f.dir.path().join("proc/swaps"))
                .unwrap(),
            "{} file 1 0 -4",
            swapfile.display()
        )
        .unwrap();
        let (result, actions) = f.run(true, false);
        result.unwrap();
        assert_eq!(actions[0], format!("swapoff {}", f.pv));
        assert_eq!(actions.len(), 3);
        assert!(!actions.iter().any(|a| a.contains("sdb1")));
    }
    #[test]
    fn outside_slave_and_unknown_holder_refuse_before_actions() {
        for unknown in [false, true] {
            let f = Fixture::new();
            if unknown {
                fs::write(
                    f.dir.path().join("sys/class/block/dm-0/dm/uuid"),
                    "CRYPT-unknown",
                )
                .unwrap();
            } else {
                fs::write(f.dir.path().join("sys/class/block/dm-0/slaves/sdb1"), "").unwrap();
            }
            let (result, actions) = f.run(true, false);
            assert!(result.is_err());
            assert!(actions.is_empty());
        }
    }
    #[test]
    fn no_wipe_never_releases_holders() {
        let f = Fixture::new();
        let (result, actions) = f.run(false, false);
        assert_eq!(result.unwrap_err(), IN_USE);
        assert!(actions.is_empty());
    }
    #[test]
    fn btrfs_anonymous_device_is_refused_by_mount_source() {
        let f = Fixture::new();
        let source = f.dir.path().join("dm-0");
        fs::write(&source, "").unwrap();
        fs::write(
            f.dir.path().join("proc/self/mountinfo"),
            format!("1 0 0:42 / /mnt rw - btrfs {} rw\n", source.display()),
        )
        .unwrap();
        let (result, actions) = f.run(true, false);
        assert!(result.unwrap_err().contains("mounted"));
        assert!(actions.is_empty());
    }
    #[test]
    fn inactive_wipe_target_refuses_spanning_group_before_mutation() {
        for (other, ok) in [(false, true), (true, false)] {
            let f = Fixture::new();
            // No active holders: the live system suppressed auto-activation.
            fs::remove_file(f.dir.path().join("sys/class/block/sda1/holders/dm-0")).unwrap();
            let (result, actions) = f.run(true, other);
            assert_eq!(result.is_ok(), ok, "{result:?}");
            if let Err(error) = &result {
                assert!(error.contains("spans another disk"), "{error}");
            }
            assert!(
                actions.is_empty(),
                "inactive storage needs no commands: {actions:?}"
            );
        }
    }
    #[test]
    fn inactive_raid_and_encryption_refuse_before_swapoff() {
        for signature in [
            "linux_raid_member",
            "crypto_LUKS",
            "btrfs",
            "zfs_member",
            "bcache",
            "drbd",
        ] {
            let f = Fixture::new();
            fs::remove_file(f.dir.path().join("sys/class/block/sda1/holders/dm-0")).unwrap();
            fs::write(
                f.dir.path().join("proc/swaps"),
                format!(
                    "Filename Type Size Used Priority\n{} partition 1 0 -2\n",
                    f.pv
                ),
            )
            .unwrap();
            let result = release(
                &f.dir.path().join("sys"),
                &f.dir.path().join("proc"),
                &f.disk,
                true,
                false,
                |_| {},
                |cmd, _| match cmd {
                    "pvs" => Ok(r#"{"report":[{"pv":[]}]}"#.into()),
                    "wipefs" => Ok(signature.into()),
                    _ => panic!("mutation before refusal: {cmd}"),
                },
            );
            assert!(result.unwrap_err().contains("cannot be proved contained"));
        }
    }
    #[test]
    fn non_dm_holder_has_plain_refusal() {
        let f = Fixture::new();
        fs::remove_file(f.dir.path().join("sys/class/block/dm-0/dm/uuid")).unwrap();
        let (result, actions) = f.run(true, false);
        assert_eq!(
            result.unwrap_err(),
            "unrecognised storage holder dm-0; refusing"
        );
        assert!(actions.is_empty());
    }
    #[test]
    fn target_wipe_authority_is_explicit() {
        use veg_common::install_config::Target;
        for (json, expected) in [
            (r#"{"serial":"disk"}"#, true),
            (r#""blank""#, false),
            (
                r#"{"version":1,"largest":"internal-ssd","wipe":true}"#,
                true,
            ),
            (
                r#"{"version":1,"largest":"internal-ssd","wipe":false}"#,
                false,
            ),
            (
                r#"{"rule":{"bus":"sata","min_size":1,"max_size":2,"model":"disk"},"wipe":true}"#,
                true,
            ),
            (
                r#"{"rule":{"bus":"sata","min_size":1,"max_size":2,"model":"disk"},"wipe":false}"#,
                false,
            ),
        ] {
            let target: Target = serde_json::from_str(json).unwrap();
            assert_eq!(wipe_authorised(Some(&target)), expected, "{json}");
        }
        assert!(!wipe_authorised(None)); // veg.disk or generic blank selection

        for (json, expected) in [
            (r#"{"serial":"S4UJNF0MC82269"}"#, false),
            (r#"{"serial":"S4UJNF0MC82269","force":true}"#, true),
            (
                r#"{"version":1,"largest":"internal-ssd","wipe":true}"#,
                false,
            ),
            (
                r#"{"version":1,"largest":"internal-ssd","wipe":true,"force":true}"#,
                true,
            ),
            (
                r#"{"rule":{"bus":"sata","min_size":1,"max_size":2,"model":"disk"},"wipe":true}"#,
                false,
            ),
            (
                r#"{"rule":{"bus":"sata","min_size":1,"max_size":2,"model":"disk"},"wipe":true,"force":true}"#,
                true,
            ),
        ] {
            let target: Target = serde_json::from_str(json).unwrap();
            assert_eq!(force_authorised(Some(&target)), expected, "{json}");
        }
        assert!(!force_authorised(None));
    }
}

fn publisher_absent(report: &str) -> Result<(), String> {
    if report.contains("vegetableos.publisher")
        || report
            .split_whitespace()
            .any(|s| s.starts_with("veg-publisher-"))
    {
        return Err("retained publisher storage: export ledgers and remove receiver volumes manually before reinstall".into());
    }
    Ok(())
}
#[cfg(test)]
mod publisher_tests {
    #[test]
    fn retained_receiver_blocks_reinstall_even_if_inactive() {
        assert!(super::publisher_absent("veg-publisher-demo vegetableos.publisher").is_err());
        assert!(super::publisher_absent("renamed vegetableos.publisher").is_err());
        assert!(super::publisher_absent("veg-publisher-demo").is_err());
        assert!(super::publisher_absent("custom_ws-demo").is_ok());
    }
}

// Even wipe authority cannot discard a retained receiver ledger.
fn preserve_publishers(
    json: &str,
    physical: &BTreeSet<String>,
    run: &mut impl FnMut(&str, &[&str]) -> Result<String, String>,
) -> Result<BTreeMap<String, String>, String> {
    let groups = contained_groups(json, physical)?;
    for name in groups.values() {
        publisher_absent(&run(
            "lvs",
            &["--noheadings", "--options", "lv_name,lv_tags", name],
        )?)?;
    }
    Ok(groups)
}
