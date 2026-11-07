//! Fixed subscription transport and provider-family inventory presentation.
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

/// Live adapter inventory. No redirects, environment proxies or local model grants.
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
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut response.body_mut().as_reader(), &mut bytes)
        .map_err(|_| "invalid catalog")?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| "invalid catalog")?;
    let data = value["data"].as_array().ok_or("invalid catalog")?;
    let mut models: Vec<_> = data
        .iter()
        .filter_map(|item| item["id"].as_str())
        .map(str::to_owned)
        .collect();
    models.sort_by(|a, b| {
        let claude_a = claude_model(a);
        let claude_b = claude_model(b);
        claude_a.cmp(&claude_b).then_with(|| {
            if claude_a && claude_b {
                claude_version(b).cmp(&claude_version(a))
            } else {
                a.cmp(b)
            }
        })
    });
    models.dedup();
    Ok(models)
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
        let mut ordered = catalog
            .iter()
            .filter(|m| super::claude_model(m))
            .collect::<Vec<_>>();
        ordered.sort_by_key(|m| std::cmp::Reverse(super::claude_version(m)));
        assert_eq!(ordered[0], "claude-opus-4-7");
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
