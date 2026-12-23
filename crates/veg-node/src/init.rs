//! Console-only, root-only hub bootstrap. Never calls a remote service.
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};

use veg_common::validation::{
    owner_keys, public_key, valid_aud, valid_dns, valid_hostname, valid_team, valid_uuid,
};

type Result<T> = std::result::Result<T, String>;
const USAGE: &str = "usage: veg-node init --hub --owner-ssh-key <path> [--owner-ssh-key <path> ...] [--hostname veg-hub-01] [--tunnel-id <uuid> --ssh-hostname <fqdn> --access-team <team-name> --access-aud <AUD tag>] [--dry-run]";
const SSH_PATH: &str = "/etc/ssh/sshd_config.d/00-vegetableos-hub.conf";
const SSH_SERVICE_PATH: &str = "/etc/systemd/system/sshd.service.d/00-vegetableos-hub.conf";
const SSH_SERVICE: &str =
    "[Service]\nExecStart=\nExecStart=/usr/sbin/sshd -D -f /etc/ssh/sshd_config\n";
const SSH: &str = "# Managed by veg-node init --hub\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nAuthenticationMethods publickey\nPubkeyAuthentication yes\nAuthorizedKeysFile .ssh/authorized_keys\nAuthorizedKeysCommand none\nTrustedUserCAKeys none\nAllowUsers root veg-jump owner\nHostbasedAuthentication no\nGSSAPIAuthentication no\nDisableForwarding yes\nAllowAgentForwarding no\nAllowTcpForwarding no\nAllowStreamLocalForwarding no\nX11Forwarding no\nPermitTunnel no\nPermitUserEnvironment no\n";
const SERVICE: &str = include_str!("../../../deploy/cloudflared/vegetableos-cloudflared.service");

#[derive(Debug, PartialEq, Eq)]
struct Options {
    keys: Vec<PathBuf>,
    hostname: String,
    tunnel: Option<(String, String, String, String)>,
    dry: bool,
    defer_services: bool,
}

fn parse(args: &[String]) -> Result<Options> {
    if args.first().map(String::as_str) != Some("init") {
        return Err(USAGE.into());
    }
    let (mut hub, mut dry, mut keys, mut hostname, mut tunnel, mut ssh) =
        (false, false, Vec::new(), None, None, None);
    let mut defer_services = false;
    let (mut team, mut aud) = (None, None);
    let mut args = args[1..].iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--defer-services" if !defer_services => defer_services = true,
            "--hub" if !hub => hub = true,
            "--dry-run" if !dry => dry = true,
            "--owner-ssh-key" | "--hostname" | "--tunnel-id" | "--ssh-hostname"
            | "--access-team" | "--access-aud" => {
                let value = args
                    .next()
                    .filter(|s| !s.is_empty() && !s.starts_with('-'))
                    .ok_or(USAGE)?;
                if flag == "--owner-ssh-key" {
                    keys.push(PathBuf::from(value));
                    continue;
                }
                let dest = match flag.as_str() {
                    "--hostname" => &mut hostname,
                    "--tunnel-id" => &mut tunnel,
                    "--ssh-hostname" => &mut ssh,
                    "--access-team" => &mut team,
                    _ => &mut aud,
                };
                if dest.replace(value.clone()).is_some() {
                    return Err(USAGE.into());
                }
            }
            _ => return Err(USAGE.into()),
        }
    }
    if !hub {
        return Err(USAGE.into());
    }
    let hostname = hostname.unwrap_or_else(|| "veg-hub-01".into());
    if !valid_hostname(&hostname) {
        return Err("invalid static hostname (lowercase DNS labels, at most 64 bytes)".into());
    }
    let tunnel = match (tunnel, ssh, team, aud) {
        (None, None, None, None) => None,
        (Some(id), Some(host), Some(team), Some(aud))
            if valid_uuid(&id) && valid_dns(&host, true) && valid_team(&team) && valid_aud(&aud) => Some((id, host, team, aud)),
        _ => return Err("tunnel requires --tunnel-id (lowercase UUID), --ssh-hostname (FQDN), --access-team (1–63 lowercase letters/digits/hyphens, no edge hyphen), and --access-aud (64 lowercase hex); supply all or none".into()),
    };
    if keys.is_empty() || keys.len() > 8 {
        return Err(USAGE.into());
    }
    Ok(Options {
        keys,
        hostname,
        tunnel,
        dry,
        defer_services,
    })
}

fn read_owner_keys(paths: &[PathBuf]) -> Result<String> {
    let mut keys = Vec::new();
    for path in paths {
        let mut text = String::new();
        fs::File::open(path)
            .map_err(|e| format!("owner public keys: {e}"))?
            .take(8 * 16384 + 1)
            .read_to_string(&mut text)
            .map_err(|_| "cannot read owner public keys as UTF-8")?;
        if text.len() > 8 * 16384 {
            return Err("owner public key file too large".into());
        }
        keys.extend(
            text.lines()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned),
        );
    }
    owner_keys(&keys)
        .map_err(str::to_owned)?
        .iter()
        .map(|k| public_key(k))
        .collect()
}

fn output(program: &str, args: &[&str]) -> Result<String> {
    let result = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if !result.status.success() {
        return Err(format!(
            "{program} {args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    String::from_utf8(result.stdout).map_err(|e| e.to_string())
}

pub(crate) fn effective_uid() -> Result<String> {
    fs::read_to_string("/proc/self/status")
        .map_err(|e| e.to_string())?
        .lines()
        .find_map(|line| {
            line.strip_prefix("Uid:")
                .and_then(|ids| ids.split_whitespace().nth(1))
                .map(str::to_owned)
        })
        .ok_or_else(|| "cannot determine effective uid".into())
}

fn require_root(uid: &str) -> Result<()> {
    if uid.trim() == "0" {
        Ok(())
    } else {
        Err("init requires effective uid 0 (including --dry-run)".into())
    }
}

#[cfg(test)]
fn render_tunnel(id: &str, hostname: &str, team: &str, aud: &str) -> String {
    veg_common::tunnel::render(id, hostname, team, aud, None)
}

fn installed_tunnel(
    id: &str,
    hostname: &str,
    team: &str,
    aud: &str,
    owner_path: &Path,
    config_path: &Path,
) -> Result<String> {
    let owner: Option<veg_common::install_config::OwnerAccess> = match fs::read(owner_path) {
        Ok(bytes) => {
            Some(serde_json::from_slice(&bytes).map_err(|_| "invalid owner Access configuration")?)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    if let Some(o) = &owner {
        if !o.valid() || o.team != team || o.hostname == hostname {
            return Err("owner Access configuration does not match tunnel".into());
        }
    } else if fs::read_to_string(config_path)
        .or_else(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Ok(String::new())
            } else {
                Err(e)
            }
        })
        .map_err(|e| e.to_string())?
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .any(|line| line.contains("http://127.0.0.1:9080"))
    {
        return Err("refusing to drop existing owner ingress without owner-access.json".into());
    }
    let mcp_path = owner_path.with_file_name("fleet-mcp.json");
    let mcp = veg_common::tunnel::installed_mcp(&mcp_path, owner.as_ref())?;
    Ok(veg_common::tunnel::render_with_mcp(
        id,
        hostname,
        team,
        aud,
        owner.as_ref(),
        mcp.as_deref(),
    ))
}

fn editor_config(old: &str) -> String {
    let mut value = old
        .lines()
        .filter(|line| {
            !line
                .split_whitespace()
                .next()
                .is_some_and(|word| word.eq_ignore_ascii_case("editor"))
        })
        .fold(String::new(), |mut s, line| {
            s.push_str(line);
            s.push('\n');
            s
        });
    value.push_str("editor no\n");
    value
}

// Reject links and non-root/writable ancestors instead of following attacker-owned
// paths during privileged writes. /root is a Fedora symlink to /var/roothome.
pub(crate) fn safe_path(path: &Path) -> Result<()> {
    for part in path.ancestors() {
        match fs::symlink_metadata(part) {
            Ok(m)
                if m.is_symlink()
                    || m.uid() != 0
                    || m.mode() & 0o022 != 0
                    || (!m.is_file() && !m.is_dir()) =>
            {
                return Err(format!("unsafe path: {}", part.display()));
            }
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

fn needs_change(path: &Path, content: &str, mode: u32) -> Result<bool> {
    safe_path(path)?;
    needs_change_unchecked(path, content, mode)
}

fn needs_change_unchecked(path: &Path, content: &str, mode: u32) -> Result<bool> {
    let old = fs::read_to_string(path);
    if old.as_ref().is_ok_and(|s| s == content)
        && fs::metadata(path).is_ok_and(|m| m.mode() & 0o777 == mode)
    {
        return Ok(false);
    }
    if let Err(e) = &old
        && e.kind() != std::io::ErrorKind::NotFound
    {
        return Err(e.to_string());
    }
    Ok(true)
}

pub(crate) fn write_changed(path: &Path, content: &str, mode: u32, dry: bool) -> Result<bool> {
    safe_path(path)?;
    write_changed_unchecked(path, content, mode, dry)
}

fn write_changed_unchecked(path: &Path, content: &str, mode: u32, dry: bool) -> Result<bool> {
    if !needs_change_unchecked(path, content, mode)? {
        return Ok(false);
    }
    println!(
        "{} {} mode {mode:04o}",
        if dry { "would write" } else { "write" },
        path.display()
    );
    if !dry {
        let parent = path.parent().ok_or("missing parent")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let temporary = parent.join(format!(".veg-node-{}", std::process::id()));
        // Process numbers repeat across boots, so a power cut can leave this very name behind.
        let _ = fs::remove_file(&temporary);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&temporary)
            .map_err(|e| e.to_string())?;
        let result = (|| {
            file.write_all(content.as_bytes())
                .map_err(|e| e.to_string())?;
            file.set_permissions(fs::Permissions::from_mode(mode))
                .map_err(|e| e.to_string())?;
            file.sync_all().map_err(|e| e.to_string())?;
            fs::rename(&temporary, path).map_err(|e| e.to_string())?;
            fs::File::open(parent)
                .and_then(|dir| dir.sync_all())
                .map_err(|e| e.to_string())
        })();
        let _ = fs::remove_file(&temporary);
        result?;
    }
    Ok(true)
}

fn read_optional(path: &Path) -> Result<String> {
    safe_path(path)?;
    match fs::read_to_string(path) {
        Ok(s) => Ok(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.to_string()),
    }
}

// Bootstrap targets the reviewed Fedora include layout. Refuse conditional SSH
// policy and arbitrary includes: sshd -T alone cannot prove every Match branch.
pub(crate) fn check_ssh_layout() -> Result<()> {
    check_ssh_layout_with_jump(&crate::t3_access::jump_policy(
        &crate::t3_access::addresses()?,
    ))
}
// Routine refresh replaces the jump include; all other layout checks still apply.
pub(crate) fn check_ssh_layout_with_jump(expected_jump: &str) -> Result<()> {
    let mut paths = vec![
        PathBuf::from("/etc/ssh/sshd_config"),
        PathBuf::from("/etc/crypto-policies/back-ends/opensshserver.config"),
    ];
    for entry in fs::read_dir("/etc/ssh/sshd_config.d").map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|e| e == "conf") {
            paths.push(path);
        }
    }
    for path in paths {
        // Fedora's crypto-policy backend is a root-owned symlink, read-only here.
        let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        if path == Path::new("/etc/ssh/sshd_config")
            && text.trim_end().ends_with(crate::t3_access::JUMP_INCLUDE)
        {
            let base = text
                .trim_end()
                .strip_suffix(crate::t3_access::JUMP_INCLUDE)
                .ok_or("missing jump include")?;
            check_ssh_text(base)?;
            let jump =
                fs::read_to_string(crate::t3_access::JUMP_PATH).map_err(|e| e.to_string())?;
            if jump != expected_jump {
                return Err("unreviewed jump Match policy".into());
            }
        } else {
            check_ssh_text(&text)?;
        }
    }
    Ok(())
}

fn check_ssh_text(text: &str) -> Result<()> {
    for line in text.lines() {
        let mut words = line
            .split(|c: char| c.is_ascii_whitespace() || c == '=')
            .filter(|s| !s.is_empty());
        match words.next().map(str::to_ascii_lowercase).as_deref() {
            Some("match") => return Err(
                "refusing existing sshd Match policy; restore the reviewed Fedora configuration"
                    .into(),
            ),
            Some("include") => {
                let includes = words
                    .take_while(|s| !s.starts_with('#'))
                    .collect::<Vec<_>>();
                if includes != ["/etc/ssh/sshd_config.d/*.conf"]
                    && includes != ["/etc/crypto-policies/back-ends/opensshserver.config"]
                {
                    return Err("refusing unreviewed sshd Include".into());
                }
            }
            _ => (),
        }
    }
    Ok(())
}

pub(crate) fn check_effective(text: &str) -> Result<()> {
    check_effective_at(text, Path::new("/"))
}
pub(crate) fn check_effective_at(text: &str, root: &Path) -> Result<()> {
    let root_policy = if veg_common::owner_user::configured(root).is_some() {
        "no"
    } else {
        "prohibit-password"
    };
    if !text.lines().any(|line| {
        line.split_once(' ').is_some_and(|(key, value)| {
            key.eq_ignore_ascii_case("PermitRootLogin")
                && (value == root_policy
                    || root_policy == "prohibit-password" && value == "without-password")
        })
    }) {
        return Err("effective sshd policy differs: PermitRootLogin".into());
    }

    for line in SSH.lines().filter(|s| !s.starts_with('#')) {
        let (name, value) = line.split_once(' ').ok_or("invalid built-in SSH policy")?;
        let mut actual = text
            .lines()
            .filter_map(|s| {
                s.split_once(' ')
                    .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value)
            })
            .collect::<Vec<_>>();
        // OpenSSH dump_cfg_strarray prints one AllowUsers entry per line.
        let allow = veg_common::owner_user::configured(root).map_or_else(
            || "root veg-jump owner".into(),
            |name| format!("{name} veg-jump"),
        );
        let expected = if name == "AllowUsers" {
            allow.split_whitespace().collect::<Vec<_>>()
        } else {
            if name == "PermitRootLogin" && actual == ["without-password"] {
                actual = vec!["prohibit-password"];
            }
            vec![value]
        };
        if actual != expected {
            return Err(format!("effective sshd policy differs: {name}"));
        }
    }
    Ok(())
}

pub(crate) fn check_ssh_command(text: &str) -> Result<()> {
    if !text.starts_with("{ path=/usr/sbin/sshd ; ")
        || text.matches("argv[]=").count() != 1
        || !text
            .split(" ; ")
            .any(|field| field == "argv[]=/usr/sbin/sshd -D -f /etc/ssh/sshd_config")
    {
        return Err("effective sshd ExecStart differs from validated invocation".into());
    }
    Ok(())
}

fn check_credentials(id: &str) -> Result<()> {
    if !valid_uuid(id) {
        return Err("invalid tunnel UUID".into());
    }
    let path = PathBuf::from(format!("/etc/cloudflared/{id}.json"));
    safe_path(&path)?;
    private_file(&path)?;

    Ok(())
}

fn private_file(path: &Path) -> Result<()> {
    safe_path(path)?;
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.mode() & 0o777 != 0o600 {
        return Err(format!(
            "{} must be a root-owned regular file, mode 0600",
            path.display()
        ));
    }
    Ok(())
}

/// `private_file` that also has group root and no second hard link.
pub(crate) fn sole_private_file(path: &Path) -> Result<()> {
    private_file(path)?;
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if meta.gid() != 0 || meta.nlink() != 1 {
        return Err(format!(
            "{} must have group root and a single link",
            path.display()
        ));
    }
    Ok(())
}

#[test]
fn sole_private_file_refuses_links_and_unsafe_owners() {
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("key");
    fs::write(&key, "secret").unwrap();
    fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&key, &link).unwrap();
    // Everything below a world-writable directory is refused, even for root.
    for path in [&key, &link, &dir.path().join("absent")] {
        assert!(sole_private_file(path).is_err());
    }
}

fn check_access_acknowledgement() -> Result<()> {
    let config = Path::new("/etc/cloudflared/config.yml");
    let ack = Path::new("/etc/cloudflared/ACCESS-POLICY-VERIFIED");
    private_file(config)?;
    private_file(ack)?;
    matching_ack(
        &fs::read(config).map_err(|e| e.to_string())?,
        &fs::read(ack).map_err(|e| e.to_string())?,
    )
}

fn matching_ack(config: &[u8], ack: &[u8]) -> Result<()> {
    if config != ack {
        return Err(
            "owner must verify Access for this exact rendered config before activation".into(),
        );
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    if args.is_empty() || args == ["--version"] {
        println!("{}", veg_common::banner("veg-node"));
        return Ok(());
    }
    if args == ["--help"] {
        println!("{USAGE}");
        return Ok(());
    }
    if let [op, id] = args
        && op == "check-tunnel-credentials"
    {
        require_root(&effective_uid()?)?;
        check_credentials(id)?;
        check_access_acknowledgement()?;
        return veg_node::fleet::check_tunnel();
    }
    if args == ["hub-identity-public"] {
        require_root(&effective_uid()?)?;
        let path = Path::new("/var/lib/vegetableos/hub-identity.pkcs8");
        private_file(path)?;
        println!(
            "{}",
            veg_common::identity::public_key(&zeroize::Zeroizing::new(
                fs::read_to_string(path).map_err(|_| "hub identity unavailable")?
            ))?
        );
        return Ok(());
    }
    if args == ["advertise-hub"] {
        return veg_node::fleet::serve();
    }
    let options = parse(args)?;
    bootstrap(&options)
}

#[allow(clippy::too_many_lines)] // Keep stop, snapshot/write, validation and rollback-before-start ordered together.
fn bootstrap(options: &Options) -> Result<()> {
    require_root(&effective_uid()?)?;
    let key = read_owner_keys(&options.keys)?;
    check_ssh_layout()?;
    let esp = output("bootctl", &["--print-esp-path"])?;
    let esp = PathBuf::from(esp.trim());
    if !esp.is_absolute() || !esp.is_dir() {
        return Err("bootctl did not return an existing absolute ESP directory".into());
    }
    let loader = esp.join("loader/loader.conf");
    let editor = editor_config(&read_optional(&loader)?);
    let keys = PathBuf::from(
        if veg_common::owner_user::configured(Path::new("/")).is_some() {
            "/etc/ssh/vegetableos-owner.keys"
        } else {
            "/var/roothome/.ssh/authorized_keys"
        },
    );
    let main = fs::read_to_string("/etc/ssh/sshd_config").map_err(|e| e.to_string())?;
    let main = main
        .trim_end()
        .strip_suffix(crate::t3_access::JUMP_INCLUDE)
        .unwrap_or(main.trim_end())
        .trim_end();
    let mut files = vec![
        (
            PathBuf::from("/etc/ssh/sshd_config"),
            format!("{main}\n{}\n", crate::t3_access::JUMP_INCLUDE),
            0o600,
        ),
        (
            PathBuf::from("/etc/hostname"),
            format!("{}\n", options.hostname),
            0o644,
        ),
        (
            PathBuf::from("/etc/vegetableos/role"),
            "hub\n".into(),
            0o644,
        ),
        (keys.clone(), key, 0o600),
        (
            PathBuf::from(SSH_PATH),
            SSH.replace(
                "AllowUsers root veg-jump owner",
                &veg_common::owner_user::configured(Path::new("/")).map_or_else(
                    || "AllowUsers root veg-jump owner".into(),
                    |name| format!("AllowUsers {name} veg-jump"),
                ),
            ),
            0o600,
        ),
        (PathBuf::from(SSH_SERVICE_PATH), SSH_SERVICE.into(), 0o644),
        (
            loader.clone(),
            editor,
            fs::metadata(&loader).map_or(0o700, |m| m.mode() & 0o777),
        ),
    ];
    if let Some((id, host, team, aud)) = &options.tunnel {
        safe_path(Path::new("/etc/vegetableos/owner-access.json"))?;
        safe_path(Path::new("/etc/vegetableos/fleet-mcp.json"))?;
        safe_path(Path::new("/etc/cloudflared/config.yml"))?;
        files.push((
            PathBuf::from("/etc/cloudflared/config.yml"),
            installed_tunnel(
                id,
                host,
                team,
                aud,
                Path::new("/etc/vegetableos/owner-access.json"),
                Path::new("/etc/cloudflared/config.yml"),
            )?,
            0o600,
        ));
        files.push((
            PathBuf::from("/etc/systemd/system/vegetableos-cloudflared.service"),
            SERVICE.replace("{{TUNNEL_ID}}", id),
            0o644,
        ));
        if Path::new(&format!("/etc/cloudflared/{id}.json")).exists() {
            check_credentials(id)?;
        }
    }
    // Preflight every output before stopping SSH or writing any file.
    for (path, _, _) in &files {
        safe_path(path)?;
    }
    let changed = files
        .iter()
        .try_fold(false, |changed, (path, text, mode)| {
            if options.dry {
                write_changed(path, text, *mode, true)
            } else {
                needs_change(path, text, *mode)
            }
            .map(|c| c || changed)
        })?;
    if options.dry {
        println!(
            "would set live hostname, restorecon written paths, validate sshd -t/-T before starting SSH; tunnel stays stopped until owner activation"
        );
        return Ok(());
    }
    with_ssh_restart(
        options.defer_services,
        output,
        |snapshots| {
            if changed {
                // Never start a tunnel from bootstrap, even when credentials already exist.
                if Path::new("/etc/systemd/system/vegetableos-cloudflared.service").exists() {
                    output(
                        "systemctl",
                        &["disable", "--now", "vegetableos-cloudflared.service"],
                    )?;
                }
                for (path, text, mode) in &files[1..] {
                    snapshots.write(path, text, *mode)?;
                }
            }
            if veg_common::owner_user::configured(Path::new("/")).is_none() {
                eprintln!(
                    "Legacy root key access retained; migrate with veg-node owner-user <name>"
                );
            }
            // This helper also rewrites the hub policy and the owner policy.
            snapshots.capture(Path::new(SSH_PATH))?;
            snapshots.capture(&Path::new("/").join(veg_common::owner_user::SSH_POLICY))?;
            veg_common::owner_user::configure_ssh(Path::new("/"), &mut |cmd, args| {
                output(cmd, args)
                    .map(|_| ())
                    .map_err(|_| "owner ssh policy failed")
            })
            .map_err(str::to_owned)?;
            // /etc/hostname is written exactly once by the atomic transaction above.
            // Relabel even unchanged files and their created parents, excluding the ESP.
            for (path, _, _) in &files {
                if path != &loader {
                    for part in path.ancestors().take_while(|p| *p != Path::new("/")) {
                        output("restorecon", &["-F", part.to_str().ok_or("invalid path")?])?;
                    }
                }
            }
            // Static hostname alone need not change the running kernel hostname.
            if output("hostname", &[])?.trim() != options.hostname {
                output(
                    "hostnamectl",
                    &["set-hostname", "--transient", &options.hostname],
                )?;
            }
            // Reload even on a no-op so an un-reloaded conflicting override cannot pass
            // verification now and silently change the daemon's command on next boot.
            output("systemctl", &["daemon-reload"])?;
            crate::t3_access::configure(|path, text| {
                snapshots.write(Path::new(path), text, 0o644)
            })?;
            // Last, once the jump policy it includes exists: preflight refuses an include without
            // its file, so losing power in between must not leave one.
            let (path, text, mode) = &files[0];
            snapshots.write(path, text, *mode)?;
            output("restorecon", &["-F", path.to_str().ok_or("invalid path")?])?;
            // A rejected candidate must be rolled back and re-validated before SSH starts.
            Ok(())
        },
        |check| match check {
            // A node that was never a hub is restored to non-hub files.
            SshCheck::Restored { pre_hub: true } => crate::t3_access::validate_pre_hub(),
            _ => crate::t3_access::validate(),
        },
    )?;
    println!(
        "{}",
        if changed {
            "hub initialized; tunnel inactive: owner must verify Access before activation"
        } else {
            "no changes"
        }
    );
    Ok(())
}

// Preserve every SSH and hub file's original once, including files changed again by
// owner/jump setup. Rollback restores files only; the transient hostname, a disabled
// cloudflared unit and a created veg-jump user are not undone (none affects SSH).
struct FileSnapshots {
    files: Vec<(PathBuf, Option<(String, u32)>)>,
    check_path: fn(&Path) -> Result<()>,
    hub_policy: PathBuf,
}
impl Default for FileSnapshots {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            check_path: safe_path,
            hub_policy: PathBuf::from(SSH_PATH),
        }
    }
}
/// What a validation pass is checking: the new candidate, or the restored originals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SshCheck {
    Candidate,
    /// `pre_hub` is true when the hub policy did not exist before this bootstrap: the
    /// restored files were never hub-compliant, so only syntax and the sshd command apply.
    Restored {
        pre_hub: bool,
    },
}
impl FileSnapshots {
    fn capture(&mut self, path: &Path) -> Result<()> {
        if self.files.iter().any(|(saved, _)| saved == path) {
            return Ok(());
        }
        (self.check_path)(path)?;
        let old = match fs::read_to_string(path) {
            Ok(text) => Some((
                text,
                fs::metadata(path).map_err(|e| e.to_string())?.mode() & 0o777,
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.to_string()),
        };
        self.files.push((path.to_owned(), old));
        Ok(())
    }
    fn write(&mut self, path: &Path, text: &str, mode: u32) -> Result<()> {
        (self.check_path)(path)?;
        if needs_change_unchecked(path, text, mode)? {
            self.capture(path)?;
            write_changed_unchecked(path, text, mode, false)?;
        }
        Ok(())
    }
    fn restored_pre_hub(&self) -> bool {
        self.files
            .iter()
            .any(|(path, old)| *path == self.hub_policy && old.is_none())
    }
    fn restore(&self, run: &mut impl FnMut(&str, &[&str]) -> Result<String>) -> Result<()> {
        for (path, old) in self.files.iter().rev() {
            if let Some((text, mode)) = old {
                (self.check_path)(path)?;
                write_changed_unchecked(path, text, *mode, false)?;
                // The ESP has no SELinux labels; all other restored files need relabeling.
                if path.file_name().is_none_or(|name| name != "loader.conf") {
                    run("restorecon", &["-F", path.to_str().ok_or("invalid path")?])?;
                }
            } else {
                (self.check_path)(path)?;
                match fs::remove_file(path) {
                    Ok(()) => (),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                    Err(e) => return Err(e.to_string()),
                }
            }
        }
        Ok(())
    }
}

const SSH_RECOVERY: &str = "sshd left stopped. From the local console, repair /etc/ssh/sshd_config, /etc/ssh/sshd_config.d and /etc/systemd/system/sshd.service.d; run systemctl daemon-reload, /usr/sbin/sshd -t -f /etc/ssh/sshd_config, verify sshd -T policy and systemctl show -p ExecStart sshd.service, then systemctl start sshd.service only after validation succeeds.";

// Deferred firstboot must return immediately: its Before=sshd ordering and
// sshd ExecCondition own service startup. Interactive failures restore first.
fn with_ssh_restart(
    defer_services: bool,
    mut run: impl FnMut(&str, &[&str]) -> Result<String>,
    configure: impl FnOnce(&mut FileSnapshots) -> Result<()>,
    mut validate: impl FnMut(SshCheck) -> Result<()>,
) -> Result<()> {
    let mut snapshots = FileSnapshots::default();
    let result = run("systemctl", &["stop", "sshd.service"])
        .and_then(|_| configure(&mut snapshots))
        .and_then(|()| validate(SshCheck::Candidate));
    if defer_services {
        return result;
    }
    if let Err(original) = &result
        && !snapshots.files.is_empty()
    {
        let recovery = snapshots
            .restore(&mut run)
            .and_then(|()| run("systemctl", &["daemon-reload"]).map(|_| ()))
            .and_then(|()| {
                validate(SshCheck::Restored {
                    pre_hub: snapshots.restored_pre_hub(),
                })
            });
        if let Err(error) = recovery {
            eprintln!("{SSH_RECOVERY}");
            return Err(format!(
                "{original}; rollback/validation failed: {error}; {SSH_RECOVERY}"
            ));
        }
    }
    run("systemctl", &["start", "sshd.service"])
        .map_err(|error| format!("{result:?}; restarting sshd failed: {error}"))?;
    result
}

#[cfg(test)]
mod tests;
