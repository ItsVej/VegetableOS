//! Bounded credential-free fleet instructions, shared by owner and node transports.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub agents: String,
    pub skills: Vec<Skill>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skill {
    pub name: String,
    pub repo: String,
    pub subpath: String,
    pub commit: String,
    pub enabled: bool,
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
impl Config {
    /// # Errors
    /// Rejects malformed metadata, unsafe paths and content exceeding the fleet limits.
    pub fn validate(&self) -> Result<(), String> {
        if self.agents.len() > 65536 || self.skills.len() > 16 {
            return Err("instructions limit exceeded".into());
        }
        let mut names = std::collections::BTreeSet::new();
        let mut total = self.agents.len();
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
                skills: vec![]
            }
            .validate()
            .is_err()
        );
    }
}
