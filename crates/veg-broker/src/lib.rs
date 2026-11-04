//! Host-only model gateway. Policy uses integer quotas, never model authority.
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
use veg_common::ledger::{
    DecisionOutcome, Ledger, Payload, ReservationRoute, ReservationState, RuleCode, Trust,
};
pub mod egress;
pub mod frontend;
pub mod proxy;
pub mod route;
pub mod tenant;
mod transport;

pub type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub dollars_micros: u64,
    pub tokens: u64,
    pub requests: u64,
}
impl Limits {
    fn plus(self, other: Self) -> Result<Self> {
        Ok(Self {
            dollars_micros: self
                .dollars_micros
                .checked_add(other.dollars_micros)
                .ok_or("overflow")?,
            tokens: self.tokens.checked_add(other.tokens).ok_or("overflow")?,
            requests: self
                .requests
                .checked_add(other.requests)
                .ok_or("overflow")?,
        })
    }
    fn fits(self, cap: Self) -> bool {
        self.dollars_micros <= cap.dollars_micros
            && self.tokens <= cap.tokens
            && self.requests <= cap.requests
    }
}
const ZERO: Limits = Limits {
    dollars_micros: 0,
    tokens: 0,
    requests: 0,
};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub state_dir: PathBuf,
    pub workspace_dir: PathBuf,
    /// First accounting day; immutable after first startup.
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
    pub models: Vec<String>,
    /// Worst-case price per token (input or output), in millionths of USD.
    pub price_micros: u64,
    pub task_limit: Limits,
    pub day_limit: Limits,
    pub max_output_tokens: u64,
    /// Maximum upstream input context, including host-injected instructions.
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
    pub fn streaming_capacity(&self) -> usize {
        self.max_workspaces * self.workspace_concurrency
    }
    #[must_use]
    pub fn header_capacity(&self) -> usize {
        self.max_workspaces * self.header_readers_per_peer
    }
    #[must_use]
    pub fn test(dir: &Path, limit: Limits) -> Self {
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
            price_micros: 1,
            task_limit: limit,
            day_limit: limit,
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
        if self.max_input_tokens == 0
            || !self.valid_listen()
            || self.guest_bridge_address.is_unspecified()
            || self.guest_bridge_address.is_multicast()
            || self.guest_bridge_address.is_loopback()
            || matches!(self.guest_bridge_address, std::net::IpAddr::V4(ip) if ip.is_broadcast())
            || self
                .max_workspaces
                .checked_mul(self.workspace_concurrency)
                .is_none_or(|n| n > 64)
            || self
                .max_workspaces
                .checked_mul(self.header_readers_per_peer)
                .is_none_or(|n| n > 256)
            || self.header_readers_per_peer == 0
            || self.max_workspaces == 0
            || self.workspace_concurrency == 0
            || self.upstream_total_seconds == 0
            || self.default_output_tokens == 0
            || self.max_output_tokens == 0
            || self.epoch_day > now() / 86400
            || self.models.is_empty()
            || self
                .models
                .iter()
                .any(|m| !id(m) || !route::openai_model(m))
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
        serde_json::from_slice(&fs::read(path).map_err(|_| "config read failed")?)
            .map_err(|_| "invalid broker config".into())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Binding {
    workspace: String,
    task: String,
    expires: u64,
    #[serde(default)]
    runner: bool,
}
#[derive(Debug, Clone)]
struct Reservation {
    task: String,
    day: u64,
    amount: Limits,
    state: ReservationState,
    route: ReservationRoute,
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
    reservations: BTreeMap<String, Reservation>,
    task_totals: BTreeMap<String, Limits>,
    day_totals: BTreeMap<u64, Limits>,
    active: BTreeMap<String, usize>,
    paused: std::collections::BTreeSet<String>,
    denials: BTreeMap<String, Denials>,
    tenant_rates: BTreeMap<String, (u64, u64)>,
    tenant_node: Option<String>,
    #[cfg(test)]
    fail_decision: bool,
    _lock: LockGuard,
    owner: (u32, u32),
}
impl Broker {
    /// Advisory subscription quota pressure, including outstanding reservations.
    /// Does not issue bindings, mutate budgets or affect admission.
    #[allow(clippy::cast_precision_loss)] // Advisory ratio, never an admission decision.
    pub fn monitoring_percent(&self) -> f64 {
        let mut percent: f64 = 0.0;
        let day = self
            .day_totals
            .get(&(now() / 86400))
            .copied()
            .unwrap_or(ZERO);
        let tasks = self
            .tokens
            .values()
            .filter(|b| b.expires > now())
            .filter_map(|b| self.task_totals.get(&b.task));
        for (used, cap) in std::iter::once((&day, self.config.day_limit))
            .chain(tasks.map(|t| (t, self.config.task_limit)))
        {
            for (n, limit) in [(used.tokens, cap.tokens), (used.requests, cap.requests)] {
                percent = percent.max(if limit == 0 {
                    if n > 0 { 100.0 } else { 0.0 }
                } else {
                    n as f64 / limit as f64 * 100.0
                });
            }
        }
        percent.min(100.0)
    }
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
fn durable(path: &Path, bytes: &[u8]) -> Result<()> {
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
    File::open(path.parent().ok_or("parent")?)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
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
        // Never permit a changed accounting horizon to erase historical spend.
        let horizon = config.state_dir.join("epoch");
        if horizon.exists() {
            private_file(&horizon, owner)?;
            if fs::read_to_string(&horizon).map_err(|e| e.to_string())?
                != config.epoch_day.to_string()
            {
                return Err("accounting epoch changed".into());
            }
        } else {
            durable(&horizon, config.epoch_day.to_string().as_bytes())?;
        }
        let mut reservations: BTreeMap<String, Reservation> = BTreeMap::new();
        let mut paused = std::collections::BTreeSet::new();
        let mut recovered_overruns = BTreeMap::new();
        for record in ledger.records_for_actor("broker")? {
            if let Payload::Decision {
                task,
                detail: Some(detail),
                ..
            } = &record.data
            {
                match detail.as_str() {
                    "overrun_pause_cleared" | "overrun_pause_cleared_node_relay" => {
                        paused.remove(task);
                        recovered_overruns.remove(task);
                    }
                    "overrun_pause_set" | "update_pause_set" => {
                        paused.insert(task.clone());
                        recovered_overruns.remove(task);
                    }
                    _ => {}
                }
            }
            if record.actor == "broker"
                && let Payload::Reservation {
                    task,
                    reservation,
                    route,
                    utc_day,
                    state,
                    dollars_micros,
                    tokens,
                    requests,
                } = record.data
            {
                if reservations.get(&reservation).is_some_and(|r| {
                    r.amount.tokens < tokens && r.state == ReservationState::Reserved
                }) {
                    paused.insert(task.clone());
                    recovered_overruns.insert(task.clone(), reservation.clone());
                }
                reservations.insert(
                    reservation,
                    Reservation {
                        task,
                        day: utc_day,
                        amount: Limits {
                            dollars_micros,
                            tokens,
                            requests,
                        },
                        state,
                        route,
                    },
                );
            }
        }
        for (task, key) in recovered_overruns {
            ledger.append(
                "local",
                "broker",
                Trust::Trusted,
                Payload::Decision {
                    task,
                    outcome: DecisionOutcome::Allow,
                    rule: RuleCode::UsageOverrun,
                    detail: Some("overrun_pause_set".into()),
                    reservation: Some(key.clone()),
                    request: key,
                    operation_digest: None,
                },
                None,
            )?;
        }
        // A crashed request may already have incurred cost. Charge its entire
        // reservation atomically before accepting another request, never refund it.
        for (key, r) in &mut reservations {
            if r.state == ReservationState::Reserved {
                r.state = ReservationState::Committed;
                append_reservation(&mut ledger, key, r, Trust::Trusted)?;
                ledger.append(
                    "local",
                    "broker",
                    Trust::Trusted,
                    Payload::Decision {
                        task: r.task.clone(),
                        outcome: DecisionOutcome::Allow,
                        rule: RuleCode::WithinPolicy,
                        detail: Some("crash_recovery".into()),
                        reservation: Some(key.clone()),
                        request: key.clone(),
                        operation_digest: None,
                    },
                    None,
                )?;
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
        let mut task_totals = BTreeMap::new();
        let mut day_totals = BTreeMap::new();
        for r in reservations
            .values()
            .filter(|r| r.state != ReservationState::Released)
        {
            let t = task_totals.entry(r.task.clone()).or_insert(ZERO);
            *t = t.plus(r.amount)?;
            let d = day_totals.entry(r.day).or_insert(ZERO);
            *d = d.plus(r.amount)?;
        }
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
            task_totals,
            day_totals,
            active: BTreeMap::new(),
            config,
            ledger,
            tokens,
            reservations,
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
        self.tokens.retain(|_, b| b.expires > now());
        durable(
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
            durable(&path, b"panic")?;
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
        if ttl == 0 || ttl > 86400 {
            return Err("invalid binding".into());
        }
        self.issue_replacement(workspace, task, now() + ttl, false)
    }
    fn issue_replacement(
        &mut self,
        workspace: &str,
        task: &str,
        expires: u64,
        runner: bool,
    ) -> Result<String> {
        if self.panic_status()? {
            return Err("node panic active".into());
        }
        if !id(workspace) || !id(task) || expires <= now() || expires > now() + 86400 {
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
                runner,
            },
        );
        self.save_tokens()?;
        Ok(token)
    }
    /// Host-only single-job review scope. No caller-selected model or budget.
    pub fn issue_runner(&mut self, job: &str, ttl: u64) -> Result<String> {
        if !job.starts_with("ci-")
            || ttl == 0
            || ttl > 1200
            || self.paused.contains(job)
            || !self
                .config
                .models
                .iter()
                .any(|m| m == veg_common::DEFAULT_MODEL)
        {
            return Err("invalid runner binding".into());
        }
        self.issue_replacement(job, job, now() + ttl, true)
    }
    pub fn model_allowed(&self, token: &str, model: &str) -> bool {
        self.tokens
            .get(&hash(token))
            .is_some_and(|b| !b.runner || model == veg_common::DEFAULT_MODEL)
            && self.config.models.iter().any(|m| m == model)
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
    pub fn enter(&mut self, workspace: &str) -> bool {
        let n = self.active.entry(workspace.into()).or_default();
        if *n >= self.config.workspace_concurrency {
            return false;
        }
        *n += 1;
        true
    }
    pub fn leave(&mut self, workspace: &str) {
        if let Some(n) = self.active.get_mut(workspace) {
            *n = n.saturating_sub(1);
        }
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
        let mut bindings = BTreeMap::<String, u64>::new();
        for binding in self
            .tokens
            .values()
            .filter(|b| b.workspace == workspace && b.expires > now() && !b.runner)
        {
            let expires = bindings.entry(binding.task.clone()).or_default();
            *expires = (*expires).max(binding.expires);
        }
        self.invalidate_workspace(workspace)?;
        let mut replacements = BTreeMap::new();
        for (task, expires) in bindings {
            let ttl = expires.saturating_sub(now());
            if ttl > 0 {
                let token = self.issue_replacement(workspace, &task, expires, false)?;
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
        if b.workspace != workspace || b.task != task || b.expires <= now() {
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
    pub fn reserve(
        &mut self,
        token: &str,
        workspace: &str,
        task: &str,
        tokens: u64,
    ) -> Result<String> {
        let request = random()?;
        self.binding(token, workspace, task)?;
        let amount = Limits {
            dollars_micros: tokens
                .checked_mul(self.config.price_micros)
                .ok_or("overflow")?,
            tokens,
            requests: 1,
        };
        let day = now() / 86400;
        let task_used = self.task_totals.get(task).copied().unwrap_or(ZERO);
        let day_used = self.day_totals.get(&day).copied().unwrap_or(ZERO);
        let runner_limit = Limits {
            dollars_micros: 1_000_000,
            tokens: 1_000_000,
            requests: 100,
        };
        if (self.tokens.get(&hash(token)).is_some_and(|b| b.runner)
            && !task_used.plus(amount)?.fits(runner_limit))
            || !task_used.plus(amount)?.fits(self.config.task_limit)
            || !day_used.plus(amount)?.fits(self.config.day_limit)
        {
            self.deny(task, RuleCode::BudgetExceeded)?;
            return Err("paused".into());
        }
        let r = Reservation {
            task: task.into(),
            day,
            amount,
            state: ReservationState::Reserved,
            route: self.config.route,
        };
        append_reservation(&mut self.ledger, &request, &r, Trust::Trusted)?;
        self.task_totals
            .insert(task.into(), task_used.plus(amount)?);
        self.day_totals.insert(day, day_used.plus(amount)?);
        self.reservations.insert(request.clone(), r);
        if self
            .decision(
                task,
                &request,
                Some(request.clone()),
                RuleCode::WithinPolicy,
                DecisionOutcome::Allow,
                Trust::Trusted,
            )
            .is_err()
        {
            self.settle(&request, Some(0), true)
                .map_err(|_| "admission storage failure")?;
            return Err("admission storage failure".into());
        }
        Ok(request)
    }
    /// None means missing/ambiguous usage: charge worst case. Zero is reserved
    /// for a confirmed upstream rejection before any successful response.
    pub fn settle(&mut self, key: &str, usage: Option<u64>, rejected: bool) -> Result<()> {
        let mut r = self
            .reservations
            .get(key)
            .ok_or("unknown reservation")?
            .clone();
        if r.state != ReservationState::Reserved {
            return Err("already settled".into());
        }
        let old = r.amount;
        let overrun = usage.is_some_and(|n| n > old.tokens);
        let trust = if usage.is_some() && !rejected {
            Trust::Untrusted
        } else {
            Trust::Trusted
        };
        if rejected {
            r.state = ReservationState::Released;
            r.amount = ZERO;
        } else {
            r.state = ReservationState::Committed;
            if let Some(n) = usage {
                let price = r
                    .amount
                    .dollars_micros
                    .checked_div(r.amount.tokens)
                    .unwrap_or(0);
                r.amount.tokens = n;
                r.amount.dollars_micros = n.checked_mul(price).ok_or("overflow")?;
            }
        }
        append_reservation(&mut self.ledger, key, &r, trust)?;
        for total in [
            self.task_totals.get_mut(&r.task),
            self.day_totals.get_mut(&r.day),
        ]
        .into_iter()
        .flatten()
        {
            *total = Limits {
                dollars_micros: total.dollars_micros - old.dollars_micros,
                tokens: total.tokens - old.tokens,
                requests: total.requests - old.requests,
            }
            .plus(r.amount)?;
        }
        self.reservations.insert(key.into(), r.clone());
        if overrun {
            // A task ID is a host-global identity; pause all its bindings.
            self.paused.insert(r.task.clone());
            self.tokens.retain(|_, b| b.task != r.task);
            self.save_tokens()?;
        }
        self.decision(
            &r.task,
            key,
            Some(key.into()),
            if overrun {
                RuleCode::UsageOverrun
            } else {
                RuleCode::WithinPolicy
            },
            DecisionOutcome::Allow,
            if overrun { Trust::Trusted } else { trust },
        )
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
fn append_reservation(ledger: &mut Ledger, key: &str, r: &Reservation, trust: Trust) -> Result<()> {
    ledger.append(
        "local",
        "broker",
        trust,
        Payload::Reservation {
            task: r.task.clone(),
            reservation: key.into(),
            route: r.route,
            utc_day: r.day,
            state: r.state,
            dollars_micros: r.amount.dollars_micros,
            tokens: r.amount.tokens,
            requests: r.amount.requests,
        },
        None,
    )?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod review_tests {
    use super::*;
    #[test]
    #[allow(clippy::used_underscore_binding)] // Inspect the lifetime-only process lock.
    fn broker_reopens_while_inherited_lock_description_remains_open() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let owner = (m.uid(), m.gid());
        let config = Config::test(dir.path(), ZERO);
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
    fn monitoring_counts_reservations_without_mutation() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let cap = Limits {
            tokens: 100,
            requests: 100,
            dollars_micros: 1000,
        };
        let mut b = Broker::open_owned(Config::test(dir.path(), cap), (m.uid(), m.gid())).unwrap();
        let token = b.issue("ws", "task", 60).unwrap();
        let reservation = b.reserve(&token, "ws", "task", 90).unwrap();
        let before = b.ledger.records_for_actor("broker").unwrap().len();
        assert!((b.monitoring_percent() - 90.0).abs() < f64::EPSILON);
        assert_eq!(b.ledger.records_for_actor("broker").unwrap().len(), before);
        b.settle(&reservation, Some(0), true).unwrap();
        assert!(b.monitoring_percent() < f64::EPSILON);
    }
    #[test]
    fn panic_revocation_survives_restart_and_thaw_does_not_restore_tokens() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let c = Config::test(dir.path(), ZERO);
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
        let mut c = Config::test(dir.path(), ZERO);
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
        let mut b = Broker::open_owned(Config::test(dir.path(), ZERO), (m.uid(), m.gid())).unwrap();
        let base = b.ledger.records_for_actor("broker").unwrap().len();
        for _ in 0..7 {
            b.deny("task", RuleCode::BudgetExceeded).unwrap();
        }
        for _ in 0..2 {
            b.deny("task", RuleCode::PolicyDenied).unwrap();
        }
        b.denials.get_mut("task").unwrap().start -= std::time::Duration::from_secs(61);
        b.deny("task", RuleCode::InvalidRequest).unwrap();
        let rows = b.ledger.records_for_actor("broker").unwrap();
        assert_eq!(rows.len(), base + 7);
        for (index, expected_rule, count) in [
            (4, RuleCode::BudgetExceeded, 3),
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
    #[test]
    fn denial_fsyncs_are_bounded_and_failed_admission_releases() {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let m = dir.path().metadata().unwrap();
        let limit = Limits {
            dollars_micros: 100,
            tokens: 100,
            requests: 100,
        };
        let mut b =
            Broker::open_owned(Config::test(dir.path(), limit), (m.uid(), m.gid())).unwrap();
        let token = b.issue("ws", "task", 60).unwrap();
        let startup_records = b.ledger.records_for_actor("broker").unwrap().len();
        for _ in 0..100 {
            b.deny("task", RuleCode::InvalidRequest).unwrap();
        }
        assert_eq!(
            b.denials["task"].suppressed,
            vec![(RuleCode::InvalidRequest, 96)]
        );
        assert_eq!(
            b.ledger.records_for_actor("broker").unwrap().len(),
            startup_records + 4
        );
        b.denials.get_mut("task").unwrap().start -= std::time::Duration::from_secs(61);
        b.deny("task", RuleCode::InvalidRequest).unwrap();
        let records = b.ledger.records_for_actor("broker").unwrap();
        assert_eq!(records.len(), startup_records + 6);
        assert!(
            matches!(&records[startup_records + 4].data, Payload::Decision { detail: Some(detail), .. } if detail == "suppressed_denials_96")
        );
        for _ in 0..99 {
            b.deny("task", RuleCode::InvalidRequest).unwrap();
        }
        assert_eq!(
            b.ledger.records_for_actor("broker").unwrap().len(),
            startup_records + 8
        );
        b.denials.get_mut("task").unwrap().start -= std::time::Duration::from_secs(61);
        b.deny("task", RuleCode::InvalidRequest).unwrap();
        let records = b.ledger.records_for_actor("broker").unwrap();
        assert_eq!(records.len(), startup_records + 10);
        assert!(
            matches!(&records[startup_records + 8].data, Payload::Decision { detail: Some(detail), .. } if detail == "suppressed_denials_97")
        );
        b.fail_decision = true;
        assert_eq!(
            b.reserve(&token, "ws", "task", 100).unwrap_err(),
            "admission storage failure"
        );
        assert!(
            b.reservations
                .values()
                .all(|r| r.state == ReservationState::Released)
        );
        assert!(
            b.ledger
                .records_for_actor("broker")
                .unwrap()
                .iter()
                .filter(|r| matches!(
                    r.data,
                    Payload::Reservation {
                        state: ReservationState::Released,
                        ..
                    }
                ))
                .all(|r| r.trust == Trust::Trusted)
        );
        assert_eq!(b.task_totals["task"].tokens, 0);
        assert_eq!(b.task_totals["task"].requests, 0);
        assert_eq!(b.task_totals["task"].dollars_micros, 0);
        assert!(b.reserve(&token, "ws", "task", 100).is_ok());
    }
}

#[test]
fn policy_normalizes_mapped_listen_and_bridge_addresses() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::test(dir.path(), ZERO);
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
