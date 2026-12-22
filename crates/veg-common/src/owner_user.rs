//! Host owner account provisioning shared by firstboot and local migration.
use crate::install_config::Owner;
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};
/// Public, root-owned account marker; contains no password or keys.
pub const MARKER: &str = "etc/vegetableos/owner-user";
pub const SSH_POLICY: &str = "etc/ssh/sshd_config.d/05-vegetableos-root.conf";
type Result<T> = std::result::Result<T, &'static str>;
fn write(root: &Path, relative: &str, text: &str, mode: u32) -> Result<()> {
    let path = root.join(relative);
    for ancestor in path.ancestors() {
        if fs::symlink_metadata(ancestor).is_ok_and(|m| m.is_symlink()) {
            return Err("owner path is a symlink");
        }
    }
    fs::create_dir_all(path.parent().ok_or("owner path")?).map_err(|_| "owner directory")?;
    let temp = path.with_file_name(format!(
        "{}.pending",
        path.file_name()
            .ok_or("owner path")?
            .to_str()
            .ok_or("owner path")?
    ));
    if temp.exists() {
        fs::remove_file(&temp).map_err(|_| "owner staging cleanup")?;
    }
    if fs::read_to_string(&path).is_ok_and(|old| old == text)
        && fs::metadata(&path).is_ok_and(|m| m.permissions().mode() & 0o777 == mode)
    {
        return Ok(());
    }
    let result = (|| {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&temp)
            .map_err(|_| "owner write")?;
        f.write_all(text.as_bytes())
            .and_then(|()| f.sync_all())
            .map_err(|_| "owner write")?;
        fs::rename(&temp, &path).map_err(|_| "owner rename")?;
        fs::File::open(path.parent().ok_or("owner path")?)
            .and_then(|f| f.sync_all())
            .map_err(|_| "owner sync")
    })();
    let _ = fs::remove_file(temp);
    result
}
/// Power loss can stop useradd after it saved the account: it writes passwd first, then the
/// password entry and the group, and makes the home last. Add whatever is missing.
fn finish_account(
    root: &Path,
    name: &str,
    gid: &str,
    home: &str,
    run: &mut impl FnMut(&str, &[&str]) -> Result<()>,
) -> Result<()> {
    run("groupadd", &["--force", "--gid", gid, name])?;
    let shadow = fs::read_to_string(root.join("etc/shadow")).unwrap_or_default();
    if !shadow.lines().any(|l| l.split(':').next() == Some(name)) {
        run("pwconv", &[])?;
    }
    let made = fs::symlink_metadata(root.join(home.trim_start_matches('/')));
    // An owner's existing home is never touched; useradd's own starts out as root's.
    if made.map_or(true, |m| m.is_dir() && m.uid() == 0) {
        let args = ["-d", "-o", name, "-g", name, "-m", "0700", home];
        run("install", &args)?;
    }
    Ok(())
}
/// # Errors
/// Refuses invalid names, system account collisions, command or filesystem errors.
pub fn provision(
    root: &Path,
    owner: &Owner,
    keys: &str,
    run: &mut impl FnMut(&str, &[&str]) -> Result<()>,
) -> Result<()> {
    owner.validate()?;
    if configured(root).is_some_and(|n| n != owner.username()) {
        return Err("another owner account is already configured");
    }
    if keys.trim().is_empty() {
        return Err("no owner public keys");
    }
    let key_lines = keys.lines().map(str::to_owned).collect::<Vec<_>>();
    let keys = crate::validation::owner_keys(&key_lines)?
        .iter()
        .map(|key| crate::validation::public_key(key).map_err(|_| "invalid owner public keys"))
        .collect::<Result<String>>()?;
    let name = owner.username();
    let home = format!("/var/home/{name}");
    let passwd = fs::read_to_string(root.join("etc/passwd")).unwrap_or_default();
    let existing = passwd.lines().any(|l| l.split(':').next() == Some(name));
    if let Some(line) = passwd.lines().find(|l| l.split(':').next() == Some(name)) {
        let fields: Vec<_> = line.split(':').collect();
        if fields.len() != 7 || fields[2].parse::<u32>().unwrap_or(0) < 1000 || fields[5] != home {
            return Err("owner conflicts with existing account");
        }
        if configured(root).is_none() {
            finish_account(root, name, fields[3], &home, run)?;
        }
    } else {
        run(
            "useradd",
            &[
                "--create-home",
                "--home-dir",
                &home,
                "--shell",
                "/usr/bin/fish",
                "--groups",
                "wheel",
                name,
            ],
        )?;
    }
    run(
        "usermod",
        &[
            "--shell",
            "/usr/bin/fish",
            "--append",
            "--groups",
            "wheel",
            name,
        ],
    )?;
    let ssh = format!("var/home/{name}/.ssh");
    write(root, &format!("{ssh}/authorized_keys"), &keys, 0o600)?;
    fs::set_permissions(root.join(&ssh), fs::Permissions::from_mode(0o700))
        .map_err(|_| "owner keys mode")?;
    run(
        "chown",
        &["-R", &format!("{name}:{name}"), &format!("{home}/.ssh")],
    )?;
    write(
        root,
        "etc/sudoers.d/vegetableos-owner.pending",
        &format!("{name} ALL=(ALL) NOPASSWD: ALL\n"),
        0o440,
    )?;
    let pending = root.join("etc/sudoers.d/vegetableos-owner.pending");
    let validation = run(
        "visudo",
        &["-cf", "/etc/sudoers.d/vegetableos-owner.pending"],
    );
    if validation.is_err() {
        let _ = fs::remove_file(&pending);
    }
    validation?;
    fs::rename(pending, root.join("etc/sudoers.d/vegetableos-owner"))
        .map_err(|_| "sudoers rename")?;
    // The marker is written last: until it exists, provisioning is still the first run
    // (possibly interrupted), so a supplied hash is applied. Re-runs never touch it.
    let first_run = !existing || configured(root).is_none();
    if let Some(hash) = owner.password_hash.as_ref().filter(|_| first_run) {
        write(
            root,
            "run/vegetableos/owner-password",
            &format!("{name}:{}\n", hash.expose()),
            0o600,
        )?;
        let result = run(
            "sh",
            &["-c", "chpasswd -e < /run/vegetableos/owner-password"],
        );
        fs::remove_file(root.join("run/vegetableos/owner-password"))
            .map_err(|_| "password cleanup")?;
        result?;
    } else if !existing {
        run("usermod", &["--lock", name])?;
    }
    run("usermod", &["--lock", "root"])?;
    write(root, "etc/ssh/vegetableos-owner.keys", &keys, 0o600)?;
    run(
        "restorecon",
        &["-RF", &home, "/etc/sudoers.d/vegetableos-owner"],
    )?;
    write(root, MARKER, &format!("{name}\n"), 0o644)
}
/// # Errors
/// Invalid/missing marker returns no owner, never a guessed account name.
#[must_use]
pub fn configured(root: &Path) -> Option<String> {
    fs::read_to_string(root.join(MARKER))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| crate::install_config::valid_owner_username(s))
}
#[must_use]
pub fn root_policy(migrated: bool) -> &'static str {
    if migrated {
        "PermitRootLogin no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nAuthenticationMethods publickey\nAuthorizedKeysFile .ssh/authorized_keys\n"
    } else {
        "PermitRootLogin prohibit-password\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nAuthenticationMethods publickey\nAuthorizedKeysFile .ssh/authorized_keys\n"
    }
}
/// # Errors
/// Reconciliation failures are logged and returned to migration callers. At boot,
/// sshd Wants this unit and independently runs sshd -t: only invalid SSH policy
/// blocks the daemon. The image supplies a key-only recovery policy.
pub fn configure_ssh(root: &Path, run: &mut impl FnMut(&str, &[&str]) -> Result<()>) -> Result<()> {
    let passwd = fs::read_to_string(root.join("etc/passwd")).unwrap_or_default();
    let migrated = configured(root);
    let has_keys = migrated.as_ref().is_some_and(|name| {
        let account = passwd.lines().any(|line| {
            let fields: Vec<_> = line.split(':').collect();
            fields.len() == 7
                && fields[0] == name.as_str()
                && fields[2].parse::<u32>().is_ok_and(|uid| uid >= 1000)
                && fields[5] == format!("/var/home/{name}")
        });
        account
            && fs::read_to_string(root.join(format!("var/home/{name}/.ssh/authorized_keys")))
                .is_ok_and(|s| {
                    s.lines()
                        .any(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
                })
    });
    // The policy follows the owner marker alone: once migrated, root login stays off even
    // if the owner later empties their keys (hub AllowUsers already excludes root).
    match (&migrated, has_keys) {
        (None, _) => eprintln!(
            "WARNING: root key login retained; migrate with sudo veg-node owner-user <name>"
        ),
        (Some(name), false) => eprintln!(
            "WARNING: owner {name} has no SSH keys and root login is off; only console or live-media recovery is left"
        ),
        (Some(_), true) => {}
    }
    let hub = root.join("etc/ssh/sshd_config.d/00-vegetableos-hub.conf");
    let reconciliation: Result<()> = (|| {
        if hub.exists() {
            let text = fs::read_to_string(&hub).map_err(|_| "hub ssh policy")?;
            let mut text = text
                .lines()
                .filter(|l| !l.starts_with("PermitRootLogin "))
                .collect::<Vec<_>>()
                .join("\n");
            let allow = configured(root).map_or_else(
                || "root veg-jump owner".into(),
                |name| format!("{name} veg-jump"),
            );
            text = text
                .lines()
                .map(|line| {
                    if line.starts_with("AllowUsers ") {
                        format!("AllowUsers {allow}")
                    } else if line.starts_with("AuthorizedKeysFile ") {
                        "AuthorizedKeysFile .ssh/authorized_keys".into()
                    } else {
                        line.into()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            write(
                root,
                "etc/ssh/sshd_config.d/00-vegetableos-hub.conf",
                &format!("{text}\n"),
                0o600,
            )?;
        }
        Ok(())
    })();
    if let Err(error) = &reconciliation {
        eprintln!(
            "WARNING: cannot reconcile hub SSH policy: {error}; repair from console or live media"
        );
    }
    let policy_write = write(root, SSH_POLICY, root_policy(migrated.is_some()), 0o644);
    if let Err(error) = &policy_write {
        eprintln!(
            "WARNING: cannot write owner SSH policy: {error}; repair from console or live media"
        );
    }
    if let Err(error) = run("ssh-keygen", &["-A"]) {
        eprintln!("WARNING: SSH host-key generation failed: {error}");
    }
    // A newly created staging file can get a transition label (seen as etc_runtime_t), and
    // rename keeps it. Relabel after every write, including new host keys, before sshd reads them.
    let labels = run("restorecon", &["-RF", "/etc/ssh"]);
    if let Err(error) = &labels {
        eprintln!(
            "WARNING: cannot restore SELinux labels under /etc/ssh: {error}; sshd may be unable to read its policy"
        );
    }
    run("sshd", &["-t"])?;
    labels?;
    reconciliation?;
    policy_write
}
/// # Errors
/// Empty keys or invalid accounts fail before root keys are removed. Safe to rerun.
pub fn migrate(
    root: &Path,
    name: &str,
    run: &mut impl FnMut(&str, &[&str]) -> Result<()>,
) -> Result<()> {
    let old = root.join("var/roothome/.ssh/authorized_keys");
    let keys = if configured(root).as_deref() == Some(name) {
        fs::read_to_string(root.join(format!("var/home/{name}/.ssh/authorized_keys")))
    } else {
        fs::read_to_string(&old)
    }
    .map_err(|_| "no root or owner public keys")?;
    let keys = keys
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .map(crate::validation::public_key)
        .collect::<std::result::Result<String, _>>()
        .map_err(|_| "invalid owner public keys")?;
    let owner = Owner {
        username: Some(name.into()),
        password_hash: None,
        ssh_keys: vec![],
        github: None,
    };
    provision(root, &owner, &keys, run)?;
    configure_ssh(root, run)?;
    if old.exists() {
        fs::remove_file(old).map_err(|_| "root keys removal")?;
    }
    run("systemctl", &["reload", "sshd.service"])
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n";
    #[test]
    fn migration_is_idempotent_and_locks_root_after_installing_owner_keys() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "var/roothome/.ssh/authorized_keys", KEY, 0o600).unwrap();
        let mut calls = Vec::new();
        let mut run = |cmd: &str, args: &[&str]| {
            calls.push(format!("{cmd} {}", args.join(" ")));
            if cmd == "useradd" {
                write(
                    root,
                    "etc/passwd",
                    "owner:x:1000:1000::/var/home/owner:/usr/bin/fish\n",
                    0o644,
                )?;
            }
            Ok(())
        };
        migrate(root, "owner", &mut run).unwrap();
        migrate(root, "owner", &mut run).unwrap();
        assert_eq!(
            calls.iter().filter(|v| v.starts_with("useradd ")).count(),
            1
        );
        assert_eq!(
            calls
                .iter()
                .filter(|v| *v == "usermod --lock owner")
                .count(),
            1
        );
        assert!(calls.contains(&"usermod --lock root".into()));
        assert!(calls.contains(&"chown -R owner:owner /var/home/owner/.ssh".into()));
        assert!(calls.contains(&"visudo -cf /etc/sudoers.d/vegetableos-owner.pending".into()));
        assert!(calls.contains(&"sshd -t".into()));
        let labels = calls
            .iter()
            .position(|c| c == "restorecon -RF /etc/ssh")
            .unwrap();
        let validate = calls.iter().position(|c| c == "sshd -t").unwrap();
        let keys = calls.iter().position(|c| c == "ssh-keygen -A").unwrap();
        assert!(keys < labels && labels < validate);
        assert_eq!(
            fs::read_to_string(root.join(SSH_POLICY)).unwrap(),
            "PermitRootLogin no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nAuthenticationMethods publickey\nAuthorizedKeysFile .ssh/authorized_keys\n"
        );
        assert!(!root.join("var/roothome/.ssh/authorized_keys").exists());
        let key = fs::metadata(root.join("var/home/owner/.ssh/authorized_keys")).unwrap();
        assert_eq!(key.mode() & 0o777, 0o600);
        assert_eq!(
            fs::metadata(root.join("var/home/owner/.ssh"))
                .unwrap()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(root.join("etc/sudoers.d/vegetableos-owner"))
                .unwrap()
                .mode()
                & 0o777,
            0o440
        );
    }
    #[test]
    fn empty_keys_and_system_accounts_are_refused_without_commands() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "var/roothome/.ssh/authorized_keys",
            "# empty\n",
            0o600,
        )
        .unwrap();
        assert!(
            migrate(dir.path(), "owner", &mut |_, _| panic!(
                "no command for empty keys"
            ))
            .is_err()
        );
        write(
            dir.path(),
            "etc/passwd",
            "owner:x:99:99::/var/home/owner:/bin/false\n",
            0o644,
        )
        .unwrap();
        let owner = Owner {
            username: None,
            password_hash: None,
            github: None,
            ssh_keys: vec![],
        };
        assert!(
            provision(dir.path(), &owner, KEY, &mut |_, _| panic!(
                "system collision"
            ))
            .is_err()
        );
    }
    #[test]
    fn legacy_ssh_policy_and_comment_only_keys_keep_recovery() {
        let dir = tempfile::tempdir().unwrap();
        configure_ssh(dir.path(), &mut |cmd, args| {
            assert!(
                (cmd == "sshd" && args == ["-t"])
                    || (cmd == "ssh-keygen" && args == ["-A"])
                    || (cmd == "restorecon" && args == ["-RF", "/etc/ssh"])
            );
            Ok(())
        })
        .unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join(SSH_POLICY)).unwrap(),
            "PermitRootLogin prohibit-password\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nAuthenticationMethods publickey\nAuthorizedKeysFile .ssh/authorized_keys\n"
        );
    }
}

#[cfg(test)]
mod remediation_tests {
    use super::*;
    const KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n";
    #[test]
    fn existing_password_is_never_modified_and_keys_resync() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "etc/passwd",
            "devuser:x:1000:1000::/var/home/devuser:/usr/bin/fish\n",
            0o644,
        )
        .unwrap();
        write(root, MARKER, "devuser\n", 0o644).unwrap();
        write(root, "var/home/devuser/.ssh/authorized_keys", KEY, 0o600).unwrap();
        let owner = Owner {
            username: Some("devuser".into()),
            password_hash: Some(format!("$6$salt${}", "a".repeat(86)).into()),
            ssh_keys: vec![],
            github: None,
        };
        let mut run = |cmd: &str, args: &[&str]| {
            assert!(!(cmd == "usermod" && args == ["--lock", "devuser"]));
            assert_ne!(cmd, "sh");
            assert_ne!(cmd, "useradd");
            Ok(())
        };
        provision(root, &owner, KEY, &mut run).unwrap();
        migrate(root, "devuser", &mut run).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("etc/ssh/vegetableos-owner.keys")).unwrap(),
            KEY
        );
    }
    #[test]
    fn interrupted_first_run_still_applies_the_console_password() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // useradd succeeded earlier, but the marker (written last) is missing.
        write(
            root,
            "etc/passwd",
            "devuser:x:1000:1000::/var/home/devuser:/usr/bin/fish\n",
            0o644,
        )
        .unwrap();
        let owner = Owner {
            username: Some("devuser".into()),
            password_hash: Some(format!("$6$salt${}", "a".repeat(86)).into()),
            ssh_keys: vec![],
            github: None,
        };
        let mut ran = Vec::new();
        provision(root, &owner, KEY, &mut |cmd: &str, args: &[&str]| {
            assert_ne!(cmd, "useradd");
            assert!(!(cmd == "usermod" && args == ["--lock", "devuser"]));
            ran.push(format!("{cmd} {}", args.join(" ")));
            Ok(())
        })
        .unwrap();
        assert!(
            ran.iter().any(|c| c.starts_with("sh ")),
            "the supplied hash must reach chpasswd"
        );
        // Whatever useradd had not reached yet, before anything relies on it.
        assert_eq!(
            ran[..3],
            [
                "groupadd --force --gid 1000 devuser",
                "pwconv ",
                "install -d -o devuser -g devuser -m 0700 /var/home/devuser"
            ]
        );
        assert!(!root.join("run/vegetableos/owner-password").exists());
    }
    #[test]
    fn migrated_owner_without_keys_keeps_root_login_off() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "etc/passwd",
            "devuser:x:1000:1000::/var/home/devuser:/usr/bin/fish\n",
            0o644,
        )
        .unwrap();
        write(root, MARKER, "devuser\n", 0o644).unwrap();
        write(
            root,
            "var/home/devuser/.ssh/authorized_keys",
            "# emptied\n",
            0o600,
        )
        .unwrap();
        configure_ssh(root, &mut |_, _| Ok(())).unwrap();
        assert_eq!(
            fs::read_to_string(root.join(SSH_POLICY)).unwrap(),
            root_policy(true)
        );
        assert!(root_policy(true).starts_with("PermitRootLogin no\n"));
    }
    #[test]
    fn relabel_runs_after_the_policy_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "etc/passwd",
            "devuser:x:1000:1000::/var/home/devuser:/usr/bin/fish\n",
            0o644,
        )
        .unwrap();
        write(root, MARKER, "devuser\n", 0o644).unwrap();
        write(root, "var/home/devuser/.ssh/authorized_keys", KEY, 0o600).unwrap();
        write(
            root,
            "etc/ssh/sshd_config.d/00-vegetableos-hub.conf",
            "PermitRootLogin yes\nAllowUsers root veg-jump\n",
            0o600,
        )
        .unwrap();
        let mut relabelled = false;
        configure_ssh(root, &mut |cmd, _| {
            if cmd == "restorecon" {
                // Both policy files already hold their final contents when labels are restored.
                assert_eq!(
                    fs::read_to_string(root.join(SSH_POLICY)).unwrap(),
                    root_policy(true)
                );
                let hub =
                    fs::read_to_string(root.join("etc/ssh/sshd_config.d/00-vegetableos-hub.conf"))
                        .unwrap();
                assert!(
                    hub.contains("AllowUsers devuser veg-jump") && !hub.contains("PermitRootLogin")
                );
                relabelled = true;
            }
            Ok(())
        })
        .unwrap();
        assert!(relabelled);
    }
    #[test]
    fn relabel_failure_still_validates_and_reports_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let mut validated = false;
        let result = configure_ssh(dir.path(), &mut |cmd, _| {
            if cmd == "restorecon" {
                return Err("relabel failed");
            }
            if cmd == "sshd" {
                validated = true;
            }
            Ok(())
        });
        assert!(validated);
        assert!(result.is_err());
    }
    #[test]
    fn keygen_failure_does_not_skip_sshd_validation() {
        let dir = tempfile::tempdir().unwrap();
        let mut validated = false;
        configure_ssh(dir.path(), &mut |cmd, _| {
            if cmd == "ssh-keygen" {
                return Err("keygen failed");
            }
            validated = true;
            Ok(())
        })
        .unwrap();
        assert!(validated);
        assert!(configure_ssh(dir.path(), &mut |_, _| Err("invalid candidate")).is_err());
    }
    #[test]
    fn invalid_sudoers_is_never_installed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "etc/sudoers.d/vegetableos-owner", "previous\n", 0o440).unwrap();
        let owner = Owner {
            username: None,
            password_hash: None,
            ssh_keys: vec![],
            github: None,
        };
        assert!(
            provision(root, &owner, KEY, &mut |cmd, _| if cmd == "visudo" {
                Err("invalid")
            } else {
                Ok(())
            })
            .is_err()
        );
        assert_eq!(
            fs::read_to_string(root.join("etc/sudoers.d/vegetableos-owner")).unwrap(),
            "previous\n"
        );
        assert!(
            !root
                .join("etc/sudoers.d/vegetableos-owner.pending")
                .exists()
        );
    }
}
