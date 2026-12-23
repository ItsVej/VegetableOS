use super::*;

#[test]
fn a_pc_keeps_at_least_half_of_itself() {
    let share = |memory, threads, free| Share::of(memory, threads, free, None).unwrap();
    assert_eq!(
        share(32, 16, 63),
        Share {
            memory: 16,
            threads: 8,
            pool: 35
        }
    );
    assert_eq!(
        share(64, 32, 400),
        Share {
            memory: 32,
            threads: 16,
            pool: 178
        }
    );
    // The smallest PC that can join. The disk never gets the last 5 GB.
    assert_eq!(
        share(16, 2, 59),
        Share {
            memory: 8,
            threads: 2,
            pool: 32
        }
    );
    assert_eq!(share(16, 2, 59).work(), 15);
    let small = Share::of(16, 4, 58, None).unwrap_err();
    assert!(
        small.contains("needs 59 GB") && small.contains("Free 1 GB"),
        "{small}"
    );
    assert!(
        Share::of(13, 4, 100, None)
            .unwrap_err()
            .contains("needs a PC with 16 GB")
    );
    assert_eq!(Share::of(8, 4, 100, Some(6)).unwrap().memory, 6);
    assert!(Share::of(8, 4, 100, Some(7)).is_err());
    assert!(Share::of(32, 4, 100, Some(2)).is_err());
    // A laptop of 16 GB whose graphics keep 2 of them.
    assert_eq!(Share::of(14, 4, 100, None).unwrap().memory, 7);
    // The same limits hold for a machine that is there already.
    assert_eq!(allowed(6, 8), Ok(6));
    assert!(allowed(7, 8).is_err() && allowed(3, 32).is_err());
}

#[test]
fn the_installer_accepts_every_disk_that_a_pc_can_offer() {
    for free in 59..300 {
        let pool = Share::of(16, 4, free, None).unwrap().pool;
        let chosen = Storage {
            version: 1,
            root_gib: SMALL_ROOT_GIB,
        };
        let disk = Storage::threshold(SMALL_ROOT_GIB, pool) << 30;
        assert_eq!(
            Storage::root_size(Some(&chosen), disk),
            Some(SMALL_ROOT_GIB)
        );
        assert_eq!(Storage::pool_bytes(SMALL_ROOT_GIB, disk), pool << 30);
    }
}

#[test]
fn known_systems_get_their_own_packages_and_others_none() {
    for (release, name, tool) in [
        (
            "NAME=\"CachyOS Linux\"\nID=cachyos\nID_LIKE=arch\n",
            "CachyOS",
            "pacman",
        ),
        (
            "NAME=\"Debian GNU/Linux\"\nID=debian\n",
            "Debian",
            "apt-get",
        ),
        (
            "NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n",
            "Ubuntu",
            "apt-get",
        ),
        (
            "NAME=\"Linux Mint\"\nID=linuxmint\nID_LIKE=\"ubuntu debian\"\n",
            "Linux Mint",
            "apt-get",
        ),
        ("NAME=\"Fedora Linux\"\nID=fedora\n", "Fedora", "dnf"),
        ("NAME=\"NixOS, or so\"\nID=nixos\n", "NixOS or so", ""),
        ("", "Linux", ""),
    ] {
        let system = System::parse(release);
        let install = system.family.map_or("", |family| family.install[0]);
        assert_eq!((system.name.as_str(), install), (name, tool));
    }
}

#[test]
fn the_link_to_the_network_comes_from_the_route() {
    let route = "1.1.1.1 via 192.168.1.1 dev wlp2s0 src 192.168.1.31 uid 1000 \n    cache";
    assert_eq!(link(route).as_deref(), Some("wlp2s0"));
    assert_eq!(link("RTNETLINK answers: Network is unreachable"), None);
}

#[test]
fn every_state_tells_the_owner_what_to_do() {
    let machine = Machine {
        product: String::new(),
        memory_gib: 16,
        threads: 8,
        disk_gib: 70,
        uuid: String::new(),
        serial: String::new(),
        hub: Ipv4Addr::LOCALHOST,
        data: "/home/vegetableos-machine".into(),
        canopy: Some("https://vegos.example.com".into()),
        packages: Vec::new(),
    };
    let asked = Asked {
        name: Some("laptop"),
        ..Asked::default()
    };
    let say = |state: State| describe(&machine, &asked, Some(&state));
    let link = say(State::Waiting("3f9c".into()));
    assert!(
        link.contains("\nhttps://vegos.example.com/machines#join=3f9c\n"),
        "{link}"
    );
    assert!(say(State::Expired).ends_with("veg machine add laptop"));
    assert!(say(State::Failed("no disk".into())).ends_with("veg machine add laptop"));
    assert!(say(State::Running("radish".into())).starts_with("Radish is running. 16 GB"));
}
