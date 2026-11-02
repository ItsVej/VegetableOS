//! Node-local owner authorization. Callers supply the expected operation, never
//! an operation selected by the relay. First registration requires either the
//! trusted console or the node-verified single-use media bootstrap authority.
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use webauthn_rs_core::{
    WebauthnCore,
    proto::{
        AuthenticationState, COSEAlgorithm, CreationChallengeResponse, Credential,
        PublicKeyCredential, RegisterPublicKeyCredential, RegistrationState,
        UserVerificationPolicy,
    },
};

pub mod adoption;

pub const DEFAULT_TTL: u64 = 300;
pub const MAX_TTL: u64 = 900;
const OWNER_HANDLE: &[u8] = b"VegetableOS fleet owner v1";

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// v1 encoding: domain bytes, then length-prefixed UTF-8 fields (u64 BE),
/// ordered parameters (count + key/value fields), raw 32-byte id, u64 BE expiry.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Operation {
    pub kind: String,
    pub node: String,
    pub target: String,
    pub parameters: BTreeMap<String, String>,
    pub id: [u8; 32],
    pub expires: u64,
}
impl Operation {
    #[must_use]
    pub fn digest(&self) -> [u8; 32] {
        fn field(bytes: &mut Vec<u8>, value: &str) {
            bytes.extend_from_slice(&(value.len() as u64).to_be_bytes());
            bytes.extend_from_slice(value.as_bytes());
        }
        let mut bytes = b"VegetableOS/owner-approval/v1\0".to_vec();
        for s in [&self.kind, &self.node, &self.target] {
            field(&mut bytes, s);
        }
        bytes.extend_from_slice(&(self.parameters.len() as u64).to_be_bytes());
        for (k, v) in &self.parameters {
            field(&mut bytes, k);
            field(&mut bytes, v);
        }
        bytes.extend_from_slice(&self.id);
        bytes.extend_from_slice(&self.expires.to_be_bytes());
        {
            let mut digest = [0; 32];
            digest.copy_from_slice(ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref());
            digest
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Owner {
    rp: String,
    origin: String,
    credential: Credential,
}
impl Owner {
    /// Export the standard numeric-label COSE public key used by install media.
    /// # Errors
    /// Only the supported WebAuthn ES256 and Ed25519 algorithms are accepted.
    pub fn media_pin(&self) -> Result<crate::install_config::fleet::OwnerPin> {
        Ok(crate::install_config::fleet::OwnerPin {
            cose_key: crate::identity::hex(&serde_cbor_2::to_vec(&self.cose_key()?)?),
            rp_id: self.rp.clone(),
            origin: self.origin.clone(),
        })
    }
    fn cose_key(&self) -> Result<serde_cbor_2::Value> {
        use serde_cbor_2::Value::{Bytes as B, Integer as I, Map};
        use webauthn_rs_core::proto::{COSEKeyType, ECDSACurve};
        let fields = match (&self.credential.cred.type_, &self.credential.cred.key) {
            (COSEAlgorithm::ES256, COSEKeyType::EC_EC2(k)) if k.curve == ECDSACurve::SECP256R1 => {
                vec![
                    (I(1), I(2)),
                    (I(3), I(-7)),
                    (I(-1), I(1)),
                    (I(-2), B(k.x.to_vec())),
                    (I(-3), B(k.y.to_vec())),
                ]
            }
            (COSEAlgorithm::EDDSA, COSEKeyType::EC_OKP(k)) => vec![
                (I(1), I(1)),
                (I(3), I(-8)),
                (I(-1), I(6)),
                (I(-2), B(k.x.to_vec())),
            ],
            _ => return Err("unsupported adoption owner key".into()),
        };
        Ok(Map(fields.into_iter().collect()))
    }
    /// Compare the media's COSE pin using the credential library's COSE encoding.
    /// # Errors
    /// Rejects a different key, RP ID or origin, including malformed pins.
    pub fn matches_media(&self, pin: &crate::install_config::fleet::OwnerPin) -> Result<()> {
        pin.validate()?;
        let pinned: serde_cbor_2::Value =
            serde_cbor_2::from_slice(&crate::identity::unhex(&pin.cose_key)?)?;
        if self.cose_key()? != pinned || self.rp != pin.rp_id || self.origin != pin.origin {
            return Err("owner media pin mismatch".into());
        }
        Ok(())
    }
}
fn core(rp: &str, origin: &str) -> Result<WebauthnCore> {
    let url = url::Url::parse(origin)?;
    if url.scheme() != "https"
        || url.host_str() != Some(rp)
        || url.origin().ascii_serialization() != origin
    {
        return Err("RP must equal exact HTTPS PWA hostname; origin must be canonical".into());
    }
    Ok(WebauthnCore::new_unsafe_experts_only(
        "VegetableOS",
        rp,
        vec![url],
        Duration::from_secs(120),
        Some(false),
        Some(false),
    ))
}
fn exact_client(data: &[u8], origin: &str) -> Result<()> {
    // The library parses URLs; enforce byte-exact origin in addition.
    #[derive(Deserialize)]
    struct Client {
        origin: String,
        #[serde(default, rename = "crossOrigin")]
        cross_origin: bool,
        #[serde(rename = "topOrigin")]
        top_origin: Option<String>,
    }
    let client: Client = serde_json::from_slice(data)?;
    if client.origin != origin || client.cross_origin || client.top_origin.is_some() {
        return Err("origin mismatch".into());
    }
    Ok(())
}
fn owner(tx: &Transaction<'_>) -> Result<Owner> {
    let data: String = tx.query_row("SELECT value FROM owner WHERE id=1", [], |r| r.get(0))?;
    Ok(serde_json::from_str(&data)?)
}
fn verify(
    tx: &Transaction<'_>,
    op: &Operation,
    assertion: &PublicKeyCredential,
    now: u64,
) -> Result<()> {
    if now >= op.expires || op.expires > now.saturating_add(MAX_TTL) {
        return Err("approval expired".into());
    }
    let consumed: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM consumed WHERE id=?1)",
        [op.id.as_slice()],
        |r| r.get(0),
    )?;
    if consumed {
        return Err("approval already consumed".into());
    }
    let pending: String = tx.query_row(
        "SELECT value FROM pending WHERE id=?1",
        [op.id.as_slice()],
        |r| r.get(0),
    )?;
    if serde_json::from_str::<Operation>(&pending)? != *op {
        return Err("pending operation mismatch".into());
    }
    let mut pinned = owner(tx)?;
    exact_client(assertion.response.client_data_json.as_ref(), &pinned.origin)?;
    // Core 0.5.5's pinned serde layout is the narrow adapter for
    // an externally computed challenge; high-level APIs generate random ones.
    let state: AuthenticationState = serde_json::from_value(serde_json::json!({
        "credentials": [pinned.credential], "policy": "required",
        "challenge": op.digest().to_vec(), "appid": null,
        "allow_backup_eligible_upgrade": false
    }))?;
    let result = core(&pinned.rp, &pinned.origin)?.authenticate_credential(assertion, &state)?;
    pinned.credential.counter = result.counter();
    pinned.credential.backup_state = result.backup_state();
    tx.execute("DELETE FROM pending WHERE id=?1", [op.id.as_slice()])?;
    tx.execute("INSERT INTO consumed(id) VALUES (?1)", [op.id.as_slice()])?;
    tx.execute(
        "UPDATE owner SET value=?1 WHERE id=1",
        [serde_json::to_string(&pinned)?],
    )?;
    Ok(())
}

/// SQLite FULL synchronous transactions serialize replay/counter checks across
/// processes. Keep this directory on the host, outside snapshot/restore scope.
#[derive(Debug)]
pub struct Store {
    db: Connection,
    node: String,
}
impl Store {
    /// The caller must supply a trusted, local state directory and node identity.
    /// # Errors
    /// Rejects invalid input, failed verification, unsafe state or storage errors.
    pub fn open(dir: &Path, node: &str) -> Result<Self> {
        if !dir.exists() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
        }
        let meta = fs::symlink_metadata(dir)?;
        if !meta.is_dir()
            || meta.mode() & 0o777 != 0o700
            || meta.uid() != rustix::process::geteuid().as_raw()
        {
            return Err("authorization directory must be private".into());
        }
        let path = dir.join("owner.sqlite3");
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(i32::try_from(rustix::fs::OFlags::NOFOLLOW.bits())?)
            .open(&path)?;
        if !file.metadata()?.is_file()
            || file.metadata()?.permissions().mode() & 0o777 != 0o600
            || file.metadata()?.uid() != rustix::process::geteuid().as_raw()
        {
            return Err("owner store must be mode 0600".into());
        }
        let db = Connection::open(&path)?;
        let after = fs::symlink_metadata(&path)?;
        let before = file.metadata()?;
        if !after.is_file() || after.dev() != before.dev() || after.ino() != before.ino() {
            return Err("owner store changed during open".into());
        }
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch("PRAGMA synchronous=FULL; PRAGMA journal_mode=DELETE;
            CREATE TABLE IF NOT EXISTS bootstrap_attempts(id INTEGER PRIMARY KEY CHECK(id=1), attempts INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS bootstrap_registration(id INTEGER PRIMARY KEY CHECK(id=1));
            CREATE TABLE IF NOT EXISTS owner(id INTEGER PRIMARY KEY CHECK(id=1), value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS pending(id BLOB PRIMARY KEY NOT NULL, value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS consumed(id BLOB PRIMARY KEY NOT NULL);
            CREATE TABLE IF NOT EXISTS registration(id INTEGER PRIMARY KEY CHECK(id=1), value TEXT NOT NULL, expires INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS adoption_receipt(id INTEGER PRIMARY KEY CHECK(id=1), payload BLOB NOT NULL);")?;
        fs::File::open(dir)?.sync_all()?;
        Ok(Self {
            db,
            node: node.into(),
        })
    }
    /// Open a separate sign-in counter store using a root-published public pin.
    /// # Errors
    /// Refuses unsafe copies and storage errors. This store has no node pending operations.
    pub fn open_sign_in(dir: &Path, copy: &Path) -> Result<Self> {
        let meta = fs::symlink_metadata(copy)?;
        if !meta.is_file() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err("unsafe sign-in owner copy".into());
        }
        let pin: Owner = serde_json::from_slice(&fs::read(copy)?)?;
        let mut store = Self::open(dir, "hub-sign-in")?;
        store.sync_sign_in_owner(&pin)?;
        Ok(store)
    }
    fn sync_sign_in_owner(&mut self, pin: &Owner) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // The root copy is authoritative on every ceremony. Preserve this store's
        // counter only while key, credential ID, RP and origin are unchanged.
        let identity = |p: &Owner| -> Result<serde_json::Value> {
            let mut v = serde_json::to_value(p)?;
            if let Some(c) = v["credential"].as_object_mut() {
                c.remove("counter");
                c.remove("backup_state");
            }
            Ok(v)
        };
        let same = owner(&tx).is_ok_and(|old| identity(&old).ok() == identity(pin).ok());
        if !same {
            tx.execute(
                "INSERT OR REPLACE INTO owner(id,value) VALUES(1,?1)",
                [serde_json::to_string(&pin)?],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    /// Build sign-in options using a distinct 48-byte challenge, never an operation digest.
    /// # Errors
    /// Rejects missing pins, RP/origin mismatches and invalid challenge sizes.
    pub fn sign_in_options(
        &self,
        rp: &str,
        origin: &str,
        challenge: &[u8],
    ) -> Result<serde_json::Value> {
        let pin = self.export_owner()?;
        if pin.rp != rp || pin.origin != origin || challenge.len() != 48 {
            return Err("sign-in RP, origin or challenge mismatch".into());
        }
        Ok(serde_json::json!({"publicKey": {
            "challenge": webauthn_rs_core::proto::Base64UrlSafeData::from(challenge.to_vec()),
            "rpId": rp, "userVerification": "required", "timeout": 120_000,
            "allowCredentials": [{"type":"public-key", "id":pin.credential.cred_id}]
        }}))
    }
    /// Verify sign-in only. This cannot consume or create any pending operation.
    /// # Errors
    /// Rejects invalid assertions, RP/origin mismatches and operation-sized challenges.
    pub fn verify_sign_in(
        &mut self,
        rp: &str,
        origin: &str,
        challenge: &[u8],
        assertion: serde_json::Value,
    ) -> Result<()> {
        self.sign_in_options(rp, origin, challenge)?;
        let assertion: PublicKeyCredential = serde_json::from_value(assertion)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut pin = owner(&tx)?;
        exact_client(assertion.response.client_data_json.as_ref(), origin)?;
        let state: AuthenticationState = serde_json::from_value(serde_json::json!({
            "credentials":[pin.credential], "policy":"required", "challenge":challenge,
            "appid":null, "allow_backup_eligible_upgrade":false
        }))?;
        let result = core(rp, origin)?.authenticate_credential(&assertion, &state)?;
        pin.credential.counter = result.counter();
        pin.credential.backup_state = result.backup_state();
        tx.execute(
            "UPDATE owner SET value=?1 WHERE id=1",
            [serde_json::to_string(&pin)?],
        )?;
        tx.commit()?;
        Ok(())
    }
    /// Issue a durable, bounded pending action using a node-generated random id.
    /// # Errors
    /// Rejects invalid TTLs and storage/entropy failures.
    pub fn issue(
        &mut self,
        kind: &str,
        target: &str,
        parameters: BTreeMap<String, String>,
        ttl: u64,
    ) -> Result<Operation> {
        self.issue_at(kind, target, parameters, ttl, now()?)
    }
    fn issue_at(
        &mut self,
        kind: &str,
        target: &str,
        parameters: BTreeMap<String, String>,
        ttl: u64,
        time: u64,
    ) -> Result<Operation> {
        use ring::rand::SecureRandom;
        if ttl == 0 || ttl > MAX_TTL {
            return Err("invalid operation TTL".into());
        }
        let mut id = [0; 32];
        ring::rand::SystemRandom::new()
            .fill(&mut id)
            .map_err(|_| "entropy unavailable")?;
        let op = Operation {
            kind: kind.into(),
            node: self.node.clone(),
            target: target.into(),
            parameters,
            id,
            expires: time.checked_add(ttl).ok_or("expiry overflow")?,
        };
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM pending WHERE json_extract(value, '$.expires') <= ?1",
            [i64::try_from(time)?],
        )?;
        tx.execute(
            "INSERT INTO pending VALUES (?1,?2)",
            params![op.id.as_slice(), serde_json::to_string(&op)?],
        )?;
        tx.commit()?;
        Ok(op)
    }
    /// Issue one update selection for independent verification on every member.
    /// # Errors
    /// Invalid selections or storage failures.
    pub fn issue_update(&mut self, parameters: BTreeMap<String, String>) -> Result<Operation> {
        let mut op = self.issue("os-update", "fleet", parameters, MAX_TTL)?;
        op.node = "batch".into();
        self.db.execute(
            "UPDATE pending SET value=?1 WHERE id=?2",
            params![serde_json::to_string(&op)?, op.id.as_slice()],
        )?;
        Ok(op)
    }
    /// Verify a batch update using this node's owner pin and durable replay store.
    /// The caller must reconstruct release parameters from its verified manifest.
    /// # Errors
    /// Wrong selection, expiry, signature, replay or storage failure.
    pub fn consume_update(
        &mut self,
        op: &Operation,
        assertion: &PublicKeyCredential,
    ) -> Result<()> {
        self.consume_update_at(op, assertion, now)
    }
    fn consume_update_at(
        &mut self,
        op: &Operation,
        assertion: &PublicKeyCredential,
        time: impl FnOnce() -> Result<u64>,
    ) -> Result<()> {
        let nodes: Vec<String> =
            serde_json::from_str(op.parameters.get("nodes").ok_or("missing nodes")?)?;
        if op.kind != "os-update"
            || op.node != "batch"
            || op.target != "fleet"
            || !nodes.contains(&self.node)
            || nodes.is_empty()
            || nodes.len() > 64
            || nodes.windows(2).any(|w| w[0] >= w[1])
        {
            return Err("invalid update selection".into());
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT OR IGNORE INTO pending VALUES (?1,?2)",
            params![op.id.as_slice(), serde_json::to_string(op)?],
        )?;
        verify(&tx, op, assertion, time()?)?;
        tx.commit()?;
        Ok(())
    }
    /// Whether this node already has a pinned owner.
    /// # Errors
    /// Fails on storage errors.
    pub fn has_owner(&self) -> Result<bool> {
        Ok(self
            .db
            .query_row("SELECT EXISTS(SELECT 1 FROM owner)", [], |r| r.get(0))?)
    }
    /// Export the public pin for other nodes in this fleet.
    /// # Errors
    /// Fails if no owner is pinned.
    pub fn export_owner(&self) -> Result<Owner> {
        let s: String = self
            .db
            .query_row("SELECT value FROM owner WHERE id=1", [], |r| r.get(0))?;
        Ok(serde_json::from_str(&s)?)
    }
    /// Trusted local bootstrap only: never replace an existing pin.
    /// # Errors
    /// Rejects an invalid pin or an already bootstrapped store.
    pub fn pin_owner(&mut self, pin: &Owner) -> Result<()> {
        core(&pin.rp, &pin.origin)?;
        if pin.credential.cred_id.is_empty() {
            return Err("empty credential id".into());
        }
        self.db.execute(
            "INSERT INTO owner VALUES (1,?1)",
            [serde_json::to_string(pin)?],
        )?;
        Ok(())
    }
    /// Host-only provisioning retained atomically with the verified owner pin.
    /// # Errors
    /// Storage errors fail closed; no receipt exists before committed adoption.
    pub fn adoption_receipt(&self) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>> {
        let value: Option<Vec<u8>> = self
            .db
            .query_row("SELECT payload FROM adoption_receipt WHERE id=1", [], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(value.map(zeroize::Zeroizing::new))
    }
    /// Atomically bootstrap adoption and consume its batch operation. The caller
    /// reconstructs the complete selected set before invoking this method.
    /// # Errors
    /// Rejects replacement, replay, expiry and invalid owner assertions.
    pub fn adopt(
        &mut self,
        pin: &Owner,
        operation: &Operation,
        assertion: serde_json::Value,
        receipt: &[u8],
        time: u64,
    ) -> Result<()> {
        core(&pin.rp, &pin.origin)?;
        pin.cose_key()?;
        if operation.kind != "adopt" || operation.node != "batch" || operation.target != "fleet" {
            return Err("invalid adoption operation".into());
        }
        let assertion: PublicKeyCredential = serde_json::from_value(assertion)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO owner VALUES (1,?1)",
            [serde_json::to_string(pin)?],
        )?;
        tx.execute(
            "INSERT INTO pending VALUES (?1,?2)",
            params![operation.id.as_slice(), serde_json::to_string(operation)?],
        )?;
        verify(&tx, operation, &assertion, time)?;
        tx.execute("INSERT INTO adoption_receipt VALUES (1,?1)", [receipt])?;
        tx.commit()?;
        Ok(())
    }
    /// Local operator only. Registration state stays on the node, expires in 120s.
    /// # Errors
    /// Rejects invalid input, failed verification, unsafe state or storage errors.
    pub fn registration_start(
        &mut self,
        rp: &str,
        origin: &str,
    ) -> Result<CreationChallengeResponse> {
        Self::registration_start_on(&self.db, rp, origin)
    }
    fn registration_start_on(
        db: &Connection,
        rp: &str,
        origin: &str,
    ) -> Result<CreationChallengeResponse> {
        let engine = core(rp, origin)?;
        let builder = engine
            .new_challenge_register_builder(OWNER_HANDLE, "owner", "Owner")?
            .exclude_credentials(
                db.query_row("SELECT value FROM owner WHERE id=1", [], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?
                .map(|s| serde_json::from_str::<Owner>(&s))
                .transpose()?
                .map(|o| vec![o.credential.cred_id]),
            )
            .user_verification_policy(UserVerificationPolicy::Required)
            .credential_algorithms(vec![COSEAlgorithm::ES256, COSEAlgorithm::EDDSA]);
        let (challenge, state) = engine.generate_challenge_register(builder)?;
        db.execute(
            "INSERT OR REPLACE INTO registration VALUES (1,?1,?2)",
            params![
                serde_json::to_string(&(rp, origin, state))?,
                i64::try_from(now()? + 120)?
            ],
        )?;
        Ok(challenge)
    }
    /// Media-authorized first registration; attempts persist until console recovery.
    /// # Errors
    /// Refuses existing owners, expired codes, replay and more than five attempts.
    pub fn bootstrap_start(
        &mut self,
        config: &crate::bootstrap::Bootstrap,
        code: &str,
        rp: &str,
        origin: &str,
    ) -> Result<CreationChallengeResponse> {
        // Malformed input never consumes an attempt.
        let hash = crate::bootstrap::hash(code)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let owner: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM owner)", [], |r| r.get(0))?;
        if owner || now()? >= config.expires {
            return Err("bootstrap unavailable; use the root-console fallback".into());
        }
        tx.execute("INSERT OR IGNORE INTO bootstrap_attempts VALUES(1,0)", [])?;
        let attempts: u32 = tx.query_row(
            "SELECT attempts FROM bootstrap_attempts WHERE id=1",
            [],
            |r| r.get(0),
        )?;
        if attempts >= 5 {
            return Err("bootstrap locked; use root-console recovery".into());
        }
        let key =
            ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"VegetableOS/bootstrap-compare/v1");
        let expected = ring::hmac::sign(&key, &config.hash);
        if ring::hmac::verify(&key, &hash, expected.as_ref()).is_err() {
            tx.execute(
                "UPDATE bootstrap_attempts SET attempts=attempts+1 WHERE id=1",
                [],
            )?;
            tx.commit()?;
            return Err("bootstrap refused".into());
        }
        // The code authorizes replacement: only the latest ceremony can finish.
        let options = Self::registration_start_on(&tx, rp, origin)?;
        tx.execute(
            "INSERT OR REPLACE INTO bootstrap_registration VALUES(1)",
            [],
        )?;
        tx.commit()?;
        Ok(options)
    }
    /// Remaining lifetime attempts, including those made before a restart.
    /// # Errors
    /// Reports storage failures.
    pub fn bootstrap_attempts_left(&self) -> Result<u32> {
        let attempts: u32 = self
            .db
            .query_row(
                "SELECT attempts FROM bootstrap_attempts WHERE id=1",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        Ok(5_u32.saturating_sub(attempts))
    }
    /// Complete only the media-authorized ceremony; pin insertion is atomic.
    /// # Errors
    /// Refuses missing ceremonies, existing owners and invalid WebAuthn responses.
    pub fn bootstrap_finish(&mut self, response: &RegisterPublicKeyCredential) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM owner)", [], |r| r.get(0))?;
        let authorized: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM bootstrap_registration)",
            [],
            |r| r.get(0),
        )?;
        if exists || !authorized {
            return Err("bootstrap unavailable".into());
        }
        let pin = candidate(&tx, response)?;
        tx.execute("INSERT INTO owner VALUES(1,?1)", [pin])?;
        tx.execute("DELETE FROM registration", [])?;
        tx.execute("DELETE FROM bootstrap_registration", [])?;
        tx.commit()?;
        Ok(())
    }
    /// Compute the candidate rotation operation locally for owner display/signing.
    /// # Errors
    /// Rejects invalid registration responses and storage errors.
    pub fn rotation_operation(
        &mut self,
        response: &RegisterPublicKeyCredential,
    ) -> Result<Operation> {
        let tx = self.db.transaction()?;
        let candidate = candidate(&tx, response)?;
        drop(tx);
        self.issue(
            "rotate-owner",
            "owner",
            rotation_parameters(&candidate)?,
            DEFAULT_TTL,
        )
    }
    /// Initial pin is trusted local bootstrap. Later registrations require the
    /// old key's assertion over rotate-owner / owner with parameter credential
    /// equal to SHA256(serialized candidate Owner), encoded as lowercase hex.
    /// # Errors
    /// Rejects invalid input, failed verification, unsafe state or storage errors.
    pub fn registration_finish(
        &mut self,
        response: &RegisterPublicKeyCredential,
        rotation: Option<(&Operation, &PublicKeyCredential)>,
    ) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let candidate = candidate(&tx, response)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM owner)", [], |r| r.get(0))?;
        if exists {
            let (op, assertion) = rotation.ok_or("rotation requires pinned key approval")?;
            if op.node != self.node
                || op.kind != "rotate-owner"
                || op.target != "owner"
                || op.parameters != rotation_parameters(&candidate)?
            {
                return Err("rotation operation mismatch".into());
            }
            verify(&tx, op, assertion, now()?)?;
        }
        tx.execute("INSERT OR REPLACE INTO owner VALUES (1,?1)", [candidate])?;
        tx.execute("DELETE FROM registration", [])?;
        tx.commit()?;
        Ok(())
    }
    /// Commit consumption BEFORE calling the action. Failure/crash burns the id.
    /// `expected` must be constructed by the target node from its actual action.
    /// # Errors
    /// Rejects invalid input, failed verification, unsafe state or storage errors.
    pub fn consume(&mut self, expected: &Operation, assertion: &PublicKeyCredential) -> Result<()> {
        self.consume_with_clock(expected, assertion, now)
    }
    /// Validate current node state after the replay check, before consuming approval.
    /// # Errors
    /// Rejects replay, state drift, invalid assertions and storage failures.
    pub fn consume_checked(
        &mut self,
        expected: &Operation,
        assertion: &PublicKeyCredential,
        validate: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if expected.node != self.node {
            return Err("destination node mismatch".into());
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let consumed: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM consumed WHERE id=?1)",
            [expected.id.as_slice()],
            |r| r.get(0),
        )?;
        if consumed {
            return Err("approval already consumed".into());
        }
        validate()?;
        verify(&tx, expected, assertion, now()?)?;
        tx.commit()?;
        Ok(())
    }
    #[cfg(test)]
    fn consume_at(
        &mut self,
        expected: &Operation,
        assertion: &PublicKeyCredential,
        time: u64,
    ) -> Result<()> {
        self.consume_with_clock(expected, assertion, || Ok(time))
    }
    fn consume_with_clock(
        &mut self,
        expected: &Operation,
        assertion: &PublicKeyCredential,
        clock: impl FnOnce() -> Result<u64>,
    ) -> Result<()> {
        if expected.node != self.node {
            return Err("destination node mismatch".into());
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        verify(&tx, expected, assertion, clock()?)?;
        tx.commit()?;
        Ok(())
    }
}
fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}
#[cfg(test)]
mod tests;

fn candidate(tx: &Transaction<'_>, response: &RegisterPublicKeyCredential) -> Result<String> {
    let (data, expiry): (String, i64) = tx.query_row(
        "SELECT value,expires FROM registration WHERE id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if i64::try_from(now()?)? >= expiry {
        return Err("registration expired".into());
    }
    let (rp, origin, state): (String, String, RegistrationState) = serde_json::from_str(&data)?;
    exact_client(response.response.client_data_json.as_ref(), &origin)?;
    let credential = core(&rp, &origin)?.register_credential(response, &state, None)?;
    Ok(serde_json::to_string(&Owner {
        rp,
        origin,
        credential,
    })?)
}

#[cfg(test)]
fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|b| {
            [
                char::from(HEX[usize::from(b >> 4)]),
                char::from(HEX[usize::from(b & 15)]),
            ]
        })
        .collect()
}

fn rotation_parameters(candidate: &str) -> Result<BTreeMap<String, String>> {
    let owner: Owner = serde_json::from_str(candidate)?;
    Ok(BTreeMap::from([
        (
            "credential".into(),
            crate::identity::digest_hex(candidate.as_bytes()),
        ),
        ("rp_id".into(), owner.rp),
        ("origin".into(), owner.origin),
    ]))
}

impl Owner {
    /// Defense in depth for a relay before registering an issued certificate.
    /// This check grants no node authority: every node must still call adopt.
    /// The relay's pending batch supplies replay protection; no receipt persists.
    /// # Errors
    /// Rejects an invalid, expired, wrong-origin or wrong-key assertion.
    pub fn check_adoption(
        &self,
        operation: &Operation,
        assertion: serde_json::Value,
        time: u64,
    ) -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch("CREATE TABLE owner(id INTEGER PRIMARY KEY,value TEXT); CREATE TABLE pending(id BLOB PRIMARY KEY,value TEXT); CREATE TABLE consumed(id BLOB PRIMARY KEY); CREATE TABLE adoption_receipt(id INTEGER PRIMARY KEY,payload BLOB);")?;
        let mut store = Store {
            db,
            node: "batch".into(),
        };
        store.adopt(self, operation, assertion, &[], time)
    }
}
