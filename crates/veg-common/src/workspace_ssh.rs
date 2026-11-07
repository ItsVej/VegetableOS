//! Versioned workspace identity obtained through the authenticated hub channel.
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub version: u8,
    pub address: String,
    pub host_keys: Vec<String>,
}

impl Identity {
    /// Validate and canonicalize data at both ends of the SSH channel.
    /// # Errors
    /// Rejects unknown versions, invalid addresses, missing or malformed keys.
    pub fn validate(&mut self) -> Result<(), String> {
        if self.version != 1 || !crate::egress::valid_workspace_address(&self.address) {
            return Err("invalid workspace SSH identity or unsupported version".into());
        }
        if self.host_keys.is_empty() || self.host_keys.len() > 5 {
            return Err("expected 1–5 workspace host keys".into());
        }
        for key in &mut self.host_keys {
            let kind = key.split_whitespace().next().unwrap_or_default();
            if ![
                "ssh-ed25519",
                "ssh-rsa",
                "ecdsa-sha2-nistp256",
                "ecdsa-sha2-nistp384",
                "ecdsa-sha2-nistp521",
            ]
            .contains(&kind)
            {
                return Err("unsupported workspace host key algorithm".into());
            }
            *key = crate::validation::public_key(key)?.trim_end().into();
        }
        self.host_keys.sort();
        self.host_keys.dedup();
        Ok(())
    }

    /// # Errors
    /// Rejects oversized or invalid versioned JSON responses.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > 96 * 1024 {
            return Err("workspace SSH identity too large".into());
        }
        if crate::egress::valid_workspace_address(text.trim()) {
            return Err(
                "hub veg-node uses the old address-only response; update the hub and CLI together"
                    .into(),
            );
        }
        let mut identity: Self =
            serde_json::from_str(text).map_err(|_| "invalid workspace SSH identity JSON")?;
        identity.validate()?;
        Ok(identity)
    }
}

// Deliberately no Debug: this value contains the fleet's private key.
#[expect(
    missing_debug_implementations,
    reason = "contains a private credential"
)]
#[derive(Deserialize, Serialize, zeroize::Zeroize, zeroize::ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
pub struct KeyPair {
    pub private_key: String,
    pub public_key: String,
}
impl KeyPair {
    /// Validate a plain Ed25519 key and its matching public identity.
    /// # Errors
    /// Rejects malformed, encrypted, mismatched or oversized keys.
    pub fn validate(&self) -> Result<(), String> {
        if self.private_key.len() > 8192 || self.public_key.len() > 1024 {
            return Err("invalid workspace SSH key".into());
        }
        let key = ssh_key::PrivateKey::from_openssh(&self.private_key)
            .map_err(|_| "invalid workspace SSH key")?;
        let public = ssh_key::PublicKey::from_openssh(&self.public_key)
            .map_err(|_| "invalid workspace SSH public key")?;
        if key.is_encrypted()
            || key.algorithm() != ssh_key::Algorithm::Ed25519
            || key.public_key().key_data() != public.key_data()
        {
            return Err("workspace SSH key does not match its public identity".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    #[test]
    fn validates_version_address_keys_and_bounds() {
        let json = serde_json::json!({"version":1,"address":"10.231.2.3","host_keys":[format!("{KEY} comment")]});
        let identity = Identity::parse(&json.to_string()).unwrap();
        assert_eq!(identity.host_keys, [KEY]);
        for key in [
            "",
            "ssh-rsa junk",
            "ssh-dss junk",
            "sk-ssh-ed25519@openssh.com junk",
            &format!("{KEY}\n{KEY}"),
            &"x".repeat(16385),
        ] {
            let mut value = json.clone();
            value["host_keys"] = serde_json::json!([key]);
            assert!(Identity::parse(&value.to_string()).is_err());
        }
        for (field, value) in [
            ("version", serde_json::json!(2)),
            ("address", serde_json::json!("127.0.0.1")),
            ("host_keys", serde_json::json!([])),
            ("host_keys", serde_json::json!(vec![KEY; 6])),
        ] {
            let mut json = json.clone();
            json[field] = value;
            assert!(Identity::parse(&json.to_string()).is_err());
        }
        assert!(Identity::parse(&" ".repeat(96 * 1024 + 1)).is_err());
        assert!(
            Identity::parse("10.231.2.3\n")
                .unwrap_err()
                .contains("update the hub")
        );
    }
}
