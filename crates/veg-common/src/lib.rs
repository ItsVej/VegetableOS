//! Shared types, configuration and primitives for VegetableOS daemons.

pub mod install_config;
pub mod media;
pub mod validation;

/// Version of the `veg` runtime, shared by every daemon and the CLI.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// One-line identification string printed by every binary.
#[must_use]
pub fn banner(component: &str) -> String {
    format!("{component} {VERSION} (VegetableOS)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_names_component_and_version() {
        assert_eq!(
            banner("veg-node"),
            format!("veg-node {VERSION} (VegetableOS)")
        );
    }
}

pub mod identity;
