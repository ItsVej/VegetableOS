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
    if let Err(error) = crate::repository_storage::generate(output) {
        eprintln!("receiver mounts unavailable: {error}");
    }
    generate_independent(
        output,
        &generate_adoption_socket(output),
        Path::new("/etc/vegetableos/publisher"),
        Path::new("/var/lib"),
    )
}
fn generate_independent(
    output: &std::path::Path,
    adoption: &Result<(), String>,
    configs: &std::path::Path,
    base: &std::path::Path,
) -> Result<(), String> {
    if adoption.is_err() {
        eprintln!("adoption listener disabled: configuration unavailable");
    }
    generate_from(output, configs, base)
}
#[test]
fn adoption_error_does_not_skip_publisher() {
    let dir = tempfile::tempdir().unwrap();
    generate_independent(
        dir.path(),
        &Err("bad adoption config".into()),
        std::path::Path::new("/etc/vegetableos/publisher-test-absent"),
        dir.path(),
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(
            dir.path()
                .join("vegetableos-node-control@.service.d/publisher.conf")
        )
        .unwrap(),
        "[Service]\n"
    );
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

#[allow(clippy::too_many_lines)] // Keep the complete closed grammar in one auditable match.
pub(crate) fn validate(args: &[String]) -> Result<(), String> {
    let object = |s: &str| serde_json::from_str::<Value>(s).is_ok_and(|v| v.is_object());
    let valid = match args {
        [verb] => matches!(
            verb.as_str(),
            "adoption-fence"
                | "panic"
                | "start-work-status"
                | "network-control-addresses"
                | "prepare-model-route"
                | "prepare-github-connect"
                | "prepare-thaw"
                | "paused-tasks"
                | "update-check"
                | "update-apply"
                | "update-stage"
                | "update-undo"
                | "update-status"
                | "owner-status"
                | "owner-recovery"
                | "owner-complete"
                | "owner-adoption-pin"
                | "owner-archives"
                | "owner-cancel-prepare"
        ),
        [verb, workspace] if verb == "workspace-mcp-list" || verb == "workspace-ssh-provision" => {
            crate::workspace::validate_name(workspace).is_ok()
        }
        [verb, workspace, name] if verb == "workspace-mcp-remove" => {
            crate::workspace::validate_name(workspace).is_ok()
                && veg_common::workspace_mcp::name(name)
        }
        [verb, workspace, name, entry] if verb == "workspace-mcp-add" => {
            crate::workspace::validate_name(workspace).is_ok()
                && veg_common::workspace_mcp::name(name)
                && entry.len() < 16384
                && serde_json::from_str::<veg_common::workspace_mcp::Server>(entry)
                    .is_ok_and(|s| s.validate().is_ok())
        }
        [verb, body] if verb == "instructions-sync" => {
            body.len() < 1024 * 1024
                && serde_json::from_str::<veg_common::instructions::Config>(body)
                    .is_ok_and(|c| c.validate().is_ok())
        }
        [verb, body] if verb == "prepare-repository-binding" => {
            serde_json::from_str::<crate::repository_binding::Request>(body)
                .is_ok_and(|r| crate::workspace::validate_name(&r.workspace).is_ok())
        }
        [verb, body] if verb == "github-connect" => body.len() < 4096 && object(body),
        [verb, body] if verb == "adoption-mint" => {
            serde_json::from_str::<veg_common::adoption_control::Mint>(body)
                .is_ok_and(|r| r.valid())
        }
        [verb, body] if verb == "adoption-sign" => {
            serde_json::from_str::<veg_common::adoption_control::Sign>(body)
                .is_ok_and(|r| r.valid())
        }
        [verb, body] if verb == "recovery-copy" => {
            serde_json::from_str::<crate::recovery::Request>(body).is_ok()
        }
        [verb, name]
            if verb == "workspace-start"
                || verb == "workspace-stop"
                || verb == "windows-start"
                || verb == "windows-stop" =>
        {
            crate::workspace::validate_name(name).is_ok()
        }
        [verb, task] if verb == "prepare-clear-pause" => crate::panic::validate_task(task).is_ok(),
        [verb, body] if verb == "bootstrap" => {
            body.len() <= 16384
                && serde_json::from_str::<Value>(body).is_ok_and(|v| {
                    matches!(v["action"].as_str(), Some("status" | "start" | "finish"))
                })
        }
        [verb, body] if verb == "update-prepare" => serde_json::from_str::<Vec<String>>(body)
            .is_ok_and(|nodes| {
                !nodes.is_empty()
                    && nodes.len() <= 64
                    && nodes.iter().all(|n| veg_common::validation::valid_team(n))
            }),
        [verb, force] if verb == "update-packages-all" => {
            matches!(force.as_str(), "true" | "false")
        }
        [verb, body] if verb == "update-consume" => object(body),
        [verb, body] if verb == "owner-start" => object(body),
        [verb, body] if verb == "owner-candidate" => object(body),
        [verb, body] if verb == "owner-prepare" => object(body),
        [verb, body] if verb == "owner-finish" => object(body),
        [verb, body] if verb == "owner-resume" => object(body),
        [verb, body] if verb == "owner-cancel" => object(body),
        [verb, name, force] if verb == "update-packages" => {
            crate::workspace::validate_name(name).is_ok()
                && matches!(force.as_str(), "true" | "false")
        }
        [verb, workspace, action, owner] if verb == "t3-login" => {
            crate::t3_login::valid(workspace, action, owner)
        }
        [verb, action, owner] if verb == "model-login" => crate::model_login::valid(action, owner),
        [verb, body] if verb == "prepare-workspace-delete" => {
            serde_json::from_str::<crate::workspace_delete::Request>(body)
                .is_ok_and(|r| crate::workspace::validate_name(&r.workspace).is_ok())
        }
        [verb, name] if verb == "workspace-snapshots" => {
            crate::workspace::validate_name(name).is_ok()
        }
        [verb, name, snapshot] if verb == "prepare-restore" => {
            crate::workspace::validate_name(name).is_ok() && snapshot.len() <= 64
        }
        [verb, name]
            if verb == "workspace-network-show"
                || verb == "windows-network-show"
                || verb == "windows-initial-password"
                || verb == "workspace-skills-list" =>
        {
            crate::workspace::validate_name(name).is_ok()
        }
        [verb, body] if verb == "workspace-peers-sync" => {
            body.len() < 65536
                && serde_json::from_str::<Vec<crate::peer_ssh::Peer>>(body)
                    .is_ok_and(|p| crate::peer_ssh::valid_peers(&p))
        }
        [verb, body] if verb == "network-controls-sync" => {
            serde_json::from_str::<Vec<std::net::Ipv4Addr>>(body)
                .is_ok_and(|v| !v.is_empty() && v.len() <= 256)
        }
        [verb, body] if verb == "workspace-network-set" => {
            serde_json::from_str::<crate::workspace_network::Request>(body)
                .is_ok_and(|r| crate::workspace::validate_name(&r.workspace).is_ok())
        }
        [verb, body] if verb == "prepare-t3-connect" => {
            serde_json::from_str::<crate::t3_connect::Request>(body).is_ok()
        }
        [verb, body] if verb == "prepare-workspace" => {
            serde_json::from_str::<crate::start_work::Create>(body).is_ok_and(|r| r.valid())
        }
        [verb, body] if verb == "workspace-create" => {
            body.len() < 4096
                && serde_json::from_str::<crate::start_work::Request>(body)
                    .is_ok_and(|r| crate::workspace::validate_name(&r.name).is_ok())
        }
        [verb, body] if verb == "t3-connect-set" => {
            serde_json::from_str::<crate::t3_connect::Request>(body)
                .is_ok_and(|r| crate::workspace::validate_name(&r.workspace).is_ok())
        }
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
                            | "egress"
                            | "publish"
                            | "restore"
                            | "clear-pause"
                            | "change-set"
                            | "t3-connect"
                            | "workspace-create"
                            | "workspace-delete"
                            | "model-route"
                            | "github-connect"
                            | "repository-bind"
                            | "repository-unbind"
                    )
            })
        }
        // Existing fleet MCP uses this same relay. It has no approve/restore/thaw verb.
        [fleet, verb] if fleet == "fleet" => {
            matches!(
                verb.as_str(),
                "nodes" | "status" | "list_workspaces" | "panic"
            )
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
            matches!(verb.as_str(), "start_work" | "stop_work" | "checkpoint")
                && crate::workspace::validate_name(name).is_ok()
        }
        [fleet, verb, name, prompt] if fleet == "fleet" && verb == "start_work" => {
            crate::workspace::validate_name(name).is_ok() && veg_common::valid_work_prompt(prompt)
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
    dispatch(&args)
}
// Verbs only the local hub may send over the peer-checked socket. The fleet relay runs
// `veg-node control` on remote nodes and must never reach them.
const LOCAL_ONLY: &[&str] = &[
    "owner-start",
    "owner-candidate",
    "owner-prepare",
    "owner-recovery",
    "owner-complete",
    "owner-adoption-pin",
    "owner-archives",
    "owner-resume",
    "owner-cancel-prepare",
    "owner-cancel",
    "bootstrap",
    "adoption-fence",
    "adoption-mint",
    "adoption-sign",
    "recovery-copy",
    "github-connect",
    "prepare-github-connect",
    "prepare-repository-binding",
];
pub(crate) fn dispatch_relay(args: &[String]) -> Result<Value, String> {
    if args
        .first()
        .is_some_and(|verb| LOCAL_ONLY.contains(&verb.as_str()))
    {
        return Err("control verb is local only".into());
    }
    dispatch(args)
}
pub(crate) fn dispatch(args: &[String]) -> Result<Value, String> {
    if !cfg!(test) && crate::init::effective_uid()? != "0" {
        return Err("control requires root".into());
    }
    validate(args)?;
    match args[0].as_str() {
        "workspace-start" => crate::workspace::owner_lifecycle("start", &args[1]),
        "workspace-stop" => crate::workspace::owner_lifecycle("stop", &args[1]),
        "windows-start" => crate::windows_workspace::lifecycle(true, &args[1]),
        "windows-stop" => crate::windows_workspace::lifecycle(false, &args[1]),
        "windows-network-show" => crate::workspace_network::show_windows(&args[1]),
        "windows-initial-password" => crate::windows_setup::reveal(&args[1]),
        "bootstrap" => bootstrap_relay(&args[1]),
        "workspace-snapshots" => crate::snapshot::owner_list(&args[1]),
        "prepare-restore" => crate::snapshot::owner_prepare_restore(&args[1], &args[2]),
        "update-packages-all" => crate::updates::all_packages(args[1] == "true"),
        "owner-start"
        | "owner-candidate"
        | "owner-prepare"
        | "owner-finish"
        | "owner-status"
        | "owner-recovery"
        | "owner-complete"
        | "owner-archives"
        | "owner-resume"
        | "owner-cancel-prepare"
        | "owner-cancel"
        | "owner-adoption-pin" => {
            crate::approve::rotation(&args[0], args.get(1).map(String::as_str))
        }
        "update-check" => crate::updates::check(),
        "update-status" => crate::updates::status(),
        "update-apply" => crate::updates::apply(),
        "update-prepare" => crate::updates::prepare(
            &serde_json::from_str::<Vec<String>>(&args[1]).map_err(|e| e.to_string())?,
        ),
        "update-consume" => crate::updates::consume(&args[1]),
        "update-stage" => crate::updates::stage(),
        "update-undo" => crate::updates::undo(),
        "update-packages" => crate::updates::packages(&args[1], args[2] == "true"),
        "adoption-fence" => adoption_fence(),
        "adoption-mint" => {
            adoption_mint(serde_json::from_str(&args[1]).map_err(|e| e.to_string())?)
        }
        "adoption-sign" => {
            adoption_sign(&serde_json::from_str(&args[1]).map_err(|e| e.to_string())?)
        }
        "recovery-copy" => crate::recovery::copy(
            serde_json::from_str(&args[1]).map_err(|e| e.to_string())?,
            std::path::Path::new("/"),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_secs(),
        ),
        _ => crate::panic::dispatch(args),
    }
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

fn adoption_fence() -> Result<Value, String> {
    let output = std::process::Command::new("/usr/sbin/nft")
        .args(["list", "table", "inet", "veg_adoption"])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("adoption firewall unavailable".into());
    }
    Ok(json!({"available":true}))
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
        for verb in LOCAL_ONLY {
            let refused = dispatch_relay(&[(*verb).into(), "{}".into()]).unwrap_err();
            assert_eq!(refused, "control verb is local only");
        }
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
    fn mint_budget_is_rolling_and_refuses_corrupt_journal() {
        let line = json!({"time":4000}).to_string() + "\n";
        assert!(mint_budget(line.repeat(63).as_bytes(), 5000).is_ok());
        assert!(mint_budget(line.repeat(64).as_bytes(), 5000).is_err());
        assert!(mint_budget(line.repeat(64).as_bytes(), 7600).is_ok());
        assert!(mint_budget(b"{}\n".as_slice(), 5000).is_err());
        assert!(mint_budget(b"bad\n".as_slice(), 5000).is_err());
    }
    #[test]
    fn adoption_grammar_is_typed_and_domain_restricted() {
        let node_id = format!("node-{}", "a".repeat(58));
        validate(&[
            "adoption-mint".into(),
            json!({"node_id":node_id}).to_string(),
        ])
        .unwrap();
        for (verb, body) in [
            ("adoption-mint", json!({"node_id":node_id,"ca_key":[]})),
            ("adoption-mint", json!({"node_id":"../../root"})),
            ("adoption-sign", json!({"domain":"arbitrary","message":[]})),
            (
                "adoption-sign",
                json!({"domain":"VegetableOS/hub-provision/v1\0","message":[],"extra":true}),
            ),
        ] {
            assert!(validate(&[verb.into(), body.to_string()]).is_err());
        }
    }
    #[test]
    fn framed_adoption_messages_cross_control_grammar() {
        for (domain, fields) in [
            (
                "VegetableOS/hub-adoption/v1\0",
                vec![vec![0; 36], vec![0; 32], vec![0; 32]],
            ),
            (
                "VegetableOS/hub-provision/v1\0",
                vec![vec![0; 32], vec![0; 192_000]],
            ),
        ] {
            let refs: Vec<_> = fields.iter().map(Vec::as_slice).collect();
            let message = veg_common::authz::adoption::fields(domain.as_bytes(), &refs);
            validate(&[
                "adoption-sign".into(),
                json!({"domain":domain,"message":message}).to_string(),
            ])
            .unwrap();
        }
    }
    #[test]
    fn closed_grammar() {
        for args in [
            vec!["adoption-fence"],
            vec!["panic"],
            vec!["prepare-thaw"],
            vec!["paused-tasks"],
            vec!["fleet", "panic"],
            vec!["prepare-clear-pause", "task"],
            vec!["fleet", "start_work", "build"],
            vec!["fleet", "stop_work", "build"],
            vec!["fleet", "checkpoint", "build"],
            vec!["fleet", "ledger_query", "0", "50"],
        ] {
            validate(&args.into_iter().map(str::to_owned).collect::<Vec<_>>()).unwrap();
        }
        for kind in [
            "thaw",
            "egress",
            "publish",
            "restore",
            "clear-pause",
            "change-set",
            "workspace-create",
            "model-route",
        ] {
            let body = json!({"operation":{"kind":kind,"node":"node","target":"build","parameters":{},"id":vec![0u8;32],"expires":123},"assertion":{}}).to_string();
            validate(&["apply".into(), body]).unwrap();
        }
        for args in [
            vec!["/bin/sh"],
            vec!["activate", "extra"],
            vec!["adoption-fence", "inet", "arbitrary"],
            vec!["panic", "extra"],
            vec!["fleet", "restore"],
            vec!["prepare-template", "../x", "{}"],
            vec!["prepare-template", "build", "{}"],
            vec![
                "prepare-template",
                "build",
                r#"{"workspace":"ws-build","extra":1}"#,
            ],
            vec!["prepare-template", "build", "[]"],
            vec!["apply", "{}"],
            vec!["approve", "pin-owner", "{}"],
            vec!["approve", "recover-start", "{}"],
            vec!["approve", "recover-owner", "{}"],
            vec!["recover-start", "{}"],
            vec!["recover-wait"],
            vec!["recover-owner", "{}"],
            vec!["systemctl", "start", "evil.service"],
            vec!["prepare-clear-pause", "../x"],
        ] {
            assert!(validate(&args.into_iter().map(str::to_owned).collect::<Vec<_>>()).is_err());
        }
    }
    #[test]
    fn fleet_cannot_enable_connect_or_create_workspaces() {
        for args in [
            vec![
                "fleet",
                "prepare-t3-connect",
                r#"{"workspace":"demo","enabled":true}"#,
            ],
            vec!["fleet", "prepare-workspace", "{}"],
            vec!["fleet", "t3-connect", "demo"],
            vec![
                "fleet",
                "t3-login",
                "demo",
                "start",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            ],
            vec!["fleet", "apply", "{}"],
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

fn root_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    use std::os::unix::fs::MetadataExt;
    crate::init::safe_path(path)?;
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.uid() != 0 || meta.mode() & 0o777 != 0o600 {
        return Err("root credential refused".into());
    }
    std::fs::read(path).map_err(|e| e.to_string())
}
fn adoption_sign(request: &veg_common::adoption_control::Sign) -> Result<Value, String> {
    if !request.valid() {
        return Err("adoption signature refused".into());
    }
    let key = zeroize::Zeroizing::new(root_file(std::path::Path::new(
        "/var/lib/vegetableos/hub-identity.pkcs8",
    ))?);
    let key = std::str::from_utf8(&key).map_err(|e| e.to_string())?.trim();
    Ok(json!(veg_common::identity::sign(key, &request.message)?))
}
fn adoption_mint(request: veg_common::adoption_control::Mint) -> Result<Value, String> {
    use std::{fs, io::Seek, os::unix::fs::OpenOptionsExt};
    if !request.valid() {
        return Err("adoption node identity refused".into());
    }
    let path = std::path::Path::new("/var/lib/vegetableos/adoption-mints.jsonl");
    crate::init::safe_path(path)?;
    let mut journal = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .append(true)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed())
        .open(path)
        .map_err(|e| e.to_string())?;
    journal.lock().map_err(|e| e.to_string())?;
    root_file(path)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let torn = mint_budget(std::io::BufReader::new(&journal), now)?;
    if torn {
        // Replace the incomplete tail with a durable conservative charge.
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        let end = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        journal.set_len(end as u64).map_err(|e| e.to_string())?;
        writeln!(journal, "{}", json!({"time":now,"incomplete":true}))
            .map_err(|e| e.to_string())?;
        journal.sync_all().map_err(|e| e.to_string())?;
    }
    let mut tls: veg_common::tls::FleetTls = serde_json::from_slice(&root_file(
        std::path::Path::new("/var/lib/vegetableos/tls/local.json"),
    )?)
    .map_err(|e| e.to_string())?;
    tls.node_id = request.node_id;
    tls.renew_node_leaves()?;
    journal
        .seek(std::io::SeekFrom::End(0))
        .map_err(|e| e.to_string())?;
    writeln!(journal,"{}",json!({"time":now,"node_id":tls.node_id,"server":veg_common::identity::digest_hex(&tls.server),"client":veg_common::identity::digest_hex(&tls.client)})).map_err(|e| e.to_string())?;
    journal.sync_all().map_err(|e| e.to_string())?;
    fs::File::open(path.parent().ok_or("missing journal parent")?)
        .and_then(|d| d.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(mint_response(&tls))
}
fn mint_response(tls: &veg_common::tls::FleetTls) -> Value {
    json!({"node_id":tls.node_id,"ca":tls.ca,"server":tls.server,"server_key":tls.server_key,"client":tls.client,"client_key":tls.client_key})
}

fn generate_adoption_socket(output: &std::path::Path) -> Result<(), String> {
    let config = std::path::Path::new("/var/lib/vegetableos/adoption.json");
    if !config.exists() {
        return Ok(());
    }
    let config: Value = serde_json::from_slice(&root_file(config)?).map_err(|e| e.to_string())?;
    let address: std::net::SocketAddr = config["listen"]
        .as_str()
        .ok_or("missing adoption address")?
        .parse()
        .map_err(|_| "invalid adoption address")?;
    if address.port() != 443 || address.ip().is_loopback() || address.ip().is_unspecified() {
        return Err("adoption requires LAN address:443".into());
    }
    write_adoption_socket(output, address)
}
fn write_adoption_socket(
    output: &std::path::Path,
    address: std::net::SocketAddr,
) -> Result<(), String> {
    std::fs::create_dir_all(output).map_err(|e| e.to_string())?;
    std::fs::write(output.join("vegetableos-adoption.socket"),format!("[Unit]\nDescription=Root-bound adoption listener\nWants=vegetableos-adoption-fence.service\nAfter=vegetableos-adoption-fence.service\nDefaultDependencies=no\nRequires=sysinit.target\nAfter=sysinit.target\nBefore=shutdown.target\nConflicts=shutdown.target\nBefore=vegetableos-hub.service\n[Socket]\nFreeBind=yes\nListenStream={address}\nService=vegetableos-hub.service\n")).map_err(|e| e.to_string())?;
    let dropin = output.join("vegetableos-hub.service.d");
    std::fs::create_dir_all(&dropin).map_err(|e| e.to_string())?;
    std::fs::write(dropin.join("adoption.conf"),"[Unit]\nWants=vegetableos-adoption.socket\nAfter=vegetableos-adoption.socket\n[Service]\nStandardInput=socket\nStandardOutput=journal\nStandardError=journal\nSockets=vegetableos-adoption.socket\n").map_err(|e| e.to_string())
}

// A crash may leave only the final record incomplete. Charge it as one mint.
fn mint_budget(mut journal: impl std::io::BufRead, now: u64) -> Result<bool, String> {
    let mut count = 0;
    let mut torn = false;
    let mut line = String::new();
    loop {
        line.clear();
        if journal.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            break;
        }
        if !line.ends_with('\n') {
            count += 1;
            torn = true;
            break;
        }
        let event: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        if event["time"].as_u64().ok_or("invalid mint journal")? > now.saturating_sub(3600) {
            count += 1;
        }
    }
    if count >= 64 {
        return Err("adoption mint hourly limit".into());
    }
    Ok(torn)
}
#[test]
fn torn_mint_record_is_charged_once() {
    assert!(mint_budget(std::io::Cursor::new(b"{"), 5000).unwrap());
    let full = "{\"time\":5000}\n".repeat(63);
    assert!(mint_budget(std::io::Cursor::new(full.clone() + "{"), 5000).is_err());
    assert!(!mint_budget(std::io::Cursor::new(full), 5000).unwrap());
}
#[test]
fn generated_adoption_units_are_exact() {
    let output = tempfile::tempdir().unwrap();
    write_adoption_socket(output.path(), "192.0.2.1:443".parse().unwrap()).unwrap();
    assert_eq!(
        std::fs::read_to_string(output.path().join("vegetableos-adoption.socket")).unwrap(),
        "[Unit]\nDescription=Root-bound adoption listener\nWants=vegetableos-adoption-fence.service\nAfter=vegetableos-adoption-fence.service\nDefaultDependencies=no\nRequires=sysinit.target\nAfter=sysinit.target\nBefore=shutdown.target\nConflicts=shutdown.target\nBefore=vegetableos-hub.service\n[Socket]\nFreeBind=yes\nListenStream=192.0.2.1:443\nService=vegetableos-hub.service\n"
    );
    assert_eq!(
        std::fs::read_to_string(
            output
                .path()
                .join("vegetableos-hub.service.d/adoption.conf")
        )
        .unwrap(),
        "[Unit]\nWants=vegetableos-adoption.socket\nAfter=vegetableos-adoption.socket\n[Service]\nStandardInput=socket\nStandardOutput=journal\nStandardError=journal\nSockets=vegetableos-adoption.socket\n"
    );
    assert!(!output.path().join("sockets.target.wants").exists());
}

#[test]
fn root_mint_response_passes_activation() {
    let public = vec![7; 32];
    let fingerprint = veg_common::identity::digest_hex(&public);
    let mut tls = veg_common::tls::FleetTls::generate("hub").unwrap();
    tls.node_id = format!("node-{}", &fingerprint[..58]);
    tls.renew_node_leaves().unwrap();
    let mut credential = mint_response(&tls);
    assert!(credential.get("ca_key").is_none());
    credential["adoption_public_key"] = json!(public);
    let payload = json!({"node_credential":credential,"owner_ssh_keys":[],"hostname":null});
    veg_node::activation::validate(&serde_json::to_vec(&payload).unwrap()).unwrap();
}
#[test]
fn activation_is_not_in_hub_grammar() {
    assert!(validate(&["activate".into()]).is_err());
}

#[test]
fn start_work_control_is_closed() {
    let body = json!({"name":"demo","template":crate::workspace::TEMPLATE,"size_gib":64,"vcpu":4,"memory_gib":8,"t3_connect":true});
    assert!(validate(&["start-work-status".into()]).is_ok());
    assert!(validate(&["prepare-workspace".into(), body.to_string()]).is_ok());
    for extra in ["command", "image", "assertion", "approved", "upstream"] {
        let mut changed = body.clone();
        changed[extra] = json!("arbitrary");
        assert!(validate(&["prepare-workspace".into(), changed.to_string()]).is_err());
    }
    for args in [
        vec!["start-work-status", "secret"],
        vec!["workspace-create", "demo"],
        vec!["model-enable"],
        vec!["fleet", "prepare-workspace", "{}"],
        vec!["fleet", "approve", "demo"],
    ] {
        assert!(validate(&args.into_iter().map(str::to_owned).collect::<Vec<_>>()).is_err());
    }
}

#[test]
fn workspace_lifecycle_grammar_is_owner_only_and_closed() {
    for verb in ["workspace-start", "workspace-stop"] {
        assert!(validate(&[verb.into(), "demo".into()]).is_ok());
        for name in ["", "../demo", "Demo", "demo-", "a;b"] {
            assert!(validate(&[verb.into(), name.into()]).is_err());
        }
        assert!(validate(&[verb.into()]).is_err());
        assert!(validate(&[verb.into(), "demo".into(), "extra".into()]).is_err());
        assert!(validate(&["fleet".into(), verb.into(), "demo".into()]).is_err());
    }
}

#[test]
fn delete_is_only_available_as_an_owner_passkey_operation() {
    assert!(
        validate(&[
            "prepare-workspace-delete".into(),
            r#"{"workspace":"demo"}"#.into()
        ])
        .is_ok()
    );
    for args in [
        vec!["workspace-delete", "demo"],
        vec!["fleet", "workspace-delete", "demo"],
        vec!["fleet", "prepare-workspace-delete", "{}"],
    ] {
        assert!(validate(&args.into_iter().map(String::from).collect::<Vec<_>>()).is_err());
    }
    for body in [
        r#"{"workspace":"../demo"}"#,
        r#"{"workspace":"demo","force":true}"#,
    ] {
        assert!(validate(&["prepare-workspace-delete".into(), body.into()]).is_err());
    }
}

#[test]
fn network_is_not_a_fleet_verb() {
    for verb in ["workspace-network-set", "workspace-network-show"] {
        assert!(crate::fleet_mcp::run(&[verb.into(), "{}".into()]).is_err());
        assert!(validate(&["fleet".into(), verb.into(), "{}".into()]).is_err());
    }
    assert!(validate(&["workspace-network-set".into(),r#"{"workspace":"demo","control_addresses":["192.168.1.2"],"policy":{"other_workspaces":false,"local_network":false,"internet":false}}"#.into()]).is_ok());
    assert!(validate(&["workspace-network-set".into(),r#"{"workspace":"../demo","policy":{"other_workspaces":true,"local_network":true,"internet":true}}"#.into()]).is_err());
}
