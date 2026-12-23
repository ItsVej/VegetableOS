use super::*;

fn check(json: &str, cmdline: &str) -> Result<String, Diagnostic> {
    let snapshot = Snapshot::parse(json)?;
    select(&snapshot, parse_cmdline(cmdline)?).map(|d| d.name)
}

const ONE: &str = include_str!("../fixtures/one.json");
const TWO: &str = include_str!("../fixtures/two.json");

macro_rules! accepts {
    ($name:ident, $fixture:expr, $cmdline:expr) => {
        #[test]
        fn $name() {
            assert_eq!(check($fixture, $cmdline), Ok("/dev/sda".into()));
        }
    };
}
macro_rules! rejects {
    ($name:ident, $fixture:expr, $cmdline:expr, $diagnostic:expr) => {
        #[test]
        fn $name() {
            let error = check($fixture, $cmdline).expect_err("must refuse installation");
            assert!(error.to_string().contains($diagnostic), "{error}");
        }
    };
}

// The original selector's 18 cases, with the same disk sets and outcomes.
accepts!(exact_serial, TWO, "quiet veg.disk=TARGET console=ttyS0");
rejects!(
    serial_not_found_no_fallback,
    ONE,
    "veg.disk=MISS",
    "found no "
);
rejects!(serial_substring, ONE, "veg.disk=TARG", "found no ");
rejects!(
    duplicate_serial,
    include_str!("../fixtures/duplicate.json"),
    "veg.disk=TARGET",
    "found 2 "
);
accepts!(auto_single_excludes_installer_small_virtual, ONE, "");
rejects!(auto_ambiguous, TWO, "", "/dev/nvme0n1");
rejects!(
    no_disks,
    include_str!("../fixtures/empty.json"),
    "",
    "(none)"
);
rejects!(
    only_excluded,
    include_str!("../fixtures/excluded.json"),
    "",
    "/dev/sdb"
);
rejects!(
    installer_serial_cannot_override_safety,
    ONE,
    "veg.disk=INSTALLER",
    "mounted, installer"
);
rejects!(
    small_serial_cannot_override_safety,
    ONE,
    "veg.disk=SMALL",
    "undersized"
);
accepts!(
    boundary_64_gib,
    include_str!("../fixtures/boundary.json"),
    ""
);
rejects!(
    mounted_disk,
    include_str!("../fixtures/mounted.json"),
    "",
    "/dev/sda"
);
rejects!(
    unmounted_iso_filesystem,
    include_str!("../fixtures/iso.json"),
    "",
    "/dev/sda"
);
rejects!(empty_serial, ONE, "veg.disk=", "nonempty");
rejects!(
    repeated_serial,
    ONE,
    "veg.disk=TARGET veg.disk=OTHER",
    "occur once"
);
rejects!(
    device_name_injection,
    include_str!("../fixtures/unsafe.json"),
    "",
    "unsafe device name"
);
rejects!(
    missing_probe_fields,
    include_str!("../fixtures/missing.json"),
    "",
    "invalid disk snapshot"
);
rejects!(
    malformed_json,
    include_str!("../fixtures/bad.json.txt"),
    "",
    "invalid disk snapshot"
);

rejects!(
    serial_is_case_sensitive,
    ONE,
    "veg.disk=target",
    "found no "
);
rejects!(bare_serial_parameter, ONE, "veg.disk", "nonempty");
rejects!(
    identical_repeated_serial,
    ONE,
    "veg.disk=TARGET veg.disk=TARGET",
    "occur once"
);

#[test]
fn all_safety_fields_are_required_and_typed_in_every_node() {
    let valid: serde_json::Value = serde_json::from_str(ONE).expect("fixture");
    for pointer in ["/blockdevices/0", "/blockdevices/1/children/0"] {
        for field in [
            "name",
            "type",
            "size",
            "serial",
            "fstype",
            "pttype",
            "mountpoints",
        ] {
            let mut json = valid.clone();
            json.pointer_mut(pointer)
                .expect("node")
                .as_object_mut()
                .expect("object")
                .remove(field);
            assert!(
                Snapshot::parse(&json.to_string()).is_err(),
                "{pointer}/{field}"
            );
        }
        for (field, value) in [
            ("size", serde_json::json!(-1)),
            ("size", serde_json::json!("85899345920")),
            ("size", serde_json::json!(1.5)),
            ("serial", serde_json::json!(123)),
            ("mountpoints", serde_json::Value::Null),
            ("mountpoints", serde_json::json!([false])),
            ("children", serde_json::Value::Null),
            ("fstype", serde_json::json!({})),
        ] {
            let mut json = valid.clone();
            json.pointer_mut(pointer).expect("node")[field] = value;
            assert!(
                Snapshot::parse(&json.to_string()).is_err(),
                "{pointer}/{field}"
            );
        }
    }
}

#[test]
fn ineligible_duplicate_serial_is_still_ambiguous() {
    let mut snapshot = Snapshot::parse(TWO).expect("fixture");
    let second = snapshot.blockdevices.last_mut().expect("second disk");
    second.serial = Some("TARGET".into());
    second.size = 1;
    assert!(
        select(&snapshot, Some("TARGET"))
            .expect_err("duplicate")
            .0
            .contains("found 2 ")
    );
}

#[test]
fn descendant_mounts_and_optical_filesystems_exclude_parent() {
    let mut snapshot = Snapshot::parse(ONE).expect("fixture");
    let mut child = snapshot.blockdevices[0].clone();
    child.name = "/dev/mapper/live-rw".into();
    child.kind = "dm".into();
    for (mounts, fstype) in [
        (vec![Some("/".into())], None),
        (vec![None], Some("udf".into())),
    ] {
        child.mountpoints = mounts;
        child.fstype = fstype;
        snapshot.blockdevices[0].children = vec![child.clone()];
        assert!(select(&snapshot, Some("TARGET")).is_err());
    }
}

#[test]
fn virtual_disk_serials_cannot_override_safety() {
    let mut snapshot = Snapshot::parse(include_str!("../fixtures/boundary.json")).expect("fixture");
    for name in [
        "/dev/zram0",
        "/dev/loop0",
        "/dev/ram0",
        "/dev/sr0",
        "/dev/rom0",
    ] {
        snapshot.blockdevices[0].name = name.into();
        assert!(select(&snapshot, Some("TARGET")).is_err());
    }
}

// Review H1: automatic mode never wipes a disk that already holds data.
rejects!(
    auto_refuses_disk_holding_data,
    include_str!("../fixtures/data.json"),
    "",
    "already hold data"
);
accepts!(
    explicit_serial_may_target_disk_holding_data,
    include_str!("../fixtures/data.json"),
    "veg.disk=INTERNAL"
);
// Review H2: the real USB live layout (whole-disk ISO9660 + mounted partition).
accepts!(
    usb_live_stick_excluded_blank_target_selected,
    include_str!("../fixtures/usb-stick.json"),
    ""
);
rejects!(
    usb_live_stick_serial_cannot_override_safety,
    include_str!("../fixtures/usb-stick.json"),
    "veg.disk=STICK",
    "mounted, installer"
);

// Round-2 review: a single signature is enough to make a disk non-blank.
const EMPTY_GPT: &str = r#"{"blockdevices":[{"name":"/dev/sda","type":"disk","size":85899345920,
  "serial":"T","fstype":null,"pttype":"gpt","mountpoints":[null]}]}"#;
const WHOLE_DISK_LVM: &str = r#"{"blockdevices":[{"name":"/dev/sda","type":"disk","size":85899345920,
  "serial":"T","fstype":"LVM2_member","pttype":null,"mountpoints":[null]}]}"#;
rejects!(
    auto_refuses_empty_partition_table,
    EMPTY_GPT,
    "",
    "already hold data"
);
rejects!(
    auto_refuses_whole_disk_signature,
    WHOLE_DISK_LVM,
    "",
    "already hold data"
);

#[test]
fn candidates_table_matches_fixture_and_all_state_labels() {
    let snapshot = Snapshot::parse(include_str!("../fixtures/candidates.json")).expect("fixture");
    assert_eq!(
        snapshot.candidates(),
        include_str!("../fixtures/candidates.txt").trim_end()
    );
}

#[test]
fn candidate_fields_escape_terminal_controls_even_for_rejected_names() {
    let mut snapshot = Snapshot::parse(ONE).expect("fixture");
    snapshot.blockdevices[0].name = "/dev/evil\x1b[2J\n".into();
    snapshot.blockdevices[0].serial = Some("SER\r\t\x1b[31m\u{009b}red".into());
    snapshot.blockdevices[0].kind = "disk\x07".into();
    let error = select(&snapshot, None)
        .expect_err("unsafe name")
        .to_string();
    assert!(error.contains(r"/dev/evil\u{1b}[2J\n"), "{error}");
    assert!(error.contains(r"SER\r\t\u{1b}[31m\u{9b}red"), "{error}");
    assert!(error.contains(r"disk\u{7}"), "{error}");
    assert!(!error.chars().any(|c| c.is_control() && c != '\n'));
}

fn rule() -> veg_common::install_config::Target {
    use veg_common::install_config::*;
    Target::Rule(RuleTarget {
        rule: DiskRule {
            bus: Bus::Sata,
            min_size: 64 << 30,
            max_size: 1024 << 30,
            model: "FAKE MODEL".into(),
        },
        wipe: true,
        force: false,
    })
}
#[test]
fn rules_require_unique_match_and_wipe_and_exclude_boot() {
    use veg_common::install_config::Target;
    let mut snapshot = Snapshot::parse(include_str!("../fixtures/data.json")).unwrap();
    for d in &mut snapshot.blockdevices {
        d.tran = Some("sata".into());
        d.model = Some("FAKE MODEL".into());
    }
    let t = rule();
    assert_eq!(
        select_target(&snapshot, &t, "/dev/sdb").unwrap().name,
        "/dev/sda"
    );
    assert!(select_target(&snapshot, &t, "/dev/sda").is_err());
    let mut duplicate = snapshot.blockdevices[0].clone();
    duplicate.name = "/dev/sdc".into();
    snapshot.blockdevices.push(duplicate);
    assert!(
        select_target(&snapshot, &t, "/dev/sdb")
            .unwrap_err()
            .0
            .contains("found 2 ")
    );
    let mut t = rule();
    if let Target::Rule(t) = &mut t {
        t.wipe = false;
    }
    assert!(
        select_target(&snapshot, &t, "/dev/sdb")
            .unwrap_err()
            .0
            .contains("wipe = true")
    );
    let mut t = rule();
    if let Target::Rule(t) = &mut t {
        t.rule.model = "no match".into();
    }
    assert!(
        select_target(&snapshot, &t, "/dev/sdb")
            .unwrap_err()
            .0
            .contains("found no ")
    );
}
#[test]
fn config_serial_can_choose_a_data_disk() {
    use veg_common::install_config::{SerialTarget, Target};
    let snapshot = Snapshot::parse(include_str!("../fixtures/data.json")).unwrap();
    let target = Target::Serial(SerialTarget {
        serial: "INTERNAL".into(),
        force: false,
    });
    assert_eq!(
        select_target(&snapshot, &target, "/dev/sdb").unwrap().name,
        "/dev/sda"
    );
    assert!(select_target(&snapshot, &target, "/dev/sda").is_err());
}
#[test]
fn optical_and_usb_boot_ancestry_is_whole_device() {
    let mut snapshot = Snapshot::parse(include_str!("../fixtures/usb-stick.json")).unwrap();
    let boot = boot_device(&snapshot).unwrap().name.clone();
    assert_eq!(boot, "/dev/sdb");
    let disk = snapshot
        .blockdevices
        .iter_mut()
        .find(|d| d.name == boot)
        .unwrap();
    disk.name = "/dev/sr0".into();
    disk.kind = "rom".into();
    assert_eq!(boot_device(&snapshot).unwrap().name, "/dev/sr0");
}

#[test]
fn rules_reject_usb_and_match_virtio_trimmed_model_and_inclusive_bounds() {
    use veg_common::install_config::{Bus, Target};
    let mut target = rule();
    let mut snapshot = Snapshot::parse(include_str!("../fixtures/data.json")).unwrap();
    snapshot.blockdevices.truncate(1);
    let disk = &mut snapshot.blockdevices[0];
    disk.name = "/dev/vda".into();
    disk.tran = None;
    disk.model = Some("  FAKE MODEL  ".into());
    if let Target::Rule(t) = &mut target {
        t.rule.bus = Bus::Usb;
    }
    assert!(
        select_target(&snapshot, &target, "/dev/sdb")
            .unwrap_err()
            .0
            .contains("external USB disks by serial")
    );
    if let Target::Rule(t) = &mut target {
        t.rule.bus = Bus::Virtio;
    }
    let min = 64 << 30;
    let max = 1024 << 30;
    for size in [min - 1, min, max, max + 1] {
        snapshot.blockdevices[0].size = size;
        assert_eq!(
            select_target(&snapshot, &target, "/dev/sdb").is_ok(),
            (min..=max).contains(&size)
        );
    }
}

#[test]
fn fleet_overrides_preserve_target_guards_and_reject_cross_disk_selection() {
    use veg_common::install_config::{
        SerialTarget, Target,
        fleet::{FleetConfig, Override},
    };
    let mut c = FleetConfig::parse(include_str!(
        "../../veg-common/tests/fixtures/fleet-v2.toml"
    ))
    .unwrap();
    let snapshot = Snapshot::parse(include_str!("../fixtures/data.json")).unwrap();
    c.fleet.overrides.push(Override {
        storage: None,
        serial: Some("INTERNAL".into()),
        dmi: None,
        hostname: Some("veg-hub-01".into()),
        target: Some(Target::Serial(SerialTarget {
            serial: "INTERNAL".into(),
            force: false,
        })),
    });
    assert_eq!(
        select_fleet(&snapshot, &c, "", "/dev/sdb").unwrap().name,
        "/dev/sda"
    );
    assert!(select_fleet(&snapshot, &c, "", "/dev/sda").is_err());
    c.fleet.overrides.push(Override {
        storage: None,
        serial: None,
        dmi: Some("FAKE-DMI".into()),
        hostname: None,
        target: None,
    });
    assert!(select_fleet(&snapshot, &c, "FAKE-DMI", "/dev/sdb").is_err());
}

fn largest() -> veg_common::install_config::Target {
    serde_json::from_value(serde_json::json!({
        "version": 1, "largest": "internal-ssd", "wipe": true
    }))
    .unwrap()
}
fn ssd(name: &str, gib: u64, bus: &str) -> Device {
    serde_json::from_value(serde_json::json!({
        "name": name, "type": "disk", "size": gib << 30,
        "serial": name, "model": "FAKE SSD", "tran": bus,
        "fstype": null, "pttype": "gpt", "mountpoints": [null],
        "rota": false, "rm": false, "hotplug": false, "internal": true
    }))
    .unwrap()
}
#[test]
fn largest_internal_ssd_ignores_larger_usb_and_rotational_disks() {
    let mut usb = ssd("/dev/sdb", 512, "usb");
    // A misleading transport must not defeat sysfs ancestry either.
    usb.internal = Some(false);
    let mut rotational = ssd("/dev/sdc", 1024, "sata");
    rotational.rota = Some(true);
    let mut usb_transport = ssd("/dev/sde", 4096, "usb");
    usb_transport.internal = Some(true);
    let snapshot = Snapshot {
        thunderbolt_attached: Some(false),
        blockdevices: vec![ssd("/dev/sda", 128, "sata"), usb, rotational, usb_transport],
    };
    assert_eq!(
        select_target(&snapshot, &largest(), "/dev/sdd")
            .unwrap()
            .name,
        "/dev/sda"
    );
}

#[test]
fn largest_aborts_when_a_larger_disk_cannot_be_proved_internal() {
    // A SATA-reporting disk whose sysfs ancestry is not internal, an NVMe of
    // unknown removability, or an eMMC: each might be the real largest internal
    // SSD, so the smaller provable disk must not be erased in its place.
    let mut unproved = ssd("/dev/sdd", 2048, "sata");
    unproved.internal = Some(false);
    let mut unknown = ssd("/dev/nvme1n1", 1024, "nvme");
    unknown.rm = None;
    let mut emmc = ssd("/dev/mmcblk0", 512, "mmc");
    emmc.hotplug = Some(true);
    for disk in [unproved, unknown, emmc] {
        let snapshot = Snapshot {
            thunderbolt_attached: Some(false),
            blockdevices: vec![ssd("/dev/sda", 128, "sata"), disk.clone()],
        };
        let err = select_target(&snapshot, &largest(), "/dev/sdx").unwrap_err();
        assert!(err.0.contains("could not be proved"), "{}", disk.name);
        assert!(err.0.contains(&disk.name));
    }
    // A smaller unprovable disk (below 98% of the winner) does not block.
    let mut small = ssd("/dev/nvme1n1", 120, "nvme");
    small.rm = None;
    let snapshot = Snapshot {
        thunderbolt_attached: Some(false),
        blockdevices: vec![ssd("/dev/sda", 128, "sata"), small],
    };
    assert_eq!(
        select_target(&snapshot, &largest(), "/dev/sdx")
            .unwrap()
            .name,
        "/dev/sda"
    );
}

#[test]
fn largest_excludes_boot_live_media_and_undersized_disks() {
    let mut live = ssd("/dev/sdc", 512, "nvme");
    let mut child = ssd("/dev/sdc1", 512, "nvme");
    child.kind = "part".into();
    child.fstype = Some("iso9660".into());
    live.children.push(child);
    let snapshot = Snapshot {
        thunderbolt_attached: Some(false),
        blockdevices: vec![
            ssd("/dev/sda", 128, "sata"),
            ssd("/dev/sdb", 256, "nvme"),
            live,
            ssd("/dev/sdd", 63, "sata"),
        ],
    };
    assert_eq!(
        select_target(&snapshot, &largest(), "/dev/sdb")
            .unwrap()
            .name,
        "/dev/sda"
    );
}
#[test]
fn largest_aborts_on_tie_and_no_candidates_without_fallback() {
    for disks in [
        vec![],
        vec![ssd("/dev/sda", 63, "sata")],
        vec![
            ssd("/dev/sda", 128, "sata"),
            ssd("/dev/nvme0n1", 128, "nvme"),
        ],
    ] {
        let snapshot = Snapshot {
            thunderbolt_attached: Some(false),
            blockdevices: disks,
        };
        let err = select_target(&snapshot, &largest(), "/dev/sdb").unwrap_err();
        assert!(err.0.contains("largest internal SSD"));
        assert!(
            err.0.contains("found no ") || err.0.contains("found 2 disks where only one may match")
        );
    }
}
#[test]
fn largest_mixed_nvme_sata_picks_single_largest_and_reselects_fresh_snapshot() {
    let mut snapshot = Snapshot {
        thunderbolt_attached: Some(false),
        blockdevices: vec![
            ssd("/dev/sda", 128, "sata"),
            ssd("/dev/nvme0n1", 256, "nvme"),
        ],
    };
    let selected = select_target(&snapshot, &largest(), "/dev/sdb").unwrap();
    assert_eq!(selected.name, "/dev/nvme0n1");
    snapshot.blockdevices[0].size = 512 << 30;
    assert_ne!(
        select_target(&snapshot, &largest(), "/dev/sdb").unwrap(),
        selected
    );
    snapshot.blockdevices[0].size = 256 << 30;
    assert!(select_target(&snapshot, &largest(), "/dev/sdb").is_err());
}
#[test]
fn largest_rejects_unknown_facts_removable_hotplug_and_pseudo_disks() {
    let base = ssd("/dev/sda", 64, "sata");
    for field in ["internal", "rota", "rm", "hotplug"] {
        for value in [None, Some(true)] {
            let mut disk = base.clone();
            match field {
                "internal" => disk.internal = value.map(|_| false),
                "rota" => disk.rota = value,
                "rm" => disk.rm = value,
                _ => disk.hotplug = value,
            }
            assert!(
                select_target(
                    &Snapshot {
                        thunderbolt_attached: Some(false),
                        blockdevices: vec![disk]
                    },
                    &largest(),
                    "/dev/sdb"
                )
                .is_err()
            );
        }
    }
    for name in [
        "/dev/loop0",
        "/dev/zram0",
        "/dev/rom0",
        "/dev/mmcblk0boot0",
        "/dev/mmcblk0",
    ] {
        let mut disk = base.clone();
        disk.name = name.into();
        assert!(
            select_target(
                &Snapshot {
                    thunderbolt_attached: Some(false),
                    blockdevices: vec![disk]
                },
                &largest(),
                "/dev/sdb"
            )
            .is_err()
        );
    }
}
#[test]
fn largest_fleet_default_and_dmi_override_obey_claim_and_serial_guards() {
    use veg_common::install_config::{
        SerialTarget, Target,
        fleet::{FleetConfig, Override},
    };
    let mut c = FleetConfig::parse(include_str!(
        "../../veg-common/tests/fixtures/fleet-v2.toml"
    ))
    .unwrap();
    c.fleet.install.target = largest();
    let snapshot = Snapshot {
        thunderbolt_attached: Some(false),
        blockdevices: vec![ssd("/dev/sda", 128, "sata"), ssd("/dev/sdb", 256, "nvme")],
    };
    assert_eq!(
        select_fleet(&snapshot, &c, "", "/dev/sdc").unwrap().name,
        "/dev/sdb"
    );
    c.fleet.install.target = Target::Serial(SerialTarget {
        serial: "absent".into(),
        force: false,
    });
    c.fleet.overrides.push(Override {
        storage: None,
        serial: None,
        dmi: Some("FAKE-DMI".into()),
        hostname: None,
        target: Some(largest()),
    });
    c.validate().unwrap();
    let disk = select_fleet(&snapshot, &c, "FAKE-DMI", "/dev/sdc").unwrap();
    let (handoff, claim) =
        fleet::Handoff::prepare(&c, disk.serial.as_deref().unwrap(), "FAKE-DMI", "test", 1)
            .unwrap();
    fleet::Handoff::parse(&handoff.encode().unwrap()).unwrap();
    let claimed = FleetConfig::parse(&c.claimed_text(claim.unwrap()).unwrap()).unwrap();
    assert!(
        fleet::Handoff::prepare(
            &claimed,
            disk.serial.as_deref().unwrap(),
            "FAKE-DMI",
            "test",
            2
        )
        .is_err()
    );
    c.fleet.overrides[0].dmi = None;
    c.fleet.overrides[0].serial = Some("/dev/sda".into());
    assert!(select_fleet(&snapshot, &c, "", "/dev/sdc").is_err());
}

#[test]
fn largest_aborts_on_two_percent_near_ties_but_selects_clearly_larger_disk() {
    let mut a = ssd("/dev/sda", 1000, "sata");
    let mut b = ssd("/dev/nvme0n1", 1000, "nvme");
    a.size = 1_000_204_886_016;
    b.size = 1_000_207_286_272;
    let mut snapshot = Snapshot {
        thunderbolt_attached: Some(false),
        blockdevices: vec![a, b],
    };
    assert!(select_target(&snapshot, &largest(), "/dev/sdb").is_err());
    // Inclusive boundary: the runner-up is exactly 98% of the largest.
    snapshot.blockdevices[0].size = 980_000_000_000;
    snapshot.blockdevices[1].size = 1_000_000_000_000;
    assert!(select_target(&snapshot, &largest(), "/dev/sdb").is_err());
    snapshot.blockdevices[0].size -= 1;
    assert_eq!(
        select_target(&snapshot, &largest(), "/dev/sdb")
            .unwrap()
            .name,
        "/dev/nvme0n1"
    );
}

#[test]
fn largest_abort_lists_every_disk_and_safety_fact() {
    let mut disk = ssd("/dev/nvme0n1", 128, "nvme");
    disk.internal = None;
    let boot = ssd("/dev/sdb", 256, "usb");
    let snapshot = Snapshot {
        thunderbolt_attached: Some(false),
        blockdevices: vec![disk, boot],
    };
    let err = select_target(&snapshot, &largest(), "/dev/sdb")
        .unwrap_err()
        .to_string();
    for text in [
        "/dev/nvme0n1",
        "/dev/sdb",
        "internal=unknown",
        "rotational=false",
        "removable=false",
        "hotplug=false",
        "size=137438953472 bytes",
        "bus=nvme",
        "excluded: internal sysfs ancestry not confirmed",
        "excluded: USB transport",
    ] {
        assert!(err.contains(text), "missing {text}: {err}");
    }
}

#[test]
fn configured_wipe_can_select_swap_but_never_mounted_partitions() {
    let mut disk = ssd("/dev/sda", 200, "sata");
    let mut part = disk.clone();
    part.name = "/dev/sda1".into();
    part.kind = "part".into();
    part.mountpoints = vec![Some("[SWAP]".into())];
    disk.children = vec![part];
    let mut snapshot = Snapshot {
        thunderbolt_attached: Some(false),
        blockdevices: vec![disk],
    };
    assert!(select_target(&snapshot, &largest(), "/dev/sdb").is_ok());
    assert!(select(&snapshot, Some("/dev/sda")).is_err());
    snapshot.blockdevices[0].children[0].mountpoints = vec![Some("/mnt/old-root".into())];
    assert!(select_target(&snapshot, &largest(), "/dev/sdb").is_err());
}

#[test]
fn swap_never_qualifies_blank_or_unapproved_rule_and_snapshot_is_unchanged() {
    let mut disk = ssd("/dev/sda", 200, "sata");
    disk.mountpoints = vec![Some("[SWAP]".into())];
    let snapshot = Snapshot {
        thunderbolt_attached: Some(false),
        blockdevices: vec![disk],
    };
    for json in [
        r#""blank""#,
        r#"{"rule":{"bus":"sata","min_size":1,"max_size":999999999999,"model":"disk"},"wipe":false}"#,
    ] {
        let target = serde_json::from_str(json).unwrap();
        assert!(select_target(&snapshot, &target, "/dev/sdb").is_err());
        assert_eq!(
            snapshot.blockdevices[0].mountpoints,
            vec![Some("[SWAP]".into())]
        );
    }
}

#[test]
fn largest_unknown_internal_disk_with_swap_cannot_hide_larger_candidate() {
    let mut unknown = ssd("/dev/sdc", 500, "nvme");
    unknown.internal = None;
    unknown.mountpoints = vec![Some("[SWAP]".into())];
    let snapshot = Snapshot {
        thunderbolt_attached: Some(false),
        blockdevices: vec![ssd("/dev/sda", 200, "sata"), unknown],
    };
    assert!(
        select_target(&snapshot, &largest(), "/dev/sdb")
            .unwrap_err()
            .to_string()
            .contains("could not be proved")
    );
}
