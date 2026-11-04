//! Standing, directed command permissions. No network authority is represented here.
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub source: String,
    pub target: String,
    pub timeout_seconds: u64,
    pub output_bytes: usize,
    pub calls_per_minute: u32,
    /// This beta serializes commands node-wide; only one is supported.
    pub concurrency: u32,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub pairs: Vec<Pair>,
}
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
impl Policy {
    /// Validate a bounded, unambiguous policy.
    /// # Errors
    /// Rejects duplicate pairs, runtime names, and unsafe limits.
    pub fn validate(&self) -> Result<(), String> {
        if self.pairs.len() > 64 {
            return Err("too many workspace pairs".into());
        }
        let mut seen = std::collections::BTreeSet::new();
        for p in &self.pairs {
            if !workspace(&p.source)
                || !workspace(&p.target)
                || p.source == p.target
                || !seen.insert((&p.source, &p.target))
                || !(1..=900).contains(&p.timeout_seconds)
                || !(1..=8192).contains(&p.output_bytes)
                || !(1..=30).contains(&p.calls_per_minute)
                || p.concurrency != 1
            {
                return Err("invalid workspace access pair or limits".into());
            }
        }
        Ok(())
    }
    #[must_use]
    pub fn peer(&self, source: &str, target: &str) -> Option<&Pair> {
        self.pairs
            .iter()
            .find(|p| p.source == source && p.target == target)
    }
    #[must_use]
    pub fn narrows(&self, old: &Self) -> bool {
        self.pairs.iter().all(|p| {
            old.peer(&p.source, &p.target).is_some_and(|o| {
                p.timeout_seconds <= o.timeout_seconds
                    && p.output_bytes <= o.output_bytes
                    && p.calls_per_minute <= o.calls_per_minute
                    && p.concurrency <= o.concurrency
            })
        })
    }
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
        if !workspace(&self.target)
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
