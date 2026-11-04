//! Shared types, configuration and primitives for VegetableOS daemons.

pub mod install_config;
pub mod ledger;
pub mod media;
pub mod validation;

/// Scope shared by the node restore path and owner CLI.
pub const RESTORE_SCOPE: &str = "Restore rolls back this workspace's local disks and the instance's own Incus configuration and devices to the snapshot. It does not undo pushes, messages, spend or anything outside the VM.";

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

pub mod egress;
pub mod tls;

#[cfg(feature = "authz")]
pub mod authz;

pub mod bootstrap;
pub mod tunnel;

pub mod monitoring;

pub mod release;

pub mod adoption_control;

pub mod updates;

pub mod owner_user;

pub mod operator_access;

/// Owner-approved default for the fleet ChatGPT subscription route.
pub const DEFAULT_MODEL: &str = "gpt-6.1-sol";

pub mod instructions;
pub mod workspace_access;

pub mod scoring;

pub mod termination;
