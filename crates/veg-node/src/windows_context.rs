//! A read-only, per-workspace delivery disc. Windows applies it in the user's session.
use crate::{incus::api, windows_setup, workspace};
use serde_json::{Value, json};

pub(crate) const DEVICE: &str = "context";
const REVISION: &str = "user.vegetableos.context-revision";
const INSTALL: &str = include_str!("../../../templates/windows-11/install-context.ps1");
const ENABLE: &str = include_str!("../../../templates/windows-11/enable-context.ps1");
const SYNC: &str = include_str!("../../../templates/windows-11/sync-context.ps1");
const SSH: &str = include_str!("../../../templates/windows-11/enable-ssh.ps1");
const CONFIGURE_SSH: &str = include_str!("../../../templates/windows-11/configure-access.ps1");
const CHECK_SSH: &str = include_str!("../../../templates/windows-11/check-access.ps1");
const SSH_ACL: &str = include_str!("../../../templates/windows-11/ssh-directory.ps1");

fn volume(instance: &Value) -> Result<String, String> {
    Ok(format!(
        "win-context-{}",
        windows_setup::identity(instance)?
    ))
}

pub(crate) fn device(instance: &Value) -> Result<Value, String> {
    Ok(
        json!({"type":"disk","pool":"workspaces","source":volume(instance)?,"io.bus":"usb","readonly":"true"}),
    )
}

fn attached(instance: &Value) -> Result<bool, String> {
    let current = &instance["expanded_devices"][DEVICE];
    if current.is_null() {
        Ok(false)
    } else if *current == device(instance)? {
        Ok(true)
    } else {
        Err("Windows instructions device changed".into())
    }
}

fn checked_volume(instance: &Value, path: &str, name: &str) -> Result<Option<Value>, String> {
    let current = api("GET", path, None, true)?;
    if let Some(ref volume) = current
        && (volume["content_type"] != "iso"
            || volume["used_by"].as_array().is_none_or(|refs| {
                refs.iter().any(|r| {
                    r != &format!("/1.0/instances/{name}")
                        && r != &format!("/1.0/instances/{name}?project=default")
                })
            }))
    {
        return Err("Windows instructions volume changed".into());
    }
    if current.is_none() && attached(instance)? {
        return Err("Windows instructions volume is missing".into());
    }
    Ok(current)
}

/// The caller holds the workspace lock and has validated the instance layout.
pub(crate) fn deliver(name: &str, instance: &Value) -> Result<(), String> {
    let attached = attached(instance)?;
    let payload = crate::instructions::windows_context(name)?.to_string();
    let owner_keys = crate::t3_access::windows_owner_keys().unwrap_or_default();
    let address = crate::windows_workspace::reserved_address(name)?
        .ok_or("Windows workspace address unavailable")?;
    let ssh = json!({"address":address,"gateway":veg_common::egress::HOST}).to_string();
    let revision = veg_common::identity::digest_hex(
        format!("{payload}\n{INSTALL}\n{ENABLE}\n{SYNC}\n{SSH}\n{CONFIGURE_SSH}\n{CHECK_SSH}\n{SSH_ACL}\n{ssh}\n{owner_keys}").as_bytes(),
    );
    let volume = volume(instance)?;
    let path = format!("/storage-pools/workspaces/volumes/custom/{volume}");
    let existing = checked_volume(instance, &path, name)?;
    let changed = existing
        .as_ref()
        .is_none_or(|v| v["config"][REVISION] != revision);
    if changed {
        let dir =
            tempfile::tempdir_in(workspace::runtime_directory()?).map_err(|e| e.to_string())?;
        let disc = dir.path().join("disc");
        std::fs::create_dir(&disc).map_err(|e| e.to_string())?;
        for (file, text) in [
            ("context.json", payload.as_str()),
            ("install-context.ps1", INSTALL),
            ("enable-context.ps1", ENABLE),
            ("sync-context.ps1", SYNC),
            ("enable-ssh.ps1", SSH),
            ("configure-access.ps1", CONFIGURE_SSH),
            ("check-access.ps1", CHECK_SSH),
            ("ssh-directory.ps1", SSH_ACL),
            ("ssh.json", ssh.as_str()),
            ("owner-keys.txt", owner_keys.as_str()),
        ] {
            windows_setup::private_file(&disc.join(file), text.as_bytes())?;
        }
        let iso = dir.path().join("context.iso");
        let iso = iso
            .to_str()
            .ok_or("invalid Windows instructions disc path")?;
        workspace::command_status(
            "/usr/bin/xorriso",
            &[
                "-as",
                "mkisofs",
                "-quiet",
                "-V",
                "VEGINSTR",
                "-J",
                "-R",
                "-o",
                iso,
                disc.to_str().ok_or("invalid disc path")?,
            ],
            None,
        )?;
        if attached {
            detach(name)?;
        }
        if existing.is_some() {
            api("DELETE", &path, None, false)?;
        }
        workspace::command_status(
            "/usr/bin/incus",
            &[
                "storage",
                "volume",
                "import",
                "workspaces",
                iso,
                &volume,
                "--type=iso",
                "--quiet",
            ],
            None,
        )?;
        api(
            "PATCH",
            &path,
            Some(&json!({"config":{(REVISION):revision}})),
            false,
        )?;
    }
    if changed || !attached {
        workspace::command_status(
            "/usr/bin/incus",
            &[
                "config",
                "device",
                "add",
                name,
                DEVICE,
                "disk",
                "pool=workspaces",
                &format!("source={volume}"),
                "io.bus=usb",
                "readonly=true",
            ],
            None,
        )?;
    }
    Ok(())
}

fn detach(name: &str) -> Result<(), String> {
    workspace::command_status(
        "/usr/bin/incus",
        &["config", "device", "remove", name, DEVICE],
        None,
    )?;
    Ok(())
}

/// Only the owner shell on this node can connect stdin/stdout to a Windows workspace.
pub(crate) fn ssh_proxy(name: &str) -> Result<(), String> {
    use std::{
        io,
        net::{Shutdown, SocketAddr, TcpStream},
        time::Duration,
    };
    if !rustix::process::geteuid().is_root() {
        return Err("Windows SSH proxy requires effective uid 0".into());
    }
    workspace::validate_name(name)?;
    let guard = workspace::operation_lock()?;
    crate::panic::allow_operations()?;
    let address = crate::windows_workspace::reserved_address(name)?
        .ok_or("Windows workspace address unavailable")?;
    let vm = api("GET", &format!("/instances/{name}"), None, false)?
        .ok_or("Windows workspace not found")?;
    crate::windows_workspace::validate(&vm, name, Some(&address))?;
    if vm["status_code"] != 103 || vm["expanded_devices"]["eth0"]["ipv4.address"] != address {
        return Err("Start the Windows workspace before connecting over SSH.".into());
    }
    let endpoint: SocketAddr = format!("{address}:22")
        .parse()
        .map_err(|_| "invalid Windows workspace address")?;
    let mut peer = TcpStream::connect_timeout(&endpoint, Duration::from_secs(5))
        .map_err(|_| "Windows OpenSSH is not reachable. Enable SSH from the workspace desktop.")?;
    drop(guard);
    let mut writer = peer.try_clone().map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut writer);
        let _ = writer.shutdown(Shutdown::Write);
    });
    io::copy(&mut peer, &mut io::stdout().lock()).map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) fn forget(name: &str, instance: &Value) -> Result<(), String> {
    let volume = match volume(instance) {
        Ok(volume) => volume,
        Err(_) if instance["expanded_devices"][DEVICE].is_null() => return Ok(()),
        Err(error) => return Err(error),
    };
    let path = format!("/storage-pools/workspaces/volumes/custom/{volume}");
    if checked_volume(instance, &path, name)?.is_some() {
        if attached(instance)? {
            detach(name)?;
        }
        api("DELETE", &path, None, false)?;
    }
    Ok(())
}

#[test]
fn context_disk_is_bound_to_the_windows_instance() {
    let mut vm = json!({"config":{"volatile.uuid":"ae994ccb-9a08-474f-a4fd-61549391c1b5"}});
    vm["expanded_devices"][DEVICE] = device(&vm).unwrap();
    assert!(attached(&vm).unwrap());
    vm["expanded_devices"][DEVICE]["readonly"] = json!("false");
    assert!(attached(&vm).is_err());
}
