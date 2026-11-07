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

/// Exact ASCII Claude namespace, bounded before consulting the live adapter.
#[must_use]
pub fn claude_model(model: &str) -> bool {
    vendor_model(model, "claude-")
}

#[must_use]
pub fn grok_model(model: &str) -> bool {
    vendor_model(model, "grok-")
}

#[must_use]
pub fn gemini_model(model: &str) -> bool {
    vendor_model(model, "gemini-")
}

#[must_use]
pub fn muse_model(model: &str) -> bool {
    vendor_model(model, "muse-")
}

fn vendor_model(model: &str, prefix: &str) -> bool {
    model.len() <= 128
        && model.strip_prefix(prefix).is_some_and(|suffix| {
            suffix.split(['.', '-']).all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
        })
}

/// Numeric generation, minor, tier, date; lexical ID breaks remaining ties.
/// Unversioned aliases sort below versioned models. Supports 3-5 and 3.5 forms.
#[must_use]
pub fn claude_version(model: &str) -> (u64, u64, u8, u64, &str) {
    let parts: Vec<_> = model.split(['-', '.']).collect();
    let numbers: Vec<u64> = parts
        .iter()
        .skip(1)
        .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        .map(|p| p.parse().unwrap_or(u64::MAX))
        .collect();
    let version: Vec<_> = numbers.iter().copied().filter(|n| *n < 10_000).collect();
    let date = numbers.iter().copied().find(|n| *n >= 10_000).unwrap_or(0);
    let tier = if parts.contains(&"opus") {
        4
    } else if parts.contains(&"fable") {
        3
    } else if parts.contains(&"sonnet") {
        2
    } else {
        u8::from(parts.contains(&"haiku"))
    };
    (
        *version.first().unwrap_or(&0),
        *version.get(1).unwrap_or(&0),
        tier,
        date,
        model,
    )
}

/// Exact model approvals remain exact. Only a separately signed catalog grant
/// permits all served Claude IDs; signing in alone cannot expand a route.
/// Grok, Gemini and Muse remain exact-model and require live availability.
#[must_use]
pub fn served_models(
    configured: &[String],
    catalog: &[String],
    claude_catalog_enabled: bool,
) -> Vec<String> {
    let mut models: Vec<_> = configured
        .iter()
        .filter(|m| {
            !claude_model(m)
                && (!(grok_model(m) || gemini_model(m) || muse_model(m)) || catalog.contains(m))
        })
        .cloned()
        .collect();
    let mut claude: Vec<_> = catalog
        .iter()
        .filter(|m| claude_model(m) && (claude_catalog_enabled || configured.contains(m)))
        .cloned()
        .collect();
    claude.sort_by(|a, b| claude_version(b).cmp(&claude_version(a)));
    claude.dedup();
    models.extend(claude);
    models
}

/// Fail closed on timeout, redirect, bad JSON or oversized responses. No cache:
/// account removal is reflected at the next request, without restarting broker.
pub fn model_catalog(config: &Config, credential: &str) -> Result<Vec<String>> {
    let base = subscription_origin(config)?.ok_or("subscription unavailable")?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(std::time::Duration::from_secs(2)))
        .build()
        .into();
    let mut response = agent
        .get(format!("{}/v1/models", base.trim_end_matches('/')))
        .header("Authorization", format!("Bearer {credential}"))
        .call()
        .map_err(|_| "catalog unavailable")?;
    if !response.status().is_success() {
        return Err("catalog unavailable".into());
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(65536)
        .read_to_vec()
        .map_err(|_| "invalid catalog")?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| "invalid catalog")?;
    let data = value["data"].as_array().ok_or("invalid catalog")?;
    Ok(data
        .iter()
        .filter_map(|item| item["id"].as_str())
        .filter(|m| claude_model(m) || grok_model(m) || gemini_model(m) || muse_model(m))
        .map(str::to_owned)
        .collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn claude_shape_catalog_and_order() {
        for model in [
            "claude-opus-4-7",
            "claude-3-5-sonnet-20241022",
            "claude-fable-4.8",
            "claude-sonnet",
        ] {
            assert!(super::claude_model(model));
        }
        for model in [
            "",
            "Claude-opus-4-7",
            "claude-",
            "claude--opus",
            "claude-opus.-4",
            "claude-opus-.4",
            "claude-opus..4",
            "claude-opus/",
            "claude-opus_4",
            "claude-opus:4",
            "claude-öpus",
            "gpt-claude-4",
            "gemini-pro",
            "claude-4-",
        ] {
            assert!(!super::claude_model(model), "{model}");
        }
        assert!(!super::claude_model(&format!("claude-{}", "a".repeat(122))));
        let catalog: Vec<String> = [
            "claude-haiku-4-5-20251001",
            "claude-haiku-4-7-20261101",
            "claude-sonnet-4-5-20250929",
            "claude-opus-4-6",
            "claude-opus-4-7",
            "claude-fable-4-5",
            "claude-opus-4-5",
            "gpt-claude",
            "claude-Bad",
        ]
        .map(str::to_owned)
        .into();
        let configured = vec!["gpt-test".into(), veg_common::CLAUDE_MODEL.into()];
        assert_eq!(
            super::served_models(&configured, &catalog, true),
            [
                "gpt-test",
                "claude-opus-4-7",
                "claude-haiku-4-7-20261101",
                "claude-opus-4-6",
                "claude-opus-4-5",
                "claude-fable-4-5",
                "claude-sonnet-4-5-20250929",
                "claude-haiku-4-5-20251001"
            ]
        );
        assert_eq!(
            super::served_models(&configured, &catalog, false),
            ["gpt-test", veg_common::CLAUDE_MODEL]
        );
        assert_eq!(super::served_models(&configured, &[], true), ["gpt-test"]);
        assert_eq!(
            super::served_models(&["gpt-test".into()], &catalog, false),
            ["gpt-test"]
        );
        assert_eq!(
            super::served_models(&["claude-opus-4-6".into()], &catalog, false),
            ["claude-opus-4-6"]
        );
        assert!(super::served_models(&["claude-opus-4-8".into()], &catalog, false).is_empty());
        assert!(
            super::claude_version("claude-opus-4.10") > super::claude_version("claude-opus-4-9")
        );
        assert!(
            super::claude_version("claude-opus-4-7") > super::claude_version("claude-opus-latest")
        );
    }

    #[test]
    fn model_allowlist() {
        for name in ["gpt-6.1-sol", "gpt-test", "o1", "o3", "o3-mini", "o4-mini"] {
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
