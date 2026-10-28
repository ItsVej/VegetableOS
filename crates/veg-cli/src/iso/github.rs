//! Public key lookup runs only on the owner's configuration machine.
use std::{io::Read, time::Duration};
use veg_common::validation::{public_key, valid_github};

const LIMIT: u64 = 128 * 1024;

pub fn fetch(username: &str) -> Result<Vec<String>, String> {
    #[cfg(test)]
    if let Ok(base) = std::env::var("VEG_TEST_GITHUB") {
        // Test binaries only; the shipped CLI has no endpoint override.
        if base.starts_with("http://127.0.0.1:") {
            return fetch_from(username, &base, false);
        }
    }
    fetch_from(username, "https://github.com", true)
}

fn fetch_from(username: &str, base: &str, https: bool) -> Result<Vec<String>, String> {
    if !valid_github(username) {
        return Err("Use a GitHub username: 1–39 letters/digits, single interior hyphens.".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(https)
        .max_redirects(0)
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .into();
    let mut response = agent.get(format!("{base}/{username}.keys")).call().map_err(|e| match e {
        ureq::Error::StatusCode(404) => "GitHub user not found (404). Check the username or choose a local key.".to_owned(),
        _ => "Could not fetch GitHub keys (network, timeout or HTTP error). Retry or choose a local key.".to_owned(),
    })?;
    if response.status() != 200 {
        return Err("GitHub returned an unexpected HTTP status.".into());
    }
    let mut text = String::new();
    response
        .body_mut()
        .as_reader()
        .take(LIMIT + 1)
        .read_to_string(&mut text)
        .map_err(|_| "Could not read GitHub keys (network, timeout or invalid UTF-8).")?;
    if text.len() as u64 > LIMIT {
        return Err("GitHub keys exceed the 128 KiB size limit.".into());
    }
    parse_keys(&text)
}

fn parse_keys(text: &str) -> Result<Vec<String>, String> {
    let mut keys = Vec::new();
    let mut seen = Vec::new();
    for line in text.lines().filter(|s| !s.trim().is_empty()) {
        let canonical = public_key(line)
            .map_err(|_| "GitHub returned a malformed or unsupported SSH public key.")?;
        if !seen.contains(&canonical) {
            seen.push(canonical);
            keys.push(line.trim().to_owned());
        }
    }
    if keys.is_empty() {
        return Err(
            "This GitHub user has no SSH public keys. Choose a local key or paste one.".into(),
        );
    }
    Ok(keys)
}

pub fn describe(text: &str) -> String {
    // Callers validate first; filter controls anyway because this reaches a terminal.
    ssh_key::PublicKey::from_openssh(text).map_or_else(
        |_| "invalid key".into(),
        |key| {
            let comment: String = key.comment().chars().filter(|c| !c.is_control()).collect();
            format!(
                "{}\n{} {}",
                key.algorithm(),
                key.fingerprint(ssh_key::HashAlg::Sha256),
                comment
            )
        },
    )
}

/// Fingerprint stays intact; comments belong in the hint and review continuation.
pub fn picker_label(text: &str) -> String {
    let description = describe(text);
    let Some((algorithm, rest)) = description.split_once('\n') else {
        return description;
    };
    let (fingerprint, _) = rest.split_once(' ').unwrap_or((rest, ""));
    let kind = match algorithm {
        "ssh-ed25519" => "Ed25519",
        "ssh-rsa" => "RSA",
        "ecdsa-sha2-nistp256" => "ECDSA-P256",
        "ecdsa-sha2-nistp384" => "ECDSA-P384",
        "ecdsa-sha2-nistp521" => "ECDSA-P521",
        "sk-ssh-ed25519@openssh.com" => "FIDO-Ed25519",
        "sk-ecdsa-sha2-nistp256@openssh.com" => "FIDO-P256",
        _ => "SSH",
    };
    format!("{kind} {fingerprint}")
}
pub fn comment(text: &str) -> String {
    describe(text)
        .split_once('\n')
        .and_then(|(_, rest)| rest.split_once(' ').map(|(_, comment)| comment.to_owned()))
        .unwrap_or_default()
}
pub fn clipped(text: &str, width: usize) -> String {
    if console::measure_text_width(text) <= width {
        return text.into();
    }
    let mut result = String::new();
    for c in text.chars() {
        if console::measure_text_width(&format!("{result}{c}…")) > width {
            break;
        }
        result.push(c);
    }
    result.push('…');
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpListener, thread};
    const KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA FAKE-key";
    fn fixture(code: u16, body: String) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let task = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let n = stream.read(&mut request).unwrap();
            assert!(String::from_utf8_lossy(&request[..n]).starts_with("GET /fake-owner.keys "));
            let _ = write!(
                stream,
                "HTTP/1.1 {code} Fixture\r\nContent-Length: {}\r\nLocation: http://127.0.0.1:1/not-followed\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        });
        (base, task)
    }
    #[test]
    fn fixture_fetch_success_dedup_and_errors() {
        for (status, body, expected) in [
            (200, format!("{KEY}\n{KEY}\n"), "OK"),
            (404, String::new(), "404"),
            (200, String::new(), "no SSH"),
            (200, "x".repeat(128 * 1024 + 1), "size limit"),
            (200, "ssh-ed25519 AAAA".into(), "malformed"),
            (302, String::new(), "unexpected"),
        ] {
            let (base, task) = fixture(status, body);
            let result = fetch_from("fake-owner", &base, false);
            task.join().unwrap();
            if expected == "OK" {
                assert_eq!(result.unwrap(), [KEY]);
            } else {
                assert!(result.unwrap_err().contains(expected));
            }
        }
    }
    #[test]
    fn username_boundary_and_network_error() {
        for good in ["a", "LodeKennes", "fake-owner", &"a".repeat(39)] {
            assert!(valid_github(good));
        }
        for bad in ["", "-a", "a-", "a--b", "a/b", "a.b", "é", &"a".repeat(40)] {
            assert!(
                fetch_from(bad, "http://127.0.0.1:1", false)
                    .unwrap_err()
                    .contains("username")
            );
        }
        assert!(
            fetch_from("fake-owner", "http://127.0.0.1:1", false)
                .unwrap_err()
                .contains("network")
        );
        assert!(describe(KEY).contains("SHA256:"));
        let label = picker_label(KEY);
        assert!(label.contains("Ed25519"));
        assert!(label.contains("SHA256:"));
        assert!(!label.contains("FAKE"));
        assert_eq!(comment(KEY), "FAKE-key");
        assert_eq!(clipped("laptop-2026", 8), "laptop-…");
        assert!(!label.contains('\n'));
        assert!(console::measure_text_width(&label) <= 73);
    }
}
