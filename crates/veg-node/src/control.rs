//! Root control endpoint. PID 1 accepts the socket; no caller supplies executable paths or FDs.
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    time::Duration,
};
const LIMIT: u64 = 1024 * 1024;

// Run by the systemd generator at boot/daemon-reload. No hub-controlled input.
// Publisher provisioning must daemon-reload after installing its root-owned config.
pub(crate) fn generate(output: &std::path::Path) -> Result<(), String> {
    use std::path::Path;
    if !rustix::process::geteuid().is_root() {
        return Err("generator requires root".into());
    }
    generate_from(
        output,
        Path::new("/etc/vegetableos/publisher"),
        Path::new("/var/lib"),
    )
}
fn generate_from(
    output: &std::path::Path,
    configs: &std::path::Path,
    base: &std::path::Path,
) -> Result<(), String> {
    use std::fs;
    crate::init::safe_path(configs)?;
    let mut paths = std::collections::BTreeSet::new();
    match fs::read_dir(configs) {
        Ok(entries) => {
            for entry in entries {
                let path = entry.map_err(|e| e.to_string())?.path();
                if path.extension().is_none_or(|e| e != "json") {
                    continue;
                }
                match publisher_config_paths(&path, base) {
                    Ok(workspace_paths) => paths.extend(workspace_paths),
                    Err(error) => {
                        eprintln!("skipping publisher config {}: {error}", path.display());
                    }
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    let body = publisher_write_paths(&paths.into_iter().collect::<Vec<_>>())?;
    let dir = output.join("vegetableos-node-control@.service.d");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fs::write(dir.join("publisher.conf"), body).map_err(|e| e.to_string())
}
fn publisher_config_paths(
    path: &std::path::Path,
    base: &std::path::Path,
) -> Result<Vec<std::path::PathBuf>, String> {
    veg_publisher::private_file(path)?;
    let config: veg_publisher::Config =
        serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let staging = publisher_staging(base, &config.workspace, &config.staging)?;
    let publication = config
        .publish_repo
        .parent()
        .ok_or("publication parent missing")?;
    crate::init::safe_path(publication)?;
    real_directory(publication)?;
    let paths = vec![staging, publication.to_owned()];
    publisher_write_paths(&paths)?;
    Ok(paths)
}
fn real_directory(path: &std::path::Path) -> Result<(), String> {
    if !std::fs::symlink_metadata(path)
        .map_err(|e| e.to_string())?
        .is_dir()
    {
        return Err("publisher path must be a real directory".into());
    }
    Ok(())
}
fn publisher_staging(
    base: &std::path::Path,
    workspace: &str,
    staging: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    use std::os::unix::fs::MetadataExt;
    crate::workspace::validate_name(workspace)?;
    let name = format!("vegetableos-publisher-{workspace}");
    let private = base.join("private").join(&name);
    // Only systemd's root-owned state-directory alias may be resolved. Never
    // canonicalize a receiver-owned repository or any of its descendants.
    let alias = base.join(&name);
    let parent = staging.parent().ok_or("staging parent missing")?;
    if parent == alias {
        let meta = std::fs::symlink_metadata(&alias).map_err(|e| e.to_string())?;
        let target = std::fs::read_link(&alias).map_err(|e| e.to_string())?;
        if !meta.file_type().is_symlink()
            || meta.uid() != 0
            || (target != private && target != std::path::Path::new("private").join(&name))
        {
            return Err("invalid systemd publisher alias".into());
        }
    } else if parent != private {
        return Err("staging must be directly inside its publisher state directory".into());
    }
    real_directory(&base.join("private"))?;
    real_directory(&private)?;
    let resolved = private.join(staging.file_name().ok_or("staging name missing")?);
    real_directory(&resolved)?;
    // The receiver can replace the child, but not this entry under root-only private/.
    Ok(private)
}
fn publisher_write_paths(paths: &[std::path::PathBuf]) -> Result<String, String> {
    let mut body = String::from("[Service]\n");
    for path in paths {
        let p = path.to_str().ok_or("non UTF-8 publisher path")?;
        // Keep generated unit syntax closed; never accept specifiers or quoting.
        if !p.starts_with("/var/lib/")
            || p.bytes()
                .any(|b| !b.is_ascii_alphanumeric() && !b"/-_.".contains(&b))
            || path
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        {
            return Err("publisher writes require plain absolute /var/lib paths".into());
        }
        body.push_str("ReadWritePaths=-");
        body.push_str(p);
        body.push('\n');
    }
    Ok(body)
}

fn validate(args: &[String]) -> Result<(), String> {
    let object = |s: &str| serde_json::from_str::<Value>(s).is_ok_and(|v| v.is_object());
    let valid = match args {
        [verb] => matches!(
            verb.as_str(),
            "panic" | "templates" | "prepare-thaw" | "paused-tasks" | "bot-status"
        ),
        [verb, task] if verb == "prepare-clear-pause" => crate::panic::validate_task(task).is_ok(),
        [verb, body] if verb == "bootstrap" => {
            body.len() <= 16384
                && serde_json::from_str::<Value>(body).is_ok_and(|v| {
                    matches!(v["action"].as_str(), Some("status" | "start" | "finish"))
                })
        }
        [verb, body] if verb == "request-bot" => object(body),
        [verb, body] if verb == "apply" => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Approval {
                operation: veg_common::authz::Operation,
                assertion: Value,
            }
            serde_json::from_str::<Approval>(body).is_ok_and(|a| {
                a.assertion.is_object()
                    && matches!(
                        a.operation.kind.as_str(),
                        "thaw"
                            | "template-edit"
                            | "egress"
                            | "publish"
                            | "restore"
                            | "clear-pause"
                            | "change-set"
                    )
            })
        }
        [verb, name, body] if verb == "prepare-template" => {
            crate::workspace::validate_name(name).is_ok() && object(body)
        }
        // Existing fleet MCP uses this same relay. It has no approve/restore/thaw verb.
        [fleet, verb] if fleet == "fleet" => {
            matches!(verb.as_str(), "nodes" | "status" | "list_tasks" | "panic")
        }
        [fleet, verb, body]
            if fleet == "fleet"
                && matches!(
                    verb.as_str(),
                    "propose_change" | "install_recipe" | "add_skill"
                ) =>
        {
            serde_json::from_str::<veg_node::changes::Request>(body).is_ok()
        }
        [fleet, verb, name] if fleet == "fleet" => {
            matches!(verb.as_str(), "start_task" | "stop_task" | "checkpoint")
                && crate::workspace::validate_name(name).is_ok()
        }
        [fleet, verb, after, limit] if fleet == "fleet" && verb == "ledger_query" => {
            after.parse::<i64>().is_ok_and(|n| n >= 0)
                && limit.parse::<u32>().is_ok_and(|n| (1..=50).contains(&n))
        }
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err("control grammar refused".into())
    }
}
fn peer(socket: &UnixStream, hub_uid: u32) -> Result<(), String> {
    let cred = rustix::net::sockopt::socket_peercred(socket).map_err(|e| e.to_string())?;
    if hub_uid == 0 || cred.uid.as_raw() != hub_uid {
        return Err("control peer refused".into());
    }
    Ok(())
}
fn request(socket: &mut UnixStream) -> Result<Value, String> {
    let mut bytes = Vec::new();
    socket
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("control request too large".into());
    }
    let args: Vec<String> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    validate(&args)?;
    if args.first().is_some_and(|v| v == "bootstrap") {
        return bootstrap_relay(&args[1]);
    }
    crate::panic::dispatch(&args)
}
fn bootstrap_relay(body: &str) -> Result<Value, String> {
    let mut socket = UnixStream::connect("/var/lib/vegetableos/bootstrap.sock")
        .map_err(|_| "bootstrap unavailable")?;
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    socket
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    writeln!(socket, "{body}").map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    socket
        .take(16385)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 16384 {
        return Err("bootstrap response too large".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "bootstrap response refused".into())
}
pub(crate) fn serve() -> Result<(), String> {
    if !rustix::process::geteuid().is_root() {
        return Err("control requires root".into());
    }
    let uid = std::process::Command::new("/usr/bin/id")
        .args(["-u", "veg-hub"])
        .output()
        .map_err(|e| e.to_string())?;
    if !uid.status.success() {
        return Err("hub user missing".into());
    }
    let uid = std::str::from_utf8(&uid.stdout)
        .map_err(|e| e.to_string())?
        .trim()
        .parse()
        .map_err(|_| "invalid hub uid")?;
    let fd = rustix::io::dup(std::io::stdin()).map_err(|e| e.to_string())?;
    let mut socket = UnixStream::from(fd);
    peer(&socket, uid)?;
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    socket
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let response = match request(&mut socket) {
        Ok(v) => json!({"result":v}),
        Err(e) => json!({"error":e}),
    };
    socket
        .write_all(&encode(&response)?)
        .map_err(|e| e.to_string())
}
fn encode(response: &Value) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec(response).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        bytes = br#"{"error":"control output too large"}"#.to_vec();
    }
    Ok(bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bootstrap_grammar_is_narrow() {
        for action in ["status", "start", "finish"] {
            assert!(validate(&["bootstrap".into(), json!({"action":action}).to_string()]).is_ok());
        }
        for body in ["{}", "[]", "{\"action\":\"approve\"}"] {
            assert!(validate(&["bootstrap".into(), body.into()]).is_err());
        }
        assert!(validate(&["bootstrap".into(), " ".repeat(16385)]).is_err());
        assert!(validate(&["bootstrap".into()]).is_err());
    }
    #[test]
    fn publisher_paths_are_exact_and_cannot_inject_unit_syntax() {
        assert_eq!(
            publisher_write_paths(&[
                "/var/lib/private/vegetableos-publisher-alpha".into(),
                "/var/lib/vegetableos/publication".into()
            ])
            .unwrap(),
            "[Service]\nReadWritePaths=-/var/lib/private/vegetableos-publisher-alpha\nReadWritePaths=-/var/lib/vegetableos/publication\n"
        );
        for path in [
            "/var/lib/%i",
            "/var/lib/a\nUser=evil",
            "/var/lib/../etc",
            "/etc",
            "/var/lib/a b",
        ] {
            assert!(publisher_write_paths(&[path.into()]).is_err());
        }
    }
    #[test]
    fn publisher_directories_refuse_stale_paths_and_receiver_symlinks() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("private/vegetableos-publisher-alpha");
        std::fs::create_dir_all(&state).unwrap();
        let repo = state.join("repo.git");
        assert!(publisher_staging(dir.path(), "alpha", &repo).is_err());
        assert!(real_directory(&repo).is_err());
        std::fs::create_dir(&repo).unwrap();
        assert_eq!(
            publisher_staging(dir.path(), "alpha", &repo).unwrap(),
            state
        );
        let alias = dir.path().join("vegetableos-publisher-alpha");
        symlink("private/vegetableos-publisher-alpha", &alias).unwrap();
        let via_alias = publisher_staging(dir.path(), "alpha", &alias.join("repo.git"));
        if rustix::process::geteuid().is_root() {
            assert_eq!(via_alias.unwrap(), state);
        } else {
            assert!(via_alias.is_err()); // Receiver-owned aliases are refused.
        }
        std::fs::remove_file(&alias).unwrap();
        symlink(dir.path(), &alias).unwrap();
        assert!(publisher_staging(dir.path(), "alpha", &alias.join("repo.git")).is_err());
        std::fs::remove_dir(&repo).unwrap();
        symlink(dir.path(), &repo).unwrap();
        assert!(publisher_staging(dir.path(), "alpha", &repo).is_err());
        assert!(real_directory(&repo).is_err());
        // A path removed after generation must not break panic/thaw namespaces.
        assert!(
            publisher_write_paths(&["/var/lib/stale".into()])
                .unwrap()
                .contains("ReadWritePaths=-/var/lib/stale")
        );
    }
    #[test]
    fn generator_skips_bad_workspace_config() {
        use std::os::unix::fs::PermissionsExt;
        // Production config validation requires root-owned, non-writable ancestors.
        if !rustix::process::geteuid().is_root() {
            return;
        }
        let dir = tempfile::tempdir_in("/var/lib").unwrap();
        let base = dir.path();
        let configs = base.join("configs");
        let state = base.join("private/vegetableos-publisher-alpha");
        std::fs::create_dir_all(&configs).unwrap();
        std::fs::create_dir_all(state.join("staging.git")).unwrap();
        let good = json!({
            "node":"node", "task":"task", "workspace":"alpha", "repo":"owner/repo",
            "default_branch":"main", "staging":state.join("staging.git"),
            "publish_repo":base.join("publication.git"), "receive_hooks":"/unused",
            "ledger":"/unused", "remote":"origin", "api_base":"https://example.invalid",
            "app_id":1, "installation_id":1, "key":"/unused"
        });
        let mut bad = good.clone();
        bad["workspace"] = json!("missing");
        for (name, config) in [("good", good), ("bad", bad)] {
            let path = configs.join(format!("{name}.json"));
            std::fs::write(&path, config.to_string()).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let output = base.join("output");
        generate_from(&output, &configs, base).unwrap();
        let body = std::fs::read_to_string(
            output.join("vegetableos-node-control@.service.d/publisher.conf"),
        )
        .unwrap();
        assert!(body.contains(&format!("ReadWritePaths=-{}\n", state.display())));
        assert!(!body.contains("staging.git"));
        assert!(!body.contains("missing"));
    }
    #[test]
    fn bounded_protocol() {
        let (mut reader, mut writer) = UnixStream::pair().unwrap();
        let sender = std::thread::spawn(move || {
            writer
                .write_all(&vec![b' '; usize::try_from(LIMIT).unwrap() + 1])
                .unwrap();
            writer.shutdown(std::net::Shutdown::Write).unwrap();
        });
        assert_eq!(
            request(&mut reader).unwrap_err(),
            "control request too large"
        );
        sender.join().unwrap();
        let output =
            encode(&json!({"result":"x".repeat(usize::try_from(LIMIT).unwrap())})).unwrap();
        assert!(output.len() < usize::try_from(LIMIT).unwrap());
        assert_eq!(
            serde_json::from_slice::<Value>(&output).unwrap()["error"],
            "control output too large"
        );
    }
    #[test]
    fn changes_remain_typed_requests_only() {
        for verb in ["propose_change", "install_recipe", "add_skill"] {
            let body = r#"{"workspace":"demo","recipe":"codex","skill":null}"#;
            validate(&["fleet".into(), verb.into(), body.into()]).unwrap();
            let injected = body.replace("\"skill\":null", "\"skill\":null,\"approved\":true");
            assert!(validate(&["fleet".into(), verb.into(), injected]).is_err());
        }
    }
    #[test]
    fn closed_grammar() {
        for args in [
            vec!["panic"],
            vec!["templates"],
            vec!["prepare-thaw"],
            vec!["paused-tasks"],
            vec!["bot-status"],
            vec!["prepare-template", "build", "{}"],
            vec!["request-bot", "{}"],
            vec!["fleet", "panic"],
            vec!["prepare-clear-pause", "task"],
            vec!["fleet", "start_task", "build"],
            vec!["fleet", "stop_task", "build"],
            vec!["fleet", "checkpoint", "build"],
            vec!["fleet", "ledger_query", "0", "50"],
        ] {
            validate(&args.into_iter().map(str::to_owned).collect::<Vec<_>>()).unwrap();
        }
        for kind in [
            "thaw",
            "template-edit",
            "egress",
            "publish",
            "restore",
            "clear-pause",
            "change-set",
        ] {
            let body = json!({"operation":{"kind":kind,"node":"node","target":"build","parameters":{},"id":vec![0u8;32],"expires":123},"assertion":{}}).to_string();
            validate(&["apply".into(), body]).unwrap();
        }
        for args in [
            vec!["/bin/sh"],
            vec!["panic", "extra"],
            vec!["fleet", "restore"],
            vec!["prepare-template", "../x", "{}"],
            vec!["prepare-template", "build", "[]"],
            vec!["apply", "{}"],
            vec!["approve", "pin-owner", "{}"],
            vec!["systemctl", "start", "evil.service"],
            vec!["prepare-clear-pause", "../x"],
        ] {
            assert!(validate(&args.into_iter().map(str::to_owned).collect::<Vec<_>>()).is_err());
        }
    }
    #[test]
    fn kernel_peer_credentials_refuse_other_uid_and_root() {
        let (a, _) = UnixStream::pair().unwrap();
        let uid = rustix::process::geteuid().as_raw();
        assert!(peer(&a, uid.wrapping_add(1)).is_err());
        assert!(peer(&a, 0).is_err());
        if uid != 0 {
            peer(&a, uid).unwrap();
        }
    }
}
