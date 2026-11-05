//! Owner-computer setup uses the same short-lived owner session as Canopy.
use serde_json::{Value, json};
use std::{io::Read, os::unix::fs::PermissionsExt};
const USAGE: &str = "veg workspace skills list|add <source.json>|update <source.json>|remove <name> --hub https://canopy.example --session <cookie-header-file>";

pub fn run(args: &[String]) -> Result<(), String> {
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
    if positional == ["list"] {
        println!("{}", config["skills"]);
        return Ok(());
    }
    let input = match positional.as_slice() {
        ["add" | "update", path] => Some(
            serde_json::from_slice::<Value>(&std::fs::read(path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?,
        ),
        ["remove", _] => None,
        _ => return Err(USAGE.into()),
    };
    change(&mut config, positional[0], positional[1], input)?;
    // Cached file contents are host-owned and never accepted in the owner edit API.
    let body =
        json!({"agents":config["agents"],"skills":config["skills"],"revision":config["revision"]});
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
mod tests {
    use super::*;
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
