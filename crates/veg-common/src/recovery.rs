//! What makes a hub this fleet's hub, locked so that only the owner's recovery code opens it.
//!
//! The hub knows only the public half of the code. It locks a fresh copy every hour and every
//! member keeps the latest, so a hub whose disk died can be installed again as the same hub.
use crate::{
    identity,
    install_config::{
        Cloudflare, Secret,
        fleet::{FleetConfig, JoinCredential, Profile},
    },
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use p256::{PublicKey, Sec1Point, SecretKey};
use ring::{
    aead, hkdf,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, &'static str>;

/// The hub's own files worth keeping, below its state directory. Model accounts are not among
/// them: those credentials never leave the hub, so the owner signs in to them again.
pub const STATE: [&str; 6] = [
    "adoption.sqlite",
    "instructions.json",
    "push/subscriptions.json",
    "push/vapid.pk8",
    "workspace-ssh/id_ed25519",
    "workspace-ssh/id_ed25519.pub",
];
/// Where a hub keeps the public half of the code, below the root directory.
pub const KEY: &str = "etc/vegetableos/recovery-key";
/// Whole copies travel in messages and settings of at most a mebibyte, twice in base64.
pub const MAX_STATE: usize = 520 * 1024;

/// Everything a fresh installation needs to continue as a hub that is gone.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Restore {
    /// Unix seconds.
    pub created: u64,
    /// Also the hub's node identity.
    pub hostname: String,
    /// The key members recognise their hub by.
    pub identity: Secret,
    /// The hub's certificates and the fleet's certificate authority.
    pub credential: Secret,
    /// The owner's public passkey record.
    pub owner: String,
    /// `STATE` files in base64.
    pub state: BTreeMap<String, Secret>,
}
impl Restore {
    /// # Errors
    /// Refuses unknown files, malformed content and identities.
    pub fn validate(&self) -> Result<()> {
        identity::public_key(self.identity.expose())?;
        let mut size = 0;
        for (name, content) in &self.state {
            if !STATE.contains(&name.as_str()) {
                return Err("invalid hub recovery copy");
            }
            size += decode(content.expose())?.len();
        }
        if !crate::validation::valid_hostname(&self.hostname) || size > MAX_STATE {
            return Err("invalid hub recovery copy");
        }
        Ok(())
    }
}
/// The content of a locked copy.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Copy {
    pub version: u32,
    pub fleet: Profile,
    pub hub: Cloudflare,
    pub restore: Restore,
}
impl Copy {
    /// The settings for an install stick that brings the hub back. Other machines can join
    /// from the same stick, as with a new fleet.
    /// # Errors
    /// Refuses an incomplete copy.
    pub fn stick(mut self, join: JoinCredential) -> Result<FleetConfig> {
        if self.version != 1 {
            return Err("this recovery copy needs a newer veg command");
        }
        // The new hub writes its tunnel configuration as this version does, not as the old hub did.
        let config = crate::tunnel::digest(crate::tunnel::from_hub(&self.hub).as_bytes());
        if let Some(checked) = &mut self.hub.access_verification {
            checked.config_sha256 = config;
        }
        let config = FleetConfig {
            version: 2,
            fleet: self.fleet,
            join,
            hub: Some(self.hub),
            claim: None,
            restore: Some(Box::new(self.restore)),
        };
        config.validate()?;
        Ok(config)
    }
}

#[must_use]
pub fn encode(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}
/// # Errors
/// Refuses anything but base64.
pub fn decode(text: &str) -> Result<Zeroizing<Vec<u8>>> {
    STANDARD
        .decode(text)
        .map(Zeroizing::new)
        .map_err(|_| "damaged recovery copy")
}

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const GROUPS: usize = 5;
const MAGIC: &[u8] = b"VegetableOS hub recovery 1\n";

/// 125 random bits, written so that a person can copy them from paper.
/// # Errors
/// Fails closed if the system random source is unavailable.
pub fn code() -> Result<Zeroizing<String>> {
    let mut random = Zeroizing::new([0; GROUPS * 5]);
    SystemRandom::new()
        .fill(random.as_mut())
        .map_err(|_| "system random unavailable")?;
    let mut code = Zeroizing::new(String::new());
    for (i, byte) in random.iter().enumerate() {
        if i > 0 && i % 5 == 0 {
            code.push('-');
        }
        code.push(char::from(ALPHABET[usize::from(byte & 31)]));
    }
    Ok(code)
}
fn secret(code: &str) -> Result<SecretKey> {
    let plain = Zeroizing::new(
        code.chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            })
            .collect::<String>(),
    );
    if plain.len() != GROUPS * 5 || !plain.bytes().all(|b| ALPHABET.contains(&b)) {
        return Err("a recovery code has five groups of five letters and digits");
    }
    let mut key = Zeroizing::new([0; 32]);
    derive(
        b"VegetableOS/recovery-code/v1",
        plain.as_bytes(),
        &[],
        &mut key,
    )?;
    SecretKey::from_slice(key.as_ref()).map_err(|_| "unusable recovery code")
}
/// The half of a recovery code that a hub may know.
/// # Errors
/// Refuses anything that is not a recovery code.
pub fn public(code: &str) -> Result<String> {
    Ok(identity::hex(
        Sec1Point::from(secret(code)?.public_key()).as_bytes(),
    ))
}
#[must_use]
pub fn valid_public(key: &str) -> bool {
    identity::unhex(key).is_ok_and(|b| b.len() == 65 && PublicKey::from_sec1_bytes(&b).is_ok())
}
fn derive(salt: &[u8], input: &[u8], info: &[&[u8]], key: &mut [u8; 32]) -> Result<()> {
    hkdf::Salt::new(hkdf::HKDF_SHA256, salt)
        .extract(input)
        .expand(info, hkdf::HKDF_SHA256)
        .and_then(|okm| okm.fill(key))
        .map_err(|_| "key derivation failed")
}
/// Both sides of the exchange lead to one key, used for one message only.
fn cipher(
    ours: &SecretKey,
    theirs: &PublicKey,
    sender: &[u8],
    receiver: &[u8],
) -> Result<aead::LessSafeKey> {
    let shared = ours.diffie_hellman(theirs);
    let mut key = Zeroizing::new([0; 32]);
    derive(
        b"VegetableOS/recovery-copy/v1",
        shared.raw_secret_bytes(),
        &[sender, receiver],
        &mut key,
    )?;
    aead::UnboundKey::new(&aead::CHACHA20_POLY1305, key.as_ref())
        .map(aead::LessSafeKey::new)
        .map_err(|_| "cipher unavailable")
}
/// Lock a copy for the holder of the code behind `public`.
/// # Errors
/// Refuses an invalid key or copy.
pub fn lock(public: &str, copy: &Copy) -> Result<Vec<u8>> {
    copy.restore.validate()?;
    let receiver = identity::unhex(public)?;
    let key = PublicKey::from_sec1_bytes(&receiver).map_err(|_| "invalid recovery key")?;
    let ours = loop {
        let mut bytes = Zeroizing::new([0; 32]);
        SystemRandom::new()
            .fill(bytes.as_mut())
            .map_err(|_| "system random unavailable")?;
        if let Ok(secret) = SecretKey::from_slice(bytes.as_ref()) {
            break secret;
        }
    };
    let sender = Sec1Point::from(ours.public_key());
    let mut text = serde_json::to_vec(copy).map_err(|_| "cannot encode recovery copy")?;
    cipher(&ours, &key, sender.as_bytes(), &receiver)?
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key([0; 12]), // The key is new every time.
            aead::Aad::from(MAGIC),
            &mut text,
        )
        .map_err(|_| "cannot lock recovery copy")?;
    Ok([MAGIC, sender.as_bytes(), &text].concat())
}
/// Whether these bytes are a locked copy at all.
#[must_use]
pub fn is_locked(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}
/// # Errors
/// Says whether the file or the code is the problem.
pub fn unlock(code: &str, locked: &[u8]) -> Result<Copy> {
    let ours = secret(code)?;
    let (sender, text) = locked
        .strip_prefix(MAGIC)
        .and_then(|rest| rest.split_at_checked(65))
        .ok_or("this is not a VegetableOS recovery copy")?;
    let theirs = PublicKey::from_sec1_bytes(sender).map_err(|_| "this recovery copy is damaged")?;
    let receiver = Sec1Point::from(ours.public_key());
    let mut text = Zeroizing::new(text.to_vec());
    let plain = cipher(&ours, &theirs, sender, receiver.as_bytes())?
        .open_in_place(
            aead::Nonce::assume_unique_for_key([0; 12]),
            aead::Aad::from(MAGIC),
            &mut text,
        )
        .map_err(|_| "that code does not open this recovery copy")?;
    serde_json::from_slice(plain).map_err(|_| "this recovery copy needs a newer veg command")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::install_config::fleet::tests as media;

    pub(crate) fn restore() -> Restore {
        Restore {
            created: 1_800_000_000,
            hostname: "veg-hub-01".into(),
            identity: identity::generate().unwrap().0.to_string().into(),
            credential: "{}".to_owned().into(),
            owner: "{}".into(),
            state: BTreeMap::from([("adoption.sqlite".into(), encode(b"db").into())]),
        }
    }
    fn copy() -> Copy {
        let config = media::fleet();
        Copy {
            version: 1,
            fleet: config.fleet,
            hub: config.hub.unwrap(),
            restore: restore(),
        }
    }
    #[test]
    fn only_the_code_opens_the_copy_and_it_makes_a_stick() {
        let code = code().unwrap();
        assert_eq!(code.len(), 29);
        let locked = lock(&public(&code).unwrap(), &copy()).unwrap();
        // As a person would type it back.
        let typed = code.to_lowercase().replace('-', " ").replace('0', "o");
        let opened = unlock(&typed, &locked).unwrap();
        assert_eq!(opened.restore.hostname, "veg-hub-01");
        let stick = opened.stick(media::fleet().join).unwrap();
        assert_eq!(
            stick.restore.unwrap().state["adoption.sqlite"].expose(),
            encode(b"db")
        );
        assert_eq!(
            unlock(&super::code().unwrap(), &locked).unwrap_err(),
            "that code does not open this recovery copy"
        );
        let mut damaged = locked.clone();
        *damaged.last_mut().unwrap() ^= 1;
        assert!(unlock(&code, &damaged).is_err());
        assert!(unlock(&code, b"holiday photo").is_err());
        assert!(unlock("not a code", &locked).is_err());
        // Nothing readable on the members that keep it.
        assert!(!String::from_utf8_lossy(&locked).contains("veg-hub-01"));
    }
    #[test]
    fn a_copy_restores_known_files_only() {
        for name in ["../../etc/passwd", "hub.lock", "sign-in/owner.sqlite3"] {
            let mut copy = copy();
            copy.restore.state.insert(name.into(), encode(b"x").into());
            assert!(lock(&public(&code().unwrap()).unwrap(), &copy).is_err());
        }
    }
}
