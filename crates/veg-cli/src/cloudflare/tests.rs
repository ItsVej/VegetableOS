#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::fs::PermissionsExt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
fn test_directory() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    dir
}
const TOKEN: &str = "FAKE-setup-token-NEVER-REAL";
const FLEET: &str = "00000000-0000-0000-0000-000000000020";
const ACCOUNT: &str = "00000000000000000000000000000000";
#[derive(Default, Clone, PartialEq, Debug)]
#[allow(clippy::struct_excessive_bools)] // Independent injected server faults.
struct State {
    objects: BTreeMap<String, Value>,
    serial: u64,
    trace: Vec<String>,
    fail: usize,
    mfa_reject: bool,
    org_mfa: Option<Value>,
    org_team: Option<String>,
    zone_name: Option<String>,
    app_put_alias: bool,
    shape: u8,
    attached_extra: bool,
    attached_empty: bool,
    missing_app_count: bool,
    reject_retirement: bool,
    redirect_failures: usize,
    redirect_disconnects: usize,
    redirect_bad: bool,
    redirect_location: Option<String>,
    fail_cleanup: bool,
    lose_created_response: bool,
    lose_retirement_response: bool,
    concurrent_output: Option<PathBuf>,
    drop_mfa: bool,
    forbidden: String,
    verify: Option<Value>,
    secrets: Vec<String>,
}
struct Mock {
    base: String,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    task: Option<thread::JoinHandle<()>>,
}
impl Mock {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        // Other local processes may probe loopback ports. A per-mock path prefix
        // lets the mock ignore them instead of failing on a foreign request.
        let prefix = format!(
            "/mock-{}",
            veg_common::identity::random_hex(8).unwrap().as_str()
        );
        let base = format!("http://{}{prefix}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(State::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let server_state = state.clone();
        let server_stop = stop.clone();
        let task = thread::spawn(move || {
            for stream in listener.incoming() {
                if server_stop.load(Ordering::Relaxed) {
                    break;
                }
                respond(stream.unwrap(), &server_state, &prefix);
            }
        });
        Self {
            base,
            state,
            stop,
            task: Some(task),
        }
    }
    fn api(&self) -> api::Api<'_> {
        api::Api::local(TOKEN, &self.base)
    }
    fn trace(&self) -> Vec<String> {
        self.state.lock().unwrap().trace.clone()
    }
    fn objects(&self) -> BTreeMap<String, Value> {
        self.state.lock().unwrap().objects.clone()
    }
}
impl Drop for Mock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let address = self.base.strip_prefix("http://").unwrap();
        let _ = TcpStream::connect(address.split('/').next().unwrap());
        self.task.take().unwrap().join().unwrap();
    }
}
fn expiry(seconds: u64) -> String {
    let leap = |y: u16| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    let mut days = seconds / 86400;
    let mut year = 1970;
    while days >= if leap(year) { 366 } else { 365 } {
        days -= if leap(year) { 366 } else { 365 };
        year += 1;
    }
    let months = [
        31,
        if leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 0;
    while days >= months[month] {
        days -= months[month];
        month += 1;
    }
    format!(
        "{year:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        month + 1,
        days + 1,
        seconds % 86400 / 3600,
        seconds % 3600 / 60,
        seconds % 60
    )
}
fn shaped(mut value: Value, path: &str, s: &State) -> Value {
    if s.shape == 0 {
        return value;
    }
    if let Some(map) = value.as_object_mut() {
        map.insert("created_on".into(), json!("2026-10-01T00:00:00Z"));
        map.insert("modified_on".into(), json!("2026-10-01T00:00:00Z"));
        if let Some(mfa) = map.get_mut("mfa_config") {
            mfa["mfa_disabled"] = false.into();
            mfa["session_duration"] = "15m".into();
        }
        for key in ["exclude", "require"] {
            if map.get(key).is_some_and(|v| v == &json!([])) {
                map.remove(key);
            }
        }
        if path.contains("/policies/") && s.shape >= 2 {
            map.insert("reusable".into(), true.into());
            map.insert(
                "app_count".into(),
                json!(
                    s.objects
                        .values()
                        .filter(|v| v["policies"]
                            .as_array()
                            .is_some_and(|ps| ps.iter().any(|p| p["id"] == map["id"])))
                        .count()
                ),
            );
            if s.missing_app_count {
                map.remove("app_count");
            }
            map.insert("created_by".into(), json!("owner"));
            map.insert("updated_by".into(), json!("owner"));
        }
        // Shape 4 exposes a legacy reusable summary beside the app reference.
        // Only the individually fetched full policy reports authoritative usage.
        if s.shape == 4 && path.contains("/apps/") && path.contains("/policies/") {
            map.remove("app_count");
        }
        if path.contains("/apps/") && !path.contains("/policies/") {
            let mut policies: Vec<_> = if s.shape >= 2 {
                map.get("policies")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
            } else {
                s.objects
                    .iter()
                    .filter(|(key, _)| key.starts_with(&format!("{path}/policies/")))
                    .map(|(key, v)| shaped(v.clone(), key, s))
                    .collect()
            };
            if s.shape == 3 {
                for reference in &mut policies {
                    if let Some((key, full)) = s
                        .objects
                        .iter()
                        .find(|(k, v)| k.contains("/policies/") && v["id"] == reference["id"])
                    {
                        *reference = shaped(full.clone(), key, s);
                        reference.as_object_mut().unwrap().remove("app_count");
                    }
                }
            }
            if s.attached_extra {
                policies.push(json!({"id":"unrelated", "name":"Allow everyone"}));
            }
            if s.attached_empty {
                policies.clear();
            }
            map.insert("policies".into(), policies.into());
        }
    }
    value
}
#[allow(clippy::too_many_lines)]
fn respond(mut stream: TcpStream, state: &Mutex<State>, prefix: &str) {
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    let mut request = Vec::new();
    let mut buf = [0; 4096];
    // A connection that sends no complete request head (a foreign port probe or
    // an idle socket) is dropped; only prefixed client requests are checked below.
    let head_end = loop {
        let Ok(n) = stream.read(&mut buf) else {
            return;
        };
        if n == 0 {
            return;
        }
        request.extend_from_slice(&buf[..n]);
        if let Some(n) = request.windows(4).position(|b| b == b"\r\n\r\n") {
            break n + 4;
        }
    };
    let Ok(headers) = String::from_utf8(request[..head_end].to_vec()) else {
        return;
    };
    let mut parts = headers
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace();
    let (Some(method), Some(full)) = (parts.next(), parts.next()) else {
        return;
    };
    let Some(path) = full.split('?').next().unwrap().strip_prefix(prefix) else {
        // Not from the client under test (for example a local port probe).
        return;
    };
    let len = headers
        .lines()
        .find_map(|l| {
            l.to_ascii_lowercase()
                .strip_prefix("content-length:")
                .map(|v| v.trim().parse::<usize>().unwrap())
        })
        .unwrap_or(0);
    while request.len() < head_end + len {
        let n = stream.read(&mut buf).unwrap();
        // A client that closes before its whole body must not spin this loop.
        assert!(n > 0, "client closed before the request body ended");
        request.extend_from_slice(&buf[..n]);
    }
    let body: Value =
        serde_json::from_slice(&request[head_end..head_end + len]).unwrap_or(Value::Null);
    let mut s = state.lock().unwrap();
    s.trace.push(format!("{method} {path}"));
    if path.starts_with("/redirect/") {
        assert!(!headers.to_ascii_lowercase().contains("authorization:"));
        assert!(!headers.to_ascii_lowercase().contains("cookie:"));
    } else {
        assert!(headers.contains(&format!("Bearer {TOKEN}")));
    }
    if path.starts_with("/redirect/") && s.redirect_disconnects > 0 {
        s.redirect_disconnects -= 1;
        return;
    }
    let mut status = 200;
    let mut location = None;
    let result = if path.starts_with("/redirect/") && s.redirect_failures > 0 {
        s.redirect_failures -= 1;
        status = 503;
        Value::Null
    } else if s.fail == s.trace.len() || s.fail_cleanup && method == "DELETE" {
        status = 500;
        Value::Null
    } else if !s.forbidden.is_empty() && path.ends_with(&s.forbidden) {
        status = 403;
        Value::Null
    } else if path == "/user/tokens/verify" {
        s.verify.clone().unwrap_or_else(|| json!({"status":"active", "expires_on":expiry(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()+3600)}))
    } else if path == "/zones" {
        json!([{"id":"zone1","name":s.zone_name.as_deref().unwrap_or("example.invalid"),"account":{"id":ACCOUNT}}])
    } else if path.ends_with("/access/organizations") {
        json!({"auth_domain":s.org_team.as_deref().unwrap_or("fake-team.cloudflareaccess.com"), "mfa_config":s.org_mfa.clone().unwrap_or_else(|| json!({"session_duration":"15m","allowed_authenticators":["security_key","totp"]}))})
    } else if path.starts_with("/redirect/") {
        status = if s.redirect_bad { 200 } else { 302 };
        location = Some(s.redirect_location.clone().unwrap_or_else(|| {
            "https://fake-team.cloudflareaccess.com/cdn-cgi/access/login".to_string()
        }));
        if let Some(path) = &s.concurrent_output {
            fs::write(path, "concurrent work").unwrap();
        }
        Value::Null
    } else if s.mfa_reject && method == "POST" && path.ends_with("/policies") {
        status = 400;
        Value::Null
    } else {
        match method {
            "GET" => {
                if matches!(s.shape, 2 | 3) && path.ends_with("/policies") {
                    json!([])
                } else if path.contains("/access/policies/") {
                    s.objects
                        .values()
                        .find(|v| v["id"] == path.rsplit('/').next().unwrap())
                        .cloned()
                        .map_or(Value::Null, |v| shaped(v, path, &s))
                } else if s.app_put_alias && path.ends_with("/checkpoint-alias") {
                    s.objects
                        .values()
                        .find(|v| v["name"] == format!("vegetableos-{FLEET}-ui"))
                        .unwrap()
                        .clone()
                } else if let Some(value) = s.objects.get(path) {
                    shaped(value.clone(), path, &s)
                } else {
                    let name = full
                        .split_once("name=")
                        .map(|(_, v)| v.split('&').next().unwrap());
                    Value::Array(
                        s.objects
                            .iter()
                            .filter(|(key, v)| {
                                key.rsplit_once('/')
                                    .is_some_and(|(parent, _)| parent == path)
                                    && name.is_none_or(|name| v["name"] == name)
                            })
                            .map(|(key, v)| shaped(v.clone(), key, &s))
                            .collect(),
                    )
                }
            }
            "POST" => {
                s.serial += 1;
                let id = if path.ends_with("/cfd_tunnel") {
                    format!("00000000-0000-0000-0000-{:012}", s.serial)
                } else {
                    format!("object{}", s.serial)
                };
                let mut value = body.clone();
                if let Some(secret) = body["tunnel_secret"].as_str() {
                    s.secrets.push(secret.into());
                    value.as_object_mut().unwrap().remove("tunnel_secret");
                }
                value["id"] = id.clone().into();
                if path.ends_with("/apps") {
                    value["aud"] = "a".repeat(64).into();
                }
                if s.drop_mfa {
                    value.as_object_mut().unwrap().remove("mfa_config");
                }
                s.objects.insert(format!("{path}/{id}"), value.clone());
                if s.shape >= 2 && path.ends_with("/policies") {
                    let app = path.strip_suffix("/policies").unwrap();
                    s.objects.get_mut(app).unwrap()["policies"] = json!([{"id":id,"precedence":1}]);
                }
                value
            }
            "PUT" => {
                for key in [
                    "created_on",
                    "modified_on",
                    "created_at",
                    "updated_at",
                    "aud",
                    "reusable",
                    "app_count",
                    "created_by",
                    "updated_by",
                ] {
                    assert!(body.get(key).is_none(), "read-only restore field {key}");
                }
                let storage = if path.contains("/access/policies/") {
                    s.objects
                        .iter()
                        .find(|(_, v)| v["id"] == path.rsplit('/').next().unwrap())
                        .unwrap()
                        .0
                        .clone()
                } else {
                    path.into()
                };
                let mut value = body.clone();
                value["id"] = path.rsplit('/').next().unwrap().into();
                if path.contains("/apps/") && !path.contains("/policies/") {
                    value["aud"] = "a".repeat(64).into();
                }
                s.objects.insert(storage, value.clone());
                if s.app_put_alias && body["name"] == format!("vegetableos-{FLEET}-ui") {
                    value["id"] = "checkpoint-alias".into();
                }
                value
            }
            "DELETE" => {
                if s.reject_retirement && path.contains("/cfd_tunnel/") {
                    status = 400;
                } else {
                    s.objects.remove(path);
                }
                Value::Null
            }
            _ => panic!("unexpected method"),
        }
    };
    if s.lose_created_response && method == "POST" {
        status = 500;
        s.lose_created_response = false;
    }
    if s.lose_retirement_response && method == "DELETE" {
        status = 500;
        s.lose_retirement_response = false;
    }
    let payload=json!({"success": status < 400, "result":result, "errors":[{"message":format!("Do not echo {TOKEN}")}]}).to_string();
    let _ = write!(
        stream,
        "HTTP/1.1 {status} Mock\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n{payload}",
        payload.len(),
        location.map_or(String::new(), |s| format!("Location: {s}\r\n"))
    );
}
fn options_at(dir: &Path) -> Options {
    Options {
        zone: "example.invalid".into(),
        fleet: FLEET.into(),
        ui: "vegos.example.invalid".into(),
        ssh: "vegos-ssh.example.invalid".into(),
        email: "owner@example.invalid".into(),
        user: "root".into(),
        hub: dir.join("hub.toml"),
        hub_checked: HubOutput::default(),
        ssh_config: dir.join("ssh-config"),
        force: false,
        restart: false,
    }
}
fn perform(mock: &Mock, o: &Options) -> Result<(), String> {
    let hub = files::Output::prepare(&o.hub, o.force, true)?;
    let mut ssh = files::Output::prepare(&o.ssh_config, true, false)?;
    let (new, _) = files::ssh(ssh.text()?, &o.fleet, &o.ssh, &o.user, &o.ssh_config)?;
    ssh.stage(new.as_bytes())?;
    execute(&mock.api(), o, hub, Some(ssh))
}
#[test]
fn permissions_template_and_input_boundaries() {
    let dir = test_directory();
    let text = permissions(&options_at(dir.path()));
    for value in [
        "Cloudflare Tunnel",
        "Access: Apps and Policies",
        "Access: Organizations, Identity Providers, and Groups",
        "Specific zone",
        "48 hours",
        "example.invalid",
        "owner@example.invalid",
    ] {
        assert!(text.contains(value), "{value}");
    }
    // Decode the actual URL; don't pin an opaque encoded string.
    let query = TEMPLATE.split_once('?').unwrap().1;
    let pairs: BTreeMap<_, _> = query
        .split('&')
        .map(|part| {
            let (key, value) = part.split_once('=').unwrap();
            (
                key,
                percent_encoding::percent_decode_str(value)
                    .decode_utf8()
                    .unwrap()
                    .into_owned(),
            )
        })
        .collect();
    assert_eq!(pairs["name"], "VegetableOS setup");
    assert_eq!(
        serde_json::from_str::<Value>(&pairs["permissionGroupKeys"]).unwrap(),
        json!([
            {"key":"argotunnel","type":"edit"},
            {"key":"dns","type":"edit"}, {"key":"zone","type":"read"},
            {"key":"access","type":"edit"}, {"key":"access_acct","type":"read"}
        ])
    );
    let dir = test_directory();
    let mut o = options_at(dir.path());
    o.validate().unwrap();
    for bad in [
        "ssh.vegos.example.invalid",
        "other.invalid",
        "x;touch.example.invalid",
        "vegos.example.invalid",
    ] {
        o.ssh = bad.into();
        assert!(o.validate().is_err());
    }
    assert!(!valid_email("a\n@example.invalid"));
    assert!(options(&["--token".into(), TOKEN.into()], false).is_err());
}
#[test]
fn token_verify_requires_active_future_near_expiry() {
    let now = 1_793_232_000;
    for (value, ok) in [
        (
            json!({"status":"inactive","expires_on":expiry(now+60)}),
            false,
        ),
        (json!({"status":"active"}), false),
        (
            json!({"status":"active","expires_on":expiry(now+172_801)}),
            false,
        ),
        (json!({"status":"active","expires_on":expiry(now)}), false),
        (json!({"status":"active","expires_on":expiry(now+1)}), false),
        (
            json!({"status":"active","expires_on":expiry(now+899)}),
            false,
        ),
        (
            json!({"status":"active","expires_on":expiry(now+900)}),
            true,
        ),
        (
            json!({"status":"active","expires_on":expiry(now+172_800)}),
            true,
        ),
    ] {
        assert_eq!(verify_at(&value, now).is_ok(), ok);
    }
}
#[test]
fn missing_permissions_are_precise_and_read_only() {
    for (path, permission, step) in [
        ("/zones", ZONE, "looking up the zone"),
        (
            "/access/organizations",
            ORG,
            "reading the Access organisation",
        ),
        ("/cfd_tunnel", TUNNEL, "reading existing tunnels"),
        ("/access/apps", ACCESS, "reading Access applications"),
        ("/dns_records", DNS, "reading existing DNS records"),
    ] {
        let mock = Mock::new();
        mock.state.lock().unwrap().forbidden = path.into();
        let dir = test_directory();
        let o = options_at(dir.path());
        let error = perform(&mock, &o).unwrap_err();
        assert_eq!(
            error,
            format!(
                "Cloudflare denied {step} (HTTP 403). The token is missing the row \"{permission}\", or the account or zone was not selected. This may also be a plan or feature limit. Create a new token with the list above, revoke this one, and run setup again."
            )
        );
        assert!(!error.contains(TOKEN));
        assert!(mock.objects().is_empty());
        assert!(mock.trace().iter().all(|s| s.starts_with("GET")));
    }
}
#[test]
fn first_run_and_rotation_preserve_apps_dns_and_secret_privacy() {
    let mock = Mock::new();
    let dir = test_directory();
    let mut o = options_at(dir.path());
    fs::write(
        &o.ssh_config,
        "# workstation\nHost other\n    HostName other.invalid\n",
    )
    .unwrap();
    fs::set_permissions(&o.ssh_config, fs::Permissions::from_mode(0o640)).unwrap();
    perform(&mock, &o).unwrap();
    let first = files::import(&o.hub, Some(FLEET)).unwrap();
    let before = mock.objects();
    assert_eq!(before.len(), 7);
    assert_eq!(
        fs::metadata(&o.hub).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(&o.ssh_config).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert!(perform(&mock, &o).unwrap_err().contains("exists"));
    o.force = true;
    perform(&mock, &o).unwrap();
    let second = files::import(&o.hub, Some(FLEET)).unwrap();
    assert_ne!(first.tunnel_id, second.tunnel_id);
    assert_ne!(
        first.credentials_json.expose(),
        second.credentials_json.expose()
    );
    let after = mock.objects();
    assert_eq!(after.len(), 7);
    for key in before.keys().filter(|key| !key.contains("/cfd_tunnel/")) {
        assert!(after.contains_key(key));
    }
    let trace = mock.trace();
    assert!(trace.last().unwrap().starts_with("DELETE /accounts/"));
    assert!(trace[trace.len() - 2].starts_with("GET /accounts/"));
    assert!(trace[trace.len() - 3].starts_with("GET /redirect/"));
    let ssh = fs::read_to_string(&o.ssh_config).unwrap();
    assert!(ssh.ends_with("# workstation\nHost other\n    HostName other.invalid\n"));
    assert_eq!(ssh.matches("# BEGIN VegetableOS").count(), 1);
    assert!(ssh.contains("ForwardAgent no"));
    assert!(ssh.contains("User root"));
    assert!(ssh.contains("Do not point T3 Code or editors at it."));
    let exported = fs::read_to_string(&o.hub).unwrap();
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 2);
    assert!(!exported.contains(TOKEN));
    assert!(!ssh.contains(TOKEN));
    assert!(!trace.join("\n").contains(TOKEN));
    for secret in &mock.state.lock().unwrap().secrets {
        assert!(!ssh.contains(secret));
        assert!(!trace.join("\n").contains(secret));
    }
}
#[test]
fn every_request_failure_rolls_back_new_and_preexisting_state() {
    for rotated in [false, true] {
        let baseline = Mock::new();
        let baseline_dir = test_directory();
        let mut baseline_options = options_at(baseline_dir.path());
        if rotated {
            perform(&baseline, &baseline_options).unwrap();
            baseline_options.force = true;
            baseline.state.lock().unwrap().trace.clear();
        }
        perform(&baseline, &baseline_options).unwrap();
        let count = baseline.trace().len();
        for step in 1..=count {
            let mock = Mock::new();
            let dir = test_directory();
            let mut o = options_at(dir.path());
            if rotated {
                perform(&mock, &o).unwrap();
                o.force = true;
            }
            let before = mock.objects();
            let hub = fs::read(&o.hub).ok();
            let ssh = fs::read(&o.ssh_config).ok();
            {
                let mut state = mock.state.lock().unwrap();
                state.trace.clear();
                state.fail = step;
            }
            let result = perform(&mock, &o);
            let request = &baseline.trace()[step - 1];
            if request.starts_with("GET /redirect/") {
                assert!(result.is_ok(), "transient redirect failure {step}");
                continue;
            }
            if rotated
                && request.starts_with("GET ")
                && request.contains("/cfd_tunnel/")
                && baseline.trace()[..step - 1]
                    .iter()
                    .any(|r| r.starts_with("GET /redirect/"))
            {
                assert!(result.unwrap_err().contains("Kept in Cloudflare"));
                assert!(files::resume_path(&o.hub).exists());
                assert_eq!(mock.objects().len(), before.len() + 1);
                assert_eq!(fs::read(&o.hub).ok(), hub);
                assert_eq!(fs::read(&o.ssh_config).ok(), ssh);
                continue;
            }
            if rotated && request.starts_with("DELETE") {
                assert!(
                    result
                        .unwrap_err()
                        .contains("retirement could not be confirmed")
                );
                assert_eq!(mock.objects().len(), before.len() + 1);
                continue;
            }
            assert!(result.is_err(), "failure {step} rotated {rotated}");
            assert_eq!(mock.objects(), before, "failure {step} rotated {rotated}");
            assert_eq!(fs::read(&o.hub).ok(), hub);
            assert_eq!(fs::read(&o.ssh_config).ok(), ssh);
        }
    }
}
#[test]
fn mfa_rejection_or_dropped_config_and_redirect_fail_closed() {
    for mode in 0..3 {
        let mock = Mock::new();
        {
            let mut state = mock.state.lock().unwrap();
            match mode {
                0 => state.mfa_reject = true,
                1 => state.drop_mfa = true,
                _ => state.redirect_bad = true,
            }
        }
        let dir = test_directory();
        let o = options_at(dir.path());
        let error = perform(&mock, &o).unwrap_err();
        assert!(error.contains(if mode == 2 {
            "redirect"
        } else if mode == 1 {
            "read-back"
        } else {
            "Cloudflare refused the Access policy that requires a security key"
        }));
        if mode == 0 {
            assert_eq!(
                error,
                "Cloudflare refused the Access policy that requires a security key\n(HTTP 400). Setup never relaxes this policy. Check that Zero Trust is\nenabled for this account, then run setup again.\nNothing from this run was kept. Changes were undone."
            );
        }
        assert!(mock.objects().is_empty());
        assert!(!files::resume_path(&o.hub).exists());
        assert!(!o.hub.exists());
        assert!(!o.ssh_config.exists());
    }
}
#[test]
fn ssh_block_and_output_safety() {
    let (text, diff) = files::ssh(
        "Host other\n",
        FLEET,
        "vegos-ssh.example.invalid",
        "root",
        Path::new("config"),
    )
    .unwrap();
    assert!(text.starts_with("# BEGIN"));
    assert!(text.ends_with("Host other\n"));
    assert!(
        diff.contains(
            "+    ProxyCommand cloudflared access ssh --hostname vegos-ssh.example.invalid"
        )
    );
    let (changed, _) = files::ssh(
        &text,
        FLEET,
        "new.example.invalid",
        "root",
        Path::new("config"),
    )
    .unwrap();
    assert!(!changed.contains("vegos-ssh.example.invalid"));
    let (again, _) = files::ssh(
        &changed,
        FLEET,
        "new.example.invalid",
        "root",
        Path::new("config"),
    )
    .unwrap();
    assert_eq!(changed, again);
    assert!(
        files::ssh(
            &format!("# BEGIN VegetableOS hub {FLEET}\n"),
            FLEET,
            "new.example.invalid",
            "root",
            Path::new("config")
        )
        .is_err()
    );
    let dir = test_directory();
    let file = dir.path().join("config");
    let link = dir.path().join("link");
    fs::write(&file, "old").unwrap();
    std::os::unix::fs::symlink(&file, &link).unwrap();
    assert!(files::Output::prepare(&link, true, true).is_err());
    let mut output = files::Output::prepare(&file, true, true).unwrap();
    output.stage(b"new").unwrap();
    fs::write(&file, "concurrent").unwrap();
    assert!(output.publish().is_err());
    assert_eq!(fs::read_to_string(file).unwrap(), "concurrent");
}
#[test]
fn ssh_effective_config_keeps_global_options_and_disables_forwarding() {
    let dir = test_directory();
    let original = "ForwardAgent yes\nUser someone\nHost other\n    HostName other.invalid\n";
    let (text, _) = files::ssh(
        original,
        FLEET,
        "vegos-ssh.example.invalid",
        "root",
        Path::new("config"),
    )
    .unwrap();
    let path = dir.path().join("config");
    fs::write(&path, text).unwrap();
    for (host, user, forwarding) in [
        (format!("veg-hub-{FLEET}"), "root", "no"),
        ("other".into(), "someone", "yes"),
    ] {
        let out = std::process::Command::new("ssh")
            .args(["-G", "-F", path.to_str().unwrap(), &host])
            .output()
            .unwrap();
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.lines().any(|l| l == format!("user {user}")));
        assert!(
            text.lines()
                .any(|l| l == format!("forwardagent {forwarding}"))
        );
    }
}
#[test]
fn token_verification_failures_make_no_mutations() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for value in [
        json!({"status":"disabled"}),
        json!({"status":"active"}),
        json!({"status":"active","expires_on":expiry(now+172_810)}),
    ] {
        let mock = Mock::new();
        mock.state.lock().unwrap().verify = Some(value);
        let dir = test_directory();
        assert!(perform(&mock, &options_at(dir.path())).is_err());
        assert_eq!(mock.trace(), ["GET /user/tokens/verify"]);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
#[test]
fn redirects_require_exact_https_team_origin_and_never_follow() {
    for (location, accepted) in [
        ("https://fake-team.cloudflareaccess.com/login", true),
        ("http://fake-team.cloudflareaccess.com/login", false),
        (
            "https://fake-team.cloudflareaccess.com.evil.invalid/login",
            false,
        ),
        (
            "https://fake-team.cloudflareaccess.com@evil.invalid/login",
            false,
        ),
        ("https://another.cloudflareaccess.com/login", false),
        ("/login", false),
    ] {
        let mock = Mock::new();
        mock.state.lock().unwrap().redirect_location = Some(location.into());
        assert_eq!(
            mock.api()
                .redirect("vegos.example.invalid", "fake-team")
                .is_ok(),
            accepted
        );
        assert_eq!(mock.trace().len(), 1);
    }
}
#[test]
fn cleanup_errors_are_explicit_and_concurrent_local_edits_are_preserved() {
    let mock = Mock::new();
    {
        let mut state = mock.state.lock().unwrap();
        state.mfa_reject = true;
        state.fail_cleanup = true;
    }
    let dir = test_directory();
    let error = perform(&mock, &options_at(dir.path())).unwrap_err();
    assert!(error.contains("Rollback incomplete"));
    assert!(!mock.objects().is_empty());
    assert!(!error.contains(TOKEN));
    let mock = Mock::new();
    let o = options_at(dir.path());
    mock.state.lock().unwrap().concurrent_output = Some(o.ssh_config.clone());
    let error = perform(&mock, &o).unwrap_err();
    assert!(error.contains("output changed"));
    assert!(error.contains("Kept in Cloudflare"));
    assert_eq!(mock.objects().len(), 7);
    assert!(files::resume_path(&o.hub).exists());
    assert!(!o.hub.exists());
    assert_eq!(
        fs::read_to_string(&o.ssh_config).unwrap(),
        "concurrent work"
    );
}
#[test]
fn noninteractive_cli_reads_token_from_stdin_without_echo_or_persistence() {
    use std::process::{Command, Stdio};
    let mock = Mock::new();
    let dir = test_directory();
    let o = options_at(dir.path());
    let args = vec![
        "setup",
        "--non-interactive",
        "--zone",
        &o.zone,
        "--fleet-id",
        &o.fleet,
        "--owner-email",
        &o.email,
        "--hub-out",
        o.hub.to_str().unwrap(),
        "--ssh-config",
        o.ssh_config.to_str().unwrap(),
    ];
    let args_file = dir.path().join("args.json");
    fs::write(&args_file, serde_json::to_string(&args).unwrap()).unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "cloudflare::tests::session_entry",
            "--ignored",
            "--nocapture",
        ])
        .env("HOME", dir.path())
        .env("VEG_TEST_CLOUDFLARE", &mock.base)
        .env("VEG_TEST_ARGS_FILE", &args_file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(format!("{TOKEN}\n").as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(text.contains(REVOKE));
    assert_eq!(
        text.lines()
            .filter(|line| line.contains("permissionGroupKeys="))
            .collect::<Vec<_>>(),
        [TEMPLATE]
    );
    assert!(!text.contains(TOKEN));
    let block = fs::read_to_string(&o.hub).unwrap();
    let value: toml::Value = toml::from_str(&block).unwrap();
    assert_eq!(value.as_table().unwrap().len(), 2);
    assert_eq!(value["fleet_id"].as_str().unwrap(), FLEET);
    let hub = files::import(&o.hub, Some(FLEET)).unwrap();
    assert_eq!(hub.ssh_hostname, o.ssh);
    assert_eq!(hub.access_team, "fake-team");
    assert_eq!(hub.access_aud, "a".repeat(64));
    let owner = hub.owner_access.as_ref().unwrap();
    assert_eq!(owner.hostname, o.ui);
    assert_eq!(owner.team, "fake-team");
    assert_eq!(owner.audience, "a".repeat(64));
    assert_eq!(owner.email, o.email);
    let credentials: Value = serde_json::from_str(hub.credentials_json.expose()).unwrap();
    assert_eq!(credentials.as_object().unwrap().len(), 3);
    assert_eq!(credentials["AccountTag"], ACCOUNT);
    for secret in &mock.state.lock().unwrap().secrets {
        assert!(!text.contains(secret));
    }
    for entry in fs::read_dir(dir.path()).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            assert!(!fs::read_to_string(path).unwrap().contains(TOKEN));
        }
    }
    let request_count = mock.trace().len();
    // Existing-output refusal happens before a token is requested.
    let refusal = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "cloudflare::tests::session_entry",
            "--ignored",
            "--nocapture",
        ])
        .env("HOME", dir.path())
        .env("VEG_TEST_CLOUDFLARE", &mock.base)
        .env("VEG_TEST_ARGS_FILE", &args_file)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!refusal.status.success());
    let refusal_text = String::from_utf8_lossy(&refusal.stdout);
    assert!(!refusal_text.contains("Revoke the setup token"));
    assert!(!refusal_text.contains(TEMPLATE));
    assert_eq!(mock.trace().len(), request_count);
}
#[test]
fn creation_with_a_lost_success_response_is_reconciled_before_rollback() {
    let mock = Mock::new();
    mock.state.lock().unwrap().lose_created_response = true;
    let dir = test_directory();
    let error = perform(&mock, &options_at(dir.path())).unwrap_err();
    assert!(error.contains("Nothing from this run was kept"));
    assert!(mock.objects().is_empty());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    assert!(mock.trace().iter().any(|s| s.starts_with("DELETE")));
}
#[test]
fn a_lost_retirement_response_never_restores_a_revoked_old_credential() {
    let mock = Mock::new();
    let dir = test_directory();
    let mut o = options_at(dir.path());
    perform(&mock, &o).unwrap();
    let previous = files::import(&o.hub, Some(FLEET)).unwrap();
    o.force = true;
    mock.state.lock().unwrap().lose_retirement_response = true;
    let error = perform(&mock, &o).unwrap_err();
    assert!(error.contains("old tunnel retirement could not be confirmed"));
    let current = files::import(&o.hub, Some(FLEET)).unwrap();
    assert_ne!(current.tunnel_id, previous.tunnel_id);
    assert_eq!(mock.objects().len(), 7);
    assert!(
        mock.objects()
            .keys()
            .any(|p| p.ends_with(&current.tunnel_id))
    );
    assert!(
        !mock
            .objects()
            .keys()
            .any(|p| p.ends_with(&previous.tunnel_id))
    );
}
// A test-only CLI entrance for real PTYs. The release executable has no override.
#[test]
#[ignore = "manual loopback PTY evidence entry"]
fn session_entry() {
    let args: Vec<String> = serde_json::from_str(
        &fs::read_to_string(std::env::var("VEG_TEST_ARGS_FILE").unwrap()).unwrap(),
    )
    .unwrap();
    let result = if args.first().is_some_and(|s| s == "iso") {
        crate::iso::run(&args[1..])
    } else {
        run(&args)
    };
    if let Err(e) = result {
        if args.first().is_some_and(|s| s == "iso") {
            let _ = crate::iso::wizard::note("Setup stopped", e);
            let _ = cliclack::outro_cancel("Personalisation stopped.");
        }
        std::process::exit(1);
    }
    // This is a CLI entrance, not a test result to print outside the wizard frame.
    std::process::exit(0);
}

fn preflight_refuses(change: impl FnOnce(&mut State), message: &str) {
    let mock = Mock::new();
    let dir = test_directory();
    let mut o = options_at(dir.path());
    perform(&mock, &o).unwrap();
    o.force = true;
    {
        let mut state = mock.state.lock().unwrap();
        change(&mut state);
        state.trace.clear();
    }
    let before = mock.objects();
    let hub = fs::read(&o.hub).unwrap();
    let ssh = fs::read(&o.ssh_config).unwrap();
    let error = perform(&mock, &o).unwrap_err();
    assert!(error.contains(message), "{error}");
    assert!(!error.contains("Changes were undone"));
    if error.contains("has policies that setup did not create")
        || error.contains("Cloudflare did not report how many use it")
    {
        assert!(error.ends_with("Nothing was changed."));
    }
    assert_eq!(mock.objects(), before);
    assert!(mock.trace().iter().all(|s| s.starts_with("GET")));
    assert_eq!(fs::read(&o.hub).unwrap(), hub);
    assert_eq!(fs::read(&o.ssh_config).unwrap(), ssh);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}
#[test]
fn organisation_mfa_off_refuses_before_changes() {
    preflight_refuses(
        |s| {
            s.org_mfa = Some(
                json!({"mfa_disabled":true,"allowed_authenticators":["security_key"],"session_duration":"15m"}),
            );
        },
        "Your Zero Trust organisation is not ready for security-key MFA",
    );
}
#[test]
fn organisation_mfa_without_session_duration_refuses_before_changes() {
    preflight_refuses(
        |s| s.org_mfa = Some(json!({"allowed_authenticators":["security_key"]})),
        "Your Zero Trust organisation is not ready for security-key MFA",
    );
}
#[test]
fn organisation_mfa_without_security_keys_refuses_before_changes() {
    preflight_refuses(
        |s| {
            s.org_mfa = Some(
                json!({"mfa_disabled":false,"allowed_authenticators":["totp"],"session_duration":"15m"}),
            );
        },
        "Your Zero Trust organisation is not ready for security-key MFA",
    );
}
#[test]
fn remotely_managed_tunnel_refuses_before_changes() {
    preflight_refuses(
        |s| {
            s.objects
                .values_mut()
                .find(|v| v["config_src"] == "local")
                .unwrap()["config_src"] = "cloudflare".into();
        },
        "not locally managed",
    );
}
#[test]
fn malformed_old_tunnel_id_refuses_before_changes() {
    preflight_refuses(
        |s| {
            s.objects
                .values_mut()
                .find(|v| v["config_src"] == "local")
                .unwrap()["id"] = "bad".into();
        },
        "not locally managed",
    );
}
#[test]
fn multiple_managed_tunnels_refuse_before_changes() {
    preflight_refuses(
        |s| {
            let (path, tunnel) = s
                .objects
                .iter()
                .find(|(k, _)| k.contains("/cfd_tunnel/"))
                .unwrap();
            let mut other = tunnel.clone();
            other["id"] = "00000000-0000-0000-0000-000000000099".into();
            s.objects.insert(format!("{path}other"), other);
        },
        "multiple managed tunnels",
    );
}
#[test]
fn hostname_owned_by_another_app_refuses_before_changes() {
    preflight_refuses(
        |s| {
            s.objects
                .values_mut()
                .find(|v| v["domain"] == "vegos.example.invalid")
                .unwrap()["name"] = "Unrelated".into();
        },
        "hostname is owned by another Access application",
    );
}
#[test]
fn duplicate_managed_app_refuses_before_changes() {
    preflight_refuses(
        |s| {
            let (path, app) = s
                .objects
                .iter()
                .find(|(_, v)| v["domain"] == "vegos.example.invalid")
                .unwrap();
            s.objects.insert(format!("{path}other"), app.clone());
        },
        "duplicate managed resources",
    );
}
#[test]
fn additional_legacy_policy_refuses_before_changes() {
    preflight_refuses(
        |s| {
            let (path, policy) = s
                .objects
                .iter()
                .find(|(k, _)| k.contains("/policies/"))
                .unwrap();
            let mut other = policy.clone();
            other["id"] = "unrelated".into();
            s.objects.insert(format!("{path}other"), other);
        },
        "has policies that setup did not create",
    );
}
#[test]
fn unrelated_sole_policy_refuses_before_changes() {
    preflight_refuses(
        |s| {
            s.objects
                .values_mut()
                .find(|v| v["name"] == "VegetableOS owner")
                .unwrap()["name"] = "Unrelated".into();
        },
        "has policies that setup did not create",
    );
}
#[test]
fn extra_reusable_policy_refuses_before_changes() {
    preflight_refuses(
        |s| {
            s.shape = 2;
            for app in s.objects.values_mut().filter(|v| v.get("aud").is_some()) {
                app["policies"] = json!([{"id":"existing-owner", "precedence":1}]);
            }
            s.attached_extra = true;
        },
        "has policies that setup did not create",
    );
}
#[test]
fn inconsistent_empty_attachment_refuses_before_changes() {
    preflight_refuses(
        |s| {
            s.shape = 1;
            s.attached_empty = true;
        },
        "has policies that setup did not create",
    );
}
#[test]
fn multiple_dns_records_refuse_before_changes() {
    preflight_refuses(
        |s| {
            let (path, record) = s
                .objects
                .iter()
                .find(|(_, v)| v["type"] == "CNAME")
                .unwrap();
            s.objects.insert(format!("{path}other"), record.clone());
        },
        "DNS record",
    );
}
#[test]
fn conflicting_dns_record_type_refuses_before_changes() {
    preflight_refuses(
        |s| {
            s.objects
                .values_mut()
                .find(|v| v["name"] == "vegos.example.invalid")
                .unwrap()["type"] = "A".into();
        },
        "vegos.example.invalid already has a DNS record that setup did not create",
    );
}
#[test]
fn unrelated_cname_refuses_before_changes() {
    preflight_refuses(
        |s| {
            s.objects
                .values_mut()
                .find(|v| v["name"] == "vegos.example.invalid")
                .unwrap()["content"] = "real-site.example.invalid".into();
        },
        "vegos.example.invalid already has a DNS record that setup did not create",
    );
}
#[test]
fn cname_without_previous_managed_tunnel_refuses_before_changes() {
    preflight_refuses(
        |s| s.objects.retain(|k, _| !k.contains("/cfd_tunnel/")),
        "vegos.example.invalid already has a DNS record that setup did not create",
    );
}
#[test]
fn cloudflare_response_shapes_allow_first_setup_and_rotation() {
    for shape in [1, 2, 3, 4] {
        let mock = Mock::new();
        mock.state.lock().unwrap().shape = shape;
        let dir = test_directory();
        let mut o = options_at(dir.path());
        perform(&mock, &o).unwrap();
        let before = files::import(&o.hub, Some(FLEET)).unwrap();
        o.force = true;
        perform(&mock, &o).unwrap();
        assert_eq!(mock.objects().len(), 7);
        assert_ne!(
            before.tunnel_id,
            files::import(&o.hub, Some(FLEET)).unwrap().tunnel_id
        );
        if shape == 2 {
            assert!(
                mock.trace()
                    .iter()
                    .any(|s| s.contains("PUT") && s.contains("/access/policies/"))
            );
        }
    }
}
#[test]
fn extra_reusable_attachment_during_readback_rolls_back() {
    let mock = Mock::new();
    {
        let mut s = mock.state.lock().unwrap();
        s.shape = 2;
        s.attached_extra = true;
    }
    let dir = test_directory();
    let error = perform(&mock, &options_at(dir.path())).unwrap_err();
    assert!(error.contains("has policies that setup did not create"));
    assert!(!error.contains("Nothing was changed"));
    assert!(error.contains("Nothing from this run was kept"));
    assert!(mock.objects().is_empty());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
#[test]
fn active_connections_defer_retirement_and_keep_new_outputs() {
    let mock = Mock::new();
    let dir = test_directory();
    let mut o = options_at(dir.path());
    perform(&mock, &o).unwrap();
    let old = files::import(&o.hub, Some(FLEET)).unwrap();
    mock.state.lock().unwrap().reject_retirement = true;
    o.force = true;
    let error = perform(&mock, &o).unwrap_err();
    assert!(error.contains("Stop the old hub's vegetableos-cloudflared.service"));
    assert_eq!(mock.objects().len(), 8);
    assert_ne!(
        old.tunnel_id,
        files::import(&o.hub, Some(FLEET)).unwrap().tunnel_id
    );
}
#[test]
fn redirect_retries_only_transient_failures_and_is_bounded() {
    for (failures, disconnects, ok, attempts) in
        [(2, 0, true, 3), (3, 0, false, 3), (0, 2, true, 3)]
    {
        let mock = Mock::new();
        {
            let mut s = mock.state.lock().unwrap();
            s.redirect_failures = failures;
            s.redirect_disconnects = disconnects;
        }
        assert_eq!(
            mock.api()
                .redirect("vegos.example.invalid", "fake-team")
                .is_ok(),
            ok
        );
        assert_eq!(mock.trace().len(), attempts);
    }
}
#[test]
fn expiry_parser_and_messages_cover_calendar_offsets_and_boundaries() {
    let now = expiry_seconds("2026-10-29T12:00:00Z")
        .unwrap()
        .cast_unsigned();
    assert_eq!(
        expiry_seconds("2026-10-29T14:00:00+02:00"),
        Some(now.cast_signed())
    );
    assert_eq!(
        expiry_seconds("2024-03-01T00:00:00Z").unwrap()
            - expiry_seconds("2024-02-28T00:00:00Z").unwrap(),
        172_800
    );
    for bad in [
        "2026-02-29T00:00:00Z",
        "2026-10-29",
        "12:00:00",
        "2026-10-29T12:00:00",
        "$(bad)",
        "2026-10-29T12:00:60Z",
    ] {
        assert!(expiry_seconds(bad).is_none(), "{bad}");
    }
    assert_eq!(
        verify_at(&json!({"status":"active"}), now).unwrap_err(),
        "This token has no expiry. Create a new one with the TTL end date set to today\n(or tomorrow if it is late in the day), then revoke this one."
    );
    assert_eq!(
        verify_at(
            &json!({"status":"active", "expires_on":"2026-10-29T12:14:59Z"}),
            now
        )
        .unwrap_err(),
        "This token has less than 15 minutes left or lasts longer than 48 hours.\nCreate a new one with the TTL end date set to today (or tomorrow if it is\nlate in the day), then revoke this one."
    );
}
#[test]
fn hub_import_requires_matching_fleet_and_reports_the_id() {
    let mock = Mock::new();
    let dir = test_directory();
    let o = options_at(dir.path());
    perform(&mock, &o).unwrap();
    let before = fs::read(&o.hub).unwrap();
    let error = files::import(&o.hub, Some("00000000-0000-0000-0000-000000000099"))
        .err()
        .unwrap();
    assert_eq!(
        error,
        format!(
            "This hub block was made for fleet {FLEET}, but the config file names fleet 00000000-0000-0000-0000-000000000099. Choose the hub block made for that fleet, or change the config file's fleet ID to {FLEET}."
        )
    );
    assert_eq!(fs::read(&o.hub).unwrap(), before);
}
#[test]
fn generated_fleet_ids_are_valid_and_unique() {
    let first = new_fleet_id().unwrap();
    assert!(valid_uuid(&first));
    assert_eq!(&first[14..15], "4");
    assert!("89ab".contains(&first[19..20]));
    assert_ne!(first, new_fleet_id().unwrap());
}

#[test]
fn realistic_response_metadata_is_not_sent_in_rollback_bodies() {
    for shape in [1, 2, 3, 4] {
        let mock = Mock::new();
        mock.state.lock().unwrap().shape = shape;
        let snapshot = || {
            let state = mock.state.lock().unwrap();
            state
                .objects
                .iter()
                .map(|(key, value)| (key.clone(), shaped(value.clone(), key, &state)))
                .collect::<BTreeMap<_, _>>()
        };
        let dir = test_directory();
        let mut o = options_at(dir.path());
        perform(&mock, &o).unwrap();
        let before = snapshot();
        let hub = fs::read(&o.hub).unwrap();
        let ssh = fs::read(&o.ssh_config).unwrap();
        mock.state.lock().unwrap().redirect_failures = 3;
        o.force = true;
        let error = perform(&mock, &o).unwrap_err();
        assert!(error.contains("Kept in Cloudflare"), "{error}");
        o.restart = true;
        {
            let mut state = mock.state.lock().unwrap();
            state.trace.clear();
            state.fail = 12;
        }
        perform(&mock, &o).unwrap_err();
        assert_eq!(snapshot(), before);
        assert_eq!(fs::read(&o.hub).unwrap(), hub);
        assert_eq!(fs::read(&o.ssh_config).unwrap(), ssh);
    }
}

#[test]
fn organisation_mfa_accepts_both_documented_shapes_and_rejects_disabled_state() {
    for disabled in [None, Some(false)] {
        let mock = Mock::new();
        let mut mfa =
            json!({"session_duration":"15m", "allowed_authenticators":["security_key","totp"]});
        if let Some(value) = disabled {
            mfa["mfa_disabled"] = value.into();
        }
        mock.state.lock().unwrap().org_mfa = Some(mfa);
        let dir = test_directory();
        perform(&mock, &options_at(dir.path())).unwrap();
    }
}
#[test]
fn overlapping_access_scopes_refuse_before_changes() {
    for scope in [
        json!({"domain":"vegos.example.invalid/path"}),
        json!({"domain":"*.example.invalid"}),
        json!({"self_hosted_domains":["vegos.example.invalid"]}),
        json!({"self_hosted_domains":["*.example.invalid/path"]}),
        json!({"destinations":[{"type":"public","uri":"vegos.example.invalid/path"}]}),
        json!({"destinations":[{"type":"public","hostname":"*.example.invalid"}]}),
    ] {
        preflight_refuses(
            |s| {
                let mut value = scope;
                value["id"] = "unmanaged".into();
                value["name"] = "Unmanaged bypass".into();
                s.objects
                    .insert(format!("/accounts/{ACCOUNT}/access/apps/unmanaged"), value);
            },
            "hostname is owned by another Access application",
        );
    }
}
#[test]
fn shared_reusable_owner_policy_refuses_before_changes() {
    for shape in [2, 3, 4] {
        preflight_refuses(
            |s| {
                s.shape = shape;
                let policies: Vec<_> = s
                    .objects
                    .iter()
                    .filter(|(k, _)| k.contains("/policies/"))
                    .map(|(k, v)| (k.clone(), v["id"].clone()))
                    .collect();
                for (path, id) in &policies {
                    let app = path.rsplit_once("/policies/").unwrap().0;
                    s.objects.get_mut(app).unwrap()["policies"] = json!([{"id":id,"precedence":1}]);
                }
                s.objects.insert(format!("/accounts/{ACCOUNT}/access/apps/unmanaged"), json!({"id":"unmanaged", "name":"Other app", "domain":"other.example.invalid", "policies":[{"id":policies[0].1,"precedence":1}]}));
            },
            "also attached to other applications",
        );
    }
}

#[test]
fn noninteractive_fleet_id_is_required_unless_existing_hub_supplies_it() {
    let dir = test_directory();
    let mock = Mock::new();
    let o = options_at(dir.path());
    let mut args: Vec<String> = vec![
        "--zone".into(),
        o.zone.clone(),
        "--owner-email".into(),
        o.email.clone(),
        "--hub-out".into(),
        o.hub.to_str().unwrap().into(),
        "--ssh-config".into(),
        o.ssh_config.to_str().unwrap().into(),
    ];
    assert!(
        options(&args, false)
            .err()
            .unwrap()
            .contains("--fleet-id is required")
    );
    perform(&mock, &o).unwrap();
    args.push("--force".into());
    assert_eq!(options(&args, false).unwrap().fleet, FLEET);
}

#[test]
fn embedded_reusable_policy_without_authoritative_app_count_refuses_before_changes() {
    preflight_refuses(
        |s| {
            s.shape = 3;
            s.missing_app_count = true;
            let policies: Vec<_> = s
                .objects
                .iter()
                .filter(|(k, _)| k.contains("/policies/"))
                .map(|(k, v)| (k.clone(), v["id"].clone()))
                .collect();
            for (path, id) in policies {
                let app = path.rsplit_once("/policies/").unwrap().0;
                s.objects.get_mut(app).unwrap()["policies"] = json!([{"id":id,"precedence":1}]);
            }
        },
        "Cloudflare did not report how many use it",
    );
}
#[test]
fn existing_hub_refuses_before_interactive_fields_and_cannot_change_fleets() {
    let mock = Mock::new();
    let dir = test_directory();
    let o = options_at(dir.path());
    perform(&mock, &o).unwrap();
    let before = fs::read(&o.hub).unwrap();
    // No zone/email arguments: an attempted prompt here would require a terminal.
    let mut args = vec!["--hub-out".into(), o.hub.to_str().unwrap().into()];
    let error = options(&args, true).err().unwrap();
    assert!(error.contains("already exists"));
    assert!(error.contains("the credential on any installed hub stops working"));
    assert!(error.contains("that hub must be reinstalled or updated by hand"));
    args.extend([
        "--force".into(),
        "--fleet-id".into(),
        "00000000-0000-0000-0000-000000000099".into(),
    ]);
    let error = options(&args, true).err().unwrap();
    assert!(error.contains("not the --fleet-id you gave"), "{error}");
    assert_eq!(fs::read(&o.hub).unwrap(), before);
}
#[test]
fn hub_file_errors_name_the_chosen_path_without_exposing_contents() {
    let dir = test_directory();
    let path = dir.path().join("vegos.toml");
    assert_eq!(
        files::read_block(&path).err().unwrap(),
        format!(
            "Cannot open {}. Check the path and permissions.",
            path.display()
        )
    );
    fs::write(&path, "schema = 2\n").unwrap();
    assert_eq!(
        files::read_block(&path).err().unwrap(),
        format!(
            "{} is not a hub block from veg cloudflare setup. Choose the hub.toml it wrote.",
            path.display()
        )
    );
    let mock = Mock::new();
    let o = options_at(dir.path());
    perform(&mock, &o).unwrap();
    let text = fs::read_to_string(&o.hub)
        .unwrap()
        .replace(FLEET, "bad-fleet");
    fs::write(&o.hub, text).unwrap();
    assert_eq!(
        files::read_block(&o.hub).err().unwrap(),
        format!(
            "{} is a damaged hub block. Recover it with veg cloudflare setup --force --hub-out {} --fleet-id <fleet ID>, then choose it here again.",
            o.hub.display(),
            o.hub.display()
        )
    );
}

#[test]
fn legacy_reusable_summary_with_app_reference_uses_only_full_policy() {
    let mock = Mock::new();
    mock.state.lock().unwrap().shape = 4;
    let dir = test_directory();
    let mut o = options_at(dir.path());
    perform(&mock, &o).unwrap();
    let root = format!("/accounts/{ACCOUNT}");
    let app_path = mock
        .objects()
        .keys()
        .find(|k| k.contains("/apps/") && !k.contains("/policies/"))
        .unwrap()
        .clone();
    let api = mock.api();
    let app = api.get(&app_path, ACCESS, "test app").unwrap();
    let legacy = api
        .list(
            &format!("{app_path}/policies"),
            ACCESS,
            "test legacy summary",
        )
        .unwrap();
    assert_eq!(legacy.len(), 1);
    assert_eq!(legacy[0]["reusable"], true);
    assert!(legacy[0].get("app_count").is_none());
    assert_eq!(app["policies"][0]["id"], legacy[0]["id"]);
    let full = api
        .get(
            &format!(
                "{root}/access/policies/{}",
                legacy[0]["id"].as_str().unwrap()
            ),
            ACCESS,
            "test full policy",
        )
        .unwrap();
    assert_eq!(full["app_count"], 1);
    o.force = true;
    perform(&mock, &o).unwrap();
}

#[test]
fn damaged_hub_force_requires_explicit_fleet_id_without_changing_bytes() {
    let dir = test_directory();
    let o = options_at(dir.path());
    let mut args: Vec<String> = vec![
        "--zone".into(),
        o.zone.clone(),
        "--owner-email".into(),
        o.email.clone(),
        "--hub-out".into(),
        o.hub.to_str().unwrap().into(),
        "--ssh-config".into(),
        o.ssh_config.to_str().unwrap().into(),
        "--force".into(),
    ];
    // A damaged hub block is unbound, never a new-fleet default.
    for bytes in [
        b"fleet_id = 'broken'\n[cloudflare]\ntunnel_id = [".as_slice(),
        b"fleet_id = 'broken'\n[cloudflare]\ntunnel_id = [[".as_slice(),
    ] {
        fs::write(&o.hub, bytes).unwrap();
        assert_eq!(
            options(&args, false).err().unwrap(),
            "--fleet-id is required with --non-interactive"
        );
        args.extend(["--fleet-id".into(), FLEET.into()]);
        assert_eq!(options(&args, false).unwrap().fleet, FLEET);
        args.truncate(args.len() - 2);
        assert_eq!(fs::read(&o.hub).unwrap(), bytes);
    }
}

#[test]
fn chosen_hub_output_checks_existence_force_and_fleet_binding() {
    let mock = Mock::new();
    let dir = test_directory();
    let o = options_at(dir.path());
    assert!(
        check_hub_output(&o.hub, false, None)
            .unwrap()
            .fleet
            .is_none()
    );
    perform(&mock, &o).unwrap();
    let bytes = fs::read(&o.hub).unwrap();
    let requests = mock.trace();
    assert!(
        check_hub_output(&o.hub, false, Some(FLEET))
            .err()
            .unwrap()
            .contains("already exists")
    );
    for fleet in [None, Some(FLEET)] {
        assert_eq!(
            check_hub_output(&o.hub, true, fleet)
                .unwrap()
                .fleet
                .as_deref(),
            Some(FLEET)
        );
    }
    let error = check_hub_output(&o.hub, true, Some("00000000-0000-0000-0000-000000000099"))
        .err()
        .unwrap();
    assert_eq!(
        error,
        format!(
            "{} belongs to fleet {FLEET}, not the --fleet-id you gave. To rotate that fleet, drop --fleet-id or pass {FLEET}. For a new fleet, choose a new --hub-out file name.",
            o.hub.display()
        )
    );
    assert_eq!(fs::read(&o.hub).unwrap(), bytes);
    assert_eq!(mock.trace(), requests);
    fs::set_permissions(&o.hub, fs::Permissions::from_mode(0o000)).unwrap();
    assert!(
        fs::read(&o.hub).is_err(),
        "fixture must actually be unreadable"
    );
    // Unreadable output is refused before any prompt, never treated as damaged.
    assert_eq!(
        check_hub_output(&o.hub, true, None).err().unwrap(),
        format!("Cannot read {}. Check its permissions.", o.hub.display())
    );
    fs::set_permissions(&o.hub, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(fs::read(&o.hub).unwrap(), bytes);
    fs::write(&o.hub, "fleet_id = 'broken'\n[cloudflare]\ntunnel_id = [").unwrap();
    assert!(
        check_hub_output(&o.hub, true, None)
            .unwrap()
            .fleet
            .is_none()
    );
    assert!(
        check_hub_output(&o.hub, false, None)
            .err()
            .unwrap()
            .contains("already exists")
    );
}

#[test]
fn force_refuses_unrelated_readable_files_and_directories_before_prompts() {
    let mock = Mock::new();
    let dir = test_directory();
    let o = options_at(dir.path());
    let args = vec![
        "--hub-out".into(),
        o.hub.to_str().unwrap().into(),
        "--force".into(),
    ];
    for bytes in [
        b"schema = 2\n".as_slice(),
        b"owner's unrelated notes\n".as_slice(),
        b"damaged = [".as_slice(),
        b"fleet_id = 'other'\n[cloudflare]\nwrong_key = true\n".as_slice(),
        // Binary data: setup only writes ASCII TOML.
        b"\xff\xfe\x00binary".as_slice(),
    ] {
        fs::write(&o.hub, bytes).unwrap();
        assert_eq!(
            options(&args, true).err().unwrap(),
            format!(
                "{} is not a hub block from veg cloudflare setup, so --force will not replace it. Run setup again and choose a different file name, or move this file away yourself.",
                o.hub.display()
            )
        );
        assert_eq!(fs::read(&o.hub).unwrap(), bytes);
    }
    // Oversize files cannot be hub blocks.
    let big = fs::File::create(&o.hub).unwrap();
    big.set_len(1024 * 1024 + 1).unwrap();
    drop(big);
    assert_eq!(
        options(&args, true).err().unwrap(),
        format!(
            "{} is larger than 1 MiB, so it cannot be a hub block. Run setup again and choose a different file name.",
            o.hub.display()
        )
    );
    // A path below a regular file cannot be inspected.
    let below = o.hub.join("child.toml");
    assert_eq!(
        check_hub_output(&below, true, None).err().unwrap(),
        format!(
            "Cannot inspect {}. Check the path and permissions.",
            below.display()
        )
    );
    fs::remove_file(&o.hub).unwrap();
    fs::create_dir(&o.hub).unwrap();
    let not_regular = format!(
        "{} is not a regular file (a directory or a symlink, for example). Run setup again and choose a file name.",
        o.hub.display()
    );
    for force in [false, true] {
        assert_eq!(
            check_hub_output(&o.hub, force, None).err().unwrap(),
            not_regular
        );
    }
    assert_eq!(options(&args, true).err().unwrap(), not_regular);
    assert!(fs::read_dir(&o.hub).unwrap().next().is_none());
    assert!(!o.ssh_config.exists());
    assert!(mock.trace().is_empty());
}

#[test]
fn chosen_output_must_match_early_existence_and_bytes_before_prepare() {
    let mock = Mock::new();
    let dir = test_directory();
    let mut o = options_at(dir.path());
    perform(&mock, &o).unwrap();
    let valid = fs::read(&o.hub).unwrap();
    let damaged = b"fleet_id = 'broken'\n[cloudflare]\ntunnel_id = [".to_vec();
    let damaged_other = b"fleet_id = 'broken'\n[cloudflare]\ntunnel_id = [[".to_vec();
    let requests = mock.trace();
    let ssh = fs::read(&o.ssh_config).unwrap();
    o.force = true;
    // Missing -> existing; existing -> missing; same fleet, different bytes;
    // damaged -> other damaged bytes; damaged -> valid same-fleet block.
    for (early, later) in [
        (None, Some(valid.as_slice())),
        (Some(valid.as_slice()), None),
        (
            Some(valid.as_slice()),
            Some([valid.as_slice(), b"\n"].concat().as_slice()),
        ),
        (Some(damaged.as_slice()), Some(damaged_other.as_slice())),
        (Some(damaged.as_slice()), Some(valid.as_slice())),
    ] {
        let write = |bytes: Option<&[u8]>| {
            if let Some(bytes) = bytes {
                fs::write(&o.hub, bytes).unwrap();
            } else if o.hub.exists() {
                fs::remove_file(&o.hub).unwrap();
            }
        };
        write(early);
        o.hub_checked = check_hub_output(&o.hub, true, Some(FLEET)).unwrap();
        write(later);
        let entries = fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(
            prepare_hub_output(&o).err().unwrap(),
            format!(
                "{} changed while setup was asking questions. Nothing was written or created; run setup again.",
                o.hub.display()
            )
        );
        assert_eq!(fs::read(&o.hub).ok().as_deref(), later);
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            entries,
            "no staging file"
        );
        assert_eq!(fs::read(&o.ssh_config).unwrap(), ssh);
        assert_eq!(mock.trace(), requests);
    }
    fs::write(&o.hub, &valid).unwrap();
    o.hub_checked = check_hub_output(&o.hub, true, Some(FLEET)).unwrap();
    prepare_hub_output(&o).unwrap();
    fs::remove_file(&o.hub).unwrap();
    o.hub_checked = check_hub_output(&o.hub, true, Some(FLEET)).unwrap();
    prepare_hub_output(&o).unwrap();
}

#[test]
fn setup_normalizes_owner_email() {
    let dir = test_directory();
    let o = options_at(dir.path());
    let args = [
        "--zone",
        &o.zone,
        "--fleet-id",
        FLEET,
        "--owner-email",
        "Owner@Example.Invalid",
        "--hub-out",
        o.hub.to_str().unwrap(),
        "--ssh-config",
        o.ssh_config.to_str().unwrap(),
    ]
    .map(String::from);
    assert_eq!(
        options(&args, false).unwrap().email,
        "owner@example.invalid"
    );
}

#[test]
fn setup_hub_alias_is_accepted_by_workspace_ssh_config() {
    let fleet = "11111111-1111-4111-8111-111111111111";
    let (config, _) = files::ssh(
        "",
        fleet,
        "vegos-ssh.example.invalid",
        "root",
        Path::new("config"),
    )
    .unwrap();
    assert_eq!(
        crate::workspace::hub_alias(&config).unwrap(),
        format!("veg-hub-{fleet}")
    );
}

#[test]
fn redirect_failure_keeps_private_checkpoint_and_resumes_without_mutations() {
    for shape in [0, 1, 2, 3, 4] {
        for rotation in [false, true] {
            let mock = Mock::new();
            mock.state.lock().unwrap().shape = shape;
            let dir = test_directory();
            let mut o = options_at(dir.path());
            if rotation {
                perform(&mock, &o).unwrap();
                o.force = true;
            }
            if shape == 0 && !rotation {
                mock.state.lock().unwrap().redirect_disconnects = 3;
            } else {
                mock.state.lock().unwrap().redirect_failures = 3;
            }
            let error = perform(&mock, &o).unwrap_err();
            assert!(error.contains("Kept in Cloudflare"), "{error}");
            assert!(error.contains("--restart"));
            let path = files::resume_path(&o.hub);
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
            let text = fs::read_to_string(&path).unwrap();
            assert!(!text.contains(TOKEN));
            let checkpoint = files::resume_state(&files::resume_output(&o.hub).unwrap())
                .unwrap()
                .unwrap();
            let tunnel = checkpoint.hub.tunnel_id.clone();
            let credentials = checkpoint.hub.credentials_json.expose().to_owned();
            assert!(!error.contains(&credentials));
            let before = mock.objects();
            {
                let mut s = mock.state.lock().unwrap();
                s.redirect_failures = 0;
                s.trace.clear();
            }
            perform(&mock, &o).unwrap();
            let hub = files::read_block(&o.hub).unwrap();
            assert_eq!(hub.cloudflare.tunnel_id, tunnel);
            assert_eq!(hub.cloudflare.credentials_json.expose(), credentials);
            assert!(hub.cloudflare.owner_access.is_some());
            assert!(fs::read_to_string(&o.ssh_config).unwrap().contains(&o.ssh));
            assert!(!path.exists());
            assert!(
                mock.trace()
                    .iter()
                    .all(|r| r.starts_with("GET ") || rotation && r.starts_with("DELETE "))
            );
            assert_eq!(
                mock.objects().len(),
                if rotation {
                    before.len() - 1
                } else {
                    before.len()
                }
            );
        }
    }
}

#[test]
fn resume_refuses_tampered_or_missing_remote_resources() {
    for change in 0..13 {
        let mock = Mock::new();
        let dir = test_directory();
        let o = options_at(dir.path());
        mock.state.lock().unwrap().redirect_failures = 3;
        perform(&mock, &o).unwrap_err();
        {
            let mut s = mock.state.lock().unwrap();
            let app = s
                .objects
                .keys()
                .find(|p| p.contains("/apps/") && !p.contains("/policies/"))
                .unwrap()
                .clone();
            let dns = s
                .objects
                .keys()
                .find(|p| p.contains("/dns_records/"))
                .unwrap()
                .clone();
            let policy = s
                .objects
                .keys()
                .find(|p| p.contains("/policies/"))
                .unwrap()
                .clone();
            match change {
                0 => {
                    s.objects.get_mut(&policy).unwrap()["include"] = json!([{"everyone":{}}]);
                }
                1 => {
                    s.objects.get_mut(&dns).unwrap()["proxied"] = false.into();
                }
                2 => {
                    s.objects.remove(&app);
                }
                3 => {
                    s.objects.get_mut(&app).unwrap()["session_duration"] = "24h".into();
                }
                4 => {
                    s.objects.get_mut(&policy).unwrap()["decision"] = "bypass".into();
                }
                5 => {
                    s.org_mfa = Some(json!({"mfa_disabled":true}));
                }
                6 => {
                    s.objects.get_mut(&policy).unwrap()["mfa_config"] =
                        json!({"allowed_authenticators":["totp"]});
                }
                7 => s.org_team = Some("changed.cloudflareaccess.com".into()),
                8 => {
                    s.objects.insert(
                        format!("/accounts/{ACCOUNT}/access/apps/other"),
                        json!({"id":"other","name":"other","domain":o.ui}),
                    );
                }
                9..=11 => {
                    let tunnel = s
                        .objects
                        .keys()
                        .find(|p| p.contains("/cfd_tunnel/"))
                        .unwrap()
                        .clone();
                    let (key, value) = match change {
                        9 => ("config_src", json!("cloudflare")),
                        10 => ("deleted_at", json!("2026-11-01T00:00:00Z")),
                        _ => ("name", json!("unrelated-tunnel")),
                    };
                    s.objects.get_mut(&tunnel).unwrap()[key] = value;
                }
                _ => {
                    s.objects.get_mut(&app).unwrap()["policies"] =
                        json!([{"id":"object3"},{"id":"other"}]);
                }
            }
            s.trace.clear();
        }
        let before = mock.objects();
        let error = perform(&mock, &o).unwrap_err();
        assert!(error.contains("--restart"), "{error}");
        assert_eq!(mock.objects(), before);
        assert!(mock.trace().iter().all(|r| r.starts_with("GET ")));
        assert!(files::resume_path(&o.hub).exists());
        assert!(!o.hub.exists());
    }
}

#[test]
fn resume_refuses_mismatched_options_even_with_force_or_restart() {
    let mock = Mock::new();
    let dir = test_directory();
    let mut o = options_at(dir.path());
    mock.state.lock().unwrap().redirect_failures = 3;
    perform(&mock, &o).unwrap_err();
    for field in 0..5 {
        for restart in [false, true] {
            let mut changed = options_at(dir.path());
            changed.force = true;
            changed.restart = restart;
            match field {
                0 => changed.fleet = "00000000-0000-0000-0000-000000000099".into(),
                1 => changed.zone = "other.invalid".into(),
                2 => changed.ui = "other.example.invalid".into(),
                3 => changed.ssh = "other.example.invalid".into(),
                _ => changed.email = "other@example.invalid".into(),
            }
            let trace = mock.trace();
            assert!(
                perform(&mock, &changed)
                    .unwrap_err()
                    .contains("Resume options differ")
            );
            assert_eq!(mock.trace(), trace);
        }
    }
    // --force on its own also resumes a first setup rather than rotating again.
    o.force = true;
    mock.state.lock().unwrap().redirect_failures = 0;
    let serial = mock.state.lock().unwrap().serial;
    perform(&mock, &o).unwrap();
    assert_eq!(mock.state.lock().unwrap().serial, serial);
}

#[test]
fn restart_restores_saved_rotation_before_starting_fresh() {
    for rotation in [false, true] {
        let mock = Mock::new();
        let dir = test_directory();
        let mut o = options_at(dir.path());
        if rotation {
            perform(&mock, &o).unwrap();
            o.force = true;
        }
        let before = mock.objects();
        mock.state.lock().unwrap().redirect_failures = 3;
        perform(&mock, &o).unwrap_err();
        o.restart = true;
        {
            let mut s = mock.state.lock().unwrap();
            s.trace.clear();
            // Fail fresh zone lookup, after scope verification and compensation.
            s.fail = 11;
        }
        let error = perform(&mock, &o).unwrap_err();
        assert!(!error.contains("Kept in Cloudflare"));
        assert_eq!(mock.objects(), before);
        assert!(!files::resume_path(&o.hub).exists());
        mock.state.lock().unwrap().redirect_failures = 0;
        perform(&mock, &o).unwrap();
    }
}

#[test]
fn resume_accepts_safe_symlink_parents_and_refuses_unsafe_resolved_directories() {
    let dir = test_directory();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o777)).unwrap();
    assert!(
        files::resume_output(&dir.path().join("hub.toml"))
            .err()
            .unwrap()
            .contains("world-writable")
    );
    let dir = test_directory();
    let safe = dir.path().join("safe");
    let shared = dir.path().join("shared");
    fs::create_dir(&safe).unwrap();
    fs::create_dir(&shared).unwrap();
    fs::set_permissions(&safe, fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(fs::canonicalize(&safe).unwrap(), shared.join("link")).unwrap();
    // Lexical symlinks are allowed; resolved ancestors determine safety.
    assert!(files::resume_output(&shared.join("link/hub.toml")).is_ok());
    for mode in [0o777, 0o1777] {
        fs::set_permissions(&safe, fs::Permissions::from_mode(mode)).unwrap();
        assert!(files::resume_output(&shared.join("link/hub.toml")).is_err());
    }
    let o = options_at(dir.path());
    let path = files::resume_path(&o.hub);
    fs::write(&path, "private").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(files::resume_output(&o.hub).err().unwrap().contains("0600"));
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&o.ssh_config, &path).unwrap();
    assert!(files::resume_output(&o.hub).is_err());
}

#[test]
fn resume_rechecks_token_and_restart_retains_state_until_cleanup_succeeds() {
    let mock = Mock::new();
    let dir = test_directory();
    let mut o = options_at(dir.path());
    mock.state.lock().unwrap().redirect_failures = 3;
    perform(&mock, &o).unwrap_err();
    let before = mock.objects();
    mock.state.lock().unwrap().verify = Some(json!({"status":"expired"}));
    assert!(
        perform(&mock, &o)
            .unwrap_err()
            .contains("token is not active")
    );
    assert_eq!(mock.objects(), before);
    o.restart = true;
    {
        let mut s = mock.state.lock().unwrap();
        s.verify = None;
        s.fail_cleanup = true;
    }
    let error = perform(&mock, &o).unwrap_err();
    assert!(error.contains("Restart cleanup incomplete"));
    assert!(error.contains(&format!(
        "then delete {}",
        files::resume_path(&o.hub).display()
    )));
    assert!(files::resume_path(&o.hub).exists());
    {
        let mut s = mock.state.lock().unwrap();
        s.fail_cleanup = false;
        s.redirect_failures = 0;
    }
    perform(&mock, &o).unwrap();
    assert!(!files::resume_path(&o.hub).exists());
    assert_eq!(mock.objects().len(), 7);
}

#[test]
fn resume_supplies_fleet_default_and_cli_checks_option_binding() {
    let mock = Mock::new();
    let dir = test_directory();
    let o = options_at(dir.path());
    mock.state.lock().unwrap().redirect_failures = 3;
    perform(&mock, &o).unwrap_err();
    let mut args = vec![
        "--zone".into(),
        o.zone.clone(),
        "--owner-email".into(),
        o.email.clone(),
        "--hub-out".into(),
        o.hub.to_str().unwrap().into(),
        "--ssh-config".into(),
        o.ssh_config.to_str().unwrap().into(),
    ];
    assert_eq!(options(&args, false).unwrap().fleet, FLEET);
    args.extend([
        "--restart".into(),
        "--fleet-id".into(),
        "00000000-0000-0000-0000-000000000099".into(),
    ]);
    assert!(options(&args, false).is_err());
}

#[test]
fn resume_refuses_tampered_local_paths_and_credentials_before_mutation() {
    for change in 0..16 {
        for restart in [false, true] {
            let mock = Mock::new();
            let dir = test_directory();
            let mut o = options_at(dir.path());
            mock.state.lock().unwrap().redirect_failures = 3;
            perform(&mock, &o).unwrap_err();
            let path = files::resume_path(&o.hub);
            let mut state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            match change {
                0 => state["apps"][0][0] = "/accounts/other/access/apps/id".into(),
                1 => {
                    state["apps"][0][0] =
                        format!("/accounts/{ACCOUNT}/access/apps/id/../other").into();
                }
                2 => state["apps"][0][1] = "id?query=bad".into(),
                3 => state["old"] = json!([format!("/accounts/{ACCOUNT}/access/apps/id")]),
                4 => state["undo"][0]["path"] = "/zones/other/dns_records/id".into(),
                5 => {
                    state["undo"][1]["path"] =
                        format!("/accounts/{ACCOUNT}/access/apps/id/policies/../../other").into();
                }
                6 => state["dns"][0] = "/zones/zone1/dns_records/id/extra".into(),
                7 => state["dns"][0] = "/zones/other/dns_records/id".into(),
                8 => state["hub"]["tunnel_id"] = "00000000-0000-0000-0000-000000000099".into(),
                9 => {
                    // Keep all paths internally consistent with the forged account;
                    // the API zone binding must still refuse it, including --restart.
                    let text = serde_json::to_string(&state)
                        .unwrap()
                        .replace(ACCOUNT, "11111111111111111111111111111111");
                    state = serde_json::from_str(&text).unwrap();
                }
                10 => {
                    state["undo"][2]["path"] =
                        format!("/accounts/{ACCOUNT}/access/policies/id?bad").into();
                }
                11 => state["old"] = json!([format!("/accounts/{ACCOUNT}/cfd_tunnel/not-a-uuid")]),
                12 => state["undo"][1]["path"] = format!("/accounts/{ACCOUNT}/access/apps/unrelated").into(),
                13 => state["undo"][2]["path"] = format!("/accounts/{ACCOUNT}/access/policies/unrelated").into(),
                14 => state["undo"][2]["body"] = json!({"decision":"allow","session_duration":"15m","include":[{"everyone":{}}],"mfa_config":{"allowed_authenticators":["security_key"]}}).to_string().into(),
                _ => state["undo"][1]["body"] = json!({"type":"self_hosted","domain":o.ui,"session_duration":"24h","mfa_config":{"allowed_authenticators":["security_key"]}}).to_string().into(),
            }
            fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
            o.restart = restart;
            mock.state.lock().unwrap().trace.clear();
            let before = mock.objects();
            assert!(
                perform(&mock, &o).is_err(),
                "change {change}, restart {restart}"
            );
            assert_eq!(mock.objects(), before);
            assert!(mock.trace().iter().all(|r| r.starts_with("GET ")));
            assert!(path.exists());
        }
    }
}

#[test]
fn resume_after_publish_with_force_keeps_the_same_tunnel() {
    let mock = Mock::new();
    let dir = test_directory();
    let mut o = options_at(dir.path());
    mock.state.lock().unwrap().redirect_failures = 3;
    perform(&mock, &o).unwrap_err();
    let state = files::resume_state(&files::resume_output(&o.hub).unwrap())
        .unwrap()
        .unwrap();
    // Reproduce the exact disk boundary: hub published, checkpoint still present.
    fs::write(
        &o.hub,
        toml::to_string(&files::HubBlock {
            fleet_id: o.fleet.clone(),
            cloudflare: state.hub.clone(),
            source: o.hub.clone(),
        })
        .unwrap(),
    )
    .unwrap();
    o.force = true;
    mock.state.lock().unwrap().trace.clear();
    let serial = mock.state.lock().unwrap().serial;
    perform(&mock, &o).unwrap();
    assert_eq!(
        files::read_block(&o.hub).unwrap().cloudflare.tunnel_id,
        state.hub.tunnel_id
    );
    assert_eq!(mock.state.lock().unwrap().serial, serial);
    assert!(mock.trace().iter().all(|r| r.starts_with("GET ")));
    assert!(!files::resume_path(&o.hub).exists());
}

#[test]
fn resumed_security_mismatch_rolls_back_and_removes_checkpoint() {
    for rotation in [false, true] {
        let mock = Mock::new();
        let dir = test_directory();
        let mut o = options_at(dir.path());
        if rotation {
            perform(&mock, &o).unwrap();
            o.force = true;
        }
        let before = mock.objects();
        mock.state.lock().unwrap().redirect_failures = 3;
        perform(&mock, &o).unwrap_err();
        mock.state.lock().unwrap().redirect_bad = true;
        let error = perform(&mock, &o).unwrap_err();
        assert!(error.contains("security mismatch"), "{error}");
        assert!(error.contains("Changes were undone"), "{error}");
        assert_eq!(mock.objects(), before);
        assert!(!files::resume_path(&o.hub).exists());
    }
}

#[test]
fn resumed_security_mismatch_keeps_checkpoint_until_cleanup_succeeds() {
    for rotation in [false, true] {
        let mock = Mock::new();
        let dir = test_directory();
        let mut o = options_at(dir.path());
        if rotation {
            perform(&mock, &o).unwrap();
            o.force = true;
        }
        let before = mock.objects();
        mock.state.lock().unwrap().redirect_failures = 3;
        perform(&mock, &o).unwrap_err();
        let path = files::resume_path(&o.hub);
        let checkpoint = fs::read(&path).unwrap();
        {
            let mut s = mock.state.lock().unwrap();
            s.redirect_bad = true;
            s.fail_cleanup = true;
        }
        let error = perform(&mock, &o).unwrap_err();
        assert!(error.contains("security mismatch"), "{error}");
        assert!(error.contains("Rollback incomplete"), "{error}");
        assert!(error.contains("Resume file kept at"), "{error}");
        assert!(error.contains("--restart"), "{error}");
        assert_eq!(fs::read(&path).unwrap(), checkpoint);
        {
            let mut s = mock.state.lock().unwrap();
            s.fail_cleanup = false;
            s.redirect_bad = false;
            // Fail the fresh provision, after --restart restores the old objects.
            s.forbidden = "access/organizations".into();
        }
        o.restart = true;
        perform(&mock, &o).unwrap_err();
        assert!(!path.exists());
        assert_eq!(mock.objects(), before);
    }
}

#[test]
fn resume_refuses_unrelated_old_tunnel_but_restart_leaves_it_untouched() {
    for restart in [false, true] {
        let mock = Mock::new();
        let dir = test_directory();
        let mut o = options_at(dir.path());
        mock.state.lock().unwrap().redirect_failures = 3;
        perform(&mock, &o).unwrap_err();
        let path = files::resume_path(&o.hub);
        let mut state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let id = "00000000-0000-0000-0000-000000000099";
        let old = format!("/accounts/{ACCOUNT}/cfd_tunnel/{id}");
        state["old"] = json!([old]);
        fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
        mock.state.lock().unwrap().objects.insert(
            old.clone(),
            json!({"id":id,"name":"unrelated","config_src":"local"}),
        );
        mock.state.lock().unwrap().trace.clear();
        let before = mock.objects();
        o.restart = restart;
        if restart {
            mock.state.lock().unwrap().forbidden = "access/organizations".into();
            perform(&mock, &o).unwrap_err();
            assert_eq!(mock.objects().get(&old), before.get(&old));
            assert!(!mock.trace().iter().any(|request| request.ends_with(&old)));
            assert!(!path.exists());
        } else {
            let error = perform(&mock, &o).unwrap_err();
            assert!(error.contains("old tunnel ownership"), "{error}");
            assert_eq!(mock.objects(), before);
            assert!(mock.trace().iter().all(|r| r.starts_with("GET ")));
            assert!(path.exists());
        }
    }
}

#[test]
fn resume_refuses_tampered_undo_targets_and_widened_rotation_restore_bodies() {
    for tamper in 0..10 {
        for restart in [false, true] {
            let mock = Mock::new();
            let dir = test_directory();
            let mut o = options_at(dir.path());
            perform(&mock, &o).unwrap();
            o.force = true;
            mock.state.lock().unwrap().redirect_failures = 3;
            perform(&mock, &o).unwrap_err();
            let path = files::resume_path(&o.hub);
            let mut state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            if tamper < 2 {
                state["undo"][tamper + 1]["path"] = format!(
                    "/accounts/{ACCOUNT}/access/{}/unrelated",
                    if tamper == 0 { "apps" } else { "policies" }
                )
                .into();
            } else {
                let index = if tamper == 2 { 2 } else { 1 };
                let mut body: Value =
                    serde_json::from_str(state["undo"][index]["body"].as_str().unwrap()).unwrap();
                match tamper {
                    2 => body["include"] = json!([{"everyone":{}}]),
                    3 => body["domain"] = "invalid/host".into(),
                    4 => {
                        body["policies"] =
                            json!([{"decision":"bypass","include":[{"everyone":{}}]}]);
                    }
                    5 => body["policies"] = json!([{"id":"foreign","precedence":1}]),
                    6 => {
                        body["policies"] =
                            json!([{"id":state["apps"][0][1],"precedence":1,"decision":"bypass"}]);
                    }
                    7 => body["policies"] = json!([{"id":state["apps"][0][1],"precedence":1.5}]),
                    8 => {
                        body["policies"] = json!([{"id":state["apps"][0][1],"precedence":1},{"id":state["apps"][0][1],"precedence":2}]);
                    }
                    _ => body["policies"] = json!({"id":state["apps"][0][1],"precedence":1}),
                }
                state["undo"][index]["body"] = body.to_string().into();
            }
            fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
            let before = mock.objects();
            mock.state.lock().unwrap().trace.clear();
            o.restart = restart;
            assert!(
                perform(&mock, &o)
                    .unwrap_err()
                    .contains("Invalid resume resource")
            );
            assert!(mock.trace().is_empty());
            assert_eq!(mock.objects(), before);
            assert!(path.exists());
        }
    }
}

#[test]
fn changed_rotation_restore_shapes_allow_resume_and_restart() {
    for restart in [false, true] {
        for shape in [0, 1, 2] {
            let mock = Mock::new();
            let dir = test_directory();
            let mut o = options_at(dir.path());
            perform(&mock, &o).unwrap();
            {
                let mut s = mock.state.lock().unwrap();
                let policies = s.objects.clone();
                if shape == 1 {
                    s.objects.retain(|path, _| !path.contains("/policies/"));
                }
                for (path, body) in &mut s.objects {
                    if path.contains("/access/") {
                        body["session_duration"] = "24h".into();
                        body["mfa_config"] = json!({"allowed_authenticators":["totp"]});
                        if !path.contains("/policies/") {
                            match shape {
                                0 => (),
                                1 => body["policies"] = json!([]),
                                _ => {
                                    let policy = policies
                                        .iter()
                                        .find(|(key, _)| {
                                            key.starts_with(&format!("{path}/policies/"))
                                        })
                                        .unwrap()
                                        .1;
                                    body["policies"] = json!([{"id":policy["id"],"precedence":7}]);
                                }
                            }
                        }
                    }
                }
            }
            let before = mock.objects();
            o.force = true;
            o.ui = "new-ui.example.invalid".into();
            o.ssh = "new-ssh.example.invalid".into();
            o.email = "new-owner@example.invalid".into();
            mock.state.lock().unwrap().redirect_failures = 3;
            let error = perform(&mock, &o).unwrap_err();
            assert!(
                error.contains("Kept in Cloudflare"),
                "shape {shape}: {error}"
            );
            let path = files::resume_path(&o.hub);
            let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let tunnel = saved["hub"]["tunnel_id"].as_str().unwrap();
            o.restart = restart;
            {
                let mut s = mock.state.lock().unwrap();
                s.redirect_failures = 0;
                s.trace.clear();
                if restart {
                    s.forbidden = "access/organizations".into();
                }
            }
            if restart {
                perform(&mock, &o).unwrap_err();
                assert!(!path.exists());
                assert_eq!(mock.objects(), before);
            } else {
                perform(&mock, &o).unwrap();
                assert_eq!(
                    files::read_block(&o.hub).unwrap().cloudflare.tunnel_id,
                    tunnel
                );
                assert!(
                    mock.trace()
                        .iter()
                        .all(|r| r.starts_with("GET ") || r.starts_with("DELETE "))
                );
            }
        }
    }
}

#[test]
fn resume_rejects_new_or_duplicate_old_tunnels_and_invalid_dns_restore() {
    for tamper in 0..7 {
        for restart in [false, true] {
            let mock = Mock::new();
            let dir = test_directory();
            let mut o = options_at(dir.path());
            perform(&mock, &o).unwrap();
            o.force = true;
            mock.state.lock().unwrap().redirect_failures = 3;
            perform(&mock, &o).unwrap_err();
            let path = files::resume_path(&o.hub);
            let mut state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            if tamper == 0 {
                state["old"] = json!([format!(
                    "/accounts/{ACCOUNT}/cfd_tunnel/{}",
                    state["hub"]["tunnel_id"].as_str().unwrap()
                )]);
            } else if tamper == 1 {
                state["old"] = json!([state["old"][0], state["old"][0]]);
            } else {
                let undo = state["undo"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|undo| undo["path"].as_str().unwrap().contains("/dns_records/"))
                    .unwrap();
                let mut body: Value = serde_json::from_str(undo["body"].as_str().unwrap()).unwrap();
                match tamper {
                    2 => body["type"] = "TXT".into(),
                    3 => body["name"] = "other.example.invalid".into(),
                    4 => body["content"] = "unrelated.cfargotunnel.com".into(),
                    5 => body["proxied"] = false.into(),
                    _ => body["content"] = "arbitrary.invalid".into(),
                }
                undo["body"] = body.to_string().into();
            }
            fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
            mock.state.lock().unwrap().trace.clear();
            o.restart = restart;
            assert!(
                perform(&mock, &o)
                    .unwrap_err()
                    .contains("Invalid resume resource")
            );
            assert!(mock.trace().is_empty());
        }
    }
}

#[test]
fn edited_prior_policy_is_refused_before_any_change() {
    for require in [false, true] {
        let mock = Mock::new();
        let dir = test_directory();
        let mut o = options_at(dir.path());
        perform(&mock, &o).unwrap();
        {
            let mut s = mock.state.lock().unwrap();
            for (path, body) in &mut s.objects {
                if path.contains("/policies/") {
                    if require {
                        body["require"] = json!([{"email_domain":{"domain":"example.invalid"}}]);
                    } else {
                        body["include"]
                            .as_array_mut()
                            .unwrap()
                            .push(json!({"email":{"email":"second@example.invalid"}}));
                    }
                }
            }
            s.trace.clear();
        }
        let before = mock.objects();
        o.force = true;
        let error = perform(&mock, &o).unwrap_err();
        assert!(error.contains("Nothing was changed"), "{error}");
        assert_eq!(mock.objects(), before);
        assert!(mock.trace().iter().all(|r| r.starts_with("GET ")));
        assert!(!files::resume_path(&o.hub).exists());
    }
}

#[test]
fn non_proxied_prior_dns_is_refused_before_any_change() {
    let mock = Mock::new();
    let dir = test_directory();
    let mut o = options_at(dir.path());
    perform(&mock, &o).unwrap();
    {
        let mut s = mock.state.lock().unwrap();
        for (path, body) in &mut s.objects {
            if path.contains("/dns_records/") {
                body["proxied"] = false.into();
            }
        }
        s.trace.clear();
    }
    let before = mock.objects();
    o.force = true;
    let error = perform(&mock, &o).unwrap_err();
    assert!(error.contains("set to DNS only"), "{error}");
    assert!(error.contains("Turn proxying back on"), "{error}");
    assert!(error.contains("Nothing was changed"), "{error}");
    assert_eq!(mock.objects(), before);
    assert!(mock.trace().iter().all(|r| r.starts_with("GET ")));
    assert!(!files::resume_path(&o.hub).exists());
}

#[test]
fn zone_change_rotation_checkpoint_allows_resume_and_restart() {
    for restart in [false, true] {
        let mock = Mock::new();
        let dir = test_directory();
        let mut o = options_at(dir.path());
        perform(&mock, &o).unwrap();
        let before = mock.objects();
        o.force = true;
        o.zone = "new.invalid".into();
        o.ui = "ui.new.invalid".into();
        o.ssh = "ssh.new.invalid".into();
        {
            let mut s = mock.state.lock().unwrap();
            s.zone_name = Some(o.zone.clone());
            s.redirect_failures = 3;
        }
        let error = perform(&mock, &o).unwrap_err();
        assert!(error.contains("Kept in Cloudflare"), "{error}");
        let path = files::resume_path(&o.hub);
        let state = files::resume_state(&files::resume_output(&o.hub).unwrap())
            .unwrap()
            .unwrap();
        state.matches(&o).unwrap();
        o.restart = restart;
        {
            let mut s = mock.state.lock().unwrap();
            s.redirect_failures = 0;
            if restart {
                s.forbidden = "access/organizations".into();
            }
        }
        if restart {
            perform(&mock, &o).unwrap_err();
            assert_eq!(mock.objects(), before);
        } else {
            perform(&mock, &o).unwrap();
            assert_eq!(
                files::read_block(&o.hub).unwrap().cloudflare.tunnel_id,
                state.hub.tunnel_id
            );
        }
        assert!(!path.exists());
    }
}

#[test]
fn invalid_fresh_checkpoint_is_never_published_and_rolls_back() {
    let mock = Mock::new();
    let dir = test_directory();
    let mut o = options_at(dir.path());
    perform(&mock, &o).unwrap();
    {
        let mut s = mock.state.lock().unwrap();
        s.objects.retain(|path, _| !path.contains("/policies/"));
        // Simulate a PUT response naming a different app from the one updated.
        // Read-back still succeeds, but the undo target cannot bind to that app.
        s.app_put_alias = true;
        s.trace.clear();
    }
    let before = mock.objects();
    let hub = fs::read(&o.hub).unwrap();
    let ssh = fs::read(&o.ssh_config).unwrap();
    o.force = true;
    let mut published = false;
    let hub_output = files::Output::prepare(&o.hub, true, true).unwrap();
    let error = execute_progress(&mock.api(), &o, hub_output, None, &mut |_| {
        published |= files::resume_path(&o.hub).exists();
    })
    .unwrap_err();
    assert!(
        error.contains("Internal checkpoint check failed"),
        "{error}"
    );
    assert!(error.contains("Changes were undone"), "{error}");
    assert!(!published);
    assert!(!files::resume_path(&o.hub).exists());
    assert_eq!(mock.objects(), before);
    assert_eq!(fs::read(&o.hub).unwrap(), hub);
    assert_eq!(fs::read(&o.ssh_config).unwrap(), ssh);
    assert!(!mock.trace().iter().any(|r| r.contains("/redirect/")));
}
