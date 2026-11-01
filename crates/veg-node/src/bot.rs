//! Durable recipe requests. Phase 6 alone may turn these into authorized changes.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::os::unix::fs::OpenOptionsExt;
use std::{collections::BTreeSet, fs, path::Path};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    pub id: String,
    pub role: String,
    pub delegates: Vec<String>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    pub guest_hostname: String,
    pub agents: Vec<Agent>,
}
impl Configuration {
    /// # Errors
    /// Rejects ambiguous names, invalid role bounds and dangling delegation edges.
    pub fn validate(&self) -> Result<(), String> {
        let host = &self.guest_hostname;
        if host.len() > 253
            || host.split('.').count() < 2
            || host.split('.').any(|p| {
                p.is_empty()
                    || p.len() > 63
                    || p.starts_with('-')
                    || p.ends_with('-')
                    || !p
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
            || host.parse::<std::net::IpAddr>().is_ok()
        {
            return Err("canonical guest hostname required".into());
        }
        if self.agents.is_empty() || self.agents.len() > 16 {
            return Err("one to sixteen agents required".into());
        }
        let mut ids = BTreeSet::new();
        for a in &self.agents {
            if a.id.is_empty()
                || a.id.len() > 64
                || !a
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                || !ids.insert(&a.id)
                || a.role.trim().is_empty()
                || a.role.len() > 4096
                || a.role.chars().any(char::is_control)
                || a.delegates.len() > 16
            {
                return Err("invalid or duplicate agent".into());
            }
        }
        for a in &self.agents {
            let unique: BTreeSet<_> = a.delegates.iter().collect();
            if unique.len() != a.delegates.len()
                || a.delegates
                    .iter()
                    .any(|id| !ids.contains(id) || id == &a.id)
            {
                return Err("invalid delegation target".into());
            }
        }
        Ok(())
    }
}
/// Trusted node configuration, never supplied by the bot request.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Domains {
    pub owner_access_zone: String,
    pub fleet_hostnames: Vec<String>,
}
// PSL prevailing-rule algorithm, including wildcard and exception rules.
fn registrable(host: &str) -> Result<String, String> {
    if !veg_common::validation::valid_dns(host, false) || host.parse::<std::net::IpAddr>().is_ok() {
        return Err("canonical DNS hostname required".into());
    }
    let labels: Vec<_> = host.split('.').collect();
    let mut suffix = 1;
    for rule in include_str!("public_suffix_list.dat")
        .lines()
        .map(str::trim)
    {
        if rule.is_empty() || rule.starts_with("//") {
            continue;
        }
        let exception = rule.starts_with('!');
        let rule = rule.trim_start_matches('!');
        let wildcard = rule.starts_with("*.");
        let tail = rule.trim_start_matches("*.");
        if host == tail || host.ends_with(&format!(".{tail}")) {
            let count = tail.split('.').count() + usize::from(wildcard);
            if wildcard && labels.len() < count {
                continue;
            }
            if exception {
                suffix = count - 1;
                break;
            }
            suffix = suffix.max(count);
        }
    }
    if labels.len() <= suffix {
        return Err("registrable domain required".into());
    }
    Ok(labels[labels.len() - suffix - 1..].join("."))
}

impl Domains {
    /// # Errors
    /// Requires canonical trusted domains and separation from every owner authority.
    pub fn validate(&self, guest: &str, rp: &str) -> Result<(), String> {
        if self.fleet_hostnames.is_empty() {
            return Err("fleet hostnames required".into());
        }
        for parent in std::iter::once(rp)
            .chain(std::iter::once(self.owner_access_zone.as_str()))
            .chain(self.fleet_hostnames.iter().map(String::as_str))
        {
            if !veg_common::validation::valid_dns(parent, false)
                || parent != parent.to_ascii_lowercase()
            {
                return Err("invalid trusted domain".into());
            }
            if registrable(guest)? == registrable(parent)?
                || guest == parent
                || guest.ends_with(&format!(".{parent}"))
                || parent.ends_with(&format!(".{guest}"))
            {
                return Err("guest domain overlaps owner authority".into());
            }
        }
        Ok(())
    }
}
fn database(root: &Path) -> Result<rusqlite::Connection, String> {
    let path = root.join("bot-desired.sqlite3");
    for suffix in ["", "-journal", "-wal", "-shm"] {
        safe_path(&root.join(format!("bot-desired.sqlite3{suffix}")))?;
    }
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| e.to_string())?;
    let db = rusqlite::Connection::open(path).map_err(|e| e.to_string())?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS desired (slot INTEGER PRIMARY KEY CHECK(slot=1), revision INTEGER NOT NULL, body TEXT NOT NULL);").map_err(|e| e.to_string())?;
    Ok(db)
}
/// # Errors
/// Rejects malformed input, overlapping domains or unsafe storage; never installs.
pub fn request(root: &Path, body: &str, rp: &str, domains: &Domains) -> Result<Value, String> {
    use rusqlite::OptionalExtension;
    if body.len() > 16384 {
        return Err("request too large".into());
    }
    let config: Configuration = serde_json::from_str(body).map_err(|e| e.to_string())?;
    config.validate()?;
    domains.validate(&config.guest_hostname, rp)?;
    let manifest = include_bytes!("../../../recipes/rakazo/manifest.json");
    let digest = veg_common::identity::digest_hex(manifest);
    crate::recipe::parse(manifest, &digest)?;
    let mut value = json!({"status":"pending_change_set","recipe":"rakazo","manifest_sha256":digest,
        "configuration":config,"vcpu":4,"memory_bytes":8_u64*1024*1024*1024,
        "egress_additions":["exp.host:443"],"ports":[8080],"approval":"phase6_required"});
    let mut db = database(root)?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let previous: Option<(i64, String)> = tx
        .query_row("SELECT revision,body FROM desired WHERE slot=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()
        .map_err(|e| e.to_string())?;
    let revision = if let Some((revision, body)) = previous {
        let mut old: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        old.as_object_mut()
            .ok_or("corrupt desired state")?
            .remove("revision");
        if old == value {
            revision
        } else {
            revision.checked_add(1).ok_or("revision exhausted")?
        }
    } else {
        1
    };
    value["revision"] = json!(revision);
    let bytes = value.to_string();
    tx.execute("INSERT INTO desired VALUES(1,?1,?2) ON CONFLICT(slot) DO UPDATE SET revision=excluded.revision,body=excluded.body",
        rusqlite::params![revision,bytes]).map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    let id = veg_common::identity::digest_hex(bytes.as_bytes());
    Ok(json!({"id":id,"request":value}))
}
/// Exact durable desired selection included in the node-computed signed diff.
/// # Errors
/// Refuses absent, corrupt or legacy queue state.
pub fn selection(root: &Path) -> Result<Value, String> {
    let db = database(root)?;
    selection_from(&db)
}
fn selection_from(db: &rusqlite::Connection) -> Result<Value, String> {
    let (revision, body): (i64, String) = db
        .query_row("SELECT revision,body FROM desired WHERE slot=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(|_| "current Rakazo desired slot required")?;
    let value: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let config: Configuration =
        serde_json::from_value(value["configuration"].clone()).map_err(|e| e.to_string())?;
    config.validate()?;
    if revision < 1 || value["revision"] != revision || value["recipe"] != "rakazo" {
        return Err("corrupt Rakazo desired slot".into());
    }
    Ok(
        json!({"revision":revision,"manifest_sha256":value["manifest_sha256"],
        "configuration":config,"configuration_sha256":veg_common::identity::digest_hex(
            &serde_json::to_vec(&config).map_err(|e| e.to_string())?)}),
    )
}
/// Hold the SQLite writer slot across verification and every execution effect.
/// Caller additionally holds the node operation lock.
/// # Errors
/// Refuses a replaced revision or digest before invoking the executor.
pub fn with_selection<T>(
    root: &Path,
    signed: &Value,
    execute: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let mut db = database(root)?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if &selection_from(&tx)? != signed {
        return Err("Rakazo desired revision/configuration drifted".into());
    }
    let result = execute()?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(result)
}

/// # Errors
/// Returns an error on corrupt or unsafe state. Only the current revision is eligible.
pub fn status(root: &Path) -> Result<Value, String> {
    let db = database(root)?;
    let mut stmt = db
        .prepare("SELECT body FROM desired ORDER BY revision")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    let mut requests = Vec::new();
    for row in rows {
        requests.push(
            serde_json::from_str::<Value>(&row.map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?,
        );
    }
    Ok(json!({"status":"pending_phase6","installed":false,"requests":requests}))
}
fn safe_path(path: &Path) -> Result<(), String> {
    for parent in path.ancestors() {
        match fs::symlink_metadata(parent) {
            Ok(meta) if meta.is_symlink() => return Err("symlink in recipe state".into()),
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_slot_is_idempotent_and_refuses_each_drift_before_effects() {
        let temp = tempfile::tempdir().unwrap();
        let body = r#"{"guest_hostname":"bot.example.net","agents":[{"id":"lead","role":"Lead","delegates":[]}]}"#;
        super::request(temp.path(), body, "owner.test", &domains()).unwrap();
        let signed = selection(temp.path()).unwrap();
        super::request(temp.path(), body, "owner.test", &domains()).unwrap();
        assert_eq!(selection(temp.path()).unwrap(), signed);
        for field in [
            "revision",
            "manifest_sha256",
            "configuration_sha256",
            "configuration",
        ] {
            let mut changed = signed.clone();
            changed[field] = Value::Null;
            assert!(
                with_selection(temp.path(), &changed, || -> Result<(), String> {
                    panic!("drift reached executor")
                })
                .is_err()
            );
        }
        for _ in 0..2 {
            with_selection(temp.path(), &signed, || Ok(())).unwrap();
        }
        assert!(
            with_selection(temp.path(), &signed, || -> Result<(), String> {
                Err("step failed".into())
            })
            .is_err()
        );
        assert_eq!(selection(temp.path()).unwrap(), signed);
        super::request(
            temp.path(),
            &body.replace("Lead", "Changed"),
            "owner.test",
            &domains(),
        )
        .unwrap();
        assert!(
            with_selection(temp.path(), &signed, || -> Result<(), String> {
                panic!("stale revision reached executor")
            })
            .is_err()
        );
    }
    #[test]
    fn slot_writer_lock_spans_execution() {
        let temp = tempfile::tempdir().unwrap();
        let body = r#"{"guest_hostname":"bot.example.net","agents":[{"id":"lead","role":"Lead","delegates":[]}]}"#;
        super::request(temp.path(), body, "owner.test", &domains()).unwrap();
        let signed = selection(temp.path()).unwrap();
        with_selection(temp.path(), &signed, || {
            let other = database(temp.path())?;
            other.busy_timeout(std::time::Duration::ZERO).unwrap();
            assert!(
                other
                    .execute("UPDATE desired SET revision=revision+1", [])
                    .is_err()
            );
            Ok(())
        })
        .unwrap();
    }
    fn domains() -> Domains {
        Domains {
            owner_access_zone: "owner.test".into(),
            fleet_hostnames: vec!["fleet.other.test".into()],
        }
    }
    fn request(root: &Path, body: &str) -> Result<Value, String> {
        super::request(root, body, "rp.example.org", &domains())
    }
    #[test]
    fn persistent_requests_cannot_authorize() {
        let root = tempfile::tempdir().unwrap();
        let config = r#"{"guest_hostname":"bot.example.net","agents":[{"id":"lead","role":"Delegate review","delegates":["reviewer"]},{"id":"reviewer","role":"Review","delegates":[]}]}"#;
        let first = request(root.path(), config).unwrap();
        assert_eq!(first, request(root.path(), config).unwrap());
        assert_eq!(status(root.path()).unwrap()["installed"], false);
        assert!(request(root.path(), &config.replace("reviewer\"]", "missing\"]")).is_err());
        assert!(
            request(
                root.path(),
                &config.replace("\"agents\":", "\"approved\":true,\"agents\":")
            )
            .is_err()
        );
    }
    #[test]
    fn revisions_and_boundaries() {
        let root = tempfile::tempdir().unwrap();
        let config = r#"{"guest_hostname":"bot.example.net","agents":[{"id":"lead","role":"Budget $$5 and \u0024{X}","delegates":[]}]}"#;
        for i in 0..150 {
            let body = config.replace("Budget", &format!("Budget {i}"));
            let result = request(root.path(), &body).unwrap();
            assert_eq!(result["request"]["revision"], i + 1);
            assert_eq!(
                result["request"]["configuration"]["agents"][0]["role"],
                format!("Budget {i} $$5 and ${{X}}")
            );
        }
        let current = status(root.path()).unwrap();
        assert_eq!(current["requests"].as_array().unwrap().len(), 1);
        assert_eq!(current["requests"][0]["revision"], 150);
        assert!(request(root.path(), &" ".repeat(16385)).is_err());
        for host in [
            "rp.example.org",
            "child.rp.example.org",
            "example.org",
            "owner.test",
            "x.owner.test",
            "fleet.other.test",
            "x.fleet.other.test",
            "other.test",
        ] {
            assert!(request(root.path(), &config.replace("bot.example.net", host)).is_err());
        }
        let unsafe_root = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(
            root.path().join("bot-desired.sqlite3"),
            unsafe_root.path().join("bot-desired.sqlite3"),
        )
        .unwrap();
        assert!(request(unsafe_root.path(), config).is_err());
    }
}

#[cfg(test)]
mod suffix_tests {
    use super::*;
    #[test]
    fn siblings_multipart_wildcards_and_exceptions() {
        for (host, expected) in [
            ("bot.example.org", "example.org"),
            ("fleet.example.co.uk", "example.co.uk"),
            ("a.b.ck", "a.b.ck"),
            ("a.www.ck", "www.ck"),
        ] {
            assert_eq!(registrable(host).unwrap(), expected);
        }
        let domains = Domains {
            owner_access_zone: "fleet.example.org".into(),
            fleet_hostnames: vec!["fleet.example.org".into()],
        };
        assert!(
            domains
                .validate("bot.example.org", "fleet.example.org")
                .is_err()
        );
        let domains = Domains {
            owner_access_zone: "example.co.uk".into(),
            fleet_hostnames: vec!["fleet.example.co.uk".into()],
        };
        assert!(
            domains
                .validate("bot.example.co.uk", "fleet.example.co.uk")
                .is_err()
        );
        assert!(
            domains
                .validate("bot.other.co.uk", "fleet.example.co.uk")
                .is_ok()
        );
    }
}
