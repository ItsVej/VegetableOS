//! Shared types, configuration and primitives for VegetableOS daemons.

pub mod desktop;
pub mod install_config;
pub mod ledger;
pub mod media;
pub mod validation;

/// Scope shared by the node restore path and owner CLI.
pub const RESTORE_SCOPE: &str = "Restore rolls back this workspace's local disks and the instance's own Incus configuration and devices to the snapshot. It does not undo pushes, messages, spend or anything outside the VM.";

/// How the disk serial of a machine starts that runs inside a PC its owner keeps using. Such a
/// machine sleeps when that PC does.
pub const PC_DISK: &str = "VEGPC-";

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

pub mod push;

pub mod release;

pub mod template_store;

pub mod adoption_control;

pub mod updates;

pub mod owner_user;

pub mod operator_access;

/// Default OpenAI model for native fleet clients.
pub const DEFAULT_MODEL: &str = "gpt-6.1-sol";
/// Claude discovery fallback when the adapter catalog is unavailable.
pub const CLAUDE_MODEL: &str = "claude-sonnet-4-5-20250929";
/// Default native Grok subscription model.
pub const GROK_MODEL: &str = "grok-4.7";
/// Exact subscription-backed Gemini model exposed by the hub Antigravity adapter.
pub const GEMINI_MODEL: &str = "gemini-3.8-flash-high";
/// Default native Meta model and its catalog metadata.
pub const MUSE_MODEL: &str = "muse-wonder-1.0";
/// Tenant MCP input ceiling; model requests have no broker byte cap.
pub const TENANT_REQUEST_BYTES: u64 = 1_048_576;

pub mod instructions;
pub mod workspace_access;

pub mod scoring;

/// Fleet prompts are data, bounded in UTF-8 bytes. Ordinary multiline text is allowed.
#[must_use]
pub fn valid_work_prompt(prompt: &str) -> bool {
    !prompt.trim().is_empty()
        && prompt.len() <= 8192
        && !prompt
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}
#[test]
fn work_prompt_bounds_and_controls() {
    assert!(valid_work_prompt("hello\nworld\t🫛"));
    for prompt in ["", "  ", "nul\0byte", "escape\u{1b}", "delete\u{7f}"] {
        assert!(!valid_work_prompt(prompt));
    }
    assert!(valid_work_prompt(&"x".repeat(8192)));
    assert!(!valid_work_prompt(&"x".repeat(8193)));
}

pub mod workspace_mcp;

pub mod workspace_ssh;

pub mod t3_runtime;

pub mod model_transport;
pub mod recovery;
