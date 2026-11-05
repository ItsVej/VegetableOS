//! Structured, credential-free owner MCP entries. No arbitrary harness JSON.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Server {
    Remote {
        url: String,
        #[serde(default)]
        sse: bool,
        #[serde(default)]
        env_names: Vec<String>,
    },
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env_names: Vec<String>,
    },
    Catalog {
        package: String,
    },
}
pub type Workspaces = BTreeMap<String, BTreeMap<String, Server>>;
#[must_use]
pub fn name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        && value != "veg-mcp"
}
/// # Errors
/// Rejects unsupported packages or a changed bundled payload.
pub fn package(package: &str) -> Result<&'static str, String> {
    let catalog: serde_json::Value =
        serde_json::from_str(include_str!("../../../catalog/mcp/catalog.json"))
            .map_err(|_| "invalid MCP catalog")?;
    let entry = catalog
        .as_array()
        .and_then(|a| a.iter().find(|v| v["name"] == package))
        .ok_or("unknown MCP package")?;
    let content = include_str!("../../../catalog/mcp/reference.py");
    if entry["version"] != "1.0.0"
        || entry["license"] != "Apache-2.0"
        || entry["sha256"] != crate::identity::digest_hex(content.as_bytes())
    {
        return Err("MCP package integrity mismatch".into());
    }
    Ok(content)
}
// Conservative heuristic, intentionally rejecting some legitimate opaque IDs.
fn secret_literal(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    [
        "sk-",
        "ghp_",
        "gho_",
        "ghs_",
        "github_pat_",
        "glpat-",
        "xoxa-",
        "xoxb-",
        "xoxp-",
        "xoxr-",
        "xoxs-",
        "akia",
        "aiza",
        "ya29.",
        "eyj",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
        || (value.len() >= 24
            && value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
            && value.bytes().any(|c| c.is_ascii_alphabetic())
            && value.bytes().any(|c| c.is_ascii_digit()))
}
impl Server {
    /// # Errors
    /// Rejects literals likely to hold credentials; diagnostics never echo input.
    pub fn validate(&self) -> Result<(), String> {
        let env = match self {
            Self::Remote { url, env_names, .. } => {
                // Deliberately conservative: no userinfo, query, fragments, percent escapes
                // or opaque long path components (common bearer-token carriers).
                let rest = url
                    .strip_prefix("https://")
                    .or_else(|| url.strip_prefix("http://"))
                    .ok_or("MCP URL must be HTTP(S)")?;
                let host = rest.split('/').next().unwrap_or_default();
                if (!env_names.is_empty() && !url.starts_with("https://"))
                    || env_names.len() > 1
                    || host.is_empty()
                    || !host
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b))
                    || url.contains(['@', '?', '#', '%'])
                    || url.len() > 512
                    || rest.split('/').any(|s| s.len() > 64 || secret_literal(s))
                    || url
                        .bytes()
                        .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
                {
                    return Err("MCP URL may contain credentials or is invalid".into());
                }
                env_names
            }
            Self::Stdio {
                command,
                args,
                env_names,
            } => {
                if !command.starts_with('/')
                    || command.contains("..")
                    || command.len() > 240
                    || !command
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c))
                    || args.len() > 32
                    || args.iter().any(|a| {
                        a.len() > 240
                            || a.chars().any(char::is_control)
                            || a.contains(['=', '@', '?', '#', '%'])
                            || [
                                "token",
                                "secret",
                                "password",
                                "key",
                                "auth",
                                "bearer",
                                "credential",
                                "header",
                            ]
                            .iter()
                            .any(|word| a.to_ascii_lowercase().contains(word))
                            || a == "-k"
                            || a.contains(": ")
                            || a.split(|c: char| c == '/' || c == ':' || c.is_whitespace())
                                .any(secret_literal)
                            || a.to_ascii_lowercase().contains("secret")
                            || a.to_ascii_lowercase().contains("password")
                            || a.contains("://")
                            || a.split('/').any(|s| s.len() > 64)
                    })
                {
                    return Err(
                        "use an installed absolute command and credential-free arguments".into(),
                    );
                }
                env_names
            }
            Self::Catalog { package: id } => {
                package(id)?;
                return Ok(());
            }
        };
        if env.len() > 32
            || env.iter().any(|s| {
                s.is_empty()
                    || s.len() > 64
                    || !s
                        .bytes()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
                    || s.as_bytes()[0].is_ascii_digit()
            })
        {
            return Err("MCP environment accepts variable names only".into());
        }
        Ok(())
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn pins_and_secret_literals() {
        package("clock").unwrap();
        package("workspace-info").unwrap();
        assert!(package("missing").is_err());
        for url in [
            "https://example.com/mcp/sk-ak-0123456789abcdef0123456789abcdef/sse",
            "https://example.com/mcp/abcd1234abcd1234abcd1234",
            "https://u:secret@example.com",
            "https://example.com?token=abc",
            "https://example.com/#token",
            "https://example.com/%61",
        ] {
            assert!(
                Server::Remote {
                    url: url.into(),
                    sse: false,
                    env_names: vec![]
                }
                .validate()
                .is_err()
            );
        }
        for raw in [
            r#"{"type":"remote","url":"https://example.com","headers":{"Authorization":"Bearer x"}}"#,
            r#"{"type":"stdio","command":"/bin/x","env":{"TOKEN":"secret"}}"#,
        ] {
            assert!(serde_json::from_str::<Server>(raw).is_err());
        }
        for args in [
            vec!["--api-key", "ghp_0123456789abcdefghijklmnopqrstuvwxyzAB"],
            vec!["Authorization: Bearer ghp_0123456789abcdefghijklmnopqrstuvwxyzAB"],
            vec!["--auth", "value"],
            vec!["-k", "value"],
            vec!["x\tghp_0123456789abcdefghijklmnopqrstuvwxyzAB"],
        ] {
            assert!(
                Server::Stdio {
                    command: "/usr/bin/python3".into(),
                    args: args.into_iter().map(str::to_owned).collect(),
                    env_names: vec![]
                }
                .validate()
                .is_err()
            );
        }
        assert!(
            Server::Remote {
                url: "http://example.com/mcp".into(),
                sse: false,
                env_names: vec!["API_KEY".into()]
            }
            .validate()
            .is_err()
        );
        assert!(!name("veg-mcp"));
        Server::Remote {
            url: "https://example.com/mcp".into(),
            sse: false,
            env_names: vec!["API_KEY".into()],
        }
        .validate()
        .unwrap();
    }
}
