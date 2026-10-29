//! Console-only, root-only hub bootstrap. Never calls a remote service.
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

type Result<T> = std::result::Result<T, String>;
const USAGE: &str = "usage: veg-node init --hub --owner-ssh-key <path> [--hostname veg-xps-01] [--tunnel-id <uuid> --ssh-hostname <fqdn> --access-team <team-name> --access-aud <AUD tag>] [--dry-run]";
const TEMPLATE: &str = include_str!("../../../deploy/cloudflared/ssh.yml");
const SSH_PATH: &str = "/etc/ssh/sshd_config.d/00-vegetableos-hub.conf";
const SSH_SERVICE_PATH: &str = "/etc/systemd/system/sshd.service.d/00-vegetableos-hub.conf";
const SSH_SERVICE: &str =
    "[Service]\nExecStart=\nExecStart=/usr/sbin/sshd -D -f /etc/ssh/sshd_config\n";
const SSH: &str = "# Managed by veg-node init --hub\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nPermitRootLogin prohibit-password\nAuthenticationMethods publickey\nPubkeyAuthentication yes\nAuthorizedKeysFile /root/.ssh/authorized_keys\nAuthorizedKeysCommand none\nTrustedUserCAKeys none\nAllowUsers root\nHostbasedAuthentication no\nGSSAPIAuthentication no\nDisableForwarding yes\nAllowAgentForwarding no\nAllowTcpForwarding no\nAllowStreamLocalForwarding no\nX11Forwarding no\nPermitTunnel no\nPermitUserEnvironment no\n";
const SERVICE: &str = include_str!("../../../deploy/cloudflared/vegetableos-cloudflared.service");

#[derive(Debug, PartialEq, Eq)]
struct Options {
    key: PathBuf,
    hostname: String,
    tunnel: Option<(String, String, String, String)>,
    dry: bool,
}

fn parse(args: &[String]) -> Result<Options> {
    if args.first().map(String::as_str) != Some("init") {
        return Err(USAGE.into());
    }
    let (mut hub, mut dry, mut key, mut hostname, mut tunnel, mut ssh) =
        (false, false, None, None, None, None);
    let (mut team, mut aud) = (None, None);
    let mut args = args[1..].iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--hub" if !hub => hub = true,
            "--dry-run" if !dry => dry = true,
            "--owner-ssh-key" | "--hostname" | "--tunnel-id" | "--ssh-hostname"
            | "--access-team" | "--access-aud" => {
                let value = args
                    .next()
                    .filter(|s| !s.is_empty() && !s.starts_with('-'))
                    .ok_or(USAGE)?;
                let dest = match flag.as_str() {
                    "--owner-ssh-key" => &mut key,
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
    let hostname = hostname.unwrap_or_else(|| "veg-xps-01".into());
    if !valid_dns(&hostname, false) || hostname.len() > 64 {
        return Err("invalid static hostname (lowercase DNS labels, at most 64 bytes)".into());
    }
    let tunnel = match (tunnel, ssh, team, aud) {
        (None, None, None, None) => None,
        (Some(id), Some(host), Some(team), Some(aud))
            if valid_uuid(&id) && valid_dns(&host, true) && valid_team(&team) && valid_aud(&aud) => Some((id, host, team, aud)),
        _ => return Err("tunnel requires --tunnel-id (lowercase UUID), --ssh-hostname (FQDN), --access-team (1–63 lowercase letters/digits/hyphens, no edge hyphen), and --access-aud (64 lowercase hex); supply all or none".into()),
    };
    Ok(Options {
        key: key.ok_or(USAGE)?.into(),
        hostname,
        tunnel,
        dry,
    })
}

fn valid_dns(value: &str, fqdn: bool) -> bool {
    !value.is_empty()
        && value.len() <= 253
        && (!fqdn || value.contains('.'))
        && !value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && value.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

fn valid_team(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 63
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn valid_aud(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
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

fn effective_uid() -> Result<String> {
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

// Check the outer key type and RFC 4253 wire type too: ssh-keygen accepts some
// malformed outer labels. Let OpenSSH validate the algorithm-specific body.
fn public_key(text: &str) -> Result<String> {
    let text = text.strip_suffix("\n").unwrap_or(text);
    let text = text.strip_suffix("\r").unwrap_or(text);
    if text.len() > 16384
        || text.contains(['\r', '\n'])
        || text.bytes().any(|b| b.is_ascii_control() && b != b'\t')
    {
        return Err("expected exactly one OpenSSH public key".into());
    }
    let mut fields = text.split_whitespace();
    let kind = fields.next().ok_or("empty public key")?;
    if ![
        "ssh-ed25519",
        "ssh-rsa",
        "ecdsa-sha2-nistp256",
        "ecdsa-sha2-nistp384",
        "ecdsa-sha2-nistp521",
        "sk-ssh-ed25519@openssh.com",
        "sk-ecdsa-sha2-nistp256@openssh.com",
    ]
    .contains(&kind)
    {
        return Err(
            "unsupported public key type; no options, certificates or private keys allowed".into(),
        );
    }
    let encoded = fields.next().ok_or("missing public key body")?;
    let bytes = decode64(encoded)?;
    let header = u32::try_from(kind.len())
        .map_err(|e| e.to_string())?
        .to_be_bytes();
    if !bytes.starts_with(&[header.as_slice(), kind.as_bytes()].concat()) {
        return Err("public key wire type does not match its label".into());
    }
    let key = format!("{kind} {encoded}\n"); // Comments are deliberately not installed.
    let mut child = Command::new("ssh-keygen")
        // Native stdin avoids reopening an initrc_t pipe after Fedora's
        // SELinux transition into ssh_keygen_t; do not weaken SELinux policy.
        .args(["-l", "-f", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    child
        .stdin
        .take()
        .ok_or("ssh-keygen stdin unavailable")?
        .write_all(key.as_bytes())
        .map_err(|e| e.to_string())?;
    if !child.wait().map_err(|e| e.to_string())?.success() {
        return Err("invalid OpenSSH public key body".into());
    }
    Ok(key)
}

fn decode64(value: &str) -> Result<Vec<u8>> {
    let data = value.trim_end_matches('=');
    let padding = value.len() - data.len();
    if padding > 2
        || data.len() % 4 == 1
        || (padding > 0 && (!value.len().is_multiple_of(4) || padding != (4 - data.len() % 4) % 4))
    {
        return Err("invalid public key base64 padding".into());
    }
    let mut bytes = Vec::new();
    let (mut bits, mut count) = (0u32, 0);
    for b in data.bytes() {
        let n = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("invalid public key base64".into()),
        };
        bits = (bits << 6) | u32::from(n);
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count).to_le_bytes()[0]);
        }
    }
    if bits & ((1 << count) - 1) != 0 {
        return Err("noncanonical public key base64".into());
    }
    Ok(bytes)
}

fn render_tunnel(id: &str, hostname: &str, team: &str, aud: &str) -> String {
    TEMPLATE
        .replace("{{TUNNEL_ID}}", id)
        .replace("{{SSH_HOSTNAME}}", hostname)
        .replace("{{ACCESS_TEAM}}", team)
        .replace("{{ACCESS_AUD}}", aud)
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
fn safe_path(path: &Path) -> Result<()> {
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

fn write_changed(path: &Path, content: &str, mode: u32, dry: bool) -> Result<bool> {
    if !needs_change(path, content, mode)? {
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
fn check_ssh_layout() -> Result<()> {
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
        check_ssh_text(&text)?;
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

fn check_effective(text: &str) -> Result<()> {
    for line in SSH.lines().filter(|s| !s.starts_with('#')) {
        let (name, value) = line.split_once(' ').ok_or("invalid built-in SSH policy")?;
        // Fedora prints prohibit-password; other OpenSSH versions retain the
        // historical without-password spelling for the same key-only mode.
        if !text.lines().any(|s| {
            s == format!("{} {value}", name.to_ascii_lowercase())
                || (name == "PermitRootLogin" && s == "permitrootlogin without-password")
        }) {
            return Err(format!(
                "effective sshd policy differs: {name}; sshd remains stopped"
            ));
        }
    }
    Ok(())
}

fn check_ssh_command(text: &str) -> Result<()> {
    if !text.starts_with("{ path=/usr/sbin/sshd ; ")
        || text.matches("argv[]=").count() != 1
        || !text
            .split(" ; ")
            .any(|field| field == "argv[]=/usr/sbin/sshd -D -f /etc/ssh/sshd_config")
    {
        return Err(
            "effective sshd ExecStart differs from validated invocation; SSH remains stopped"
                .into(),
        );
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
        return check_access_acknowledgement();
    }
    let options = parse(args)?;
    bootstrap(&options)
}

#[allow(clippy::too_many_lines)] // Keep the ordered fail-closed transaction visible in one place.
fn bootstrap(options: &Options) -> Result<()> {
    require_root(&effective_uid()?)?;
    let key = fs::read_to_string(&options.key).map_err(|e| format!("owner public key: {e}"))?;
    let key = public_key(&key)?;
    check_ssh_layout()?;
    let esp = output("bootctl", &["--print-esp-path"])?;
    let esp = PathBuf::from(esp.trim());
    if !esp.is_absolute() || !esp.is_dir() {
        return Err("bootctl did not return an existing absolute ESP directory".into());
    }
    let loader = esp.join("loader/loader.conf");
    let editor = editor_config(&read_optional(&loader)?);
    let home = fs::canonicalize("/root").map_err(|e| e.to_string())?;
    safe_path(&home)?;
    let keys = home.join(".ssh/authorized_keys");
    let mut files = vec![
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
        (PathBuf::from(SSH_PATH), SSH.into(), 0o600),
        (PathBuf::from(SSH_SERVICE_PATH), SSH_SERVICE.into(), 0o644),
        (
            loader.clone(),
            editor,
            fs::metadata(&loader).map_or(0o700, |m| m.mode() & 0o777),
        ),
    ];
    if let Some((id, host, team, aud)) = &options.tunnel {
        files.push((
            PathBuf::from("/etc/cloudflared/config.yml"),
            render_tunnel(id, host, team, aud),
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
    if changed {
        output("systemctl", &["stop", "sshd.service"])?;
        // Never start a tunnel from bootstrap, even when credentials already exist.
        if Path::new("/etc/systemd/system/vegetableos-cloudflared.service").exists() {
            output(
                "systemctl",
                &["disable", "--now", "vegetableos-cloudflared.service"],
            )?;
        }
        for (path, text, mode) in &files {
            write_changed(path, text, *mode, false)?;
        }
    }
    let ssh_dir = home.join(".ssh");
    if fs::metadata(&ssh_dir).map_err(|e| e.to_string())?.mode() & 0o777 != 0o700 {
        fs::set_permissions(&ssh_dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
    }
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
    let validation = output("/usr/sbin/sshd", &["-t", "-f", "/etc/ssh/sshd_config"])
        .and_then(|_| output("/usr/sbin/sshd", &["-T", "-f", "/etc/ssh/sshd_config"]))
        .and_then(|text| check_effective(&text))
        .and_then(|()| {
            output(
                "systemctl",
                &["show", "--property=ExecStart", "--value", "sshd.service"],
            )
        })
        .and_then(|text| check_ssh_command(&text));
    if let Err(error) = validation {
        output("systemctl", &["stop", "sshd.service"])?;
        return Err(error);
    }
    output("systemctl", &["start", "sshd.service"])?;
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

#[cfg(test)]
mod tests;
