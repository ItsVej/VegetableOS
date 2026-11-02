//! Closed privileged adoption requests. No root key material crosses this interface.
use serde::{Deserialize, Serialize};
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mint {
    pub node_id: String,
}
impl Mint {
    #[must_use]
    pub fn valid(&self) -> bool {
        self.node_id.len() == 63
            && self.node_id.starts_with("node-")
            && self.node_id[5..]
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sign {
    pub domain: String,
    /// Exact domain-prefixed, length-framed transcript bytes.
    pub message: Vec<u8>,
}
impl Sign {
    #[must_use]
    pub fn valid(&self) -> bool {
        let sizes: &[usize] = match self.domain.as_str() {
            "VegetableOS/hub-adoption/v1\0" => &[36, 32, 32],
            "VegetableOS/hub-provision/v1\0" => &[32, 192_000],
            _ => return false,
        };
        let Some(mut bytes) = self.message.strip_prefix(self.domain.as_bytes()) else {
            return false;
        };
        for (i, max) in sizes.iter().enumerate() {
            let Some(prefix) = bytes.get(..8) else {
                return false;
            };
            let Ok(prefix) = <[u8; 8]>::try_from(prefix) else {
                return false;
            };
            let Ok(n) = usize::try_from(u64::from_be_bytes(prefix)) else {
                return false;
            };
            if n > *max || (i == 0 && n != *max) || (sizes.len() == 3 && n != *max) {
                return false;
            }
            let Some(rest) = bytes.get(8..).and_then(|b| b.get(n..)) else {
                return false;
            };
            bytes = rest;
        }
        bytes.is_empty()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closed_requests() {
        assert!(
            Mint {
                node_id: format!("node-{}", "a".repeat(58))
            }
            .valid()
        );
        for node_id in ["node-x", "../root", "node-", "node-ABC"] {
            assert!(
                !Mint {
                    node_id: node_id.into()
                }
                .valid()
            );
        }
        assert!(serde_json::from_str::<Mint>(r#"{"node_id":"node-x","extra":true}"#).is_err());
        assert!(
            serde_json::from_str::<Sign>(r#"{"domain":"x","message":[],"extra":true}"#).is_err()
        );
        assert!(
            !Sign {
                domain: "arbitrary".into(),
                message: vec![]
            }
            .valid()
        );
        let domain = "VegetableOS/hub-provision/v1\0".to_owned();
        let message = [
            domain.as_bytes(),
            &32u64.to_be_bytes(),
            &[0; 32],
            &3u64.to_be_bytes(),
            b"abc",
        ]
        .concat();
        assert!(
            Sign {
                domain: domain.clone(),
                message: message.clone()
            }
            .valid()
        );
        assert!(
            !Sign {
                domain,
                message: [message, vec![0]].concat()
            }
            .valid()
        );
    }
}

#[test]
fn exact_signing_domains_and_sizes() {
    use crate::authz::adoption::fields;
    let adoption = "VegetableOS/hub-adoption/v1\0";
    let provision = "VegetableOS/hub-provision/v1\0";
    let valid = |domain: &str, message| {
        Sign {
            domain: domain.into(),
            message,
        }
        .valid()
    };
    assert!(valid(
        adoption,
        fields(adoption.as_bytes(), &[&[0; 36], &[0; 32], &[0; 32]])
    ));
    for sizes in [[35, 32, 32], [36, 31, 32], [36, 32, 33]] {
        assert!(!valid(
            adoption,
            fields(
                adoption.as_bytes(),
                &[&vec![0; sizes[0]], &vec![0; sizes[1]], &vec![0; sizes[2]]]
            )
        ));
    }
    assert!(!valid(
        provision,
        fields(provision.as_bytes(), &[&[0; 31], b"abc"])
    ));
    assert!(!valid(
        provision,
        fields(provision.as_bytes(), &[&[0; 32], &vec![0; 192_001]])
    ));
    assert!(!valid(
        adoption,
        fields(provision.as_bytes(), &[&[0; 32], b"abc"])
    ));
    assert!(!valid(
        "VegetableOS hub identity v1\0",
        fields(b"VegetableOS hub identity v1\0", &[b"challenge"])
    ));
}
