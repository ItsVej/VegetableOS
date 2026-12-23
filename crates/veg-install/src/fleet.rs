//! Private Phase 1 handoff. The shared join secret is never an approval.
use serde::{Deserialize, Serialize};
use std::path::Path;
use veg_common::recovery::Restore;
use veg_common::{
    identity,
    install_config::{
        InstallConfig, Role, Secret,
        fleet::{Claim, FleetConfig, JoinCredential, OwnerPin},
    },
};
use zeroize::Zeroizing;

pub const RECOVERY: &str = "this stick was already used to set up the hub on this PC
What to do: if the hub works, remove the stick and start this PC without it. To install it again, run `veg iso personalize` on your own computer and start this PC from the new stick. If this stick was to bring back an earlier hub, run `veg recover stick` again instead, with --wipe-disk and this disk's serial: your other PCs still keep the copy, and they would not trust a new hub.";
pub const DUPLICATE_UUID: &str = "this PC has the same firmware UUID as the hub this stick set up
What to do: if the hub install failed on this PC, run `veg iso personalize` on your own computer (or `veg recover stick` with --wipe-disk and this disk's serial if this stick was to bring back an earlier hub) and start this PC from the new stick. If the hub already runs on another PC, keep that hub and its tunnel credential: this stick refuses this PC on every start, because the two share a firmware UUID. Compare /sys/class/dmi/id/product_uuid on the hub to confirm.";
/// A serial match is a hub retry; UUID alone may be duplicate firmware.
#[must_use]
pub fn claim_refusal(claim: &Claim, serial: &str, dmi: &str) -> Option<&'static str> {
    claim
        .matches_target(serial, dmi)
        .then_some(if claim.serial == serial {
            RECOVERY
        } else {
            DUPLICATE_UUID
        })
}
pub const STATE: &str = "var/lib/vegetableos/fleet.json";
pub const PRIVATE_KEY: &str = "var/lib/vegetableos/hub-identity.pkcs8";
pub const DISCOVERY: &str = "etc/vegetableos/fleet-public.json";
pub const PUBLIC_KEY: &str = "var/lib/vegetableos/hub-identity.pub";
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Handoff {
    pub version: u32,
    pub config: InstallConfig,
    pub state: State,
    pub hub_private_key: Option<Secret>,
    /// The hub locks its recovery copies with this public key.
    #[serde(default)]
    pub recovery: Option<String>,
    #[serde(default)]
    pub restore: Option<Box<Restore>>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub disk_serial: String,
    pub fleet_id: String,
    pub hub_public_key: String,
    pub owner_passkey: Option<OwnerPin>,
    pub join: Option<JoinCredential>,
    pub verifier: Option<Verifier>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verifier {
    pub sha256: String,
    pub expires_at: u64,
    pub use_cap: u32,
}
impl Handoff {
    /// Called only after the live install target has been validated.
    /// # Errors
    /// Matching claim serials always stop; failed installs never become nodes.
    pub fn prepare(
        c: &FleetConfig,
        serial: &str,
        dmi: &str,
        model: &str,
        now: u64,
    ) -> Result<(Self, Option<Claim>), &'static str> {
        c.validate()?;
        if !veg_common::validation::safe_text(serial, 256) {
            return Err("fleet install requires a target disk serial");
        }
        let canonical_dmi = dmi.to_ascii_lowercase();
        let dmi_identity = veg_common::install_config::fleet::machine_uuid(&canonical_dmi);
        if let Some(reason) = c
            .claim
            .as_ref()
            .and_then(|claim| claim_refusal(claim, serial, dmi))
        {
            return Err(reason);
        }
        let hub = c.hub.is_some();
        let (private, claim, public) = if hub {
            let (private, public) = if let Some(restore) = &c.restore {
                let private = Zeroizing::new(restore.identity.expose().to_owned());
                let public = identity::public_key(&private)?;
                (private, public)
            } else {
                identity::generate()?
            };
            (
                Some(Secret::from(private.to_string())),
                Some(Claim {
                    dmi_uuid: dmi_identity.map(str::to_owned),
                    serial: serial.into(),
                    claimed_at: now,
                    hub_public_key: public.clone(),
                }),
                public,
            )
        } else {
            (
                None,
                None,
                c.claim
                    .as_ref()
                    .ok_or("incomplete claim")?
                    .hub_public_key
                    .clone(),
            )
        };
        let mut config = c.base(c.hostname(serial, dmi, model, hub)?, c.hub.clone());
        if let Some(storage) = c
            .machine_override(serial, dmi)?
            .and_then(|o| o.storage.as_ref())
        {
            config.install.storage = Some(storage.clone());
        }
        config.machine.role = if hub { Role::Hub } else { Role::Node };
        let state = State {
            model: model
                .chars()
                .filter(|c| !c.is_control())
                .take(256)
                .collect(),
            disk_serial: serial
                .chars()
                .filter(|c| !c.is_control())
                .take(256)
                .collect(),
            fleet_id: c.fleet.id.clone(),
            hub_public_key: public,
            owner_passkey: c.fleet.owner_passkey.clone(),
            join: (!hub).then(|| c.join.clone()),
            verifier: hub.then(|| Verifier {
                sha256: identity::digest_hex(c.join.secret.expose().as_bytes()),
                expires_at: c.join.expires_at,
                use_cap: c.join.use_cap,
            }),
        };
        Ok((
            Self {
                version: 2,
                config,
                state,
                hub_private_key: private,
                recovery: c.fleet.recovery.clone().filter(|_| hub),
                restore: c.restore.clone(),
            },
            claim,
        ))
    }
    /// # Errors
    /// Rejects tampered private handoffs without exposing their contents.
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let h: Self = serde_json::from_str(text).map_err(|_| "fleet-handoff")?;
        h.validate()?;
        Ok(h)
    }
    fn validate(&self) -> Result<(), &'static str> {
        let mut check = self.config.clone();
        check.machine.role = Role::Hub;
        check.adoption = None;
        check.validate().map_err(|_| "fleet-handoff")?;
        if self.version != 2
            || !veg_common::validation::valid_uuid(&self.state.fleet_id)
            || !veg_common::install_config::fleet::valid_hex(&self.state.hub_public_key, 32)
            || self.config.adoption.is_some()
        {
            return Err("fleet-handoff");
        }
        if let Some(pin) = &self.state.owner_passkey {
            pin.validate()?;
        }
        if let Some(restore) = &self.restore {
            restore.validate()?;
            if restore.hostname != self.config.machine.hostname {
                return Err("fleet-handoff");
            }
        }
        match (
            &self.config.machine.role,
            &self.hub_private_key,
            &self.state.join,
            &self.state.verifier,
        ) {
            (Role::Hub, Some(key), None, Some(v))
                if identity::public_key(key.expose())? == self.state.hub_public_key
                    && veg_common::install_config::fleet::valid_hex(&v.sha256, 32)
                    && v.expires_at > 0
                    && v.use_cap > 0 => {}
            (Role::Node, None, Some(join), None) if self.config.cloudflare.is_none() => {
                join.validate()?;
            }
            _ => return Err("fleet-handoff"),
        }
        Ok(())
    }
    /// # Errors
    /// The file is private and only carries destinations needed by Phase 8.
    pub fn encode(&self) -> Result<Zeroizing<String>, &'static str> {
        self.validate()?;
        serde_json::to_string(self)
            .map(Zeroizing::new)
            .map_err(|_| "fleet-handoff")
    }
    /// Persist before hub init, and on the node before reporting waiting state.
    /// # Errors
    /// Private file writes and syncs must succeed.
    pub fn persist(&self, root: &Path) -> Result<(), &'static str> {
        self.validate()?;
        let text = Zeroizing::new(serde_json::to_string(&self.state).map_err(|_| "fleet-state")?);
        super::firstboot::private_write(&root.join(STATE), &text).map_err(|_| "fleet-state")?;
        super::firstboot::private_write(&root.join(PUBLIC_KEY), &self.state.hub_public_key)
            .map_err(|_| "fleet-state")?;
        if self.config.machine.role == Role::Hub {
            let path = root.join(DISCOVERY);
            let public = serde_json::json!({"fleet_id": self.state.fleet_id, "hub_public_key": self.state.hub_public_key});
            super::firstboot::private_write(&path, &public.to_string())
                .map_err(|_| "fleet-public")?;
        }
        if let Some(private) = &self.hub_private_key {
            super::firstboot::private_write(&root.join(PRIVATE_KEY), private.expose())
                .map_err(|_| "fleet-state")?;
        }
        if let Some(key) = &self.recovery {
            super::firstboot::private_write(&root.join(veg_common::recovery::KEY), key)
                .map_err(|_| "fleet-state")?;
        }
        if let Some(restore) = &self.restore {
            put_back(restore, root).map_err(|_| "restore")?;
        }
        Ok(())
    }
}
/// The hub's own state directory, and the owner's passkey record on its way to the node's store.
pub const HUB_STATE: &str = "var/lib/vegetableos-hub";
pub const RESTORED_OWNER: &str = "var/lib/vegetableos/restored-owner.json";
fn put_back(restore: &Restore, root: &Path) -> std::io::Result<()> {
    use std::{fs, os::unix::fs::DirBuilderExt};
    let private = |path: &Path| {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)
    };
    let tls = root.join("var/lib/vegetableos/tls");
    private(&tls)?;
    super::firstboot::private_write(&tls.join("local.json"), restore.credential.expose())?;
    super::firstboot::private_write(&root.join(RESTORED_OWNER), &restore.owner)?;
    for (name, content) in &restore.state {
        let path = root.join(HUB_STATE).join(name);
        private(path.parent().ok_or(std::io::ErrorKind::InvalidInput)?)?;
        let content =
            veg_common::recovery::decode(content.expose()).map_err(std::io::Error::other)?;
        // A hub that already ran here left a log that SQLite would replay into this older copy.
        for log in ["-wal", "-shm"] {
            let mut log_path = path.clone().into_os_string();
            log_path.push(log);
            match fs::remove_file(log_path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        super::firstboot::private_write_bytes(&path, &content)?;
    }
    Ok(())
}
