//! Owner-only adoption transport. Discovery and join proofs never approve.
#![allow(missing_debug_implementations)] // Private host credentials are not printable.
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use veg_common::{
    authz::{
        Operation, Owner,
        adoption::{Provisioning, fields, seal},
    },
    identity,
};
use zeroize::Zeroizing;
type Result<T> = std::result::Result<T, &'static str>;
const ERROR: &str = "adoption rejected";
pub type Shared = Arc<Mutex<Hub>>;
// Serialize adoption delivery and rotation selection so every issued node identity
// is in the fleet snapshot before a replacement batch can be prepared.
pub(crate) static OWNER_CHANGES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Seconds between certificates for one member, so none can use up the minting budget that
/// adoption shares. Members ask in the last 30 of 90 days, so waiting costs nothing.
const RENEWAL_INTERVAL: u64 = 3600;
/// Public row identity, independent of the host-only join proof key.
pub fn credential_id(verifier: &str) -> String {
    identity::digest_hex(
        &[
            b"VegetableOS/join-credential-id/v1\0".as_slice(),
            verifier.as_bytes(),
        ]
        .concat(),
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub fleet_id: String,
    #[cfg(test)]
    #[serde(skip)]
    pub identity_key: String,
    pub owner: Owner,
    pub owner_ssh_keys: Vec<String>,
    #[serde(default)]
    pub owner_username: Option<String>,
    pub listen: std::net::SocketAddr,
    pub interface: String,
}
pub struct Hub {
    signing: Arc<SignLimits>,
    db: Connection,
    config: Config,
    #[cfg(test)]
    tls: veg_common::tls::FleetTls,
    #[cfg(test)]
    current_owner: Option<Owner>,
    pending: BTreeMap<String, Batch>,
    channels: BTreeMap<String, tokio::sync::watch::Sender<Option<Vec<u8>>>>,
    /// When each member last asked for a certificate.
    renewals: BTreeMap<String, u64>,
    /// Machines that want to come back.
    asking: BTreeMap<String, returning::Asking>,
}
struct Batch {
    operation: Operation,
    payloads: BTreeMap<String, Zeroizing<Vec<u8>>>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Machine {
    pub fingerprint: String,
    pub public_key: Vec<u8>,
    pub address: Option<std::net::SocketAddr>,
    pub state: String,
    pub model: String,
    pub disk_serial: String,
    pub name: String,
}
#[derive(Clone)]
struct Issuer {
    signing: Arc<SignLimits>,
    #[cfg(test)]
    pause: Option<Arc<std::sync::Barrier>>,
    #[cfg(test)]
    identity_key: String,
    #[cfg(test)]
    tls: Arc<veg_common::tls::FleetTls>,
}
struct SignLimits {
    slots: Arc<tokio::sync::Semaphore>,
    rate: Mutex<(u64, u32)>,
}
impl Default for SignLimits {
    fn default() -> Self {
        Self {
            slots: Arc::new(tokio::sync::Semaphore::new(4)),
            rate: Mutex::new((0, 0)),
        }
    }
}
impl Issuer {
    async fn sign_async(self, message: Vec<u8>) -> Result<Vec<u8>> {
        let permit = self
            .signing
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| ERROR)?;
        {
            let mut rate = self.signing.rate.lock().map_err(|_| ERROR)?;
            let second = now();
            if rate.0 != second {
                *rate = (second, 0);
            }
            if rate.1 >= 32 {
                return Err(ERROR);
            }
            rate.1 += 1;
        }
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            self.sign(&message)
        })
        .await
        .map_err(|_| ERROR)?
    }
    async fn mint_async(self, node_id: String) -> Result<Value> {
        tokio::task::spawn_blocking(move || self.mint(&node_id))
            .await
            .map_err(|_| ERROR)?
    }
}
impl Issuer {
    #[cfg_attr(not(test), allow(clippy::unused_self))] // In-process test signer.
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>> {
        let end = message.iter().position(|b| *b == 0).ok_or(ERROR)? + 1;
        let domain = std::str::from_utf8(&message[..end]).map_err(|_| ERROR)?;
        if !(veg_common::adoption_control::Sign {
            domain: domain.into(),
            message: message.to_vec(),
        })
        .valid()
        {
            return Err(ERROR);
        }
        #[cfg(test)]
        if let Some(pause) = &self.pause {
            pause.wait();
            pause.wait();
        }
        #[cfg(test)]
        return identity::sign(&self.identity_key, message);
        #[cfg(not(test))]
        {
            let end = message.iter().position(|b| *b == 0).ok_or(ERROR)? + 1;
            let domain = std::str::from_utf8(&message[..end]).map_err(|_| ERROR)?;
            serde_json::from_value(
                crate::privilege::control(
                    "adoption-sign",
                    &json!({"domain":domain,"message":message}),
                )
                .map_err(|_| ERROR)?,
            )
            .map_err(|_| ERROR)
        }
    }
    #[cfg_attr(not(test), allow(clippy::unused_self))] // Tests use an in-memory issuer.
    fn mint(&self, node_id: &str) -> Result<Value> {
        #[cfg(test)]
        {
            let mut tls: veg_common::tls::FleetTls =
                serde_json::from_value(serde_json::to_value(&*self.tls).map_err(|_| ERROR)?)
                    .map_err(|_| ERROR)?;
            tls.node_id = node_id.to_owned();
            tls.renew_node_leaves().map_err(|_| ERROR)?;
            tls.ca_key.clear();
            let mut value = serde_json::to_value(&tls).map_err(|_| ERROR)?;
            value.as_object_mut().ok_or(ERROR)?.remove("ca_key");
            Ok(value)
        }
        #[cfg(not(test))]
        crate::privilege::control("adoption-mint", &json!({"node_id":node_id})).map_err(|_| ERROR)
    }
}
/// Issue a member its next certificate. Only its newest one may ask, while it lasts: a copy of
/// an older credential must not be able to renew itself forever.
pub async fn renew(
    hub: Shared,
    node_id: &str,
    presented: &[u8],
) -> std::result::Result<Value, StatusCode> {
    let issuer = {
        let mut hub = hub.lock().map_err(fail)?;
        let (_, pinned) = hub.member(node_id).ok_or(StatusCode::FORBIDDEN)?;
        let time = now();
        let expires = veg_common::tls::member_leaf(presented)
            .ok()
            .and_then(|leaf| u64::try_from(leaf.expires).ok());
        if presented != pinned || expires.is_none_or(|end| end <= time) {
            return Err(StatusCode::FORBIDDEN);
        }
        if hub
            .renewals
            .get(node_id)
            .is_some_and(|last| time < last.saturating_add(RENEWAL_INTERVAL))
        {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        hub.renewals.insert(node_id.to_owned(), time);
        hub.issuer()
    };
    let minted = issuer.mint_async(node_id.to_owned()).await;
    if minted.is_err() {
        hub.lock().map_err(fail)?.renewals.remove(node_id);
    }
    minted.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}
// Read the authoritative root store for each batch, including after a publication crash.
// Adoption hands the pin out, so it waits for a passkey replacement to finish.
pub(crate) async fn current_owner(hub: &Shared) -> Result<Owner> {
    pinned_owner(hub, "owner-adoption-pin").await
}
/// The pin that approves a change to the hub's list of machines, also during a replacement: a
/// machine that is gone for good must not be able to hold one up.
pub(crate) async fn approving_owner(hub: &Shared) -> Result<Owner> {
    pinned_owner(hub, "owner-status").await
}
async fn pinned_owner(hub: &Shared, verb: &str) -> Result<Owner> {
    #[cfg(test)]
    {
        std::future::ready(verb).await;
        let hub = hub.lock().map_err(|_| ERROR)?;
        Ok(hub
            .current_owner
            .as_ref()
            .unwrap_or(&hub.config.owner)
            .clone())
    }
    #[cfg(not(test))]
    {
        let _ = hub;
        let id: Value = serde_json::from_slice(
            &std::fs::read("/var/lib/vegetableos-hub-public/identity.json").map_err(|_| ERROR)?,
        )
        .map_err(|_| ERROR)?;
        let pin = crate::api::local_node(
            id["node_id"].as_str().ok_or(ERROR)?.into(),
            vec![verb.into()],
        )
        .await
        .map_err(|_| ERROR)?
        .0;
        serde_json::from_value(pin).map_err(|_| ERROR)
    }
}

impl Hub {
    #[cfg_attr(not(test), allow(clippy::unused_self))] // In-process test issuer.
    fn issuer(&self) -> Issuer {
        Issuer {
            signing: self.signing.clone(),
            #[cfg(test)]
            pause: None,
            #[cfg(test)]
            identity_key: self.config.identity_key.clone(),
            #[cfg(test)]
            tls: Arc::new(
                serde_json::from_value(serde_json::to_value(&self.tls).map_err(|_| ERROR).unwrap())
                    .unwrap(),
            ),
        }
    }
    pub fn open(path: &Path, config: Config, _tls: veg_common::tls::ServingTls) -> Result<Shared> {
        if !veg_common::validation::valid_uuid(&config.fleet_id) {
            return Err(ERROR);
        }
        #[cfg(test)]
        identity::public_key(&config.identity_key)?;
        veg_common::validation::owner_keys(&config.owner_ssh_keys)?;
        if config
            .owner_username
            .as_deref()
            .is_some_and(|name| !veg_common::install_config::valid_owner_username(name))
        {
            return Err("invalid owner username");
        }
        config.owner.media_pin().map_err(|_| ERROR)?;
        if path != Path::new(":memory:") {
            use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits().cast_signed())
                .open(path)
                .map_err(|_| ERROR)?;
            let meta = file.metadata().map_err(|_| ERROR)?;
            if !meta.is_file()
                || meta.uid() != rustix::process::geteuid().as_raw()
                || meta.mode() & 0o777 != 0o600
                || meta.nlink() != 1
            {
                return Err(ERROR);
            }
        }
        let mut db = Connection::open(path).map_err(|_| ERROR)?;
        db.busy_timeout(Duration::from_secs(5)).map_err(|_| ERROR)?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS credentials (id TEXT PRIMARY KEY, verifier TEXT NOT NULL, expires INTEGER NOT NULL, cap INTEGER NOT NULL, used INTEGER NOT NULL DEFAULT 0, revoked INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE IF NOT EXISTS machines (fingerprint TEXT PRIMARY KEY, record TEXT NOT NULL, payload BLOB, client BLOB, last_seen INTEGER);
            -- When a renewed member's adoption certificate was issued; older ones are refused.
            CREATE TABLE IF NOT EXISTS adopted (fingerprint TEXT PRIMARY KEY, issued INTEGER NOT NULL);
            -- Where a member last connected from, for `veg owner recover`.
            CREATE TABLE IF NOT EXISTS addresses (fingerprint TEXT PRIMARY KEY, address TEXT NOT NULL);
            -- The last certificate of a machine that the owner removed: an older one never counts again.
            CREATE TABLE IF NOT EXISTS removed (fingerprint TEXT PRIMARY KEY, client BLOB NOT NULL);
            -- Approvals that changed this list. None works twice.
            CREATE TABLE IF NOT EXISTS approved (id BLOB PRIMARY KEY);
            -- What a machine that the owner let back in still has to pick up, and the certificate it has now.
            CREATE TABLE IF NOT EXISTS let_back (fingerprint TEXT PRIMARY KEY, certificate BLOB NOT NULL, credential BLOB NOT NULL);
            CREATE TABLE IF NOT EXISTS joins (credential TEXT NOT NULL, fingerprint TEXT NOT NULL, PRIMARY KEY(credential,fingerprint));
            CREATE TABLE IF NOT EXISTS deliveries (fingerprint TEXT PRIMARY KEY, envelope BLOB NOT NULL);").map_err(|_| ERROR)?;
        // Upgrade legacy verifier-as-ID rows without resetting use counts or revocation.
        let tx = db.transaction().map_err(|_| ERROR)?;
        let legacy = {
            let mut query = tx
                .prepare("SELECT verifier FROM credentials WHERE id=verifier")
                .map_err(|_| ERROR)?;
            query
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|_| ERROR)?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|_| ERROR)?
        };
        for verifier in legacy {
            let id = credential_id(&verifier);
            tx.execute(
                "UPDATE joins SET credential=?1 WHERE credential=?2",
                params![id, verifier],
            )
            .map_err(|_| ERROR)?;
            tx.execute(
                "UPDATE credentials SET id=?1 WHERE id=?2",
                params![id, verifier],
            )
            .map_err(|_| ERROR)?;
        }
        tx.commit().map_err(|_| ERROR)?;
        Ok(Arc::new(Mutex::new(Self {
            signing: Arc::new(SignLimits::default()),
            db,
            config,
            #[cfg(test)]
            tls: veg_common::tls::FleetTls::generate("hub").map_err(|_| ERROR)?,
            #[cfg(test)]
            current_owner: None,
            pending: BTreeMap::new(),
            channels: BTreeMap::new(),
            renewals: BTreeMap::new(),
            asking: BTreeMap::new(),
        })))
    }
    /// Called only by the local installer/operator, never an owner or MCP route.
    pub fn credential(&self, id: &str, verifier: &str, expires: u64, cap: u32) -> Result<()> {
        if id == verifier || !veg_common::install_config::fleet::valid_hex(verifier, 32) || cap == 0
        {
            return Err(ERROR);
        }
        self.db
            .execute(
                "INSERT OR IGNORE INTO credentials(id,verifier,expires,cap) VALUES(?1,?2,?3,?4)",
                params![
                    id,
                    verifier,
                    i64::try_from(expires).map_err(|_| ERROR)?,
                    cap
                ],
            )
            .map_err(|_| ERROR)?;
        Ok(())
    }
    // Unauthenticated adverts have their own FIFO budget. Never evict verified rows.
    fn discover(&mut self, machine: &Machine) -> Result<()> {
        let tx = self.db.transaction().map_err(|_| ERROR)?;
        tx.execute(
            "INSERT OR IGNORE INTO machines(fingerprint,record) VALUES(?1,?2)",
            params![
                machine.fingerprint,
                serde_json::to_string(machine).map_err(|_| ERROR)?
            ],
        )
        .map_err(|_| ERROR)?;
        tx.execute("DELETE FROM machines WHERE rowid IN (SELECT rowid FROM machines WHERE json_extract(record,'$.state')='Discovered' ORDER BY rowid DESC LIMIT -1 OFFSET 32)", [])
            .map_err(|_| ERROR)?;
        tx.commit().map_err(|_| ERROR)
    }
    fn join(&mut self, transcript: &[u8], proof: &[u8], machine: &Machine, now: u64) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| ERROR)?;
        let mut query = tx
            .prepare("SELECT id,verifier FROM credentials WHERE revoked=0 AND expires>?1")
            .map_err(|_| ERROR)?;
        let rows = query
            .query_map([i64::try_from(now).map_err(|_| ERROR)?], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(|_| ERROR)?;
        let mut matched = None;
        for row in rows {
            let (id, verifier) = row.map_err(|_| ERROR)?;
            let key = identity::unhex(&verifier)?;
            if ring::hmac::verify(
                &ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &key),
                &fields(b"VegetableOS/node-join/v1\0", &[transcript]),
                proof,
            )
            .is_ok()
            {
                if matched.is_some() {
                    return Err(ERROR);
                }
                matched = Some(id);
            }
        }
        drop(query);
        let id = matched.ok_or(ERROR)?;
        let repeat: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM joins WHERE credential=?1 AND fingerprint=?2)",
                params![id, machine.fingerprint],
                |r| r.get(0),
            )
            .map_err(|_| ERROR)?;
        if !repeat {
            let count: i64 = tx
                .query_row("SELECT COUNT(*) FROM machines WHERE json_extract(record,'$.state') != 'Discovered'", [], |r| r.get(0))
                .map_err(|_| ERROR)?;
            if count >= 1024 {
                return Err(ERROR);
            }
            if tx.execute("UPDATE credentials SET used=used+1 WHERE id=?1 AND revoked=0 AND expires>?2 AND used<cap",params![id,i64::try_from(now).map_err(|_|ERROR)?]).map_err(|_|ERROR)? != 1 {return Err(ERROR);}
            tx.execute(
                "INSERT INTO joins VALUES(?1,?2)",
                params![id, machine.fingerprint],
            )
            .map_err(|_| ERROR)?;
        }
        tx.execute(
            "INSERT INTO machines(fingerprint,record) VALUES(?1,?2) ON CONFLICT(fingerprint) DO UPDATE SET record=excluded.record WHERE json_extract(machines.record,'$.state')='Discovered'",
            params![
                machine.fingerprint,
                serde_json::to_string(machine).map_err(|_| ERROR)?
            ],
        )
        .map_err(|_| ERROR)?;
        tx.commit().map_err(|_| ERROR)
    }
    pub(crate) fn list(&self) -> Result<Vec<Machine>> {
        let mut query = self
            .db
            .prepare("SELECT record,last_seen FROM machines ORDER BY fingerprint")
            .map_err(|_| ERROR)?;
        query
            .query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
            })
            .map_err(|_| ERROR)?
            .map(|row| {
                let (record, seen) = row.map_err(|_| ERROR)?;
                let mut machine: Machine = serde_json::from_str(&record).map_err(|_| ERROR)?;
                if seen.is_some() {
                    machine.state = "Ready".into();
                }
                if let Some(seen) = seen
                    && now().saturating_sub(u64::try_from(seen).unwrap_or(0)) >= 120
                {
                    machine.state = "Offline".into();
                }
                Ok(machine)
            })
            .collect()
    }
    /// Whether a machine runs inside a PC that its owner keeps using.
    pub(crate) fn inside_a_pc(&self, node: &str) -> bool {
        self.db
            .query_row(
                "SELECT json_extract(record,'$.disk_serial') FROM machines
                 WHERE 'node-' || substr(fingerprint,1,58)=?1",
                [node],
                |r| r.get::<_, String>(0),
            )
            .is_ok_and(|serial| serial.starts_with(veg_common::PC_DISK))
    }
    pub(crate) fn enrolled(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .db
            .prepare(
                "SELECT 'node-' || substr(fingerprint,1,58) FROM machines WHERE client IS NOT NULL",
            )
            .map_err(|_| ERROR)?;
        stmt.query_map([], |r| r.get(0))
            .map_err(|_| ERROR)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| ERROR)
    }
    /// Machines the owner removed.
    pub(crate) fn removed(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .db
            .prepare("SELECT 'node-' || substr(fingerprint,1,58) FROM removed")
            .map_err(|_| ERROR)?;
        stmt.query_map([], |r| r.get(0))
            .map_err(|_| ERROR)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| ERROR)
    }
    pub fn principal(&self, certificate: &[u8]) -> Option<String> {
        // Only the hub may hold a leaf usable as veg-hub.local.
        if certificate
            .windows(b"veg-hub.local".len())
            .any(|w| w == b"veg-hub.local")
        {
            return None;
        }
        if let Ok(id) = self.db.query_row(
            "SELECT 'node-' || substr(fingerprint,1,58) FROM machines WHERE client=?1",
            [certificate],
            |r| r.get(0),
        ) {
            return Some(id);
        }
        // Any certificate this hub's CA issued to the machine since its adoption also counts, for
        // as long as it lasts. The handshake has already checked the signature and expiry. So a
        // lost renewal, a power cut or an update rolled back on either side strands nobody.
        let leaf = veg_common::tls::member_leaf(certificate).ok()?;
        let (fingerprint, pinned) = self.member(&leaf.node_id)?;
        let pinned = veg_common::tls::member_leaf(&pinned).ok()?.issued;
        let adopted = self
            .db
            .query_row(
                "SELECT issued FROM adopted WHERE fingerprint=?1",
                [&fingerprint],
                |r| r.get(0),
            )
            .unwrap_or(pinned);
        if leaf.issued < adopted {
            return None;
        }
        // Pin the newest: hubs from before renewal know only the pinned certificate.
        if leaf.issued > pinned {
            let change = self.db.unchecked_transaction().ok()?;
            change
                .execute(
                    "INSERT OR IGNORE INTO adopted VALUES(?1,?2)",
                    params![fingerprint, adopted],
                )
                .ok()?;
            change
                .execute(
                    "UPDATE machines SET client=?2 WHERE fingerprint=?1",
                    params![fingerprint, certificate],
                )
                .ok()?;
            change.commit().ok()?;
        }
        Some(leaf.node_id)
    }
    /// The fingerprint and pinned certificate of a machine that may act as a member.
    pub fn member(&self, node_id: &str) -> Option<(String, Vec<u8>)> {
        self.db
            .query_row(
                "SELECT fingerprint, client FROM machines WHERE client IS NOT NULL AND 'node-' || substr(fingerprint,1,58)=?1",
                [node_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok()
    }
    pub fn connected(&self, node_id: &str, address: std::net::IpAddr) {
        let _ = self.db.execute(
            "INSERT INTO addresses SELECT fingerprint,?2 FROM machines WHERE 'node-' || substr(fingerprint,1,58)=?1 ON CONFLICT(fingerprint) DO UPDATE SET address=excluded.address WHERE address!=excluded.address",
            params![node_id, address.to_canonical().to_string()],
        );
        let _ = self.db.execute(
            "DELETE FROM let_back WHERE 'node-' || substr(fingerprint,1,58)=?1",
            [node_id],
        );
    }
    pub fn seen(&self, fingerprint: &str, _report: &Value) {
        if let Ok(fp) = self.db.query_row("SELECT fingerprint FROM machines WHERE 'node-' || substr(fingerprint,1,58)=?1 AND client IS NOT NULL", [fingerprint], |r| r.get::<_, String>(0)) {
            let _ = self.state(&fp, "Ready");
        }
        let _ = self.db.execute(
            "UPDATE machines SET last_seen=?2 WHERE client IS NOT NULL AND 'node-' || substr(fingerprint,1,58)=?1",
            params![fingerprint, crate::rollup::now()],
        );
    }
    fn expire_deliveries(&mut self) -> Result<()> {
        let expired = {
            let mut query = self
                .db
                .prepare("SELECT fingerprint,envelope FROM deliveries")
                .map_err(|_| ERROR)?;
            query
                .query_map([], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
                })
                .map_err(|_| ERROR)?
                .map(|row| {
                    let (fp, bytes) = row.map_err(|_| ERROR)?;
                    let envelope: veg_common::authz::adoption::Envelope =
                        serde_json::from_slice(&bytes).map_err(|_| ERROR)?;
                    Ok((fp, envelope.operation.expires <= now()))
                })
                .collect::<Result<Vec<_>>>()?
        };
        for (fp, expired) in expired {
            if expired {
                self.db
                    .execute("DELETE FROM deliveries WHERE fingerprint=?1", [&fp])
                    .map_err(|_| ERROR)?;
                if self
                    .list()?
                    .iter()
                    .any(|m| m.fingerprint == fp && m.state == "Delivering")
                {
                    self.state(&fp, "Awaiting approval")?;
                }
                if let Some(channel) = self.channels.get(&fp) {
                    channel.send_replace(None);
                }
            }
        }
        Ok(())
    }
    fn remember_discovery(&mut self, machine: &Machine) -> Result<()> {
        if self.joined(&machine.fingerprint)? {
            return Err(ERROR);
        }
        self.pending
            .retain(|_, batch| !batch.payloads.contains_key(&machine.fingerprint));
        self.db
            .execute(
                "DELETE FROM deliveries WHERE fingerprint=?1",
                [&machine.fingerprint],
            )
            .map_err(|_| ERROR)?;
        self.db.execute("INSERT INTO machines(fingerprint,record) VALUES(?1,?2) ON CONFLICT(fingerprint) DO UPDATE SET record=excluded.record", params![machine.fingerprint,serde_json::to_string(machine).map_err(|_| ERROR)?]).map_err(|_| ERROR)?;
        self.discover(machine)
    }
    /// Whether a machine joined. It can have its certificate long before it reports, and only the
    /// owner's passkey ends that.
    fn joined(&self, fingerprint: &str) -> Result<bool> {
        self.db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM machines WHERE fingerprint=?1 AND (client IS NOT NULL OR last_seen IS NOT NULL))",
                [fingerprint],
                |r| r.get(0),
            )
            .map_err(|_| ERROR)
    }
    /// Stop trusting a member. Every certificate it holds or could still obtain ends here.
    pub(crate) fn remove(&mut self, approval: &Operation) -> Result<()> {
        let (fingerprint, mut certificate) = self.member(&approval.node).ok_or(ERROR)?;
        if let Some((shown, _)) = self.picks_up(&fingerprint)? {
            certificate = shown; // It never had the newer one, so it asks with this one.
        }
        self.renewals.remove(&approval.node);
        self.asking.remove(&approval.node);
        self.disconnect(&fingerprint);
        let tx = self.db.transaction().map_err(|_| ERROR)?;
        spend(&tx, approval)?;
        tx.execute(
            "INSERT OR REPLACE INTO removed VALUES(?1,?2)",
            params![fingerprint, certificate],
        )
        .map_err(|_| ERROR)?;
        delete(&tx, &fingerprint)?;
        tx.commit().map_err(|_| ERROR)
    }
    fn disconnect(&mut self, fp: &str) {
        self.pending.retain(|_, b| !b.payloads.contains_key(fp));
        self.channels.remove(fp);
    }
    fn state(&self, fp: &str, state: &str) -> Result<()> {
        let record: String = self
            .db
            .query_row(
                "SELECT record FROM machines WHERE fingerprint=?1",
                [fp],
                |r| r.get(0),
            )
            .map_err(|_| ERROR)?;
        let mut machine: Machine = serde_json::from_str(&record).map_err(|_| ERROR)?;
        machine.state = state.into();
        if state == "Delivered" || state == "Awaiting approval" {
            self.db
                .execute("DELETE FROM deliveries WHERE fingerprint=?1", [fp])
                .map_err(|_| ERROR)?;
        }
        self.db
            .execute(
                "UPDATE machines SET record=?2 WHERE fingerprint=?1",
                params![fp, serde_json::to_string(&machine).map_err(|_| ERROR)?],
            )
            .map_err(|_| ERROR)?;
        if state == "Ready" {
            self.db
                .execute(
                    "UPDATE machines SET last_seen=?2 WHERE fingerprint=?1",
                    params![fp, crate::rollup::now()],
                )
                .map_err(|_| ERROR)?;
        }
        Ok(())
    }
}
/// An approval changes the list of machines once, together with the change itself.
fn spend(tx: &rusqlite::Transaction<'_>, approval: &Operation) -> Result<()> {
    tx.execute("INSERT INTO approved VALUES(?1)", [approval.id])
        .map_err(|_| "this approval was used already")?;
    Ok(())
}
/// Forget a machine and everything that would let it act as a member.
fn delete(tx: &rusqlite::Transaction<'_>, fp: &str) -> Result<()> {
    for table in ["deliveries", "adopted", "addresses", "let_back", "machines"] {
        tx.execute(&format!("DELETE FROM {table} WHERE fingerprint=?1"), [fp])
            .map_err(|_| ERROR)?;
    }
    Ok(())
}
fn now() -> u64 {
    u64::try_from(crate::rollup::now()).unwrap_or(0)
}
fn fail<T>(_: T) -> StatusCode {
    StatusCode::BAD_REQUEST
}
pub fn router(hub: Shared) -> Router {
    Router::new()
        .route("/owner/adoption", get(list))
        .route("/owner/adoption/discover", post(discover))
        .route("/owner/adoption/prepare", post(prepare))
        .route("/owner/adoption/deliver", post(deliver))
        .route("/owner/adoption/revoke", post(revoke))
        .route("/owner/adoption/credentials", get(credentials))
        .route("/owner/adoption/forget", post(forget))
        .layer(axum::extract::DefaultBodyLimit::max(1024 * 1024))
        .with_state(hub)
}
async fn list(State(hub): State<Shared>) -> std::result::Result<Json<Value>, StatusCode> {
    let mut h = hub.lock().map_err(fail)?;
    h.expire_deliveries().map_err(fail)?;
    Ok(Json(json!(h.list().map_err(fail)?)))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Discovery {
    fingerprint: String,
    address: std::net::SocketAddr,
}
async fn discover(
    State(hub): State<Shared>,
    Json(input): Json<Discovery>,
) -> std::result::Result<Json<Value>, StatusCode> {
    if !veg_common::install_config::fleet::valid_hex(&input.fingerprint, 32)
        || input.address.port() != 4761
        || !matches!(input.address.ip(),std::net::IpAddr::V4(ip) if ip.is_private() && !ip.is_loopback())
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let public_key = tokio::time::timeout(
        Duration::from_secs(5),
        fetch_key(input.address, &input.fingerprint),
    )
    .await
    .map_err(fail)?
    .map_err(fail)?;
    let machine = Machine {
        fingerprint: input.fingerprint,
        public_key,
        address: Some(input.address),
        state: "Discovered".into(),
        model: "Unknown (unverified discovery)".into(),
        disk_serial: "Unknown".into(),
        name: String::new(),
    };
    hub.lock()
        .map_err(fail)?
        .remember_discovery(&machine)
        .map_err(fail)?;
    Ok(Json(json!({"discovered":true})))
}
async fn fetch_key(address: std::net::SocketAddr, fingerprint: &str) -> Result<Vec<u8>> {
    let mut stream = tokio::net::TcpStream::connect(address)
        .await
        .map_err(|_| ERROR)?;
    write(&mut stream, &json!({"get_key":true})).await?;
    let response: Value = read(&mut stream).await?;
    let key: Vec<u8> = serde_json::from_value(response["node_key"].clone()).map_err(|_| ERROR)?;
    if key.len() != 32 || identity::digest_hex(&key) != fingerprint {
        return Err(ERROR);
    }
    Ok(key)
}
fn hostname(name: &str) -> Result<String> {
    let label = name
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    // Only the predefined display names may carry an emoji suffix.
    let vegetables = [
        "Carrot 🥕",
        "Corn 🌽",
        "Aubergine 🍆",
        "Broccoli 🥦",
        "Garlic 🧄",
        "Onion 🧅",
        "Potato 🥔",
        "Cucumber 🥒",
        "Leafy 🥬",
        "Tomato 🍅",
        "Mushroom 🍄",
        "Pea 🫛",
        "Pepper 🌶️",
        "Pumpkin 🎃",
    ];
    if (name.contains(char::is_whitespace) && !vegetables.contains(&name))
        || label.is_empty()
        || label.len() > 63
        || !label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || !label.as_bytes()[0].is_ascii_alphanumeric()
        || !label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
    {
        return Err(ERROR);
    }
    Ok(label)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    machines: BTreeMap<String, String>,
}
#[allow(clippy::too_many_lines)] // Keep batch validation and payload binding together.
async fn prepare(
    State(hub): State<Shared>,
    Json(selection): Json<Selection>,
) -> std::result::Result<Json<Value>, StatusCode> {
    let _owner_change = OWNER_CHANGES.lock().await;
    let current_owner = current_owner(&hub).await.map_err(fail)?;
    let (authority, missing) = {
        let h = hub.lock().map_err(fail)?;
        if selection.machines.is_empty() || selection.machines.len() > 64 || h.pending.len() >= 16 {
            return Err(StatusCode::BAD_REQUEST);
        }
        let machines = h.list().map_err(fail)?;
        let mut missing = Vec::new();
        for (fp, name) in &selection.machines {
            hostname(name).map_err(fail)?;
            let machine = machines
                .iter()
                .find(|m| {
                    &m.fingerprint == fp
                        && matches!(m.state.as_str(), "Discovered" | "Awaiting approval")
                })
                .ok_or(StatusCode::BAD_REQUEST)?;
            if machine.address.is_none() && !h.channels.contains_key(fp) {
                return Err(StatusCode::CONFLICT);
            }
            let saved: Option<Vec<u8>> =
                h.db.query_row(
                    "SELECT payload FROM machines WHERE fingerprint=?1",
                    [fp],
                    |r| r.get(0),
                )
                .map_err(fail)?;
            if saved.is_none() {
                missing.push(fp.clone());
            }
        }
        (h.issuer(), missing)
    };
    let mut issued_credentials = BTreeMap::new();
    for fp in missing {
        let issued = authority
            .clone()
            .mint_async(format!("node-{}", &fp[..58]))
            .await
            .map_err(fail)?;
        issued_credentials.insert(fp, issued);
    }
    let mut h = hub.lock().map_err(fail)?;
    h.config.owner = current_owner;
    h.expire_deliveries().map_err(fail)?;
    h.pending.retain(|_, b| b.operation.expires > now());
    if selection.machines.is_empty() || selection.machines.len() > 1024 || h.pending.len() >= 16 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let machines = h.list().map_err(fail)?;
    let mut labels = BTreeSet::new();
    for (fp, name) in &selection.machines {
        let label = hostname(name).map_err(fail)?;
        if !labels.insert(label.clone())
            || machines.iter().any(|m| {
                &m.fingerprint != fp
                    && !selection.machines.contains_key(&m.fingerprint)
                    && hostname(&m.name).ok().as_ref() == Some(&label)
            })
        {
            return Err(StatusCode::CONFLICT);
        }
    }
    let mut payloads = BTreeMap::new();
    for (fp, name) in &selection.machines {
        let machine = machines
            .iter()
            .find(|m| {
                &m.fingerprint == fp
                    && matches!(m.state.as_str(), "Discovered" | "Awaiting approval")
            })
            .ok_or(StatusCode::BAD_REQUEST)?;
        let label = hostname(name).map_err(fail)?;
        if machine.address.is_none() && !h.channels.contains_key(fp) {
            return Err(StatusCode::CONFLICT);
        }
        let saved: Option<Vec<u8>> =
            h.db.query_row(
                "SELECT payload FROM machines WHERE fingerprint=?1",
                [fp],
                |r| r.get(0),
            )
            .map_err(fail)?;
        let plaintext = if let Some(saved) = saved {
            let mut payload: Provisioning = serde_json::from_slice(&saved).map_err(fail)?;
            payload.hostname = Some(label.clone());
            Zeroizing::new(serde_json::to_vec(&payload).map_err(fail)?)
        } else {
            let mut issued = issued_credentials.remove(fp).ok_or(StatusCode::CONFLICT)?;
            issued["adoption_public_key"] = json!(machine.public_key);
            let payload = Provisioning {
                owner_username: h.config.owner_username.clone(),
                node_credential: issued,
                owner_ssh_keys: h.config.owner_ssh_keys.clone(),
                hostname: Some(label),
            };
            let plaintext = Zeroizing::new(serde_json::to_vec(&payload).map_err(fail)?);
            h.db.execute(
                "UPDATE machines SET payload=?2 WHERE fingerprint=?1",
                params![fp, plaintext.as_slice()],
            )
            .map_err(fail)?;
            plaintext
        };
        h.db.execute(
            "UPDATE machines SET payload=?2 WHERE fingerprint=?1",
            params![fp, plaintext.as_slice()],
        )
        .map_err(fail)?;
        payloads.insert(fp.clone(), plaintext);
        let mut named = machine.clone();
        named.name.clone_from(name);
        h.db.execute(
            "UPDATE machines SET record=?2 WHERE fingerprint=?1",
            params![fp, serde_json::to_string(&named).map_err(fail)?],
        )
        .map_err(fail)?;
    }
    let mut id = [0; 32];
    id.copy_from_slice(&identity::unhex(&identity::random_hex(32).map_err(fail)?).map_err(fail)?);
    let operation = Operation {
        kind: "adopt".into(),
        node: "batch".into(),
        target: "fleet".into(),
        parameters: payloads
            .iter()
            .map(|(fp, p)| (fp.clone(), identity::digest_hex(p)))
            .collect(),
        id,
        expires: now() + 300,
    };
    let mut envelope_sizes = BTreeMap::new();
    for (fp, payload) in &payloads {
        let machine = machines
            .iter()
            .find(|m| &m.fingerprint == fp)
            .ok_or(StatusCode::BAD_REQUEST)?;
        let envelope = seal(
            &machine.public_key,
            payload,
            h.config.owner.clone(),
            operation.clone(),
            json!({"size_reserve":"x".repeat(8192)}),
            None,
        )
        .map_err(fail)?;
        let size = serde_json::to_vec(&envelope).map_err(fail)?.len();
        envelope_sizes.insert(fp.clone(), size);
        if size > 192_000 {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let public_views: BTreeMap<_,_> = payloads.iter().map(|(fp, p)| {
        let payload: Provisioning = serde_json::from_slice(p).map_err(fail)?;
        let machine = machines.iter().find(|m| &m.fingerprint == fp).ok_or(StatusCode::BAD_REQUEST)?;
        let credential = payload.node_credential;
        Ok((fp.clone(), json!({"fingerprint":fp,"name":selection.machines[fp],"hostname":payload.hostname,"model":machine.model,"disk_serial":machine.disk_serial,"node_id":credential["node_id"],"ca":credential["ca"],"server":credential["server"],"client":credential["client"],"owner_ssh_keys":payload.owner_ssh_keys})))
    }).collect::<std::result::Result<_,StatusCode>>()?;
    let result = json!({"envelope_sizes":envelope_sizes,"operation":operation,"digest":identity::hex(&operation.digest()),"machines":public_views});
    h.pending.insert(
        identity::hex(&id),
        Batch {
            operation,
            payloads,
        },
    );
    Ok(Json(result))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    id: String,
    assertion: Value,
    codes: BTreeMap<String, String>,
}
#[allow(clippy::too_many_lines)] // Validate the complete batch before transport effects.
async fn deliver(
    State(hub): State<Shared>,
    Json(input): Json<Delivery>,
) -> std::result::Result<Json<Value>, StatusCode> {
    let _owner_change = OWNER_CHANGES.lock().await;
    let current_owner = current_owner(&hub).await.map_err(fail)?;
    let (work, mut results) = {
        let mut h = hub.lock().map_err(fail)?;
        h.config.owner = current_owner;
        let batch = h.pending.remove(&input.id).ok_or(StatusCode::BAD_REQUEST)?;
        if batch.operation.expires <= now() {
            return Err(StatusCode::BAD_REQUEST);
        }
        h.config
            .owner
            .check_adoption(&batch.operation, input.assertion.clone(), now())
            .map_err(fail)?;
        if batch.payloads.len() != batch.operation.parameters.len()
            || batch
                .payloads
                .iter()
                .any(|(fp, p)| batch.operation.parameters.get(fp) != Some(&identity::digest_hex(p)))
        {
            return Err(StatusCode::BAD_REQUEST);
        }
        let machines = h.list().map_err(fail)?;
        let mut work = Vec::new();
        let mut results = BTreeMap::new();
        let mut sealed = Vec::new();
        for (fp, payload) in &batch.payloads {
            let machine = machines
                .iter()
                .find(|m| &m.fingerprint == fp)
                .ok_or(StatusCode::BAD_REQUEST)?;
            let code = if machine.address.is_some() {
                Some(input.codes.get(fp).ok_or(StatusCode::BAD_REQUEST)?.as_str())
            } else {
                None
            };
            let envelope = seal(
                &machine.public_key,
                payload,
                h.config.owner.clone(),
                batch.operation.clone(),
                input.assertion.clone(),
                code,
            )
            .map_err(fail)?;
            let bytes = serde_json::to_vec(&envelope).map_err(fail)?;
            let limit = if machine.address.is_some() {
                262_144
            } else {
                192_000
            };
            if bytes.len() > limit {
                return Err(StatusCode::BAD_REQUEST);
            }
            let credential: Provisioning = serde_json::from_slice(payload).map_err(fail)?;
            // The name was free when this was prepared. Another machine may have it by now.
            if machines.iter().any(|m| {
                !batch.payloads.contains_key(&m.fingerprint)
                    && hostname(&m.name).ok() == credential.hostname
            }) {
                return Err(StatusCode::CONFLICT);
            }
            let certificate: Vec<u8> =
                serde_json::from_value(credential.node_credential["client"].clone())
                    .map_err(fail)?;
            sealed.push((fp.clone(), machine.address, envelope, bytes, certificate));
        }
        // Validate the complete batch before any certificate registration or delivery.
        for (fp, address, envelope, bytes, certificate) in sealed {
            // Register only the exact issued certificate; no authority is inferred from discovery.
            // Certificates from an earlier adoption end here.
            for table in ["adopted", "removed"] {
                h.db.execute(&format!("DELETE FROM {table} WHERE fingerprint=?1"), [&fp])
                    .map_err(fail)?;
            }
            h.db.execute(
                "UPDATE machines SET client=?2 WHERE fingerprint=?1",
                params![fp, certificate],
            )
            .map_err(fail)?;
            h.db.execute(
                "INSERT OR REPLACE INTO deliveries VALUES(?1,?2)",
                params![fp, bytes],
            )
            .map_err(fail)?;
            h.state(&fp, "Delivering").map_err(fail)?;
            if let Some(address) = address {
                work.push((address, envelope, fp.clone()));
            } else if let Some(channel) = h.channels.get(&fp) {
                channel.send_replace(Some(bytes));
                results.insert(fp, json!({"status":"waiting"}));
            }
        }
        (work, results)
    };
    for (address, envelope, fp) in work {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        // T1 commits and closes before writing OK, so after the full frame is sent a lost
        // reply means "unknown", never "failed": the node may already be adopted.
        let sent = std::sync::atomic::AtomicBool::new(false);
        let result = tokio::time::timeout(Duration::from_secs(5), async {
            let mut stream = tokio::net::TcpStream::connect(address)
                .await
                .map_err(fail)?;
            let bytes = serde_json::to_vec(&envelope).map_err(fail)?;
            if bytes.len() > 262_144 {
                return Err(StatusCode::BAD_REQUEST);
            }
            stream
                .write_all(&u32::try_from(bytes.len()).map_err(fail)?.to_be_bytes())
                .await
                .map_err(fail)?;
            stream.write_all(&bytes).await.map_err(fail)?;
            stream.flush().await.map_err(fail)?;
            sent.store(true, std::sync::atomic::Ordering::SeqCst);
            let mut response = [0; 3];
            stream.read_exact(&mut response).await.map_err(fail)?;
            if response != *b"OK\n" {
                return Err(StatusCode::CONFLICT);
            }
            Ok(())
        })
        .await;
        let sent = sent.load(std::sync::atomic::Ordering::SeqCst);
        let reason = match result {
            Ok(Ok(())) => None,
            Ok(Err(StatusCode::CONFLICT)) => Some("Machine rejected the delivery"),
            Ok(Err(_)) | Err(_) if sent => {
                // Stay Delivering with the issued client: telemetry or expiry settles it.
                results.insert(fp, json!({"status":"unknown"}));
                continue;
            }
            Ok(Err(_)) => Some("Could not connect to or exchange data with the machine"),
            Err(_) => Some("Delivery timed out"),
        };
        let h = hub.lock().map_err(fail)?;
        if let Some(reason) = reason {
            h.state(&fp, "Awaiting approval").map_err(fail)?;
            h.db.execute(
                "UPDATE machines SET client=NULL WHERE fingerprint=?1",
                [&fp],
            )
            .map_err(fail)?;
            results.insert(fp, json!({"status":"failed","reason":reason}));
        } else {
            h.state(&fp, "Delivered").map_err(fail)?;
            results.insert(fp, json!({"status":"delivered"}));
        }
    }
    Ok(Json(json!({"results":results})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revoke {
    credential_id: String,
}
async fn revoke(
    State(hub): State<Shared>,
    Json(input): Json<Revoke>,
) -> std::result::Result<Json<Value>, StatusCode> {
    let updated = hub
        .lock()
        .map_err(fail)?
        .db
        .execute(
            "UPDATE credentials SET revoked=1 WHERE id=?1",
            [input.credential_id],
        )
        .map_err(fail)?;
    if updated == 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Json(json!({"revoked":true})))
}

async fn credentials(State(hub): State<Shared>) -> std::result::Result<Json<Value>, StatusCode> {
    let h = hub.lock().map_err(fail)?;
    let mut query =
        h.db.prepare("SELECT id,expires,cap,used,revoked FROM credentials ORDER BY id")
            .map_err(fail)?;
    let rows = query.query_map([], |r| {
        let id: String = r.get(0)?;
        let cap: u32 = r.get(2)?;
        let used: u32 = r.get(3)?;
        Ok(json!({"id":id,"short_id":id.chars().take(12).collect::<String>(),"expires":r.get::<_,i64>(1)?,"cap":cap,"remaining":cap.saturating_sub(used),"revoked":r.get::<_,bool>(4)?}))
    }).map_err(fail)?.collect::<std::result::Result<Vec<_>,_>>().map_err(fail)?;
    Ok(Json(json!(rows)))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Forget {
    fingerprint: String,
}
async fn forget(
    State(hub): State<Shared>,
    Json(input): Json<Forget>,
) -> std::result::Result<Json<Value>, StatusCode> {
    let mut h = hub.lock().map_err(fail)?;
    let known = h.list().map_err(fail)?;
    if !known.iter().any(|m| m.fingerprint == input.fingerprint) {
        return Err(StatusCode::NOT_FOUND);
    }
    if h.joined(&input.fingerprint).map_err(fail)? {
        return Err(StatusCode::CONFLICT);
    }
    h.disconnect(&input.fingerprint);
    let tx = h.db.transaction().map_err(fail)?;
    delete(&tx, &input.fingerprint).map_err(fail)?;
    tx.commit().map_err(fail)?;
    Ok(Json(json!({"forgotten":true})))
}

pub async fn bootstrap(
    listener: tokio::net::TcpListener,
    acceptor: tokio_rustls::TlsAcceptor,
    hub: Shared,
) -> Result<()> {
    let permits = Arc::new(tokio::sync::Semaphore::new(32));
    loop {
        let permit = permits.clone().acquire_owned().await.map_err(|_| ERROR)?;
        let (socket, _) = listener.accept().await.map_err(|_| ERROR)?;
        let (acceptor, hub) = (acceptor.clone(), hub.clone());
        tokio::spawn(async move {
            let _permit = permit;
            let _ = tokio::time::timeout(Duration::from_mins(15), async {
                let mut stream =
                    tokio::time::timeout(Duration::from_secs(5), acceptor.accept(socket))
                        .await
                        .map_err(|_| ERROR)?
                        .map_err(|_| ERROR)?;
                let shown = stream.get_ref().1.peer_certificates();
                let shown = shown.and_then(|c| c.first()).map(|c| c.to_vec());
                match shown {
                    Some(certificate) => returning::answer(&mut stream, &hub, &certificate).await,
                    None => exchange(&mut stream, &hub).await,
                }
            })
            .await;
        });
    }
}
async fn read<T: serde::de::DeserializeOwned>(
    stream: &mut (impl tokio::io::AsyncRead + Unpin),
) -> Result<T> {
    use tokio::io::AsyncReadExt;
    let n = stream.read_u32().await.map_err(|_| ERROR)?;
    if n > 262_144 {
        return Err(ERROR);
    }
    let mut bytes = Zeroizing::new(vec![0; n as usize]);
    stream.read_exact(&mut bytes).await.map_err(|_| ERROR)?;
    serde_json::from_slice(&bytes).map_err(|_| ERROR)
}
async fn write(
    stream: &mut (impl tokio::io::AsyncWrite + Unpin),
    value: &impl Serialize,
) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    let bytes = Zeroizing::new(serde_json::to_vec(value).map_err(|_| ERROR)?);
    if bytes.len() > 262_144 {
        return Err(ERROR);
    }
    stream
        .write_u32(u32::try_from(bytes.len()).map_err(|_| ERROR)?)
        .await
        .map_err(|_| ERROR)?;
    stream.write_all(&bytes).await.map_err(|_| ERROR)?;
    stream.flush().await.map_err(|_| ERROR)
}
async fn exchange(
    stream: &mut tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    hub: &Shared,
) -> Result<()> {
    let (fp, binding, transcript, proof, receiver) = authenticate(stream, hub).await?;
    serve_waiting(stream, hub, &fp, &binding, &transcript, &proof, receiver).await
}
type Authenticated = (
    String,
    [u8; 32],
    Vec<u8>,
    Vec<u8>,
    tokio::sync::watch::Receiver<Option<Vec<u8>>>,
);
async fn authenticate(
    stream: &mut tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    hub: &Shared,
) -> Result<Authenticated> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Hello {
        version: u32,
        fleet_id: String,
        node_key: Vec<u8>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct JoinRequest {
        join_proof: Vec<u8>,
        model: String,
        disk_serial: String,
    }
    let hello: Hello = tokio::time::timeout(Duration::from_secs(5), read(stream))
        .await
        .map_err(|_| ERROR)??;
    let (binding, transcript, issuer) = {
        let h = hub.lock().map_err(|_| ERROR)?;
        if hello.version != 1 || hello.fleet_id != h.config.fleet_id || hello.node_key.len() != 32 {
            return Err(ERROR);
        }
        let tls = stream.get_ref().1;
        if tls.protocol_version() != Some(tokio_rustls::rustls::ProtocolVersion::TLSv1_3) {
            return Err(ERROR);
        }
        let binding = tls
            .export_keying_material(
                [0; 32],
                b"EXPORTER-VegetableOS-adoption-v1",
                Some(hello.fleet_id.as_bytes()),
            )
            .map_err(|_| ERROR)?;
        let transcript = fields(
            b"VegetableOS/hub-adoption/v1\0",
            &[hello.fleet_id.as_bytes(), &hello.node_key, &binding],
        );
        (binding, transcript, h.issuer())
    };
    let signature = issuer.sign_async(transcript.clone()).await?;
    write(stream, &json!({"signature":signature})).await?;
    let proof: JoinRequest = tokio::time::timeout(Duration::from_secs(5), read(stream))
        .await
        .map_err(|_| ERROR)??;
    let fp = identity::digest_hex(&hello.node_key);
    let receiver = {
        let mut h = hub.lock().map_err(|_| ERROR)?;
        h.join(
            &transcript,
            &proof.join_proof,
            &Machine {
                fingerprint: fp.clone(),
                public_key: hello.node_key,
                address: None,
                state: "Awaiting approval".into(),
                model: proof
                    .model
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(256)
                    .collect::<String>()
                    .trim()
                    .to_owned(),
                disk_serial: proof
                    .disk_serial
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(256)
                    .collect::<String>()
                    .trim()
                    .to_owned(),
                name: String::new(),
            },
            now(),
        )?;
        h.expire_deliveries()?;
        let saved =
            h.db.query_row(
                "SELECT envelope FROM deliveries WHERE fingerprint=?1",
                [&fp],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .ok();
        let (sender, receiver) = tokio::sync::watch::channel(saved);
        // Replacing the sender closes the superseded receiver, including during IO.
        h.channels.insert(fp.clone(), sender);
        receiver
    };
    Ok((fp, binding, transcript, proof.join_proof, receiver))
}
async fn serve_waiting(
    stream: &mut tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    hub: &Shared,
    fp: &str,
    binding: &[u8],
    transcript: &[u8],
    proof: &[u8],
    mut receiver: tokio::sync::watch::Receiver<Option<Vec<u8>>>,
) -> Result<()> {
    loop {
        // Revalidate revocation/expiry even on an existing or deduplicated channel.
        {
            let mut h = hub.lock().map_err(|_| ERROR)?;
            let machine = h
                .list()?
                .into_iter()
                .find(|m| m.fingerprint == fp)
                .ok_or(ERROR)?;
            h.join(transcript, proof, &machine, now())?;
            h.expire_deliveries()?;
        }
        let bytes = receiver.borrow_and_update().clone();
        if let Some(bytes) = bytes {
            let issuer = hub.lock().map_err(|_| ERROR)?.issuer();
            let signature = issuer
                .sign_async(fields(
                    b"VegetableOS/hub-provision/v1\0",
                    &[binding, &bytes],
                ))
                .await?;
            let io = async {
                write(stream,&json!({"type":"delivery","envelope":openssl::base64::encode_block(&bytes),"signature":signature})).await?;
                let ack: Value = read(stream).await?;
                if ack != json!({"type":"ack"}) {
                    return Err(ERROR);
                }
                hub.lock().map_err(|_| ERROR)?.state(fp, "Delivered")?;
                Ok(())
            };
            return tokio::select! { biased;
                _ = receiver.changed() => Err(ERROR),
                result = tokio::time::timeout(Duration::from_secs(45),io) => result.map_err(|_|ERROR)?,
            };
        }
        write(stream, &json!({"type":"heartbeat"})).await?;
        tokio::select! { biased;
            result=receiver.changed() => {result.map_err(|_|ERROR)?;},
            ()=tokio::time::sleep(Duration::from_secs(20)) => {},
        }
    }
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hub(<private>)")
    }
}

impl Drop for Delivery {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        for code in self.codes.values_mut() {
            code.zeroize();
        }
    }
}

mod returning;
pub(crate) use returning::let_back;
#[cfg(test)]
pub(crate) mod tests;

/// Discovery runs only on the operator-selected physical LAN interface. It
/// inserts untrusted candidates; comparison and the console MAC remain mandatory.
pub fn discovery(hub: &Shared) -> Result<mdns_sd::ServiceDaemon> {
    let interface = hub.lock().map_err(|_| ERROR)?.config.interface.clone();
    if interface.is_empty()
        || interface == "lo"
        || interface.contains('/')
        || !Path::new("/sys/class/net").join(&interface).exists()
        || Path::new("/sys/class/net")
            .join(&interface)
            .join("bridge")
            .exists()
    {
        return Err(ERROR);
    }
    let daemon = mdns_sd::ServiceDaemon::new().map_err(|_| ERROR)?;
    daemon
        .disable_interface(mdns_sd::IfKind::All)
        .map_err(|_| ERROR)?;
    daemon.enable_interface(&interface).map_err(|_| ERROR)?;
    let events = daemon.browse("_veg._tcp.local.").map_err(|_| ERROR)?;
    let hub = hub.clone();
    std::thread::spawn(move || {
        while let Ok(event) = events.recv() {
            if let mdns_sd::ServiceEvent::ServiceResolved(info) = event {
                if info.get_property_val_str("role") != Some("discovered")
                    || info.get_port() != 4761
                {
                    continue;
                }
                let Some(key) = info
                    .get_property_val_str("key")
                    .and_then(|k| identity::unhex(k).ok())
                else {
                    continue;
                };
                if key.len() != 32 {
                    continue;
                }
                let fp = identity::digest_hex(&key);
                if info.get_property_val_str("fingerprint") != Some(fp.as_str()) {
                    continue;
                }
                let Some(ip) = info
                    .get_addresses()
                    .iter()
                    .map(mdns_sd::ScopedIp::to_ip_addr)
                    .find(|ip| matches!(ip,std::net::IpAddr::V4(v) if v.is_private()))
                else {
                    continue;
                };
                let machine = Machine {
                    fingerprint: fp,
                    public_key: key.to_vec(),
                    address: Some(std::net::SocketAddr::new(ip, 4761)),
                    state: "Discovered".into(),
                    model: "Unknown (unverified discovery)".into(),
                    disk_serial: "Unknown".into(),
                    name: String::new(),
                };
                if let Ok(mut h) = hub.lock() {
                    let _ = h.discover(&machine);
                }
            }
        }
    });
    Ok(daemon)
}
impl Drop for Config {
    fn drop(&mut self) {
        #[cfg(test)]
        use zeroize::Zeroize;
        #[cfg(test)]
        self.identity_key.zeroize();
    }
}
