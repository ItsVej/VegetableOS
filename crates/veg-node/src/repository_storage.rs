//! Node-owned receiver storage. Never an Incus volume or a workspace snapshot.
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
const POOL: &str = "veg-workspaces/IncusThinPool";
pub(crate) const TAG: &str = "vegetableos.publisher";
const SIZE: &str = "4294967296";
fn command(program: &str, args: &[&str]) -> Result<String, String> {
    #[cfg(test)]
    if let Some(r) = crate::panic::effect(
        "repository-storage-command",
        serde_json::json!([program, args]),
    ) {
        return r.map(|v| v.as_str().unwrap().to_owned());
    }
    crate::workspace::command_status(program, args, None)
}
pub(crate) fn path(ws: &str) -> PathBuf {
    PathBuf::from(format!("/var/lib/private/vegetableos-publisher-{ws}"))
}
pub(crate) fn parameters(
    ws: &str,
    approved_uuid: Option<&str>,
    old: Option<&BTreeMap<String, String>>,
) -> Result<BTreeMap<String, String>, String> {
    if let Some(old) = old.filter(|p| p.contains_key("storage_pool")) {
        return Ok(old
            .iter()
            .filter(|(k, _)| k.starts_with("storage_"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect());
    }
    let automatic = crate::incus::pool()?.is_some();
    parameters_in_pool(ws, approved_uuid, automatic)
}
fn parameters_in_pool(
    ws: &str,
    approved_uuid: Option<&str>,
    automatic: bool,
) -> Result<BTreeMap<String, String>, String> {
    let uuid = approved_uuid.map_or_else(random_uuid, |uuid| Ok(uuid.to_owned()))?;
    if uuid.len() != 36 || !uuid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return Err("invalid filesystem UUID".into());
    }
    Ok(BTreeMap::from([
        (
            "storage_pool".into(),
            if automatic { POOL } else { "manual" }.into(),
        ),
        ("storage_lv".into(), format!("veg-publisher-{ws}")),
        ("storage_bytes".into(), SIZE.into()),
        (
            "storage_uuid".into(),
            if automatic { uuid } else { mounted_uuid(ws)? },
        ),
    ]))
}
fn random_uuid() -> Result<String, String> {
    let digest = veg_common::identity::random_hex(16)?;
    Ok(format!(
        "{}-{}-4{}-8{}-{}",
        &digest[..8],
        &digest[8..12],
        &digest[13..16],
        &digest[17..20],
        &digest[20..32]
    ))
}
fn report(ws: &str) -> Result<String, String> {
    command(
        "/usr/bin/findmnt",
        &[
            "--json",
            "--bytes",
            "--output",
            "SIZE,FSTYPE,UUID,MAJ:MIN",
            "--mountpoint",
            path(ws).to_str().ok_or("storage path")?,
        ],
    )
}
fn mounted_uuid(ws: &str) -> Result<String, String> {
    let report = report(ws)?;
    veg_publisher::provision::validate_capacity(report.as_bytes(), None)?;
    let v: Value = serde_json::from_str(&report).map_err(|e| e.to_string())?;
    let uuid = v["filesystems"][0]["uuid"]
        .as_str()
        .ok_or("filesystem UUID missing")?;
    if uuid.is_empty() || !uuid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return Err("invalid filesystem UUID".into());
    }
    Ok(uuid.into())
}
fn volumes() -> Result<Value, String> {
    serde_json::from_str(&command(
        "/usr/sbin/lvs",
        &[
            "--reportformat",
            "json",
            "--options",
            "lv_name,lv_tags,pool_lv,lv_size",
            "--units",
            "b",
            "--nosuffix",
            "veg-workspaces",
        ],
    )?)
    .map_err(|e| e.to_string())
}
pub(crate) fn preflight(ws: &str, p: &BTreeMap<String, String>, reuse: bool) -> Result<(), String> {
    crate::init::safe_path(&path(ws))?;
    preflight_validated(ws, p, reuse)?;
    if reuse && p["storage_pool"] != "manual" {
        crate::pool::run(&["admit".into()])?;
    }
    Ok(())
}
fn preflight_validated(ws: &str, p: &BTreeMap<String, String>, reuse: bool) -> Result<(), String> {
    if p["storage_pool"] == "manual" || reuse {
        if !reuse {
            empty(&path(ws))?;
        }
        if mounted_uuid(ws)? != p["storage_uuid"] {
            return Err("receiver filesystem UUID drift".into());
        }
        if p["storage_pool"] != "manual" {
            let v = volumes()?;
            let rows = v["report"][0]["lv"].as_array().ok_or("missing LV report")?;
            if !rows.iter().any(|v| {
                v["lv_name"]
                    .as_str()
                    .is_some_and(|n| n.trim() == p["storage_lv"])
                    && v["lv_tags"]
                        .as_str()
                        .is_some_and(|t| t.split(',').any(|t| t.trim() == TAG))
                    && v["lv_size"].as_str().is_some_and(|s| {
                        s.trim().parse::<f64>().is_ok_and(|n| {
                            (n - 4.0 * 1024.0 * 1024.0 * 1024.0).abs() < f64::EPSILON
                        })
                    })
                    && v["pool_lv"]
                        .as_str()
                        .is_some_and(|s| s.trim() == "IncusThinPool")
            }) {
                return Err("receiver LV identity drift".into());
            }
            let device = format!("/dev/veg-workspaces/{}", p["storage_lv"]);
            let expected = command(
                "/usr/bin/lsblk",
                &["--nodeps", "--noheadings", "--output", "MAJ:MIN", &device],
            )?;
            veg_publisher::provision::validate_capacity(
                report(ws)?.as_bytes(),
                Some(expected.trim()),
            )?;
            if command("/usr/sbin/blkid", &["-s", "UUID", "-o", "value", &device])?.trim()
                != p["storage_uuid"]
            {
                return Err("receiver LV UUID drift".into());
            }
        }
        return Ok(());
    }
    let v = volumes()?;
    if v["report"][0]["lv"]
        .as_array()
        .ok_or("missing LV report")?
        .iter()
        .any(|v| {
            v["lv_name"]
                .as_str()
                .is_some_and(|n| n.trim() == p["storage_lv"])
        })
    {
        return Err("receiver LV exists; owner recovery required".into());
    }
    // findmnt exit 1 alone means absent; every other error fails closed.
    let result = std::process::Command::new("/usr/bin/findmnt")
        .args(["--mountpoint", path(ws).to_str().ok_or("storage path")?])
        .output()
        .map_err(|e| e.to_string())?;
    if result.status.code() != Some(1) {
        return Err("receiver path mounted or mount state unavailable".into());
    }
    empty(&path(ws))?;
    crate::pool::publisher_admit()
}
fn empty(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(m)
            if m.is_dir()
                && fs::read_dir(path)
                    .map_err(|e| e.to_string())?
                    .next()
                    .is_none() =>
        {
            Ok(())
        }
        _ => Err("receiver state not empty; owner recovery required".into()),
    }
}
pub(crate) fn provision(ws: &str, p: &BTreeMap<String, String>, reuse: bool) -> Result<(), String> {
    if p["storage_pool"] == "manual" || reuse {
        return preflight(ws, p, true);
    }
    // No force/reuse flag: mkfs is reachable only after this invocation creates the LV.
    preflight(ws, p, false)?;
    command(
        "/usr/sbin/lvcreate",
        &[
            "--autobackup",
            "n",
            "--yes",
            "--virtualsize",
            &format!("{}B", p["storage_bytes"]),
            "--thinpool",
            POOL,
            "--name",
            &p["storage_lv"],
            "--addtag",
            TAG,
        ],
    )?;
    let device = format!("/dev/veg-workspaces/{}", p["storage_lv"]);
    command(
        "/usr/sbin/mkfs.ext4",
        &["-U", &p["storage_uuid"], "-m", "0", &device],
    )?;
    fs::create_dir_all(path(ws)).map_err(|e| e.to_string())?;
    let descriptor = Path::new("/etc/vegetableos/github").join(format!("storage-{ws}.json"));
    let storage: BTreeMap<_, _> = p
        .iter()
        .filter(|(k, _)| k.starts_with("storage_"))
        .collect();
    crate::repository_binding::write(
        &descriptor,
        serde_json::to_string(&storage)
            .map_err(|e| e.to_string())?
            .as_bytes(),
        0o600,
    )?;
    command("/usr/bin/systemctl", &["daemon-reload"])?;
    let (unit, _) = mount_unit(ws, p)?;
    command("/usr/bin/systemctl", &["start", &unit])?;
    // Admission ran before lvcreate/mkfs; do not double-count the new ceiling.
    crate::init::safe_path(&path(ws))?;
    preflight_validated(ws, p, true)
}
fn mount_unit(ws: &str, p: &BTreeMap<String, String>) -> Result<(String, String), String> {
    veg_publisher::receiver_workspace(ws)?;
    let uuid = &p["storage_uuid"];
    if uuid.len() != 36
        || !uuid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
        || p["storage_pool"] != POOL
        || p["storage_lv"] != format!("veg-publisher-{ws}")
        || p["storage_bytes"] != SIZE
    {
        return Err("invalid receiver mount descriptor".into());
    }
    let unit = command(
        "/usr/bin/systemd-escape",
        &[
            "--path",
            "--suffix=mount",
            path(ws).to_str().ok_or("storage path")?,
        ],
    )?;
    let unit = unit.trim().to_owned();
    if unit.contains('/') || Path::new(&unit).extension() != Some(std::ffi::OsStr::new("mount")) {
        return Err("invalid mount unit".into());
    }
    Ok((
        unit,
        format!(
            "[Unit]\nDescription=Node-owned publisher storage\nBefore=veg-publisher-init@{ws}.service veg-publisher@{ws}.service\n[Mount]\nWhat=/dev/veg-workspaces/veg-publisher-{ws}\nWhere={}\nType=ext4\nOptions=nodev,nosuid,noexec\n",
            path(ws).display()
        ),
    ))
}
pub(crate) fn generate(output: &Path) -> Result<(), String> {
    generate_from(
        Path::new("/etc/vegetableos/github"),
        output,
        veg_publisher::private_file,
    )
}
fn generate_from(
    input: &Path,
    output: &Path,
    validate_file: impl Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let entries = match fs::read_dir(input) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.to_string()),
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                eprintln!("receiver storage descriptor: {e}");
                continue;
            }
        };
        let file = entry.file_name();
        let Some(file) = file.to_str() else { continue };
        let Some(ws) = file
            .strip_prefix("storage-")
            .and_then(|s| s.strip_suffix(".json"))
        else {
            continue;
        };
        let result = (|| {
            validate_file(&entry.path())?;
            let p: BTreeMap<String, String> =
                serde_json::from_slice(&fs::read(entry.path()).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            if ![
                "storage_uuid",
                "storage_pool",
                "storage_lv",
                "storage_bytes",
            ]
            .iter()
            .all(|k| p.contains_key(*k))
            {
                return Err("incomplete receiver mount descriptor".into());
            }
            let (unit, body) = mount_unit(ws, &p)?;
            fs::write(output.join(&unit), body).map_err(|e| e.to_string())?;
            let wants = output.join("local-fs.target.wants");
            fs::create_dir_all(&wants).map_err(|e| e.to_string())?;
            std::os::unix::fs::symlink(format!("../{unit}"), wants.join(&unit))
                .map_err(|e| e.to_string())?;
            Ok::<_, String>(())
        })();
        if let Err(e) = result {
            eprintln!("receiver storage descriptor {file}: {e}");
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_nonempty_or_symlink_state() {
        let d = tempfile::tempdir().unwrap();
        empty(d.path()).unwrap();
        fs::write(d.path().join("ledger"), "retain").unwrap();
        assert!(empty(d.path()).is_err());
        let alias = d.path().join("alias");
        std::os::unix::fs::symlink("missing", &alias).unwrap();
        assert!(empty(&alias).is_err());
    }
}

#[cfg(test)]
mod validation_tests {
    use super::*;
    use serde_json::json;
    fn parameters() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("storage_pool".into(), POOL.into()),
            ("storage_lv".into(), "veg-publisher-demo".into()),
            ("storage_bytes".into(), SIZE.into()),
            (
                "storage_uuid".into(),
                "12345678-1234-1234-1234-123456789abc".into(),
            ),
        ])
    }
    #[test]
    fn fresh_uuid_is_random_and_can_be_reused_from_approval() {
        let a = random_uuid().unwrap();
        let b = random_uuid().unwrap();
        assert_ne!(a, b);
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "4");
        let prepared = parameters_in_pool("demo", None, true).unwrap();
        let applied = parameters_in_pool("demo", Some(&prepared["storage_uuid"]), true).unwrap();
        assert_eq!(prepared, applied);
    }
    #[test]
    fn generator_skips_bad_descriptors_and_mounts_exact_lv() {
        use std::os::unix::fs::PermissionsExt;
        let input = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        fs::write(input.path().join("storage-bad.json"), "{}").unwrap();
        fs::write(input.path().join("storage-corrupt.json"), "invalid json").unwrap();
        for name in ["storage-bad.json", "storage-corrupt.json"] {
            fs::set_permissions(input.path().join(name), fs::Permissions::from_mode(0o600))
                .unwrap();
        }
        let insecure = input.path().join("storage-insecure.json");
        fs::write(&insecure, serde_json::to_vec(&parameters()).unwrap()).unwrap();
        fs::set_permissions(&insecure, fs::Permissions::from_mode(0o644)).unwrap();
        let valid = input.path().join("storage-demo.json");
        fs::write(&valid, serde_json::to_vec(&parameters()).unwrap()).unwrap();
        fs::set_permissions(&valid, fs::Permissions::from_mode(0o600)).unwrap();
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, v| {
                assert_eq!(name, "repository-storage-command");
                assert_eq!(v[0], "/usr/bin/systemd-escape");
                Ok(json!("receiver.mount\n"))
            }));
        });
        // Ownership is tested by private_file; temp fixtures exercise every entry failure.
        generate_from(input.path(), output.path(), |p| {
            if fs::metadata(p).unwrap().permissions().mode() & 0o777 != 0o600 {
                return Err("non-private descriptor".into());
            }
            Ok(())
        })
        .unwrap();
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        let body = fs::read_to_string(output.path().join("receiver.mount")).unwrap();
        assert!(body.contains("What=/dev/veg-workspaces/veg-publisher-demo\n"));
        assert!(!body.contains("by-uuid"));
        assert_eq!(
            fs::read_link(output.path().join("local-fs.target.wants/receiver.mount")).unwrap(),
            Path::new("../receiver.mount")
        );
    }
    #[test]
    fn existing_lv_refuses_before_any_format_or_mount() {
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, v| {
                assert_eq!(name, "repository-storage-command");
                assert_eq!(v[0], "/usr/sbin/lvs");
                Ok(json!(
                    json!({"report":[{"lv":[{"lv_name":"veg-publisher-demo"}]}]}).to_string()
                ))
            }));
        });
        assert!(
            preflight_validated("demo", &parameters(), false)
                .unwrap_err()
                .contains("LV exists")
        );
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    }
    #[test]
    fn reuse_requires_mount_and_device_uuid_and_node_owned_tag() {
        for failure in ["", "mount", "device", "tag", "planted"] {
            crate::panic::EFFECT.with(|e|*e.borrow_mut()=Some(Box::new(move |name,v| {
                assert_eq!(name,"repository-storage-command");
                let uuid=if failure=="mount" {"00000000-0000-0000-0000-000000000000"} else {"12345678-1234-1234-1234-123456789abc"};
                match v[0].as_str().unwrap() {
                    "/usr/bin/findmnt"=>Ok(json!(json!({"filesystems":[{"size":4_294_967_296_u64,"fstype":"ext4","uuid":uuid,"maj:min":if failure=="planted" {"253:9"} else {"253:8"}}]}).to_string())),
                    "/usr/bin/lsblk"=>Ok(json!("253:8\n")),
                    "/usr/sbin/lvs"=>Ok(json!(json!({"report":[{"lv":[{"lv_name":"veg-publisher-demo","pool_lv":"IncusThinPool","lv_size":"4294967296","lv_tags":if failure=="tag" {""} else {TAG}}]}]}).to_string())),
                    "/usr/sbin/blkid"=>Ok(json!(if failure=="device" {"other"} else {uuid})),
                    p=>panic!("unexpected mutation {p}"),
                }
            })));
            assert_eq!(
                preflight_validated("demo", &parameters(), true).is_ok(),
                failure.is_empty()
            );
            crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        }
    }
    #[test]
    fn signed_storage_scope_is_preserved_on_rebind() {
        let p = parameters();
        assert_eq!(super::parameters("demo", None, Some(&p)).unwrap(), p);
        for k in [
            "storage_uuid",
            "storage_pool",
            "storage_lv",
            "storage_bytes",
        ] {
            assert!(p.contains_key(k));
        }
    }
}

#[cfg(test)]
pub(crate) fn test_parameters(
    ws: &str,
    approved_uuid: Option<&str>,
) -> Result<BTreeMap<String, String>, String> {
    parameters_in_pool(ws, approved_uuid, true)
}
