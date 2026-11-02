//! Owner-facing update plan. OS authorization always stays in the dashboard.
use serde_json::{Value, json};
const USAGE: &str = "usage: veg update [--check] [--os-only|--workspaces-only|--self] [--yes]";
#[allow(clippy::too_many_lines)] // Keep the printed plan and its confirmed actions together.
pub fn run(args: &[String]) -> Result<(), String> {
    if args.iter().any(|a| {
        !matches!(
            a.as_str(),
            "--check" | "--os-only" | "--workspaces-only" | "--self" | "--yes"
        )
    }) || ["--os-only", "--workspaces-only", "--self"]
        .iter()
        .filter(|f| args.iter().any(|a| a == **f))
        .count()
        > 1
    {
        return Err(USAGE.into());
    }
    if args.iter().any(|a| a == "--self") {
        return self_update(args);
    }
    let hub = std::env::var("VEG_HUB_URL").map_err(
        |_| "Set VEG_HUB_URL to your dashboard HTTPS address, or use Settings → Updates.",
    )?;
    if !hub.starts_with("https://") || hub.contains(['?', '#', '@']) {
        return Err("VEG_HUB_URL must be a plain HTTPS origin".into());
    }
    let hub = hub.trim_end_matches('/');
    let get = || -> Result<Value, String> {
        ureq::get(&format!("{hub}/owner/updates"))
            .header("Cookie", &owner_cookie()?)
            .call()
            .map_err(|_| {
                "Cannot read update plan. Sign in to the dashboard and use Settings → Updates."
                    .to_owned()
            })?
            .body_mut()
            .read_to_string()
            .map_err(|e| e.to_string())
            .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()))
    };
    let plan = get()?;
    let rows = plan.as_array().ok_or("invalid update plan")?;
    for row in rows {
        if let Some(error) = row["error"].as_str() {
            println!("{}: {error}", row["node"]);
            continue;
        }
        println!(
            "{}: {} → {} ({})",
            row["name"].as_str().unwrap_or("Machine"),
            row["result"]["current_version"]
                .as_str()
                .unwrap_or("unknown"),
            row["result"]["target"]["version"]
                .as_str()
                .unwrap_or("unknown"),
            if row["result"]["available"] == true {
                "update available"
            } else {
                "up to date"
            }
        );
    }
    if args.iter().any(|a| a == "--check") {
        return Ok(());
    }
    let mut os_nodes = Vec::new();
    if !args.iter().any(|a| a == "--workspaces-only") {
        let nodes: Vec<_> = rows
            .iter()
            .filter(|r| r["result"]["available"] == true)
            .filter_map(|r| r["node"].as_str())
            .collect();
        if !nodes.is_empty() {
            os_nodes = nodes.iter().map(|n| (*n).to_owned()).collect();
            ureq::post(&format!("{hub}/owner/updates"))
                .header("Cookie", &owner_cookie()?)
                .header("Content-Type", "application/json")
                .send(json!({"nodes":nodes}).to_string().as_bytes())
                .map_err(|e| e.to_string())?;
            println!(
                "Review every machine and image digest, then approve with your passkey: {hub}/approvals/"
            );
        }
    }
    if !args.iter().any(|a| a == "--os-only")
        && confirm(
            args,
            "Checkpoint and update workspace packages (template refresh) in every workspace?",
        )?
    {
        for row in rows {
            if let Some(id) = row["node"].as_str() {
                let result = (|| -> Result<String, String> {
                    let text = ureq::post(&format!("{hub}/owner/updates/packages"))
                        .header("Cookie", &owner_cookie()?)
                        .header("Content-Type", "application/json")
                        .send(json!({"node":id}).to_string().as_bytes())
                        .map_err(|e| e.to_string())?
                        .body_mut()
                        .read_to_string()
                        .map_err(|e| e.to_string())?;
                    Ok(text)
                })();
                match result {
                    Ok(text) => println!("{id}: {text}"),
                    Err(e) => eprintln!("{id}: package update failed: {e}"),
                }
            }
        }
    }
    if !args
        .iter()
        .any(|a| a == "--workspaces-only" || a == "--os-only")
    {
        self_update(args)?;
    }
    if !os_nodes.is_empty() {
        follow(hub, &os_nodes)?;
    }
    Ok(())
}

fn self_update(args: &[String]) -> Result<(), String> {
    use std::{
        fs,
        io::{Read, Write},
        os::unix::fs::PermissionsExt,
    };
    let source = std::env::var("VEG_RELEASE_SOURCE")
        .unwrap_or_else(|_| veg_common::updates::DEFAULT_SOURCE.into());
    let (bytes, sig) = veg_common::updates::read_source(&source)?;
    let m = veg_common::release::verify(&bytes, &sig).map_err(|e| {
        if e == "no release key pinned" {
            "no release key pinned yet".into()
        } else {
            e
        }
    })?;
    let platform = format!(
        "{}-{}",
        std::env::consts::ARCH,
        if cfg!(target_os = "macos") {
            "apple-darwin"
        } else if cfg!(target_env = "musl") {
            "unknown-linux-musl"
        } else {
            "unknown-linux-gnu"
        }
    );
    let Some(artifact) = m
        .cli
        .as_ref()
        .and_then(|a| a.iter().find(|a| a.platform == platform))
    else {
        println!(
            "Release {} has no CLI artifact for {platform}. Install from a trusted source checkout; this binary was not replaced.",
            m.tag
        );
        return Ok(());
    };
    println!("CLI update: {} for {platform}", m.tag);
    if args.iter().any(|a| a == "--check") {
        return Ok(());
    }
    if !args.iter().any(|a| a == "--yes") {
        println!("Replace this CLI? Type yes to continue:");
        let mut answer = String::new();
        std::io::stdin()
            .read_line(&mut answer)
            .map_err(|e| e.to_string())?;
        if answer.trim() != "yes" {
            return Err("CLI update cancelled".into());
        }
    }
    let binary = std::env::current_exe().map_err(|e| e.to_string())?;
    let parent = binary.parent().ok_or("CLI directory unavailable")?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    let mut input: Box<dyn Read> = if source.starts_with("https://") {
        Box::new(
            ureq::get(&artifact.url)
                .call()
                .map_err(|e| e.to_string())?
                .into_body()
                .into_reader(),
        )
    } else {
        let path = std::path::Path::new(source.strip_prefix("file://").unwrap_or(&source));
        let dir = if path.is_dir() {
            path
        } else {
            path.parent().ok_or("release directory missing")?
        };
        Box::new(fs::File::open(dir.join(format!("veg-{platform}"))).map_err(|e| e.to_string())?)
    };
    std::io::copy(&mut input.by_ref().take(artifact.size + 1), &mut tmp)
        .map_err(|e| e.to_string())?;
    tmp.flush().map_err(|e| e.to_string())?;
    if veg_common::release::checksum(fs::File::open(tmp.path()).map_err(|e| e.to_string())?)?
        != (artifact.size, artifact.sha256.clone())
    {
        return Err("CLI artifact checksum mismatch; binary was not replaced".into());
    }
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())?;
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    tmp.persist(&binary).map_err(|e| e.to_string())?;
    fs::File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    println!("CLI updated to {}.", m.tag);
    Ok(())
}

fn confirm(args: &[String], message: &str) -> Result<bool, String> {
    if args.iter().any(|a| a == "--yes") {
        return Ok(true);
    }
    println!("{message} Type yes to continue:");
    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .map_err(|e| e.to_string())?;
    Ok(answer.trim() == "yes")
}
fn follow(hub: &str, nodes: &[String]) -> Result<(), String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_mins(30);
    let mut previous = String::new();
    while std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_secs(5));
        let Ok(mut response) = ureq::get(&format!("{hub}/owner/updates"))
            .header("Cookie", &owner_cookie()?)
            .call()
        else {
            continue;
        };
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|e| e.to_string())?;
        let plan: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let rows = plan.as_array().ok_or("invalid progress")?;
        let mut complete = 0;
        let mut states = Vec::new();
        for row in rows.iter().filter(|r| {
            r["node"]
                .as_str()
                .is_some_and(|n| nodes.iter().any(|id| id == n))
        }) {
            let state = row["result"]["progress"]["state"]
                .as_str()
                .unwrap_or("unavailable");
            stopped(row)?;
            if state == "healthy" {
                complete += 1;
            }
            states.push(format!("{}: {state}", row["name"]));
        }
        let current = states.join("\n");
        if current != previous {
            println!("{current}");
            previous = current;
        }
        if complete == nodes.len() {
            return Ok(());
        }
    }
    Err("Update progress timed out. Inspect Settings → Updates before retrying.".into())
}

// Owner session cookies stay on the calling host, never in a workspace or ledger.
fn owner_cookie() -> Result<String, String> {
    use std::os::unix::fs::MetadataExt;
    let Some(path) = std::env::var_os("VEG_OWNER_COOKIE_FILE") else {
        return Ok(String::new());
    };
    let meta = std::fs::symlink_metadata(&path).map_err(|_| "owner cookie file unavailable")?;
    if !meta.is_file()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o777 != 0o600
        || meta.len() > 16384
    {
        return Err(
            "owner cookie file must be a private 0600 regular file owned by this user".into(),
        );
    }
    let cookie = std::fs::read_to_string(path).map_err(|_| "owner cookie file unreadable")?;
    let cookie = cookie.trim_end_matches('\n');
    if cookie.bytes().any(|b| b < 32 || b == 127) {
        return Err("invalid owner cookie file".into());
    }
    Ok(cookie.into())
}

fn stopped(row: &Value) -> Result<(), String> {
    let state = row["result"]["progress"]["state"]
        .as_str()
        .unwrap_or("unavailable");
    let rollout = row["result"].get("rollout").unwrap_or(&row["rollout"]);
    if matches!(
        state,
        "failed" | "rolled_back" | "rollback_requested" | "undo_failed"
    ) || rollout["state"] == "failed"
    {
        return Err(format!(
            "{}: {state}; rollout stopped. Inspect Settings → Updates before retrying. {}",
            row["node"],
            rollout["error"].as_str().unwrap_or("")
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fleet_update_follow_stops_on_failed_undo_or_rollout() {
        for row in [
            json!({"node":"a","result":{"progress":{"state":"undo_failed"}}}),
            json!({"node":"a","result":{"progress":{"state":"staged"},"rollout":{"state":"failed","error":"UNDO FAILED on a"}}}),
            json!({"node":"a","error":"offline","rollout":{"state":"failed","error":"staging stopped"}}),
        ] {
            let error = stopped(&row).unwrap_err();
            assert!(error.contains("rollout stopped"));
            assert!(error.contains("Inspect Settings"));
        }
        assert!(stopped(&json!({"result":{"progress":{"state":"healthy"}}})).is_ok());
    }
}
