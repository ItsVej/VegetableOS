//! Public console greeting. Never reads bootstrap material or tunnel credentials.
use qrcode::{QrCode, render::unicode};
use std::path::Path;
use veg_common::install_config::OwnerAccess;

const DEFAULT_HOST_KEY_PATHS: &[&str] = &[
    "/etc/ssh/ssh_host_ed25519_key.pub",
    "/etc/ssh/ssh_host_ecdsa_key.pub",
    "/etc/ssh/ssh_host_rsa_key.pub",
];

pub fn read() -> Result<String, String> {
    read_from_paths(
        Path::new("/etc/vegetableos/owner-access.json"),
        DEFAULT_HOST_KEY_PATHS,
    )
}

fn read_from_paths(
    owner_path: &Path,
    host_key_paths: &[impl AsRef<Path>],
) -> Result<String, String> {
    let owner: OwnerAccess =
        serde_json::from_slice(&std::fs::read(owner_path).map_err(|_| "owner URL unavailable")?)
            .map_err(|_| "invalid owner URL")?;
    if !owner.valid() {
        return Err("invalid owner URL".into());
    }
    let fingerprints = host_key_fingerprints(host_key_paths);
    render(&owner.hostname, &fingerprints)
}

/// Read host public keys from fixed paths, returning algorithm + SHA256 only.
/// Any comments are stripped. Failure leaves fingerprints empty.
#[must_use]
fn host_key_fingerprints(paths: &[impl AsRef<Path>]) -> Vec<String> {
    let mut fps = Vec::new();
    for p in paths {
        let path = p.as_ref();
        if let Ok(content) = std::fs::read_to_string(path)
            && let Some(line) = content.lines().next()
            && let Ok((alg, fp)) = veg_common::validation::public_key_fingerprint(line)
        {
            let display_alg = match alg.as_str() {
                "ssh-ed25519" => "ED25519",
                "ssh-rsa" => "RSA",
                "ecdsa-sha2-nistp256" => "ECDSA-P256",
                "ecdsa-sha2-nistp384" => "ECDSA-P384",
                "ecdsa-sha2-nistp521" => "ECDSA-P521",
                other => other,
            };
            fps.push(format!("{display_alg} {fp}"));
        }
    }
    fps
}

fn render(hostname: &str, fingerprints: &[String]) -> Result<String, String> {
    let url = format!("https://{hostname}");
    let qr = QrCode::new(url.as_bytes())
        .map_err(|_| "URL too long")?
        .render::<unicode::Dense1x2>()
        .quiet_zone(true)
        .build();
    let fp_text = if fingerprints.is_empty() {
        "SSH host identity: fingerprint unavailable\n".to_string()
    } else {
        let mut text = String::from("SSH host key fingerprints (SHA256):\n");
        for fp in fingerprints {
            text.push_str("  ");
            text.push_str(fp);
            text.push('\n');
        }
        text
    };
    Ok(format!(
        "\x1b[1mYour garden is ready\x1b[0m\n\x1b[1m{url}\x1b[0m\n\x1b[30;47m{qr}\x1b[0m\n{fp_text}Sign in with the code you got during setup\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greeting_has_public_url_and_terminal_qr_only() {
        let text = render("vegos.example.com", &[]).unwrap();
        assert!(text.contains("Your garden is ready"));
        assert!(text.contains("https://vegos.example.com"));
        assert!(text.contains('█') || text.contains('▀') || text.contains('▄'));
        assert!(text.contains("SSH host identity: fingerprint unavailable"));
        assert!(text.contains("Sign in with the code you got during setup"));
        assert!(!text.contains("bootstrap"));
    }

    #[test]
    fn greeting_shows_fingerprints_and_strips_comments() {
        let temp_dir = tempfile::tempdir().unwrap();
        let pub_key_path = temp_dir.path().join("ssh_host_ed25519_key.pub");
        let pub_key_content = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIG5xL5b2y0J3kP3dK5Y8c2x4jL7vP9q0w1e2r3t4y5u6 sensitive-machine-name@comment\n";
        std::fs::write(&pub_key_path, pub_key_content).unwrap();

        let owner_json_path = temp_dir.path().join("owner-access.json");
        std::fs::write(
            &owner_json_path,
            r#"{
                "hostname": "vegos.example.com",
                "team": "my-team",
                "audience": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "email": "owner@example.com"
            }"#,
        )
        .unwrap();

        let text = read_from_paths(&owner_json_path, &[&pub_key_path]).unwrap();
        assert!(text.contains("SSH host key fingerprints (SHA256):"));
        assert!(text.contains("ED25519 SHA256:"));
        assert!(!text.contains("sensitive-machine-name@comment"));
        assert!(!text.contains("fingerprint unavailable"));
    }

    #[test]
    fn greeting_missing_keys_reports_unavailable() {
        let temp_dir = tempfile::tempdir().unwrap();
        let owner_json_path = temp_dir.path().join("owner-access.json");
        std::fs::write(
            &owner_json_path,
            r#"{
                "hostname": "vegos.example.com",
                "team": "my-team",
                "audience": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "email": "owner@example.com"
            }"#,
        )
        .unwrap();

        let non_existent = temp_dir.path().join("nonexistent_key.pub");
        let text = read_from_paths(&owner_json_path, &[&non_existent]).unwrap();
        assert!(text.contains("SSH host identity: fingerprint unavailable"));
        assert!(!text.contains("SSH host key fingerprints (SHA256):"));
    }
}
