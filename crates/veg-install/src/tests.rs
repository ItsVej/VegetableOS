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
    "found 0"
);
rejects!(serial_substring, ONE, "veg.disk=TARG", "found 0");
rejects!(
    duplicate_serial,
    include_str!("../fixtures/duplicate.json"),
    "veg.disk=TARGET",
    "found 2"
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

rejects!(serial_is_case_sensitive, ONE, "veg.disk=target", "found 0");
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
            .contains("found 2")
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
            .contains("found 2")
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
            .contains("found 0")
    );
}
#[test]
fn config_serial_can_choose_a_data_disk() {
    use veg_common::install_config::{SerialTarget, Target};
    let snapshot = Snapshot::parse(include_str!("../fixtures/data.json")).unwrap();
    let target = Target::Serial(SerialTarget {
        serial: "INTERNAL".into(),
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
        serial: Some("INTERNAL".into()),
        dmi: None,
        hostname: Some("veg-xps-01".into()),
        target: Some(Target::Serial(SerialTarget {
            serial: "INTERNAL".into(),
        })),
    });
    assert_eq!(
        select_fleet(&snapshot, &c, "", "/dev/sdb").unwrap().name,
        "/dev/sda"
    );
    assert!(select_fleet(&snapshot, &c, "", "/dev/sda").is_err());
    c.fleet.overrides.push(Override {
        serial: None,
        dmi: Some("FAKE-DMI".into()),
        hostname: None,
        target: None,
    });
    assert!(select_fleet(&snapshot, &c, "FAKE-DMI", "/dev/sdb").is_err());
}
