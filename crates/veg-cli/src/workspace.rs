//! Local node operations use the fixed installed binary, never PATH or a shell.
use std::os::unix::process::CommandExt;
pub fn run(args: &[String]) -> Result<(), String> {
    if let [action, project] = args
        && action == "ssh-config"
    {
        return ssh_config(project);
    }
    if args != ["list"]
        && !matches!(args, [action,_] if matches!(action.as_str(), "create"|"start"|"stop"|"delete"|"upgrade"|"verify"|"status"|"snapshots"))
        && !matches!(args, [action,_,flag,_] if action == "create" && flag == "--size")
    {
        return Err(
            "usage: veg workspace create <project> [--size <n>GiB]; upgrade|start|stop|delete|verify|status|snapshots <project>; list (run as root on the node)"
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
fn stanza(project: &str, hub: &str, address: &str) -> Result<String, String> {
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
fn ssh_config(project: &str) -> Result<(), String> {
    if !valid_project(project) {
        return Err("invalid workspace name".into());
    }
    let config = std::fs::read_to_string(
        std::path::PathBuf::from(std::env::var_os("HOME").ok_or("HOME unset")?).join(".ssh/config"),
    )
    .map_err(|e| e.to_string())?;
    let hub = hub_alias(&config)?;
    let output = std::process::Command::new("ssh")
        .args([
            "-o",
            "ForwardAgent=no",
            "-o",
            "BatchMode=yes",
            hub,
            "/usr/bin/veg-node",
            "workspace",
            "ssh-config",
            project,
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("cannot read allocated workspace identity from hub".into());
    }
    let address = String::from_utf8(output.stdout).map_err(|_| "invalid workspace response")?;
    print!("{}", stanza(project, hub, address.trim_end_matches('\n'))?);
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
}
