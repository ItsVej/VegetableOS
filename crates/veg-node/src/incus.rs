//! Only veg-node talks to Incus. This private module fixes the local root socket;
//! no remote, TCP transport, trust password, socket option or guest exposure.
//! curl is already in the Fedora host: reuse its HTTP framing and deadlines.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    cell::Cell,
    collections::BTreeMap,
    process::Command,
    time::{Duration, Instant},
};

#[cfg(test)]
type TestApi = Box<dyn FnMut(&str, &str) -> Result<Option<serde_json::Value>, String>>;
// The body of the last change that was asked of `TEST_API`.
#[cfg(test)]
thread_local! { pub(crate) static TEST_BODY: std::cell::RefCell<Option<serde_json::Value>> = const { std::cell::RefCell::new(None) }; }
#[cfg(test)]
thread_local! { pub(crate) static TEST_API: std::cell::RefCell<Option<TestApi>> = const { std::cell::RefCell::new(None) }; }

const SOCKET: &str = "/run/incus/unix.socket";

thread_local! {
    static REQUEST_DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
}

// The desktop validates several Incus resources while holding the lifecycle lock.
// Apply one budget to all of those requests, leaving other Incus callers alone.
pub(crate) fn within<T>(duration: Duration, read: impl FnOnce() -> T) -> T {
    struct Restore(Option<Instant>);
    impl Drop for Restore {
        fn drop(&mut self) {
            REQUEST_DEADLINE.set(self.0);
        }
    }
    let deadline = Instant::now() + duration;
    let previous = REQUEST_DEADLINE.get();
    REQUEST_DEADLINE.set(Some(previous.map_or(deadline, |outer| outer.min(deadline))));
    let _restore = Restore(previous);
    read()
}

#[test]
fn expired_incus_request_budget_fails_before_using_the_socket() {
    within(Duration::ZERO, || {
        assert_eq!(
            raw("GET", "/", None).unwrap_err(),
            "Incus request deadline exceeded"
        );
        within(Duration::from_secs(1), || {
            assert_eq!(
                raw("GET", "/", None).unwrap_err(),
                "Incus request deadline exceeded"
            );
        });
    });
    assert!(REQUEST_DEADLINE.get().is_none());
}

pub(crate) fn console_image(instance: &str) -> Result<Option<Vec<u8>>, String> {
    let result = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--fail",
            "--silent",
            "--noproxy",
            "*",
            "--proto",
            "=http",
            "--max-time",
            "3",
            "--max-filesize",
        ])
        // Bound the local capture separately from the much smaller relay frame.
        .arg((68 * 1024 * 1024).to_string())
        .args(["--unix-socket", SOCKET])
        .arg(format!(
            "http://localhost/1.0/instances/{instance}/console?project=default&type=vga"
        ))
        .output()
        .map_err(|_| "display unavailable")?;
    match result.status.code() {
        Some(0) => Ok(Some(result.stdout)),
        Some(63) => Ok(None), // Above the local limit even for a 4096 × 4096 RGBA screenshot.
        _ => Err("display unavailable".into()),
    }
}

#[derive(Debug, Deserialize)]
pub struct Server {
    pub config: BTreeMap<String, serde_json::Value>,
    pub environment: Environment,
}
#[derive(Debug, Deserialize)]
pub struct Environment {
    pub server_name: String,
    pub server_clustered: bool,
    pub addresses: Vec<String>,
}
#[derive(Debug, Deserialize)]
pub struct StoragePool {
    pub name: String,
    pub driver: String,
    pub status: String,
    pub config: BTreeMap<String, String>,
}
#[derive(Debug, Serialize)]
pub struct NewStoragePool {
    pub name: String,
    pub driver: String,
    pub config: BTreeMap<String, String>,
}
#[derive(Debug, Deserialize)]
pub struct Resources {
    pub space: Space,
}
#[derive(Debug, Deserialize)]
pub struct Space {
    pub total: u64,
    // Incus uses omitempty for zero resource counters. LVM usage is mandatory.
    #[serde(default)]
    pub used: u64,
}
#[derive(Debug, Deserialize)]
struct Response {
    #[serde(rename = "type")]
    kind: String,
    status_code: u16,
    #[serde(default)]
    error_code: u16,
    #[serde(default)]
    error: String,
    metadata: serde_json::Value,
}

fn decode<T: DeserializeOwned>(body: &[u8], missing_ok: bool) -> Result<Option<T>, String> {
    let response: Response =
        serde_json::from_slice(body).map_err(|e| format!("invalid Incus REST response: {e}"))?;
    if response.kind == "error" && response.error_code == 404 && missing_ok {
        return Ok(None);
    }
    if response.kind != "sync" || response.status_code != 200 || response.error_code != 0 {
        return Err(format!(
            "Incus REST {} (status {}, error {}): {}",
            response.kind, response.status_code, response.error_code, response.error
        ));
    }
    serde_json::from_value(response.metadata)
        .map(Some)
        .map_err(|e| format!("invalid Incus REST metadata: {e}"))
}

fn raw(method: &str, path: &str, body: Option<&serde_json::Value>) -> Result<Vec<u8>, String> {
    let timeout = if let Some(deadline) = REQUEST_DEADLINE.get() {
        let remaining = deadline
            .saturating_duration_since(Instant::now())
            .as_millis();
        if remaining == 0 {
            return Err("Incus request deadline exceeded".into());
        }
        format!("{}.{:03}", remaining / 1000, remaining % 1000)
    } else {
        "330".into()
    };
    let mut command = Command::new("/usr/bin/curl");
    // -q MUST be first: never load root's curlrc, proxy, redirect or auth config.
    command.args([
        "-q",
        "--silent",
        "--show-error",
        "--noproxy",
        "*",
        "--proxy",
        "",
        "--proto",
        "=http",
        "--connect-timeout",
        "3",
        "--max-time",
        &timeout,
        "--max-filesize",
        "1048576",
        "--unix-socket",
        SOCKET,
        "--request",
        method,
        "--header",
        "Content-Type: application/json",
    ]);
    if let Some(body) = body {
        command
            .arg("--data-raw")
            .arg(serde_json::to_string(body).map_err(|e| e.to_string())?);
    }
    let result = command
        .arg(format!("http://localhost/1.0{path}"))
        .output()
        .map_err(|e| format!("Incus local socket: {e}; start incus.service explicitly"))?;
    if !result.status.success() {
        return Err(format!(
            "Incus local socket {method} {path}: {}; start incus.service explicitly if stopped",
            String::from_utf8_lossy(&result.stderr).trim()
        ));
    }
    Ok(result.stdout)
}
fn request<T: DeserializeOwned>(
    method: &str,
    path: &str,
    body: Option<&serde_json::Value>,
    missing_ok: bool,
) -> Result<Option<T>, String> {
    decode(&raw(method, path, body)?, missing_ok)
}

/// A slow disk can need many minutes. The hub gives up on a machine's answer after 880 seconds.
const OPERATION_LIMIT: Duration = Duration::from_mins(13);

/// A wait that runs out returns the operation as it is, still running and without an error.
/// That is slow, not refused: never report work that goes on as failed.
fn finished(
    limit: Duration,
    mut wait: impl FnMut(u64) -> Result<serde_json::Value, String>,
) -> Result<serde_json::Value, String> {
    let deadline = Instant::now() + limit;
    loop {
        let left = deadline.saturating_duration_since(Instant::now()).as_secs();
        let operation = wait(left.clamp(1, 300))?;
        let running = operation["status_code"]
            .as_u64()
            .is_some_and(|code| (100..200).contains(&code))
            && operation["err"].as_str() == Some("");
        if !running {
            return Ok(operation);
        }
        if Instant::now() >= deadline {
            return Err(crate::workspace::BUSY.into());
        }
    }
}

/// Wait for Incus's async operation over the same fixed root-only Unix socket.
pub fn api(
    method: &str,
    path: &str,
    body: Option<&serde_json::Value>,
    missing_ok: bool,
) -> Result<Option<serde_json::Value>, String> {
    api_within(OPERATION_LIMIT, method, path, body, missing_ok)
}
/// For work that nobody waits for.
pub(crate) fn api_within(
    limit: Duration,
    method: &str,
    path: &str,
    body: Option<&serde_json::Value>,
    missing_ok: bool,
) -> Result<Option<serde_json::Value>, String> {
    #[cfg(test)]
    if let Some(result) = TEST_API.with(|f| f.borrow_mut().as_mut().map(|f| f(method, path))) {
        if method != "GET" {
            TEST_BODY.replace(body.cloned());
        }
        return result;
    }
    let bytes = raw(method, path, body)?;
    let response: Response = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if response.kind != "async" {
        return decode(&bytes, missing_ok);
    }
    let id = response.metadata["id"]
        .as_str()
        .ok_or("Incus operation has no id")?;
    if id.len() != 36 || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return Err("invalid Incus operation id".into());
    }
    let operation = finished(limit, |seconds| {
        request::<serde_json::Value>(
            "GET",
            &format!("/operations/{id}/wait?timeout={seconds}"),
            None,
            false,
        )?
        .ok_or_else(|| "missing Incus operation".to_string())
    })?;
    if operation["status_code"] != 200 || operation["err"].as_str().is_none_or(|e| !e.is_empty()) {
        return Err(format!(
            "Incus operation did not succeed (status {}): {}",
            operation["status_code"], operation["err"]
        ));
    }
    Ok(Some(operation))
}

pub fn server() -> Result<Server, String> {
    request("GET", "", None, false)?.ok_or("Incus server unavailable".into())
}
pub fn pool() -> Result<Option<StoragePool>, String> {
    request("GET", "/storage-pools/workspaces", None, true)
}
pub fn create(pool: &NewStoragePool) -> Result<(), String> {
    request::<serde_json::Value>(
        "POST",
        "/storage-pools",
        Some(&serde_json::to_value(pool).map_err(|e| e.to_string())?),
        false,
    )?;
    Ok(())
}
pub fn resources() -> Result<Resources, String> {
    request("GET", "/storage-pools/workspaces/resources", None, false)?
        .ok_or("Incus storage resources unavailable".into())
}

/// Raw `OpenMetrics` is not wrapped in an Incus JSON response.
pub(crate) fn metrics() -> Result<String, String> {
    let output = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--noproxy",
            "*",
            "--proxy",
            "",
            "--proto",
            "=http",
            "--max-time",
            "10",
            "--max-filesize",
            "1048576",
            "--unix-socket",
            SOCKET,
            "http://localhost/1.0/metrics",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() || output.stdout.len() > 1_048_576 {
        return Err("Incus metrics unavailable".into());
    }
    // Reject only the non-UTF-8 line, preserving other VMs in the scrape.
    Ok(metrics_text(&output.stdout))
}
fn metrics_text(bytes: &[u8]) -> String {
    bytes
        .split(|b| *b == b'\n')
        .filter_map(|line| std::str::from_utf8(line).ok())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slow_work_is_waited_for_and_never_called_refused() {
        let running = serde_json::json!({"status_code":103,"err":""});
        let done = serde_json::json!({"status_code":200,"err":""});
        let mut answers = vec![
            done.clone(),
            running.clone(),
            running.clone(),
            running.clone(),
        ];
        let operation = finished(Duration::from_mins(13), |seconds| {
            assert!((1..=300).contains(&seconds));
            Ok(answers.pop().unwrap())
        });
        assert_eq!(operation, Ok(done));
        assert_eq!(
            finished(Duration::ZERO, |_| Ok(running.clone())),
            Err(crate::workspace::BUSY.into())
        );
        let failed = serde_json::json!({"status_code":400,"err":"no space"});
        assert_eq!(finished(Duration::ZERO, |_| Ok(failed.clone())), Ok(failed));
    }
    #[test]
    fn errors_missing_and_malformed_responses_are_distinct() {
        let resources = decode::<Resources>(
            br#"{"type":"sync","status_code":200,"metadata":{"space":{"total":1000,"used":850}}}"#,
            false,
        )
        .unwrap()
        .unwrap();
        assert_eq!((resources.space.used, resources.space.total), (850, 1000));
        let empty = decode::<Resources>(
            br#"{"type":"sync","status_code":200,"metadata":{"space":{"total":1000}}}"#,
            false,
        )
        .unwrap()
        .unwrap();
        assert_eq!(empty.space.used, 0);
        let absent = br#"{"type":"error","status_code":404,"error_code":404,"error":"absent","metadata":null}"#;
        assert!(decode::<StoragePool>(absent, true).unwrap().is_none());
        assert!(decode::<StoragePool>(absent, false).is_err());
        for bad in [
            br"{}".as_slice(),
            br#"{"type":"async","status_code":100,"metadata":{}}"#,
            br#"{"type":"sync","status_code":200,"metadata":{}}"#,
        ] {
            assert!(decode::<StoragePool>(bad, false).is_err());
        }
    }
}

#[cfg(test)]
mod metrics_encoding_tests {
    #[test]
    fn invalid_utf8_only_drops_its_own_line() {
        assert_eq!(
            super::metrics_text(b"good 1\nbad\xff 2\nneighbor 3"),
            "good 1\nneighbor 3"
        );
    }
}
