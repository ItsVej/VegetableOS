//! Ephemeral device codes: never Debug, ledger, files, command arguments or diagnostics.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
const SOCKET: &str = "/run/vegetableos/model-login.sock";
const TTL: Duration = Duration::from_secs(240);
#[derive(Default)]
struct Login {
    generation: u64,
    owner: String,
    state: &'static str,
    code: Option<String>,
    deadline: Option<Instant>,
    child: Option<Child>,
}
impl Login {
    fn clear(&mut self, state: &'static str) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.code = None;
        self.state = state;
        self.deadline = None;
    }
    fn expire(&mut self) {
        if self.deadline.is_some_and(|d| Instant::now() >= d) {
            self.clear("expired");
        }
    }
    fn response(&mut self, owner: &str, cancel: bool) -> Value {
        self.expire();
        if self.owner != owner {
            return json!({"state":"idle"});
        }
        if cancel {
            self.clear("idle");
        }
        self.view()
    }
    fn view(&self) -> Value {
        if self.state == "waiting" && self.code.is_some() {
            json!({"state":"waiting","url":"https://auth.openai.com/codex/device","code":self.code,"expires_in":self.deadline.map_or(0, |d| d.saturating_duration_since(Instant::now()).as_secs()),"expires_at":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d|d.as_secs()).saturating_add(self.deadline.map_or(0, |d|d.saturating_duration_since(Instant::now()).as_secs()))})
        } else {
            json!({"state":if self.state.is_empty(){"idle"}else{self.state}})
        }
    }
}
pub(crate) fn valid(action: &str, owner: &str) -> bool {
    matches!(action, "start" | "poll" | "cancel" | "list" | "remove")
        && owner.len() == 64
        && owner.bytes().all(|b| b.is_ascii_hexdigit())
}
pub(crate) fn request(action: &str, owner: &str) -> Result<Value, String> {
    if !valid(action, owner) {
        return Err("invalid login request".into());
    }
    if !Command::new("/usr/bin/systemctl")
        .args(["start", "vegetableos-model-login.service"])
        .status()
        .is_ok_and(|s| s.success())
    {
        return Err("login service unavailable".into());
    }
    let mut connection = None;
    for _ in 0..20 {
        if let Ok(socket) = UnixStream::connect(SOCKET) {
            connection = Some(socket);
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let mut socket = connection.ok_or("login service unavailable")?;
    socket
        .set_read_timeout(Some(Duration::from_secs(if action == "remove" {
            60
        } else {
            5
        })))
        .map_err(|_| "login unavailable")?;
    socket
        .write_all(format!("{action} {owner}").as_bytes())
        .map_err(|_| "login unavailable")?;
    socket
        .shutdown(std::net::Shutdown::Write)
        .map_err(|_| "login unavailable")?;
    let mut bytes = Vec::new();
    socket
        .take(65536)
        .read_to_end(&mut bytes)
        .map_err(|_| "login unavailable")?;
    serde_json::from_slice(&bytes).map_err(|_| "login unavailable".into())
}
fn device_code(text: &str) -> Option<&str> {
    let code = text.trim().strip_prefix("Codex device code: ")?;
    (!code.is_empty()
        && code.len() <= 32
        && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    .then_some(code)
}
fn helper(mode: &str) -> bool {
    Command::new("/usr/bin/timeout")
        .args(["15", "/usr/sbin/veg-model-login", mode])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
fn start(login: Arc<Mutex<Login>>, owner: &str) -> Result<(), ()> {
    let mut state = login.lock().map_err(|_| ())?;
    state.expire();
    if state.deadline.is_some() {
        return Err(());
    }
    // Cross-process lock also excludes the owner's console helper.
    let lock = std::fs::File::create("/run/vegetableos/model-login.lock").map_err(|_| ())?;
    lock.try_lock().map_err(|_| ())?;
    state.generation += 1;
    let generation = state.generation;
    state.owner = owner.into();
    state.state = "waiting";
    state.code = None;
    state.deadline = Some(Instant::now() + TTL);
    drop(state);
    std::thread::spawn(move || {
        let _lock = lock;
        // Helpers never hold the state mutex; start acknowledges before preparation.
        if !helper("prepare") {
            let mut state = login
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if state.generation == generation && state.deadline.is_some() {
                state.clear("failed");
            }
            return;
        }
        let mut state = login
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.expire();
        if state.generation != generation || state.deadline.is_none() {
            return;
        }
        let child = Command::new("/usr/libexec/cli-proxy-api")
            .args([
                "--config",
                "/var/lib/vegetableos/cliproxyapi/config.json",
                "--codex-device-login",
                "--no-browser",
            ])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", "/var/lib/vegetableos/cliproxyapi")
            .current_dir("/var/lib/vegetableos/cliproxyapi")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = child else {
            state.clear("failed");
            return;
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            state.clear("failed");
            return;
        };
        state.child = Some(child);
        drop(state);
        worker(&login, generation, stdout, || helper("finish"));
    });
    Ok(())
}
fn worker(
    login: &Arc<Mutex<Login>>,
    generation: u64,
    stdout: impl Read,
    finish: impl FnOnce() -> bool,
) {
    let mut success = false;
    // Bounded line reader: discard unexpected output, including all upstream errors.
    let mut reader = BufReader::new(stdout);
    loop {
        let mut line = Vec::new();
        let read = reader.by_ref().take(4097).read_until(b'\n', &mut line);
        if !matches!(read,Ok(n) if n>0 && n<=4096) {
            break;
        }
        let text = String::from_utf8_lossy(&line);
        if text.trim() == "Codex device authentication successful!" {
            success = true;
        }
        if let Some(code) = device_code(&text) {
            let mut s = login
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            s.expire();
            if s.generation == generation && s.deadline.is_some() {
                s.code = Some(code.into());
            }
        }
    }
    // EOF can precede process exit. Poll until exit or the monotonic deadline,
    // releasing the mutex between polls so cancellation and expiry remain responsive.
    let exited = loop {
        let mut s = login
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.expire();
        if s.generation != generation || s.deadline.is_none() {
            return;
        }
        match s.child.as_mut().map(Child::try_wait) {
            Some(Ok(Some(status))) => break status.success(),
            Some(Ok(None)) => {}
            _ => break false,
        }
        drop(s);
        std::thread::sleep(Duration::from_millis(10));
    };
    let finished = success && exited && finish();
    let mut s = login
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    s.expire();
    if s.generation == generation && s.deadline.is_some() {
        s.clear(if finished { "verified" } else { "failed" });
    }
}
fn account_request(login: &Mutex<Login>, path: &str, run: impl FnOnce() -> Value) -> Value {
    let mut s = login
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    s.expire();
    if s.deadline.is_none()
        && let Ok(lock) = std::fs::File::create(path)
        && lock.try_lock().is_ok()
    {
        return run();
    }
    json!({"error":"login busy or unavailable"})
}
fn account_action(action: &str) -> Value {
    let result = Command::new("/usr/bin/timeout")
        .args([
            if action == "remove" { "45" } else { "4" },
            "/usr/libexec/vegetableos-model-accounts",
            action,
        ])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stderr(Stdio::null())
        .output();
    match result {
        Ok(output) if output.status.success() && output.stdout.len() <= 65536 => {
            serde_json::from_slice(&output.stdout)
                .unwrap_or_else(|_| json!({"error":"account operation unavailable"}))
        }
        _ => json!({"error":"account operation unavailable"}),
    }
}
pub(crate) fn serve() -> Result<(), String> {
    let _ = std::fs::remove_file(SOCKET);
    let listener = UnixListener::bind(SOCKET).map_err(|_| "login socket unavailable")?;
    std::fs::set_permissions(SOCKET, std::fs::Permissions::from_mode(0o600))
        .map_err(|_| "login socket unavailable")?;
    let login = Arc::new(Mutex::new(Login::default()));
    let timer = login.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            timer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .expire();
        }
    });
    for mut stream in listener.incoming().flatten() {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut bytes = String::new();
        let _ = Read::by_ref(&mut stream)
            .take(256)
            .read_to_string(&mut bytes);
        let words: Vec<_> = bytes.split_whitespace().collect();
        let response = if let [action, owner] = words.as_slice()
            && valid(action, owner)
        {
            if matches!(*action, "list" | "remove") {
                account_request(&login, "/run/vegetableos/model-login.lock", || {
                    account_action(action)
                })
            } else if *action == "start" && start(login.clone(), owner).is_err() {
                json!({"error":"login busy or unavailable"})
            } else {
                let mut s = login
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                s.response(owner, *action == "cancel")
            }
        } else {
            json!({"error":"invalid login request"})
        };
        let _ = stream.write_all(response.to_string().as_bytes());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expiry_cancel_and_closed_input() {
        let mut s = Login {
            state: "waiting",
            code: Some("SECRET-CODE".into()),
            deadline: Instant::now().checked_sub(Duration::from_secs(1)),
            ..Login::default()
        };
        s.expire();
        assert_eq!(s.view(), json!({"state":"expired"}));
        assert!(s.code.is_none());
        s.code = Some("SECRET-CODE".into());
        s.clear("idle");
        assert!(!s.view().to_string().contains("SECRET"));
        assert!(valid("poll", &"a".repeat(64)));
        assert!(!valid("exec", &"a".repeat(64)));
    }
}
#[test]
fn concurrency_session_scope_and_untrusted_output() {
    let login = Arc::new(Mutex::new(Login {
        owner: "owner".into(),
        state: "waiting",
        code: Some("SYNTHETIC-CODE".into()),
        deadline: Some(Instant::now() + TTL),
        ..Login::default()
    }));
    assert!(start(login.clone(), "other").is_err());
    let mut s = login
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(s.response("other", true), json!({"state":"idle"}));
    assert!(s.response("owner", false)["code"].is_string());
    assert_eq!(s.response("owner", true), json!({"state":"idle"}));
    assert!(s.code.is_none());
    assert_eq!(device_code("Codex device code: TEST-123"), Some("TEST-123"));
    assert_eq!(device_code("error: TEST-123"), None);
    assert_eq!(device_code("Codex device code: bad/code"), None);
    assert_eq!(
        device_code(&format!("Codex device code: {}", "a".repeat(33))),
        None
    );
}

#[test]
fn fake_children_require_success_exit_and_finish_and_ignore_stale_generation() {
    for (script, finish_ok, generation, expected, calls) in [
        (
            "printf 'Codex device authentication successful!\\n'; exec 1>&-; sleep 0.05",
            true,
            1,
            "verified",
            1,
        ),
        (
            "printf 'Codex device authentication successful!\\n'; exit 1",
            true,
            1,
            "failed",
            0,
        ),
        ("exit 0", true, 1, "failed", 0),
        (
            "printf 'Codex device authentication successful!\\n'",
            false,
            1,
            "failed",
            1,
        ),
        (
            "printf 'Codex device authentication successful!\\n'",
            true,
            0,
            "waiting",
            0,
        ),
    ] {
        let mut child = Command::new("/bin/sh")
            .args(["-c", script])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let login = Arc::new(Mutex::new(Login {
            generation: 1,
            state: "waiting",
            deadline: Some(Instant::now() + Duration::from_secs(2)),
            child: Some(child),
            ..Login::default()
        }));
        let count = std::cell::Cell::new(0);
        worker(&login, generation, stdout, || {
            count.set(count.get() + 1);
            finish_ok
        });
        let mut state = login.lock().unwrap();
        assert_eq!(state.state, expected);
        assert_eq!(count.get(), calls);
        state.clear("idle");
    }
}
#[test]
fn expiry_kills_and_reaps_fake_child() {
    let mut child = Command::new("/bin/sh")
        .args(["-c", "exec 1>&-; exec sleep 30"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id();
    let stdout = child.stdout.take().unwrap();
    let login = Arc::new(Mutex::new(Login {
        generation: 1,
        state: "waiting",
        deadline: Some(Instant::now() + Duration::from_millis(30)),
        child: Some(child),
        ..Login::default()
    }));
    worker(&login, 1, stdout, || panic!("finish after expiry"));
    assert_eq!(login.lock().unwrap().state, "expired");
    assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
}

#[test]
fn account_operations_share_login_and_console_lock() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lock");
    let path = path.to_str().unwrap();
    let login = Mutex::new(Login::default());
    let lock = std::fs::File::create(path).unwrap();
    lock.try_lock().unwrap();
    assert!(
        account_request(&login, path, || panic!("console lock ignored"))
            .get("error")
            .is_some()
    );
    drop(lock);
    login.lock().unwrap().deadline = Some(Instant::now() + TTL);
    assert!(
        account_request(&login, path, || panic!("device login ignored"))
            .get("error")
            .is_some()
    );
    login.lock().unwrap().clear("idle");
    assert_eq!(
        account_request(&login, path, || json!({"ok":true})),
        json!({"ok":true})
    );
}
