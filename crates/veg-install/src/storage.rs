//! Append only to bootc's verified free tail; never shrink a filesystem.
use serde::Deserialize;
use std::{
    io::Write,
    process::{Command, Stdio},
};
use veg_common::install_config::{MIN_POOL_BYTES, POOL_LABEL, POOL_TYPE};

#[derive(Debug, Deserialize)]
struct Report {
    partitiontable: Table,
}
#[derive(Debug, Deserialize)]
struct Table {
    label: String,
    id: String,
    device: String,
    unit: String,
    sectorsize: u64,
    lastlba: u64,
    partitions: Vec<Partition>,
}
#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Partition {
    node: String,
    start: u64,
    size: u64,
    #[serde(rename = "type")]
    kind: String,
    uuid: String,
    name: Option<String>,
    attrs: Option<String>,
}
/// Storage commands after bootc must fail closed rather than hang the installer.
const TIMEOUT: &str = "120";
fn output(program: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new("timeout")
        .args(["--signal=KILL", TIMEOUT, program])
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "{program}: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}
fn table(target: &str) -> Result<Table, String> {
    let report: Report =
        serde_json::from_str(&output("sfdisk", &["--json", target])?).map_err(|e| e.to_string())?;
    let t = report.partitiontable;
    if t.label != "gpt"
        || t.unit != "sectors"
        || ![512, 4096].contains(&t.sectorsize)
        || std::fs::canonicalize(&t.device).map_err(|e| e.to_string())?
            != std::fs::canonicalize(target).map_err(|e| e.to_string())?
    {
        return Err("unexpected installed GPT identity or sector size".into());
    }
    Ok(t)
}
fn append_start(t: &Table, root_gib: u64, disk_bytes: u64) -> Result<u64, String> {
    let (root, system) = t.partitions.split_last().ok_or("missing bootc root")?;
    let esp = match system {
        [esp] => esp,
        [bios, esp]
            if bios
                .kind
                .eq_ignore_ascii_case("21686148-6449-6e6f-744e-656564454649")
                && bios.size == (1 << 20) / t.sectorsize
                && bios.start > 0
                && bios
                    .start
                    .checked_add(bios.size)
                    .is_some_and(|end| end <= esp.start) =>
        {
            esp
        }
        _ => return Err("expected bootc BIOS (optional), ESP and root only".into()),
    };
    let sector = t.sectorsize;
    let mib = (1 << 20) / sector;
    let root_end = root
        .start
        .checked_add(root.size)
        .ok_or("invalid root extent")?;
    let start = root_end.div_ceil(mib) * mib;
    if esp.kind.to_lowercase() != "c12a7328-f81f-11d2-ba4b-00a0c93ec93b"
        || esp.start == 0
        || esp.size == 0
        || esp
            .start
            .checked_add(esp.size)
            .is_none_or(|end| end > root.start)
        || root.size != (root_gib << 30) / sector
        || t.lastlba >= disk_bytes / sector
        || start > t.lastlba
        || t.lastlba - start + 1 < MIN_POOL_BYTES / sector
    {
        return Err("bootc root size, GPT extents or remaining pool space differ from plan".into());
    }
    Ok(start)
}
fn verify_tail(before: &Table, after: &Table, start: u64) -> Result<(), String> {
    if before.id != after.id
        || before.device != after.device
        || before.sectorsize != after.sectorsize
        || before.lastlba != after.lastlba
        || after.partitions.len() != before.partitions.len() + 1
        || after.partitions[..before.partitions.len()] != before.partitions
    {
        return Err("pool append changed existing GPT partitions".into());
    }
    let pool = &after.partitions[before.partitions.len()];
    if pool.start != start
        || pool.size < MIN_POOL_BYTES / after.sectorsize
        || pool.start.checked_add(pool.size) != after.lastlba.checked_add(1)
        || pool.kind.to_lowercase() != POOL_TYPE
        || pool.name.as_deref() != Some(POOL_LABEL)
        || pool.uuid.is_empty()
    {
        return Err("pool partition label, type or extent differs from plan".into());
    }
    Ok(())
}
/// Called after bootc unmounts the target, before personal config handoff.
/// # Errors
/// Any unexpected root layout, changed GPT, signature or failed read-back aborts.
pub fn reserve(target: &str, root_gib: u64, disk_bytes: u64) -> Result<String, String> {
    // sfdisk invents partition node names from its input spelling. Use the
    // physical disk path, not a by-id alias (which may not have partN aliases).
    let physical = std::fs::canonicalize(target).map_err(|e| e.to_string())?;
    let target = physical.to_str().ok_or("invalid target path")?;
    let before = table(target)?;
    let start = append_start(&before, root_gib, disk_bytes)?;
    if output(
        "blkid",
        &[
            "-p",
            "-s",
            "TYPE",
            "-o",
            "value",
            &before.partitions.last().ok_or("missing root")?.node,
        ],
    )?
    .trim()
        != "ext4"
    {
        return Err("installed root is not ext4".into());
    }
    let mut child = Command::new("timeout")
        .args([
            "--signal=KILL",
            TIMEOUT,
            "sfdisk",
            "--append",
            "--lock=yes",
            "--wipe=never",
            "--wipe-partitions=never",
            target,
        ])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    writeln!(
        child.stdin.take().ok_or("sfdisk stdin")?,
        "start={start}, size={}, type={POOL_TYPE}, name={POOL_LABEL}",
        before.lastlba - start + 1
    )
    .map_err(|e| e.to_string())?;
    if !child.wait().map_err(|e| e.to_string())?.success() {
        return Err("pool partition append failed".into());
    }
    output("udevadm", &["settle", "--timeout=30"])?;
    output("sfdisk", &["--verify", target])?;
    let after = table(target)?;
    verify_tail(&before, &after, start)?;
    let pool = &after.partitions[before.partitions.len()];
    let signatures: serde_json::Value =
        serde_json::from_str(&output("wipefs", &["--no-act", "--json", &pool.node])?)
            .map_err(|e| e.to_string())?;
    if !signatures["signatures"]
        .as_array()
        .ok_or("missing wipefs report")?
        .is_empty()
    {
        return Err("reserved pool contains signatures; refusing to erase or use it".into());
    }
    Ok(pool.uuid.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn layout() -> Table {
        serde_json::from_value(serde_json::json!({
            "label":"gpt", "id":"disk-uuid", "device":"/dev/vda", "unit":"sectors", "sectorsize":512,
            "lastlba":419_430_366_u64,
            "partitions":[
                {"node":"/dev/vda1", "start":2048, "size":1_048_576, "type":"C12A7328-F81F-11D2-BA4B-00A0C93EC93B", "uuid":"esp-uuid"},
                {"node":"/dev/vda2", "start":1_050_624, "size":209_715_200, "type":"linux", "uuid":"root-uuid"}
            ]
        })).unwrap()
    }
    #[test]
    fn verified_append_preserves_root_and_uses_full_free_tail() {
        let before = layout();
        let start = append_start(&before, 100, 200 << 30).unwrap();
        assert_eq!(start, 210_765_824);
        let mut after = layout();
        after.partitions.push(Partition {
            node: "/dev/vda3".into(),
            start,
            size: 208_664_543,
            kind: POOL_TYPE.into(),
            uuid: "pool-uuid".into(),
            name: Some(POOL_LABEL.into()),
            attrs: None,
        });
        verify_tail(&before, &after, start).unwrap();
        after.partitions[1].size -= 1;
        assert!(verify_tail(&before, &after, start).is_err());
        after.partitions[1].size += 1;
        after.partitions[2].name = Some("wrong-label".into());
        assert!(verify_tail(&before, &after, start).is_err());
        after.partitions[2].name = Some(POOL_LABEL.into());
        after.partitions[2].kind = "linux".into();
        assert!(verify_tail(&before, &after, start).is_err());
    }
    #[test]
    fn unexpected_bootc_root_or_insufficient_tail_aborts() {
        let mut t = layout();
        assert!(append_start(&t, 99, 200 << 30).is_err());
        t.lastlba = 300_000_000;
        assert!(append_start(&t, 100, 200 << 30).is_err());
        let mut t = layout();
        t.partitions[0].size = 400_000_000;
        assert!(append_start(&t, 100, 200 << 30).is_err());
    }
}

#[cfg(test)]
mod bootc_layout_tests {
    use super::*;
    #[test]
    fn bios_boot_and_two_gib_esp_leave_at_least_64_gib_at_167_gib() {
        let t: Table = serde_json::from_value(serde_json::json!({
            "label":"gpt", "id":"disk-uuid", "device":"/dev/vda", "unit":"sectors", "sectorsize":512,
            "lastlba":350_224_350_u64,
            "partitions":[
                {"node":"/dev/vda1", "start":2048, "size":2048, "type":"21686148-6449-6E6F-744E-656564454649", "uuid":"bios-uuid"},
                {"node":"/dev/vda2", "start":4096, "size":4_194_304, "type":"C12A7328-F81F-11D2-BA4B-00A0C93EC93B", "uuid":"esp-uuid"},
                {"node":"/dev/vda3", "start":4_198_400, "size":209_715_200, "type":"linux", "uuid":"root-uuid"}
            ]
        })).unwrap();
        assert_eq!(append_start(&t, 100, 167 << 30).unwrap(), 213_913_600);
    }
}
