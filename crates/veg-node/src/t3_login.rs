//! Ephemeral owner-session T3 device login. Never persist guest output.
use serde_json::{Value, json};
use std::path::Path;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
const SOCKET: &str = "/run/vegetableos/t3-login.sock";
const TTL: Duration = Duration::from_secs(600);
/// Browser-facing device pages. Clerk serves the API on `clerk.` and returns its
/// account portal (`accounts.`) as the verification URI; the guest never contacts it.
const VERIFICATION_PREFIXES: [&str; 2] = ["https://clerk.t3.codes/", "https://accounts.t3.codes/"];
#[derive(Default)]
struct Login {
    owner: String,
    state: &'static str,
    url: Option<String>,
    code: Option<String>,
    reason: Option<String>,
    deadline: Option<Instant>,
    cancel: Arc<AtomicBool>,
}
impl Login {
    fn clear(&mut self, state: &'static str) {
        self.cancel.store(true, Ordering::Relaxed);
        self.url = None;
        self.code = None;
        self.state = state;
    }
    fn view(&mut self, owner: &str, cancel: bool) -> Value {
        if self.deadline.is_some_and(|d| Instant::now() >= d) {
            self.clear("expired");
            self.reason = Some("T3 sign-in timed out after 10 minutes".into());
        }
        if self.owner != owner {
            return json!({"state":"idle"});
        }
        if cancel && self.deadline.is_some() {
            self.clear("cancelling");
        }
        if self.state == "waiting" {
            json!({"state":"waiting","url":self.url,"code":self.code})
        } else {
            json!({"state":if self.state.is_empty() { "idle" } else { self.state },"reason":self.reason})
        }
    }
    fn output(&mut self, line: &str) -> Result<(), String> {
        let text = line.trim();
        if text.starts_with("https:") || text.contains("://") {
            // Exact authority delimiter excludes credentials, alternate ports and suffix hosts.
            if text.len() > 2048
                || !VERIFICATION_PREFIXES.iter().any(|p| text.starts_with(p))
                || !text.bytes().all(|b| {
                    b.is_ascii_graphic() && !matches!(b, b'\\' | b'<' | b'>' | b'"' | b'\'' | b'#')
                })
            {
                return Err("Invalid T3 verification URL".into());
            }
            self.url = Some(text.into());
        }
        if let Some(code) = text.strip_prefix("Code: ") {
            if code.len() != 9
                || code.as_bytes()[4] != b'-'
                || !code
                    .bytes()
                    .enumerate()
                    .all(|(i, b)| i == 4 || b.is_ascii_uppercase())
            {
                return Err("Invalid T3 device code".into());
            }
            self.code = Some(code.into());
        }
        Ok(())
    }
}
pub(crate) fn valid(workspace: &str, action: &str, owner: &str) -> bool {
    crate::workspace::validate_name(workspace).is_ok()
        && matches!(action, "start" | "poll" | "cancel")
        && owner.len() == 64
        && owner.bytes().all(|b| b.is_ascii_hexdigit())
}
pub(crate) fn request(workspace: &str, action: &str, owner: &str) -> Result<Value, String> {
    if !valid(workspace, action, owner) {
        return Err("invalid T3 login request".into());
    }
    if action == "start"
        && !std::process::Command::new("/usr/bin/systemctl")
            .args(["start", "vegetableos-t3-login.service"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    {
        return Err("T3 login service unavailable".into());
    }
    if action != "start" && !Path::new(SOCKET).exists() {
        return Ok(json!({"state":"idle"}));
    }
    let mut socket = None;
    for _ in 0..20 {
        if let Ok(s) = UnixStream::connect(SOCKET) {
            socket = Some(s);
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let mut socket = socket.ok_or("T3 login unavailable")?;
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|_| "T3 login unavailable")?;
    socket
        .write_all(format!("{workspace} {action} {owner}").as_bytes())
        .map_err(|_| "T3 login unavailable")?;
    socket
        .shutdown(std::net::Shutdown::Write)
        .map_err(|_| "T3 login unavailable")?;
    let mut bytes = Vec::new();
    socket
        .take(8192)
        .read_to_end(&mut bytes)
        .map_err(|_| "T3 login unavailable")?;
    serde_json::from_slice(&bytes).map_err(|_| "T3 login unavailable".into())
}
fn action(
    logins: &mut BTreeMap<String, Arc<Mutex<Login>>>,
    workspace: &str,
    action: &str,
    owner: &str,
) -> Value {
    if !logins.contains_key(workspace) && action != "start" {
        return json!({"state":"idle"});
    }
    // Bounded in-memory workspace records. Terminal records are evictable, active ones are not.
    if logins.len() >= 32 {
        logins.retain(|_, s| s.lock().is_ok_and(|s| s.deadline.is_some()));
    }
    if logins.len() >= 32 && !logins.contains_key(workspace) {
        return json!({"error":"T3 login busy"});
    }
    let login = logins.entry(workspace.into()).or_default().clone();
    let mut state = login
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if action == "start" {
        if state.deadline.is_some() {
            return json!({"error":"T3 login already running"});
        }
        *state = Login {
            owner: owner.into(),
            state: "waiting",
            deadline: Some(Instant::now() + TTL),
            ..Login::default()
        };
        let cancel = state.cancel.clone();
        let workspace = workspace.to_owned();
        let worker = login.clone();
        std::thread::spawn(move || {
            let result = crate::workspace_access::managed_t3(&workspace, &cancel, |line| {
                let mut s = worker.lock().map_err(|_| "T3 login unavailable")?;
                if cancel.load(Ordering::Relaxed) {
                    return Err("cancelled".into());
                }
                s.output(line)
            });
            let mut s = worker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let terminal = if s.state == "cancelling" {
                "idle"
            } else if s.deadline.is_some_and(|d| Instant::now() >= d) {
                "expired"
            } else if result.is_ok() {
                "connected"
            } else {
                "failed"
            };
            s.reason = if terminal == "expired" {
                Some("T3 sign-in timed out after 10 minutes".into())
            } else {
                result.err()
            };
            s.clear(terminal);
            s.deadline = None;
        });
    }
    state.view(owner, action == "cancel")
}
pub(crate) fn serve() -> Result<(), String> {
    let _ = std::fs::remove_file(SOCKET);
    let listener = UnixListener::bind(SOCKET).map_err(|e| e.to_string())?;
    std::fs::set_permissions(SOCKET, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    let mut logins = BTreeMap::new();
    for mut stream in listener.incoming().flatten() {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut bytes = String::new();
        let _ = Read::by_ref(&mut stream)
            .take(1024)
            .read_to_string(&mut bytes);
        let words: Vec<_> = bytes.split_whitespace().collect();
        let response = if let [workspace, verb, owner] = words.as_slice()
            && valid(workspace, verb, owner)
        {
            action(&mut logins, workspace, verb, owner)
        } else {
            json!({"error":"invalid T3 login request"})
        };
        let _ = stream.write_all(response.to_string().as_bytes());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_active_login_per_workspace_until_worker_finishes_cancellation() {
        let state = Arc::new(Mutex::new(Login {
            owner: "a".repeat(64),
            state: "waiting",
            deadline: Some(Instant::now() + TTL),
            ..Login::default()
        }));
        let mut logins = BTreeMap::from([("demo".into(), state.clone())]);
        assert!(
            action(&mut logins, "demo", "start", &"a".repeat(64))
                .get("error")
                .is_some()
        );
        assert_eq!(
            action(&mut logins, "demo", "poll", &"b".repeat(64))["state"],
            "idle"
        );
        action(&mut logins, "demo", "cancel", &"b".repeat(64));
        assert!(!state.lock().unwrap().cancel.load(Ordering::Relaxed));
        action(&mut logins, "demo", "cancel", &"a".repeat(64));
        assert!(
            action(&mut logins, "demo", "start", &"a".repeat(64))
                .get("error")
                .is_some()
        );
    }
    #[test]
    fn parser_and_session_boundaries() {
        let mut s = Login {
            owner: "owner".into(),
            state: "waiting",
            deadline: Some(Instant::now() + TTL),
            ..Login::default()
        };
        s.output("  https://clerk.t3.codes/device?user_code=BCDF-GHJK\n")
            .unwrap();
        s.output("Code: BCDF-GHJK\n").unwrap();
        assert_eq!(s.view("owner", false)["code"], "BCDF-GHJK");
        // Live T3 0.1.6 output on 2026-11-06 (login output unchanged through 0.1.11) names Clerk's account portal.
        s.output("  https://accounts.t3.codes/device?user_code=BCDF-GHJK\n")
            .unwrap();
        assert_eq!(
            s.view("owner", false)["url"],
            "https://accounts.t3.codes/device?user_code=BCDF-GHJK"
        );
        assert_eq!(s.view("other", true), json!({"state":"idle"}));
        assert!(!s.cancel.load(Ordering::Relaxed));
        for bad in [
            "https://clerk.t3.codes.evil/device",
            "https://clerk.t3.codes@evil/device",
            "http://clerk.t3.codes/device",
            "https://accounts.t3.codes.evil/device",
            "https://accounts.t3.codes@evil/device",
            "https://accounts.t3.codes:8443/device",
            "https://evil.accounts.t3.codes/device",
            "Code: <script>",
            "Code: AAAA-1234",
        ] {
            assert!(s.output(bad).is_err(), "{bad}");
        }
        assert!(
            s.output(&format!("https://clerk.t3.codes/{}", "x".repeat(2048)))
                .is_err()
        );
        s.view("owner", true);
        assert!(s.cancel.load(Ordering::Relaxed));
        assert!(s.code.is_none());
        s.deadline = Instant::now().checked_sub(Duration::from_secs(1));
        assert_eq!(s.view("owner", false)["state"], "expired");
        assert!(valid("demo", "start", &"a".repeat(64)));
        assert!(!valid("demo", "exec", &"a".repeat(64)));
    }
}

#[test]
fn failure_reason_is_visible_only_to_initiating_owner() {
    let mut login = Login {
        owner: "owner".into(),
        state: "failed",
        reason: Some("T3 runtime download failed".into()),
        ..Login::default()
    };
    assert_eq!(
        login.view("owner", false)["reason"],
        "T3 runtime download failed"
    );
    assert_eq!(login.view("other", false), json!({"state":"idle"}));
}
