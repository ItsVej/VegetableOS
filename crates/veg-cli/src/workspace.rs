//! Local node operations use the fixed installed binary, never PATH or a shell.
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};

pub const BEGIN_WORKSPACE: &str = "# BEGIN VegetableOS workspace ";
pub const END_WORKSPACE: &str = "# END VegetableOS workspace ";

pub fn run(args: &[String]) -> Result<(), String> {
    if args.first().map(String::as_str) == Some("mcp") {
        return crate::instructions::run_mcp(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("agents-md") {
        return crate::instructions::run_agents(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("skills") {
        return crate::instructions::run(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "t3-connect") {
        return t3_connect(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "network") {
        return network(&args[1..]);
    }
    if let Some("ssh-config") = args.first().map(String::as_str) {
        return handle_ssh_config(&args[1..]);
    }
    if args != ["list"]
        && !matches!(args, [action,_] if matches!(action.as_str(), "create"|"start"|"stop"|"delete"|"upgrade"|"verify"|"status"|"snapshots"))
        && !matches!(args, [action,_,flag] if action == "create" && flag == "--whole-machine")
        && !matches!(args, [action,_,flag,_] if action == "create" && flag == "--size")
    {
        return Err(
            "usage: veg workspace create <project> [--size <n>GiB | --whole-machine]; upgrade|start|stop|delete|verify|status|snapshots <project>; list (run as root on the node); skills list|add|update|remove; agents-md show|set|clear; ssh-config <project> [--write | --uninstall] [--hub-config <hub.toml>] [--config <path>]"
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
    let mut hub_config = None;

    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--install" | "--write" => install = true,
            "--uninstall" => uninstall = true,
            "--hub-config" => {
                hub_config = Some(PathBuf::from(
                    iter.next().ok_or("--hub-config needs a path")?,
                ));
            }
            "--config" => {
                let path = iter
                    .next()
                    .ok_or("usage: veg workspace ssh-config <project> [--write | --uninstall] [--hub-config <hub.toml>] [--config <path>]")?;
                config_path = Some(PathBuf::from(path));
            }
            s if s.starts_with("--") => {
                return Err(format!(
                    "unknown option: {s}. usage: veg workspace ssh-config <project> [--write | --uninstall] [--hub-config <hub.toml>] [--config <path>]"
                ));
            }
            p => {
                if project.is_some() {
                    return Err(
                        "usage: veg workspace ssh-config <project> [--write | --uninstall] [--hub-config <hub.toml>] [--config <path>]"
                            .into(),
                    );
                }
                project = Some(p);
            }
        }
    }

    let project = project.ok_or(
        "usage: veg workspace ssh-config <project> [--write | --uninstall] [--hub-config <hub.toml>] [--config <path>]",
    )?;
    if uninstall && hub_config.is_some() {
        return Err("--hub-config is only used for workspace setup, not --uninstall".into());
    }
    if install && uninstall {
        return Err("cannot specify both --write/--install and --uninstall".into());
    }

    let config_file = default_ssh_config(config_path)?;

    if uninstall {
        uninstall_workspace_ssh_config(&config_file, project)
    } else if install {
        setup_config(&config_file, project, hub_config.as_deref(), true)
    } else {
        setup_config(&config_file, project, hub_config.as_deref(), false)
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
        "Host veg-workspace-{project}\n    HostName {address}\n    User ubuntu\n    Port 22\n    ProxyJump veg-jump@{hub}\n    ForwardAgent no\n    HostKeyAlias veg-workspace-{project}\n    UserKnownHostsFile ~/.ssh/vegetableos_known_hosts\n    StrictHostKeyChecking yes\n"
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

fn t3_connect(args: &[String]) -> Result<(), String> {
    let [name] = args else {
        return Err("usage: veg workspace t3-connect NAME (VEG_OWNER_URL, VEG_OWNER_NODE, VEG_OWNER_COOKIE_JAR required)".into());
    };
    if !valid_project(name) {
        return Err("invalid workspace name".into());
    }
    let base = std::env::var("VEG_OWNER_URL").map_err(|_| "VEG_OWNER_URL required")?;
    let url = url::Url::parse(&base).map_err(|_| "invalid owner URL")?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("owner URL must be an HTTPS origin".into());
    }
    let node = std::env::var("VEG_OWNER_NODE").map_err(|_| "VEG_OWNER_NODE required")?;
    if !veg_common::validation::valid_dns(&node, false) {
        return Err("invalid node".into());
    }
    let jar = std::env::var("VEG_OWNER_COOKIE_JAR").map_err(|_| "VEG_OWNER_COOKIE_JAR required")?;
    let endpoint = format!(
        "{}/owner/nodes/{node}/workspaces/{name}/t3-login",
        base.trim_end_matches('/')
    );
    let call = |body: Option<String>| -> Result<String, String> {
        let mut command = std::process::Command::new("/usr/bin/curl");
        command.args([
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "60",
            "--cookie",
            &jar,
            &endpoint,
        ]);
        if let Some(body) = body {
            command.args([
                "--request",
                "POST",
                "--header",
                "Content-Type: application/json",
                "--data",
                &body,
            ]);
        }
        let out = command.output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(
                "owner API request failed; sign in to Canopy and export a current cookie jar"
                    .into(),
            );
        }
        String::from_utf8(out.stdout).map_err(|e| e.to_string())
    };

    let mut value: serde_json::Value =
        serde_json::from_str(&call(Some("{}".into()))?).map_err(|_| "invalid T3 response")?;
    let mut shown = false;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(610);
    loop {
        if !shown && let (Some(url), Some(code)) = (value["url"].as_str(), value["code"].as_str()) {
            println!("Approve in T3: {url}\nCode: {code}");
            shown = true;
        }
        match value["state"].as_str() {
            Some("connected") => {
                println!("Connected");
                return Ok(());
            }
            Some("waiting" | "cancelling") => {}
            _ => return Err("T3 sign-in failed or expired; try again from Canopy".into()),
        }
        if std::time::Instant::now() >= deadline {
            return Err("T3 sign-in timed out".into());
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        value = serde_json::from_str(&call(None)?).map_err(|_| "invalid T3 response")?;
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

fn query_workspace_identity(
    config_file: &Path,
    hub: &str,
    project: &str,
) -> Result<veg_common::workspace_ssh::Identity, String> {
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
    cmd.args([
        hub,
        "sudo",
        "-n",
        "/usr/bin/veg-node",
        "workspace",
        "ssh-config",
        project,
    ]);
    let output = cmd.output().map_err(|e| format!("cannot run ssh: {e}"))?;
    if !output.status.success() {
        if String::from_utf8_lossy(&output.stderr)
            .to_ascii_lowercase()
            .contains("sudo:")
        {
            return Err("workspace SSH identity query requires passwordless sudo for the owner hub account; verify owner access on the hub and retry".into());
        }
        return Err(classify_ssh_error(
            output.status,
            &output.stderr,
            "query workspace SSH identity",
        ));
    }
    let response = String::from_utf8(output.stdout).map_err(|_| "invalid workspace response")?;
    veg_common::workspace_ssh::Identity::parse(&response)
}

// Resolve only public connection metadata. Never print the private hub block.
fn connection(config: &str, hub_config: Option<&Path>) -> Result<(String, String), String> {
    if let Some(hub_config) = hub_config {
        if config.lines().any(|line| {
            let mut words = line.split_whitespace();
            words.next().is_some_and(|w| w.eq_ignore_ascii_case("host"))
                && words.any(|w| w.starts_with("veg-hub-"))
        }) {
            hub_alias(config)?;
        }
        let block = crate::cloudflare::files::read_block(hub_config)?;
        let alias = format!("veg-hub-{}", block.fleet_id);
        if let Ok(existing) = hub_alias(config)
            && existing != alias
        {
            return Err("hub block and SSH config name different fleets".into());
        }
        return Ok((alias, block.cloudflare.ssh_hostname));
    }
    let alias = hub_alias(config)?;
    let mut selected = false;
    for line in config.lines() {
        let words: Vec<_> = line.split_whitespace().collect();
        if words
            .first()
            .is_some_and(|s| s.eq_ignore_ascii_case("host"))
        {
            selected = words.get(1) == Some(&alias);
        } else if selected
            && let [key, "cloudflared", "access", "ssh", "--hostname", hostname] = words.as_slice()
            && key.eq_ignore_ascii_case("proxycommand")
            && veg_common::validation::valid_dns(hostname, true)
        {
            return Ok((alias.into(), (*hostname).into()));
        }
    }
    Err("Cannot find the Cloudflare SSH hostname. Use --hub-config /path/to/hub.toml only on the computer that ran veg cloudflare setup (it is secret; do not copy it). With an existing LAN hub entry, run --write directly to preserve it. On a new computer, use the public SSH block printed on the preparation computer as the hub entry; do not add a duplicate hub entry.".into())
}

fn hub_user(config: &str, alias: &str) -> String {
    let mut selected = false;
    for line in config.lines() {
        let words: Vec<_> = line.split_whitespace().collect();
        if words
            .first()
            .is_some_and(|s| s.eq_ignore_ascii_case("host"))
        {
            selected = words.get(1) == Some(&alias);
        } else if selected
            && let [key, user] = words.as_slice()
            && key.eq_ignore_ascii_case("user")
            && veg_common::install_config::valid_owner_username(user)
        {
            return (*user).into();
        }
    }
    veg_common::install_config::default_owner_username()
}

fn prerequisite_hints(
    host: &str,
    macos: bool,
    mut probe: impl FnMut(&[&str]) -> bool,
) -> Vec<String> {
    if !probe(&["--version"]) {
        return vec![if macos {
            "Install cloudflared: brew install cloudflared".into()
        } else {
            "Install cloudflared using your Linux distro package instructions: https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/".into()
        }];
    }
    let url = format!("https://{host}");
    if !probe(&["access", "token", "--app", &url]) {
        return vec![format!(
            "Sign in to Cloudflare Access: cloudflared access login {url}"
        )];
    }
    vec![]
}

fn setup_config(
    config_file: &Path,
    project: &str,
    hub_config: Option<&Path>,
    write: bool,
) -> Result<(), String> {
    if !valid_project(project) {
        return Err("invalid workspace name".into());
    }
    let config = match std::fs::read_to_string(config_file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("cannot read SSH config: {e}")),
    };
    let (hub, hostname) = match connection(&config, hub_config) {
        Ok((hub, hostname)) => (hub, Some(hostname)),
        Err(_) if write && hub_config.is_none() && hub_alias(&config).is_ok() => {
            // A LAN-only route needs no Cloudflare metadata. Preserve and use it.
            (hub_alias(&config)?.to_string(), None)
        }
        Err(error) => return Err(error),
    };
    if let Some(hostname) = &hostname {
        for hint in prerequisite_hints(hostname, cfg!(target_os = "macos"), |args| {
            std::process::Command::new("cloudflared")
                .args(args)
                .output()
                .is_ok_and(|o| o.status.success())
        }) {
            eprintln!("{hint}");
        }
    }
    let user = hub_user(&config, &hub);
    let fleet = hub.strip_prefix("veg-hub-").ok_or("invalid hub alias")?;
    let portable_hub = if let Some(hostname) = &hostname {
        crate::cloudflare::files::ssh("", fleet, hostname, &user, config_file)?.0
    } else {
        String::new()
    };
    // Query through the existing route, including a deliberately edited LAN route.
    // With no local alias, use a private temporary config and Cloudflare directly.
    let mut query_config = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
    query_config
        .write_all(if hub_alias(&config).is_ok() {
            config.as_bytes()
        } else {
            portable_hub.as_bytes()
        })
        .map_err(|e| e.to_string())?;
    let identity = query_workspace_identity(query_config.path(), &hub, project)?;
    let address = &identity.address;
    if !write {
        print!("{portable_hub}{}", managed_block(project, &hub, address)?);
        return Ok(());
    }
    if let Some(parent) = config_file.parent() {
        let existed = parent.exists();
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        if !existed && parent.file_name().is_some_and(|name| name == ".ssh") {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))
                .map_err(|e| e.to_string())?;
        }
    }
    let mut output = crate::cloudflare::files::Output::prepare(config_file, true, true)?;
    if output.text()? != config {
        return Err("SSH config changed during setup; retry".into());
    }
    let base = if hub_alias(&config).is_ok() {
        config.clone()
    } else {
        format!("{portable_hub}{config}")
    };
    let (new_config, _) = merge_workspace_config(&base, project, &hub, address)?;
    update_known_hosts(&known_hosts_path()?, project, &identity.host_keys)?;
    if new_config != config {
        output.stage(new_config.as_bytes())?;
        output.publish()?;
    }
    crate::workspace_runtime::install(config_file, project)?;
    eprintln!(
        "T3 Code setup complete. Choose SSH mode, host veg-workspace-{project}, directory /workspace (desktop version {}).",
        veg_common::t3_runtime::VERSION
    );
    Ok(())
}

fn uninstall_workspace_ssh_config(config_file: &Path, project: &str) -> Result<(), String> {
    if !valid_project(project) {
        return Err("invalid workspace name".into());
    }
    update_known_hosts(&known_hosts_path()?, project, &[])?;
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

fn known_hosts_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("HOME environment variable is unset")?;
    Ok(PathBuf::from(home).join(".ssh/vegetableos_known_hosts"))
}

fn update_known_hosts(path: &Path, project: &str, keys: &[String]) -> Result<(), String> {
    if !valid_project(project) {
        return Err("invalid workspace name".into());
    }
    if keys.is_empty() && !path.exists() {
        return Ok(());
    }
    if let Some(parent) = path.parent()
        && !parent.exists()
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(parent)
            .map_err(|e| e.to_string())?;
    }
    let mut output = crate::cloudflare::files::Output::prepare(path, true, true)?;
    let old = output.text()?.to_string();
    let alias = format!("veg-workspace-{project}");
    let mut previous = Vec::new();
    let mut new = String::new();
    for line in old.split_inclusive('\n') {
        if line.split_whitespace().next() == Some(&alias) {
            let key = line.trim().strip_prefix(&alias).unwrap_or_default().trim();
            previous.push(veg_common::validation::public_key(key).map_or_else(
                |_| "invalid managed pin".into(),
                |key| key.trim_end().to_string(),
            ));
        } else {
            new.push_str(line);
        }
    }
    if !new.is_empty() && !new.ends_with('\n') {
        new.push('\n');
    }
    for key in keys {
        new.push_str(&alias);
        new.push(' ');
        new.push_str(key);
        new.push('\n');
    }
    previous.sort();
    previous.dedup();
    if !previous.is_empty() && !keys.is_empty() && previous != keys {
        eprintln!(
            "Workspace {project} host keys changed (for example, after recreation). Updating from the authenticated hub:"
        );
        for (label, list) in [("old", previous.as_slice()), ("new", keys)] {
            for key in list {
                match veg_common::validation::public_key_fingerprint(key) {
                    Ok((kind, fingerprint)) => eprintln!("  {label}: {kind} {fingerprint}"),
                    Err(_) => eprintln!("  {label}: invalid managed pin (no fingerprint)"),
                }
            }
        }
    }
    if new != old {
        output.stage(new.as_bytes())?;
        output.publish()?;
    }
    Ok(())
}

// Use an exported browser cookie jar, so the CLI has exactly the same owner
// session and Access checks as Canopy. No node-local mutation bypass.
fn network(args: &[String]) -> Result<(), String> {
    let (action, name, box_name) = match args {
        [action, name] if action == "show" => (action.as_str(), name.as_str(), None),
        [action, name, box_name] if action == "allow" || action == "deny" => {
            (action.as_str(), name.as_str(), Some(box_name.as_str()))
        }
        _ => {
            return Err(concat!(
                "usage: veg workspace network show NAME; ",
                "allow|deny NAME other-workspaces|local-network|internet ",
                "(VEG_OWNER_URL, VEG_OWNER_NODE and VEG_OWNER_COOKIE_JAR required)"
            )
            .into());
        }
    };
    if !valid_project(name) {
        return Err("invalid workspace name".into());
    }
    let base = std::env::var("VEG_OWNER_URL").map_err(|_| "VEG_OWNER_URL required")?;
    let url = url::Url::parse(&base).map_err(|_| "invalid owner URL")?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("owner URL must be an HTTPS origin".into());
    }
    let node = std::env::var("VEG_OWNER_NODE").map_err(|_| "VEG_OWNER_NODE required")?;
    if !veg_common::validation::valid_dns(&node, false) {
        return Err("invalid node".into());
    }
    let jar = std::env::var("VEG_OWNER_COOKIE_JAR").map_err(|_| "VEG_OWNER_COOKIE_JAR required")?;
    let endpoint = format!(
        "{}/owner/nodes/{node}/workspaces/{name}/network",
        base.trim_end_matches('/')
    );
    let call = |body: Option<String>| -> Result<String, String> {
        let mut command = std::process::Command::new("/usr/bin/curl");
        command.args([
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "60",
            "--cookie",
            &jar,
            &endpoint,
        ]);
        if let Some(body) = body {
            command.args([
                "--header",
                "Content-Type: application/json",
                "--data",
                &body,
            ]);
        }
        let out = command.output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(
                "owner API request failed; sign in to Canopy and export a current cookie jar"
                    .into(),
            );
        }
        String::from_utf8(out.stdout).map_err(|e| e.to_string())
    };
    let current = call(None)?;
    if action == "show" {
        println!("{current}");
        return Ok(());
    }
    let field = match box_name {
        Some("other-workspaces") => "other_workspaces",
        Some("local-network") => "local_network",
        Some("internet") => "internet",
        _ => return Err("invalid network permission".into()),
    };
    let mut value: serde_json::Value = serde_json::from_str(&current).map_err(|e| e.to_string())?;
    let policy = value
        .get_mut("policy")
        .and_then(serde_json::Value::as_object_mut)
        .ok_or("network policy missing")?;
    policy.insert(field.into(), serde_json::json!(action == "allow"));
    println!(
        "{}",
        call(Some(
            serde_json::to_string(policy).map_err(|e| e.to_string())?
        ))?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_hosts_replaces_only_workspace_and_preserves_other_entries() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("vegetableos_known_hosts");
        let key =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
                .to_string();
        let other = format!("veg-workspace-other {key}\n");
        std::fs::write(&path, &other).unwrap();
        update_known_hosts(&path, "alpha", std::slice::from_ref(&key)).unwrap();
        let first = std::fs::read_to_string(&path).unwrap();
        update_known_hosts(&path, "alpha", std::slice::from_ref(&key)).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), first);
        let changed = key.replace("AAAAIA", "AAAAIB");
        update_known_hosts(&path, "alpha", std::slice::from_ref(&changed)).unwrap();
        let updated = std::fs::read_to_string(&path).unwrap();
        assert_eq!(updated, format!("{other}veg-workspace-alpha {changed}\n"));
        std::fs::write(&path, format!("{other}veg-workspace-alpha broken\n")).unwrap();
        update_known_hosts(&path, "alpha", std::slice::from_ref(&key)).unwrap();
        std::fs::write(&path, format!("{other}veg-workspace-alpha broken\n")).unwrap();
        update_known_hosts(&path, "alpha", &[]).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), other);
    }

    #[test]
    fn probes_offer_plain_platform_fixes_without_token_output() {
        let hints = prerequisite_hints("ssh.example.com", true, |_| false);
        assert_eq!(hints, ["Install cloudflared: brew install cloudflared"]);
        assert!(
            prerequisite_hints("ssh.example.com", false, |_| false)[0].contains("Linux distro")
        );
        assert!(prerequisite_hints("ssh.example.com", false, |_| true).is_empty());
        let mut calls = vec![];
        let hints = prerequisite_hints("ssh.example.com", false, |args| {
            calls.push(args.join(" "));
            args == ["--version"]
        });
        assert_eq!(calls[1], "access token --app https://ssh.example.com");
        assert_eq!(
            hints,
            ["Sign in to Cloudflare Access: cloudflared access login https://ssh.example.com"]
        );
    }

    #[test]
    fn portable_hub_rejects_hostname_injection() {
        let alias = "veg-hub-00000000-0000-0000-0000-000000000001";
        let absent = None;
        let config = format!(
            "Host {alias}\n ProxyCommand cloudflared access ssh --hostname ssh.example.com\n"
        );
        assert_eq!(connection(&config, absent).unwrap().1, "ssh.example.com");
        assert!(connection(&config.replace("ssh.example.com", "$(id)"), absent).is_err());
        assert!(
            connection(
                &config.replace("ssh.example.com", "ssh.example.com extra"),
                absent
            )
            .is_err()
        );
    }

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
        assert!(
            effective
                .lines()
                .any(|line| line == "hostkeyalias veg-workspace-website")
        );
        assert!(
            effective
                .lines()
                .any(|line| line == "stricthostkeychecking true")
        );
        assert!(
            effective
                .lines()
                .any(|line| line.starts_with("userknownhostsfile ")
                    && line.ends_with("/.ssh/vegetableos_known_hosts"))
        );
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
