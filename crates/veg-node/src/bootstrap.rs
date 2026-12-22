//! Root node process owns media bootstrap verification; the hub only relays JSON.
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{fs::PermissionsExt, net::UnixListener},
    time::Duration,
};
const SOCKET: &str = "/var/lib/vegetableos/bootstrap.sock";
pub fn run() -> Result<(), String> {
    if crate::init::effective_uid()? != "0" {
        return Err("bootstrap requires root".into());
    }
    let config: veg_common::bootstrap::Bootstrap = serde_json::from_slice(
        &fs::read("/var/lib/vegetableos/owner-bootstrap.json")
            .map_err(|_| "bootstrap not configured")?,
    )
    .map_err(|_| "invalid bootstrap configuration")?;
    let owner = load_owner(std::path::Path::new("/etc/vegetableos/owner-access.json"))?;
    let mut store = veg_common::authz::Store::open(
        std::path::Path::new("/var/lib/vegetableos/authorization"),
        "hub-sign-in",
    )
    .map_err(|_| "owner store unavailable")?;
    // After a stop while the passkey was withdrawn.
    crate::approve::sync_owner()?;
    let listener = bind_socket(std::path::Path::new(SOCKET))?;
    listener
        .set_nonblocking(true)
        .map_err(|_| "bootstrap socket unavailable")?;
    loop {
        if !store
            .bootstrap_pending(&config)
            .map_err(|_| "owner store unavailable")?
        {
            // Also after a stop between pinning the passkey and publishing it. Only this puts the
            // code away, so that such a stop is always repaired.
            crate::approve::sync_owner()?;
            match fs::remove_file("/var/lib/vegetableos/owner-bootstrap.json") {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err("bootstrap cleanup failed".into());
                }
                _ => {}
            }
            let _ = fs::remove_file(SOCKET);
            return Ok(());
        }
        let (mut stream, _) = match listener.accept() {
            Ok(connection) => connection,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(_) => return Err("bootstrap socket unavailable".into()),
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        let result = handle(&stream, &mut store, &config, &owner, unpublish);
        // Whichever passkey is pinned now signs in.
        let result = crate::approve::sync_owner().and(result);
        let response = result.unwrap_or_else(|_| json!({"error":"bootstrap refused; use root-console recovery if lost, expired, used or locked"}));
        let _ = writeln!(stream, "{response}");
    }
}
/// Nobody signs in while the passkey changes, not even if this stops halfway.
fn unpublish() -> Result<(), String> {
    match fs::remove_file("/var/lib/vegetableos-hub-public/owner.json") {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}
fn load_owner(path: &std::path::Path) -> Result<veg_common::install_config::OwnerAccess, String> {
    serde_json::from_slice(&fs::read(path).map_err(|_| "owner not configured")?)
        .map_err(|_| "invalid owner configuration".into())
}
fn bind_socket(path: &std::path::Path) -> Result<UnixListener, String> {
    let _ = fs::remove_file(path);
    let listener = UnixListener::bind(path).map_err(|_| "bootstrap socket unavailable")?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .map_err(|_| "bootstrap socket permissions")?;
    Ok(listener)
}
fn handle(
    reader: impl Read,
    store: &mut veg_common::authz::Store,
    config: &veg_common::bootstrap::Bootstrap,
    owner: &veg_common::install_config::OwnerAccess,
    unpublish: impl FnOnce() -> Result<(), String>,
) -> Result<Value, String> {
    let mut bytes = Vec::new();
    let mut reader = BufReader::new(reader);
    reader
        .by_ref()
        .take(16385)
        .read_until(b'\n', &mut bytes)
        .map_err(|_| "bootstrap request refused")?;
    if bytes.len() > 16384 {
        return Err("bootstrap request refused".into());
    }
    let request: Value = serde_json::from_slice(&bytes).map_err(|_| "bootstrap request refused")?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "clock unavailable")?
        .as_secs();
    if request["action"].as_str() == Some("status") {
        return if now >= config.expires {
            Ok(json!({"expired": true}))
        } else {
            Ok(
                json!({"attempts_left": store.bootstrap_attempts_left().map_err(|_| "bootstrap unavailable")?}),
            )
        };
    }
    if now >= config.expires {
        return Err("bootstrap expired; use root-console registration".into());
    }
    match request["action"].as_str() {
                Some("start") => serde_json::to_value(store.bootstrap_start(config, request["code"].as_str().ok_or("bootstrap refused")?, &owner.hostname, &format!("https://{}", owner.hostname)).map_err(|_| "bootstrap refused; use root-console recovery if lost, used, expired or locked")?).map_err(|_| "bootstrap refused".into()),
                Some("finish") => {
                    let response = serde_json::from_value(request["credential"].clone()).map_err(|_| "bootstrap refused")?;
                    store.bootstrap_finish(config, &response, unpublish).map_err(|_| "bootstrap refused")?;
                    Ok(json!({"registered":true}))
                }
                _ => Err("bootstrap refused".into()),
            }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn socket_boundary_rejects_oversize_unknown_expired_and_missing_owner() {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let socket = dir.path().join("bootstrap.sock");
        let _listener = bind_socket(&socket).unwrap();
        assert_eq!(
            fs::metadata(&socket).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(load_owner(&dir.path().join("owner-access.json")).is_err());
        let owner = veg_common::install_config::OwnerAccess {
            hostname: "owner.example.test".into(),
            team: "test".into(),
            audience: "a".repeat(64),
            email: "owner@example.test".into(),
        };
        let mut store = veg_common::authz::Store::open(dir.path(), "hub").unwrap();
        let mut config = veg_common::bootstrap::Bootstrap {
            hash: [0; 32],
            expires: u64::MAX,
            replaces: None,
        };
        let hidden = || panic!("only a finished registration changes the passkey");
        for input in [vec![b' '; 16385], b"{\"action\":\"unknown\"}\n".to_vec()] {
            assert!(handle(input.as_slice(), &mut store, &config, &owner, hidden).is_err());
        }
        let status = b"{\"action\":\"status\"}\n";
        assert_eq!(
            handle(status.as_slice(), &mut store, &config, &owner, hidden).unwrap()["attempts_left"],
            5
        );
        config.expires = 1;
        assert_eq!(
            handle(status.as_slice(), &mut store, &config, &owner, hidden).unwrap(),
            json!({"expired": true})
        );
        for action in ["start", "finish"] {
            let input = serde_json::to_vec(&json!({"action": action})).unwrap();
            assert!(handle(input.as_slice(), &mut store, &config, &owner, hidden).is_err());
        }
        assert_eq!(store.bootstrap_attempts_left().unwrap(), 5);
    }
}
