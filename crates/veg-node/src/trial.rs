//! A new OS version gets one boot. Only a passed health check makes it permanent, so whatever
//! goes wrong before that, even a kernel that dies, the next start returns to the old version.
use crate::updates::command;
use std::{fs, io::Write, path::Path};

const BOOTCTL: &str = "/usr/bin/bootctl";
const DEFAULT: &str =
    "sys/firmware/efi/efivars/LoaderEntryDefault-4a67b082-0a4c-41cf-b6c7-440b29bb8c4f";

pub(crate) fn root() -> std::path::PathBuf {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return root;
    }
    "/".into()
}
/// The kernel argument that names a deployment.
fn deployment(options: &str) -> Option<&str> {
    options
        .split_whitespace()
        .find(|word| word.starts_with("composefs"))
}
/// Boot entry names and deployments, the one the boot loader prefers first.
fn entries(dir: &Path) -> Result<Vec<(String, String)>, String> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.path().extension().is_none_or(|kind| kind != "conf") {
            continue;
        }
        let name = entry.file_name().into_string().map_err(|_| "entry name")?;
        let text = fs::read_to_string(entry.path()).map_err(|e| e.to_string())?;
        let field = |key: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix(' '))
                .unwrap_or_default()
        };
        if let Some(id) = deployment(field("options")) {
            found.push((field("sort-key").to_owned(), name, id.to_owned()));
        }
    }
    found.sort();
    Ok(found.into_iter().map(|(_, name, id)| (name, id)).collect())
}
/// Runs at shutdown, right after bootc wrote the new version's boot entry.
pub(crate) fn arm() -> Result<(), String> {
    if !crate::updates::awaits_first_boot()? {
        return Ok(());
    }
    let running = running()?;
    let entries = entries(&root().join("boot/loader/entries"))?;
    let (next, _) = entries
        .first()
        .filter(|(_, id)| *id != running)
        .ok_or("no new version to boot")?;
    let (current, _) = entries
        .iter()
        .find(|(_, id)| *id == running)
        .ok_or("the running version has no boot entry")?;
    // A new version that cannot even be loaded must not wait for someone at the menu.
    if let Err(e) = restart_on_loader_errors() {
        eprintln!("veg-node: update-trial: {e}");
    }
    // In this order, losing power between the two starts the old version.
    command(BOOTCTL, &["set-default", current])?;
    command(BOOTCTL, &["set-oneshot", next]).map(drop)
}
fn running() -> Result<String, String> {
    let cmdline = fs::read_to_string(root().join("proc/cmdline")).map_err(|e| e.to_string())?;
    Ok(deployment(&cmdline)
        .ok_or("running version unknown")?
        .to_owned())
}
fn restart_on_loader_errors() -> Result<(), String> {
    let path = root().join("boot/loader/loader.conf");
    let mut text = match fs::read_to_string(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        text => text.map_err(|e| format!("loader.conf: {e}"))?,
    };
    if text.lines().any(|line| line.starts_with("reboot-on-error")) {
        return Ok(());
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str("reboot-on-error yes\n");
    let write = || {
        let mut file = tempfile::NamedTempFile::new_in(root().join("boot/loader"))?;
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(&path).map_err(|e| e.error)
    };
    write().map(drop).map_err(|e| format!("loader.conf: {e}"))
}
/// Whether the next start goes back to the version from before the update by itself.
pub(crate) fn armed() -> bool {
    let check = || {
        let variable = fs::read(root().join(DEFAULT)).ok()?;
        // Four bytes of attributes, then the entry's name in UTF-16.
        let name: Vec<u16> = variable
            .get(4..)?
            .as_chunks()
            .0
            .iter()
            .map(|unit| u16::from_le_bytes(*unit))
            .take_while(|c| *c != 0)
            .collect();
        let name = String::from_utf16(&name).ok()?;
        let entries = entries(&root().join("boot/loader/entries")).ok()?;
        let (_, id) = entries.into_iter().find(|(entry, _)| *entry == name)?;
        Some(id != running().ok()?)
    };
    check().unwrap_or(false)
}
/// Keep booting the version that runs now.
pub(crate) fn settle() -> Result<(), String> {
    if !root().join(DEFAULT).exists() {
        return Ok(());
    }
    command(BOOTCTL, &["set-default", ""]).map(drop)
}

/// Boot entries for `old` and `new`, one of them running, and the firmware's own default.
#[cfg(test)]
pub(crate) fn test_boot(root: &Path, running: &str, default: &str) {
    fs::create_dir_all(root.join("proc")).unwrap();
    let cmdline = format!("rw composefs.digest=v1:{running}\n");
    fs::write(root.join("proc/cmdline"), cmdline).unwrap();
    tests::entry(root, "bootc_fedora-44-0.conf", "old", "1");
    tests::entry(root, "bootc_fedora-44-1.conf", "new", "0");
    let mut variable = vec![7, 0, 0, 0];
    for unit in format!("{default}\0").encode_utf16() {
        variable.extend(unit.to_le_bytes());
    }
    fs::create_dir_all(root.join(DEFAULT).parent().unwrap()).unwrap();
    fs::write(root.join(DEFAULT), variable).unwrap();
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{cell::RefCell, rc::Rc};

    pub(super) fn entry(root: &Path, name: &str, id: &str, sort: &str) {
        let dir = root.join("boot/loader/entries");
        fs::create_dir_all(&dir).unwrap();
        let text = format!(
            "title Fedora\nversion 44\noptions rw console=tty0 composefs.digest=v1:{id}\nsort-key bootc-fedora-{sort}\n"
        );
        fs::write(dir.join(name), text).unwrap();
    }
    #[test]
    fn only_an_approved_new_version_boots_on_trial() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.into()));
        let calls = Rc::new(RefCell::new(Vec::new()));
        let seen = calls.clone();
        crate::panic::EFFECT.with(|f| {
            *f.borrow_mut() = Some(Box::new(move |_, args| {
                seen.borrow_mut().push(args);
                Ok(json!(""))
            }));
        });
        fs::create_dir_all(root.join("proc")).unwrap();
        fs::write(root.join("proc/cmdline"), "rw composefs.digest=v1:old\n").unwrap();
        entry(root, "bootc_fedora-44-0.conf", "old", "1");
        entry(root, "bootc_fedora-44-1.conf", "new", "0");
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
        let record = |state: &str, pending: bool, boot: &str| {
            fs::write(
                root.join("update.json"),
                json!({"state":state,"pending_health":pending,"boot_id":boot}).to_string(),
            )
            .unwrap();
        };
        // An owner's own bootc command, and the way back from a failed update, are final.
        // So is a trial whose kernel died before anything could record that.
        for (state, pending, boot) in [
            ("healthy", false, &*boot),
            ("rollback_requested", true, &boot),
            ("restarting", true, "an earlier start"),
        ] {
            record(state, pending, boot);
            arm().unwrap();
            assert!(calls.borrow().is_empty());
        }
        record("restarting", true, &boot);
        arm().unwrap();
        assert_eq!(
            *calls.borrow(),
            [
                json!(["set-default", "bootc_fedora-44-0.conf"]),
                json!(["set-oneshot", "bootc_fedora-44-1.conf"])
            ]
        );
        let config = root.join("boot/loader/loader.conf");
        assert_eq!(
            fs::read_to_string(&config).unwrap(),
            "reboot-on-error yes\n"
        );
        fs::write(&config, "timeout 3\nreboot-on-error auto").unwrap();
        arm().unwrap();
        assert!(fs::read_to_string(&config).unwrap().ends_with("auto"));

        // Nothing new was written: keep starting what runs.
        calls.borrow_mut().clear();
        entry(root, "bootc_fedora-44-1.conf", "old", "0");
        assert!(arm().is_err());
        assert!(calls.borrow().is_empty());

        settle().unwrap();
        assert!(calls.borrow().is_empty());
        assert!(!armed());
        test_boot(root, "new", "bootc_fedora-44-0.conf");
        assert!(armed());
        // Someone's own default is no way back from the version that it starts.
        test_boot(root, "new", "bootc_fedora-44-1.conf");
        assert!(!armed());
        settle().unwrap();
        assert_eq!(*calls.borrow(), [json!(["set-default", ""])]);
        crate::panic::EFFECT.with(|f| *f.borrow_mut() = None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
    }
}
