//! Shared, offline bootstrap input validation. Errors never include input.

#[must_use]
pub fn valid_dns(value: &str, fqdn: bool) -> bool {
    !value.is_empty()
        && value.len() <= 253
        && (!fqdn || value.contains('.'))
        && !value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && value.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

#[must_use]
pub fn valid_team(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 63
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[must_use]
pub fn valid_aud(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[must_use]
pub fn valid_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}

/// Validate one OpenSSH public key and remove its comment.
/// No options, certificates, private keys, or additional lines are accepted.
/// # Errors
/// Rejects malformed keys, options, certificates and unsupported algorithms.
pub fn public_key(text: &str) -> Result<String, String> {
    let text = text.strip_suffix("\n").unwrap_or(text);
    let text = text.strip_suffix("\r").unwrap_or(text);
    if text.len() > 16384
        || text.contains(['\r', '\n'])
        || text.chars().any(|c| c.is_control() && c != '\t')
    {
        return Err("expected exactly one OpenSSH public key".into());
    }
    let kind = text.split_whitespace().next().unwrap_or("");
    if ![
        "ssh-ed25519",
        "ssh-rsa",
        "ecdsa-sha2-nistp256",
        "ecdsa-sha2-nistp384",
        "ecdsa-sha2-nistp521",
        "sk-ssh-ed25519@openssh.com",
        "sk-ecdsa-sha2-nistp256@openssh.com",
    ]
    .contains(&kind)
    {
        return Err(
            "unsupported public key type; no options, certificates or private keys allowed".into(),
        );
    }
    let key =
        ssh_key::PublicKey::from_openssh(text).map_err(|_| "invalid OpenSSH public key body")?;
    validate_key_material(key.key_data())?;
    let mut key = key;
    key.set_comment("");
    key.to_openssh()
        .map(|s| format!("{s}\n"))
        .map_err(|_| "invalid OpenSSH public key body".into())
}

fn validate_key_material(key: &ssh_key::public::KeyData) -> Result<(), String> {
    use ssh_key::public::{EcdsaPublicKey, KeyData};
    let valid = match key {
        KeyData::Ecdsa(EcdsaPublicKey::NistP256(p)) => {
            p256::PublicKey::from_sec1_bytes(p.as_bytes()).is_ok()
        }
        KeyData::Ecdsa(EcdsaPublicKey::NistP384(p)) => {
            p384::PublicKey::from_sec1_bytes(p.as_bytes()).is_ok()
        }
        KeyData::Ecdsa(EcdsaPublicKey::NistP521(p)) => {
            p521::PublicKey::from_sec1_bytes(p.as_bytes()).is_ok()
        }
        KeyData::SkEcdsaSha2NistP256(k) => {
            p256::PublicKey::from_sec1_bytes(k.ec_point().as_bytes()).is_ok()
        }
        KeyData::Rsa(k) => {
            let n = k.n.as_positive_bytes().unwrap_or_default();
            let e = k.e.as_positive_bytes().unwrap_or_default();
            // OpenSSH's modern minimum; odd modulus and a sensible odd exponent.
            let bits = n.len() * 8 - n.first().map_or(0, |b| b.leading_zeros() as usize);
            (2048..=16384).contains(&bits)
                && n.last().is_some_and(|b| b & 1 == 1)
                && (1..=8).contains(&e.len())
                && e.last().is_some_and(|b| b & 1 == 1)
                && (e.len() > 1 || e[0] >= 3)
        }
        KeyData::Ed25519(_) | KeyData::SkEd25519(_) => true,
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err("invalid SSH public key material (RSA needs 2048–16384 bits; EC point must be on curve)".into())
    }
}

/// Extract algorithm and SHA-256 fingerprint from a valid OpenSSH public key.
/// Any arbitrary comment is stripped; returns `(algorithm, "SHA256:...")`.
/// # Errors
/// Rejects malformed keys, invalid key material or unsupported algorithms.
pub fn public_key_fingerprint(text: &str) -> Result<(String, String), String> {
    let text = text.strip_suffix('\n').unwrap_or(text);
    let text = text.strip_suffix('\r').unwrap_or(text);
    if text.len() > 16384
        || text.contains(['\r', '\n'])
        || text.chars().any(|c| c.is_control() && c != '\t')
    {
        return Err("expected exactly one OpenSSH public key".into());
    }
    let key =
        ssh_key::PublicKey::from_openssh(text).map_err(|_| "invalid OpenSSH public key body")?;
    validate_key_material(key.key_data())?;
    Ok((
        key.algorithm().to_string(),
        key.fingerprint(ssh_key::HashAlg::Sha256).to_string(),
    ))
}

/// GitHub usernames: 1–39 ASCII letters/digits or single interior hyphens.
#[must_use]
pub fn valid_github(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 39
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Validate 1–8 keys, deduplicating public key material (comments do not count).
/// Preserve the first key's comment for the owner's review.
/// # Errors
/// Rejects empty/oversized lists or invalid keys.
pub fn owner_keys(keys: &[String]) -> Result<Vec<String>, &'static str> {
    if keys.is_empty() || keys.len() > 1024 {
        return Err("owner needs 1–8 SSH public keys");
    }
    let mut seen = Vec::new();
    let mut result = Vec::new();
    for key in keys {
        let canonical = public_key(key).map_err(|_| "invalid owner SSH public key")?;
        if !seen.contains(&canonical) {
            seen.push(canonical);
            result.push(key.trim().to_owned());
        }
    }
    if result.len() > 8 {
        return Err("owner needs 1–8 unique SSH public keys");
    }
    Ok(result)
}

#[must_use]
pub fn safe_text(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
#[must_use]
pub fn valid_hostname(s: &str) -> bool {
    valid_dns(s, false) && s.len() <= 64
}
#[must_use]
pub fn valid_disk_sizes(min: u64, max: u64) -> bool {
    min >= 1 << 30 && max <= 1 << 50 && min <= max
}
#[must_use]
pub fn valid_wifi_passphrase(s: &str) -> bool {
    (8..=63).contains(&s.len()) && s.bytes().all(|b| (b' '..=b'~').contains(&b))
        || s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
#[must_use]
pub fn valid_pairing_secret(s: &str) -> bool {
    safe_text(s, 1024) && s.len() >= 16
}
#[must_use]
pub fn valid_hub(s: &str) -> bool {
    if s.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    if let Ok(address) = s.parse::<std::net::SocketAddr>() {
        return address.port() != 0;
    }
    let (host, port) = s.split_once(':').map_or((s, None), |(h, p)| (h, Some(p)));
    valid_dns(host, false) && port.is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n != 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::elliptic_curve::sec1::ToSec1Point;
    use ssh_key::{
        Mpint, PublicKey,
        public::{EcdsaPublicKey, RsaPublicKey},
    };
    #[test]
    fn wifi_passphrase_ascii_boundaries_and_hex_psk() {
        for good in [" ".repeat(8), "~".repeat(63), "aA09".repeat(16)] {
            assert!(valid_wifi_passphrase(&good));
        }
        for bad in [
            "a".repeat(7),
            "g".repeat(64),
            "a".repeat(65),
            "é".repeat(8),
            "1234567\n".into(),
            "1234567\x7f".into(),
            "1234567\x1f".into(),
        ] {
            assert!(!valid_wifi_passphrase(&bad), "{bad:?}");
        }
    }
    #[test]
    fn rejects_off_curve_weak_rsa_and_noncanonical_base64() {
        // Standard curve generator, public fixture only; no private key generated.
        let generator = p256::AffinePoint::GENERATOR.to_sec1_point(false);
        let point = EcdsaPublicKey::from_sec1_bytes(generator.as_bytes()).unwrap();
        let key = PublicKey::new(point.into(), "FAKE-generator-fixture")
            .to_openssh()
            .unwrap();
        assert!(public_key(&key).is_ok());
        let mut bad_point = [0; 65];
        bad_point[0] = 4;
        let bad = PublicKey::new(
            EcdsaPublicKey::from_sec1_bytes(&bad_point).unwrap().into(),
            "FAKE-off-curve",
        )
        .to_openssh()
        .unwrap();
        assert!(public_key(&bad).is_err());
        let rsa = RsaPublicKey {
            e: Mpint::from_positive_bytes(&[3]).unwrap(),
            n: Mpint::from_positive_bytes(&[0x80, 1]).unwrap(),
        };
        assert!(
            public_key(
                &PublicKey::new(rsa.into(), "FAKE-small-RSA")
                    .to_openssh()
                    .unwrap()
            )
            .is_err()
        );
        let encoded = key.split_whitespace().nth(1).unwrap();
        assert!(encoded.ends_with('='));
        let mut noncanonical = encoded.as_bytes().to_vec();
        let index = noncanonical.len() - 2;
        let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let value = alphabet
            .iter()
            .position(|b| *b == noncanonical[index])
            .unwrap();
        noncanonical[index] = alphabet[value | 1];
        assert!(
            public_key(&key.replace(encoded, &String::from_utf8(noncanonical).unwrap())).is_err()
        );
    }
    #[test]
    fn shared_field_boundaries() {
        assert!(valid_disk_sizes(1 << 30, 1 << 50));
        assert!(!valid_disk_sizes(1 << 30, (1 << 50) + 1));
        assert!(valid_wifi_passphrase("FAKE-password"));
        assert!(!valid_wifi_passphrase("short"));
        assert!(!valid_wifi_passphrase("FAKE-pass\n"));
        assert!(valid_pairing_secret("FAKE-pairing-secret"));
        assert!(!valid_pairing_secret("short"));
        assert!(valid_hub("[2001:db8::1]:443"));
        assert!(!valid_hub("192.0.2.1:0"));
    }
}

fn workspace_sizing_message(message: &str) -> bool {
    matches!(
        message,
        "This machine is reserved for a whole-machine workspace. Delete it before creating another."
            | "Use the whole machine requires a machine with no other workspaces."
            | "Machine resources changed. Create the approval again."
            | "Machine is too small: host reserve leaves less than the minimum 1 CPU and 2 GiB memory."
            | "Host reserve leaves less than the minimum 1 GiB workspace disk."
            | "Cannot size whole machine: an existing VM has no fixed CPU limit"
            | "Cannot size whole machine: an existing VM has no fixed memory limit"
            | "Storage changed since preparation. Create the whole-machine approval again."
            | "Whole-machine sizes are fixed at creation."
            | "Whole-machine disk size differs from the approved creation record. Inspect partial creation before retrying."
    )
}
/// Closed owner-facing workspace errors; never relay arbitrary node diagnostics.
#[must_use]
pub fn workspace_prepare_message(message: &str) -> &str {
    if workspace_sizing_message(message) {
        return message;
    }
    // A machine on an older release still names the places Canopy had then.
    if let Some(name) = message.strip_prefix("Workspace '").and_then(|s| {
        s.strip_suffix("' already exists. Find it under Workspaces.")
            .or_else(|| {
                s.strip_suffix(
                    "' already exists. Find it under Garden or Machines → View machine → Workspaces.",
                )
            })
    }) && (1..=40).contains(&name.len())
        && name.as_bytes()[0].is_ascii_lowercase()
        && name.as_bytes()[name.len() - 1].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return message;
    }
    match message {
        "versioned template is not imported" | "template image missing" => {
            "The workspace template is not installed on this machine yet."
        }
        "invalid workspace request" => "Choose a valid workspace name and resource sizes.",
        "workspace operation already running: locked" => {
            "This machine is busy with another workspace operation. Try again shortly."
        }
        "The workspace template is not installed on this machine yet."
        | "This machine is busy with another workspace operation. Try again shortly."
        | "Choose a valid workspace name and resource sizes."
        | "This machine cannot provide the requested CPU or memory."
        | "This machine does not have that much CPU or memory free. Choose a smaller size or delete a workspace."
        | "A workspace with this name already exists. Choose another name."
        | "Workspace storage is unavailable. Check this machine's storage pool and try again."
        | "There is not enough safe storage capacity for this workspace. Free space or choose a smaller size."
        | "Frost is active on this machine. Use your passkey to thaw it before creating a workspace."
        | "The model broker configuration is malformed or unreadable. Repair it before continuing."
        | "Move /etc/vegetableos/broker.json to /etc/vegetableos/broker/config.json before continuing."
        | "The configured model broker is unreachable. Start veg-broker.service before continuing."
        | "Private Windows image is unavailable on this machine"
        | "Windows workspace or its data disk already exists"
        | "Insufficient workspace storage for the Windows system and data disks"
        | "Windows requires custom resources: at least 2 vCPU, 4 GiB RAM, and a data disk"
        | "Windows image produced an invalid VM configuration"
        | "Review and accept the Windows license terms before creating this workspace."
        | "Windows requires custom resources without T3 Connect" => message,
        _ => "This machine could not prepare the workspace. Check the machine and try again.",
    }
}

#[test]
fn workspace_messages_never_expose_diagnostics() {
    assert_eq!(
        workspace_prepare_message("failed /etc/private token=secret"),
        "This machine could not prepare the workspace. Check the machine and try again."
    );
    let message =
        "Frost is active on this machine. Use your passkey to thaw it before creating a workspace.";
    assert_eq!(workspace_prepare_message(message), message);
}

#[test]
fn missing_workspace_template_has_a_closed_message() {
    for diagnostic in [
        "versioned template is not imported",
        "template image missing",
        "The workspace template is not installed on this machine yet.",
    ] {
        assert_eq!(
            workspace_prepare_message(diagnostic),
            "The workspace template is not installed on this machine yet."
        );
    }
}

/// Closed approval failures, shared by the node and the hub's untrusted transport boundary.
#[must_use]
pub fn approval_message(kind: &str, message: &str) -> String {
    if matches!(kind, "workspace-create" | "change-set") && workspace_sizing_message(message) {
        return message.to_owned();
    }
    if kind == "workspace-create" && message == "Bridge filtering is not ready; restart the machine"
    {
        return message.to_owned();
    }
    let action = match kind {
        "workspace-create" => "The workspace could not be created",
        "workspace-delete" => "The workspace could not be deleted",
        "model-route" => "The model route could not be enabled",
        _ => "The approved operation could not be applied",
    };
    let reason = match message {
        "approval expired" | "operation expired or expiry exceeds fifteen minutes" => {
            "the approval expired. Create it again."
        }
        "approval already consumed" => "the approval was already used. Check the machine’s state.",
        "pending operation mismatch" | "rotation operation mismatch" => {
            "the approval did not match the pending request. Create it again."
        }
        "origin mismatch" => {
            "the app origin does not match this machine’s owner configuration. Open the configured owner app."
        }
        "destination node mismatch" | "wrong destination" => {
            "the request belongs to another machine."
        }
        "node panic active; passkey thaw required" => "Frost is active. Thaw the machine first.",
        "workspace operation already running: locked" => {
            "the machine is busy with another workspace operation. Try again shortly."
        }
        _ => {
            "the machine could not complete the operation. Check its state before creating another request."
        }
    };
    // Idempotent only for exact closed messages, never arbitrary prefixed diagnostics.
    for known in [
        "the approval expired. Create it again.",
        "the approval was already used. Check the machine’s state.",
        "the approval did not match the pending request. Create it again.",
        "the request belongs to another machine.",
        "the app origin does not match this machine’s owner configuration. Open the configured owner app.",
        "Frost is active. Thaw the machine first.",
        "the machine is busy with another workspace operation. Try again shortly.",
        "the machine could not complete the operation. Check its state before creating another request.",
    ] {
        let safe = format!("{action}: {known}");
        if message == safe {
            return safe;
        }
    }
    format!("{action}: {reason}")
}
#[test]
fn approval_errors_are_closed_and_idempotent() {
    for kind in ["workspace-create", "model-route", "restore"] {
        for raw in [
            "secret /etc/private",
            "wrong destination",
            "approval expired",
            "approval already consumed",
            "pending operation mismatch",
            "origin mismatch",
            "rotation operation mismatch",
            "destination node mismatch",
            "operation expired or expiry exceeds fifteen minutes",
            "workspace operation already running: locked",
        ] {
            let safe = approval_message(kind, raw);
            assert!(!safe.contains("/etc/private"));
            assert_eq!(approval_message(kind, &safe), safe);
        }
    }
}

#[test]
fn origin_mismatch_points_to_owner_app_configuration() {
    let message = approval_message("restore", "origin mismatch");
    assert!(message.contains("app origin"));
    assert!(!message.contains("Create it again"));
}

#[test]
fn workspace_collision_message_is_closed_and_names_the_machine_list() {
    let message = "Workspace 'test' already exists. Find it under Workspaces.";
    assert_eq!(workspace_prepare_message(message), message);
    let older = "Workspace 'test' already exists. Find it under Garden or Machines → View machine → Workspaces.";
    assert_eq!(workspace_prepare_message(older), older);
    for name in ["bad/name", "UPPER", "", "test\nsecret", "test' injection"] {
        let unsafe_message = message.replace("'test'", &format!("'{name}'"));
        assert_ne!(workspace_prepare_message(&unsafe_message), unsafe_message);
    }
    let bridge = "Bridge filtering is not ready; restart the machine";
    assert_eq!(approval_message("workspace-create", bridge), bridge);
    assert_eq!(
        approval_message(
            "workspace-create",
            &approval_message("workspace-create", bridge)
        ),
        bridge
    );
    assert!(!approval_message("workspace-create", &format!("{bridge}: secret")).contains("secret"));
}

#[test]
fn test_public_key_fingerprint_valid_and_comment_stripped() {
    let ed25519 = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIG5xL5b2y0J3kP3dK5Y8c2x4jL7vP9q0w1e2r3t4y5u6 arbitrary-owner@comment";
    let (alg, fp) = public_key_fingerprint(ed25519).unwrap();
    assert_eq!(alg, "ssh-ed25519");
    assert_eq!(fp, "SHA256:GlMpqb6RV15mFZ9wJ44nzGiXG/YCzjdCvDmvLRxPfs8");
    assert!(!fp.contains("arbitrary-owner@comment"));

    // Malformed key rejected
    assert!(public_key_fingerprint("not a key").is_err());
}

#[test]
fn whole_machine_refusals_are_closed_and_survive_both_redaction_layers() {
    for message in [
        "This machine is reserved for a whole-machine workspace. Delete it before creating another.",
        "Use the whole machine requires a machine with no other workspaces.",
        "Machine resources changed. Create the approval again.",
        "Machine is too small: host reserve leaves less than the minimum 1 CPU and 2 GiB memory.",
        "Host reserve leaves less than the minimum 1 GiB workspace disk.",
        "Cannot size whole machine: an existing VM has no fixed CPU limit",
        "Cannot size whole machine: an existing VM has no fixed memory limit",
        "Storage changed since preparation. Create the whole-machine approval again.",
        "Whole-machine sizes are fixed at creation.",
        "Whole-machine disk size differs from the approved creation record. Inspect partial creation before retrying.",
    ] {
        assert_eq!(
            workspace_prepare_message(workspace_prepare_message(message)),
            message
        );
        assert_eq!(
            approval_message(
                "workspace-create",
                &approval_message("workspace-create", message)
            ),
            message
        );
        let unsafe_message = format!("{message}: private secret");
        assert!(!workspace_prepare_message(&unsafe_message).contains("secret"));
        assert!(!approval_message("workspace-create", &unsafe_message).contains("secret"));
    }
}
