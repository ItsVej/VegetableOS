//! Owner's jump path on the beta's combined hub/node. No runtime lives here.
use std::{fs, path::Path};
pub(crate) const JUMP_PATH: &str = "/etc/ssh/vegetableos-jump.conf";
pub(crate) const JUMP_INCLUDE: &str = "Include /etc/ssh/vegetableos-jump.conf";
pub(crate) fn is_hub() -> bool {
    fs::read_to_string(crate::trial::root().join("etc/vegetableos/role"))
        .is_ok_and(|s| s.trim() == "hub")
}
pub(crate) fn addresses() -> Result<Vec<String>, String> {
    if !is_hub() {
        return Ok(Vec::new());
    }
    existing_addresses(crate::workspace::allocations()?, |name| {
        crate::workspace::get_instance(name).map(|instance| instance.is_some())
    })
}
/// Host-to-guest SSH exception on every node: the peer relay reaches guest sshd.
pub(crate) fn ssh_addresses() -> Result<Vec<String>, String> {
    let mut addresses = existing_addresses(crate::workspace::allocations()?, |name| {
        crate::workspace::get_instance(name).map(|instance| instance.is_some())
    })?;
    for (name, address) in crate::workspace::windows_allocations()? {
        if let Some(instance) = crate::incus::api("GET", &format!("/instances/{name}"), None, true)?
            && crate::windows_workspace::is_pilot(&instance)
            && crate::windows_workspace::validate(&instance, &name, Some(&address)).is_ok()
            && instance["expanded_devices"]["eth0"]["ipv4.address"] == address
        {
            addresses.push(address);
        }
    }
    Ok(addresses)
}

pub(crate) fn windows_owner_keys() -> Result<String, String> {
    owner_keys(false).map(|keys| windows_ed25519_keys(&keys))
}

fn windows_ed25519_keys(keys: &str) -> String {
    keys.split_inclusive('\n')
        .filter(|key| key.starts_with("ssh-ed25519 "))
        .collect()
}
fn existing_addresses(
    allocations: Vec<(String, String)>,
    mut exists: impl FnMut(&str) -> Result<bool, String>,
) -> Result<Vec<String>, String> {
    let mut addresses = Vec::new();
    for (name, address) in allocations {
        if exists(&name)? {
            addresses.push(address);
        }
    }
    Ok(addresses)
}
pub(crate) fn jump_policy(addresses: &[String]) -> String {
    let destinations = if addresses.is_empty() {
        "none".into()
    } else {
        addresses
            .iter()
            .map(|a| format!("{a}:22"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    format!(
        "Match User veg-jump\n    AuthorizedKeysFile /etc/ssh/vegetableos-jump.keys\n    DisableForwarding no\n    AllowTcpForwarding local\n    AllowAgentForwarding no\n    AllowStreamLocalForwarding no\n    X11Forwarding no\n    PermitTunnel no\n    PermitTTY no\n    MaxSessions 0\n    PermitOpen {destinations}\n"
    )
}
pub(crate) fn check_jump(text: &str, addresses: &[String]) -> Result<(), String> {
    let policy = jump_policy(addresses);
    for line in policy.lines().skip(1).map(str::trim).chain([
        "PasswordAuthentication no",
        "KbdInteractiveAuthentication no",
        "AuthenticationMethods publickey",
        "PubkeyAuthentication yes",
        "AuthorizedKeysCommand none",
        "TrustedUserCAKeys none",
        "HostbasedAuthentication no",
        "GSSAPIAuthentication no",
        "PermitUserEnvironment no",
        "ForceCommand none",
    ]) {
        let (key, value) = line.split_once(' ').ok_or("invalid jump policy")?;
        if !text.lines().any(|l| {
            l.split_once(' ')
                .is_some_and(|(name, actual)| name.eq_ignore_ascii_case(key) && actual == value)
        }) {
            return Err(format!("effective jump policy differs: {key}"));
        }
    }
    Ok(())
}
fn owner_keys(allow_legacy: bool) -> Result<String, String> {
    owner_keys_at(Path::new("/"), allow_legacy, crate::init::safe_path)
}
fn owner_keys_at(
    root: &Path,
    allow_legacy: bool,
    validate: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<String, String> {
    let path = if !root.join("etc/ssh/vegetableos-owner.keys").exists()
        && veg_common::owner_user::configured(root).is_none()
    {
        if allow_legacy {
            root.join("var/roothome/.ssh/authorized_keys")
        } else {
            return Err("Legacy root keys are unsupported under ProtectHome; migrate owner access to /etc/ssh/vegetableos-owner.keys before starting workspaces".into());
        }
    } else {
        root.join("etc/ssh/vegetableos-owner.keys")
    };
    validate(&path)?;
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse_owner_keys(&text)
}
/// Refresh the jump account's public keys immediately after explicit owner rotation.
/// sshd reads `AuthorizedKeysFile` on each login; no policy reload is needed.
pub(crate) fn refresh_owner_keys() -> Result<(), String> {
    if !is_hub() {
        return Ok(());
    }
    let path = Path::new("/etc/ssh/vegetableos-jump.keys");
    crate::init::write_changed(path, &owner_keys(true)?, 0o644, false)?;
    crate::workspace::command(
        "/usr/sbin/restorecon",
        &["-F", "/etc/ssh/vegetableos-jump.keys"],
        None,
    )?;
    Ok(())
}
fn parse_owner_keys(text: &str) -> Result<String, String> {
    if text.len() > 8 * 16384 {
        return Err("owner public key file too large".into());
    }
    let keys = text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .map(veg_common::validation::public_key)
        .collect::<Result<Vec<_>, _>>()?;
    if keys.is_empty() {
        return Err("no owner public keys".into());
    }
    Ok(keys.concat())
}
/// Bootstrap owns snapshots, validation and rollback before restarting SSH.
pub(crate) fn configure(write: impl FnMut(&str, &str) -> Result<(), String>) -> Result<(), String> {
    configure_with(
        // Bootstrap runs outside ProtectHome and must retain generic-media root access.
        &owner_keys(true)?,
        &addresses()?,
        |program, args| crate::workspace::command(program, args, None),
        write,
    )
}
fn configure_with(
    keys: &str,
    addresses: &[String],
    mut run: impl FnMut(&str, &[&str]) -> Result<String, String>,
    mut write: impl FnMut(&str, &str) -> Result<(), String>,
) -> Result<(), String> {
    // The group is the last thing useradd saves, so without one losing power cut it short.
    if run("/usr/bin/id", &["-gn", "veg-jump"]).is_err() {
        let _ = run("/usr/sbin/userdel", &["veg-jump"]);
        run(
            "/usr/sbin/useradd",
            &[
                "--system",
                "--no-create-home",
                "--shell",
                "/usr/sbin/nologin",
                "veg-jump",
            ],
        )?;
    }
    // An impossible password, but not a locked account: key auth works with UsePAM no too.
    run(
        "/usr/sbin/usermod",
        &[
            "--shell",
            "/usr/sbin/nologin",
            "--password",
            "*",
            "veg-jump",
        ],
    )?;
    for (path, text) in [
        ("/etc/ssh/vegetableos-jump.keys", keys.to_owned()),
        (JUMP_PATH, jump_policy(addresses)),
    ] {
        write(path, &text)?;
        run("/usr/sbin/restorecon", &["-F", path])?;
    }
    Ok(())
}
/// Restored pre-hub originals were never hub-compliant: check syntax and the sshd command only.
pub(crate) fn validate_pre_hub() -> Result<(), String> {
    let run = crate::workspace::command;
    run(
        "/usr/sbin/sshd",
        &["-t", "-f", "/etc/ssh/sshd_config"],
        None,
    )?;
    crate::init::check_ssh_command(&run(
        "/usr/bin/systemctl",
        &["show", "--property=ExecStart", "--value", "sshd.service"],
        None,
    )?)
}
pub(crate) fn validate() -> Result<(), String> {
    crate::init::check_ssh_layout()?;
    let run = crate::workspace::command;
    run(
        "/usr/sbin/sshd",
        &["-t", "-f", "/etc/ssh/sshd_config"],
        None,
    )?;
    let policy = |user| {
        run(
            "/usr/sbin/sshd",
            &["-T", "-f", "/etc/ssh/sshd_config", "-C", user],
            None,
        )
    };
    crate::init::check_effective(&policy("user=root,host=localhost,addr=127.0.0.1")?)?;
    check_jump(
        &policy("user=veg-jump,host=localhost,addr=127.0.0.1")?,
        &addresses()?,
    )?;
    crate::init::check_ssh_command(&run(
        "/usr/bin/systemctl",
        &["show", "--property=ExecStart", "--value", "sshd.service"],
        None,
    )?)
}
pub(crate) fn sync() -> Result<(), String> {
    if !is_hub() {
        return Ok(());
    }
    crate::init::check_ssh_layout_with_jump(
        &fs::read_to_string(JUMP_PATH).map_err(|e| e.to_string())?,
    )?;
    let addresses = addresses()?;
    sync_policy(
        Path::new(JUMP_PATH),
        Path::new("/etc/ssh/sshd_config"),
        &addresses,
        Path::new("/"),
        |program, args| crate::workspace::command(program, args, None),
        |path, text, mode| crate::init::write_changed(path, text, mode, false).map(|_| ()),
    )
}
// The lifecycle lock serializes staging. The daemon keeps its old configuration
// until a validated replacement is installed and reloaded successfully.
fn sync_policy(
    jump: &Path,
    main: &Path,
    addresses: &[String],
    owner_root: &Path,
    mut run: impl FnMut(&str, &[&str]) -> Result<String, String>,
    mut write: impl FnMut(&Path, &str, u32) -> Result<(), String>,
) -> Result<(), String> {
    let backup = jump.with_extension("previous");
    let staged = jump.with_extension("staged");
    let staged_main = main.with_extension("staged");
    let staged_name = staged.to_str().ok_or("invalid staged path")?;
    let main_name = staged_main.to_str().ok_or("invalid staged path")?;
    let mut swapped = false;
    let mut backup_created = false;
    let result = (|| {
        let main_text = fs::read_to_string(main).map_err(|e| e.to_string())?;
        let base = main_text
            .trim_end()
            .strip_suffix(JUMP_INCLUDE)
            .ok_or("missing trailing jump include")?;
        write(&staged, &jump_policy(addresses), 0o644)?;
        write(
            &staged_main,
            &format!("{base}Include {staged_name}\n"),
            0o600,
        )?;
        run("/usr/sbin/restorecon", &["-F", staged_name, main_name])?;
        run("/usr/sbin/sshd", &["-t", "-f", main_name])?;
        crate::init::check_effective_at(
            &run(
                "/usr/sbin/sshd",
                &[
                    "-T",
                    "-f",
                    main_name,
                    "-C",
                    "user=root,host=localhost,addr=127.0.0.1",
                ],
            )?,
            owner_root,
        )?;
        check_jump(
            &run(
                "/usr/sbin/sshd",
                &[
                    "-T",
                    "-f",
                    main_name,
                    "-C",
                    "user=veg-jump,host=localhost,addr=127.0.0.1",
                ],
            )?,
            addresses,
        )?;
        crate::init::check_ssh_command(&run(
            "/usr/bin/systemctl",
            &["show", "--property=ExecStart", "--value", "sshd.service"],
        )?)?;
        // Preserve the old inode and its SELinux label for atomic rollback.
        fs::hard_link(jump, &backup).map_err(|e| e.to_string())?;
        backup_created = true;
        fs::rename(&staged, jump).map_err(|e| e.to_string())?;
        swapped = true;
        run("/usr/bin/systemctl", &["reload", "sshd.service"])?;
        Ok(())
    })();
    let rollback = if result.is_err() && swapped {
        fs::rename(&backup, jump)
            .map_err(|e| e.to_string())
            .and_then(|()| run("/usr/bin/systemctl", &["reload", "sshd.service"]).map(|_| ()))
    } else {
        Ok(())
    };
    // Keep the backup if rollback failed so the operator can recover it.
    if rollback.is_ok() && backup_created {
        let _ = fs::remove_file(backup);
    }
    let _ = fs::remove_file(staged);
    let _ = fs::remove_file(staged_main);
    rollback.map_err(|e| format!("{result:?}; restoring previous sshd config failed: {e}"))?;
    result
}

fn cloud_network_finished(state: &str) -> bool {
    let value = |key| state.lines().find_map(|line| line.strip_prefix(key));
    matches!(
        (value("ActiveState="), value("SubState=")),
        (Some("active"), Some("exited")) | (Some("failed"), Some("failed"))
    ) && value("ExecMainExitTimestampMonotonic=")
        .and_then(|timestamp| timestamp.parse::<u64>().ok())
        .is_some_and(|timestamp| timestamp > 0)
}

pub(crate) fn provision(project: &str) -> Result<(), String> {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("t3-provision", serde_json::json!(project)) {
        return result.map(|_| ());
    }
    crate::t3_connect::provision(project)?;
    // Decision 79: every workspace runs sshd and accepts the fleet workspace key,
    // so peers on any node can SSH in. Owner keys stay authorized where present.
    let fleet = crate::workspace_ssh::public_key().unwrap_or_else(|error| {
        eprintln!("Workspace peer SSH key unavailable: {error}");
        String::new()
    });
    provision_at(
        project,
        Path::new("/"),
        is_hub(),
        &fleet,
        crate::init::safe_path,
        crate::workspace::command_status,
    )
}
fn provision_at(
    project: &str,
    root: &Path,
    hub: bool,
    fleet: &str,
    validate: impl FnOnce(&Path) -> Result<(), String>,
    mut run: impl FnMut(&str, &[&str], Option<&str>) -> Result<String, String>,
) -> Result<(), String> {
    // Refuse legacy homes before any guest effects in the sandboxed path.
    let owner = owner_keys_at(root, false, validate);
    let mut keys = if hub {
        owner?
    } else {
        owner.unwrap_or_default()
    };
    if !fleet.trim().is_empty() {
        keys.push_str(&veg_common::validation::public_key(fleet)?);
    }
    let name = format!("ws-{project}");
    // The network-stage SSH module deletes host keys. Wait for its oneshot to
    // exit, including degraded cloud-init runs, before generating fresh keys.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    let mut last_state = String::new();
    while std::time::Instant::now() < deadline {
        last_state = run(
            "/usr/bin/incus",
            &[
                "exec",
                &name,
                "--",
                "systemctl",
                "show",
                "cloud-init-network.service",
                "--property=ActiveState,SubState,ExecMainExitTimestampMonotonic",
            ],
            None,
        )
        .unwrap_or_else(|error| error);
        if cloud_network_finished(&last_state) {
            run(
                "/usr/bin/incus",
                &[
                    "exec",
                    &name,
                    "--",
                    "/bin/bash",
                    "-ec",
                    include_str!("../../../templates/ubuntu-26.04/t3-provision.sh"),
                ],
                Some(&keys),
            )?;
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Err(format!(
        "guest cloud-init network stage did not finish; refusing SSH provisioning: {last_state}"
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cloud_network_readiness_requires_a_completed_oneshot() {
        for (active, sub, exit, ready) in [
            ("active", "exited", "123", true),
            ("failed", "failed", "123", true),
            ("activating", "start", "123", false),
            ("inactive", "dead", "0", false),
            ("failed", "failed", "0", false),
            ("active", "exited", "invalid", false),
        ] {
            assert_eq!(
                cloud_network_finished(&format!(
                    "ActiveState={active}\nSubState={sub}\nExecMainExitTimestampMonotonic={exit}\n"
                )),
                ready
            );
        }
        assert!(!cloud_network_finished(""));
    }

    #[test]
    fn exact_jump_policy_and_effective_validation() {
        let addresses = vec!["10.231.2.3".into(), "10.231.4.5".into()];
        let policy = jump_policy(&addresses);
        assert!(policy.contains("PermitOpen 10.231.2.3:22 10.231.4.5:22\n"));
        assert!(jump_policy(&[]).contains("PermitOpen none\n"));
        assert!(!policy.contains("ForceCommand"));
        let effective = &include_str!("../tests/sshd-veg-jump.txt").to_ascii_lowercase();
        assert!(check_jump(effective, &addresses).is_ok());
        for (from, to) in [
            ("maxsessions 0", "maxsessions 10"),
            ("allowtcpforwarding local", "allowtcpforwarding yes"),
            ("10.231.2.3:22", "*:22"),
            ("forcecommand none", "forcecommand internal-sftp"),
            ("passwordauthentication no", "passwordauthentication yes"),
        ] {
            assert!(check_jump(&effective.replace(from, to), &addresses).is_err());
        }
    }
    #[test]
    fn tombstones_do_not_grant_ssh_and_lookup_errors_fail_closed() {
        let reservations = vec![
            ("deleted".into(), "10.231.2.3".into()),
            ("active".into(), "10.231.4.5".into()),
        ];
        assert_eq!(
            existing_addresses(reservations.clone(), |n| Ok(n == "active")).unwrap(),
            vec!["10.231.4.5"]
        );
        assert!(existing_addresses(reservations, |_| Err("Incus unavailable".into())).is_err());
    }

    #[test]
    fn owner_keys_ignore_comments_but_reject_invalid_material() {
        let key =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        assert_eq!(
            parse_owner_keys(&format!("# owner keys\n  # rotated\n\n{key}\n")).unwrap(),
            format!("{key}\n")
        );
        assert!(parse_owner_keys("# no keys\n").is_err());
        assert!(parse_owner_keys("not a key\n").is_err());
    }

    #[test]
    fn windows_owner_keys_select_ed25519_from_mixed_keys() {
        let ed25519 =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n";
        let rsa = "ssh-rsa representative-rsa-key\n";
        assert_eq!(windows_ed25519_keys(&format!("{rsa}{ed25519}")), ed25519);
        assert!(windows_ed25519_keys(rsa).is_empty());
    }

    #[test]
    fn staged_refresh_preserves_last_good_policy_on_failure_and_never_stops() {
        for failure in [
            "",
            "write",
            "restorecon",
            "syntax",
            "root",
            "jump",
            "service",
            "reload",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let jump = dir.path().join("jump.conf");
            let main = dir.path().join("sshd_config");
            let old = jump_policy(&[]);
            fs::write(&jump, &old).unwrap();
            fs::write(&main, format!("# main\n{JUMP_INCLUDE}\n")).unwrap();
            let addresses = vec!["10.231.2.3".into(), "10.231.4.5".into()];
            let mut calls = Vec::new();
            let mut reloads = 0;
            let result = sync_policy(
                &jump,
                &main,
                &addresses,
                dir.path(),
                |program, args| {
                    calls.push(format!("{program} {}", args.join(" ")));
                    assert!(!args.contains(&"stop") && !args.contains(&"start"));
                    let step = if program.ends_with("restorecon") {
                        "restorecon"
                    } else if args[0] == "-t" {
                        "syntax"
                    } else if args[0] == "-T" && args.last().unwrap().starts_with("user=root,") {
                        "root"
                    } else if args[0] == "-T" {
                        "jump"
                    } else if args[0] == "show" {
                        "service"
                    } else {
                        "reload"
                    };
                    if step == "reload" {
                        reloads += 1;
                        let expected = if reloads == 1 {
                            jump_policy(&addresses)
                        } else {
                            old.clone()
                        };
                        assert_eq!(fs::read_to_string(&jump).unwrap(), expected);
                    } else {
                        assert_eq!(fs::read_to_string(&jump).unwrap(), old);
                    }
                    if step == failure && (step != "reload" || reloads == 1) {
                        return Err(format!("injected {step} failure"));
                    }
                    Ok(match step {
                    "root" => include_str!("../tests/sshd-root.txt").into(),
                    "jump" => include_str!("../tests/sshd-veg-jump.txt").into(),
                    "service" => "{ path=/usr/sbin/sshd ; argv[]=/usr/sbin/sshd -D -f /etc/ssh/sshd_config ; }".into(),
                    _ => String::new(),
                })
                },
                |path, text, _mode| {
                    if failure == "write" {
                        return Err("injected staging failure".into());
                    }
                    fs::write(path, text).map_err(|e| e.to_string())
                },
            );
            assert_eq!(result.is_ok(), failure.is_empty(), "{failure}: {result:?}");
            assert_eq!(
                fs::read_to_string(&jump).unwrap(),
                if failure.is_empty() {
                    jump_policy(&addresses)
                } else {
                    old
                }
            );
            assert_eq!(
                reloads,
                match failure {
                    "" => 1,
                    "reload" => 2,
                    _ => 0,
                }
            );
            assert!(!jump.with_extension("staged").exists());
            assert!(!main.with_extension("staged").exists());
        }
    }
}

#[cfg(test)]
mod owner_key_fallback_tests {
    use super::*;
    #[test]
    fn generic_media_bootstrap_reads_root_keys_but_workspace_access_fails_closed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("var/roothome/.ssh")).unwrap();
        let key =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n";
        fs::write(root.join("var/roothome/.ssh/authorized_keys"), key).unwrap();
        assert!(veg_common::owner_user::configured(root).is_none());
        assert!(!root.join("etc/ssh/vegetableos-owner.keys").exists());
        assert_eq!(owner_keys_at(root, true, |_| Ok(())).unwrap(), key);
        assert!(owner_keys_at(root, false, |_| panic!("must not read hidden home")).is_err());
    }

    #[test]
    fn legacy_root_keys_allow_configure_but_require_migration_for_provision() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("var/roothome/.ssh")).unwrap();
        let key =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n";
        fs::write(root.join("var/roothome/.ssh/authorized_keys"), key).unwrap();
        assert!(veg_common::owner_user::configured(root).is_none());
        assert!(!root.join("etc/ssh/vegetableos-owner.keys").exists());
        let keys = owner_keys_at(root, true, |_| Ok(())).unwrap();
        let mut writes = Vec::new();
        configure_with(
            &keys,
            &[],
            |_, _| Ok(String::new()),
            |path, text| {
                writes.push((path.to_owned(), text.to_owned()));
                Ok(())
            },
        )
        .unwrap();
        assert!(
            writes
                .iter()
                .any(|(path, text)| path.ends_with("jump.keys") && text == key)
        );
        assert!(
            provision_at(
                "test",
                root,
                true,
                "",
                |_| panic!("must not read hidden home"),
                |_, _, _| panic!("must not touch guest before migration")
            )
            .unwrap_err()
            .contains("Legacy root keys are unsupported")
        );
        assert!(
            owner_keys_at(root, false, |_| panic!("must not read hidden home"))
                .unwrap_err()
                .contains("Legacy root keys are unsupported")
        );
        fs::create_dir_all(root.join("etc/ssh")).unwrap();
        fs::write(
            root.join("etc/ssh/vegetableos-owner.keys"),
            format!("{key}{key}"),
        )
        .unwrap();
        assert_eq!(
            owner_keys_at(root, false, |_| Ok(())).unwrap(),
            format!("{key}{key}")
        );
        fs::remove_file(root.join("etc/ssh/vegetableos-owner.keys")).unwrap();
        fs::create_dir_all(root.join("etc/vegetableos")).unwrap();
        fs::write(root.join(veg_common::owner_user::MARKER), "owner").unwrap();
        assert!(owner_keys_at(root, false, |_| Ok(())).is_err());
    }
}
