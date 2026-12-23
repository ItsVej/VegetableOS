use super::*;
const CONFIG: &str = include_str!("../../../tests/fixtures/fleet-v2.toml");
pub(crate) fn fleet() -> FleetConfig {
    FleetConfig::parse(CONFIG).unwrap()
}
#[test]
fn a_claimed_stick_forgets_the_hub_it_restored() {
    let mut c = fleet();
    c.restore = Some(Box::new(crate::recovery::tests::restore()));
    c.fleet.recovery = Some(crate::recovery::public(&crate::recovery::code().unwrap()).unwrap());
    c.fleet.install.target = Target::Largest(crate::install_config::LargestTarget {
        version: 1,
        largest: crate::install_config::Largest::InternalSsd,
        wipe: true,
        force: true,
    });
    let c = FleetConfig::parse(&toml::to_string(&c).unwrap()).unwrap();
    assert_eq!(c.hostname("X", "", "PC", true).unwrap(), "veg-hub-01");
    assert_ne!(c.hostname("X", "", "PC", false).unwrap(), "veg-hub-01");
    let text = c
        .claimed_text(Claim {
            dmi_uuid: None,
            serial: "X".into(),
            claimed_at: 1,
            hub_public_key: crate::identity::generate().unwrap().1,
        })
        .unwrap();
    let claimed = FleetConfig::parse(&text).unwrap();
    assert!(claimed.restore.is_none() && claimed.fleet.recovery.is_none());
    // The next machine that starts from it keeps what is on its disk.
    assert!(matches!(claimed.fleet.install.target, Target::Blank(_)));
    let mut without_hub = claimed;
    without_hub.restore = c.restore;
    assert!(without_hub.validate().is_err());
}
#[test]
fn v1_dispatch_is_unchanged_and_v2_roundtrips() {
    let v1 = include_str!("../../../tests/fixtures/vegos.toml");
    assert!(matches!(
        MediaConfig::parse(v1).unwrap(),
        MediaConfig::Single(_)
    ));
    let c = FleetConfig::parse(CONFIG).unwrap();
    let encoded = toml::to_string(&c).unwrap();
    assert!(matches!(
        MediaConfig::parse(&encoded).unwrap(),
        MediaConfig::Fleet(_)
    ));
    assert_eq!(c.join.use_cap, 2);
    assert_eq!(c.join.expires_at, 2_000_000_000);
    assert!(!format!("{c:?}").contains(c.join.secret.expose()));
    assert!(!format!("{c:?}").contains("TunnelSecret"));
}
#[test]
fn strict_claim_states_and_expiry_fields() {
    let c = FleetConfig::parse(CONFIG).unwrap();
    let (_, public) = crate::identity::generate().unwrap();
    let text = c
        .claimed_text(Claim {
            dmi_uuid: None,
            serial: "FAKE-A".into(),
            claimed_at: 1,
            hub_public_key: public,
        })
        .unwrap();
    let claimed = FleetConfig::parse(&text).unwrap();
    assert!(claimed.hub.is_none());
    assert!(!text.contains("credentials_json"));
    let mut cases = Vec::new();
    let mut missing = claimed.clone();
    missing.claim = None;
    cases.push(missing);
    let mut both = claimed.clone();
    both.hub = c.hub.clone();
    cases.push(both);
    let mut no_key = claimed.clone();
    no_key.claim.as_mut().unwrap().hub_public_key.clear();
    cases.push(no_key);
    for c in cases {
        assert!(FleetConfig::parse(&toml::to_string(&c).unwrap()).is_err());
    }
    for change in [
        CONFIG.replace("expires_at = 2000000000", "expires_at = 0"),
        CONFIG.replace("use_cap = 2", "use_cap = 0"),
        CONFIG.replace(c.join.secret.expose(), "FAKE-too-short"),
        CONFIG.replace("use_cap = 2", "use_cap = -1"),
        format!("unknown='FAKE'\n{CONFIG}"),
    ] {
        assert!(FleetConfig::parse(&change).is_err());
    }
}
#[test]
fn overrides_are_exact_unique_and_names_are_provisional() {
    let mut c = FleetConfig::parse(CONFIG).unwrap();
    c.fleet.overrides.push(Override {
        storage: None,
        serial: Some("FAKE-A".into()),
        dmi: None,
        hostname: Some("veg-hub-01".into()),
        target: None,
    });
    assert!(c.validate().is_ok());
    assert_eq!(
        c.hostname("FAKE-A", "", "TestPC", true).unwrap(),
        "veg-hub-01"
    );
    assert_eq!(
        c.hostname("FAKE-B", "", "TestPC", true).unwrap(),
        "veg-testpc-01"
    );
    let provisional = c.hostname("FAKE-B", "", "TestPC", false).unwrap();
    assert!(provisional.starts_with("veg-testpc-"));
    assert_ne!(
        provisional,
        c.hostname("FAKE-C", "", "TestPC", false).unwrap()
    );
    c.fleet.overrides.push(Override {
        storage: None,
        serial: None,
        dmi: Some("FAKE-DMI".into()),
        hostname: Some("veg-node-02".into()),
        target: None,
    });
    assert_eq!(
        c.hostname("FAKE-B", "FAKE-DMI", "TestPC", false).unwrap(),
        "veg-node-02"
    );
    assert!(c.machine_override("FAKE-A", "FAKE-DMI").is_err());
    c.fleet.overrides.push(c.fleet.overrides[0].clone());
    assert!(c.validate().is_err());
}
#[test]
fn existing_owner_authority_is_pinned_without_normalising_origin() {
    let mut c = FleetConfig::parse(CONFIG).unwrap();
    c.fleet.owner_passkey = Some(OwnerPin {
        cose_key: "a10102".into(),
        rp_id: "example.invalid".into(),
        origin: "https://hub.example.invalid".into(),
    });
    assert!(c.validate().is_ok());
    let pin = c.fleet.owner_passkey.as_mut().unwrap();
    pin.origin = "https://evil.invalid".into();
    assert!(c.validate().is_err());
}

#[test]
fn fleet_storage_and_machine_override_are_strict_and_roundtrip() {
    let text = format!("{CONFIG}\n[fleet.install.storage]\nversion = 1\nroot_gib = 80\n");
    let mut c = FleetConfig::parse(&text).unwrap();
    assert_eq!(c.fleet.install.storage.as_ref().unwrap().root_gib, 80);
    c.fleet.overrides.push(Override {
        serial: Some("STORAGE-SSD".into()),
        dmi: None,
        hostname: None,
        target: None,
        storage: Some(Storage {
            version: 1,
            root_gib: 48,
        }),
    });
    let c = FleetConfig::parse(&toml::to_string(&c).unwrap()).unwrap();
    assert_eq!(
        c.machine_override("STORAGE-SSD", "")
            .unwrap()
            .unwrap()
            .storage
            .as_ref()
            .unwrap()
            .root_gib,
        48
    );
    for value in [
        "version = 2\nroot_gib = 48",
        "version = 1\nroot_gib = 8",
        "version = 1\nroot_gib = 48\nunknown = true",
    ] {
        let bad = format!(
            "{CONFIG}\n[[fleet.overrides]]\nserial = 'STORAGE-SSD'\n[fleet.overrides.storage]\n{value}\n"
        );
        assert!(FleetConfig::parse(&bad).is_err());
    }
}

#[test]
fn claim_scrubs_operator_service_secret_with_entire_hub_block() {
    let mut c = FleetConfig::parse(CONFIG).unwrap();
    let hub = c.hub.as_mut().unwrap();
    hub.operator_access = Some(crate::operator_access::Identity {
        access: crate::install_config::OwnerAccess {
            hostname: "vegos.example.com".into(),
            team: "test".into(),
            audience: "a".repeat(64),
            email: "owner@example.com".into(),
        },
        access_client_id: "synthetic.access".to_owned().into(),
        access_client_secret: "b".repeat(64).into(),
    });
    let original = toml::to_string(&c).unwrap();
    assert!(
        FleetConfig::parse(&original)
            .unwrap()
            .hub
            .unwrap()
            .operator_access
            .is_some()
    );
    let (_, public) = crate::identity::generate().unwrap();
    let claimed = c
        .claimed_text(Claim {
            dmi_uuid: None,
            serial: "FAKE-A".into(),
            claimed_at: 1,
            hub_public_key: public,
        })
        .unwrap();
    assert!(!claimed.contains("operator_access"));
    assert!(!claimed.contains("synthetic.access"));
    assert!(!claimed.contains(&"b".repeat(64)));
}
