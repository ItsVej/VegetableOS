//! V2 fleet media. There are exactly two valid states: a hub block, or a claim.
use super::{
    Blank, Cloudflare, Install, InstallConfig, Machine, Network, Owner, Role, Secret, Storage,
    Target,
};
use crate::validation::{safe_text, valid_hostname, valid_uuid};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FleetConfig {
    pub version: u32,
    pub fleet: Profile,
    pub join: JoinCredential,
    pub hub: Option<Cloudflare>,
    pub claim: Option<Claim>,
    /// Continue as this earlier hub instead of starting a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore: Option<Box<crate::recovery::Restore>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: String,
    /// The public half of the owner's recovery code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<String>,
    pub owner: Owner,
    pub install: Install,
    #[serde(default)]
    pub network: Network,
    #[serde(default)]
    pub naming: Naming,
    /// Existing fleets pin the exact owner authority; new fleets omit this.
    pub owner_passkey: Option<OwnerPin>,
    #[serde(default)]
    pub overrides: Vec<Override>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerPin {
    /// Hex-encoded public COSE key; interpreted by the Phase 8 verifier.
    pub cose_key: String,
    pub rp_id: String,
    pub origin: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Naming {
    pub prefix: String,
}
impl Default for Naming {
    fn default() -> Self {
        Self {
            prefix: "veg".into(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Override {
    pub serial: Option<String>,
    /// Exact DMI product UUID (not a substring or glob).
    pub dmi: Option<String>,
    pub hostname: Option<String>,
    pub target: Option<Target>,
    pub storage: Option<Storage>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinCredential {
    /// Exactly 32 random bytes, lowercase hexadecimal.
    pub secret: Secret,
    /// Unix seconds, absolute UTC. Expiry does not erase stored secrets.
    pub expires_at: u64,
    pub use_cap: u32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dmi_uuid: Option<String>,
    pub serial: String,
    pub claimed_at: u64,
    /// Ed25519 public key, 32 bytes in lowercase hexadecimal.
    pub hub_public_key: String,
}
impl Claim {
    /// Either recorded identity detects a retry, including a replaced disk.
    #[must_use]
    pub fn matches_target(&self, serial: &str, dmi: &str) -> bool {
        let canonical = dmi.to_ascii_lowercase();
        self.serial == serial
            || machine_uuid(&canonical).is_some_and(|id| {
                self.dmi_uuid
                    .as_deref()
                    .is_some_and(|v| v.eq_ignore_ascii_case(id))
            })
    }
}
#[derive(Deserialize)]
struct Version {
    version: u32,
}

#[derive(Debug)]
#[allow(clippy::large_enum_variant)] // One is read per stick.
pub enum MediaConfig {
    Single(InstallConfig),
    Fleet(FleetConfig),
}
impl MediaConfig {
    /// Dispatch by the explicit version; never downgrade malformed fleet media.
    /// # Errors
    /// Diagnostics never include source text.
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        if text.len() > 1024 * 1024 {
            return Err("vegos.toml exceeds 1 MiB");
        }
        let v: Version = toml::from_str(text).map_err(|_| "invalid vegos.toml syntax or schema")?;
        match v.version {
            1 => InstallConfig::parse(text).map(Self::Single),
            2 => FleetConfig::parse(text).map(Self::Fleet),
            _ => Err("unsupported vegos.toml version"),
        }
    }
}
impl FleetConfig {
    /// # Errors
    /// Rejects malformed, ambiguous or incomplete state without quoting secrets.
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        if text.len() > 1024 * 1024 {
            return Err("vegos.toml exceeds 1 MiB");
        }
        let mut c: Self =
            toml::from_str(text).map_err(|_| "invalid fleet vegos.toml syntax or schema")?;
        c.fleet.owner.ssh_keys = crate::validation::owner_keys(&c.fleet.owner.ssh_keys)?;
        c.validate()?;
        Ok(c)
    }
    /// # Errors
    /// Only an unclaimed hub block or a complete claim is allowed.
    pub fn validate(&self) -> Result<(), &'static str> {
        self.validate_media(false)
    }
    /// Owner-side incomplete profile validation before provisioning a hub.
    /// Never use this to accept install media.
    /// # Errors
    /// Rejects invalid profile fields; permits only a missing, unclaimed hub.
    pub fn validate_setup_profile(&self) -> Result<(), &'static str> {
        self.validate_media(true)
    }
    fn validate_media(&self, allow_missing_hub: bool) -> Result<(), &'static str> {
        if self.version != 2 || !valid_uuid(&self.fleet.id) {
            return Err("invalid fleet version or ID");
        }
        self.join.validate()?;
        if !valid_hostname(&self.fleet.naming.prefix)
            || self.fleet.naming.prefix.len() > 16
            || self.fleet.naming.prefix.contains('.')
        {
            return Err("invalid fleet naming prefix");
        }
        match (&self.hub, &self.claim) {
            (None, None) if allow_missing_hub => (),
            (Some(_), None) => (),
            (None, Some(c))
                if c.dmi_uuid
                    .as_deref()
                    .is_none_or(|v| machine_uuid(v) == Some(v))
                    && safe_text(&c.serial, 256)
                    && c.claimed_at > 0
                    && valid_hex(&c.hub_public_key, 32) => {}
            _ => {
                return Err(
                    "ambiguous or incomplete hub claim; rerun veg cloudflare setup and personalise again",
                );
            }
        }
        self.base("veg-validation".into(), self.hub.clone())
            .validate()?;
        if self
            .fleet
            .recovery
            .as_deref()
            .is_some_and(|key| !crate::recovery::valid_public(key))
        {
            return Err("invalid public recovery key");
        }
        if let Some(restore) = &self.restore {
            restore.validate()?;
            if self.hub.is_none() {
                return Err("a hub cannot be restored without its hub block");
            }
        }
        if let Some(pin) = &self.fleet.owner_passkey {
            pin.validate()?;
        }
        if self.fleet.overrides.len() > 1024 {
            return Err("too many machine overrides");
        }
        for (i, o) in self.fleet.overrides.iter().enumerate() {
            if !matches!((&o.serial, &o.dmi), (Some(s), None) | (None, Some(s)) if safe_text(s, 256))
                || o.hostname.as_ref().is_some_and(|s| !valid_hostname(s))
                || self.fleet.overrides[..i].iter().any(|p| {
                    o.serial.is_some() && o.serial == p.serial || o.dmi.is_some() && o.dmi == p.dmi
                })
            {
                return Err("invalid or repeated machine override selector");
            }
            if let Some(storage) = &o.storage {
                storage.validate()?;
            }
            if let Some(target) = &o.target {
                let mut c = self.base("veg-validation".into(), None);
                c.install.target = target.clone();
                c.validate()?;
            }
        }
        Ok(())
    }
    /// Override selectors must resolve uniquely, including serial versus DMI.
    /// # Errors
    /// More than one matching override aborts.
    pub fn machine_override(
        &self,
        serial: &str,
        dmi: &str,
    ) -> Result<Option<&Override>, &'static str> {
        let mut matches = self.fleet.overrides.iter().filter(|o| {
            o.serial.as_deref() == Some(serial) || !dmi.is_empty() && o.dmi.as_deref() == Some(dmi)
        });
        let found = matches.next();
        if matches.next().is_some() {
            return Err("ambiguous machine overrides");
        }
        Ok(found)
    }
    #[must_use]
    pub fn base(&self, hostname: String, cloudflare: Option<Cloudflare>) -> InstallConfig {
        InstallConfig {
            version: 1,
            machine: Machine {
                hostname,
                role: Role::Hub,
            },
            owner: self.fleet.owner.clone(),
            install: self.fleet.install.clone(),
            network: self.fleet.network.clone(),
            cloudflare,
            adoption: None,
        }
    }
    /// Generate Phase 1 names; hub allocation for nodes belongs to Phase 8.
    /// # Errors
    /// Ambiguous overrides abort instead of choosing an arbitrary name.
    pub fn hostname(
        &self,
        serial: &str,
        dmi: &str,
        model: &str,
        hub: bool,
    ) -> Result<String, &'static str> {
        if let Some(name) = self
            .machine_override(serial, dmi)?
            .and_then(|o| o.hostname.as_ref())
        {
            return Ok(name.clone());
        }
        if let Some(restore) = self.restore.as_ref().filter(|_| hub) {
            return Ok(restore.hostname.clone());
        }
        let model = slug(model);
        let suffix = if hub {
            "01".into()
        } else {
            crate::identity::digest_hex(serial.as_bytes())[..12].to_owned()
        };
        Ok(format!("{}-{model}-{suffix}", self.fleet.naming.prefix))
    }
    /// One replacement image removes all old clusters, slack and the hub block.
    /// # Errors
    /// Invalid claim metadata cannot be written.
    pub fn claimed_text(&self, claim: Claim) -> Result<Zeroizing<String>, &'static str> {
        if self.hub.is_none() || self.claim.is_some() {
            return Err("hub already claimed");
        }
        let mut claimed = self.clone();
        claimed.hub = None;
        // Members have no use for it, and with it a found stick could lock a forged copy.
        claimed.fleet.recovery = None;
        if claimed.restore.take().is_some() {
            // Permission to erase a disk was for the new hub only.
            claimed.fleet.install.target = Target::Blank(Blank::Blank);
        }
        claimed.claim = Some(claim);
        claimed.validate()?;
        toml::to_string(&claimed)
            .map(Zeroizing::new)
            .map_err(|_| "cannot encode fleet claim")
    }
}
impl JoinCredential {
    /// # Errors
    /// Expiry is required but evaluated by the hub in Phase 8, not by a live clock.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !valid_hex(self.secret.expose(), 32)
            || self.expires_at == 0
            || self.expires_at > 253_402_300_799
            || self.use_cap == 0
            || self.use_cap > 1_000_000
        {
            return Err("invalid fleet join secret, expiry or use cap");
        }
        Ok(())
    }
}
impl OwnerPin {
    /// # Errors
    /// Requires a bounded public COSE blob and exact HTTPS origin/RP ID.
    pub fn validate(&self) -> Result<(), &'static str> {
        let origin = self.origin.strip_prefix("https://").unwrap_or("");
        if self.cose_key.is_empty()
            || self.cose_key.len() > 8192
            || !valid_hex(&self.cose_key, self.cose_key.len() / 2)
            || !crate::validation::valid_dns(&self.rp_id, false)
            || !crate::validation::valid_dns(origin, false)
            || !(origin == self.rp_id || origin.ends_with(&format!(".{}", self.rp_id)))
        {
            return Err("invalid pinned owner public key, RP ID or origin");
        }
        Ok(())
    }
}
#[must_use]
pub fn valid_hex(s: &str, bytes: usize) -> bool {
    s.len() == bytes * 2
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn slug(s: &str) -> String {
    let s: String = s
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .take(28)
        .collect();
    let s = s.trim_matches('-');
    if s.is_empty() {
        "machine".into()
    } else {
        s.into()
    }
}
#[cfg(test)]
pub(crate) mod tests;

/// Usable DMI identity; firmware placeholders never identify a machine.
#[must_use]
pub fn machine_uuid(value: &str) -> Option<&str> {
    (veg_common_uuid(value)).then_some(value)
}
fn veg_common_uuid(value: &str) -> bool {
    valid_uuid(value)
        && value != "00000000-0000-0000-0000-000000000000"
        && !value.eq_ignore_ascii_case("ffffffff-ffff-ffff-ffff-ffffffffffff")
        && value != "03000200-0400-0500-0006-000700080009"
}
