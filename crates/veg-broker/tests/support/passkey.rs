#![allow(clippy::unwrap_used, clippy::expect_used)]
use openssl::{
    bn::BigNumContext,
    ec::{EcGroup, EcKey, PointConversionForm},
    hash::MessageDigest,
    nid::Nid,
    pkey::{PKey, Private},
    sign::Signer,
};
use serde_cbor_2::Value as Cbor;
use serde_json::json;
use std::{collections::BTreeMap, fs, os::unix::fs::PermissionsExt};
use veg_common::authz::{Operation, Store};
use webauthn_rs_core::proto::Base64UrlSafeData;
use webauthn_rs_core::proto::{PublicKeyCredential, RegisterPublicKeyCredential};
const RP: &str = "vegos.lodekennes.com";
const ORIGIN: &str = "https://vegos.lodekennes.com";
fn hash(data: &[u8]) -> Vec<u8> {
    ring::digest::digest(&ring::digest::SHA256, data)
        .as_ref()
        .to_vec()
}
fn auth_data(rp: &str, flags: u8, counter: u32) -> Vec<u8> {
    let mut a = hash(rp.as_bytes());
    a.push(flags);
    a.extend_from_slice(&counter.to_be_bytes());
    a
}
pub struct Fixture {
    _dir: tempfile::TempDir,
    pub store: Store,
    key: PKey<Private>,
    ed: bool,
}
impl Fixture {
    pub fn new(ed: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let mut store = Store::open(dir.path(), "node-a").unwrap();
        let key = if ed {
            PKey::generate_ed25519().unwrap()
        } else {
            PKey::from_ec_key(
                EcKey::generate(&EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap()).unwrap(),
            )
            .unwrap()
        };
        let response = registration(&mut store, &key, ed);
        store.registration_finish(&response, None).unwrap();
        Self {
            _dir: dir,
            store,
            key,
            ed,
        }
    }
    fn sign(
        &self,
        op: &Operation,
        rp: &str,
        origin: &str,
        typ: &str,
        flags: u8,
        counter: u32,
    ) -> PublicKeyCredential {
        let client=serde_json::to_vec(&json!({"type":typ,"challenge":Base64UrlSafeData::from(op.digest().to_vec()),"origin":origin})).unwrap();
        self.sign_client(&client, rp, flags, counter)
    }
    fn sign_client(&self, client: &[u8], rp: &str, flags: u8, counter: u32) -> PublicKeyCredential {
        self.sign_data(client, &auth_data(rp, flags, counter))
    }
    fn sign_data(&self, client: &[u8], a: &[u8]) -> PublicKeyCredential {
        let mut message = a.to_vec();
        message.extend(hash(client));
        let mut signer = if self.ed {
            Signer::new_without_digest(&self.key).unwrap()
        } else {
            Signer::new(MessageDigest::sha256(), &self.key).unwrap()
        };
        let signature = signer.sign_oneshot_to_vec(&message).unwrap();
        serde_json::from_value(json!({"id":Base64UrlSafeData::from(hash(&self.key.public_key_to_der().unwrap())),"rawId":hash(&self.key.public_key_to_der().unwrap()),"type":"public-key","response":{"clientDataJSON":client,"authenticatorData":a,"signature":signature},"extensions":{}})).unwrap()
    }
    pub fn good(&self, op: &Operation, counter: u32) -> PublicKeyCredential {
        self.sign(op, RP, ORIGIN, "webauthn.get", 5, counter)
    }
}
fn registration(store: &mut Store, key: &PKey<Private>, ed: bool) -> RegisterPublicKeyCredential {
    let cose = if ed {
        BTreeMap::from([
            (Cbor::Integer(1), Cbor::Integer(1)),
            (Cbor::Integer(3), Cbor::Integer(-8)),
            (Cbor::Integer(-1), Cbor::Integer(6)),
            (
                Cbor::Integer(-2),
                Cbor::Bytes(key.raw_public_key().unwrap()),
            ),
        ])
    } else {
        let ec = key.ec_key().unwrap();
        let mut ctx = BigNumContext::new().unwrap();
        let bytes = ec
            .public_key()
            .to_bytes(ec.group(), PointConversionForm::UNCOMPRESSED, &mut ctx)
            .unwrap();
        BTreeMap::from([
            (Cbor::Integer(1), Cbor::Integer(2)),
            (Cbor::Integer(3), Cbor::Integer(-7)),
            (Cbor::Integer(-1), Cbor::Integer(1)),
            (Cbor::Integer(-2), Cbor::Bytes(bytes[1..33].to_vec())),
            (Cbor::Integer(-3), Cbor::Bytes(bytes[33..].to_vec())),
        ])
    };
    let challenge = store.registration_start(RP, ORIGIN).unwrap();
    let client=serde_json::to_vec(&json!({"type":"webauthn.create","challenge":challenge.public_key.challenge,"origin":ORIGIN})).unwrap();
    let mut a = auth_data(RP, 0x45, 0);
    a.extend_from_slice(&[0; 16]);
    a.extend_from_slice(&32u16.to_be_bytes());
    a.extend(hash(&key.public_key_to_der().unwrap()));
    a.extend(serde_cbor_2::to_vec(&Cbor::Map(cose)).unwrap());
    let obj = Cbor::Map(BTreeMap::from([
        (Cbor::Text("fmt".into()), Cbor::Text("none".into())),
        (Cbor::Text("attStmt".into()), Cbor::Map(BTreeMap::new())),
        (Cbor::Text("authData".into()), Cbor::Bytes(a)),
    ]));
    let response: RegisterPublicKeyCredential=serde_json::from_value(json!({"id":Base64UrlSafeData::from(hash(&key.public_key_to_der().unwrap())),"rawId":hash(&key.public_key_to_der().unwrap()),"type":"public-key","response":{"clientDataJSON":client,"attestationObject":serde_cbor_2::to_vec(&obj).unwrap()},"extensions":{}})).unwrap();
    response
}
