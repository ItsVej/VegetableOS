//! Bounded credential-free fleet instructions, shared by owner and node transports.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub agents: String,
    pub skills: Vec<Skill>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub workspace_mcp: crate::workspace_mcp::Workspaces,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub workspace_agents: BTreeMap<String, String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skill {
    pub name: String,
    pub repo: String,
    pub subpath: String,
    pub commit: String,
    pub enabled: bool,
    /// None targets all workspaces; an empty list targets none. Entries are node/workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspaces: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_workspaces: Vec<String>,
    pub files: BTreeMap<String, String>,
}
#[must_use]
pub fn relative(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 240
        && path.split('/').all(|s| {
            !s.is_empty()
                && s != "."
                && s != ".."
                && s.chars()
                    .all(|c| !c.is_control() && !matches!(c, '/' | '\\'))
        })
}
#[must_use]
pub fn pin(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
#[must_use]
pub fn skill_document(text: &str) -> bool {
    #[derive(Deserialize)]
    struct Metadata {
        name: String,
        description: String,
    }
    let Some(front) = text
        .strip_prefix("---\n")
        .and_then(|s| s.split_once("\n---\n").map(|p| p.0))
    else {
        return false;
    };
    serde_saphyr::from_str::<Metadata>(front).is_ok_and(|m| {
        !m.name.is_empty()
            && m.name.len() <= 64
            && m.name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !m.description.trim().is_empty()
            && m.description.len() <= 4096
    })
}
#[must_use]
pub fn workspace_target(target: &str) -> bool {
    target.split_once('/').is_some_and(|(node, workspace)| {
        crate::validation::valid_team(node)
            && workspace.len() <= 40
            && workspace
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_lowercase)
            && crate::validation::valid_dns(workspace, false)
            && !workspace.contains('.')
    })
}
/// Keep Windows targets readable by older nodes without matching an enrolled Linux identity.
#[must_use]
pub fn windows_target(node: &str, workspace: &str) -> String {
    format!(
        "winn-{}/{workspace}",
        node.strip_prefix("node-").unwrap_or(node)
    )
}
impl Config {
    #[must_use]
    pub fn for_workspace(&self, target: &str) -> Self {
        let mut config = self.clone();
        config.workspace_mcp.retain(|t, _| t == target);
        config.workspace_agents.retain(|t, _| t == target);
        config.skills.retain(|s| {
            !s.excluded_workspaces.iter().any(|t| t == target)
                && s.workspaces
                    .as_ref()
                    .is_none_or(|targets| targets.iter().any(|t| t == target))
        });
        for skill in &mut config.skills {
            skill.workspaces = None;
            skill.excluded_workspaces.clear();
        }
        config
    }

    /// # Errors
    /// Rejects malformed metadata, unsafe paths and content exceeding the fleet limits.
    pub fn validate(&self) -> Result<(), String> {
        if self.agents.len() > 65536 || self.skills.len() > 16 {
            return Err("instructions limit exceeded".into());
        }
        if self.workspace_mcp.len() > 256 {
            return Err("too many MCP workspaces".into());
        }
        for (target, servers) in &self.workspace_mcp {
            if !workspace_target(target) || servers.len() > 16 {
                return Err("invalid MCP workspace".into());
            }
            for (name, server) in servers {
                if !crate::workspace_mcp::name(name) {
                    return Err("invalid or reserved MCP name".into());
                }
                server.validate()?;
            }
        }
        let mut names = std::collections::BTreeSet::new();
        let mut total = self.agents.len();
        if self.workspace_agents.len() > 256 {
            return Err("workspace instructions count limit exceeded".into());
        }
        for (target, text) in &self.workspace_agents {
            if !workspace_target(target) || text.len() > 65536 {
                return Err("invalid workspace instructions".into());
            }
            total += target.len() + text.len();
        }
        for skill in &self.skills {
            if skill.name.len() > 64
                || !relative(&skill.name)
                || skill.name.starts_with('.')
                || !skill
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                || skill.name.contains('/')
                || !names.insert(&skill.name)
                || !pin(&skill.commit)
                || (!skill.subpath.is_empty()
                    && (!relative(&skill.subpath)
                        || skill.subpath.split('/').any(|p| p.starts_with('.'))))
                || skill.workspaces.as_ref().is_some_and(|targets| {
                    targets.len() > 256 || targets.iter().any(|t| !workspace_target(t))
                })
                || skill.excluded_workspaces.len() > 256
                || skill
                    .excluded_workspaces
                    .iter()
                    .any(|t| !workspace_target(t))
                || skill.files.len() > 128
                || !skill
                    .files
                    .get("SKILL.md")
                    .is_some_and(|s| skill_document(s))
            {
                return Err("invalid skill metadata or SKILL.md".into());
            }
            for (path, text) in &skill.files {
                if !relative(path)
                    || path.split('/').any(|p| p == ".git" || p == ".gitmodules")
                    || text.len() > 32768
                    || text.starts_with("version https://git-lfs.github.com/spec/v1")
                {
                    return Err("unsafe skill file".into());
                }
                total += path.len() + text.len();
            }
        }
        if total > 196_608 || serde_json::to_vec(self).map_err(|e| e.to_string())?.len() > 400_000 {
            return Err("fleet content limit exceeded".into());
        }
        Ok(())
    }
    #[must_use]
    pub fn revision(&self) -> String {
        crate::identity::digest_hex(serde_json::json!(self).to_string().as_bytes())
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn windows_instructions_are_distinct_from_same_named_ubuntu_workspace() {
        let node = format!("node-{}", "a".repeat(58));
        let target = windows_target(&node, "win-demo");
        let config = Config {
            workspace_agents: BTreeMap::from([
                (format!("{node}/win-demo"), "Ubuntu".into()),
                (target.clone(), "Windows".into()),
            ]),
            ..Config::default()
        };
        config.validate().unwrap();
        let windows = config.for_workspace(&target);
        assert_eq!(windows.workspace_agents.len(), 1);
        assert_eq!(windows.workspace_agents[&target], "Windows");
    }
    #[test]
    fn mcp_is_scoped_bounded_and_reserved() {
        let mut config = Config::default();
        for target in ["node/demo", "other/demo"] {
            config.workspace_mcp.insert(
                target.into(),
                BTreeMap::from([(
                    "clock".into(),
                    crate::workspace_mcp::Server::Catalog {
                        package: "clock".into(),
                    },
                )]),
            );
        }
        config.validate().unwrap();
        assert_eq!(config.for_workspace("node/demo").workspace_mcp.len(), 1);
        config.workspace_mcp.get_mut("node/demo").unwrap().insert(
            "veg-mcp".into(),
            crate::workspace_mcp::Server::Catalog {
                package: "clock".into(),
            },
        );
        assert!(config.validate().is_err());
    }
    #[test]
    fn workspace_agents_are_optional_bounded_and_private() {
        let mut config: Config =
            serde_json::from_value(serde_json::json!({"agents":"fleet","skills":[]})).unwrap();
        assert!(config.workspace_agents.is_empty());
        assert_eq!(
            config.revision(),
            Config {
                agents: "fleet".into(),
                ..Config::default()
            }
            .revision()
        );
        config
            .workspace_agents
            .insert("node/demo".into(), "workspace".into());
        config
            .workspace_agents
            .insert("other/demo".into(), "private".into());
        config.validate().unwrap();
        let guest = config.for_workspace("node/demo");
        assert_eq!(guest.agents, "fleet");
        assert_eq!(guest.workspace_agents.len(), 1);
        assert_eq!(guest.workspace_agents["node/demo"], "workspace");
        config
            .workspace_agents
            .insert("node/demo".into(), "é".repeat(32769));
        assert!(config.validate().is_err());
        config.workspace_agents.clear();
        assert!(
            config
                .for_workspace("node/demo")
                .workspace_agents
                .is_empty()
        );
        config
            .workspace_agents
            .insert("node/../bad".into(), "bad".into());
        assert!(config.validate().is_err());
    }
    #[test]
    fn targeting_defaults_and_removal_are_exact() {
        let raw = serde_json::json!({"agents":"fleet", "skills":[{"name":"review","repo":"https://github.com/a/b","subpath":"","commit":"a".repeat(40),"enabled":true,"files":{"SKILL.md":"---\nname: review\ndescription: Review\n---\nBody"}}]});
        let mut config: Config = serde_json::from_value(raw).unwrap();
        config.validate().unwrap();
        assert_eq!(config.for_workspace("node/demo").skills.len(), 1);
        config.skills[0].excluded_workspaces = vec!["node/demo".into()];
        assert!(config.for_workspace("node/demo").skills.is_empty());
        assert_eq!(config.for_workspace("other/demo").skills.len(), 1);
        config.skills[0].excluded_workspaces.clear();
        config.skills[0].workspaces = Some(vec!["node/demo".into()]);
        assert!(
            config.for_workspace("node/demo").skills[0]
                .workspaces
                .is_none()
        );
        assert_eq!(config.for_workspace("node/demo").skills.len(), 1);
        assert!(config.for_workspace("other/demo").skills.is_empty());
        assert!(config.for_workspace("node/other").skills.is_empty());
        config.skills[0].workspaces = Some(vec![]);
        assert!(config.for_workspace("node/demo").skills.is_empty());
        config.skills[0].workspaces = Some(vec!["node/../escape".into()]);
        assert!(config.validate().is_err());
    }
    #[test]
    fn rejects_paths_pins_and_invalid_documents() {
        for path in ["../x", "/x", "a/../b", "a//b", "a\\b"] {
            assert!(!relative(path));
        }
        assert!(!pin("main"));
        assert!(pin(&"a".repeat(40)));
        assert!(!skill_document("# Skill"));
        assert!(!skill_document("---\nname: x\n---\ntext"));
        assert!(skill_document(
            "---\nname: x\ndescription: A useful skill\n---\ntext"
        ));
        assert!(
            Config {
                agents: "x".repeat(65537),
                skills: vec![],
                ..Config::default()
            }
            .validate()
            .is_err()
        );
    }
}
