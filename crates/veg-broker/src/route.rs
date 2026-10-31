//! Host-selected subscription origin. Metered is deliberately unavailable.
use crate::{Config, Result};
use veg_common::ledger::ReservationRoute;

pub fn subscription_origin(config: &Config) -> Result<Option<&str>> {
    if config.route == ReservationRoute::Metered {
        return Ok(None);
    }
    let Some(base) = config.upstream.as_deref() else {
        return Ok(None);
    };
    let uri: ureq::http::Uri = base.parse().map_err(|_| "invalid subscription origin")?;
    if base.contains(['#', '?'])
        || uri.scheme_str() != Some("http")
        || !["127.0.0.1", "[::1]"].contains(&uri.host().unwrap_or(""))
        || uri.authority().is_none_or(|a| a.as_str().contains('@'))
        || uri.path_and_query().is_some_and(|p| p.as_str() != "/")
    {
        return Err("subscription origin must be literal loopback HTTP".into());
    }
    Ok(Some(base))
}

#[must_use]
pub fn openai_model(model: &str) -> bool {
    let name = model.to_ascii_lowercase();
    !name.contains("claude")
        && !name.contains("gemini")
        && (name.starts_with("gpt-") || ["o1", "o3", "o3-mini", "o4-mini"].contains(&name.as_str()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn model_allowlist() {
        for name in ["gpt-5-codex", "gpt-test", "o1", "o3", "o3-mini", "o4-mini"] {
            assert!(super::openai_model(name));
        }
        for name in [
            "",
            "claude-opus",
            "gemini-pro",
            "gpt-claude",
            "gpt-gemini",
            "grok-4",
            "o3-unknown",
        ] {
            assert!(!super::openai_model(name));
        }
    }
}
