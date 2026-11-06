//! Host-only Assistant identity transport. Errors never include supplied values.
use crate::install_config::{OwnerAccess, Secret};
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub access: OwnerAccess,
    pub access_client_id: Secret,
    pub access_client_secret: Secret,
}
impl Identity {
    /// Parse without including supplied values in errors.
    /// # Errors
    /// Rejects oversized, malformed or unsupported identity input.
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        if text.len() > 16384 {
            return Err("operator identity input too large");
        }
        let identity: Self =
            serde_json::from_str(text).map_err(|_| "invalid operator identity JSON")?;
        identity.validate()?;
        Ok(identity)
    }
    /// Validate the closed transport without quoting credentials.
    /// # Errors
    /// Returns a static diagnostic on malformed input.
    pub fn validate(&self) -> Result<(), &'static str> {
        let id = self.access_client_id.expose();
        let secret = self.access_client_secret.expose();
        // Name the failing field only; never quote a value.
        if !self.access.valid() {
            return Err(
                "invalid operator Access identity: owner access (host, team, AUD or email)",
            );
        }
        if !id.ends_with(".access")
            || id.len() > 256
            || id.len() < 8
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        {
            return Err("invalid operator Access identity: client ID");
        }
        // Cloudflare's live secrets are not the documented 64-hex example; require
        // only a bounded, header-safe value (visible ASCII, no whitespace).
        if !(32..=512).contains(&secret.len()) || !secret.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("invalid operator Access identity: client secret");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_transport_and_redacted_errors() {
        let identity = Identity {
            access: OwnerAccess {
                hostname: "vegos.example.com".into(),
                team: "test".into(),
                audience: "a".repeat(64),
                email: "owner@example.com".into(),
            },
            access_client_id: "synthetic.access".to_owned().into(),
            access_client_secret: "b".repeat(64).into(),
        };
        let text = serde_json::to_string(&identity).unwrap();
        assert!(Identity::parse(&text).is_ok());
        // Live secrets need not be hex; any bounded visible-ASCII value is accepted.
        for live in ["Zx9_-+/=".repeat(8), "f".repeat(32), "g".repeat(512)] {
            assert!(
                Identity::parse(&text.replace(&"b".repeat(64), &live)).is_ok(),
                "{}",
                live.len()
            );
        }
        assert!(!format!("{identity:?}").contains(&"b".repeat(64)));
        let secret = |value: &str| text.replace(&"b".repeat(64), value);
        for (bad, field) in [
            (
                text.replace("synthetic.access", "bad\\nsecret"),
                "client ID",
            ),
            (secret("not-a-secret"), "client secret"),
            (secret(&"f".repeat(31)), "client secret"),
            (secret(&"e".repeat(513)), "client secret"),
            (
                secret(&format!("{} {}", "c".repeat(20), "d".repeat(20))),
                "client secret",
            ),
            // Header injection and non-header bytes: CR/LF, tab, DEL, non-ASCII.
            (
                secret(&format!("{}\\r\\nX-Injected: y", "c".repeat(32))),
                "client secret",
            ),
            (secret(&format!("{}\\t", "c".repeat(32))), "client secret"),
            (
                secret(&format!("{}\\u007f", "c".repeat(32))),
                "client secret",
            ),
            (secret(&format!("{}é", "c".repeat(32))), "client secret"),
        ] {
            let error = Identity::parse(&bad).unwrap_err();
            assert!(error.ends_with(field), "{error}");
            assert!(!error.contains("not-a-secret") && !error.contains("Injected"));
        }
        for bad in [
            text.replace("{\"access\":", "{\"bearer\":\"secret\",\"access\":"),
            "secret".repeat(16385),
        ] {
            assert!(Identity::parse(&bad).is_err());
        }
    }
}
