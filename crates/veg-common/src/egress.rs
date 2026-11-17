//! Host network contract shared by node, broker and proxy packaging.
pub const HOST: &str = "10.231.0.1";
pub const BROKER_PORT: u16 = 8444;
pub const PROXY_PORT: u16 = 4750;
/// Decision 79: guest-facing peer SSH relay on the bridge address.
pub const PEER_SSH_PORT: u16 = 4763;
/// Node-to-node peer SSH relay over fleet mTLS.
pub const FLEET_SSH_PORT: u16 = 4764;

/// Stable /16 address; collisions linearly probe the next free slot under the node workspace lock.
#[must_use]
pub fn workspace_address(project: &str) -> String {
    address_candidate(project, 0)
}

/// Deterministic linear probing over the 254 × 254 usable slots.
#[must_use]
pub fn address_candidate(project: &str, probe: u32) -> String {
    let digest = crate::identity::digest_hex(project.as_bytes());
    let value = u16::from_str_radix(&digest[..4], 16).unwrap_or(0);
    let slot = (u32::from(value) % (254 * 254) + probe) % (254 * 254);
    format!("10.231.{}.{}", 1 + slot / 254, 1 + slot % 254)
}

/// Canonical addresses in the workspace allocator's pool (not the host).
#[must_use]
pub fn valid_workspace_address(value: &str) -> bool {
    value.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| {
        let b = ip.octets();
        b[..2] == [10, 231]
            && (1..=254).contains(&b[2])
            && (1..=254).contains(&b[3])
            && ip.to_string() == value
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn addresses_are_stable_and_exclude_host_network_and_broadcast() {
        assert_eq!(super::workspace_address("alpha"), "10.231.144.242");
        let mut addresses = std::collections::HashSet::new();
        for probe in 0..254 * 254 {
            let address = super::address_candidate("alpha", probe);
            let ip: std::net::Ipv4Addr = address.parse().unwrap();
            let bytes = ip.octets();
            assert_eq!(&bytes[..2], &[10, 231]);
            assert!((1..=254).contains(&bytes[2]));
            assert!((1..=254).contains(&bytes[3]));
            assert_ne!(address, super::HOST);
            assert!(addresses.insert(address));
        }
        assert_ne!(
            super::workspace_address("alpha"),
            super::workspace_address("beta")
        );
    }
}
