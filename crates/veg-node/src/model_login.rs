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
    url: Option<String>,
    provider: String,
    callback_state: Option<String>,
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
        self.url = None;
        self.callback_state = None;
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
        if self.state == "waiting" {
            json!({"state":"waiting","provider":self.provider,"url":self.url,"code":self.code,"callback":self.callback_state.is_some(),"expires_in":self.deadline.map_or(0, |d| d.saturating_duration_since(Instant::now()).as_secs())})
        } else {
            json!({"state":if self.state.is_empty(){"idle"}else{self.state}})
        }
    }
}
fn provider_key(action: &str) -> Option<(&str, &str)> {
    let (provider, key) = action.strip_prefix("key:")?.split_once(':')?;
    (["opencode", "opencode-go"].contains(&provider)
        && key.len() <= 4096
        && key.bytes().all(|b| b.is_ascii_graphic()))
    .then_some((provider, key))
}
fn routing_action(action: &str) -> Option<Vec<&str>> {
    let fields: Vec<_> = action.split(':').collect();
    (fields.len() == 5
        && fields[0] == "routing"
        && ["0", "1"].contains(&fields[1])
        && ["0", "1"].contains(&fields[2])
        && fields[3]
            .parse::<u16>()
            .is_ok_and(|n| (1..=1440).contains(&n))
        && ["quota", "any"].contains(&fields[4]))
    .then_some(fields)
}
fn account_operation(action: &str) -> bool {
    matches!(action, "list" | "remove")
        || provider_key(action).is_some()
        || routing_action(action).is_some()
}
pub(crate) fn valid(action: &str, owner: &str) -> bool {
    (routing_action(action).is_some()
        || provider_key(action).is_some()
        || matches!(action, "start" | "poll" | "cancel" | "list" | "remove")
        || action
            .strip_prefix("start:")
            .is_some_and(|p| flag(p).is_some())
        || action
            .strip_prefix("callback:")
            .is_some_and(|u| u.len() <= 4096 && u.bytes().all(|b| b.is_ascii_graphic())))
        && owner.len() == 64
        && owner.bytes().all(|b| b.is_ascii_hexdigit())
}
pub(crate) fn request(action: &str, owner: &str) -> Result<Value, String> {
    if std::fs::read_to_string("/etc/vegetableos/role").map_or(true, |role| role.trim() != "hub") {
        return Err("provider accounts are managed on the hub".into());
    }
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
        .set_read_timeout(Some(Duration::from_secs(if account_operation(action) {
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
fn flag(provider: &str) -> Option<&'static str> {
    match provider {
        "codex" => Some("--codex-device-login"),
        "claude" => Some("--claude-login"),
        "antigravity" => Some("--antigravity-login"),
        "kimi" => Some("--kimi-login"),
        "kimi-ai" => Some("--kimi-ai-login"),
        "xai" => Some("--xai-login"),
        "meta" => Some("--meta-login"),
        _ => None,
    }
}
fn login_url(provider: &str, text: &str) -> bool {
    let prefix = match provider {
        "codex" => "https://auth.openai.com/",
        "claude" => "https://claude.ai/oauth/authorize?",
        "antigravity" => "https://accounts.google.com/o/oauth2/v2/auth?",
        "kimi" => "https://auth.kimi.com/",
        "kimi-ai" => "https://auth.kimi.ai/",
        "xai" => "https://accounts.x.ai/",
        "meta" => "https://auth.meta.com/",
        _ => return false,
    };
    text.len() <= 4096 && text.starts_with(prefix) && text.bytes().all(|b| b.is_ascii_graphic())
}
fn query<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    let (_, q) = url.split_once('?')?;
    let mut matches = q
        .split('&')
        .filter_map(|v| v.split_once('='))
        .filter(|(k, _)| *k == key);
    let value = matches.next()?.1;
    (!value.is_empty() && matches.next().is_none()).then_some(value)
}
fn callback(s: &mut Login, owner: &str, url: &str) -> Result<(), ()> {
    s.expire();
    let path = if s.provider == "antigravity" {
        "oauth-callback"
    } else {
        "callback"
    };
    let prefix = format!("http://localhost:54545/{path}?");
    if s.callback_state.is_none()
        || s.owner != owner
        || s.deadline.is_none()
        || !url.starts_with(&prefix)
        || url.contains('#')
        || query(url, "state") != s.callback_state.as_deref()
        || query(url, "code").is_none()
        || url.split_once('?').is_none_or(|(_, q)| {
            q.split('&').any(|v| {
                // Google appends consent metadata. These fields do not authorize anything;
                // owner, exact callback origin/path, nonce and single-use code stay bound.
                !(v.starts_with("code=")
                    || v.starts_with("state=")
                    || s.provider == "antigravity"
                        && ["scope=", "authuser=", "prompt=", "hd=", "iss="]
                            .iter()
                            .any(|key| v.starts_with(key)))
            })
        })
    {
        return Err(());
    }
    s.child
        .as_mut()
        .and_then(|c| c.stdin.as_mut())
        .ok_or(())?
        .write_all(format!("{url}\n").as_bytes())
        .map_err(|_| ())?;
    s.callback_state = None;
    Ok(())
}
fn start(login: Arc<Mutex<Login>>, owner: &str) -> Result<(), ()> {
    start_provider(login, owner, "codex")
}
fn start_provider(login: Arc<Mutex<Login>>, owner: &str, provider: &str) -> Result<(), ()> {
    let provider_flag = flag(provider).ok_or(())?;
    let mut state = login.lock().map_err(|_| ())?;
    state.expire();
    if state.deadline.is_some() {
        return Err(());
    }
    // Cross-process lock also excludes the owner's console helper.
    let lock =
        crate::workspace::lock_file(std::path::Path::new("/run/vegetableos/model-login.lock"))
            .map_err(|_| ())?;
    state.generation += 1;
    let generation = state.generation;
    state.owner = owner.into();
    state.state = "waiting";
    state.code = None;
    state.url = None;
    state.provider = provider.into();
    state.callback_state = None;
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
                provider_flag,
                "--oauth-callback-port",
                "54545",
                "--no-browser",
            ])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", "/var/lib/vegetableos/cliproxyapi")
            .current_dir("/var/lib/vegetableos/cliproxyapi")
            .stdin(Stdio::piped())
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
        if [
            "Codex device authentication successful!",
            "Claude authentication successful",
            "Antigravity authentication successful",
            "Antigravity authentication successful!",
            "xAI authentication successful",
            "Meta authentication successful",
            "Kimi authentication successful!",
            "Kimi.ai authentication successful!",
            // The pinned CLI's manual prompt has no newline; piped input is not echoed.
            "Paste the Claude callback URL (or press Enter to keep waiting): Claude authentication successful",
            "Paste the antigravity callback URL (or press Enter to keep waiting): Antigravity authentication successful",
        ]
        .contains(&text.trim())
        {
            success = true;
        }
        let mut s = login
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.expire();
        if s.generation != generation || s.deadline.is_none() {
            continue;
        }
        let trimmed = text.trim();
        if login_url(&s.provider, trimmed) {
            s.url = Some(trimmed.into());
            if ["claude", "antigravity"].contains(&s.provider.as_str()) {
                s.callback_state = query(trimmed, "state").map(str::to_owned);
            }
        }
        let code = device_code(&text)
            .or_else(|| trimmed.strip_prefix("User code: "))
            .or_else(|| trimmed.strip_prefix("Then enter this code: "));
        if let Some(code) = code
            && !code.is_empty()
            && code.len() <= 32
            && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            s.code = Some(code.into());
            if s.provider == "codex" {
                s.url = Some("https://auth.openai.com/codex/device".into());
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
        && let Ok(_lock) = crate::workspace::lock_file(std::path::Path::new(path))
    {
        return run();
    }
    json!({"error":"login busy or unavailable"})
}
fn account_action(action: &str) -> Value {
    if let Some(fields) = routing_action(action) {
        return Command::new("/usr/bin/timeout")
            .arg("25")
            .arg("/usr/libexec/vegetableos-model-accounts")
            .args(fields)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success() && o.stdout.len() <= 65536)
            .and_then(|o| serde_json::from_slice(&o.stdout).ok())
            .unwrap_or_else(|| json!({"error":"routing update unavailable"}));
    }

    if let Some((provider, key)) = provider_key(action) {
        if !helper("prepare") {
            return json!({"error":"OpenCode configuration unavailable"});
        }
        let result = (|| {
            let mut child = Command::new("/usr/bin/timeout")
                .args(["25", "/usr/libexec/vegetableos-model-accounts", "key"])
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            child
                .stdin
                .take()?
                .write_all(
                    json!({"provider":provider,"api_key":key})
                        .to_string()
                        .as_bytes(),
                )
                .ok()?;
            let output = child.wait_with_output().ok()?;
            if !output.status.success() || output.stdout.len() > 65536 {
                return None;
            }
            serde_json::from_slice(&output.stdout).ok()
        })();
        return result.unwrap_or_else(|| json!({"error":"OpenCode configuration unavailable"}));
    }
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
            .take(8192)
            .read_to_string(&mut bytes);
        let words: Vec<_> = bytes.split_whitespace().collect();
        let response = if let [action, owner] = words.as_slice()
            && valid(action, owner)
        {
            if account_operation(action) {
                account_request(&login, "/run/vegetableos/model-login.lock", || {
                    account_action(action)
                })
            } else if let Some(url) = action.strip_prefix("callback:") {
                let mut s = login
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if callback(&mut s, owner, url).is_ok() {
                    s.view()
                } else {
                    json!({"error":"callback refused"})
                }
            } else if (*action == "start" && start(login.clone(), owner).is_err())
                || (action.starts_with("start:")
                    && start_provider(login.clone(), owner, action.trim_start_matches("start:"))
                        .is_err())
            {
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
            "printf 'Paste the Claude callback URL (or press Enter to keep waiting): Antigravity authentication successful\\n'",
            true,
            1,
            "failed",
            0,
        ),
        (
            "printf 'Not Claude authentication successful\\n'",
            true,
            1,
            "failed",
            0,
        ),
        (
            "printf 'Paste the Claude callback URL (or press Enter to keep waiting): Codex device authentication successful!\\n'",
            true,
            1,
            "failed",
            0,
        ),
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
    let lock = crate::workspace::lock_file(std::path::Path::new(path)).unwrap();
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

#[test]
fn provider_flags_urls_and_callbacks_are_closed_and_session_bound() {
    assert!(flag("claude").is_some());
    assert!(flag("gemini").is_none());
    assert!(login_url(
        "claude",
        "https://claude.ai/oauth/authorize?state=nonce"
    ));
    assert!(!login_url(
        "claude",
        "https://claude.ai.evil/oauth/authorize?state=nonce"
    ));
    assert!(!login_url(
        "claude",
        "https://claude.ai@evil/oauth/authorize?state=nonce"
    ));
    let mut s = Login {
        owner: "owner".into(),
        provider: "claude".into(),
        callback_state: Some("nonce".into()),
        deadline: Some(Instant::now() + TTL),
        ..Login::default()
    };
    for url in [
        "http://evil/callback?code=x&state=nonce",
        "http://localhost:54545/callback?code=x&state=other",
        "http://localhost:54545/callback?code=x&state=nonce&state=nonce",
        "http://localhost:54545/callback?code=x&state=nonce#fragment",
    ] {
        assert!(callback(&mut s, "owner", url).is_err());
    }
    assert!(
        callback(
            &mut s,
            "other",
            "http://localhost:54545/callback?code=x&state=nonce"
        )
        .is_err()
    );
    assert!(s.callback_state.is_some());
}

#[test]
fn callback_prompts_deliver_stdin_once_and_verify_success() {
    for (provider, path, prompt, marker) in [
        ("claude", "callback", "", "Claude authentication successful"),
        (
            "claude",
            "callback",
            "Paste the Claude callback URL (or press Enter to keep waiting): ",
            "Claude authentication successful",
        ),
        (
            "antigravity",
            "oauth-callback",
            "",
            "Antigravity authentication successful",
        ),
        (
            "antigravity",
            "oauth-callback",
            "Paste the antigravity callback URL (or press Enter to keep waiting): ",
            "Antigravity authentication successful",
        ),
        (
            "antigravity",
            "oauth-callback",
            "",
            "Antigravity authentication successful!",
        ),
    ] {
        for extra in [
            "",
            "&scope=openid%20email&authuser=0&prompt=consent&hd=example.com&iss=https://accounts.google.com",
        ] {
            if provider != "antigravity" && !extra.is_empty() {
                continue;
            }
            let url = format!("http://localhost:54545/{path}?code=fixture&state=nonce{extra}");
            let mut child = Command::new("/bin/sh")
            .args([
                "-c",
                r#"printf '%s' "$1"; read -r url; [ "$url" = "$2" ] || exit 1; printf '%s\n' "$3""#,
                "fixture",
                prompt,
                &url,
                marker,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
            let stdout = child.stdout.take().unwrap();
            let login = Arc::new(Mutex::new(Login {
                owner: "owner".into(),
                provider: provider.into(),
                state: "waiting",
                generation: 1,
                callback_state: Some("nonce".into()),
                deadline: Some(Instant::now() + TTL),
                child: Some(child),
                ..Login::default()
            }));
            {
                let mut state = login.lock().unwrap();
                for invalid in [
                    format!("{url}&state=nonce"),
                    format!("{url}&code=duplicate"),
                    format!("{url}#fragment"),
                    format!("{url}&redirect_uri=http://evil"),
                    url.replace("state=nonce", "state=other"),
                    url.replace("localhost:54545", "localhost:54546"),
                    url.replace("localhost:54545", "evil:54545"),
                    url.replace(&format!("/{path}?"), "/other?"),
                ] {
                    assert!(callback(&mut state, "owner", &invalid).is_err());
                }
                assert!(callback(&mut state, "other-owner", &url).is_err());
                if provider == "claude" {
                    assert!(callback(&mut state, "owner", &format!("{url}&scope=email")).is_err());
                }
                assert!(state.callback_state.is_some());
                callback(&mut state, "owner", &url).unwrap();
                assert!(callback(&mut state, "owner", &url).is_err());
            }
            worker(&login, 1, stdout, || true);
            assert_eq!(
                login.lock().unwrap().state,
                "verified",
                "{provider}: {prompt}"
            );
        }
    }
}

#[test]
fn routing_actions_are_closed_and_owner_scoped() {
    let owner = "a".repeat(64);
    for action in ["routing:1:1:60:quota", "routing:0:0:1440:any"] {
        assert!(valid(action, &owner));
        assert!(account_operation(action));
    }
    for action in [
        "routing:1:1:0:quota",
        "routing:1:1:1441:quota",
        "routing:true:1:60:any",
        "routing:1:1:60:any:extra",
        "routing:1:1:60:evil",
    ] {
        assert!(!valid(action, &owner));
    }
    assert!(!valid("routing:1:1:60:quota", "guest"));
}
