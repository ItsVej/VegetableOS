//! Host-only GitHub App onboarding. Never serialize credentials into owner responses.
use serde_json::{Value, json};
use std::time::Duration;

pub fn manifest(origin: &str, state: &str, organization: &str) -> Result<Value, String> {
    if !origin.starts_with("https://")
        || origin[8..].contains(['/', '?', '#'])
        || !organization
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || organization.len() > 39
    {
        return Err("invalid GitHub destination".into());
    }
    let endpoint = if organization.is_empty() {
        "https://github.com/settings/apps/new".into()
    } else {
        format!("https://github.com/organizations/{organization}/settings/apps/new")
    };
    Ok(
        json!({"action":format!("{endpoint}?state={state}"),"manifest":{
        "name":app_name(state), "url":origin,
        "redirect_url":format!("{origin}/?github_callback=1"),
        "setup_url":format!("{origin}/?github_installed=1"),
        "public":false,"hook_attributes":{"url":origin,"active":false},
        "default_permissions":{"contents":"write","metadata":"read"},"default_events":[]}}),
    )
}
// GitHub App settings: names are globally unique and at most 34 characters.
// https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/registering-a-github-app
// The callback state supplies a random fleet-flow suffix; the owner can edit the form.
fn app_name(state: &str) -> String {
    format!(
        "VegetableOS publisher-{}",
        state.chars().take(12).collect::<String>()
    )
}
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .max_redirects(0)
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .new_agent()
}
pub fn convert(base: &str, code: &str) -> Result<Value, String> {
    if code.is_empty() || code.len() > 256 || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("invalid manifest code".into());
    }
    let value = agent()
        .post(format!("{base}/app-manifests/{code}/conversions"))
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "VegetableOS-publisher")
        .send_empty()
        .map_err(|_| "GitHub conversion failed")?
        .body_mut()
        .read_to_string()
        .map_err(|_| "invalid GitHub conversion")?;
    let value: Value = serde_json::from_str(&value).map_err(|_| "invalid GitHub conversion")?;
    validate(&value)?;
    Ok(
        json!({"id":value["id"],"slug":value["slug"],"pem":value["pem"],"permissions":value["permissions"]}),
    )
}
pub fn validate(value: &Value) -> Result<(), String> {
    if value["id"].as_u64().is_none_or(|id| id == 0)
        || value["slug"].as_str().is_none_or(|s| {
            s.is_empty()
                || s.len() > 100
                || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        || ["pem"]
            .iter()
            .any(|k| value[k].as_str().is_none_or(str::is_empty))
        || value["permissions"] != json!({"contents":"write","metadata":"read"})
    {
        return Err("invalid GitHub App credentials or permissions".into());
    }
    Ok(())
}
/// Redacted metadata only. Installation tokens are scoped, used, then revoked server-side.
pub fn discover(base: &str, id: u64, key: &std::path::Path) -> Result<Value, String> {
    const MAX_PAGES: u64 = 100;
    let jwt = crate::app_jwt(id, key)?;
    let mut result = Vec::new();
    let mut rows = Vec::new();
    for page in 1..=MAX_PAGES {
        let value = agent()
            .get(format!("{base}/app/installations?per_page=100&page={page}"))
            .header("Authorization", &format!("Bearer {jwt}"))
            .header("User-Agent", "VegetableOS-publisher")
            .call()
            .map_err(|_| "GitHub installation refresh failed; retry later")?
            .body_mut()
            .read_to_string()
            .map_err(|_| "invalid GitHub installations")?;
        let value: Value = serde_json::from_str(&value).map_err(|_| "invalid installations")?;
        let batch = value.as_array().ok_or("invalid installations")?;
        rows.extend(batch.iter().cloned());
        if batch.len() < 100 {
            break;
        }
        if page == MAX_PAGES {
            return Err("GitHub inventory exceeds 10000 installations".into());
        }
    }
    for row in rows {
        let iid = row["id"].as_u64().ok_or("invalid installation")?;
        let note = if row["suspended_at"] != Value::Null {
            Some("Installation suspended on GitHub")
        } else if row["permissions"] != json!({"contents":"write","metadata":"read"}) {
            Some("Installation permissions differ from the publisher App")
        } else {
            None
        };
        if let Some(note) = note {
            result.push(json!({"id":iid,"note":note,"repositories":[]}));
            continue;
        }
        let response = agent()
            .post(format!("{base}/app/installations/{iid}/access_tokens"))
            .header("Authorization", &format!("Bearer {jwt}"))
            .header("User-Agent", "VegetableOS-publisher")
            .header("Content-Type", "application/json")
            .send(json!({"permissions":{"metadata":"read"}}).to_string())
            .map_err(|_| "GitHub repository access failed")?
            .body_mut()
            .read_to_string()
            .map_err(|_| "invalid GitHub token")?;
        let mut response: Value = serde_json::from_str(&response).map_err(|_| "invalid token")?;
        let token = response["token"]
            .take()
            .as_str()
            .ok_or("invalid GitHub token")?
            .to_owned();
        let repositories =
            (|| -> Result<Value, String> {
                let mut repositories = Vec::new();
                for page in 1..=MAX_PAGES {
                    let value = agent()
                        .get(format!(
                            "{base}/installation/repositories?per_page=100&page={page}"
                        ))
                        .header("Authorization", &format!("Bearer {token}"))
                        .header("User-Agent", "VegetableOS-publisher")
                        .call()
                        .map_err(|_| "GitHub repository refresh failed; retry later")?
                        .body_mut()
                        .read_to_string()
                        .map_err(|_| "invalid GitHub repositories")?;
                    let value: Value =
                        serde_json::from_str(&value).map_err(|_| "invalid repositories")?;
                    let batch = value["repositories"]
                        .as_array()
                        .ok_or("invalid repositories")?;
                    repositories.extend(batch.iter().map(
                        |r| json!({"name":r["full_name"],"default_branch":r["default_branch"]}),
                    ));
                    if batch.len() < 100 {
                        return Ok(json!(repositories));
                    }
                }
                Err("GitHub inventory exceeds 10000 repositories per installation".into())
            })();
        let _ = agent()
            .delete(format!("{base}/installation/token"))
            .header("Authorization", &format!("Bearer {token}"))
            .header("User-Agent", "VegetableOS-publisher")
            .call();
        result.push(json!({"id":iid,"repositories":repositories?}));
    }
    Ok(json!(result))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn form_has_only_required_permissions_and_inactive_webhooks() {
        assert_eq!(app_name(&"a".repeat(64)).len(), 34);
        assert_ne!(app_name("0123456789ab"), app_name("0123456789ac"));
        let f = manifest("https://canopy.example", "abc", "my-org").unwrap();
        assert_eq!(
            f["action"],
            "https://github.com/organizations/my-org/settings/apps/new?state=abc"
        );
        assert_eq!(
            f["manifest"]["default_permissions"],
            json!({"contents":"write","metadata":"read"})
        );
        assert_eq!(f["manifest"]["hook_attributes"]["active"], false);
        assert_eq!(
            f["manifest"]["redirect_url"],
            "https://canopy.example/?github_callback=1"
        );
        assert!(manifest("https://canopy.example", "abc", "../bad").is_err());
    }
}

#[cfg(test)]
mod conversion_tests {
    use super::*;
    use std::io::{Read, Write};
    #[test]
    fn conversion_posts_to_local_mock_and_never_echoes_secret_errors() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for status in ["200 OK", "201 Created", "202 Accepted", "400 Bad Request"] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0; 4096];
                let n = stream.read(&mut buffer).unwrap();
                assert!(
                    std::str::from_utf8(&buffer[..n])
                        .unwrap()
                        .starts_with("POST /app-manifests/abc123/conversions HTTP/1.1")
                );
                let mut body = json!({"id":42,"slug":"test-app","pem":"SYNTHETIC-PRIVATE-KEY","client_id":"id","client_secret":"SYNTHETIC-CLIENT-SECRET","webhook_secret":"SYNTHETIC-HOOK","permissions":{"contents":"write","metadata":"read"}});
                if status == "201 Created" {
                    body["webhook_secret"] = Value::Null;
                    body.as_object_mut().unwrap().remove("client_secret");
                }
                if status == "202 Accepted" {
                    for key in ["client_id", "client_secret", "webhook_secret"] {
                        body.as_object_mut().unwrap().remove(key);
                    }
                }
                let body = body.to_string();
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let value = convert(&base, "abc123").unwrap();
        assert_eq!(value["id"], 42);
        for field in ["client_id", "client_secret", "webhook_secret"] {
            assert!(value.get(field).is_none());
        }
        assert!(convert(&base, "abc123").is_ok());
        assert!(convert(&base, "abc123").is_ok());
        let error = convert(&base, "abc123").unwrap_err();
        assert_eq!(error, "GitHub conversion failed");
        assert!(!error.contains("SYNTHETIC"));
        server.join().unwrap();
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::*;
    use std::io::{Read, Write};
    #[test]
    fn host_discovers_installations_and_repositories_without_returning_tokens() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("app.pem");
        assert!(
            std::process::Command::new("openssl")
                .args(["genrsa", "-out"])
                .arg(&key)
                .arg("2048")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap()
                .success()
        );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let responses = [
                (
                    "GET /app/installations?per_page=100&page=1",
                    json!((0..100).map(|id| if id == 9 {
                        json!({"id":9,"suspended_at":null,"permissions":{"contents":"write","metadata":"read"}})
                    } else { json!({"id":id,"suspended_at":"2026-01-01","permissions":{}}) }).collect::<Vec<_>>()),
                ),
                (
                    "GET /app/installations?per_page=100&page=2",
                    json!([{"id":101,"suspended_at":null,"permissions":{"metadata":"read"}}]),
                ),
                (
                    "POST /app/installations/9/access_tokens",
                    json!({"token":"synthetic-token"}),
                ),
                (
                    "GET /installation/repositories?per_page=100&page=1",
                    json!({"total_count":101,"repositories":(0..100).map(|id| json!({"id":id,"full_name":format!("owner/repo-{id}"),"default_branch":"main"})).collect::<Vec<_>>()}),
                ),
                (
                    "GET /installation/repositories?per_page=100&page=2",
                    json!({"total_count":101,"repositories":[{"id":100,"full_name":"owner/last","default_branch":"main"}]}),
                ),
                ("DELETE /installation/token", json!({})),
            ];
            for (path, body) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut bytes = Vec::new();
                let mut byte = [0];
                while !bytes.ends_with(b"\r\n\r\n") {
                    stream.read_exact(&mut byte).unwrap();
                    bytes.push(byte[0]);
                }
                let headers = String::from_utf8(bytes).unwrap();
                assert!(headers.starts_with(path));
                if path.contains("repositories") || path.starts_with("DELETE") {
                    assert!(
                        headers
                            .to_ascii_lowercase()
                            .contains("authorization: bearer synthetic-token")
                    );
                }
                if path.starts_with("POST") {
                    let length = headers
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|s| s.parse::<usize>().ok())
                        })
                        .unwrap();
                    let mut body = vec![0; length];
                    stream.read_exact(&mut body).unwrap();
                    assert_eq!(
                        serde_json::from_slice::<Value>(&body).unwrap(),
                        json!({"permissions":{"metadata":"read"}})
                    );
                }
                let body = body.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let result = discover(&base, 42, &key).unwrap();
        let rows = result.as_array().unwrap();
        assert_eq!(rows.len(), 101);
        assert_eq!(rows[9]["repositories"].as_array().unwrap().len(), 101);
        assert_eq!(rows[9]["repositories"][100]["name"], "owner/last");
        assert!(rows[0]["note"].as_str().unwrap().contains("suspended"));
        assert!(rows[100]["note"].as_str().unwrap().contains("permissions"));
        assert!(!result.to_string().contains("synthetic-token"));
        server.join().unwrap();
    }
}
