//! Host-only repository scale-set admission. Resource refusals retry in the
//! provider wrapper without returning a fabricated or errored instance.
use serde::Deserialize;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Command, Stdio},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    repositories: std::collections::BTreeMap<String, Repository>,
    runner_group: String,
    memory_bytes: u64,
    reserve_bytes: u64,
    disk_gib: u64,
    node: String,
    preferred_node: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Repository {
    id: u64,
    scale_set_name: String,
    // v0.2.1 provider protocol uses <scale-set-name>-<GARM repository UUID>.
    provider_pool_id: String,
}

fn scope(repo: &Value, name: &str, expected: &Repository) -> Result<(), String> {
    if repo["id"].as_u64() != Some(expected.id)
        || repo["full_name"] != name
        || repo["private"] != true
        || repo["visibility"] != "private"
        || repo["owner"]["login"] != "ItsVej"
    {
        return Err("public, renamed or foreign repository refused".into());
    }
    Ok(())
}

fn token_fresh(expires: u64, now: u64) -> bool {
    expires > now.saturating_add(60)
}

fn github(path: &str) -> Result<Value, String> {
    let dir =
        std::env::var("CREDENTIALS_DIRECTORY").map_err(|_| "missing host credential directory")?;
    let expires = std::fs::read_to_string(format!("{dir}/github-token-expires"))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .ok_or("missing GitHub token expiry")?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "invalid host clock")?
        .as_secs();
    if !token_fresh(expires, now) {
        return Err("GitHub admission token expired or expires within 60 seconds".into());
    }
    let token = std::fs::read_to_string(format!("{dir}/github-token"))
        .map_err(|_| "missing host GitHub token")?;
    if token.trim().is_empty() || token.trim().contains(['\r', '\n', '"', '\\']) {
        return Err("invalid GitHub credential".into());
    }
    // Send credentials on stdin, never argv, environment or guest userdata.
    let mut child = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--silent",
            "--fail",
            "--write-out",
            "\n%{http_code}",
            "--noproxy",
            "*",
            "--proto",
            "=https",
            "--max-time",
            "15",
            "--max-filesize",
            "1048576",
            "--config",
            "-",
            &format!("https://api.github.com{path}"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "QUEUE: GitHub transport unavailable")?;
    writeln!(
        child.stdin.take().ok_or("missing curl stdin")?,
        "header = \"Authorization: Bearer {}\"",
        token.trim()
    )
    .map_err(|_| "QUEUE: GitHub transport unavailable")?;
    let out = child
        .wait_with_output()
        .map_err(|_| "QUEUE: GitHub transport unavailable")?;
    github_response(out.status.success(), &out.stdout)
}

fn github_response(success: bool, output: &[u8]) -> Result<Value, String> {
    let mut parts = output.rsplitn(2, |b| *b == b'\n');
    let status = parts.next().ok_or("QUEUE: missing GitHub HTTP status")?;
    let body = parts.next().ok_or("QUEUE: missing GitHub HTTP status")?;
    let status = std::str::from_utf8(status)
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("QUEUE: invalid GitHub HTTP status")?;
    if status == 0 || (500..600).contains(&status) || (!success && status < 400) {
        return Err("QUEUE: GitHub scope verification unavailable".into());
    }
    if !success || status != 200 {
        return Err("GitHub scope verification refused".into());
    }
    serde_json::from_slice(body).map_err(|_| "invalid GitHub response".into())
}

fn bootstrap_scope(request: &Value, group: &str) -> Result<(), String> {
    if request["github-runner-group"].as_str().unwrap_or("") != group {
        return Err("runner group mismatch".into());
    }
    if request["flavor"] != "vegetableos-ci"
        || (!request["extra_specs"].is_null()
            && !request["extra_specs"]
                .as_object()
                .is_some_and(|specs| specs.keys().all(|key| key == "runner_install_template")))
    {
        return Err("only the reviewed runner profile and bootstrap are permitted".into());
    }
    let image = request["image"]
        .as_str()
        .ok_or("missing runner image fingerprint")?;
    if image.len() != 64
        || !image
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || request["ssh-keys"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
        || request["user_data_options"]["enable_boot_debug"] == true
    {
        return Err("only local pinned runner images without SSH keys/debug are permitted".into());
    }
    Ok(())
}

fn repository_request<'a>(
    request: &'a Value,
    p: &'a Policy,
) -> Result<(&'a str, &'a Repository), String> {
    let name = request["repo_url"]
        .as_str()
        .and_then(|url| url.strip_prefix("https://github.com/"))
        .filter(|name| {
            name.starts_with("ItsVej/")
                && name.split('/').count() == 2
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/_.-".contains(&b))
        })
        .ok_or("organization or invalid repository registration refused")?;
    let expected = p
        .repositories
        .get(name)
        .ok_or("repository not on owner allowlist")?;
    if expected.scale_set_name.is_empty()
        || !expected
            .provider_pool_id
            .starts_with(&format!("{}-", expected.scale_set_name))
        || request["pool_id"] != expected.provider_pool_id
        || request["jit_config_enabled"] != true
    {
        return Err("scale set identity or JIT mismatch".into());
    }
    Ok((name, expected))
}

fn repository_scope(request: &Value, p: &Policy) -> Result<(), String> {
    let (name, expected) = repository_request(request, p)?;
    scope(&github(&format!("/repos/{name}"))?, name, expected)
}

fn admit(body: &[u8]) -> Result<(), String> {
    let p: Policy = serde_json::from_slice(
        &std::fs::read("/etc/vegetableos/garm-policy.json").map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let request: Value = serde_json::from_slice(body).map_err(|_| "invalid bootstrap request")?;
    bootstrap_scope(&request, &p.runner_group)?;
    // The profile is the provider's resource contract; reject drift before admission.
    let profile = crate::incus::api(
        "GET",
        "/profiles/vegetableos-ci?project=vegetableos-ci",
        None,
        false,
    )?
    .ok_or("missing runner profile")?;
    if profile["config"]["limits.memory"]
        .as_str()
        .and_then(memory_limit)
        != Some(p.memory_bytes)
        || profile["devices"]["root"]["size"] != format!("{}GiB", p.disk_gib)
        || profile["devices"]["eth0"]["network"] != "vegbr-ci"
        || profile["config"]["security.guestapi"] != "false"
    {
        return Err("runner profile differs from admission policy".into());
    }
    let devices = profile["devices"]
        .as_object()
        .ok_or("missing runner devices")?;
    if devices.keys().any(|k| k != "root" && k != "eth0")
        || profile["devices"]["root"]["source"].is_string()
        || profile["devices"]["root"]["type"] != "disk"
        || profile["devices"]["root"]["path"] != "/"
        || profile["devices"]["root"]["pool"] != "workspaces"
        || profile["devices"]["eth0"]["type"] != "nic"
    {
        return Err("runner host mounts or unexpected devices refused".into());
    }
    repository_scope(&request, &p)?;
    let mem = std::fs::read_to_string("/proc/meminfo").map_err(|e| e.to_string())?;
    let bytes = |key: &str| -> Result<u64, String> {
        let line = mem
            .lines()
            .find(|s| s.starts_with(key))
            .ok_or("missing memory metric")?;
        line.split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u64>().ok())
            .and_then(|v| v.checked_mul(1024))
            .ok_or("invalid memory metric".into())
    };
    // Count all configured VMs, including stopped and booting VMs. Unknown limits queue.
    let instances = crate::incus::api(
        "GET",
        "/instances?recursion=1&all-projects=true",
        None,
        false,
    )?
    .ok_or("missing inventory")?;
    let mut committed = 0_u64;
    for vm in instances.as_array().ok_or("invalid Incus inventory")? {
        let limit = vm["expanded_config"]["limits.memory"]
            .as_str()
            .ok_or("VM without explicit memory limit")?;
        let amount = memory_limit(limit).ok_or_else(|| format!("unsupported VM memory limit {limit:?}; use explicit bytes, MB/GB or MiB/GiB (percentages refused)"))?;
        committed = committed
            .checked_add(amount)
            .ok_or("memory commitments overflow")?;
    }
    if !crate::admission::runner_memory(
        bytes("MemAvailable:")?,
        bytes("MemTotal:")?,
        committed,
        p.memory_bytes,
        p.reserve_bytes,
    ) {
        return Err("QUEUE: insufficient memory headroom".into());
    }
    crate::pool::workspace_admit(p.disk_gib).map_err(|_| "QUEUE: storage admission refused")?;
    Ok(())
}
pub(crate) fn memory_limit(s: &str) -> Option<u64> {
    for (suffix, multiplier) in [
        ("GiB", 1024_u64.pow(3)),
        ("MiB", 1024_u64.pow(2)),
        ("GB", 1000_u64.pow(3)),
        ("MB", 1000_u64.pow(2)),
        ("", 1),
    ] {
        if let Some(n) = s.strip_suffix(suffix).and_then(|v| v.parse::<u64>().ok()) {
            return n.checked_mul(multiplier);
        }
    }
    None
}

pub fn priority() -> Result<(), String> {
    let p: Policy = serde_json::from_slice(
        &std::fs::read("/etc/vegetableos/garm-policy.json").map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "{}",
        crate::admission::runner_priority(&p.node, p.preferred_node.as_deref())
    );
    Ok(())
}

pub fn serve() -> Result<(), String> {
    if crate::init::effective_uid()? != "0" {
        return Err("GARM admission requires root".into());
    }
    let fd = rustix::io::dup(std::io::stdin()).map_err(|e| e.to_string())?;
    let mut socket = std::os::unix::net::UnixStream::from(fd);
    let cred = rustix::net::sockopt::socket_peercred(&socket).map_err(|e| e.to_string())?;
    if cred.uid.as_raw() != 0 {
        return Err("GARM admission requires root peer".into());
    }
    socket
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let result = (|| {
        let mut reader = BufReader::new((&socket).take(131_072));
        let mut line = String::new();
        reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if line != "POST /admit HTTP/1.1\r\n" {
            return Err("invalid admission request".into());
        }
        let mut length = None;
        loop {
            line.clear();
            if reader.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err("incomplete headers".into());
            }
            if line == "\r\n" {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                if k.eq_ignore_ascii_case("content-length") {
                    if length.is_some() {
                        return Err("duplicate length".into());
                    }
                    length = Some(v.trim().parse::<usize>().map_err(|_| "invalid length")?);
                }
                if k.eq_ignore_ascii_case("transfer-encoding") {
                    return Err("transfer encoding refused".into());
                }
            }
        }
        let size = length.filter(|s| *s <= 65536).ok_or("invalid body size")?;
        let mut body = vec![0; size];
        reader.read_exact(&mut body).map_err(|e| e.to_string())?;
        admit(&body)
    })();
    let (status, message) = match result {
        Ok(()) => ("200 OK", "admit"),
        Err(reason) => {
            eprintln!("GARM admission refused: {reason}");
            if reason.starts_with("QUEUE:") {
                ("429 Too Many Requests", "retry later")
            } else {
                ("403 Forbidden", "host admission refused")
            }
        }
    };
    write!(
        socket,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
        message.len()
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn scope_refuses_public_foreign_and_changed_repositories() {
        let expected = Repository {
            id: 12,
            scale_set_name: "ci".into(),
            provider_pool_id: "ci-uuid".into(),
        };
        let repo = json!({"id":12,"full_name":"ItsVej/private","private":true,"visibility":"private","owner":{"login":"ItsVej"}});
        assert!(scope(&repo, "ItsVej/private", &expected).is_ok());
        for (key, value) in [
            ("private", json!(false)),
            ("visibility", json!("public")),
            ("id", json!(13)),
            ("full_name", json!("other/private")),
        ] {
            let mut bad = repo.clone();
            bad[key] = value;
            assert!(scope(&bad, "ItsVej/private", &expected).is_err());
        }
        let mut p = Policy {
            repositories: std::collections::BTreeMap::new(),
            runner_group: String::new(),
            memory_bytes: 4,
            reserve_bytes: 4,
            disk_gib: 24,
            node: "hub".into(),
            preferred_node: None,
        };
        p.repositories.insert("ItsVej/private".into(), expected);
        let request = json!({"repo_url":"https://github.com/ItsVej/private", "pool_id":"ci-uuid", "jit_config_enabled":true});
        assert!(repository_request(&request, &p).is_ok());
        for (key, value) in [
            ("pool_id", json!("wrong-uuid")),
            ("jit_config_enabled", json!(false)),
        ] {
            let mut bad = request.clone();
            bad[key] = value;
            assert!(repository_request(&bad, &p).is_err());
        }
        for url in [
            "https://github.com/ItsVej",
            "https://github.com/ItsVej/unlisted",
            "https://github.com/foreign/private",
        ] {
            assert!(repository_scope(&json!({"repo_url":url}), &p).is_err());
        }
    }
    #[test]
    fn bootstrap_only_accepts_group_and_local_image() {
        let mut request = json!({"repo_url":"https://github.com/ItsVej", "github-runner-group":"private", "flavor":"vegetableos-ci", "image":"a".repeat(64), "extra_specs":{"runner_install_template":"#!/bin/sh\n# MetadataURL and instance token (host only)"}});
        assert!(bootstrap_scope(&request, "private").is_ok());
        request["repo_url"] = json!("https://github.com/ItsVej/public");
        assert!(bootstrap_scope(&request, "private").is_ok());
        request["repo_url"] = json!("https://github.com/ItsVej");
        assert!(bootstrap_scope(&request, "default").is_err());
        request["image"] = json!("images:ubuntu/26.04");
        assert!(bootstrap_scope(&request, "private").is_err());
        request["image"] = json!("a".repeat(64));
        for specs in [json!({}), Value::Null] {
            request["extra_specs"] = specs;
            assert!(bootstrap_scope(&request, "private").is_ok());
        }
        for specs in [
            json!({"runner_install_template":"wrapper", "other":"unsafe"}),
            json!({"other":"unsafe"}),
            json!([]),
            json!("invalid"),
        ] {
            request["extra_specs"] = specs;
            assert!(bootstrap_scope(&request, "private").is_err());
        }
    }
    #[test]
    fn github_failures_retry_only_transport_and_server_errors() {
        assert!(github_response(true, b"{}\n200").is_ok());
        for output in [b"\n000".as_slice(), b"\n500", b"\n503"] {
            assert!(
                github_response(false, output)
                    .unwrap_err()
                    .starts_with("QUEUE:")
            );
        }
        for output in [b"\n401".as_slice(), b"\n403", b"\n404"] {
            assert!(
                !github_response(false, output)
                    .unwrap_err()
                    .starts_with("QUEUE:")
            );
        }
        assert!(
            github_response(false, b"partial body\n200")
                .unwrap_err()
                .starts_with("QUEUE:")
        );
    }
    #[test]
    fn expired_or_nearly_expired_host_token_fails_closed() {
        assert!(!token_fresh(1_800_000_000, 1_800_000_001));
        assert!(!token_fresh(1_800_000_060, 1_800_000_000));
        assert!(token_fresh(1_800_003_600, 1_800_000_000));
        assert!(!token_fresh(u64::MAX, u64::MAX));
    }
    #[test]
    fn memory_limits_fail_closed() {
        assert_eq!(memory_limit("2GiB"), Some(2 * 1024_u64.pow(3)));
        assert_eq!(memory_limit("2GB"), Some(2_000_000_000));
        assert_eq!(memory_limit("512MB"), Some(512_000_000));
        assert_eq!(memory_limit("50%"), None);
        assert_eq!(memory_limit("18446744073709551615GiB"), None);
    }
}
