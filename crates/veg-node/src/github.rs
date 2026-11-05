//! Root-only, local hub credential installation; session transport never grants approval.
use ring::rand::SecureRandom;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::Path,
};
// Separate from workspace operations: GitHub I/O must never block workspace control.
fn lock() -> Result<crate::workspace::OperationLock, String> {
    let path = Path::new(DIRECTORY).join("operation.lock");
    crate::init::safe_path(&path)?;
    crate::workspace::lock_file(&path)
}
const DIRECTORY: &str = "/etc/vegetableos/github";
fn private_file(path: &Path) -> Result<(), String> {
    #[cfg(test)]
    if TEST_DIRECTORY.with(|d| d.borrow().as_ref().is_some_and(|d| path.starts_with(d))) {
        let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        return if metadata.is_file() && metadata.permissions().mode() & 0o777 == 0o600 {
            Ok(())
        } else {
            Err("test file must be regular 0600".into())
        };
    }
    veg_publisher::private_file(path)
}
#[cfg(test)]
thread_local! {
    static TEST_DIRECTORY: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}
fn read(directory: &Path, name: &str) -> Result<Vec<u8>, String> {
    let path = directory.join(name);
    private_file(&path)?;
    fs::read(path).map_err(|_| "GitHub private state unavailable".into())
}
fn stage(directory: &Path, bytes: &[u8]) -> Result<tempfile::NamedTempFile, String> {
    let mut file =
        tempfile::NamedTempFile::new_in(directory).map_err(|_| "GitHub staging failed")?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|_| "GitHub staging failed")?;
    file.write_all(bytes).map_err(|_| "GitHub staging failed")?;
    file.as_file()
        .sync_all()
        .map_err(|_| "GitHub staging failed")?;
    Ok(file)
}
fn write(directory: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    let destination = directory.join(name);
    let parent = destination.parent().ok_or("invalid GitHub destination")?;
    if name == "pending/publisher-app.json" && !parent.exists() {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(parent)
            .map_err(|_| "GitHub pending directory unavailable")?;
    }
    let file = stage(parent, bytes)?;
    private_file(file.path())?;
    file.persist(directory.join(name))
        .map_err(|_| "GitHub staging failed")?;
    fs::File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|_| "GitHub state sync failed".into())
}
fn absent(directory: &Path) -> Result<(), String> {
    for name in ["publisher-app.json", "publisher-app.pem"] {
        match fs::symlink_metadata(directory.join(name)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err("GitHub App already exists; owner recovery required".into()),
        }
    }
    Ok(())
}
/// A crash between the two installer renames leaves only the key, identical to the pending
/// bundle's key. Treat exactly that state as resumable so a fresh approval completes it.
fn absent_or_resumable(directory: &Path, pending_pem: &str) -> Result<(), String> {
    let json = fs::symlink_metadata(directory.join("publisher-app.json"));
    let pem = fs::symlink_metadata(directory.join("publisher-app.pem"));
    match (json, pem) {
        (Err(a), Err(b))
            if a.kind() == std::io::ErrorKind::NotFound
                && b.kind() == std::io::ErrorKind::NotFound =>
        {
            Ok(())
        }
        (Err(a), Ok(_)) if a.kind() == std::io::ErrorKind::NotFound => {
            if read(directory, "publisher-app.pem")? == pending_pem.as_bytes() {
                Ok(())
            } else {
                Err("GitHub App already exists; owner recovery required".into())
            }
        }
        _ => Err("GitHub App already exists; owner recovery required".into()),
    }
}
/// Manual-runbook hubs keep their key here; never start a second App over them.
const LEGACY_KEY: &str = "/etc/vegetableos/publisher-app.pem";
fn consume_state(directory: &Path, owner: &str, state: &str, now: u64) -> Result<(), String> {
    let value: Value = serde_json::from_slice(&read(directory, "publisher-connect.json")?)
        .map_err(|_| "GitHub callback unavailable")?;
    consume_checked_state(directory, &value, owner, state, now)
}
fn consume_checked_state(
    directory: &Path,
    value: &Value,
    owner: &str,
    state: &str,
    now: u64,
) -> Result<(), String> {
    check_state(value, owner, state, now)?;
    fs::remove_file(directory.join("publisher-connect.json"))
        .map_err(|_| "GitHub callback unavailable")?;
    fs::File::open(directory)
        .and_then(|f| f.sync_all())
        .map_err(|_| "GitHub callback sync failed".into())
}
fn check_state(value: &Value, owner: &str, state: &str, now: u64) -> Result<(), String> {
    if value["owner"] != owner
        || value["state"] != state
        || value["expires"].as_u64().is_none_or(|exp| exp <= now)
    {
        return Err("GitHub callback expired or session changed".into());
    }
    Ok(())
}
fn connect_manifest(
    origin: &str,
    state: &str,
    organization: &str,
    node: &str,
    workspace: &str,
) -> Result<Value, String> {
    let mut form = veg_publisher::connect::manifest(origin, state, organization)?;
    if !workspace.is_empty() {
        crate::workspace::validate_name(workspace)?;
        if !veg_common::validation::valid_team(node) {
            return Err("invalid callback node".into());
        }
        form["manifest"]["redirect_url"] = json!(format!(
            "{origin}/workspaces/{node}/{workspace}/settings?github_callback=1"
        ));
    }
    // App installation links outlive workspaces; the existing root callback resumes on Workspaces.
    Ok(form)
}
pub(crate) fn request(body: &str) -> Result<Value, String> {
    let input: Value = serde_json::from_str(body).map_err(|_| "invalid GitHub request")?;
    let directory = Path::new(DIRECTORY);
    let _lock = lock()?;
    if input["action"] == "status" {
        return refresh(directory);
    }
    let owner = input["owner"]
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("owner session required")?;
    let origin = crate::approve::enrolled_store()?
        .export_owner()
        .map_err(|_| "owner unavailable")?
        .media_pin()
        .map_err(|_| "owner unavailable")?
        .origin;
    match input["action"].as_str() {
        Some("start") => {
            crate::panic::allow_operations()?;
            if Path::new(LEGACY_KEY).exists() {
                return Err("a manually provisioned GitHub App key exists; migrate it instead of creating a second App".into());
            }
            let mut bytes = [0; 32];
            ring::rand::SystemRandom::new()
                .fill(&mut bytes)
                .map_err(|_| "GitHub state unavailable")?;
            let state = veg_common::identity::hex(&bytes);
            let workspace = input["workspace"].as_str().unwrap_or_default();
            let node = if workspace.is_empty() {
                String::new()
            } else {
                crate::approve::node_identity(Path::new("/var/lib/vegetableos/tls/local.json"))?
            };
            let form = connect_manifest(
                &origin,
                &state,
                input["organization"].as_str().unwrap_or(""),
                &node,
                workspace,
            )?;
            // Validate the complete destination before replacing an outstanding flow.
            absent(directory)?;
            remove_pending(directory)?;
            write(
                directory,
                "publisher-connect.json",
                json!({"owner":owner,"state":state,"expires":veg_broker::now()+600})
                    .to_string()
                    .as_bytes(),
            )?;
            Ok(form)
        }
        Some("convert") => {
            crate::panic::allow_operations()?;
            absent(directory)?;
            convert_at(
                directory,
                owner,
                input["state"].as_str().unwrap_or(""),
                veg_broker::now(),
                || {
                    veg_publisher::connect::convert(
                        "https://api.github.com",
                        input["code"].as_str().unwrap_or(""),
                    )
                },
            )
        }
        _ => Err("invalid GitHub action".into()),
    }
}
fn convert_at(
    directory: &Path,
    owner: &str,
    state: &str,
    now: u64,
    convert: impl FnOnce() -> Result<Value, String>,
) -> Result<Value, String> {
    absent(directory)?;
    consume_state(directory, owner, state, now)?;
    let value = convert()?;
    let credentials = json!({"id":value["id"],"slug":value["slug"],"pem":value["pem"],"permissions":value["permissions"]});
    veg_publisher::connect::validate(&credentials)?;
    let pem = credentials["pem"].as_str().ok_or("missing App key")?;
    openssl::rsa::Rsa::private_key_from_pem(pem.as_bytes())
        .map_err(|_| "invalid App signing key")?;
    write(
        directory,
        "pending/publisher-app.json",
        json!({"credentials":credentials,"expires":veg_broker::now()+600})
            .to_string()
            .as_bytes(),
    )?;
    Ok(json!({"status":"needs approval"}))
}
pub(crate) fn parameters() -> Result<BTreeMap<String, String>, String> {
    let _lock = lock()?;
    parameters_at(Path::new(DIRECTORY))
}
fn parameters_at(d: &Path) -> Result<BTreeMap<String, String>, String> {
    pending_parameters(d, true)
}
fn pending_parameters(d: &Path, cleanup: bool) -> Result<BTreeMap<String, String>, String> {
    let bytes = read(d, "pending/publisher-app.json")?;
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_| "GitHub pending state unavailable")?;
    absent_or_resumable(d, value["credentials"]["pem"].as_str().unwrap_or(""))?;
    // An interrupted install keeps its bundle: the App already exists on GitHub, and dropping the
    // only matching key would orphan it. Finishing still needs a fresh passkey approval.
    let resumable = d.join("publisher-app.pem").exists();
    if !resumable
        && value["expires"]
            .as_u64()
            .is_none_or(|exp| exp <= veg_broker::now())
    {
        if cleanup {
            remove_pending(d)?;
        }
        return Err("GitHub credential approval expired".into());
    }
    veg_publisher::connect::validate(&value["credentials"])?;
    Ok(BTreeMap::from([
        (
            "credential_digest".into(),
            veg_common::identity::digest_hex(&bytes),
        ),
        ("app_id".into(), value["credentials"]["id"].to_string()),
        (
            "slug".into(),
            value["credentials"]["slug"]
                .as_str()
                .ok_or("invalid slug")?
                .into(),
        ),
    ]))
}
pub(crate) fn apply(
    op: &veg_common::authz::Operation,
    consume: impl FnOnce() -> Result<(), String>,
) -> Result<Value, String> {
    let _lock = lock()?;
    crate::panic::allow_operations()?;
    apply_at(Path::new(DIRECTORY), op, consume)
}
fn apply_at(
    d: &Path,
    op: &veg_common::authz::Operation,
    consume: impl FnOnce() -> Result<(), String>,
) -> Result<Value, String> {
    require(op, &parameters_at(d)?)?;
    let bytes = read(d, "pending/publisher-app.json")?;
    if veg_common::identity::digest_hex(&bytes) != op.parameters["credential_digest"] {
        return Err("GitHub credential drift".into());
    }
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_| "GitHub pending state unavailable")?;
    install(d, value["credentials"].clone(), consume)?;
    fs::remove_file(d.join("pending/publisher-app.json"))
        .map_err(|_| "GitHub pending cleanup failed")?;
    Ok(json!({"status":"app created","next":"Install the GitHub App"}))
}
fn require(
    op: &veg_common::authz::Operation,
    parameters: &BTreeMap<String, String>,
) -> Result<(), String> {
    if op.kind != "github-connect" || op.target != "node" || &op.parameters != parameters {
        return Err("GitHub credential drift".into());
    }
    Ok(())
}
fn remove_pending(d: &Path) -> Result<(), String> {
    match fs::remove_file(d.join("pending/publisher-app.json")) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("GitHub pending cleanup failed".into()),
    }
}
fn install(
    d: &Path,
    mut credentials: Value,
    consume: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let pem = credentials
        .as_object_mut()
        .ok_or("invalid App")?
        .remove("pem")
        .ok_or("missing key")?;
    // Only public metadata is installed alongside the single PEM copy.
    let metadata = json!({"id":credentials["id"],"slug":credentials["slug"],"permissions":credentials["permissions"]});
    let key = stage(d, pem.as_str().ok_or("missing key")?.as_bytes())?;
    let config = stage(d, metadata.to_string().as_bytes())?;
    private_file(key.path())?;
    private_file(config.path())?;
    consume()?;
    key.persist(d.join("publisher-app.pem"))
        .map_err(|_| "GitHub key install failed")?;
    if config.persist(d.join("publisher-app.json")).is_err() {
        // Keep the installed key: a lone key identical to the pending bundle is the resumable
        // state, so a fresh approval finishes the install and no refresh can orphan the App.
        return Err("GitHub metadata install failed; approve again to finish".into());
    }
    fs::File::open(d)
        .and_then(|f| f.sync_all())
        .map_err(|_| "GitHub state sync failed")?;
    Ok(())
}
fn installed(d: &Path) -> Result<Value, String> {
    let c: Value = serde_json::from_slice(&read(d, "publisher-app.json")?)
        .map_err(|_| "invalid App metadata")?;
    let pem = read(d, "publisher-app.pem")?;
    let mut check = c.clone();
    check["pem"] = json!(std::str::from_utf8(&pem).map_err(|_| "invalid App key")?);
    veg_publisher::connect::validate(&check)?;
    openssl::rsa::Rsa::private_key_from_pem(&pem).map_err(|_| "invalid App signing key")?;
    Ok(c)
}
pub(crate) fn inventory() -> Result<(u64, Value), String> {
    let _lock = lock()?;
    let d = Path::new(DIRECTORY);
    let c = installed(d)?;
    let id = c["id"].as_u64().ok_or("invalid App")?;
    Ok((
        id,
        veg_publisher::connect::discover(
            "https://api.github.com",
            id,
            &d.join("publisher-app.pem"),
        )?,
    ))
}
fn refresh(d: &Path) -> Result<Value, String> {
    let _ = parameters_at(d);
    if let Ok(c) = installed(d) {
        let mut cache = read(d, "publisher-status.json")
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .unwrap_or(json!({}));
        cache["attempted_at"] = json!(veg_broker::now());
        match veg_publisher::connect::discover(
            "https://api.github.com",
            c["id"].as_u64().ok_or("invalid App")?,
            &d.join("publisher-app.pem"),
        ) {
            Ok(rows) => {
                cache = json!({"refreshed_at":veg_broker::now(),"attempted_at":veg_broker::now(),"installations":rows});
            }
            Err(e) => {
                // Discovery errors do not prove broken credentials. Preserve the last good inventory.
                cache["refresh_error"] = json!(e);
            }
        }
        write(d, "publisher-status.json", cache.to_string().as_bytes())?;
    }
    Ok(status())
}
pub(crate) fn status() -> Value {
    status_at(Path::new(DIRECTORY))
}
fn status_at(d: &Path) -> Value {
    // Local-only polling: no discovery, token minting, or operation lock.
    if !d.join("publisher-app.json").exists()
        && d.join("publisher-app.pem").exists()
        && pending_parameters(d, false).is_ok()
    {
        // An install interrupted between its two renames; a fresh approval finishes it.
        return json!({"state":"in progress","connection":"needs approval","reason":"Setup was interrupted. Approve the App credential again with your passkey to finish it."});
    }
    if d.join("publisher-app.json").exists() || d.join("publisher-app.pem").exists() {
        match installed(d) {
            Ok(c) => {
                let cache = read(d, "publisher-status.json")
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                    .unwrap_or(json!({}));
                cached_status(&c, &cache)
            }
            Err(_) => {
                json!({"state":"unavailable","connection":"broken","reason":"GitHub App files or signing key are invalid. Owner recovery is needed on the hub."})
            }
        }
    } else if Path::new(LEGACY_KEY).exists() {
        json!({"state":"in progress","connection":"legacy","reason":"A manually provisioned publisher key exists. Migrate it on the hub to /etc/vegetableos/github/publisher-app.pem and its App metadata before using Canopy; do not create a second App."})
    } else if pending_parameters(d, false).is_ok() {
        json!({"state":"in progress","connection":"needs approval","reason":"Approve the App credential with your passkey."})
    } else {
        json!({"state":"not started","connection":"not connected","reason":"Create a GitHub App. Its signing key stays on the hub."})
    }
}
fn cached_status(c: &Value, cache: &Value) -> Value {
    let mut status = connected_status(c, &cache.get("installations").cloned().unwrap_or(json!([])))
        .unwrap_or(json!({"state":"unavailable","connection":"broken","reason":"Invalid cached metadata; refresh GitHub status."}));
    status["refreshed_at"] = cache["refreshed_at"].clone();
    status["cache_age_seconds"] = cache["refreshed_at"]
        .as_u64()
        .map_or(Value::Null, |t| json!(veg_broker::now().saturating_sub(t)));
    if !cache["refresh_error"].is_null() {
        status["refresh_error"] = cache["refresh_error"].clone();
        status["reason"] = json!(
            "Last GitHub refresh failed. Cached inventory is retained; retry refresh. This does not prove broken credentials."
        );
    } else if cache["refreshed_at"].is_null() {
        status["reason"] =
            json!("GitHub inventory has not been refreshed. Install the App, then refresh.");
    }
    status
}
fn connected_status(c: &Value, rows: &Value) -> Result<Value, String> {
    let installed = !rows.as_array().ok_or("invalid installations")?.is_empty();
    Ok(
        json!({"state":"in progress","connection":if installed {"installed"}else{"app created"},"reason":if installed {"Connect a repository from a workspace on this hub. Binding is separate from guarded publication."}else{"Install the App on selected repositories, then refresh."},"install_url":format!("https://github.com/apps/{}/installations/new",c["slug"].as_str().ok_or("invalid slug")?),"installations":rows}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callback_is_session_bound_and_expires() {
        let v = json!({"owner":"a","state":"random","expires":100});
        assert!(check_state(&v, "a", "random", 99).is_ok());
        for (o, s, t) in [
            ("b", "random", 99),
            ("a", "wrong", 99),
            ("a", "random", 100),
        ] {
            assert!(check_state(&v, o, s, t).is_err());
        }
    }
    #[test]
    fn approval_binds_exact_digest_and_metadata() {
        let p = BTreeMap::from([("credential_digest".into(), "abc".into())]);
        let mut op = veg_common::authz::Operation {
            kind: "github-connect".into(),
            node: "hub".into(),
            target: "node".into(),
            parameters: p.clone(),
            id: [0; 32],
            expires: 100,
        };
        require(&op, &p).unwrap();
        op.parameters
            .insert("credential_digest".into(), "changed".into());
        assert!(require(&op, &p).is_err());
    }
}

#[cfg(test)]
mod storage_tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    #[test]
    fn staged_secret_is_private_and_unsafe_ownership_or_ancestors_refuse_installation() {
        let d = tempfile::tempdir().unwrap();
        let file = stage(d.path(), b"synthetic secret").unwrap();
        let m = file.as_file().metadata().unwrap();
        assert_eq!(m.mode() & 0o777, 0o600);
        assert_eq!(m.uid(), rustix::process::geteuid().as_raw());
        assert_eq!(m.gid(), rustix::process::getegid().as_raw());
        assert_eq!(fs::read(file.path()).unwrap(), b"synthetic secret");
        // /tmp is writable, so even a root-owned staged key cannot be installed here.
        assert!(private_file(file.path()).is_err());
        assert!(write(d.path(), "publisher-app.pem", b"synthetic secret").is_err());
        assert!(!d.path().join("publisher-app.pem").exists());
        drop(file);
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
    }
}

#[cfg(test)]
mod replay_tests {
    use super::*;
    #[test]
    fn callback_consumption_is_single_use_and_bad_sessions_do_not_consume() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("publisher-connect.json");
        let value = json!({"owner":"owner","state":"random","expires":100});
        fs::write(&path, value.to_string()).unwrap();
        assert!(consume_checked_state(d.path(), &value, "other", "random", 99).is_err());
        assert!(path.exists());
        consume_checked_state(d.path(), &value, "owner", "random", 99).unwrap();
        assert!(!path.exists());
        assert!(consume_checked_state(d.path(), &value, "owner", "random", 99).is_err());
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;
    #[test]
    fn app_creation_and_installation_never_claim_workspace_readiness() {
        let c = json!({"slug":"app"});
        let created = connected_status(&c, &json!([])).unwrap();
        assert_eq!(created["connection"], "app created");
        assert_eq!(created["state"], "in progress");
        let installed = connected_status(&c, &json!([{"id":9,"repositories":[]}])).unwrap();
        assert_eq!(installed["connection"], "installed");
        assert_eq!(installed["state"], "in progress");
        assert!(
            installed["reason"]
                .as_str()
                .unwrap()
                .contains("guarded publication")
        );
        assert!(connected_status(&c, &Value::Null).is_err());
    }
}

#[cfg(test)]
mod regression_tests {
    use super::*;
    use std::cell::Cell;
    fn with_directory(test: impl FnOnce(&Path)) {
        let d = tempfile::tempdir().unwrap();
        TEST_DIRECTORY.with(|v| *v.borrow_mut() = Some(d.path().to_path_buf()));
        test(d.path());
        TEST_DIRECTORY.with(|v| *v.borrow_mut() = None);
    }
    fn credentials() -> Value {
        let key = openssl::rsa::Rsa::generate(2048)
            .unwrap()
            .private_key_to_pem()
            .unwrap();
        json!({"id":42,"slug":"app","pem":String::from_utf8(key).unwrap(),"permissions":{"contents":"write","metadata":"read"}})
    }
    fn pending(d: &Path, expires: u64) {
        write(
            d,
            "pending/publisher-app.json",
            json!({"credentials":credentials(),"expires":expires})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
    }
    fn operation(d: &Path) -> veg_common::authz::Operation {
        veg_common::authz::Operation {
            kind: "github-connect".into(),
            node: "hub".into(),
            target: "node".into(),
            parameters: parameters_at(d).unwrap(),
            id: [0; 32],
            expires: veg_broker::now() + 300,
        }
    }
    #[test]
    fn lone_key_from_an_interrupted_install_is_resumable_only_if_identical() {
        with_directory(|d| {
            assert!(absent_or_resumable(d, "PEM").is_ok());
            write(d, "publisher-app.pem", b"PEM").unwrap();
            assert!(absent_or_resumable(d, "PEM").is_ok());
            assert!(absent_or_resumable(d, "OTHER").is_err());
            write(d, "publisher-app.json", b"{}").unwrap();
            assert!(absent_or_resumable(d, "PEM").is_err());
        });
    }
    #[test]
    fn convert_consumes_before_network_and_refuses_existing_credentials() {
        with_directory(|d| {
            write(
                d,
                "publisher-connect.json",
                json!({"owner":"owner","state":"state","expires":100})
                    .to_string()
                    .as_bytes(),
            )
            .unwrap();
            let result = convert_at(d, "owner", "state", 99, || {
                assert!(!d.join("publisher-connect.json").exists());
                Err("mock transport failure".into())
            });
            assert!(result.is_err());
            assert!(
                convert_at(d, "owner", "state", 99, || panic!("replay reached network")).is_err()
            );
            write(d, "publisher-app.pem", b"existing").unwrap();
            // Fresh, valid state: only the existing-credential check can refuse.
            write(
                d,
                "publisher-connect.json",
                json!({"state":"state2","owner":"owner","expires":999})
                    .to_string()
                    .as_bytes(),
            )
            .unwrap();
            assert!(
                convert_at(d, "owner", "state2", 99, || panic!(
                    "existing key reached network"
                ))
                .is_err()
            );
            assert!(
                d.join("publisher-connect.json").exists(),
                "refusal must not consume fresh state"
            );
        });
    }
    #[test]
    fn staged_bundle_keeps_only_required_credentials() {
        with_directory(|d| {
            write(
                d,
                "publisher-connect.json",
                json!({"owner":"owner","state":"state","expires":100})
                    .to_string()
                    .as_bytes(),
            )
            .unwrap();
            let mut c = credentials();
            c["client_id"] = json!("unused");
            c["client_secret"] = json!("unused-secret");
            c["webhook_secret"] = Value::Null;
            convert_at(d, "owner", "state", 99, || Ok(c)).unwrap();
            let bundle: Value =
                serde_json::from_slice(&read(d, "pending/publisher-app.json").unwrap()).unwrap();
            for field in ["client_id", "client_secret", "webhook_secret"] {
                assert!(bundle["credentials"].get(field).is_none());
            }
            assert_eq!(
                fs::metadata(d.join("pending"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
            remove_pending(d).unwrap();
            assert!(!d.join("pending/publisher-app.json").exists());
        });
    }
    #[test]
    fn interrupted_install_shows_needs_approval_and_resumes_through_apply() {
        with_directory(|d| {
            pending(d, veg_broker::now() + 600);
            let bundle: Value =
                serde_json::from_slice(&read(d, "pending/publisher-app.json").unwrap()).unwrap();
            let pem = bundle["credentials"]["pem"].as_str().unwrap().to_owned();
            // Crash after the key rename, before the metadata rename.
            write(d, "publisher-app.pem", pem.as_bytes()).unwrap();
            assert_eq!(status_at(d)["connection"], "needs approval");
            // Even past the approval window the bundle is kept, so a refresh cannot orphan it.
            pending(d, veg_broker::now() - 1);
            let bundle: Value =
                serde_json::from_slice(&read(d, "pending/publisher-app.json").unwrap()).unwrap();
            write(
                d,
                "publisher-app.pem",
                bundle["credentials"]["pem"].as_str().unwrap().as_bytes(),
            )
            .unwrap();
            assert!(parameters_at(d).is_ok());
            assert!(d.join("pending/publisher-app.json").exists());
            let op = operation(d);
            apply_at(d, &op, || Ok(())).unwrap();
            assert!(installed(d).is_ok());
            assert!(!d.join("pending/publisher-app.json").exists());
            // A different lone key is never resumable.
            with_directory(|d| {
                pending(d, veg_broker::now() + 600);
                write(d, "publisher-app.pem", b"different").unwrap();
                assert!(parameters_at(d).is_err());
                assert_eq!(status_at(d)["connection"], "broken");
            });
        });
    }
    #[test]
    fn real_pending_apply_binds_digest_expires_and_consumes_once() {
        with_directory(|d| {
            pending(d, veg_broker::now() + 600);
            let op = operation(d);
            let calls = Cell::new(0);
            let consume = || {
                calls.set(calls.get() + 1);
                Ok(())
            };
            pending(d, veg_broker::now() + 600);
            assert!(apply_at(d, &op, consume).is_err());
            assert_eq!(calls.get(), 0);
            let op = operation(d);
            apply_at(d, &op, consume).unwrap();
            assert_eq!(calls.get(), 1);
            assert!(!d.join("pending/publisher-app.json").exists());
            assert!(apply_at(d, &op, consume).is_err());
            assert_eq!(calls.get(), 1);
            for name in ["publisher-app.pem", "publisher-app.json"] {
                assert_eq!(
                    fs::metadata(d.join(name)).unwrap().permissions().mode() & 0o777,
                    0o600
                );
            }
            let metadata: Value =
                serde_json::from_slice(&read(d, "publisher-app.json").unwrap()).unwrap();
            for field in ["pem", "client_id", "client_secret", "webhook_secret"] {
                assert!(metadata.get(field).is_none());
            }
            fs::remove_file(d.join("publisher-app.pem")).unwrap();
            fs::remove_file(d.join("publisher-app.json")).unwrap();
            pending(d, veg_broker::now());
            assert!(parameters_at(d).is_err());
            assert!(!d.join("pending/publisher-app.json").exists());
        });
    }
    #[test]
    fn install_rolls_back_second_rename_failure_and_retries() {
        with_directory(|d| {
            let c = credentials();
            fs::create_dir(d.join("publisher-app.json")).unwrap();
            assert!(install(d, c.clone(), || Ok(())).is_err());
            // The key stays, identical to the bundle, so the install is resumable.
            assert_eq!(
                read(d, "publisher-app.pem").unwrap(),
                c["pem"].as_str().unwrap().as_bytes()
            );
            fs::remove_dir(d.join("publisher-app.json")).unwrap();
            install(d, c, || Ok(())).unwrap();
            assert!(installed(d).is_ok());
        });
    }
    #[test]
    fn local_status_branches_and_transient_cache_do_not_discover() {
        with_directory(|d| {
            assert_eq!(status_at(d)["connection"], "not connected");
            pending(d, veg_broker::now() + 600);
            assert_eq!(status_at(d)["connection"], "needs approval");
            remove_pending(d).unwrap();
            assert!(!d.join("pending/publisher-app.json").exists());
            write(d, "publisher-app.pem", b"broken").unwrap();
            assert_eq!(status_at(d)["connection"], "broken");
            fs::remove_file(d.join("publisher-app.pem")).unwrap();
            install(d, credentials(), || Ok(())).unwrap();
            // A valid signing key with no listener/API available must still poll locally.
            write(d,"publisher-status.json",json!({"refreshed_at":veg_broker::now()-60,"installations":[{"id":9,"repositories":[]}],"refresh_error":"GitHub repository refresh failed; retry later"}).to_string().as_bytes()).unwrap();
            let status = status_at(d);
            assert_eq!(status["connection"], "installed");
            assert!(status["cache_age_seconds"].as_u64().unwrap() >= 60);
            assert!(
                status["reason"]
                    .as_str()
                    .unwrap()
                    .contains("does not prove")
            );
        });
    }

    #[test]
    fn callback_manifest_accepts_absent_workspace_and_pins_workspace_conversion() {
        let state = "a".repeat(64);
        let legacy = connect_manifest("https://fleet.example.com", &state, "", "", "").unwrap();
        assert_eq!(
            legacy["manifest"]["redirect_url"],
            "https://fleet.example.com/?github_callback=1"
        );
        let current =
            connect_manifest("https://fleet.example.com", &state, "", "node-one", "demo").unwrap();
        assert_eq!(
            current["manifest"]["redirect_url"],
            "https://fleet.example.com/workspaces/node-one/demo/settings?github_callback=1"
        );
        assert_eq!(
            current["manifest"]["setup_url"],
            "https://fleet.example.com/?github_installed=1"
        );
        assert!(
            connect_manifest(
                "https://fleet.example.com",
                &state,
                "",
                "node-one",
                "../outside"
            )
            .is_err()
        );
    }
}
