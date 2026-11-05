//! Bounded same-node commands. No network authority is represented here.
use serde::{Deserialize, Serialize};
/// Only canonical workspace instance names, never runtime or host names.
#[must_use]
pub fn workspace(value: &str) -> bool {
    value.strip_prefix("ws-").is_some_and(|name| {
        !name.is_empty()
            && name.len() <= 40
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && name.as_bytes()[0].is_ascii_lowercase()
            && !name.ends_with('-')
    })
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub target: String,
    pub command: String,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub timeout_seconds: Option<u64>,
}
impl Run {
    /// # Errors
    /// Rejects non-workspaces, oversized commands and malformed execution options.
    pub fn validate(&self) -> Result<(), String> {
        if !workspace(&format!("ws-{}", self.target))
            || self.command.is_empty()
            || self.command.len() > 512
            || self.command.contains('\0')
            || self
                .timeout_seconds
                .is_some_and(|v| !(1..=900).contains(&v))
            || self.cwd.as_ref().is_some_and(|p| {
                !p.starts_with('/')
                    || p.len() > 256
                    || p.contains('\0')
                    || p.split('/').any(|s| s == "..")
            })
        {
            return Err("invalid workspace command".into());
        }
        Ok(())
    }
}
