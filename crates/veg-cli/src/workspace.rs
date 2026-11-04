//! Local node operations use the fixed installed binary, never PATH or a shell.
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};

pub const BEGIN_WORKSPACE: &str = "# BEGIN VegetableOS workspace ";
pub const END_WORKSPACE: &str = "# END VegetableOS workspace ";

pub fn run(args: &[String]) -> Result<(), String> {
    if let Some("ssh-config") = args.first().map(String::as_str) {
        return handle_ssh_config(&args[1..]);
    }
    if args != ["list"]
        && !matches!(args, [action,_] if matches!(action.as_str(), "create"|"start"|"stop"|"delete"|"upgrade"|"verify"|"status"|"snapshots"))
        && !matches!(args, [action,_,flag,_] if action == "create" && flag == "--size")
    {
        return Err(
            "usage: veg workspace create <project> [--size <n>GiB]; upgrade|start|stop|delete|verify|status|snapshots <project>; list (run as root on the node); ssh-config <project> [--install | --uninstall] [--config <path>]"
                .into(),
        );
    }
    Err(std::process::Command::new("/usr/bin/veg-node")
        .arg("workspace")
        .args(args)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin")
        .env("LC_ALL", "C")
        .exec()
        .to_string()
        + "; veg workspace is a Phase 2 node-local delegator: /usr/bin/veg-node must be installed (owner-side hub API arrives in Phase 4)")
}

fn handle_ssh_config(args: &[String]) -> Result<(), String> {
    let mut project = None;
    let mut install = false;
    let mut uninstall = false;
    let mut config_path = None;

    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--install" => install = true,
            "--uninstall" => uninstall = true,
            "--config" => {
                let path = iter
                    .next()
                    .ok_or("usage: veg workspace ssh-config <project> [--install | --uninstall] [--config <path>]")?;
                config_path = Some(PathBuf::from(path));
            }
            s if s.starts_with("--") => {
                return Err(format!(
                    "unknown option: {s}. usage: veg workspace ssh-config <project> [--install | --uninstall] [--config <path>]"
                ));
            }
            p => {
                if project.is_some() {
                    return Err(
                        "usage: veg workspace ssh-config <project> [--install | --uninstall] [--config <path>]"
                            .into(),
                    );
                }
                project = Some(p);
            }
        }
    }

    let project = project.ok_or(
        "usage: veg workspace ssh-config <project> [--install | --uninstall] [--config <path>]",
    )?;
    if install && uninstall {
        return Err("cannot specify both --install and --uninstall".into());
    }

    let config_file = default_ssh_config(config_path)?;

    if uninstall {
        uninstall_workspace_ssh_config(&config_file, project)
    } else if install {
        install_workspace_ssh_config(&config_file, project)
    } else {
        show_workspace_ssh_config(&config_file, project)
    }
}

fn valid_project(project: &str) -> bool {
    project.len() <= 40
        && project
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_lowercase)
        && veg_common::validation::valid_dns(project, false)
        && !project.contains('.')
}

pub(crate) fn hub_alias(config: &str) -> Result<&str, String> {
    let hubs: Vec<_> = config
        .lines()
        .filter_map(|line| {
            let words: Vec<_> = line.split_whitespace().collect();
            match words.as_slice() {
                [host, alias]
                    if host.eq_ignore_ascii_case("host")
                        && alias
                            .strip_prefix("veg-hub-")
                            .is_some_and(veg_common::validation::valid_uuid) =>
                {
                    Some(*alias)
                }
                _ => None,
            }
        })
        .collect();
    match hubs.as_slice() {
        [hub] => Ok(hub),
        _ => Err("need exactly one hub entry from veg cloudflare setup".into()),
    }
}

pub(crate) fn stanza(project: &str, hub: &str, address: &str) -> Result<String, String> {
    if !valid_project(project)
        || !hub
            .strip_prefix("veg-hub-")
            .is_some_and(veg_common::validation::valid_uuid)
        || !veg_common::egress::valid_workspace_address(address)
    {
        return Err("invalid workspace SSH identity".into());
    }
    Ok(format!(
        "Host veg-workspace-{project}\n    HostName {address}\n    User ubuntu\n    Port 22\n    ProxyJump veg-jump@{hub}\n    ForwardAgent no\n"
    ))
}

pub(crate) fn managed_block(project: &str, hub: &str, address: &str) -> Result<String, String> {
    let s = stanza(project, hub, address)?;
    let begin = format!("{BEGIN_WORKSPACE}{project}");
    let end = format!("{END_WORKSPACE}{project}");
    Ok(format!("{begin}\n{s}Host *\n{end}\n"))
}

pub(crate) fn merge_workspace_config(
    text: &str,
    project: &str,
    hub: &str,
    address: &str,
) -> Result<(String, bool), String> {
    let block = managed_block(project, hub, address)?;
    let begin = format!("{BEGIN_WORKSPACE}{project}");
    let end = format!("{END_WORKSPACE}{project}");

    let lines: Vec<_> = text.split_inclusive('\n').collect();
    let starts: Vec<_> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim_end_matches('\n').trim_end_matches('\r') == begin)
        .map(|(i, _)| i)
        .collect();
    let ends: Vec<_> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim_end_matches('\n').trim_end_matches('\r') == end)
        .map(|(i, _)| i)
        .collect();

    let (old, new) = match (starts.as_slice(), ends.as_slice()) {
        ([], []) => {
            let alias = format!("veg-workspace-{project}");
            if text.lines().any(|line| {
                let mut words = line.split_whitespace();
                words
                    .next()
                    .is_some_and(|word| word.eq_ignore_ascii_case("host"))
                    && words.any(|word| word.eq_ignore_ascii_case(&alias))
            }) {
                return Err(format!(
                    "SSH alias {alias} already exists outside a VegetableOS managed block; preserve or rename it before installing"
                ));
            }
            // Specific settings precede user wildcard defaults (OpenSSH takes the first value).
            (String::new(), format!("{block}{text}"))
        }
        ([start], [stop]) if start < stop => {
            let old = lines[*start..=*stop].concat();
            let mut res = lines[..*start].concat();
            res.push_str(&block);
            res.push_str(&lines[*stop + 1..].concat());
            (old, res)
        }
        _ => {
            return Err(
                "malformed or duplicate managed SSH workspace block; repair its markers first"
                    .into(),
            );
        }
    };

    let changed = old != block;
    Ok((new, changed))
}

pub(crate) fn remove_workspace_config(text: &str, project: &str) -> Result<(String, bool), String> {
    let begin = format!("{BEGIN_WORKSPACE}{project}");
    let end = format!("{END_WORKSPACE}{project}");

    let lines: Vec<_> = text.split_inclusive('\n').collect();
    let starts: Vec<_> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim_end_matches('\n').trim_end_matches('\r') == begin)
        .map(|(i, _)| i)
        .collect();
    let ends: Vec<_> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim_end_matches('\n').trim_end_matches('\r') == end)
        .map(|(i, _)| i)
        .collect();

    match (starts.as_slice(), ends.as_slice()) {
        ([], []) => Ok((text.to_string(), false)),
        ([start], [stop]) if start < stop => {
            let mut res = lines[..*start].concat();
            res.push_str(&lines[*stop + 1..].concat());
            Ok((res, true))
        }
        _ => Err(
            "malformed or duplicate managed SSH workspace block; repair its markers first".into(),
        ),
    }
}

#[cfg(test)]
pub(crate) fn safe_write_ssh_config(path: &Path, content: &str) -> Result<(), String> {
    let mut output = crate::cloudflare::files::Output::prepare(path, true, true)?;
    output.stage(content.as_bytes())?;
    output.publish()
}

pub(crate) fn default_ssh_config(config_path: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(p) = config_path {
        Ok(p)
    } else {
        let home = std::env::var_os("HOME").ok_or("HOME environment variable is unset")?;
        Ok(PathBuf::from(home).join(".ssh/config"))
    }
}

pub(crate) fn preflight_ssh_config(config_file: &Path, hub: &str) -> Result<(), String> {
    let output = match std::process::Command::new("ssh")
        .args(["-G", "-F"])
        .arg(config_file)
        .arg(hub)
        .output()
    {
        Ok(out) => out,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err("OpenSSH client ('ssh') is not installed or not found on PATH. Install OpenSSH to connect to your hub.".into());
        }
        Err(e) => return Err(format!("cannot run ssh preflight: {e}")),
    };
    if !output.status.success() {
        return Err("SSH configuration preflight failed. Check the syntax of your local SSH config and retry; configuration diagnostics may contain private values and are not copied here.".into());
    }

    // Inspect effective configuration to verify prerequisite tools.
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("proxycommand ") {
            let cmd = trimmed["proxycommand ".len()..].trim();
            if cmd.contains("cloudflared") {
                match std::process::Command::new("cloudflared")
                    .arg("--version")
                    .output()
                {
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        return Err("cloudflared is not installed or not found on PATH. Install cloudflared to connect through Cloudflare Access.".into());
                    }
                    Err(e) => {
                        return Err(format!("failed to check cloudflared prerequisite: {e}"));
                    }
                }
            }
        }
    }

    Ok(())
}

pub(crate) fn classify_ssh_error(
    status: std::process::ExitStatus,
    stderr: &[u8],
    op: &str,
) -> String {
    let err_text = String::from_utf8_lossy(stderr);
    let lower = err_text.to_ascii_lowercase();

    if lower.contains("remote host identification has changed")
        || lower.contains("host key verification failed")
        || lower.contains("offending key")
        || lower.contains("host key changed")
    {
        "hub SSH host key verification failed or changed: verify host key in ~/.ssh/known_hosts before connecting".into()
    } else if lower.contains("permission denied (publickey")
        || lower.contains("no identities found")
        || lower.contains("agent refused operation")
        || lower.contains("publickey")
    {
        "SSH authentication failed: missing, locked, or unauthorized owner SSH key. Add your key to ssh-agent with ssh-add, or verify the public key on the hub.".into()
    } else if (lower.contains("access")
        && (lower.contains("login")
            || lower.contains("token")
            || lower.contains("session")
            || lower.contains("browser")
            || lower.contains("error")))
        || lower.contains("cloudflare")
        || lower.contains("403 forbidden")
    {
        "Cloudflare Access sign-in required or tunnel connection failed: log in with cloudflared or verify your Cloudflare Access session.".into()
    } else if lower.contains("could not resolve hostname")
        || lower.contains("connection timed out")
        || lower.contains("connection refused")
        || lower.contains("network is unreachable")
        || lower.contains("no route to host")
        || lower.contains("operation timed out")
    {
        "hub is unreachable over SSH: check your network connection, DNS, and ensure the hub is powered on.".into()
    } else if stderr.is_empty() {
        format!(
            "SSH command failed ({op}). Follow the native diagnostic displayed in your terminal above and retry."
        )
    } else if let Some(code) = status.code() {
        if code == 255 {
            format!("SSH connection failed ({op})")
        } else {
            format!("remote node command failed on hub ({op})")
        }
    } else {
        format!("SSH connection failed ({op})")
    }
}

fn query_workspace_address(config_file: &Path, hub: &str, project: &str) -> Result<String, String> {
    use std::io::IsTerminal;
    preflight_ssh_config(config_file, hub)?;

    let is_term = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();

    let mut cmd = std::process::Command::new("ssh");
    cmd.arg("-F")
        .arg(config_file)
        .args(["-o", "ForwardAgent=no"]);
    if is_term {
        cmd.stderr(std::process::Stdio::inherit());
    } else {
        cmd.args(["-o", "BatchMode=yes"]);
        cmd.stderr(std::process::Stdio::piped());
    }
    cmd.stdout(std::process::Stdio::piped());
    cmd.args([hub, "/usr/bin/veg-node", "workspace", "ssh-config", project]);
    let output = cmd.output().map_err(|e| format!("cannot run ssh: {e}"))?;
    if !output.status.success() {
        return Err(classify_ssh_error(
            output.status,
            &output.stderr,
            "query workspace address",
        ));
    }
    let address = String::from_utf8(output.stdout).map_err(|_| "invalid workspace response")?;
    let address = address.trim_end_matches('\n').trim_end_matches('\r');
    if !veg_common::egress::valid_workspace_address(address) {
        return Err("invalid workspace address received from hub".into());
    }
    Ok(address.to_string())
}

fn show_workspace_ssh_config(config_file: &Path, project: &str) -> Result<(), String> {
    if !valid_project(project) {
        return Err("invalid workspace name".into());
    }
    let config = if config_file.exists() {
        std::fs::read_to_string(config_file)
            .map_err(|e| format!("cannot read {}: {e}", config_file.display()))?
    } else {
        return Err(format!("SSH config not found at {}", config_file.display()));
    };
    let hub = hub_alias(&config)?;
    let address = query_workspace_address(config_file, hub, project)?;
    print!("{}", stanza(project, hub, &address)?);
    Ok(())
}

fn install_workspace_ssh_config(config_file: &Path, project: &str) -> Result<(), String> {
    if !valid_project(project) {
        return Err("invalid workspace name".into());
    }
    let mut output = crate::cloudflare::files::Output::prepare(config_file, true, true)?;
    let config = output.text()?.to_string();
    let hub = hub_alias(&config)?;
    let address = query_workspace_address(config_file, hub, project)?;
    let (new_config, changed) = merge_workspace_config(&config, project, hub, &address)?;
    if changed {
        output.stage(new_config.as_bytes())?;
        output.publish()?;
        println!(
            "Installed workspace '{project}' into {} (Host veg-workspace-{project})",
            config_file.display()
        );
    } else {
        println!(
            "Workspace '{project}' is already installed in {} (unchanged)",
            config_file.display()
        );
    }
    Ok(())
}

fn uninstall_workspace_ssh_config(config_file: &Path, project: &str) -> Result<(), String> {
    if !valid_project(project) {
        return Err("invalid workspace name".into());
    }
    if !config_file.exists() {
        println!(
            "Workspace '{project}' is not present in {}",
            config_file.display()
        );
        return Ok(());
    }
    let mut output = crate::cloudflare::files::Output::prepare(config_file, true, true)?;
    let config = output.text()?.to_string();
    let (new_config, changed) = remove_workspace_config(&config, project)?;
    if changed {
        output.stage(new_config.as_bytes())?;
        output.publish()?;
        println!(
            "Removed workspace '{project}' from {}",
            config_file.display()
        );
    } else {
        println!(
            "Workspace '{project}' was not found in {}",
            config_file.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_ssh_config_rejects_injection_and_uses_actual_address() {
        let hub = "veg-hub-00000000-0000-0000-0000-000000000001";
        assert_eq!(
            hub_alias(&format!("Host {hub}\n User root\nHost *\n")).unwrap(),
            hub
        );
        assert!(hub_alias(&format!("Host {hub}\nHost {hub}\n")).is_err());
        assert!(hub_alias("Host *").is_err());
        let config = stanza("alpha", hub, "10.231.2.3").unwrap();
        assert!(config.contains("HostName 10.231.2.3\n    User ubuntu\n    Port 22\n"));
        assert!(config.contains(&format!("ProxyJump veg-jump@{hub}\n    ForwardAgent no\n")));
        for name in [
            "",
            "1a",
            "a.b",
            "a\nUser root",
            "-ofoo",
            "x;id",
            &"a".repeat(41),
        ] {
            assert!(stanza(name, hub, "10.231.2.3").is_err());
        }
        for addr in [
            "10.231.0.1",
            "10.231.1.255",
            "::1",
            "192.168.1.1",
            "10.231.2.3\nUser root",
        ] {
            assert!(stanza("alpha", hub, addr).is_err());
        }
        assert!(stanza("alpha", "veg-hub-x\n", "10.231.2.3").is_err());
    }

    #[test]
    fn managed_block_merge_and_remove_idempotence_in_tempdir() {
        let temp = tempfile::tempdir().unwrap();
        let config_path = temp.path().join("config");
        let hub = "veg-hub-00000000-0000-0000-0000-000000000001";

        let initial_text = "Host custom-server\n    HostName 192.168.1.50\n    User admin\n";
        safe_write_ssh_config(&config_path, initial_text).unwrap();

        // Check permissions
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::metadata(&config_path).unwrap().permissions();
            assert_eq!(perms.mode() & 0o777, 0o600);
        }

        assert!(
            merge_workspace_config(
                "Host veg-workspace-my-ws\n User root\n",
                "my-ws",
                hub,
                "10.231.2.10"
            )
            .is_err()
        );
        // Merge workspace
        let (new_cfg, changed) =
            merge_workspace_config(initial_text, "my-ws", hub, "10.231.2.10").unwrap();
        assert!(changed);
        assert!(
            new_cfg.contains("Host custom-server\n    HostName 192.168.1.50\n    User admin\n")
        );
        assert!(new_cfg.contains("# BEGIN VegetableOS workspace my-ws\n"));
        assert!(new_cfg.contains("Host veg-workspace-my-ws\n    HostName 10.231.2.10\n"));
        assert!(
            new_cfg.contains("ProxyJump veg-jump@veg-hub-00000000-0000-0000-0000-000000000001\n")
        );
        assert!(new_cfg.contains("ForwardAgent no\n"));
        assert!(new_cfg.contains("# END VegetableOS workspace my-ws\n"));

        // Idempotent merge: second merge with same params produces changed == false
        let (second_cfg, second_changed) =
            merge_workspace_config(&new_cfg, "my-ws", hub, "10.231.2.10").unwrap();
        assert!(!second_changed);
        assert_eq!(second_cfg, new_cfg);

        // Update with new address replaces in place without touching unrelated text
        let (updated_cfg, updated_changed) =
            merge_workspace_config(&new_cfg, "my-ws", hub, "10.231.2.20").unwrap();
        assert!(updated_changed);
        assert!(
            updated_cfg.contains("Host custom-server\n    HostName 192.168.1.50\n    User admin\n")
        );
        assert!(updated_cfg.contains("HostName 10.231.2.20\n"));
        assert!(!updated_cfg.contains("HostName 10.231.2.10\n"));

        // Removal
        let (cleaned_cfg, removed) = remove_workspace_config(&updated_cfg, "my-ws").unwrap();
        assert!(removed);
        assert_eq!(cleaned_cfg.trim(), initial_text.trim());

        // Removal when not present
        let (same_cfg, not_removed) = remove_workspace_config(&cleaned_cfg, "my-ws").unwrap();
        assert!(!not_removed);
        assert_eq!(same_cfg, cleaned_cfg);
    }

    #[test]
    fn installed_workspace_precedes_wildcard_defaults_and_closes_its_scope() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config");
        let original = "Host *\n    User other-owner\n    ForwardAgent yes\n";
        let (config, _) = merge_workspace_config(
            original,
            "website",
            "veg-hub-00000000-0000-0000-0000-000000000001",
            "10.231.2.10",
        )
        .unwrap();
        assert!(config.ends_with(original));
        safe_write_ssh_config(&path, &config).unwrap();
        // -G only parses local configuration; it never opens an SSH connection.
        let output = std::process::Command::new("ssh")
            .args(["-G", "-F"])
            .arg(&path)
            .arg("veg-workspace-website")
            .output()
            .unwrap();
        assert!(output.status.success());
        let effective = String::from_utf8(output.stdout).unwrap();
        assert!(effective.lines().any(|line| line == "user ubuntu"));
        assert!(effective.lines().any(|line| line == "forwardagent no"));
        assert!(effective.lines().any(|line| line == "hostname 10.231.2.10"));
        assert_eq!(
            remove_workspace_config(&config, "website").unwrap().0,
            original
        );
    }

    #[test]
    fn safe_write_rejects_symlink() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("real_config");
        std::fs::write(&target, "content").unwrap();
        let link = temp.path().join("symlink_config");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let err = safe_write_ssh_config(&link, "new content").unwrap_err();
        assert!(err.contains("never a symlink"));
        assert_eq!(std::fs::read_to_string(target).unwrap(), "content");
    }

    #[test]
    fn ssh_error_classification_handles_all_failure_modes_without_leaks() {
        use std::os::unix::process::ExitStatusExt;
        let ssh_err = std::process::ExitStatus::from_raw(255 << 8);
        let node_err = std::process::ExitStatus::from_raw(1 << 8);

        // Host key error
        let msg = classify_ssh_error(ssh_err, b"Host key verification failed.", "test-op");
        assert!(msg.contains("host key verification failed or changed"));

        // Locked/missing key
        let msg = classify_ssh_error(ssh_err, b"Permission denied (publickey).", "test-op");
        assert!(msg.contains("SSH authentication failed"));

        // Cloudflare Access
        let msg = classify_ssh_error(
            ssh_err,
            b"Cloudflare Access login required: token missing",
            "test-op",
        );
        assert!(msg.contains("Cloudflare Access sign-in required"));

        // Unreachable
        let msg = classify_ssh_error(
            ssh_err,
            b"ssh: connect to host hub port 22: Connection timed out",
            "test-op",
        );
        assert!(msg.contains("hub is unreachable"));

        // Remote node failure (non-255 exit code)
        let msg = classify_ssh_error(node_err, b"internal error", "test-op");
        assert!(msg.contains("remote node command failed on hub (test-op)"));

        // Terminal fallback when stderr was inherited (empty in buffer)
        let msg = classify_ssh_error(ssh_err, b"", "start owner registration");
        assert!(msg.contains("SSH command failed (start owner registration). Follow the native diagnostic displayed in your terminal above and retry."));
    }
}
