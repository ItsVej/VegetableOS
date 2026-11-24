//! Root control only; never exposed to the fleet MCP or a tenant.
use serde_json::{Value, json};
use std::{fs, io::Write, os::unix::fs::PermissionsExt, path::PathBuf};
use veg_common::instructions::Config;
pub(crate) fn from_stdin() -> Result<Value, String> {
    use std::io::Read;
    let mut body = String::new();
    std::io::stdin()
        .take(1_048_577)
        .read_to_string(&mut body)
        .map_err(|e| e.to_string())?;
    if body.len() > 1_048_576 {
        return Err("instructions too large".into());
    }
    crate::control::dispatch_relay(&["instructions-sync".into(), body])
}
fn path() -> PathBuf {
    #[cfg(test)]
    if let Some(root) = crate::panic::test_root() {
        return root.join("instructions.json");
    }
    "/var/lib/vegetableos/instructions.json".into()
}
fn safe_store_path(path: &std::path::Path) -> Result<(), String> {
    #[cfg(test)]
    if crate::panic::test_root().is_some_and(|root| path.starts_with(root)) {
        return Ok(());
    }
    crate::init::safe_path(path)
}
fn load() -> Result<Option<Config>, String> {
    let path = path();
    safe_store_path(&path)?;
    match fs::read(path) {
        Ok(bytes) => {
            let config: Config = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            config.validate()?;
            Ok(Some(config))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
pub(crate) fn provision(project: &str) -> Result<(), String> {
    let warning = deliver(project, load()?.as_ref())?;
    if !warning.is_empty() {
        eprintln!("instructions: {warning}");
    }
    Ok(())
}

pub(crate) fn windows_context(name: &str) -> Result<Value, String> {
    crate::workspace::validate_name(name)?;
    let config = load()?.unwrap_or_default();
    let node =
        crate::approve::node_identity(std::path::Path::new("/var/lib/vegetableos/tls/local.json"))?;
    let target = veg_common::instructions::windows_target(&node, name);
    let config = config.for_workspace(&target);
    let mut agents = config.agents;
    if let Some(local) = config
        .workspace_agents
        .get(&target)
        .filter(|text| !text.is_empty())
    {
        agents.push_str("\n\n## Owner workspace instructions\n\n");
        agents.push_str(local);
    }
    Ok(json!({
        "agents": agents,
        "skills": config.skills.into_iter().filter(|s| s.enabled).map(|s| {
            json!({"name": s.name, "files": s.files})
        }).collect::<Vec<_>>()
    }))
}

fn deliver(project: &str, configured: Option<&Config>) -> Result<String, String> {
    let config = configured.cloned().unwrap_or_default();
    config.validate()?;
    crate::workspace::validate_name(project)?;
    let node = if !config.workspace_mcp.is_empty()
        || !config.workspace_agents.is_empty()
        || config
            .skills
            .iter()
            .any(|s| s.workspaces.is_some() || !s.excluded_workspaces.is_empty())
    {
        crate::approve::node_identity(std::path::Path::new("/var/lib/vegetableos/tls/local.json"))?
    } else {
        String::new()
    };
    let config = config.for_workspace(&format!("{node}/{project}"));
    let mut payload = serde_json::to_value(&config).map_err(|e| e.to_string())?;
    let mut packages = serde_json::Map::new();
    for server in config.workspace_mcp.values().flat_map(|s| s.values()) {
        if let veg_common::workspace_mcp::Server::Catalog { package } = server {
            packages.insert(
                package.clone(),
                json!(veg_common::workspace_mcp::package(package)?),
            );
        }
    }
    payload["mcp_packages"] = json!(packages);
    payload["builtin_only"] = json!(configured.is_none());
    let output = crate::workspace::command_status(
        "/usr/bin/incus",
        &[
            "exec",
            &format!("ws-{project}"),
            "--",
            "/usr/bin/python3",
            "-c",
            include_str!("../../../templates/ubuntu-26.04/fleet-instructions.py"),
        ],
        Some(&serde_json::to_string(&payload).map_err(|e| e.to_string())?),
    )
    .map_err(|_| "guest instructions delivery failed".to_owned())?;
    let warnings = serde_json::from_str::<Value>(&output).ok();
    Ok(
        if warnings
            .as_ref()
            .and_then(|v| v["warnings"].as_array())
            .is_some_and(|a| !a.is_empty())
        {
            "guest setup has warnings: check MCP configuration and home links".into()
        } else {
            String::new()
        },
    )
}
fn bounded_errors(errors: &[String]) -> String {
    // Closed diagnostics only; sanitize and bound defensively at the transport boundary.
    let mut result = String::new();
    for error in errors {
        if !result.is_empty() {
            result.push_str("; ");
        }
        result.extend(
            error
                .chars()
                .map(|c| {
                    if c.is_ascii_graphic() || c == ' ' {
                        c
                    } else {
                        '?'
                    }
                })
                .take(512),
        );
        result.truncate(result.len().min(4096));
        if result.len() == 4096 {
            break;
        }
    }
    result
}
pub(crate) fn sync(body: &str) -> Result<Value, String> {
    let config: Config = serde_json::from_str(body).map_err(|e| e.to_string())?;
    config.validate()?;
    let path = path();
    safe_store_path(&path)?;
    {
        use std::os::unix::fs::OpenOptionsExt;
        let audit = path.with_extension("audit.jsonl");
        safe_store_path(&audit)?;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(audit)
            .map_err(|_| "cannot open instructions audit")?;
        writeln!(file, "{}", json!({"event":"instructions_sync_attempt","revision":config.revision(),"time":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e|e.to_string())?.as_secs()})).map_err(|_|"cannot write instructions audit")?;
        file.sync_all()
            .map_err(|_| "cannot sync instructions audit")?;
    }
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or("missing parent")?)
        .map_err(|e| e.to_string())?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    temp.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    let parent = path.parent().ok_or("missing parent")?.to_owned();
    temp.persist(path).map_err(|e| e.to_string())?;
    fs::File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    let mut errors = Vec::new();
    let mut warnings = false;
    for (project, _) in crate::workspace::allocations()? {
        // Runtime allocations have different instance names and no workspace disk.
        if crate::workspace::get_instance(&project)?.is_some_and(|v| v["status_code"] == 103) {
            match deliver(&project, Some(&config)) {
                Ok(warning) => warnings |= !warning.is_empty(),
                Err(_) => errors.push(format!("{project}: guest instructions delivery failed")),
            }
        }
    }
    for (name, address) in crate::workspace::windows_allocations()? {
        let Some(instance) = crate::incus::api("GET", &format!("/instances/{name}"), None, true)?
        else {
            continue;
        };
        if crate::windows_workspace::is_pilot(&instance)
            && instance["status_code"] == 103
            && (crate::windows_workspace::validate(&instance, &name, Some(&address)).is_err()
                || crate::windows_context::deliver(&name, &instance).is_err())
        {
            errors.push(format!("{name}: Windows instructions delivery failed"));
        }
    }
    if errors.is_empty() {
        Ok(
            json!({"revision":config.revision(),"status": if warnings { "synced with warnings: check workspace MCP configuration and home links" } else { "synced; stopped workspaces apply on start" }}),
        )
    } else {
        Ok(json!({"error":bounded_errors(&errors),"status":"retrying"}))
    }
}

/// Advisory metadata only, executed without root privileges inside the guest.
pub(crate) fn installed(workspace: &str) -> Result<Value, String> {
    crate::workspace::validate_name(workspace)?;
    if !crate::workspace::get_instance(workspace)?.is_some_and(|v| v["status_code"] == 103) {
        return Ok(json!({"state":"stopped","skills":[]}));
    }
    let output = crate::workspace::command_status(
        "/usr/bin/incus",
        &[
            "exec",
            &format!("ws-{workspace}"),
            "--",
            "/usr/sbin/runuser",
            "-u",
            "ubuntu",
            "--",
            "/usr/bin/python3",
            "-c",
            include_str!("../../../templates/ubuntu-26.04/installed-skills.py"),
        ],
        None,
    )
    .map_err(|_| "installed skills unavailable")?;
    if output.len() > 1_048_576 {
        return Err("installed skills too large".into());
    }
    let value: Value = serde_json::from_str(&output).map_err(|_| "installed skills unavailable")?;
    let skills = value["skills"]
        .as_array()
        .ok_or("installed skills unavailable")?;
    if value["state"] != "running"
        || skills.len() > 512
        || skills.iter().any(|skill| {
            [("name", 128), ("description", 2048), ("location", 512)]
                .iter()
                .any(|(key, limit)| skill[*key].as_str().is_none_or(|text| text.len() > *limit))
        })
    {
        return Err("installed skills unavailable".into());
    }
    Ok(
        json!({"state":"running", "skills":skills.iter().map(|skill| json!({"name":skill["name"], "description":skill["description"], "location":skill["location"]})).collect::<Vec<_>>()}),
    )
}

/// Root control shares validation and delivery with owner-session saves.
pub(crate) fn mcp(args: &[String]) -> Result<Value, String> {
    let workspace = args.get(1).ok_or("missing MCP workspace")?;
    crate::workspace::validate_name(workspace)?;
    let node =
        crate::approve::node_identity(std::path::Path::new("/var/lib/vegetableos/tls/local.json"))?;
    let target = format!("{node}/{workspace}");
    let mut config = load()?.unwrap_or_default();
    if args[0] == "workspace-mcp-list" {
        return Ok(json!({"builtin":"veg-mcp","servers":config.workspace_mcp.get(&target)}));
    }
    let name = args.get(2).ok_or("missing MCP name")?;
    if !veg_common::workspace_mcp::name(name) {
        return Err("reserved or invalid MCP name".into());
    }
    let servers = config.workspace_mcp.entry(target).or_default();
    if args[0] == "workspace-mcp-add" {
        let server: veg_common::workspace_mcp::Server =
            serde_json::from_str(args.get(3).ok_or("missing MCP entry")?)
                .map_err(|_| "invalid credential-free MCP entry")?;
        server.validate()?;
        servers.insert(name.clone(), server);
    } else {
        servers.remove(name);
    }
    sync(&serde_json::to_string(&config).map_err(|e| e.to_string())?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn errors_are_sanitized_and_bounded_and_stderr_is_closed() {
        assert_eq!(bounded_errors(&["é\n".repeat(1000)]).len(), 512);
        assert_eq!(bounded_errors(&vec!["x".repeat(1000); 100]).len(), 4096);
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|_, _| {
                Ok(json!({"success":false,"stderr":"guest-secret".repeat(10000)}))
            }));
        });
        assert_eq!(
            deliver("demo", Some(&Config::default())).unwrap_err(),
            "guest instructions delivery failed"
        );
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    }
    #[test]
    fn no_saved_config_still_migrates_builtin_guidance() {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let observed = calls.clone();
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(move |name, value| {
                observed.set(observed.get() + 1);
                assert_eq!(name, "workspace-command");
                assert!(
                    value[1][5]
                        .as_str()
                        .unwrap()
                        .contains("LEGACY_ACCESS_INSTRUCTIONS")
                );
                Ok(json!({"success":true,"stdout":"installed","stderr":""}))
            }));
        });
        provision("demo").unwrap();
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        assert_eq!(calls.get(), 1);
    }
    #[test]
    fn delivery_uses_fixed_python_and_shared_warning_tolerant_runner() {
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(|name, value| {
                assert_eq!(name, "workspace-command");
                assert_eq!(value[0], "/usr/bin/incus");
                assert_eq!(value[1][0], "exec");
                assert_eq!(value[1][1], "ws-demo");
                assert_eq!(value[1][3], "/usr/bin/python3");
                assert!(value[1][5].as_str().unwrap().contains("O_NOFOLLOW"));
                Ok(json!({"success":true,"stdout":"installed","stderr":"harmless warning"}))
            }));
        });
        deliver("demo", Some(&Config::default())).unwrap();
        assert!(deliver("../bad", Some(&Config::default())).is_err());
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    }
}
