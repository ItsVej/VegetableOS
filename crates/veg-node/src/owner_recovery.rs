//! `veg owner recover`: replace a lost passkey. The authority is the same one that pins the first
//! owner: root, reached with the owner's own SSH key or at the console. Nothing here is reachable
//! from the control socket, the hub, MCP or a workspace.
use crate::approve::{audit, enrolled_store, sync_owner};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command, time::Duration};
use veg_common::{authz::Store, bootstrap::Bootstrap};

/// The setup page takes the code from here (`bootstrap`).
const CODE: &str = "/var/lib/vegetableos/owner-bootstrap.json";
const ACCESS: &str = "/etc/vegetableos/owner-access.json";
const MACHINES: &str = "/var/lib/vegetableos-hub/adoption.sqlite";
const CODE_SECONDS: u64 = 15 * 60;

type Result<T> = std::result::Result<T, String>;

pub(crate) fn run(args: &[String]) -> Result<Value> {
    match args {
        [verb, hash] if verb == "recover-start" => start(hash),
        [verb] if verb == "recover-wait" => wait(),
        [verb, file] if verb == "recover-owner" => pin(file),
        _ => Err("usage: veg-node approve recover-start HASH | recover-wait | recover-owner <owner-public.json>".into()),
    }
}
fn now() -> Result<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.as_secs())
        .map_err(|_| "clock unavailable".into())
}
fn systemctl(args: &[&str]) -> Result<()> {
    let status = Command::new("/usr/bin/systemctl")
        .args(args)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        return Ok(());
    }
    Err(format!("systemctl {} failed", args.join(" ")))
}
fn on_hub() -> Result<()> {
    if fs::read_to_string("/etc/vegetableos/role").is_ok_and(|role| role.trim() == "hub") {
        return Ok(());
    }
    Err("run this on the hub".into())
}
/// Accept one new setup code on the setup page. The code itself never reaches this machine.
fn start(hash: &str) -> Result<Value> {
    on_hub()?;
    let hash = veg_common::identity::unhex(hash)
        .ok()
        .and_then(|hash| <[u8; 32]>::try_from(hash.as_slice()).ok())
        .ok_or("invalid code hash")?;
    let access: Value = fs::read(ACCESS)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or("Canopy has no address on this hub yet")?;
    let hostname = access["hostname"].as_str().ok_or("invalid owner Access")?;
    log(&json!({"event":"owner-recovery-started"}))?;
    let config = enrolled_store()?
        .allow_recovery(hash, now()? + CODE_SECONDS)
        .map_err(|e| e.to_string())?;
    let config = serde_json::to_string(&config).map_err(|e| e.to_string())?;
    crate::init::write_changed(Path::new(CODE), &config, 0o600, false)?;
    // The code passes through the hub's own process. Start it afresh from the read-only image,
    // which also ends every session that the lost passkey opened.
    systemctl(&["restart", "vegetableos-hub.service"])?;
    systemctl(&["restart", "vegetableos-owner-bootstrap.service"])?;
    Ok(json!({"url": format!("https://{hostname}/?new-passkey")}))
}
/// Wait for the setup page, then say which passkey the other machines must pin.
fn wait() -> Result<Value> {
    on_hub()?;
    let store = enrolled_store()?;
    let unfinished = replaced(Path::new(CODE), &store, now)?;
    // The setup page may have stopped between pinning the new passkey and publishing it.
    sync_owner()?;
    // Adoption offers the new passkey from now on. A timer does the same within a minute.
    let _ = systemctl(&["start", "vegetableos-adoption-config.service"]);
    Ok(json!({
        "unfinished": unfinished,
        "owner": store.export_owner().map_err(|e| e.to_string())?,
        "username": veg_common::owner_user::configured(Path::new("/")).unwrap_or_else(|| "root".into()),
        "machines": machines(Path::new(MACHINES))?,
    }))
}
/// Wait while a code is open. Only the setup page puts it away, once the new passkey is published.
/// True when the last code ran out unused before this: the pinned passkey may be the lost one, or
/// one from an earlier replacement that other machines still have to hear about.
fn replaced(path: &Path, store: &Store, now: impl Fn() -> Result<u64>) -> Result<bool> {
    let (mut last, mut waited) = (None, false);
    while let Some(code) = open_code(path)? {
        let expired = now()? >= code.expires;
        last = Some(code);
        if expired {
            break;
        }
        waited = true;
        std::thread::sleep(Duration::from_secs(1));
    }
    let unused = match last {
        Some(code) => store.bootstrap_pending(&code).map_err(|e| e.to_string())?,
        None => false,
    };
    if unused && waited {
        return Err("the setup code expired before a new passkey was made".into());
    }
    if !store.replaced_owner().map_err(|e| e.to_string())? {
        return Err("no new passkey was made yet; run veg owner recover".into());
    }
    Ok(unused)
}
/// Whether a code can still replace the lost passkey. Until then that passkey must not choose its
/// own successor on the hub, which the owner's computer would take to every other machine.
pub(crate) fn code_is_open() -> Result<bool> {
    may_replace(Path::new(CODE), now()?)
}
fn may_replace(path: &Path, now: u64) -> Result<bool> {
    Ok(open_code(path)?.is_some_and(|code| code.replaces.is_some() && now < code.expires))
}
fn open_code(path: &Path) -> Result<Option<Bootstrap>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| "invalid setup code".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
/// The enrolled machines and where each last connected from. The hub's word decides only where
/// the owner's SSH knocks; every machine is still reached with the owner's key.
fn machines(path: &Path) -> Result<Vec<Value>> {
    use rusqlite::{Connection, OpenFlags};
    if !path.exists() {
        return Ok(Vec::new());
    }
    let read = || -> rusqlite::Result<Vec<Value>> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.prepare("SELECT 'node-' || substr(fingerprint,1,58), json_extract(record,'$.name'), address FROM machines LEFT JOIN addresses USING(fingerprint) WHERE client IS NOT NULL ORDER BY 2")?
            .query_map([], |row| {
                Ok(json!({"node":row.get::<_, String>(0)?,"name":row.get::<_, Option<String>>(1)?,"address":row.get::<_, Option<String>>(2)?}))
            })?
            .collect()
    };
    read().map_err(|e| format!("cannot read the list of machines: {e}"))
}
/// The new passkey for a machine that `veg owner recover` reached by address.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sent {
    owner: Value,
    /// The machines it can be.
    nodes: Vec<String>,
}
/// What to trust on this machine. The owner's own file, at the console, names no machine.
fn meant(bytes: &[u8], node: &str) -> Result<Value> {
    let value: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if value.get("nodes").is_none() {
        return Ok(value);
    }
    let sent: Sent = serde_json::from_value(value).map_err(|e| e.to_string())?;
    if !sent.nodes.iter().any(|meant| meant == node) {
        return Err("another machine has this address now; nothing was changed".into());
    }
    Ok(sent.owner)
}
/// On every other machine: trust the passkey that the owner registered on the hub.
fn pin(file: &str) -> Result<Value> {
    let node = crate::approve::node_identity(Path::new("/var/lib/vegetableos/tls/local.json"))?;
    let owner = meant(&fs::read(file).map_err(|e| e.to_string())?, &node)?;
    let owner = serde_json::from_value(owner).map_err(|e| e.to_string())?;
    log(&json!({"event":"owner-recovery"}))?;
    let changed = enrolled_store()?
        .recover_owner(&owner)
        .map_err(|e| e.to_string())?;
    sync_owner()?;
    Ok(json!({"node":node,"changed":changed}))
}
/// Written down before anything changes, next to the other uses of root's own authority.
fn log(event: &Value) -> Result<()> {
    // Opening the store creates and checks the private directory.
    let _store = enrolled_store()?;
    audit(Path::new("/var/lib/vegetableos/authorization"), event).map_err(|e| e.to_string())?;
    let _ = Command::new("/usr/bin/logger")
        .args(["-t", "veg-node", "--", &format!("BREAK-GLASS: {event}")])
        .status();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Two passkeys for the same Canopy address.
    fn passkeys() -> [veg_common::authz::Owner; 2] {
        let fixture = include_str!("../../veg-common/fixtures/owner-rotation-v1.json");
        let fixture: Value = serde_json::from_str(fixture).unwrap();
        let mut owner: Value =
            serde_json::from_str(fixture["candidate_json"].as_str().unwrap()).unwrap();
        let first = serde_json::from_value(owner.clone()).unwrap();
        owner["credential"]["cred"]["key"]["EC_OKP"]["x"] = json!("A".repeat(43));
        [first, serde_json::from_value(owner).unwrap()]
    }
    #[test]
    fn a_passkey_made_in_the_last_second_counts_and_its_code_stays_until_it_is_published() {
        for made in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let mut store = Store::open(&dir.path().join("auth"), "hub").unwrap();
            let [lost, new] = passkeys();
            store.pin_owner(&lost).unwrap();
            let code = dir.path().join("code");
            let open = store.allow_recovery([0; 32], 10).unwrap();
            fs::write(&code, serde_json::to_vec(&open).unwrap()).unwrap();
            let error = replaced(&code, &store, || Ok(10)).unwrap_err();
            assert!(error.contains("no new passkey was made yet"), "{error}");
            let time = std::cell::Cell::new(9);
            let auth = dir.path().join("auth");
            let result = replaced(&code, &store, || {
                if made && time.get() == 10 {
                    // Pinned, but the setup page stopped before it published it.
                    let mut page = Store::open(&auth, "hub").unwrap();
                    page.recover_owner(&new).unwrap();
                }
                Ok(time.replace(10))
            });
            assert_eq!(result.is_ok(), made, "{result:?}");
            assert_ne!(result, Ok(true));
            assert!(code.exists(), "only the setup page puts it away");
            if made {
                // The owner lost that one too, and did not use the next code in time.
                let open = store.allow_recovery([1; 32], 20).unwrap();
                fs::write(&code, serde_json::to_vec(&open).unwrap()).unwrap();
                assert_eq!(replaced(&code, &store, || Ok(20)), Ok(true));
            }
        }
    }
    #[test]
    fn a_new_passkey_sent_to_an_address_names_the_machine() {
        let sent = |nodes: &[&str]| json!({"owner":{"new":1},"nodes":nodes}).to_string();
        let new = Ok(json!({"new":1}));
        assert_eq!(meant(sent(&["node-a", "node-b"]).as_bytes(), "node-b"), new);
        for nodes in [&["node-a"][..], &[]] {
            assert!(meant(sent(nodes).as_bytes(), "node-b").is_err());
        }
        assert_eq!(meant(br#"{"new":1}"#, "node-b"), new);
        assert!(meant(br#"{"new":1,"nodes":null}"#, "node-b").is_err());
    }
    #[test]
    fn waits_while_the_code_is_open_and_lists_only_enrolled_machines() {
        let dir = tempfile::tempdir().unwrap();
        let code = dir.path().join("code");
        assert!(open_code(&code).unwrap().is_none());
        assert!(!may_replace(&code, 6).unwrap());
        fs::write(
            &code,
            json!({"hash":vec![0;32],"expires":7,"replaces":"aa"}).to_string(),
        )
        .unwrap();
        assert_eq!(open_code(&code).unwrap().unwrap().expires, 7);
        assert!(may_replace(&code, 6).unwrap());
        assert!(!may_replace(&code, 7).unwrap());
        // The first owner's code replaces nobody.
        fs::write(&code, json!({"hash":vec![0;32],"expires":7}).to_string()).unwrap();
        assert!(!may_replace(&code, 6).unwrap());
        fs::write(&code, "{").unwrap();
        assert!(open_code(&code).is_err());

        let path = dir.path().join("adoption.sqlite");
        assert_eq!(machines(&path), Ok(vec![]));
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(&format!(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE machines(fingerprint TEXT, record TEXT, client BLOB);
             CREATE TABLE addresses(fingerprint TEXT, address TEXT);
             INSERT INTO machines VALUES('{a}','{{\"name\":\"Garlic 🧄\"}}',x'00'),('{b}','{{\"name\":\"Pea 🫛\"}}',x'00'),('{c}','{{\"name\":\"\"}}',NULL);
             INSERT INTO addresses VALUES('{a}','192.168.1.9'),('{c}','192.168.1.10');",
            a = "a".repeat(64),
            b = "b".repeat(64),
            c = "c".repeat(64),
        ))
        .unwrap();
        assert_eq!(
            machines(&path).unwrap(),
            [
                json!({"node":format!("node-{}", "a".repeat(58)),"name":"Garlic 🧄","address":"192.168.1.9"}),
                json!({"node":format!("node-{}", "b".repeat(58)),"name":"Pea 🫛","address":null}),
            ]
        );
    }
}
