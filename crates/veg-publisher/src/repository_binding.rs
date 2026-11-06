//! Canonical repository binding plans, constructed from fresh host App discovery.
//! A plan is data, never authority. Callers must re-discover before consuming a node passkey.
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    pub id: u64,
    pub installation_id: u64,
    pub name: String,
    pub default_branch: String,
}
impl Repository {
    /// Select by name only. IDs and default branch always come from host discovery.
    pub fn discovered(rows: &Value, name: &str) -> Result<Self, String> {
        let mut found = None;
        for installation in rows.as_array().ok_or("invalid installation inventory")? {
            for repo in installation["repositories"]
                .as_array()
                .ok_or("invalid repository inventory")?
            {
                if repo["name"] != name {
                    continue;
                }
                if found.is_some() {
                    return Err("ambiguous repository inventory".into());
                }
                let id = repo["id"]
                    .as_u64()
                    .filter(|id| *id > 0)
                    .ok_or("missing repository ID")?;
                let installation_id = installation["id"]
                    .as_u64()
                    .filter(|id| *id > 0)
                    .ok_or("missing installation ID")?;
                let branch = repo["default_branch"]
                    .as_str()
                    .ok_or("missing default branch")?;
                let parts: Vec<_> = name.split('/').collect();
                if parts.len() != 2
                    || parts.iter().any(|p| {
                        p.is_empty()
                            || *p == "."
                            || *p == ".."
                            || !p
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                    })
                {
                    return Err("invalid repository name".into());
                }
                if branch.is_empty() || branch.len() > 255 || branch.starts_with('-') {
                    return Err("invalid default branch".into());
                }
                let mut check = crate::command();
                check.args(["check-ref-format", &format!("refs/heads/{branch}")]);
                crate::bounded_git(check, std::time::Duration::from_secs(30))?;
                found = Some(Self {
                    id,
                    installation_id,
                    name: name.into(),
                    default_branch: branch.into(),
                });
            }
        }
        found.ok_or("repository is no longer installed or accessible".into())
    }
}

#[derive(Debug, Clone)]
pub struct Plan {
    node: String,
    workspace: String,
    task: String,
    app_id: u64,
    repository: Repository,
}
impl Plan {
    /// `task` must be resolved from host task state, never inferred from guest metadata.
    pub fn new(
        node: &str,
        workspace: &str,
        task: &str,
        app_id: u64,
        repository: Repository,
    ) -> Result<Self, String> {
        crate::receiver_workspace(workspace)?;
        if !veg_common::validation::valid_team(node)
            || !veg_common::validation::valid_team(task)
            || app_id == 0
        {
            return Err("invalid host binding identity".into());
        }
        Ok(Self {
            node: node.into(),
            workspace: workspace.into(),
            task: task.into(),
            app_id,
            repository,
        })
    }
    /// Exact bytes for separate public receiver and private root publication configs.
    pub fn parameters(&self) -> Result<BTreeMap<String, String>, String> {
        let workspace = &self.workspace;
        let mut receiver = json!({
            "node":self.node, "task":self.task, "workspace":workspace,
            "repo":self.repository.name, "default_branch":self.repository.default_branch,
            "staging":format!("/var/lib/vegetableos-publisher-{workspace}/staging.git"),
            "publish_repo":format!("/var/lib/vegetableos/publisher/{workspace}.git"),
            "receive_hooks":"/usr/libexec/veg-publisher-hooks",
            "ledger":format!("/var/lib/private/vegetableos-publisher-{workspace}/ledger/events.sqlite"),
            "remote":format!("https://github.com/{}.git",self.repository.name),
            "api_base":"https://api.github.com", "app_id":self.app_id,
            "installation_id":self.repository.installation_id,
            "key":"/etc/vegetableos/github/publisher-app.pem"
        });
        let config: crate::Config =
            serde_json::from_value(receiver.clone()).map_err(|_| "invalid receiver config")?;
        crate::production_destination(&config)?;
        let receiver_config = receiver.to_string();
        receiver["ledger"] = json!(veg_common::ledger::DEFAULT_PATH);
        let publication_config = receiver.to_string();
        Ok(BTreeMap::from([
            ("repository".into(), self.repository.name.clone()),
            ("repository_id".into(), self.repository.id.to_string()),
            (
                "installation_id".into(),
                self.repository.installation_id.to_string(),
            ),
            (
                "default_branch".into(),
                self.repository.default_branch.clone(),
            ),
            (
                "receiver_digest".into(),
                veg_common::identity::digest_hex(receiver_config.as_bytes()),
            ),
            (
                "publication_digest".into(),
                veg_common::identity::digest_hex(publication_config.as_bytes()),
            ),
            ("receiver_config".into(), receiver_config),
            ("publication_config".into(), publication_config),
        ]))
    }
    /// Rebuild `fresh` using the App immediately before approval consumption.
    pub fn require_fresh(&self, fresh: &Self) -> Result<(), String> {
        if self.workspace != fresh.workspace || self.parameters()? != fresh.parameters()? {
            return Err("GitHub repository binding drift; prepare approval again".into());
        }
        Ok(())
    }
}
