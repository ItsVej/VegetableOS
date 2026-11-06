//! Owner-session-only configuration. No fleet/tenant MCP handler calls this module.
use axum::{Json, extract::State};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, io::Read, os::unix::fs::PermissionsExt, path::Path};
use veg_common::instructions::{Config, Skill, pin, relative};
type Shared = std::sync::Arc<tokio::sync::Mutex<crate::nodeapi::Inbox>>;
type Error = (axum::http::StatusCode, String);
#[allow(clippy::needless_pass_by_value)] // map_err consumes errors.
fn error(e: impl ToString) -> Error {
    (axum::http::StatusCode::BAD_REQUEST, e.to_string())
}
const STORE: &str = "/var/lib/vegetableos-hub/instructions.json";
pub fn load() -> Result<Config, String> {
    match std::fs::read(STORE) {
        Ok(bytes) => {
            let config: Config = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            config.validate()?;
            Ok(config)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn save(config: &Config) -> Result<(), String> {
    config.validate()?;
    let parent = Path::new(STORE).parent().ok_or("store parent")?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    file.as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    std::io::Write::write_all(
        &mut file,
        &serde_json::to_vec(config).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist(STORE).map_err(|e| e.to_string())?;
    // Same-length saves within one timestamp tick must not serve a stale revision.
    if let Ok(mut cache) = CACHE.lock() {
        *cache = None;
    }
    std::fs::File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(())
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    agents: String,
    skills: Vec<Source>,
    #[serde(default)]
    revision: Option<String>,
    #[serde(default)]
    workspace_agents: Option<BTreeMap<String, String>>,
    #[serde(default)]
    workspace_mcp: Option<veg_common::workspace_mcp::Workspaces>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    name: String,
    repo: String,
    subpath: String,
    commit: String,
    enabled: bool,
    #[serde(default)]
    workspaces: Option<Vec<String>>,
    #[serde(default)]
    excluded_workspaces: Vec<String>,
}
fn repository(raw: &str) -> Result<String, String> {
    if raw.split('/').any(|p| p == ".." || p == ".") {
        return Err("path traversal forbidden".into());
    }
    let u = url::Url::parse(raw).map_err(|e| e.to_string())?;
    if u.scheme() != "https"
        || !matches!(u.host_str(), Some("github.com" | "codeload.github.com"))
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
    {
        return Err("only HTTPS GitHub repository URLs are supported".into());
    }
    let path = u
        .path()
        .trim_start_matches('/')
        .trim_end_matches('/')
        .trim_end_matches(".git");
    if !relative(path)
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        || path.split('/').count() != 2
    {
        return Err("expected owner/repository".into());
    }
    Ok(path.into())
}
fn get(path: &str) -> Result<Value, String> {
    get_from("https://api.github.com/repos/", path)
}
fn get_from(base: &str, path: &str) -> Result<Value, String> {
    // No redirects at all: in particular no redirect can escape the host allowlist.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .build()
        .into();
    let mut response = agent
        .get(format!("{base}{path}"))
        .header("User-Agent", "VegetableOS-skills")
        .call()
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(1_048_577)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 1_048_576 {
        return Err("repository metadata limit exceeded".into());
    }
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}
fn object_hash(kind: &str, bytes: &[u8]) -> String {
    let mut object = format!("{kind} {}\0", bytes.len()).into_bytes();
    object.extend_from_slice(bytes);
    ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, &object)
        .as_ref()
        .iter()
        .flat_map(|b| {
            [
                char::from(b"0123456789abcdef"[(b >> 4) as usize]),
                char::from(b"0123456789abcdef"[(b & 15) as usize]),
            ]
        })
        .collect()
}
fn checked_tree(
    repo: &str,
    sha: &str,
    get: &mut impl FnMut(&str) -> Result<Value, String>,
) -> Result<Vec<Value>, String> {
    if !pin(sha) {
        return Err("invalid tree hash".into());
    }
    let tree = get(&format!("{repo}/git/trees/{sha}"))?;
    if tree["truncated"] != false || tree["sha"] != sha {
        return Err("incomplete tree".into());
    }
    let entries = tree["tree"]
        .as_array()
        .ok_or("missing tree entries")?
        .clone();
    let mut object = Vec::new();
    let mut sorted = entries.clone();
    sorted.sort_by_cached_key(|e| {
        format!(
            "{}{}",
            e["path"].as_str().unwrap_or_default(),
            if e["type"] == "tree" { "/" } else { "" }
        )
    });
    for entry in sorted {
        let path = entry["path"].as_str().ok_or("missing tree path")?;
        if path.contains('/') || path.contains('\0') {
            return Err("invalid tree entry".into());
        }
        let mode = entry["mode"]
            .as_str()
            .ok_or("missing mode")?
            .trim_start_matches('0');
        object.extend_from_slice(format!("{mode} {path}\0").as_bytes());
        let hash = entry["sha"]
            .as_str()
            .filter(|s| pin(s))
            .ok_or("invalid object hash")?;
        for i in (0..40).step_by(2) {
            object.push(u8::from_str_radix(&hash[i..i + 2], 16).map_err(|e| e.to_string())?);
        }
    }
    if object_hash("tree", &object) != sha {
        return Err("tree mismatch".into());
    }
    Ok(entries)
}
fn collect_tree(
    repo: &str,
    tree: Vec<Value>,
    prefix: &str,
    get: &mut impl FnMut(&str) -> Result<Value, String>,
    out: &mut Vec<Value>,
    budget: &mut usize,
) -> Result<(), String> {
    *budget = budget.checked_sub(1).ok_or("skill directory limit")?;
    for mut entry in tree {
        let path = format!("{prefix}{}", entry["path"].as_str().ok_or("missing path")?);
        if !relative(&path) {
            return Err("unsafe path".into());
        }
        if entry["type"] == "tree" {
            let children =
                checked_tree(repo, entry["sha"].as_str().ok_or("missing tree hash")?, get)?;
            collect_tree(repo, children, &format!("{path}/"), get, out, budget)?;
        } else {
            if out.len() >= 128 {
                return Err("skill file count limit".into());
            }
            entry["path"] = json!(path);
            out.push(entry);
        }
    }
    Ok(())
}
fn fetch(
    source: Source,
    mut get: impl FnMut(&str) -> Result<Value, String>,
) -> Result<Skill, String> {
    let repo = repository(&source.repo)?;
    if !pin(&source.commit) || (!source.subpath.is_empty() && !relative(&source.subpath)) {
        return Err("exact commit and safe subpath required".into());
    }
    let commit = get(&format!("{repo}/git/commits/{}", source.commit))?;
    if commit["sha"] != source.commit {
        return Err("commit mismatch".into());
    }
    let tree_sha = commit["tree"]["sha"]
        .as_str()
        .filter(|s| pin(s))
        .ok_or("missing tree")?;
    let mut tree = checked_tree(&repo, tree_sha, &mut get)?;
    for component in source.subpath.split('/').filter(|p| !p.is_empty()) {
        if component.starts_with('.') {
            return Err("hidden source directory forbidden".into());
        }
        let entry = tree
            .iter()
            .find(|e| e["path"] == component && e["type"] == "tree")
            .ok_or("skill directory missing")?;
        tree = checked_tree(
            &repo,
            entry["sha"].as_str().ok_or("missing tree")?,
            &mut get,
        )?;
    }
    let mut entries = Vec::new();
    collect_tree(&repo, tree, "", &mut get, &mut entries, &mut 128)?;
    let mut files = BTreeMap::new();
    let mut bytes = 0;
    for entry in &entries {
        let path = entry["path"].as_str().ok_or("missing path")?;
        let selected = path;
        if !relative(selected) {
            return Err("unsafe path".into());
        }
        if entry["type"] == "tree" {
            continue;
        }
        if !matches!(entry["mode"].as_str(), Some("100644" | "100755")) || entry["type"] != "blob" {
            return Err("symlinks and submodules forbidden".into());
        }
        if entry["size"].as_u64().is_none_or(|n| n > 32768) || files.len() >= 128 {
            return Err("skill size limit".into());
        }
        let sha = entry["sha"]
            .as_str()
            .filter(|s| pin(s))
            .ok_or("invalid blob hash")?;
        let blob = get(&format!("{repo}/git/blobs/{sha}"))?;
        if blob["encoding"] != "base64" || blob["sha"] != sha {
            return Err("invalid blob".into());
        }
        let content = STANDARD
            .decode(
                blob["content"]
                    .as_str()
                    .ok_or("missing blob")?
                    .replace('\n', ""),
            )
            .map_err(|e| e.to_string())?;
        let actual = object_hash("blob", &content);
        if actual != sha || content.len() > 32768 {
            return Err("blob mismatch".into());
        }
        bytes += content.len();
        if bytes > 131_072 {
            return Err("skill bytes limit".into());
        }
        files.insert(
            selected.into(),
            String::from_utf8(content).map_err(|e| e.to_string())?,
        );
    }
    let skill = Skill {
        name: source.name,
        repo: source.repo,
        subpath: source.subpath,
        commit: source.commit,
        enabled: source.enabled,
        workspaces: source.workspaces,
        excluded_workspaces: source.excluded_workspaces,
        files,
    };
    Config {
        agents: String::new(),
        skills: vec![skill.clone()],
        ..Config::default()
    }
    .validate()?;
    Ok(skill)
}
pub async fn read(State(s): State<Shared>) -> Result<Json<Value>, Error> {
    // An unreadable store still opens an empty editor so the owner can save a
    // corrected replacement; the closed reason never echoes file contents.
    let (config, store_error) = match load() {
        Ok(config) => (config, None),
        Err(_) => (
            Config::default(),
            Some("Saved skills and instructions are invalid. Saving replaces them."),
        ),
    };
    let mut machines = s.lock().await.instruction_status.clone();
    let nodes = crate::api::fleet_nodes(&s).await?.0;
    for row in nodes.as_array().into_iter().flatten() {
        if let Some(id) = row["node"].as_str() {
            machines.entry(id.into()).or_insert_with(
                || json!({"status":"pending; machine has not acknowledged this revision"}),
            );
        }
    }
    Ok(Json(
        json!({"agents":config.agents,"skills":config.skills,"workspace_agents":config.workspace_agents,"workspace_mcp":config.workspace_mcp,"mcp_catalog":serde_json::from_str::<Value>(include_str!("../../../catalog/mcp/catalog.json")).unwrap_or(Value::Null),"revision":config.revision(),"machines":machines,"store_error":store_error}),
    ))
}
pub async fn edit(State(s): State<Shared>, Json(edit): Json<Edit>) -> Result<Json<Value>, Error> {
    let guard = EDIT.lock().await;
    if let Some(expected) = &edit.revision
        && load().unwrap_or_default().revision() != *expected
    {
        return Err((
            axum::http::StatusCode::CONFLICT,
            "Instructions changed; reload before saving.".into(),
        ));
    }
    // Fetch immutable objects before serializing the final replacement.
    let config =
        tokio::task::spawn_blocking(move || replacement(edit, load().unwrap_or_default(), get))
            .await
            .map_err(error)?
            .map_err(error)?;
    audit_mcp(&config).map_err(error)?;
    save(&config).map_err(error)?;
    drop(guard);
    // The local node and remote agents use the same revision/retry bookkeeping.
    sync_local(&s).await;
    read(State(s)).await
}
fn replacement(
    edit: Edit,
    old: Config,
    mut get: impl FnMut(&str) -> Result<Value, String>,
) -> Result<Config, String> {
    if edit.agents.len() > 65536 || edit.skills.len() > 16 {
        return Err("configuration limit".into());
    }
    // The stored configuration is only a fetch cache here, so an invalid
    // store never blocks the owner from saving a corrected replacement.
    let mut skills = Vec::new();
    for mut source in edit.skills {
        if source.commit.is_empty() {
            let repo = repository(&source.repo)?;
            let commit = get(&format!("{repo}/commits/HEAD"))?;
            source.commit = commit["sha"]
                .as_str()
                .filter(|sha| pin(sha))
                .ok_or("could not resolve current skill commit")?
                .into();
        }
        if let Some(existing) = old.skills.iter().find(|s| {
            s.repo == source.repo && s.subpath == source.subpath && s.commit == source.commit
        }) {
            let mut skill = existing.clone();
            skill.name = source.name;
            skill.enabled = source.enabled;
            skill.workspaces = source.workspaces;
            skill.excluded_workspaces = source.excluded_workspaces;
            skills.push(skill);
        } else {
            skills.push(fetch(source, &mut get)?);
        }
    }
    let config = Config {
        agents: edit.agents,
        skills,
        workspace_agents: edit.workspace_agents.unwrap_or(old.workspace_agents),
        workspace_mcp: edit.workspace_mcp.unwrap_or(old.workspace_mcp),
    };
    config.validate()?;
    Ok(config)
}
fn audit_mcp(config: &Config) -> Result<(), String> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let old = load().unwrap_or_default();
    if serde_json::to_value(&old.workspace_mcp).map_err(|e| e.to_string())?
        == serde_json::to_value(&config.workspace_mcp).map_err(|e| e.to_string())?
    {
        return Ok(());
    }
    // Write-ahead audit: a failed save may leave an attempted revision, never an unaudited change.
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed())
        .open("/var/lib/vegetableos-hub/workspace-mcp-audit.jsonl")
        .map_err(|_| "cannot open MCP audit")?;
    writeln!(file,"{}",json!({"event":"owner_workspace_mcp_save_attempt","time":crate::rollup::now(),"before":old.revision(),"after":config.revision(),"workspaces":config.workspace_mcp.keys().collect::<Vec<_>>()})).map_err(|_|"cannot write MCP audit")?;
    file.sync_all().map_err(|_| "cannot sync MCP audit".into())
}
static EDIT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
type Cache = Option<(std::time::SystemTime, u64, Config)>;
static CACHE: std::sync::Mutex<Cache> = std::sync::Mutex::new(None);
fn cached_config() -> Option<Config> {
    let metadata = std::fs::metadata(STORE).ok()?;
    let modified = metadata.modified().ok()?;
    let mut cache = CACHE.lock().ok()?;
    if cache
        .as_ref()
        .is_none_or(|(m, len, _)| *m != modified || *len != metadata.len())
    {
        *cache = Some((modified, metadata.len(), load().ok()?));
    }
    cache.as_ref().map(|(_, _, c)| c.clone())
}
pub fn exchange(i: &mut crate::nodeapi::Inbox, node: &str, reply: &Value, idle: bool) -> Value {
    let config = if idle { cached_config() } else { None };
    exchange_config(i, node, reply, config.as_ref())
}
pub async fn sync_local(s: &Shared) {
    let Ok(nodes) = crate::api::fleet_nodes(s).await else {
        return;
    };
    for row in nodes.0.as_array().into_iter().flatten() {
        if row["role"] != "hub" {
            continue;
        }
        let Some(id) = row["node"].as_str() else {
            continue;
        };
        let command = exchange(&mut *s.lock().await, id, &Value::Null, true);
        let Ok(args) = serde_json::from_value::<Vec<String>>(command["args"].clone()) else {
            continue;
        };
        let result = match crate::api::local_node(id.into(), args).await {
            Ok(v) => v.0,
            Err(_) => json!({"error":"local instructions delivery failed"}),
        };
        let reply = json!({"id":command["id"],"result":result});
        // Acknowledge without issuing another command in this tick.
        exchange(&mut *s.lock().await, id, &reply, false);
    }
}

fn exchange_config(
    i: &mut crate::nodeapi::Inbox,
    node: &str,
    reply: &Value,
    config: Option<&Config>,
) -> Value {
    let now = crate::rollup::now();
    let revision = config.map(Config::revision);
    if let Some(revision) = reply["id"]
        .as_str()
        .and_then(|s| s.strip_prefix("instructions:"))
        && i.instruction_delivery
            .get(node)
            .is_some_and(|(r, _)| r == revision)
    {
        i.instruction_delivery.remove(node);
        let mut status = reply["result"].clone();
        if status.get("error").is_some() {
            // Attempts accumulate only while the same revision keeps failing.
            let attempts = i
                .instruction_status
                .get(node)
                .filter(|s| s["failed_revision"].as_str() == Some(revision))
                .and_then(|s| s["attempts"].as_u64())
                .unwrap_or(0)
                .saturating_add(1)
                .min(7);
            status["attempts"] = json!(attempts);
            status["retry_after"] = json!(now + (30_i64 * (1 << (attempts - 1))).min(1800));
            status["failed_revision"] = json!(revision);
        }
        i.instruction_status.insert(node.into(), status);
    }
    if i.instruction_delivery
        .get(node)
        .is_some_and(|(_, sent)| now.saturating_sub(*sent) < 900)
        || i.instruction_status.get(node).is_some_and(|s| {
            // A newly saved revision is never held back by an older failure's backoff.
            s["retry_after"].as_i64().is_some_and(|t| t > now)
                && (revision.is_none() || s["failed_revision"].as_str() == revision.as_deref())
        })
    {
        return Value::Null;
    }
    match config {
        Some(config)
            if i.instruction_status.get(node).is_none_or(|s| {
                Some(s["revision"].as_str().unwrap_or_default()) != revision.as_deref()
                    || s.get("error").is_some()
            }) =>
        {
            let revision = revision.unwrap_or_default();
            i.instruction_delivery
                .insert(node.into(), (revision.clone(), now));
            json!({"id":format!("instructions:{revision}"),"args":["instructions-sync",json!(&config).to_string()]})
        }
        _ => Value::Null,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    /// Live fetch against GitHub; writes a ready store to `VEG_LIVE_STORE`.
    /// Run: `VEG_LIVE_STORE=/tmp/store.json cargo test -p veg-hub live_fetch -- --ignored`
    #[test]
    #[ignore = "network"]
    fn live_fetch_writes_store() {
        let source = Source {
            name: "internal-comms".into(),
            repo: "https://github.com/anthropics/skills".into(),
            subpath: "skills/internal-comms".into(),
            commit: "ca45fc496a3436251f191354091d557da31c15b5".into(),
            enabled: true,
            workspaces: None,
            excluded_workspaces: vec![],
        };
        let config = Config {
            agents: "Fleet rehearsal: prefer small, reviewed changes.".into(),
            skills: vec![fetch(source, get).unwrap()],
            ..Config::default()
        };
        config.validate().unwrap();
        std::fs::write(
            std::env::var("VEG_LIVE_STORE").unwrap(),
            serde_json::to_vec(&config).unwrap(),
        )
        .unwrap();
    }
    #[test]
    fn workspace_agents_edits_preserve_legacy_and_validate_clear() {
        let mut old = Config::default();
        old.workspace_agents
            .insert("node/demo".into(), "before".into());
        let legacy: Edit = serde_json::from_value(json!({"agents":"fleet","skills":[]})).unwrap();
        let updated = replacement(legacy, old, |_| panic!("no fetch")).unwrap();
        assert_eq!(updated.workspace_agents["node/demo"], "before");
        for map in [json!({"node/demo":"after"}), json!({})] {
            let edit: Edit = serde_json::from_value(
                json!({"agents":"fleet","skills":[],"workspace_agents":map}),
            )
            .unwrap();
            assert_eq!(
                serde_json::to_value(
                    replacement(edit, updated.clone(), |_| panic!("no fetch"))
                        .unwrap()
                        .workspace_agents
                )
                .unwrap(),
                map
            );
        }
        let bad:Edit=serde_json::from_value(json!({"agents":"fleet","skills":[],"workspace_agents":{"node/demo":"x".repeat(65537)}})).unwrap();
        assert!(replacement(bad, updated, |_| panic!("no fetch")).is_err());
    }
    #[test]
    fn workspace_mcp_preserved_or_explicitly_replaced() {
        let old: Config = serde_json::from_value(json!({"agents":"fleet","skills":[],"workspace_mcp":{"node/demo":{"clock":{"type":"catalog","package":"clock"}}}})).unwrap();
        let edit: Edit = serde_json::from_value(json!({"agents":"fleet","skills":[]})).unwrap();
        assert_eq!(
            replacement(edit, old.clone(), |_| panic!("no fetch"))
                .unwrap()
                .workspace_mcp
                .len(),
            1
        );
        let edit: Edit =
            serde_json::from_value(json!({"agents":"fleet","skills":[],"workspace_mcp":{}}))
                .unwrap();
        assert!(
            replacement(edit, old, |_| panic!("no fetch"))
                .unwrap()
                .workspace_mcp
                .is_empty()
        );
    }
    #[tokio::test]
    async fn stale_edits_are_rejected_before_fetch_or_save() {
        let edit: Edit =
            serde_json::from_value(json!({"agents":"stale","skills":[],"revision":"stale"}))
                .unwrap();
        let err = super::edit(State(std::sync::Arc::default()), Json(edit))
            .await
            .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::CONFLICT);
        let source: Source = serde_json::from_value(json!({"name":"review","repo":"https://github.com/a/b","subpath":"","commit":"a".repeat(40),"enabled":true,"workspaces":["node/demo"],"excluded_workspaces":["node/other"]})).unwrap();
        assert_eq!(source.workspaces.unwrap(), ["node/demo"]);
        assert_eq!(source.excluded_workspaces, ["node/other"]);
    }
    #[test]
    fn urls_are_closed_and_pins_are_exact() {
        for bad in [
            "http://github.com/a/b",
            "https://evil.com/a/b",
            "https://github.com.evil.com/a/b",
            "https://u@github.com/a/b",
            "https://github.com/a/b?x",
            "https://github.com/a/b/extra",
        ] {
            assert!(repository(bad).is_err(), "{bad}");
        }
        assert_eq!(repository("https://github.com/a/b.git").unwrap(), "a/b");
        assert_eq!(
            repository("https://codeload.github.com/a/b").unwrap(),
            "a/b"
        );
        let source = Source {
            name: "test".into(),
            repo: "https://github.com/a/b".into(),
            subpath: String::new(),
            commit: "main".into(),
            enabled: true,
            workspaces: None,
            excluded_workspaces: vec![],
        };
        assert!(fetch(source, |_| panic!("unpinned fetch")).is_err());
        assert!(!crate::fleet_mcp::TOOLS.contains(&"instructions-sync"));
        assert!(!crate::fleet_mcp::TOOLS.contains(&"instructions"));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod transport_tests {
    use super::*;
    use std::io::{Read, Write};
    fn source() -> Source {
        Source {
            name: "review".into(),
            repo: "https://github.com/a/b".into(),
            subpath: String::new(),
            commit: "a".repeat(40),
            enabled: true,
            workspaces: None,
            excluded_workspaces: vec![],
        }
    }
    #[test]
    fn new_skill_url_resolves_head_then_fetches_only_the_immutable_commit() {
        let mut source = source();
        source.commit.clear();
        let edit = Edit {
            agents: String::new(),
            skills: vec![source],
            revision: None,
            workspace_agents: None,
            workspace_mcp: None,
        };
        let mut values =
            std::iter::once(json!({"sha":"a".repeat(40)})).chain(fixture("100644", "SKILL.md"));
        let mut requests = Vec::new();
        let config = replacement(edit, Config::default(), |path| {
            requests.push(path.to_owned());
            Ok(values.next().unwrap())
        })
        .unwrap();
        assert_eq!(requests[0], "a/b/commits/HEAD");
        assert_eq!(requests[1], format!("a/b/git/commits/{}", "a".repeat(40)));
        assert_eq!(config.skills[0].commit, "a".repeat(40));
    }
    fn fixture(mode: &str, path: &str) -> Vec<Value> {
        let mut values = vec![
            json!({"sha":"a".repeat(40),"tree":{"sha":"b".repeat(40)}}),
            json!({"sha":"b".repeat(40),"truncated":false,"tree":[{"path":path,"type":"blob","mode":mode,"size":58,"sha":"87a7aeb83a9a2ea0340e54165bc67089780b2f97"}]}),
            json!({"sha":"87a7aeb83a9a2ea0340e54165bc67089780b2f97","encoding":"base64","content":STANDARD.encode("---\nname: review\ndescription: Review code\n---\nReview carefully.\n")}),
        ];
        let mut object = format!("{} {path}\0", mode.trim_start_matches('0')).into_bytes();
        for pair in b"87a7aeb83a9a2ea0340e54165bc67089780b2f97".chunks(2) {
            object.push(u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap());
        }
        let sha = object_hash("tree", &object);
        values[0]["tree"]["sha"] = json!(sha);
        values[1]["sha"] = values[0]["tree"]["sha"].clone();
        values
    }
    fn tree(entries: Vec<Value>) -> Value {
        let mut entries = entries;
        entries.sort_by_key(|e| {
            format!(
                "{}{}",
                e["path"].as_str().unwrap(),
                if e["type"] == "tree" { "/" } else { "" }
            )
        });
        let mut bytes = Vec::new();
        for e in &entries {
            bytes.extend_from_slice(
                format!(
                    "{} {}\0",
                    e["mode"].as_str().unwrap().trim_start_matches('0'),
                    e["path"].as_str().unwrap()
                )
                .as_bytes(),
            );
            let sha = e["sha"].as_str().unwrap();
            for i in (0..40).step_by(2) {
                bytes.push(u8::from_str_radix(&sha[i..i + 2], 16).unwrap());
            }
        }
        json!({"sha":object_hash("tree", &bytes),"truncated":false,"tree":entries})
    }
    #[test]
    fn selected_subtree_only_and_printable_names() {
        let values = fixture("100644", "SKILL.md");
        let entry = values[1]["tree"][0].clone();
        let mut extra = entry.clone();
        extra["path"] = json!("Example + notes.txt");
        let subtree = tree(vec![entry, extra]);
        let root = tree(vec![
            json!({"path":"chosen","type":"tree","mode":"040000","sha":subtree["sha"]}),
            json!({"path":"unrelated","type":"tree","mode":"040000","sha":"f".repeat(40)}),
        ]);
        let mut src = source();
        src.subpath = "chosen".into();
        let mut calls = Vec::new();
        let skill = fetch(src, |path| {
            calls.push(path.to_owned());
            assert!(!path.contains("recursive") && !path.contains(&"f".repeat(40)));
            if path.contains("/commits/") {
                Ok(json!({"sha":"a".repeat(40),"tree":{"sha":root["sha"]}}))
            } else if path.ends_with(root["sha"].as_str().unwrap()) {
                Ok(root.clone())
            } else if path.ends_with(subtree["sha"].as_str().unwrap()) {
                Ok(subtree.clone())
            } else {
                Ok(values[2].clone())
            }
        })
        .unwrap();
        assert!(skill.files.contains_key("Example + notes.txt"));
        assert_eq!(calls.len(), 5);
    }
    #[test]
    fn rejects_non_utf8_lfs_and_file_count() {
        for content in [
            vec![255],
            b"version https://git-lfs.github.com/spec/v1\n".to_vec(),
        ] {
            let mut values = fixture("100644", "SKILL.md");
            let hash = object_hash("blob", &content);
            values[1]["tree"][0]["sha"] = json!(hash);
            values[1] = tree(values[1]["tree"].as_array().unwrap().clone());
            values[0]["tree"]["sha"] = values[1]["sha"].clone();
            values[2] = json!({"sha":hash,"encoding":"base64","content":STANDARD.encode(content)});
            let mut values = values.into_iter();
            assert!(fetch(source(), |_| Ok(values.next().unwrap())).is_err());
        }
        let mut values = fixture("100644", "SKILL.md");
        let entries = (0..129)
            .map(|i| {
                let mut e = values[1]["tree"][0].clone();
                e["path"] = json!(format!("file{i}"));
                e
            })
            .collect();
        values[1] = tree(entries);
        values[0]["tree"]["sha"] = values[1]["sha"].clone();
        let mut values = values.into_iter();
        assert!(
            fetch(source(), |_| Ok(values
                .next()
                .expect("file count checked before blob fetch")))
            .is_err()
        );
    }
    #[test]
    fn loopback_fetch_pins_and_checks_blobs() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for value in fixture("100644", "SKILL.md") {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                assert!(stream.read(&mut request).unwrap() > 0);
                let body = value.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let skill = fetch(source(), |path| get_from(&base, path)).unwrap();
        worker.join().unwrap();
        assert_eq!(skill.commit, "a".repeat(40));
        assert_eq!(
            skill.files["SKILL.md"],
            "---\nname: review\ndescription: Review code\n---\nReview carefully.\n"
        );
    }
    #[test]
    fn rejects_symlinks_traversal_size_invalid_docs_and_mismatches() {
        for (mode, path) in [
            ("120000", "SKILL.md"),
            ("160000", "SKILL.md"),
            ("100644", "../SKILL.md"),
        ] {
            let mut values = fixture(mode, path).into_iter();
            assert!(fetch(source(), |_| Ok(values.next().unwrap())).is_err());
        }
        for case in 0..5 {
            let mut values = fixture("100644", "SKILL.md");
            match case {
                0 => values[0]["sha"] = json!("c".repeat(40)),
                1 => values[1]["tree"][0]["size"] = json!(32769),
                2 => values[2]["content"] = json!(STANDARD.encode("not a skill")),
                3 => values[1]["truncated"] = json!(true),
                _ => values[2]["sha"] = json!("d".repeat(40)),
            }
            let mut values = values.into_iter();
            assert!(fetch(source(), |_| Ok(values.next().unwrap())).is_err());
        }
    }
    #[test]
    fn loopback_redirect_is_never_followed() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            assert!(stream.read(&mut request).unwrap() > 0);
            stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: https://example.invalid/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        assert!(get_from(&base, "a/b").is_err());
        worker.join().unwrap();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod authorization_tests {
    use super::*;
    use tower::ServiceExt;
    #[tokio::test]
    async fn anonymous_owner_routes_and_node_ingress_cannot_edit_instructions() {
        let inbox: Shared = std::sync::Arc::default();
        let owner = crate::api::router(inbox.clone())
            .layer(axum::middleware::from_fn_with_state(
                crate::owner::test_session(),
                crate::owner::session,
            ))
            .layer(axum::Extension(crate::owner::test_identity()));
        let node = crate::nodeapi::router(
            crate::authz::Listener::Node,
            crate::authz::Principal::Node("node".into()),
            inbox,
        );
        for method in ["GET", "POST"] {
            for (index, app) in [owner.clone(), node.clone()].into_iter().enumerate() {
                let response = app
                    .oneshot(
                        axum::http::Request::builder()
                            .method(method)
                            .uri("/owner/instructions")
                            .header("content-type", "application/json")
                            .body(axum::body::Body::from(r#"{"agents":"valid","skills":[],"workspace_mcp":{"node/demo":{"clock":{"type":"catalog","package":"clock"}}}}"#))
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                assert_eq!(
                    response.status().as_u16(),
                    if index == 0 { 403 } else { 404 }
                );
            }
        }
    }
}

#[cfg(test)]
mod sync_tests {
    use super::*;
    #[test]
    fn retry_backoff_grows_and_caps_for_each_node() {
        let mut i = crate::nodeapi::Inbox::default();
        let config = Config::default();
        for attempt in 1..=10 {
            i.instruction_delivery
                .insert("node".into(), (config.revision(), 0));
            let reply = json!({"id":format!("instructions:{}",config.revision()),"result":{"error":"failed"}});
            exchange_config(&mut i, "node", &reply, None);
            let delay = i.instruction_status["node"]["retry_after"]
                .as_i64()
                .unwrap_or(0)
                - crate::rollup::now();
            assert!((30 * (1_i64 << (attempt - 1))).min(1800) - delay <= 1);
            assert!(delay <= 1800);
        }
        assert!(exchange_config(&mut i, "node", &Value::Null, Some(&config)).is_null());
        assert!(!exchange_config(&mut i, "other", &Value::Null, Some(&config)).is_null());
        // A corrected revision is sent at once and starts a fresh backoff.
        let fixed = Config {
            agents: "fixed".into(),
            ..Config::default()
        };
        let next = exchange_config(&mut i, "node", &Value::Null, Some(&fixed));
        assert_eq!(next["id"], format!("instructions:{}", fixed.revision()));
        let failure = json!({"id":next["id"],"result":{"error":"failed"}});
        exchange_config(&mut i, "node", &failure, Some(&fixed));
        assert_eq!(i.instruction_status["node"]["attempts"], 1);
    }
    #[test]
    fn one_inflight_revision_per_machine_and_reconnect_catches_up() {
        let mut inbox = crate::nodeapi::Inbox::default();
        let config = Config::default();
        let first = exchange_config(&mut inbox, "a", &Value::Null, Some(&config));
        assert_eq!(first["args"][0], "instructions-sync");
        assert!(exchange_config(&mut inbox, "a", &Value::Null, Some(&config)).is_null());
        assert!(!exchange_config(&mut inbox, "b", &Value::Null, Some(&config)).is_null());
        let ack = json!({"id":first["id"],"result":{"revision":config.revision()}});
        assert!(exchange_config(&mut inbox, "a", &ack, Some(&config)).is_null());
        let updated = Config {
            agents: "new instructions".into(),
            ..config
        };
        let next = exchange_config(&mut inbox, "a", &Value::Null, Some(&updated));
        assert_ne!(first["id"], next["id"]);
        let failure = json!({"id":next["id"],"result":{"error":"delivery refused"}});
        assert!(exchange_config(&mut inbox, "a", &failure, Some(&updated)).is_null());
        assert_eq!(inbox.instruction_status["a"]["error"], "delivery refused");
    }
}
