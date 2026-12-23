use super::*;

#[test]
fn a_name_cannot_become_an_option_or_a_command() {
    for bad in ["", "-oProxyCommand=sh", "pc;reboot", "pc $(id)", "pc'"] {
        assert!(Pc::new(Some(bad)).is_err(), "{bad}");
    }
    let pc = Pc::new(Some("owner@laptop")).unwrap();
    let command = pc.command(&root(&pc.here(PROGRAM, "remove")), false);
    let last = command.get_args().last().unwrap().to_str().unwrap();
    assert_eq!(
        last,
        r#"sh -c 's=sudo; [ "$(id -u)" != 0 ] || s=; $s /usr/local/bin/vegetableos-machine machine here remove --as owner@laptop'"#
    );
}

#[test]
fn the_hub_says_which_address_it_uses() {
    let route = br#"[{"dst":"1.1.1.1","gateway":"192.168.1.1","dev":"eno1","prefsrc":"192.168.1.20","flags":[],"uid":1000,"cache":[]}]"#;
    assert_eq!(address(route), Some(Ipv4Addr::new(192, 168, 1, 20)));
    assert_eq!(address(b"[]"), None);
    assert_eq!(address(b"RTNETLINK answers: Network is unreachable"), None);
}
