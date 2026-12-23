//! Boot mounts for receiver volumes made by the retired publisher. The volumes hold owner
//! repositories and ledgers, so they stay mounted and exported; nothing creates them any more.
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
const POOL: &str = "veg-workspaces/IncusThinPool";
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
fn path(ws: &str) -> PathBuf {
    PathBuf::from(format!("/var/lib/private/vegetableos-publisher-{ws}"))
}
fn mount_unit(ws: &str, p: &BTreeMap<String, String>) -> Result<(String, String), String> {
    // The volume name allowed 17 characters, from systemd's user name limit.
    if ws.len() > 17 || !veg_common::validation::valid_team(ws) {
        return Err("invalid receiver workspace".into());
    }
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
            "[Unit]\nDescription=Node-owned publisher storage\n[Mount]\nWhat=/dev/veg-workspaces/veg-publisher-{ws}\nWhere={}\nType=ext4\nOptions=nodev,nosuid,noexec\n",
            path(ws).display()
        ),
    ))
}
pub(crate) fn generate(output: &Path) -> Result<(), String> {
    generate_from(
        Path::new("/etc/vegetableos/github"),
        output,
        crate::init::sole_private_file,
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
    fn mount_refuses_unsafe_or_long_names() {
        let long = "a".repeat(18);
        for name in ["", "a.b", "a_b", "-bad", "bad-", "A", &long] {
            let mut p = parameters();
            p.insert("storage_lv".into(), format!("veg-publisher-{name}"));
            assert_eq!(
                mount_unit(name, &p).unwrap_err(),
                "invalid receiver workspace",
                "{name}"
            );
        }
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
}
