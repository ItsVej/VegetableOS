//! Host-only model gateway. Authentication and deterministic isolation, never model authority.
#![allow(clippy::missing_errors_doc, clippy::too_many_lines)]
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use veg_common::ledger::{DecisionOutcome, Ledger, Payload, ReservationRoute, RuleCode, Trust};
pub mod egress;
pub mod frontend;
mod gemini;
pub mod proxy;
pub mod route;
pub mod tenant;
mod transport;

pub type Result<T> = std::result::Result<T, String>;
pub const TASK_TTL: u64 = 24 * 3600;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Usage {
    pub dollars_micros: u64,
    pub tokens: u64,
    pub requests: u64,
}
impl Usage {
    fn plus(self, other: Self) -> Self {
        Self {
            dollars_micros: self.dollars_micros.saturating_add(other.dollars_micros),
            tokens: self.tokens.saturating_add(other.tokens),
            requests: self.requests.saturating_add(other.requests),
        }
    }
}
const ZERO: Usage = Usage {
    dollars_micros: 0,
    tokens: 0,
    requests: 0,
};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub state_dir: PathBuf,
    pub workspace_dir: PathBuf,
    /// Legacy configuration field; no longer used for spending admission.
    pub epoch_day: u64,
    pub listen: std::net::SocketAddr,
    #[serde(default = "default_bridge")]
    pub guest_bridge_address: std::net::IpAddr,
    #[serde(default = "default_peers")]
    pub header_readers_per_peer: usize,
    #[serde(default = "default_workspaces")]
    pub max_workspaces: usize,
    pub upstream: Option<String>,
    pub credential_file: Option<PathBuf>,
    pub route: ReservationRoute,
    /// Ignored legacy model policy (decision 73).
    #[serde(default)]
    pub models: Vec<String>,
    /// Ignored legacy catalog policy.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub catalog_providers: Vec<String>,
    /// Legacy price field; subscription usage has no metered price.
    pub price_micros: u64,
    /// Ignored legacy request limits.
    #[serde(default)]
    pub max_output_tokens: u64,
    #[serde(default)]
    pub max_input_tokens: u64,
    #[serde(default = "default_output")]
    pub default_output_tokens: u64,
    #[serde(default = "default_concurrency")]
    pub workspace_concurrency: usize,
    #[serde(default = "default_total")]
    pub upstream_total_seconds: u64,
}
fn default_bridge() -> std::net::IpAddr {
    std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 231, 0, 1))
}
fn default_peers() -> usize {
    4
}
fn default_workspaces() -> usize {
    16
}
fn default_output() -> u64 {
    1024
}
fn default_concurrency() -> usize {
    4
}
fn default_total() -> u64 {
    1800
}
impl Config {
    #[must_use]
    pub fn valid_listen(&self) -> bool {
        self.listen.ip().to_canonical().is_loopback()
            || self.listen.ip().to_canonical() == self.guest_bridge_address.to_canonical()
    }
}
impl Config {
    #[must_use]
    pub fn header_capacity(&self) -> usize {
        self.max_workspaces * self.header_readers_per_peer
    }
    #[must_use]
    pub fn test(dir: &Path) -> Self {
        Self {
            state_dir: dir.join("broker"),
            workspace_dir: dir.to_path_buf(),
            epoch_day: now() / 86400,
            listen: "127.0.0.1:0".parse().unwrap_or_else(|_| unreachable!()),
            guest_bridge_address: default_bridge(),
            header_readers_per_peer: 4,
            max_workspaces: 16,
            upstream: None,
            credential_file: None,
            route: ReservationRoute::Subscription,
            models: vec!["gpt-test".into()],
            catalog_providers: Vec::new(),
            price_micros: 1,
            max_output_tokens: 1024,
            max_input_tokens: 4096,
            default_output_tokens: 1024,
            workspace_concurrency: 4,
            upstream_total_seconds: 1800,
        }
    }
    fn normalize_addresses(&mut self) {
        self.guest_bridge_address = self.guest_bridge_address.to_canonical();
        self.listen.set_ip(self.listen.ip().to_canonical());
    }
    /// Validate host policy without opening credentials or mutating accounting state.
    pub fn validate_policy(&self) -> Result<()> {
        let mut normalized = self.clone();
        normalized.normalize_addresses();
        normalized.validate_normalized_policy()
    }
    fn validate_normalized_policy(&self) -> Result<()> {
        if !self.valid_listen()
            || self.guest_bridge_address.is_unspecified()
            || self.guest_bridge_address.is_multicast()
            || self.guest_bridge_address.is_loopback()
            || matches!(self.guest_bridge_address, std::net::IpAddr::V4(ip) if ip.is_broadcast())
            || self
                .max_workspaces
                .checked_mul(self.header_readers_per_peer)
                .is_none_or(|n| n > 256)
            || self.header_readers_per_peer == 0
            || self.max_workspaces == 0
        {
            return Err("invalid host policy".into());
        }
        Ok(())
    }
    pub fn load(path: &Path) -> Result<Self> {
        Self::load_owned(path, (0, 0))
    }
    /// Explicit file owner for unprivileged local integration tests.
    pub fn load_owned(path: &Path, owner: (u32, u32)) -> Result<Self> {
        private_file(path, owner)?;
        Self::decode(&fs::read(path).map_err(|_| "config read failed")?)
    }
    /// Read old host configs without reviving removed spending policy.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|_| "invalid broker config")?;
        if let Some(object) = value.as_object_mut() {
            object.remove("task_limit");
            object.remove("day_limit");
        }
        serde_json::from_value(value).map_err(|_| "invalid broker config".into())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Binding {
    workspace: String,
    task: String,
    expires: u64,
    #[serde(default)]
    first_party: bool,
}
#[derive(Debug)]
struct Denials {
    start: std::time::Instant,
    records: u64,
    suppressed: Vec<(RuleCode, u64)>,
}
// close alone leaves the lock held while a concurrent fork retains the file.
#[derive(Debug)]
struct LockGuard(File);
impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}
#[derive(Debug)]
pub struct Broker {
    pub config: Config,
    ledger: Ledger,
    tokens: BTreeMap<String, Binding>,
    requests: BTreeMap<String, String>,
    workspace_usage: BTreeMap<String, Usage>,
    paused: std::collections::BTreeSet<String>,
    denials: BTreeMap<String, Denials>,
    tenant_rates: BTreeMap<String, (u64, u64)>,
    tenant_node: Option<String>,
    #[cfg(test)]
    fail_decision: bool,
    _lock: LockGuard,
    owner: (u32, u32),
}

#[must_use]
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
fn id(s: &str) -> bool {
    s.bytes().any(|b| b != b'.')
        && !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
fn random() -> Result<String> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "random failed")?;
    Ok(hex(&bytes))
}
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|b| {
            [
                char::from(DIGITS[usize::from(b >> 4)]),
                char::from(DIGITS[usize::from(b & 15)]),
            ]
        })
        .collect()
}
fn hash(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}
pub fn private_file(path: &Path, owner: (u32, u32)) -> Result<()> {
    let m = fs::symlink_metadata(path).map_err(|_| "private file unavailable")?;
    if !m.is_file()
        || m.uid() != owner.0
        || m.gid() != owner.1
        || m.mode() & 0o777 != 0o600
        || m.nlink() != 1
    {
        return Err("unsafe private file".into());
    }
    for p in path.ancestors().skip(1) {
        let m = fs::symlink_metadata(p).map_err(|_| "unsafe ancestor")?;
        if !m.is_dir() || (m.uid() != 0 && m.uid() != owner.0) || m.mode() & 0o022 != 0 {
            return Err("unsafe private ancestor".into());
        }
    }
    Ok(())
}
// The rename commits the visible state. The caller must sync the returned
// directory before acknowledging it, even when only the expiry changed.
fn replace_file(path: &Path, bytes: &[u8]) -> Result<File> {
    let parent = File::open(path.parent().ok_or("parent")?).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("new");
    match fs::remove_file(&tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    f.write_all(bytes)
        .and_then(|()| f.sync_all())
        .map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(parent)
}
impl Broker {
    pub fn open(config: Config) -> Result<Self> {
        if config.workspace_dir != Path::new("/var/lib/vegetableos/snapshots") {
            return Err("workspace directory must match snapshots bind".into());
        }
        Self::open_owned(config, (0, 0))
    }
    /// Explicit host owner for unprivileged local integration tests.
    pub fn open_owned(mut config: Config, owner: (u32, u32)) -> Result<Self> {
        config.normalize_addresses();
        config.validate_policy()?;
        for path in config.workspace_dir.ancestors() {
            let m = fs::symlink_metadata(path).map_err(|_| "workspace directory unavailable")?;
            if !m.is_dir() || (m.uid() != 0 && m.uid() != owner.0) || m.mode() & 0o022 != 0 {
                return Err("unsafe workspace directory".into());
            }
        }
        proxy::validate_upstream(&config, owner)?;
        let mut ledger = Ledger::open_owned(&config.state_dir.join("ledger.sqlite"), owner)?;
        let lockpath = config.state_dir.join("broker.lock");
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&lockpath)
            .map_err(|e| e.to_string())?;
        private_file(&lockpath, owner)?;
        lock.try_lock().map_err(|_| "broker already running")?;
        let lock = LockGuard(lock);
        let mut paused = std::collections::BTreeSet::new();
        let mut workspace_usage = BTreeMap::new();
        for record in ledger.records_for_actor("broker")? {
            match record.data {
                Payload::Decision {
                    task,
                    detail: Some(detail),
                    ..
                } => match detail.as_str() {
                    "update_pause_set" => {
                        paused.insert(task);
                    }
                    "overrun_pause_cleared" | "overrun_pause_cleared_node_relay" => {
                        paused.remove(&task);
                    }
                    _ => {}
                },
                Payload::Usage {
                    workspace, tokens, ..
                } => {
                    let total = workspace_usage.entry(workspace).or_insert(ZERO);
                    *total = total.plus(Usage {
                        dollars_micros: 0,
                        tokens: tokens.unwrap_or(0),
                        requests: 1,
                    });
                }
                _ => {}
            }
        }
        let tokenpath = config.state_dir.join("tokens.json");
        let mut tokens: BTreeMap<String, Binding> = if tokenpath.exists() {
            private_file(&tokenpath, owner)?;
            serde_json::from_slice(&fs::read(tokenpath).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?
        } else {
            BTreeMap::new()
        };
        tokens.retain(|_, b| b.expires > now());
        let enabled = route::subscription_origin(&config)?.is_some();
        ledger.append(
            "local",
            "broker",
            Trust::Trusted,
            Payload::Decision {
                task: "host".into(),
                outcome: if enabled {
                    DecisionOutcome::Allow
                } else {
                    DecisionOutcome::Deny
                },
                rule: if enabled {
                    RuleCode::WithinPolicy
                } else {
                    RuleCode::PolicyDenied
                },
                detail: Some(
                    if enabled {
                        "route_subscription"
                    } else {
                        "paused"
                    }
                    .into(),
                ),
                reservation: None,
                request: random()?,
                operation_digest: None,
            },
            None,
        )?;
        Ok(Self {
            paused,
            denials: BTreeMap::new(),
            tenant_rates: BTreeMap::new(),
            tenant_node: None,
            #[cfg(test)]
            fail_decision: false,
            workspace_usage,
            config,
            ledger,
            tokens,
            requests: BTreeMap::new(),
            _lock: lock,
            owner,
        })
    }
    pub fn paused_tasks(&self) -> Vec<String> {
        self.paused.iter().cloned().collect()
    }
    /// The reservation ID identifies this exact durable pause across restarts.
    pub fn pause_epoch(&self, task: &str) -> Result<String> {
        if !id(task) || !self.paused.contains(task) {
            return Err("task is not paused".into());
        }
        self.ledger
            .records_for_actor("broker")?
            .into_iter()
            .rev()
            .find_map(|r| match r.data {
                Payload::Decision {
                    task: t,
                    detail: Some(d),
                    request,
                    ..
                } if t == task
                    && matches!(d.as_str(), "overrun_pause_set" | "update_pause_set") =>
                {
                    Some(request)
                }
                _ => None,
            })
            .ok_or("pause record unavailable".into())
    }
    /// Root-only control command. Relay provenance is asserted by the trusted host.
    pub fn clear_pause(
        &mut self,
        operation: &veg_common::authz::Operation,
        node_relayed: bool,
    ) -> Result<()> {
        let task = &operation.target;
        if operation.kind != "clear-pause"
            || operation.parameters.len() != 1
            || operation.parameters.get("pause") != Some(&self.pause_epoch(task)?)
        {
            return Err("unpause operation mismatch".into());
        }
        let digest = veg_common::identity::hex(&operation.digest());
        self.ledger.append(
            "local",
            "broker",
            Trust::Trusted,
            Payload::Decision {
                task: task.into(),
                outcome: DecisionOutcome::Allow,
                rule: RuleCode::WithinPolicy,
                detail: Some(
                    if node_relayed {
                        "overrun_pause_cleared_node_relay"
                    } else {
                        "overrun_pause_cleared"
                    }
                    .into(),
                ),
                reservation: None,
                request: random()?,
                operation_digest: Some(digest),
            },
            None,
        )?;
        self.paused.remove(task);
        Ok(())
    }
    pub fn credential(&self) -> Result<String> {
        if let Some(path) = &self.config.credential_file {
            private_file(path, self.owner)?;
            Ok(fs::read_to_string(path)
                .map_err(|_| "credential unavailable")?
                .trim()
                .to_owned())
        } else {
            Ok(String::new())
        }
    }
    fn save_tokens(&mut self) -> Result<()> {
        self.replace_tokens()?.sync_all().map_err(|e| e.to_string())
    }
    fn replace_tokens(&mut self) -> Result<File> {
        self.tokens.retain(|_, b| b.expires > now());
        replace_file(
            &self.config.state_dir.join("tokens.json"),
            &serde_json::to_vec(&self.tokens).map_err(|e| e.to_string())?,
        )
    }
    /// Independent durable panic revocation state, queried by the node when its
    /// own barrier files are unavailable. Only the root-local control socket clears it.
    pub fn panic_status(&self) -> Result<bool> {
        self.config
            .state_dir
            .join("panic-revoked")
            .try_exists()
            .map_err(|e| e.to_string())
    }
    pub fn set_panic(&mut self, active: bool) -> Result<()> {
        let path = self.config.state_dir.join("panic-revoked");
        if active {
            replace_file(&path, b"panic")?
                .sync_all()
                .map_err(|e| e.to_string())?;
            self.tokens.clear();
            self.save_tokens()
        } else {
            if path.try_exists().map_err(|e| e.to_string())? {
                fs::remove_file(path).map_err(|e| e.to_string())?;
                File::open(&self.config.state_dir)
                    .and_then(|f| f.sync_all())
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        }
    }
    pub fn issue(&mut self, workspace: &str, task: &str, ttl: u64) -> Result<String> {
        if self.paused.contains(task) {
            return Err("paused".into());
        }
        if ttl == 0 || ttl > TASK_TTL {
            return Err("invalid binding".into());
        }
        self.issue_replacement(workspace, task, now() + ttl)
    }
    fn issue_replacement(&mut self, workspace: &str, task: &str, expires: u64) -> Result<String> {
        if self.panic_status()? {
            return Err("node panic active".into());
        }
        if !id(workspace) || !id(task) || expires <= now() || expires > now() + TASK_TTL {
            return Err("invalid binding".into());
        }
        self.tokens.retain(|_, b| b.expires > now());
        let workspaces: std::collections::BTreeSet<_> =
            self.tokens.values().map(|b| b.workspace.as_str()).collect();
        if !workspaces.contains(workspace) && workspaces.len() >= self.config.max_workspaces {
            return Err("workspace capacity reached".into());
        }
        let token = random()?;
        self.tokens.insert(
            hash(&token),
            Binding {
                workspace: workspace.into(),
                task: task.into(),
                expires,
                first_party: false,
            },
        );
        self.save_tokens()?;
        Ok(token)
    }
    pub fn model_allowed(&self, token: &str, model: &str) -> bool {
        let _ = model; // Legacy API: the adapter owns model availability.
        self.authenticate(token).is_ok()
    }

    pub fn revoke(&mut self, token: &str) -> Result<()> {
        self.revoke_hash(&hash(token))
    }
    pub fn revoke_hash(&mut self, digest: &str) -> Result<()> {
        self.tokens.remove(digest);
        self.save_tokens()
    }
    pub fn revoke_task(&mut self, workspace: &str, task: &str) -> Result<()> {
        self.tokens
            .retain(|_, b| b.workspace != workspace || b.task != task);
        self.save_tokens()
    }
    pub fn authenticate(&self, token: &str) -> Result<(String, String)> {
        let b = self.tokens.get(&hash(token)).ok_or("unauthorized")?;
        self.binding(token, &b.workspace, &b.task)?;
        Ok((b.workspace.clone(), b.task.clone()))
    }
    /// Root update control: durably pause bound tasks before clean VM shutdown.
    pub fn pause_workspace(&mut self, workspace: &str) -> Result<()> {
        if !id(workspace) {
            return Err("invalid workspace".into());
        }
        let tasks: std::collections::BTreeSet<_> = self
            .tokens
            .values()
            .filter(|b| b.workspace == workspace)
            .map(|b| b.task.clone())
            .collect();
        for task in tasks {
            self.ledger.append(
                "local",
                "broker",
                Trust::Trusted,
                Payload::Decision {
                    task: task.clone(),
                    outcome: DecisionOutcome::Deny,
                    rule: RuleCode::PolicyDenied,
                    detail: Some("update_pause_set".into()),
                    reservation: None,
                    request: random()?,
                    operation_digest: None,
                },
                None,
            )?;
            self.paused.insert(task.clone());
            self.tokens.retain(|_, b| b.task != task);
        }
        self.save_tokens()
    }
    /// Node calls this behind the restore barrier; old tokens are durably revoked.
    pub fn invalidate_workspace(&mut self, workspace: &str) -> Result<()> {
        self.tokens.retain(|_, b| b.workspace != workspace);
        self.save_tokens()
    }
    /// Called only behind the host restore barrier. Preserve scopes and remaining TTL;
    /// revoke durably before attempting issuance, including when a task is paused.
    pub fn reissue_workspace(&mut self, workspace: &str) -> Result<BTreeMap<String, String>> {
        if !id(workspace) {
            return Err("invalid workspace".into());
        }
        if !self
            .config
            .workspace_dir
            .join(workspace)
            .join("broker-refresh-required")
            .try_exists()
            .map_err(|e| e.to_string())?
        {
            return Err("restore barrier required".into());
        }
        let mut bindings = BTreeMap::<String, (u64, bool)>::new();
        for binding in self
            .tokens
            .values()
            .filter(|b| b.workspace == workspace && b.expires > now())
        {
            let value = bindings.entry(binding.task.clone()).or_default();
            value.0 = value.0.max(binding.expires);
            value.1 |= binding.first_party;
        }
        self.invalidate_workspace(workspace)?;
        let mut replacements = BTreeMap::new();
        for (task, (expires, first_party)) in bindings {
            let ttl = expires.saturating_sub(now());
            if ttl > 0 {
                let token = self.issue_replacement(workspace, &task, expires)?;
                self.tokens
                    .get_mut(&hash(&token))
                    .ok_or("binding missing")?
                    .first_party = first_party;
                self.save_tokens()?;
                self.ledger.append(
                    "local",
                    "broker",
                    Trust::Trusted,
                    Payload::Decision {
                        task: task.clone(),
                        outcome: DecisionOutcome::Allow,
                        rule: RuleCode::WithinPolicy,
                        detail: Some("workspace_token_rotated".into()),
                        reservation: None,
                        request: random()?,
                        operation_digest: None,
                    },
                    None,
                )?;
                replacements.insert(task, token);
            }
        }
        Ok(replacements)
    }
    fn binding(&self, token: &str, workspace: &str, task: &str) -> Result<()> {
        self.binding_hash(&hash(token), workspace, task)
    }
    /// Read-only host control check; a hash never authenticates a guest request.
    pub fn binding_hash(&self, digest: &str, workspace: &str, task: &str) -> Result<()> {
        self.binding_hash_at(digest, workspace, task, now())
    }
    fn binding_hash_at(&self, digest: &str, workspace: &str, task: &str, at: u64) -> Result<()> {
        if self.panic_status()? {
            return Err("node panic active".into());
        }
        if self.paused.contains(task) {
            return Err("paused".into());
        }
        if !id(workspace) || !id(task) {
            return Err("invalid scope".into());
        }
        let b = self.tokens.get(digest).ok_or("revoked")?;
        if b.workspace != workspace || b.task != task || b.expires <= at {
            return Err("revoked".into());
        }
        // Restore marker is a fail-closed barrier even before node invokes API.
        let marker = self
            .config
            .workspace_dir
            .join(workspace)
            .join("broker-refresh-required");
        match fs::symlink_metadata(marker) {
            Ok(_) => Err("restore pending".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err("restore barrier unavailable".into()),
        }
    }
    /// Only the root control socket may renew a delivered workspace binding.
    /// Ordinary guest traffic never extends a lease or creates a replacement.
    pub fn renew_binding(&mut self, digest: &str, workspace: &str, task: &str) -> Result<bool> {
        self.renew_at(digest, workspace, task, now())
    }
    fn renew_at(&mut self, digest: &str, workspace: &str, task: &str, at: u64) -> Result<bool> {
        self.binding_hash_at(digest, workspace, task, at)?;
        let binding = self.tokens.get_mut(digest).ok_or("revoked")?;
        let previous = binding.expires;
        // Write at most hourly. Leave almost a day for retries after a busy tick.
        if previous > at + TASK_TTL - 3600 {
            return Ok(false);
        }
        binding.expires = at + TASK_TTL;
        match self.replace_tokens() {
            Ok(parent) => parent.sync_all().map_err(|e| e.to_string())?,
            Err(error) => {
                if let Some(binding) = self.tokens.get_mut(digest) {
                    binding.expires = previous;
                }
                return Err(error);
            }
        }
        Ok(true)
    }
    fn decision(
        &mut self,
        task: &str,
        request: &str,
        reservation: Option<String>,
        rule: RuleCode,
        outcome: DecisionOutcome,
        trust: Trust,
    ) -> Result<()> {
        #[cfg(test)]
        if std::mem::take(&mut self.fail_decision) {
            return Err("injected decision failure".into());
        }
        self.ledger.append(
            "local",
            "broker",
            trust,
            Payload::Decision {
                task: if id(task) {
                    task.into()
                } else {
                    "unknown".into()
                },
                outcome,
                rule,
                detail: (rule == RuleCode::UsageOverrun).then(|| "overrun_pause_set".into()),
                reservation,
                request: request.into(),
                operation_digest: None,
            },
            None,
        )?;
        Ok(())
    }
    /// Recheck the binding immediately before dispatch. No spend is reserved.
    pub fn begin_request(&mut self, token: &str, workspace: &str, task: &str) -> Result<String> {
        self.binding(token, workspace, task)?;
        let request = random()?;
        self.decision(
            task,
            &request,
            None,
            RuleCode::WithinPolicy,
            DecisionOutcome::Allow,
            Trust::Trusted,
        )?;
        self.requests.insert(request.clone(), workspace.into());
        Ok(request)
    }
    /// Usage is an observation; missing usage stays unknown and never blocks later requests.
    pub fn finish_request(&mut self, key: &str, usage: Option<u64>, rejected: bool) -> Result<()> {
        let workspace = self.requests.get(key).ok_or("unknown request")?.clone();
        let tokens = if rejected { Some(0) } else { usage };
        self.ledger.append(
            "local",
            "broker",
            Trust::Untrusted,
            Payload::Usage {
                workspace: workspace.clone(),
                request: key.into(),
                tokens,
            },
            None,
        )?;
        self.requests.remove(key);
        let total = self.workspace_usage.entry(workspace).or_insert(ZERO);
        *total = total.plus(Usage {
            dollars_micros: 0,
            tokens: tokens.unwrap_or(0),
            requests: 1,
        });
        Ok(())
    }
    pub fn deny(&mut self, task: &str, rule: RuleCode) -> Result<()> {
        // At most four fsynced records per task/window, including per-rule
        // summaries. Excess summaries carry forward to the following window.
        let counter = self.denials.entry(task.into()).or_insert_with(|| Denials {
            start: std::time::Instant::now(),
            records: 0,
            suppressed: Vec::new(),
        });
        if counter.start.elapsed() >= std::time::Duration::from_secs(60) {
            counter.start = std::time::Instant::now();
            counter.records = 0;
            while !counter.suppressed.is_empty() && counter.records < 4 {
                let (suppressed_rule, suppressed) = counter.suppressed[0];
                self.ledger.append(
                    "local",
                    "broker",
                    Trust::Trusted,
                    Payload::Decision {
                        task: task.into(),
                        outcome: DecisionOutcome::Deny,
                        rule: suppressed_rule,
                        detail: Some(format!("suppressed_denials_{suppressed}")),
                        reservation: None,
                        request: random()?,
                        operation_digest: None,
                    },
                    None,
                )?;
                counter.suppressed.remove(0);
                counter.records += 1;
            }
        }
        if counter.records >= 4 {
            if let Some((_, n)) = counter.suppressed.iter_mut().find(|(r, _)| *r == rule) {
                *n = n.saturating_add(1);
            } else {
                counter.suppressed.push((rule, 1));
            }
            return Ok(());
        }
        counter.records += 1;
        let request = random()?;
        self.decision(
            task,
            &request,
            None,
            rule,
            DecisionOutcome::Deny,
            Trust::Trusted,
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod review_tests {
    use super::*;
    #[test]
    fn renewal_keeps_the_same_handle_across_days_and_broker_restart() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let owner = (m.uid(), m.gid());
        let config = Config::test(dir.path());
        let mut b = Broker::open_owned(config.clone(), owner).unwrap();
        let token = b.issue("ws", "original", TASK_TTL).unwrap();
        let other = b.issue("ws", "original", TASK_TTL).unwrap();
        let digest = hash(&token);
        let start = b.tokens[&digest].expires - TASK_TTL;
        for hour in 1..=72 {
            let at = start + 3600 * hour;
            assert!(b.renew_at(&digest, "ws", "original", at).unwrap());
            assert!(!b.renew_at(&digest, "ws", "original", at + 900).unwrap());
            assert_eq!(b.tokens[&digest].expires, at + TASK_TTL);
        }
        drop(b);
        let b = Broker::open_owned(config, owner).unwrap();
        let later = start + 73 * 3600;
        b.binding_hash_at(&digest, "ws", "original", later).unwrap();
        assert!(
            b.binding_hash_at(&hash(&other), "ws", "original", later)
                .is_err()
        );
        assert_eq!(b.tokens.len(), 2);
    }

    #[test]
    fn renewal_refuses_dead_or_blocked_bindings_and_rolls_back_write_failure() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let mut b = Broker::open_owned(Config::test(dir.path()), (m.uid(), m.gid())).unwrap();
        let token = b.issue("ws", "task", 600).unwrap();
        let digest = hash(&token);
        let expiry = b.tokens[&digest].expires;
        assert!(b.renew_at(&digest, "ws", "task", expiry).is_err());
        assert!(b.renew_binding(&digest, "other", "task").is_err());
        assert!(b.renew_binding(&digest, "ws", "other").is_err());
        let marker = dir.path().join("ws/broker-refresh-required");
        fs::create_dir(dir.path().join("ws")).unwrap();
        fs::write(&marker, []).unwrap();
        assert!(b.renew_binding(&digest, "ws", "task").is_err());
        fs::remove_file(marker).unwrap();
        b.paused.insert("task".into());
        assert!(b.renew_binding(&digest, "ws", "task").is_err());
        b.paused.clear();
        let blocked = b.config.state_dir.join("tokens.new");
        fs::create_dir(&blocked).unwrap();
        assert!(b.renew_binding(&digest, "ws", "task").is_err());
        assert_eq!(b.tokens[&digest].expires, expiry);
        fs::remove_dir(blocked).unwrap();
        b.revoke(&token).unwrap();
        assert!(b.renew_binding(&digest, "ws", "task").is_err());
        assert!(b.tokens.is_empty());
        let live = b.issue("ws", "task", 600).unwrap();
        b.set_panic(true).unwrap();
        assert!(b.renew_binding(&hash(&live), "ws", "task").is_err());
        assert!(b.tokens.is_empty());
    }

    #[test]
    #[allow(clippy::used_underscore_binding)] // Inspect the lifetime-only process lock.
    fn broker_reopens_while_inherited_lock_description_remains_open() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let owner = (m.uid(), m.gid());
        let config = Config::test(dir.path());
        let broker = Broker::open_owned(config.clone(), owner).unwrap();
        let inherited = broker._lock.0.try_clone().unwrap();
        assert!(
            matches!(Broker::open_owned(config.clone(), owner), Err(e) if e == "broker already running")
        );
        drop(broker);
        let reopened = Broker::open_owned(config, owner).unwrap();
        drop(inherited);
        drop(reopened);
    }
    #[test]
    fn panic_revocation_survives_restart_and_thaw_does_not_restore_tokens() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let c = Config::test(dir.path());
        let mut b = Broker::open_owned(c.clone(), (m.uid(), m.gid())).unwrap();
        let token = b.issue("ws", "task", 60).unwrap();
        let digest = hash(&token);
        assert!(b.binding_hash(&digest, "ws", "task").is_ok());
        assert!(b.binding_hash(&digest, "other", "task").is_err());
        b.set_panic(true).unwrap();
        assert!(b.binding_hash(&digest, "ws", "task").is_err());
        assert!(b.authenticate(&token).is_err());
        assert!(b.issue("ws", "task", 60).is_err());
        drop(b);
        let mut b = Broker::open_owned(c, (m.uid(), m.gid())).unwrap();
        assert!(b.panic_status().unwrap());
        assert!(b.issue("ws", "task", 60).is_err());
        b.set_panic(false).unwrap();
        assert!(!b.panic_status().unwrap());
        assert!(b.authenticate(&token).is_err());
        assert!(b.binding_hash(&digest, "ws", "task").is_err());
        let fresh = b.issue("ws", "task", 60).unwrap();
        assert!(b.binding_hash(&hash(&fresh), "ws", "task").is_ok());
    }
    #[test]
    fn workspace_capacity_counts_distinct_live_bindings() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let mut c = Config::test(dir.path());
        c.max_workspaces = 1;
        let mut b = Broker::open_owned(c.clone(), (m.uid(), m.gid())).unwrap();
        b.issue("ws", "one", 60).unwrap();
        let t = b.issue("ws", "two", 60).unwrap();
        assert!(b.issue("other", "three", 60).is_err());
        drop(b);
        let mut b = Broker::open_owned(c, (m.uid(), m.gid())).unwrap();
        assert!(b.issue("other", "three", 60).is_err());
        b.revoke(&t).unwrap();
        assert!(b.issue("other", "three", 60).is_err());
        for binding in b.tokens.values_mut() {
            binding.expires = now();
        }
        let t = b.issue("other", "three", 60).unwrap();
        b.revoke(&t).unwrap();
        assert!(b.issue("third", "four", 60).is_ok());
    }
    #[test]
    fn denial_summaries_keep_each_suppressed_rule() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let mut b = Broker::open_owned(Config::test(dir.path()), (m.uid(), m.gid())).unwrap();
        let base = b.ledger.records_for_actor("broker").unwrap().len();
        for _ in 0..7 {
            b.deny("task", RuleCode::TaskRevoked).unwrap();
        }
        for _ in 0..2 {
            b.deny("task", RuleCode::PolicyDenied).unwrap();
        }
        b.denials.get_mut("task").unwrap().start -= std::time::Duration::from_secs(61);
        b.deny("task", RuleCode::InvalidRequest).unwrap();
        let rows = b.ledger.records_for_actor("broker").unwrap();
        assert_eq!(rows.len(), base + 7);
        for (index, expected_rule, count) in [
            (4, RuleCode::TaskRevoked, 3),
            (5, RuleCode::PolicyDenied, 2),
        ] {
            assert!(matches!(&rows[base + index].data,
                Payload::Decision { rule, detail: Some(d), .. }
                if *rule == expected_rule && *d == format!("suppressed_denials_{count}")
            ));
        }
        assert!(matches!(
            rows[base + 6].data,
            Payload::Decision {
                rule: RuleCode::InvalidRequest,
                ..
            }
        ));
    }
}

#[test]
fn usage_is_read_only_and_never_admits_or_pauses_requests() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let m = dir.path().metadata().unwrap();
    let config = Config::test(dir.path());
    let mut broker = Broker::open_owned(config.clone(), (m.uid(), m.gid())).unwrap();
    let token = broker.issue("ws", "task", 60).unwrap();
    for tokens in [Some(1_000_001), None, Some(1_000_001)] {
        let request = broker.begin_request(&token, "ws", "task").unwrap();
        broker.finish_request(&request, tokens, false).unwrap();
        assert!(broker.finish_request(&request, Some(0), false).is_err());
    }
    assert!(broker.paused_tasks().is_empty());
    assert_eq!(broker.workspace_usage["ws"].tokens, 2_000_002);
    drop(broker);
    let mut broker = Broker::open_owned(config, (m.uid(), m.gid())).unwrap();
    assert_eq!(broker.workspace_usage["ws"].tokens, 2_000_002);
    assert!(broker.begin_request(&token, "ws", "task").is_ok());
    assert!(
        broker
            .ledger
            .records_for_actor("broker")
            .unwrap()
            .iter()
            .any(
                |row| matches!(row.data, Payload::Usage { tokens: None, .. })
                    && row.trust == Trust::Untrusted
            )
    );
}

#[test]
fn policy_normalizes_mapped_listen_and_bridge_addresses() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::test(dir.path());
    config.listen = "[::ffff:127.0.0.1]:8444".parse().unwrap();
    config.validate_policy().unwrap();
    config.guest_bridge_address = "::ffff:127.0.0.1".parse().unwrap();
    assert_eq!(config.validate_policy(), Err("invalid host policy".into()));
    config.guest_bridge_address = "::ffff:10.231.0.1".parse().unwrap();
    config.listen = "[::ffff:10.231.0.1]:8444".parse().unwrap();
    config.validate_policy().unwrap();
    config.normalize_addresses();
    assert_eq!(
        config.listen.ip(),
        "10.231.0.1".parse::<std::net::IpAddr>().unwrap()
    );
    assert_eq!(config.guest_bridge_address, config.listen.ip());
}

#[test]
fn legacy_ceiling_fields_are_ignored_by_every_config_reader() {
    let mut config = serde_json::to_value(Config::test(Path::new("/unused"))).unwrap();
    config["task_limit"] = serde_json::json!({"tokens":0,"requests":0});
    config["day_limit"] = serde_json::json!({"tokens":0,"requests":0});
    let decoded = Config::decode(config.to_string().as_bytes()).unwrap();
    let value = serde_json::to_value(decoded).unwrap();
    assert!(value.get("task_limit").is_none() && value.get("day_limit").is_none());
}

#[test]
fn extreme_usage_saturates_and_restart_still_works() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let m = dir.path().metadata().unwrap();
    let config = Config::test(dir.path());
    let mut broker = Broker::open_owned(config.clone(), (m.uid(), m.gid())).unwrap();
    let token = broker.issue("ws", "task", 60).unwrap();
    for _ in 0..3 {
        let request = broker.begin_request(&token, "ws", "task").unwrap();
        broker
            .finish_request(&request, Some(i64::MAX.cast_unsigned()), false)
            .unwrap();
    }
    assert_eq!(broker.workspace_usage["ws"].tokens, u64::MAX);
    drop(broker);
    let mut broker = Broker::open_owned(config, (m.uid(), m.gid())).unwrap();
    assert_eq!(broker.workspace_usage["ws"].tokens, u64::MAX);
    assert!(broker.begin_request(&token, "ws", "task").is_ok());
}
