//! Versioned install-media configuration. Parse through `InstallConfig::parse`
//! to keep TOML diagnostics (which can quote secrets) out of user-visible errors.
use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::validation::{
    owner_keys, safe_text, valid_aud, valid_disk_sizes, valid_dns, valid_github, valid_hostname,
    valid_hub, valid_pairing_secret, valid_team, valid_uuid, valid_wifi_passphrase,
};

/// Secret text. Access is explicit; formatting always redacts; owned storage is
/// zeroized on drop. This does not erase the caller's input or parser temporaries.
#[derive(Clone, Deserialize, Serialize, Zeroize, ZeroizeOnDrop)]
#[serde(transparent)]
pub struct Secret(String);
impl From<String> for Secret {
    fn from(value: String) -> Self {
        Self(value)
    }
}
impl Secret {
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}
impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallConfig {
    pub version: u32,
    pub machine: Machine,
    pub owner: Owner,
    pub install: Install,
    #[serde(default)]
    pub network: Network,
    pub cloudflare: Option<Cloudflare>,
    pub adoption: Option<Adoption>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Machine {
    pub hostname: String,
    pub role: Role,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Hub,
    Node,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_hash: Option<Secret>,
    pub ssh_keys: Vec<String>,
    pub github: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Install {
    pub target: Target,
    /// Absent unless the owner chose a size: the installer then goes by the disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<Storage>,
}
/// Versioned disk layout shared by single-machine and fleet media.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Storage {
    pub version: u32,
    pub root_gib: u64,
}
pub const POOL_LABEL: &str = "vegetableos-pool";
pub const POOL_TYPE: &str = "e6d6d379-f507-44c2-a23c-238f2a3df928";
/// The smallest pool the installer makes by itself.
const POOL_GIB: u64 = 64;
/// The smallest pool at all, for an owner who chose the size of the OS root. It holds one modest
/// workspace: 15 GiB of its own system, thinly provisioned, and its data.
const SMALLEST_POOL_GIB: u64 = 20;
pub const SMALLEST_POOL_BYTES: u64 = SMALLEST_POOL_GIB << 30;
/// Bootc's BIOS partition, 2 GiB ESP, GPT and alignment. The 2 GiB ESP is bootc 1.17.1's layout:
/// re-check installer scenarios S18 and S18b whenever bootc is bumped, because a larger ESP would
/// make a disk near the threshold fail after bootc has already written it.
const BOOT_GIB: u64 = 3;
/// The usual OS root, on disks with room for it and the smallest pool.
const ROOT_GIB: u64 = 100;
/// The OS root on smaller disks. One image takes 6.4 GiB, 3.9 of it the workspace template.
/// 44 GiB hold three images that share nothing while an update is staged (19), the old and new
/// template in Incus (8), a template the owner imported on the hub while it is replaced (8) and
/// the journal at its limit (4). Two versions of a normal release take about half of that.
pub const SMALL_ROOT_GIB: u64 = 44;
impl Storage {
    /// # Errors
    /// Unknown versions and roots outside 32–1024 GiB are refused.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.version != 1 || !(32..=1024).contains(&self.root_gib) {
            return Err("install storage requires version = 1 and root_gib between 32 and 1024");
        }
        Ok(())
    }
    /// The smallest disk, in GiB, that holds this root and this pool.
    #[must_use]
    pub const fn threshold(root_gib: u64, pool_gib: u64) -> u64 {
        root_gib + BOOT_GIB + pool_gib
    }
    /// What must be left for the pool beside this root.
    #[must_use]
    pub const fn pool_bytes(root_gib: u64, disk_bytes: u64) -> u64 {
        disk_bytes.saturating_sub((root_gib + BOOT_GIB) << 30)
    }
    /// The OS root in GiB when the disk also has room for a workspace pool. Without that room,
    /// bootc gives the whole disk to the OS rather than reserve an unusably small pool.
    #[must_use]
    pub fn root_size(chosen: Option<&Self>, disk_bytes: u64) -> Option<u64> {
        let fits = |root: u64, pool| disk_bytes >= Self::threshold(root, pool) << 30;
        match chosen {
            Some(storage) => storage
                .validate()
                .ok()
                .map(|()| storage.root_gib)
                .filter(|root| fits(*root, SMALLEST_POOL_GIB)),
            None => [ROOT_GIB, SMALL_ROOT_GIB]
                .into_iter()
                .find(|root| fits(*root, POOL_GIB)),
        }
    }
    #[must_use]
    pub fn summary(chosen: Option<&Self>) -> String {
        if let Some(storage) = chosen {
            return format!(
                "{} GiB for the OS, the rest for workspaces; a disk below {} GiB gets no workspaces",
                storage.root_gib,
                Self::threshold(storage.root_gib, SMALLEST_POOL_GIB)
            );
        }
        format!(
            "{ROOT_GIB} GiB for the OS ({SMALL_ROOT_GIB} GiB on a disk below {} GiB), the rest for workspaces; a disk below {} GiB gets no workspaces",
            Self::threshold(ROOT_GIB, POOL_GIB),
            Self::threshold(SMALL_ROOT_GIB, POOL_GIB)
        )
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Target {
    Blank(Blank),
    Serial(SerialTarget),
    Rule(RuleTarget),
    Largest(LargestTarget),
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_false(b: &bool) -> bool {
    !*b
}

impl Target {
    #[must_use]
    pub fn force(&self) -> bool {
        match self {
            Self::Blank(_) => false,
            Self::Serial(t) => t.force,
            Self::Rule(t) => t.force,
            Self::Largest(t) => t.force,
        }
    }

    pub fn set_force(&mut self, force: bool) {
        match self {
            Self::Blank(_) => (),
            Self::Serial(t) => t.force = force,
            Self::Rule(t) => t.force = force,
            Self::Largest(t) => t.force = force,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Blank {
    Blank,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SerialTarget {
    pub serial: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub force: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleTarget {
    pub rule: DiskRule,
    pub wipe: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub force: bool,
}
/// Target schema version, independent of the single/fleet media version.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LargestTarget {
    pub version: u32,
    pub largest: Largest,
    pub wipe: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub force: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Largest {
    #[serde(rename = "internal-ssd")]
    InternalSsd,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskRule {
    pub bus: Bus,
    /// Inclusive disk sizes in bytes (1 GiB through 1 PiB).
    pub min_size: u64,
    pub max_size: u64,
    /// Exact model match, not a pattern.
    pub model: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Bus {
    Usb,
    Sata,
    Nvme,
    Scsi,
    Virtio,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Network {
    pub wifi: Option<Wifi>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wifi {
    pub ssid: String,
    pub passphrase: Secret,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cloudflare {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operator_access: Option<crate::operator_access::Identity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_bootstrap: Option<crate::bootstrap::Bootstrap>,
    pub tunnel_id: String,
    pub credentials_json: Secret,
    pub ssh_hostname: String,
    pub access_team: String,
    pub access_aud: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_access: Option<OwnerAccess>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access_verification: Option<AccessVerification>,
}
/// Owner-side read-back and unauthenticated redirect checks for these exact bytes.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccessVerification {
    pub config_sha256: String,
    pub verified_at: u64,
    pub owner_policy: bool,
    pub ui_redirect: bool,
    pub ssh_redirect: bool,
}
/// Public owner-plane settings, produced only by Cloudflare setup.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerAccess {
    pub hostname: String,
    pub team: String,
    pub audience: String,
    pub email: String,
}
impl OwnerAccess {
    #[must_use]
    pub fn valid(&self) -> bool {
        valid_dns(&self.hostname, true)
            && valid_team(&self.team)
            && valid_aud(&self.audience)
            && self.email.len() <= 254
            && self.email.split_once('@').is_some_and(|(local, domain)| {
                !local.is_empty()
                    && !local.chars().any(char::is_whitespace)
                    && valid_dns(&domain.to_ascii_lowercase(), true)
            })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Adoption {
    /// LAN hostname or IP, optionally followed by a port (IPv6 uses brackets).
    pub hub: String,
    pub pairing_secret: Secret,
}

impl InstallConfig {
    /// Parse and validate without including source text in errors.
    ///
    /// # Errors
    /// Returns a static diagnostic on invalid TOML, schema or field values.
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        if text.len() > 1024 * 1024 {
            return Err("vegos.toml exceeds 1 MiB");
        }
        let mut config: Self =
            toml::from_str(text).map_err(|_| "invalid vegos.toml syntax or schema")?;
        config.owner.ssh_keys = owner_keys(&config.owner.ssh_keys)?;
        config.validate()?;
        Ok(config)
    }

    /// # Errors
    /// Returns a static diagnostic naming the invalid field, never its value.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.version != 1 {
            return Err("unsupported vegos.toml version");
        }
        if !valid_hostname(&self.machine.hostname) {
            return Err("invalid machine hostname");
        }
        self.owner.validate()?;
        owner_keys(&self.owner.ssh_keys)?;
        if self
            .owner
            .github
            .as_deref()
            .is_some_and(|s| !valid_github(s))
        {
            return Err("invalid owner GitHub username");
        }
        if let Some(storage) = &self.install.storage {
            storage.validate()?;
        }
        match &self.install.target {
            Target::Blank(_) => (),
            Target::Serial(t) if safe_text(&t.serial, 256) => (),
            Target::Largest(t) if t.version == 1 && t.wipe => (),
            Target::Rule(t)
                if t.wipe
                    && valid_disk_sizes(t.rule.min_size, t.rule.max_size)
                    && safe_text(&t.rule.model, 256) => {}
            _ => {
                return Err(
                    "invalid install target; largest requires version = 1 and wipe = true; rule requires wipe = true and sane size bounds",
                );
            }
        }
        if let Some(wifi) = &self.network.wifi {
            let pass = wifi.passphrase.expose();
            if !safe_text(&wifi.ssid, 32) || !valid_wifi_passphrase(pass) {
                return Err("invalid Wi-Fi SSID or passphrase");
            }
        }
        if let Some(cf) = &self.cloudflare {
            if self.machine.role != Role::Hub
                || !valid_uuid(&cf.tunnel_id)
                || !valid_dns(&cf.ssh_hostname, true)
                || !valid_team(&cf.access_team)
                || !valid_aud(&cf.access_aud)
                || cf.owner_access.as_ref().is_some_and(|o| {
                    !o.valid() || o.team != cf.access_team || o.hostname == cf.ssh_hostname
                })
            {
                return Err("invalid Cloudflare settings (hub only; supply all fields)");
            }
            cf.validate_credentials()?;
        }
        match (&self.machine.role, &self.adoption) {
            (Role::Hub, None) => (),
            (Role::Node, Some(a))
                if valid_hub(&a.hub) && valid_pairing_secret(a.pairing_secret.expose()) => {}
            _ => return Err("node requires adoption hub and pairing secret; hub forbids adoption"),
        }
        Ok(())
    }
}
impl Cloudflare {
    /// # Errors
    /// Rejects malformed credentials or a tunnel ID mismatch without exposing input.
    pub fn validate_credentials(&self) -> Result<(), &'static str> {
        let c = TunnelCredentials::parse(self.credentials_json.expose())?;
        if c.tunnel_id != self.tunnel_id {
            return Err("tunnel credentials UUID must match cloudflare.tunnel_id");
        }
        Ok(())
    }
}
/// Locally managed tunnel credential file; parsing errors never quote input.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "PascalCase")]
pub struct TunnelCredentials {
    account_tag: String,
    tunnel_secret: Secret,
    #[serde(rename = "TunnelID")]
    pub tunnel_id: String,
    #[serde(default, rename = "Endpoint")]
    _endpoint: Option<String>,
}
impl TunnelCredentials {
    /// # Errors
    /// Rejects malformed JSON and invalid fields, returning no source text.
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let c: Self = serde_json::from_str(text).map_err(|_| "Choose the original tunnel JSON (AccountTag, TunnelID, TunnelSecret; optional Endpoint).")?;
        if !valid_uuid(&c.tunnel_id)
            || c.account_tag.len() != 32
            || !c.account_tag.bytes().all(|b| b.is_ascii_hexdigit())
            || !valid_tunnel_secret(c.tunnel_secret.expose())
        {
            return Err(
                "Tunnel JSON needs a lowercase UUID TunnelID, 32-hex AccountTag and a base64 32-byte TunnelSecret.",
            );
        }
        Ok(c)
    }
}
fn valid_tunnel_secret(s: &str) -> bool {
    s.len() == 44
        && s.ends_with('=')
        && s.as_bytes()[..43]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'+' || *b == b'/')
        && s.as_bytes()[42].is_ascii()
        && b"AEIMQUYcgkosw048".contains(&s.as_bytes()[42])
}
#[cfg(test)]
mod tests;

pub mod fleet;

impl Owner {
    #[must_use]
    pub fn username(&self) -> &str {
        self.username.as_deref().unwrap_or("owner")
    }
    /// # Errors
    /// Rejects reserved names and anything except crypt password hashes.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !valid_owner_username(self.username()) {
            return Err("invalid owner username");
        }
        if self
            .password_hash
            .as_ref()
            .is_some_and(|h| !valid_password_hash(h.expose()))
        {
            return Err("invalid owner password hash");
        }
        Ok(())
    }
}
#[must_use]
pub fn valid_owner_username(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes().enumerate().all(|(i, b)| {
            b == b'_' || b.is_ascii_lowercase() || i > 0 && (b.is_ascii_digit() || b == b'-')
        })
        && !s.starts_with("veg-")
        && !s.starts_with("vegetableos")
        && ![
            "wheel",
            "users",
            "kvm",
            "video",
            "input",
            "audio",
            "disk",
            "tty",
            "kmem",
            "mem",
            "cdrom",
            "tape",
            "dialout",
            "lock",
            "utmp",
            "utempter",
            "render",
            "sgx",
            "tss",
            "printadmin",
            "systemd-journal",
            "systemd-coredump",
            "systemd-oom",
            "systemd-timesync",
            "ssh_keys",
            "unbound",
            "nfsnobody",
            "rpc",
            "rpcuser",
            "dnsmasq",
            "qemu",
            "libvirt",
            "libvirt-qemu",
            "tcpdump",
            "nm-openconnect",
            "nm-openvpn",
            "root",
            "bin",
            "daemon",
            "adm",
            "lp",
            "sync",
            "shutdown",
            "halt",
            "mail",
            "operator",
            "games",
            "ftp",
            "nobody",
            "dbus",
            "sshd",
            "systemd-network",
            "systemd-resolve",
            "chrony",
            "polkitd",
            "incus",
            "cloudflared",
            "garm",
        ]
        .contains(&s)
}
#[must_use]
pub fn default_owner_username() -> String {
    std::env::var("USER")
        .ok()
        .filter(|s| valid_owner_username(s))
        .unwrap_or_else(|| "owner".into())
}
#[must_use]
pub fn valid_password_hash(s: &str) -> bool {
    let parts: Vec<_> = s.split('$').collect();
    let safe = |v: &str| {
        !v.is_empty()
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"./".contains(&b))
    };
    match parts.as_slice() {
        ["", "6", salt, hash] => salt.len() <= 16 && safe(salt) && hash.len() == 86 && safe(hash),
        ["", "y", params, salt, hash] => {
            safe(params) && safe(salt) && hash.len() == 43 && safe(hash)
        }
        _ => false,
    }
}
