use super::*;

fn machine() -> Machine {
    Machine {
        product: "laptop (inside Debian)".into(),
        memory_gib: 16,
        threads: 8,
        disk_gib: 70,
        uuid: "00000000-0000-4000-8000-000000000001".into(),
        serial: "VEGPC-0123456789ab".into(),
        hub: Ipv4Addr::new(192, 168, 1, 20),
        data: "/home/vegetableos-machine".into(),
        canopy: None,
        packages: Vec::new(),
    }
}

#[test]
fn only_what_the_owner_needs_gets_out_of_the_machine() {
    let key = "3f".repeat(32);
    for (line, state) in [
        (
            format!("[   41.2] veg-node[812]: vegetableos-join: waiting {key}"),
            Some(State::Waiting(key.clone())),
        ),
        (
            "vegetableos-join: joined radish".into(),
            Some(State::Running("radish".into())),
        ),
        ("vegetableos-join: expired".into(), Some(State::Expired)),
        ("vegetableos-join: waiting 3f9c".into(), None),
        (
            "vegetableos-join: joined https://evil.example/".into(),
            None,
        ),
        ("vegetableos-join: joined Run:curl".into(), None),
        ("vegetableos-join: joined".into(), None),
        ("radish login:".into(), None),
    ] {
        assert_eq!(hear(&line), state, "{line}");
    }
}

#[test]
fn the_machine_has_no_way_in_and_knows_its_hub() {
    let machine = machine();
    let network = network(&machine);
    assert!(network[1].starts_with("user,id=lan,net=198.18.0.0/24,ipv6=off"));
    assert!(
        !network[1].contains("hostfwd=") || network[1].ends_with(",hostfwd=tcp:127.0.0.1:4722-:22")
    );
    let hint = network[5].rsplit_once("tmpfiles.extra=").unwrap().1;
    let hint = base64::engine::general_purpose::STANDARD
        .decode(hint)
        .unwrap();
    assert!(
        String::from_utf8(hint)
            .unwrap()
            .ends_with("hub-hint 0644 root root - 192.168.1.20\n")
    );

    let arguments = arguments(&machine, &machine.file("disk.raw"));
    let after = |flag: &str| {
        let at = arguments.iter().position(|a| a == flag).unwrap();
        arguments[at + 1].as_str()
    };
    assert_eq!(after("-m"), "16G");
    assert_eq!(
        after("-sandbox"),
        "on,spawn=deny,elevateprivileges=deny,obsolete=deny"
    );
    assert_eq!(
        after("-smbios"),
        "type=1,product=laptop (inside Debian),uuid=00000000-0000-4000-8000-000000000001"
    );
    // Virtio keeps 20 bytes. The hub knows these machines by the start of their serial.
    assert!(machine.serial.starts_with(veg_common::PC_DISK) && machine.serial.len() <= 20);
    // Without a place in the boot order, the firmware puts its shell before the disk.
    assert!(
        arguments.contains(
            &"virtio-blk-pci,drive=root,bootindex=1,serial=VEGPC-0123456789ab".to_owned()
        )
    );
}

#[test]
fn the_service_and_its_fence_belong_together() {
    let unit = include_str!("../vegetableos-machine.service");
    assert!(unit.contains("\nUser=vegetableos-machine\n"));
    assert!(super::super::FENCE.contains("meta skuid \"vegetableos-machine\" jump vm\n"));
    // The output hook would see service addresses before they turn into containers.
    assert!(super::super::FENCE.contains("hook postrouting"));
    let grace: u64 = STOPPING.as_secs();
    assert!(unit.contains("TimeoutStopSec=3min") && grace < 180);
    assert!(unit.contains("RestartPreventExitStatus=2"));
}
