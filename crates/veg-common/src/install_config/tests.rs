use super::*;
use crate::validation::public_key;
const BASE: &str = include_str!("../../tests/fixtures/vegos.toml");

#[test]
fn valid_roles_and_targets() {
    for target in [
        "\"blank\"",
        "{ serial = \"FAKE-SSD\" }",
        "{ rule = { bus = \"usb\", min_size = 1073741824, max_size = 1099511627776, model = \"FAKE MODEL\" }, wipe = true }",
    ] {
        let hub = BASE.replace("\"blank\"", target);
        assert!(InstallConfig::parse(&hub).is_ok());
        let node = hub.replace("role = \"hub\"", "role = \"node\"")
            + "\n[adoption]\nhub = '192.0.2.1:443'\npairing_secret = 'FAKE-single-use-pairing-secret'\n";
        assert!(InstallConfig::parse(&node).is_ok());
    }
}
#[test]
fn strict_schema_and_values() {
    for bad in [
        BASE.replace("version = 1", "version = 2"),
        format!("unknown = true\n{BASE}"),
        BASE.replace("role = \"hub\"", "role = \"guest\""),
        BASE.replace("role = \"hub\"", "role = \"node\""),
        BASE.replace("[owner]", "[owner]\nunknown = true"),
        BASE.replace("[machine]", "[machine]\nunknown = true"),
        BASE.replace("[install]", "[install]\nunknown = true"),
        BASE.replace("\"blank\"", "{ serial = 'FAKE', extra = true }"),
        BASE.replace("\"blank\"", "{ rule = { bus = 'usb', min_size = 1073741824, max_size = 1099511627776, model = 'FAKE' } }"),
        BASE.replace("\"blank\"", "{ rule = { bus = 'usb', min_size = 1073741824, max_size = 1099511627776, model = 'FAKE' }, wipe = false }"),
        BASE.replace("\"blank\"", "{ rule = { bus = 'usb', min_size = 2000000000, max_size = 1000000000, model = 'FAKE' }, wipe = true }"),
        format!("{BASE}\n[cloudflare]\ntunnel_id = '00000000-0000-0000-0000-000000000000'"),
        format!("{BASE}\n[network]\nunknown = true"),
        format!("{BASE}\n[network.wifi]\nssid = 'FAKE'\npassphrase = 'short'"),
    ] {
        assert!(InstallConfig::parse(&bad).is_err(), "unexpected valid fixture");
    }
}
#[test]
fn keys_are_parsed_in_process() {
    let key = InstallConfig::parse(BASE).unwrap().owner.ssh_keys[0].clone();
    for bad in [
        "ssh-rsa invalid",
        "-----BEGIN PRIVATE KEY-----",
        "ssh-ed25519 AAAA",
        "command=FAKE ssh-ed25519 AAAA",
        "ssh-dss AAAA",
    ] {
        assert!(InstallConfig::parse(&BASE.replace(&key, bad)).is_err());
    }
    assert!(public_key(&format!("{key}\n{key}")).is_err());
    assert!(public_key(&key.replacen("ssh-ed25519", "ssh-rsa", 1)).is_err());
}
fn cloudflare() -> String {
    format!(
        "{BASE}\n[cloudflare]\ntunnel_id = '00000000-0000-0000-0000-000000000000'\nssh_hostname = 'ssh.example.invalid'\naccess_team = 'fake-team'\naccess_aud = '{}'\ncredentials_json = '{{\"AccountTag\":\"{}\",\"TunnelID\":\"00000000-0000-0000-0000-000000000000\",\"TunnelSecret\":\"{}=\"}}'\n",
        "0".repeat(64),
        "0".repeat(32),
        "A".repeat(43)
    )
}
#[test]
fn complete_cloudflare_and_network() {
    assert!(InstallConfig::parse(&cloudflare()).is_ok());
    let mismatch = cloudflare().replacen(
        "tunnel_id = '00000000-0000-0000-0000-000000000000'",
        "tunnel_id = '00000000-0000-0000-0000-000000000001'",
        1,
    );
    assert_eq!(
        InstallConfig::parse(&mismatch).unwrap_err(),
        "tunnel credentials UUID must match cloudflare.tunnel_id"
    );
    assert!(InstallConfig::parse(&cloudflare().replace("TunnelID", "Unknown")).is_err());
    assert!(InstallConfig::parse(&cloudflare().replace("fake-team", "INVALID")).is_err());
    assert!(
        InstallConfig::parse(&format!(
            "{BASE}\n[network.wifi]\nssid = 'FAKE SSID'\npassphrase = 'FAKE-passphrase'\n"
        ))
        .is_ok()
    );
}

#[test]
fn target_force_flag_serialization_and_mutation() {
    let largest: Target = toml::from_str(
        r#"
        version = 1
        largest = "internal-ssd"
        wipe = true
        force = true
        "#,
    )
    .unwrap();
    assert!(largest.force());
    let mut largest_default: Target = toml::from_str(
        r#"
        version = 1
        largest = "internal-ssd"
        wipe = true
        "#,
    )
    .unwrap();
    assert!(!largest_default.force());
    largest_default.set_force(true);
    assert!(largest_default.force());

    let serial: Target = toml::from_str(
        r#"
        serial = "SAMSUNG-123"
        force = true
        "#,
    )
    .unwrap();
    assert!(serial.force());

    let rule: Target = toml::from_str(
        r#"
        rule = { bus = "nvme", min_size = 1073741824, max_size = 2147483648, model = "Test" }
        wipe = true
        force = true
        "#,
    )
    .unwrap();
    assert!(rule.force());
}
#[test]
fn secrets_and_diagnostics_redact() {
    let secret: Secret = serde_json::from_str("\"FAKE-DO-NOT-DISPLAY\"").unwrap();
    assert_eq!(format!("{secret:?} {secret}"), "[REDACTED] [REDACTED]");
    let config = InstallConfig::parse(&cloudflare()).unwrap();
    assert!(!format!("{config:?}").contains("TunnelSecret"));
    for text in [
        format!(
            "{BASE}\n[network.wifi]\nssid = 'FAKE'\npassphrase = 'FAKE-DO-NOT-DISPLAY'\nunknown = 'FAKE-DO-NOT-DISPLAY'"
        ),
        format!(
            "{BASE}\n[network.wifi]\nssid = 'FAKE'\npassphrase = {{ secret = 'FAKE-DO-NOT-DISPLAY' }}"
        ),
        cloudflare().replace("AccountTag", "FAKE-DO-NOT-DISPLAY"),
    ] {
        let err = InstallConfig::parse(&text).unwrap_err();
        assert!(!format!("{err:?} {err}").contains("FAKE-DO-NOT-DISPLAY"));
    }
}

#[test]
fn owner_key_count_dedup_and_github_provenance() {
    let c = InstallConfig::parse(BASE).unwrap();
    let key = c.owner.ssh_keys[0].clone();
    let mut c = c;
    c.owner.ssh_keys = vec![
        key.clone(),
        format!(
            "{} another-comment",
            key.split_whitespace().take(2).collect::<Vec<_>>().join(" ")
        ),
    ];
    c.owner.github = Some("fake-owner".into());
    let text = toml::to_string(&c).unwrap();
    assert_eq!(InstallConfig::parse(&text).unwrap().owner.ssh_keys.len(), 1);
    c.owner.github = Some("bad--user".into());
    assert!(c.validate().is_err());
    c.owner.github = None;
    c.owner.ssh_keys.clear();
    assert!(c.validate().is_err());
    c.owner.ssh_keys = vec![key; 9];
    assert!(c.validate().is_ok());
    c.owner.ssh_keys = (0..9)
        .map(|i| {
            ssh_key::PublicKey::new(ssh_key::public::Ed25519PublicKey([i; 32]).into(), "FAKE")
                .to_openssh()
                .unwrap()
        })
        .collect();
    assert!(c.validate().is_err());
    assert!(InstallConfig::parse(&BASE.replace("ssh_keys = [", "ssh_key = [")).is_err());
}

#[test]
fn tunnel_endpoint_is_supported_but_unknown_json_is_rejected() {
    let with_endpoint = cloudflare().replace(
        "{\"AccountTag\"",
        "{\"Endpoint\":\"FAKE-ENDPOINT\",\"AccountTag\"",
    );
    assert!(InstallConfig::parse(&with_endpoint).is_ok());
    assert!(InstallConfig::parse(&with_endpoint.replace("Endpoint", "Unknown")).is_err());
    let c = InstallConfig::parse(&with_endpoint).unwrap();
    assert!(!format!("{c:?}").contains("FAKE-ENDPOINT"));
}

#[test]
fn largest_target_is_versioned_explicit_and_works_on_both_media_versions() {
    use super::fleet::MediaConfig;
    let target = "{ version = 1, largest = 'internal-ssd', wipe = true }";
    let single = BASE.replace("\"blank\"", target);
    let fleet = include_str!("../../tests/fixtures/fleet-v2.toml").replace("\"blank\"", target);
    let override_only = format!(
        "{}\n[[fleet.overrides]]\ndmi = 'FAKE-DMI'\ntarget = {target}\n",
        include_str!("../../tests/fixtures/fleet-v2.toml")
    );
    for text in [&single, &fleet, &override_only] {
        assert!(MediaConfig::parse(text).is_ok());
        for bad in [
            target.replace("version = 1, ", ""),
            target.replace("version = 1", "version = 2"),
            target.replace("wipe = true", "wipe = false"),
            target.replace(", wipe = true", ""),
            target.replace("internal-ssd", "any-disk"),
            target.replace("wipe = true", "wipe = true, serial = 'FAKE'"),
        ] {
            assert!(MediaConfig::parse(&text.replace(target, &bad)).is_err());
        }
    }
}

#[test]
fn storage_sizing_reserves_pool_only_with_full_minimum_and_boot_headroom() {
    let automatic = |disk| Storage::root_size(None, disk);
    assert_eq!(automatic(200 << 30), Some(100));
    assert_eq!(automatic(167 << 30), Some(100));
    assert_eq!(automatic((167 << 30) - 1), Some(44));
    // Drives sold as 128 GB and 120 GB.
    assert_eq!(automatic(128_035_676_160), Some(44));
    assert_eq!(automatic(120_034_123_776), Some(44));
    assert_eq!(automatic((111 << 30) - 1), None);
    assert_eq!(automatic(64 << 30), None);
    let summary = Storage::summary(None);
    assert!(summary.contains("below 167 GiB") && summary.contains("below 111 GiB"));
}

#[test]
fn optional_storage_is_versioned_strict_and_preserves_old_single_configs() {
    let c = InstallConfig::parse(BASE).unwrap();
    assert!(c.install.storage.is_none());
    assert!(!toml::to_string(&c).unwrap().contains("storage"));
    let text = format!("{BASE}\n[install.storage]\nversion = 1\nroot_gib = 48\n");
    let c = InstallConfig::parse(&text).unwrap();
    let chosen = c.install.storage.as_ref();
    // Someone who chose the size may have a smaller pool than the installer makes by itself.
    assert_eq!(Storage::root_size(chosen, 71 << 30), Some(48));
    assert_eq!(Storage::root_size(chosen, (71 << 30) - 1), None);
    // An owner who chose 100 GiB keeps it, also when it leaves no room for a pool.
    let chosen = Storage {
        version: 1,
        root_gib: 100,
    };
    assert_eq!(Storage::root_size(Some(&chosen), 128_035_676_160), None);
    for bad in [
        text.replace("root_gib = 48", "root_gib = 0"),
        text.replace("root_gib = 48", "root_gib = 1025"),
        text.replace(
            "[install.storage]\nversion = 1",
            "[install.storage]\nversion = 2",
        ),
        format!("{text}unknown = true\n"),
    ] {
        assert!(InstallConfig::parse(&bad).is_err());
    }
}

#[test]
fn owner_user_backwards_compatibility_and_validation() {
    let text = include_str!("../../tests/fixtures/vegos.toml");
    let mut c = InstallConfig::parse(text).unwrap();
    assert_eq!(c.owner.username(), "owner");
    for invalid in [
        "root",
        "sshd",
        "veg-jump",
        "incus",
        "-bad",
        "UPPER",
        "bad\nname",
    ] {
        c.owner.username = Some(invalid.into());
        assert!(c.validate().is_err());
    }
    c.owner.username = Some("devuser".into());
    assert!(c.validate().is_ok());
    c.owner.password_hash = Some("plaintext".to_owned().into());
    assert!(c.validate().is_err());
}

#[test]
fn group_names_cannot_be_owner_names() {
    for name in [
        "wheel", "users", "kvm", "video", "input", "render", "audio", "disk",
    ] {
        assert!(!valid_owner_username(name));
    }
}
