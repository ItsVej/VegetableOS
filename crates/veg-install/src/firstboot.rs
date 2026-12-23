//! One-shot configuration. Commands never receive secret values and their output
//! is discarded by the production runner. Only static step names reach facts.
use rustix::fs::{Mode, OFlags};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
use veg_common::install_config::{InstallConfig, Role};
use zeroize::Zeroizing;

pub const PENDING: &str = "var/lib/vegetableos/firstboot.toml";
pub const RESULT: &str = "var/lib/vegetableos/firstboot-result";
const INTERRUPTED: &str = "failed:interrupted\n";
pub const ACCESS_CHECK_COMMAND: &str = "install -o root -g root -m 0600 /etc/cloudflared/config.yml /etc/cloudflared/ACCESS-POLICY-VERIFIED";
type Result<T> = std::result::Result<T, &'static str>;

/// Atomically publish private state; never leave a permissive intermediate file.
/// # Errors
/// Removes a stale staging file after power loss; fails on writes or sync errors.
pub fn private_write(path: &Path, text: &str) -> std::io::Result<()> {
    private_write_bytes(path, text.as_bytes())
}
/// # Errors
/// As `private_write`.
pub fn private_write_bytes(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    no_symlink_ancestors(path)?;
    fs::create_dir_all(parent)?;
    let temp = path.with_extension("pending");
    remove_stale(&temp)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        File::open(parent)?.sync_all()
    })();
    let _ = fs::remove_file(temp);
    result
}

fn no_symlink_ancestors(path: &Path) -> std::io::Result<()> {
    for ancestor in path.ancestors() {
        if fs::symlink_metadata(ancestor).is_ok_and(|m| m.is_symlink()) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
    }
    Ok(())
}
fn remove_stale(temp: &Path) -> std::io::Result<()> {
    match fs::remove_file(temp) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

// Interrupted transactions do not reapply destinations, so remove their private
// staging copies explicitly rather than waiting for another private_write.
fn cleanup_staging(root: &Path) -> std::io::Result<()> {
    for relative in [
        RESULT,
        crate::fleet::STATE,
        crate::fleet::PRIVATE_KEY,
        crate::fleet::PUBLIC_KEY,
        crate::fleet::DISCOVERY,
        "etc/hostname",
        "etc/vegetableos/role",
        "var/roothome/.ssh/authorized_keys",
        "etc/NetworkManager/system-connections/vegetableos-wifi.nmconnection",
        "var/lib/vegetableos/adoption.json",
        "etc/ssh/vegetableos-owner.keys",
        "etc/sudoers.d/vegetableos-owner",
        "etc/sudoers.d/vegetableos-owner.pending",
        "etc/vegetableos/owner-user",
        "etc/ssh/sshd_config.d/05-vegetableos-root.conf",
        "run/vegetableos/owner-password",
    ] {
        let dest = root.join(relative);
        no_symlink_ancestors(&dest)?;
        remove_stale(&dest.with_extension("pending"))?;
        let pending = dest.with_file_name(format!(
            "{}.pending",
            dest.file_name().unwrap_or_default().to_string_lossy()
        ));
        no_symlink_ancestors(&pending)?;
        remove_stale(&pending)?;
    }
    // A useradd that lost power leaves these, and nothing else edits accounts this early.
    for name in ["passwd", "shadow", "group", "gshadow", "subuid", "subgid"] {
        remove_stale(&root.join(format!("etc/{name}.lock")))?;
    }
    let identity = root.join("etc/vegetableos/operator-access.pending.json");
    no_symlink_ancestors(&identity)?;
    remove_stale(&identity)?;
    remove_stale(&identity.with_extension("pending"))?;
    let password = root.join("run/vegetableos/owner-password");
    no_symlink_ancestors(&password)?;
    remove_stale(&password)?;
    let homes = root.join("var/home");
    no_symlink_ancestors(&homes)?;
    if homes.exists() {
        for entry in fs::read_dir(homes)? {
            let entry = entry?;
            if veg_common::install_config::valid_owner_username(
                &entry.file_name().to_string_lossy(),
            ) {
                let staging = entry.path().join(".ssh/authorized_keys.pending");
                no_symlink_ancestors(&staging)?;
                remove_stale(&staging)?;
            }
        }
    }
    if let Some(name) = veg_common::owner_user::configured(root) {
        let dest = root.join(format!("var/home/{name}/.ssh/authorized_keys"));
        no_symlink_ancestors(&dest)?;
        remove_stale(&dest.with_extension("pending"))?;
        let pending = dest.with_file_name(format!(
            "{}.pending",
            dest.file_name().unwrap_or_default().to_string_lossy()
        ));
        no_symlink_ancestors(&pending)?;
        remove_stale(&pending)?;
    }
    let cloudflared = root.join("etc/cloudflared");
    no_symlink_ancestors(&cloudflared)?;
    if cloudflared.exists() {
        for entry in fs::read_dir(cloudflared)? {
            let temp = entry?.path();
            if temp.extension().is_some_and(|e| e == "pending") {
                remove_stale(&temp)?;
            }
        }
    }
    Ok(())
}

fn path(root: &Path, relative: &str) -> PathBuf {
    root.join(relative)
}
fn write(root: &Path, relative: &str, text: &str) -> Result<()> {
    private_write(&path(root, relative), text).map_err(|_| "write")?;
    Ok(())
}

// NetworkManager's keyfile string escaping, including leading/trailing spaces.
fn escape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\\' => "\\\\".into(),
            ' ' => "\\s".into(),
            _ => c.to_string(),
        })
        .collect()
}

#[allow(clippy::too_many_lines, clippy::format_collect)] // Ordered transaction; SSID is <=32 bytes.
fn apply(
    c: &InstallConfig,
    root: &Path,
    run: &mut impl FnMut(&str, &[&str]) -> Result<()>,
) -> Result<()> {
    write(root, "etc/hostname", &format!("{}\n", c.machine.hostname))?;
    write(
        root,
        "etc/vegetableos/role",
        if c.machine.role == Role::Hub {
            "hub\n"
        } else {
            "node\n"
        },
    )?;
    for relative in ["etc/hostname", "etc/vegetableos/role"] {
        fs::set_permissions(path(root, relative), fs::Permissions::from_mode(0o644))
            .map_err(|_| "write")?;
    }
    fs::set_permissions(
        path(root, "etc/vegetableos"),
        fs::Permissions::from_mode(0o755),
    )
    .map_err(|_| "write")?;
    let keys = c
        .owner
        .ssh_keys
        .iter()
        .map(|key| veg_common::validation::public_key(key).map_err(|_| "owner-keys"))
        .collect::<Result<String>>()?;
    veg_common::owner_user::provision(root, &c.owner, &keys, run)?;
    let owner_keys_path = "/etc/ssh/vegetableos-owner.keys";
    veg_common::owner_user::configure_ssh(root, run)?;
    if let Some(wifi) = &c.network.wifi {
        let text = Zeroizing::new(format!(
            "[connection]\nid=vegetableos-wifi\nuuid=bf665b11-5b77-4ff0-9705-b1c50fa2d017\ntype=wifi\nautoconnect=true\n[wifi]\nmode=infrastructure\nssid={}\n[wifi-security]\nkey-mgmt=wpa-psk\npsk={}\n[ipv4]\nmethod=auto\n[ipv6]\nmethod=auto\n",
            wifi.ssid
                .as_bytes()
                .iter()
                .map(|b| format!("{b};"))
                .collect::<String>(),
            escape(wifi.passphrase.expose())
        ));
        write(
            root,
            "etc/NetworkManager/system-connections/vegetableos-wifi.nmconnection",
            &text,
        )?;
    }
    run(
        "restorecon",
        &["-RF", "/etc/hostname", "/etc/vegetableos", "/var/home"],
    )?;
    if c.network.wifi.is_some() {
        run(
            "restorecon",
            &["-RF", "/etc/NetworkManager/system-connections"],
        )?;
    }
    run(
        "hostnamectl",
        &["set-hostname", "--transient", &c.machine.hostname],
    )
    .map_err(|_| "hostname")?;
    if c.machine.role == Role::Hub {
        let mut args = vec![
            "init",
            "--hub",
            "--defer-services",
            "--owner-ssh-key",
            owner_keys_path,
            "--hostname",
            &c.machine.hostname,
        ];
        if let Some(cf) = &c.cloudflare {
            write(
                root,
                &format!("etc/cloudflared/{}.json", cf.tunnel_id),
                cf.credentials_json.expose(),
            )?;
            run("restorecon", &["-RF", "/etc/cloudflared"])?;
            args.extend([
                "--tunnel-id",
                &cf.tunnel_id,
                "--ssh-hostname",
                &cf.ssh_hostname,
                "--access-team",
                &cf.access_team,
                "--access-aud",
                &cf.access_aud,
            ]);
        }
        // Settings must exist before init, the single config writer, renders ingress.
        if let Some(cf) = &c.cloudflare
            && let Some(owner) = &cf.owner_access
        {
            write(
                root,
                "etc/vegetableos/owner-access.json",
                &serde_json::to_string(owner).map_err(|_| "owner-access")?,
            )?;
        }
        if let Some(cf) = &c.cloudflare
            && let Some(bootstrap) = &cf.owner_bootstrap
        {
            write(
                root,
                "var/lib/vegetableos/owner-bootstrap.json",
                &serde_json::to_string(bootstrap).map_err(|_| "bootstrap encoding")?,
            )?;
        }
        // Old verified media include the public fleet MCP ingress in their digest.
        // Preserve that shared route, but never import the retired Assistant secret.
        if let Some(identity) = c
            .cloudflare
            .as_ref()
            .and_then(|cf| cf.operator_access.as_ref())
        {
            identity
                .validate()
                .map_err(|_| "legacy MCP identity is invalid; rerun veg cloudflare setup")?;
            write(root, "etc/vegetableos/fleet-mcp.json", &serde_json::to_string(&serde_json::json!({"access":identity.access,"service_identity":identity.access_client_id.expose()})).map_err(|_| "legacy MCP configuration")?)?;
        }
        run("veg-node", &args).map_err(|_| "hub-init")?;
        if let Some(cf) = &c.cloudflare {
            let bytes = fs::read(root.join("etc/cloudflared/config.yml")).unwrap_or_default();
            match veg_common::tunnel::verified(cf, &bytes) {
                Ok(()) => {
                    let text = std::str::from_utf8(&bytes).map_err(|_| "tunnel-config")?;
                    write(root, "etc/cloudflared/ACCESS-POLICY-VERIFIED", text)?;
                    run("restorecon", &["-RF", "/etc/cloudflared"])?;
                    run("systemctl", &["enable", "vegetableos-cloudflared.service"])
                        .map_err(|_| "tunnel-enable")?;
                    run(
                        "systemctl",
                        &["--no-block", "start", "vegetableos-cloudflared.service"],
                    )
                    .map_err(|_| "tunnel-enable")?;
                    write(
                        root,
                        "var/lib/vegetableos/tunnel-result",
                        "Access verified; tunnel enabled\n",
                    )?;
                }
                Err(reason) => {
                    eprintln!(
                        "Rerun owner-side setup to obtain a verified hub block, or complete the manual Access checks and run: {ACCESS_CHECK_COMMAND}"
                    );
                    write(
                        root,
                        "var/lib/vegetableos/tunnel-result",
                        &format!("{reason}\n"),
                    )?;
                }
            }
        }
        // init stops SSH while changing policy. Requeue it without waiting on
        // this service's Before=sshd ordering; the result gate opens after commit.
        run("systemctl", &["--no-block", "start", "sshd.service"]).map_err(|_| "hub-init")?;
    } else if let Some(a) = &c.adoption {
        // Phase 8 consumes this private JSON; it is not an adoption approval.
        let adoption = Zeroizing::new(serde_json::to_string(a).map_err(|_| "adoption")?);
        write(root, "var/lib/vegetableos/adoption.json", &adoption)?;
        run("restorecon", &["-RF", "/var/lib/vegetableos"])?;
    }
    Ok(())
}

/// The files are back. The hub's own must belong to it, and the owner's passkey goes into a new
/// authorization store: approvals that were waiting on the old disk died with it.
fn continue_as_hub(root: &Path, run: &mut impl FnMut(&str, &[&str]) -> Result<()>) -> Result<()> {
    let state = format!("/{}", crate::fleet::HUB_STATE);
    run("chown", &["-R", "veg-hub:veg-hub", &state])?;
    run("restorecon", &["-RF", &state])?;
    let owner = format!("/{}", crate::fleet::RESTORED_OWNER);
    run("veg-node", &["approve", "pin-owner", &owner])?;
    fs::remove_file(root.join(crate::fleet::RESTORED_OWNER)).map_err(|_| "restore")
}

/// Destroy the secrets but keep the transport present, so the remote access gate stays
/// closed; a later boot records a failure.
fn empty_transport(pending: &Path) -> Result<()> {
    if !fs::symlink_metadata(pending).is_ok_and(|m| m.is_file()) {
        return Err("cleanup");
    }
    rustix::fs::open(
        pending,
        OFlags::WRONLY | OFlags::TRUNC | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(std::io::Error::from)
    .and_then(|fd| File::from(fd).sync_all())
    .map_err(|_| "cleanup")
}
/// Let neighbours find a hub: the last step of setting one up.
fn publish_discovery(root: &Path) -> Result<()> {
    let path = root.join(crate::fleet::DISCOVERY);
    if !path.exists() {
        return Ok(());
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))
        .and_then(|()| File::open(&path)?.sync_all())
        .map_err(|_| "fleet-public")
}

/// Run to a recorded result once. A run cut short by power loss starts again from
/// the same config on the next boot: every step replaces its own destination, and
/// remote access stays closed until the result is `ok`. A step that failed is final,
/// so no retry can silently widen partially applied state.
/// # Errors
/// Returns only static step identifiers; never parser or command output.
pub fn consume(root: &Path, mut run: impl FnMut(&str, &[&str]) -> Result<()>) -> Result<()> {
    let pending = path(root, PENDING);
    let result = path(root, RESULT);
    // The installer's handoff may have lost power before its rename; the unit
    // also starts when only this temp exists (see vegetableos-firstboot.service).
    remove_stale(&pending.with_extension("pending")).map_err(|_| "cleanup")?;
    let resumed = result.exists();
    if resumed {
        let status = fs::read_to_string(&result).unwrap_or_default();
        if status == "ok\n" {
            return remove_stale(&pending).map_err(|_| "cleanup");
        }
        // Only failed or interrupted runs can leave private staging copies.
        cleanup_staging(root).map_err(|_| "cleanup")?;
        if status != INTERRUPTED || !pending.exists() {
            remove_stale(&pending).map_err(|_| "cleanup")?;
            return Err("interrupted");
        }
        eprintln!("VegetableOS: setup was cut short; starting it again");
    }
    if !pending.exists() {
        return Ok(());
    }
    // Durable intent precedes all effects, so a half-applied setup never looks finished.
    if !resumed && private_write(&result, INTERRUPTED).is_err() {
        empty_transport(&pending)?;
        return Err("result");
    }
    let mut restores = false;
    let applied = (|| {
        let meta = fs::symlink_metadata(&pending).map_err(|_| "config")?;
        if !meta.is_file() || meta.permissions().mode() & 0o777 != 0o600 {
            return Err("config-permissions");
        }
        let mut text = Zeroizing::new(String::new());
        File::open(&pending)
            .map_err(|_| "config")?
            .take(1024 * 1024 + 1)
            .read_to_string(&mut text)
            .map_err(|_| "config")?;
        if text.starts_with('{') {
            let handoff = crate::fleet::Handoff::parse(&text)?;
            restores = handoff.restore.is_some();
            handoff.persist(root)?;
            run("restorecon", &["-RF", "/var/lib/vegetableos"])?;
            if handoff.restore.is_some() {
                continue_as_hub(root, &mut run).map_err(|_| "restore")?;
            }
            apply(&handoff.config, root, &mut run)
        } else {
            let config = InstallConfig::parse(&text).map_err(|_| "config")?;
            apply(&config, root, &mut run)
        }
        .and_then(|()| publish_discovery(root))
    })();
    let status = match &applied {
        Ok(()) => "ok".into(),
        // The console must not suggest a new hub: the other machines would not trust it.
        Err(step) if restores && *step != "restore" => format!("failed:restore-{step}"),
        Err(step) => format!("failed:{step}"),
    };
    // The result comes first: losing power, or the write, must not lose the config as well.
    let recorded = private_write(&result, &format!("{status}\n"));
    if applied.is_err() {
        // Disable remote entry points after a partial hub transaction.
        let _ = run("systemctl", &["disable", "vegetableos-cloudflared.service"]);
        let _ = run(
            "systemctl",
            &[
                "--no-block",
                "stop",
                "vegetableos-cloudflared.service",
                "sshd.service",
            ],
        );
    }
    if recorded.is_err() {
        if applied.is_err() {
            empty_transport(&pending)?;
        }
        return Err("result");
    }
    // Always destroy the transport copy, including malformed and failed configs.
    fs::remove_file(&pending).map_err(|_| "cleanup")?;
    applied
}

#[cfg(test)]
mod tests;

/// Installer-created partition identity, never a label-only authorization.
pub const POOL_CREATED: &str = "var/lib/vegetableos/installer-pool";
/// Run separately after network and firstboot; failure never blocks boot.
/// The pool command independently refuses signatures or mismatched existing pools.
/// # Errors
/// Reports only static step names.
pub fn automatic_pool(root: &Path, mut run: impl FnMut(&str, &[&str]) -> Result<()>) -> Result<()> {
    let result = (|| {
        let marker = root.join(POOL_CREATED);
        let id = fs::read_to_string(&marker)
            .map_err(|_| "pool: no installer-created partition marker; use manual commands")?;
        let id = id.trim();
        if !veg_common::validation::valid_uuid(id) {
            return Err("pool: invalid installer partition marker; use manual commands");
        }
        let device = format!("/dev/disk/by-partuuid/{id}");
        run("veg-node", &["incus-fence"]).map_err(|_| "pool: Incus fence validation failed")?;
        run("systemctl", &["start", "incus.service"]).map_err(|_| "pool: Incus failed to start")?;
        run("veg-node", &["pool", "ensure", "--device", &device]).map_err(
            |_| "pool: ensure refused or failed; inspect storage before manual recovery",
        )?;
        run("veg-node", &["pool", "admit"])
            .map_err(|_| "pool: admission failed; inspect storage before manual recovery")
    })();
    let status = result.as_ref().map_or_else(|e| *e, |()| "pool: ready");
    write(
        root,
        "var/lib/vegetableos/pool-result",
        &format!("{status}\n"),
    )?;
    result
}
