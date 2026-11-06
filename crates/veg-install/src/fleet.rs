//! Private Phase 1 handoff. The shared join secret is never an approval.
use serde::{Deserialize, Serialize};
use std::path::Path;
use veg_common::{
    identity,
    install_config::{
        InstallConfig, Role, Secret,
        fleet::{Claim, FleetConfig, JoinCredential, OwnerPin},
    },
};
use zeroize::Zeroizing;

pub const RECOVERY: &str = "hub claim belongs to this machine; rerun veg cloudflare setup (rotate the tunnel credential) and personalise again";
pub const DUPLICATE_UUID: &str = "firmware UUID matches the hub's claim.
If the hub is already running: this is a different machine with a duplicate firmware UUID. Keep that hub and its tunnel credential. This stick will refuse this machine on every boot; compare /sys/class/dmi/id/product_uuid on the hub to confirm.
If no hub is running because the hub install failed: rerun veg cloudflare setup and personalise again.";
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
            let (private, public) = identity::generate()?;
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
            config.install.storage = storage.clone();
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
        Ok(())
    }
}
