//! Owner-computer setup uses the same short-lived owner session as Canopy.
use serde_json::{Value, json};
use std::{io::Read, os::unix::fs::PermissionsExt};
const USAGE: &str = "veg workspace skills list|add <source.json>|update <source.json>|remove <name> --hub https://canopy.example --session <cookie-header-file>";

pub fn run(args: &[String]) -> Result<(), String> {
    run_setup(args, "skills")
}
pub fn run_agents(args: &[String]) -> Result<(), String> {
    run_setup(args, "agents")
}
pub fn run_mcp(args: &[String]) -> Result<(), String> {
    run_setup(args, "mcp")
}
fn run_setup(args: &[String], kind: &str) -> Result<(), String> {
    let mut positional = Vec::new();
    let mut hub = None;
    let mut session = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--hub" => hub = iter.next(),
            "--session" => session = iter.next(),
            _ => positional.push(arg.as_str()),
        }
    }
    let url = url::Url::parse(hub.ok_or(USAGE)?).map_err(|e| e.to_string())?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("hub must be an HTTPS origin".into());
    }
    let session = session.ok_or(USAGE)?;
    if std::fs::metadata(session)
        .map_err(|_| "cannot stat session file")?
        .permissions()
        .mode()
        & 0o077
        != 0
    {
        return Err("session file must be private (chmod 600)".into());
    }
    let cookie = std::fs::read_to_string(session).map_err(|_| "cannot read owner session file")?;
    let cookie = cookie.trim();
    if cookie.starts_with("Cookie:")
        || cookie.len() > 16384
        || cookie.contains(['\r', '\n'])
        || !cookie.contains("__Host-veg-owner=")
    {
        return Err(
            "expected a Canopy Cookie header value with its signed-in owner session".into(),
        );
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(std::time::Duration::from_secs(300)))
        .build()
        .into();
    let endpoint = format!("{}/owner/instructions", url.origin().ascii_serialization());
    let mut response = agent
        .get(&endpoint)
        .header("Cookie", cookie)
        .call()
        .map_err(|_| "owner API refused request; sign in to Canopy again")?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(1_048_577)
        .read_to_end(&mut bytes)
        .map_err(|_| "cannot read owner API response")?;
    if bytes.len() > 1_048_576 {
        return Err("owner response too large".into());
    }
    let mut config: Value =
        serde_json::from_slice(&bytes).map_err(|_| "invalid owner API response")?;
    strip_files(&mut config);
    if kind == "mcp" {
        if mcp_change(&mut config, &positional)? {
            return Ok(());
        }
    } else if kind == "agents" {
        if agents_change(&mut config, &positional)? {
            return Ok(());
        }
    } else if skills_change(&mut config, &positional)? {
        return Ok(());
    }
    // Cached file contents are host-owned and never accepted in the owner edit API.
    let body = json!({"agents":config["agents"],"skills":config["skills"],"revision":config["revision"],"workspace_mcp":config.get("workspace_mcp").cloned().unwrap_or_else(||json!({})),"workspace_agents":config.get("workspace_agents").cloned().unwrap_or_else(||json!({}))});
    agent
        .post(endpoint)
        .header("Cookie", cookie)
        .header("Content-Type", "application/json")
        .send(serde_json::to_vec(&body).map_err(|e| e.to_string())?)
        .map_err(|e| {
            if matches!(e, ureq::Error::StatusCode(409)) {
                "Instructions changed; reload and retry."
            } else {
                "owner API refused save; sign in again or check delivery status"
            }
        })?;
    println!("Saved. Stopped workspaces apply on start; offline machines sync on reconnect.");
    Ok(())
}
fn mcp_change(config: &mut Value, args: &[&str]) -> Result<bool, String> {
    let usage = "veg workspace mcp list <node/workspace> | add <node/workspace> <name> <entry.json> | remove <node/workspace> <name> --hub <https-origin> --session <cookie-file>";
    let target = match args {
        ["list", t] | ["remove", t, _] | ["add", t, _, _] => *t,
        _ => return Err(usage.into()),
    };
    if !veg_common::instructions::workspace_target(target) {
        return Err("invalid workspace target".into());
    }
    if args[0] == "list" {
        println!(
            "veg-mcp (built-in, always present)\n{}",
            config["workspace_mcp"][target]
        );
        return Ok(true);
    }
    if !veg_common::workspace_mcp::name(args[2]) {
        return Err("invalid or reserved MCP name".into());
    }
    if config.get("workspace_mcp").is_none() {
        config["workspace_mcp"] = json!({});
    }
    if config["workspace_mcp"].get(target).is_none() {
        config["workspace_mcp"][target] = json!({});
    }
    if args[0] == "add" {
        let mut text = String::new();
        std::fs::File::open(args[3])
            .map_err(|_| "cannot open MCP entry")?
            .take(16385)
            .read_to_string(&mut text)
            .map_err(|_| "cannot read MCP entry")?;
        if text.len() > 16384 {
            return Err("MCP entry too large".into());
        }
        let entry: veg_common::workspace_mcp::Server =
            serde_json::from_str(&text).map_err(|_| "invalid credential-free MCP entry")?;
        entry.validate()?;
        config["workspace_mcp"][target][args[2]] =
            serde_json::to_value(entry).map_err(|_| "invalid MCP entry")?;
    } else {
        config["workspace_mcp"][target]
            .as_object_mut()
            .ok_or("invalid MCP response")?
            .remove(args[2]);
    }
    Ok(false)
}
fn skills_change(config: &mut Value, positional: &[&str]) -> Result<bool, String> {
    if positional == ["list"] {
        println!("{}", config["skills"]);
        return Ok(true);
    }
    let input = match positional {
        ["add" | "update", path] => Some(
            serde_json::from_slice::<Value>(&std::fs::read(path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?,
        ),
        ["remove", _] => None,
        _ => return Err(USAGE.into()),
    };
    change(config, positional[0], positional[1], input)?;
    Ok(false)
}
fn agents_change(config: &mut Value, positional: &[&str]) -> Result<bool, String> {
    let usage = "veg workspace agents-md show|clear <node/workspace>; set <node/workspace> <file> --hub <https-origin> --session <cookie-header-file>";
    let target = match positional {
        ["show" | "clear", target] | ["set", target, _] => *target,
        _ => return Err(usage.into()),
    };
    if !veg_common::instructions::workspace_target(target) {
        return Err("invalid node/workspace identity".into());
    }
    if config.get("workspace_agents").is_none() {
        config["workspace_agents"] = json!({});
    }
    let texts = config["workspace_agents"]
        .as_object_mut()
        .ok_or("invalid workspace instructions response")?;
    match positional {
        ["show", _] => {
            println!(
                "{}",
                texts
                    .get(target)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            );
            return Ok(true);
        }
        ["clear", _] => {
            texts.remove(target);
        }
        ["set", _, path] => {
            let mut text = String::new();
            std::fs::File::open(path)
                .map_err(|e| e.to_string())?
                .take(65537)
                .read_to_string(&mut text)
                .map_err(|e| e.to_string())?;
            if text.len() > 65536 {
                return Err("workspace AGENTS.md exceeds 65536 bytes".into());
            }
            texts.insert(target.into(), json!(text));
        }
        _ => return Err(usage.into()),
    }
    Ok(false)
}
fn change(
    config: &mut Value,
    action: &str,
    name: &str,
    input: Option<Value>,
) -> Result<(), String> {
    let skills = config["skills"]
        .as_array_mut()
        .ok_or("invalid skills response")?;
    let name = match input.as_ref() {
        Some(v) => v["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("skill source requires a name")?,
        None => name,
    };
    let index = skills.iter().position(|s| s["name"] == name);
    match (action, index, input) {
        ("add", None, Some(skill)) => skills.push(skill),
        ("update", Some(i), Some(mut skill)) => {
            for field in ["workspaces", "excluded_workspaces"] {
                if skill.get(field).is_none()
                    && let Some(value) = skills[i].get(field)
                {
                    skill[field] = value.clone();
                }
            }
            skills[i] = skill;
        }
        ("remove", Some(i), None) => {
            skills.remove(i);
        }
        _ => return Err("add requires a new name; update/remove require an existing skill".into()),
    }
    Ok(())
}
fn strip_files(config: &mut Value) {
    for skill in config["skills"].as_array_mut().into_iter().flatten() {
        if let Some(obj) = skill.as_object_mut() {
            obj.remove("files");
        }
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn workspace_mcp_add_remove_and_builtin_guard() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), r#"{"type":"catalog","package":"clock"}"#).unwrap();
        let mut config =
            json!({"workspace_mcp":{"other/demo":{"keep":{"type":"catalog","package":"clock"}}}});
        mcp_change(
            &mut config,
            &["add", "node/demo", "clock", file.path().to_str().unwrap()],
        )
        .unwrap();
        assert_eq!(
            config["workspace_mcp"]["node/demo"]["clock"]["package"],
            "clock"
        );
        assert!(mcp_change(&mut config, &["remove", "node/demo", "veg-mcp"]).is_err());
        mcp_change(&mut config, &["remove", "node/demo", "clock"]).unwrap();
        assert_eq!(config["workspace_mcp"]["node/demo"], json!({}));
        assert!(config["workspace_mcp"]["other/demo"].get("keep").is_some());
    }
    #[test]
    fn workspace_agents_set_show_clear_and_limits() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "workspace text").unwrap();
        let path = file.path().to_str().unwrap();
        let mut config = json!({"agents":"fleet","workspace_agents":{"other/demo":"keep"}});
        assert!(!agents_change(&mut config, &["set", "node/demo", path]).unwrap());
        assert_eq!(config["workspace_agents"]["node/demo"], "workspace text");
        assert!(agents_change(&mut config, &["show", "node/demo"]).unwrap());
        assert!(!agents_change(&mut config, &["clear", "node/demo"]).unwrap());
        assert_eq!(config["workspace_agents"], json!({"other/demo":"keep"}));
        std::fs::write(file.path(), "x".repeat(65537)).unwrap();
        assert!(agents_change(&mut config, &["set", "node/demo", path]).is_err());
        assert!(agents_change(&mut config, &["clear", "node/../bad"]).is_err());
    }
    #[test]
    fn edits_preserve_targets_and_remove_host_files() {
        let mut config = json!({"skills":[{"name":"a","files":{},"workspaces":["node/demo"]}]});
        strip_files(&mut config);
        assert!(config["skills"][0].get("files").is_none());
        assert!(change(&mut config, "add", "file.json", Some(json!({"repo":"x"}))).is_err());
        assert!(change(&mut config, "add", "", Some(json!({"name":"a"}))).is_err());
        assert!(
            change(
                &mut config,
                "update",
                "",
                Some(json!({"name":"a","commit":"new","workspaces":[]}))
            )
            .is_ok()
        );
        assert_eq!(config["skills"][0]["workspaces"], json!([]));
        assert!(
            change(
                &mut config,
                "update",
                "",
                Some(json!({"name":"a","commit":"newer"}))
            )
            .is_ok()
        );
        assert_eq!(config["skills"][0]["workspaces"], json!([]));
        assert!(change(&mut config, "remove", "a", None).is_ok());
        assert_eq!(config["skills"], json!([]));
    }
}
