//! Host-only Web Push. This module cannot approve or execute an operation.
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use p256::PublicKey;
use ring::{
    rand::SystemRandom,
    signature::{self, KeyPair},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
mod encryption;

type Result<T> = std::result::Result<T, io::Error>;
/// Push services refuse signatures that last longer than a day.
const HUB_MESSAGE_LIFETIME: u64 = 23 * 3600;
fn invalid() -> io::Error {
    io::Error::other("invalid or unavailable push state")
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
fn decode(s: &str) -> Result<Vec<u8>> {
    B64.decode(s).map_err(|_| invalid())
}

// No free text can cross the notification boundary, including in titles or URLs.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum AlertKind {
    SnapshotsStale,
    Pool,
    Memory,
    OnBattery,
    BatteryLow,
    Offline,
    Stuck,
    // Historical decoding only: decision 64 retired spending ceilings and alerts.
    Spend,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Event {
    Approval([u8; 32]),
    Alert(AlertKind, i64),
}
impl Event {
    pub fn immediate(self) -> bool {
        !matches!(self, Self::Alert(AlertKind::Spend, _))
    }
    fn identity(self) -> Vec<u8> {
        match self {
            Self::Approval(id) => id.to_vec(),
            Self::Alert(_, _) => serde_json::to_vec(&self).unwrap_or_default(),
        }
    }
    fn description(self) -> String {
        match self {
            Self::Approval(id) => format!(
                "Approval {} (/#approvals-{})",
                veg_common::identity::hex(&id),
                veg_common::identity::hex(&id)
            ),
            Self::Alert(kind, id) => format!("Alert {kind:?} {id} (/#alert-{id})"),
        }
    }
    fn payload(self) -> Vec<u8> {
        let (title, url) = match self {
            Self::Approval(id) => (
                "Approval needs attention",
                format!("/#approvals-{}", veg_common::identity::hex(&id)),
            ),
            Self::Alert(_, id) => ("Fleet needs attention", format!("/#alert-{id}")),
        };
        serde_json::to_vec(&serde_json::json!({"title":title,"url":url})).unwrap_or_default()
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subscription {
    endpoint: String,
    keys: Keys,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Keys {
    p256dh: String,
    auth: String,
}
impl Subscription {
    fn validate(&self) -> Result<url::Url> {
        if self.endpoint.len() > 2048 {
            return Err(invalid());
        }
        let url = url::Url::parse(&self.endpoint).map_err(|_| invalid())?;
        let host = url.host_str().ok_or_else(invalid)?;
        if url.scheme() != "https"
            || !veg_common::push::known_host(host)
            || url.port_or_known_default() != Some(443)
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(invalid());
        }
        let public = decode(&self.keys.p256dh)?;
        if public.len() != 65 || public[0] != 4 {
            return Err(invalid());
        }
        PublicKey::from_sec1_bytes(&public).map_err(|_| invalid())?;
        if decode(&self.keys.auth)?.len() != 16 {
            return Err(invalid());
        }
        Ok(url)
    }
    fn id(&self) -> String {
        veg_common::identity::hex(
            ring::digest::digest(&ring::digest::SHA256, self.endpoint.as_bytes()).as_ref(),
        )
    }
}
#[derive(Default, Serialize, Deserialize)]
struct Stored {
    devices: BTreeMap<String, Subscription>,
    digest: bool,
    next_digest: u64,
}
// Intentionally no Debug: keys, subscription URLs and authentication secrets are sensitive.
pub struct Push {
    dir: PathBuf,
    key: signature::EcdsaKeyPair,
    stored: Mutex<Stored>,
    subject: Mutex<Option<String>>,
    failures: AtomicU64,
    #[cfg(test)]
    test_endpoint: Option<String>,
}
impl std::fmt::Debug for Push {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Push([redacted])")
    }
}
fn private_read(path: &Path) -> Result<Vec<u8>> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_file()
        || m.nlink() != 1
        || m.uid() != rustix::process::geteuid().as_raw()
        || m.mode() & 0o777 != 0o600
    {
        return Err(invalid());
    }
    fs::read(path)
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}
impl Push {
    pub fn open(state: &Path) -> Result<Arc<Self>> {
        let dir = state.join("push");
        if !dir.try_exists()? {
            fs::DirBuilder::new().mode(0o700).create(&dir)?;
        }
        let m = fs::symlink_metadata(&dir)?;
        if !m.is_dir()
            || m.uid() != rustix::process::geteuid().as_raw()
            || m.mode() & 0o777 != 0o700
        {
            return Err(invalid());
        }
        let path = dir.join("vapid.pk8");
        if !path.try_exists()? {
            let doc = signature::EcdsaKeyPair::generate_pkcs8(
                &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
                &SystemRandom::new(),
            )
            .map_err(|_| invalid())?;
            write_new(&path, doc.as_ref())?;
            fs::File::open(&dir)?.sync_all()?;
        }
        let key = signature::EcdsaKeyPair::from_pkcs8(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            &private_read(&path)?,
            &SystemRandom::new(),
        )
        .map_err(|_| invalid())?;
        let mut stored: Stored = match private_read(&dir.join("subscriptions.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| invalid())?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Stored::default(),
            Err(e) => return Err(e),
        };
        if stored.next_digest == 0 {
            let t = now();
            let today = t / 86400 * 86400 + 8 * 3600;
            stored.next_digest = if t < today { today } else { today + 86400 };
        }
        Ok(Arc::new(Self {
            dir,
            key,
            stored: Mutex::new(stored),
            subject: Mutex::new(None),
            failures: AtomicU64::new(0),
            #[cfg(test)]
            test_endpoint: None,
        }))
    }
    pub fn configure_subject(
        &self,
        config: &veg_common::install_config::OwnerAccess,
    ) -> Result<()> {
        if !config.valid() {
            return Err(invalid());
        }
        *self.subject.lock().map_err(|_| invalid())? = Some(format!("https://{}", config.hostname));
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn failure_count_for_test(&self) -> u64 {
        self.failures.load(Ordering::Relaxed)
    }
    pub(crate) fn failure(&self) {
        self.failures.fetch_add(1, Ordering::Relaxed);
        eprintln!("push delivery failed");
    }
    #[cfg_attr(not(test), allow(clippy::unused_self))] // self holds the test-only mock endpoint
    fn checked_url(&self, sub: &Subscription) -> Result<url::Url> {
        #[cfg(test)]
        if self
            .test_endpoint
            .as_ref()
            .is_some_and(|base| sub.endpoint.starts_with(&format!("{base}/")))
        {
            return url::Url::parse(&sub.endpoint).map_err(|_| invalid());
        }
        sub.validate()
    }
    fn save(&self, state: &Stored) -> Result<()> {
        let tmp = self.dir.join("subscriptions.new");
        if tmp.try_exists()? {
            private_read(&tmp)?;
            fs::remove_file(&tmp)?;
        }
        write_new(&tmp, &serde_json::to_vec(state).map_err(|_| invalid())?)?;
        fs::rename(tmp, self.dir.join("subscriptions.json"))?;
        fs::File::open(&self.dir)?.sync_all()
    }
    fn subscribe(&self, sub: Subscription) -> Result<String> {
        sub.validate()?;
        let id = sub.id();
        let mut s = self.stored.lock().map_err(|_| invalid())?;
        if s.devices.len() >= 32 && !s.devices.contains_key(&id) {
            return Err(invalid());
        }
        s.devices.insert(id.clone(), sub);
        self.save(&s)?;
        Ok(id)
    }
    fn revoke(&self, id: &str) -> Result<()> {
        let mut s = self.stored.lock().map_err(|_| invalid())?;
        s.devices.remove(id);
        self.save(&s)
    }
    /// Small synchronous interface for approval/alert producers. Call from a blocking task.
    /// Errors contain no endpoint, payload or key material. No authorization is performed.
    #[allow(clippy::unused_self)] // Keep the notification-producer interface.
    pub fn observe_operation(&self, op: &veg_common::authz::Operation) {
        let _ = crate::attention::ask(&veg_vej::ipc::Request::Observe {
            id: op.id,
            kind: op.kind.clone(),
            node: op.node.clone(),
            target: op.target.clone(),
        });
    }
    #[allow(clippy::unused_self)] // Presentation facade for the notification service.
    pub fn order(&self, rows: &mut [(String, serde_json::Value)]) {
        crate::attention::order(rows);
    }
    pub fn notify(&self, event: Event) -> Result<()> {
        self.notify_at(event, Path::new(veg_vej::ipc::SOCKET))
    }
    fn notify_at(&self, event: Event, socket: &Path) -> Result<()> {
        // Rules run before any scorer I/O. All IPC failures abstain.
        let rule_now = event.immediate();
        let chosen_now = crate::attention::route(
            socket,
            event.identity(),
            event.description(),
            rule_now,
            matches!(event, Event::Approval(_)),
        );
        if chosen_now {
            self.deliver(&event.payload(), "high")
        } else {
            let mut s = self.stored.lock().map_err(|_| invalid())?;
            s.digest = true;
            self.save(&s).inspect_err(|_| self.failure())
        }
    }
    /// Messages about this hub itself. Members keep them, because a dead hub cannot send any.
    pub fn hub_messages(&self) -> Result<veg_common::push::HubMessages> {
        // Never wait for a slow delivery: members would take the silence for a dead hub.
        let devices = self
            .stored
            .try_lock()
            .map_err(|_| invalid())?
            .devices
            .clone();
        let build = |hub: &str| -> Vec<_> {
            let payload =
                serde_json::json!({"title":"Fleet needs attention","url":"/#monitoring","hub":hub});
            devices
                .values()
                .filter_map(|sub| {
                    let url = self.checked_url(sub).ok()?;
                    let (public, auth) =
                        (decode(&sub.keys.p256dh).ok()?, decode(&sub.keys.auth).ok()?);
                    Some(veg_common::push::Message {
                        authorization: self
                            .authorization(
                                &url.origin().ascii_serialization(),
                                now() + HUB_MESSAGE_LIFETIME,
                            )
                            .ok()?,
                        url: url.into(),
                        body: encryption::encrypt(payload.to_string().as_bytes(), &public, &auth)
                            .ok()?,
                    })
                })
                .collect()
        };
        Ok(veg_common::push::HubMessages {
            down: build("down"),
            back: build("back"),
            copy: None,
        })
    }
    fn authorization(&self, audience: &str, expires: u64) -> Result<String> {
        let subject = self
            .subject
            .lock()
            .map_err(|_| invalid())?
            .clone()
            .ok_or_else(invalid)?;
        let header = B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = B64.encode(
            serde_json::to_vec(&serde_json::json!({"aud":audience,"exp":expires,"sub":subject}))
                .map_err(|_| invalid())?,
        );
        let input = format!("{header}.{claims}");
        let sig = self
            .key
            .sign(&SystemRandom::new(), input.as_bytes())
            .map_err(|_| invalid())?;
        Ok(format!(
            "vapid t={input}.{}, k={}",
            B64.encode(sig.as_ref()),
            B64.encode(self.key.public_key().as_ref())
        ))
    }
    fn deliver(&self, payload: &[u8], urgency: &str) -> Result<()> {
        // Serialize sends with revocation: after revoke returns no queued send can use that device.
        let mut s = self.stored.lock().map_err(|_| invalid())?;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(10)))
            .build()
            .into();
        let mut expired = Vec::new();
        let mut failed = false;
        for (id, sub) in &s.devices {
            let Ok(url) = self.checked_url(sub) else {
                expired.push(id.clone());
                self.failure();
                failed = true;
                continue;
            };
            let encrypted = decode(&sub.keys.p256dh).and_then(|public| {
                decode(&sub.keys.auth).and_then(|auth| encryption::encrypt(payload, &public, &auth))
            });
            let Ok(encrypted) = encrypted else {
                expired.push(id.clone());
                self.failure();
                failed = true;
                continue;
            };
            let Ok(authorization) =
                self.authorization(&url.origin().ascii_serialization(), now() + 3600)
            else {
                self.failure();
                failed = true;
                continue;
            };
            let result = agent
                .post(url.as_str())
                .header("Authorization", authorization)
                .header("Urgency", urgency)
                .header("Content-Encoding", "aes128gcm")
                .header("Content-Type", "application/octet-stream")
                .header("TTL", "3600")
                .send(&encrypted);
            match result {
                Ok(r) if r.status().is_success() => {}
                Err(ureq::Error::StatusCode(404 | 410)) => {
                    expired.push(id.clone());
                    self.failure();
                    failed = true;
                }
                _ => {
                    self.failure();
                    failed = true;
                }
            }
        }
        for id in expired {
            s.devices.remove(&id);
        }
        self.save(&s)?;
        if failed { Err(invalid()) } else { Ok(()) }
    }
    pub fn digest(&self, time: u64) -> Result<()> {
        let mut s = self.stored.lock().map_err(|_| invalid())?;
        if time < s.next_digest {
            return Ok(());
        }
        let pending = s.digest;
        s.digest = false;
        let today = time / 86400 * 86400 + 8 * 3600;
        s.next_digest = if time < today { today } else { today + 86400 };
        self.save(&s)?;
        drop(s);
        if pending {
            self.deliver(
                br#"{"title":"Fleet digest needs attention","url":"/#monitoring"}"#,
                "normal",
            )?;
        }
        Ok(())
    }
}

pub fn router(push: Arc<Push>) -> Router {
    Router::new()
        .route("/owner/push", get(list).post(subscribe))
        .route("/owner/push/revoke", post(revoke))
        .layer(DefaultBodyLimit::max(4096))
        .with_state(push)
}
async fn list(
    State(p): State<Arc<Push>>,
) -> std::result::Result<Json<serde_json::Value>, StatusCode> {
    let s = p
        .stored
        .try_lock()
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(
        serde_json::json!({"publicKey":B64.encode(p.key.public_key().as_ref()),"deliveryFailures":p.failures.load(Ordering::Relaxed),"devices":s.devices.keys().collect::<Vec<_>>()}),
    ))
}
async fn subscribe(
    State(p): State<Arc<Push>>,
    Json(sub): Json<Subscription>,
) -> std::result::Result<Json<serde_json::Value>, StatusCode> {
    tokio::task::spawn_blocking(move || p.subscribe(sub))
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map(|id| Json(serde_json::json!({"id":id})))
        .map_err(|_| StatusCode::BAD_REQUEST)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revoke {
    id: String,
}
async fn revoke(
    State(p): State<Arc<Push>>,
    Json(r): Json<Revoke>,
) -> std::result::Result<Json<serde_json::Value>, StatusCode> {
    tokio::task::spawn_blocking(move || p.revoke(&r.id))
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map(|()| Json(serde_json::json!({"revoked":true})))
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "push_tests.rs"]
mod tests;
