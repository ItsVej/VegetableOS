use std::time::Duration;
use veg_common::identity;
use veg_node::fleet::{self, HubChallenge};
#[test]
fn join_credential_holder_cannot_impersonate_pinned_hub() {
    let (real, public) = identity::generate().unwrap();
    let (fake, _) = identity::generate().unwrap();
    let challenge = HubChallenge::new("00000000-0000-4000-8000-000000000019").unwrap();
    let signature = identity::sign(&real, challenge.message()).unwrap();
    let next = HubChallenge::new("00000000-0000-4000-8000-000000000019").unwrap();
    assert_ne!(next.message(), challenge.message());
    assert!(next.verify(&public, &signature).is_err());
    challenge.verify(&public, &signature).unwrap();
    // Knowing the fixture join secret confers no hub identity authority.
    let fresh = HubChallenge::new("00000000-0000-4000-8000-000000000019").unwrap();
    let signature = identity::sign(&fake, fresh.message()).unwrap();
    assert!(fresh.verify(&public, &signature).is_err());
    println!(
        "S12d-PINNED-HUB-PROOF: fresh challenge; replay and join-holder impersonation rejected"
    );
}
#[test]
fn duplicate_hub_mdns_responder_blocks_tunnel_even_with_same_key() {
    use mdns_sd::{IfKind, ServiceDaemon};
    // Isolate test discovery on loopback and an ephemeral port. No LAN queries.
    let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    drop(socket);
    let daemon = ServiceDaemon::new_with_port(port).unwrap();
    daemon.disable_interface(IfKind::All).unwrap();
    daemon
        .enable_interface(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST))
        .unwrap();
    let (_, public) = identity::generate().unwrap();
    let id = "00000000-0000-4000-8000-000000000019";
    let own = "00000000-0000-4000-8000-000000000001";
    let other = "00000000-0000-4000-8000-000000000002";
    let responder = ServiceDaemon::new_with_port(port).unwrap();
    responder.disable_interface(IfKind::All).unwrap();
    responder
        .enable_interface(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST))
        .unwrap();
    fleet::advertise(&responder, id, &public, other).unwrap();
    let result = fleet::preflight(&daemon, id, own, Duration::from_secs(5));
    assert_eq!(result.unwrap_err(), fleet::DUPLICATE);
    fleet::preflight(&daemon, id, other, Duration::from_millis(400)).unwrap();
    fleet::preflight(
        &daemon,
        "00000000-0000-4000-8000-000000000099",
        own,
        Duration::from_millis(400),
    )
    .unwrap();
    daemon
        .shutdown()
        .unwrap()
        .recv_timeout(Duration::from_secs(2))
        .unwrap();
    responder
        .shutdown()
        .unwrap()
        .recv_timeout(Duration::from_secs(2))
        .unwrap();
    println!(
        "S12b-DUPLICATE-HUB-PROOF: fake mDNS hub with same fleet ID blocks tunnel; own instance and other fleet do not"
    );
}
