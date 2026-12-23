#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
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
use webauthn_rs_core::proto::Base64UrlSafeData;
const RP: &str = "vegos.example.com";
const ORIGIN: &str = "https://vegos.example.com";
fn hash(data: &[u8]) -> Vec<u8> {
    ring::digest::digest(&ring::digest::SHA256, data)
        .as_ref()
        .to_vec()
}
fn op() -> Operation {
    Operation {
        kind: "restore".into(),
        node: "node-a".into(),
        target: "project".into(),
        parameters: BTreeMap::from([("snapshot".into(), "clean-1-0".into())]),
        id: [42; 32],
        expires: 200,
    }
}
fn auth_data(rp: &str, flags: u8, counter: u32) -> Vec<u8> {
    let mut a = hash(rp.as_bytes());
    a.push(flags);
    a.extend_from_slice(&counter.to_be_bytes());
    a
}
struct Fixture {
    dir: tempfile::TempDir,
    store: Store,
    key: PKey<Private>,
    ed: bool,
}
impl Fixture {
    fn new(ed: bool) -> Self {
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
            dir,
            store,
            key,
            ed,
        }
    }
    fn issue(&mut self) -> Operation {
        self.store
            .issue_at("restore", "project", op().parameters, 100, 100)
            .unwrap()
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
    fn good(&self, op: &Operation, counter: u32) -> PublicKeyCredential {
        self.sign(op, RP, ORIGIN, "webauthn.get", 5, counter)
    }
}
#[test]
fn positive_p256_and_ed25519() {
    for ed in [false, true] {
        let mut f = Fixture::new(ed);
        let o = f.issue();
        let a = f.good(&o, 1);
        f.store.consume_at(&o, &a, 100).unwrap();
    }
}
macro_rules! negative {
    ($name:ident,$rp:expr,$origin:expr,$typ:expr,$flags:expr) => {
        #[test]
        fn $name() {
            for ed in [false, true] {
                let mut f = Fixture::new(ed);
                let o = f.issue();
                let a = f.sign(&o, $rp, $origin, $typ, $flags, 1);
                assert!(f.store.consume_at(&o, &a, 100).is_err());
            }
        }
    };
}
negative!(wrong_origin, RP, "https://guest.example", "webauthn.get", 5);
negative!(parent_domain_rp, "example.com", ORIGIN, "webauthn.get", 5);
negative!(wrong_type, RP, ORIGIN, "webauthn.create", 5);
negative!(missing_uv, RP, ORIGIN, "webauthn.get", 1);
negative!(missing_up, RP, ORIGIN, "webauthn.get", 4);
#[test]
fn replay_and_reopen() {
    for ed in [false, true] {
        let mut f = Fixture::new(ed);
        let o = f.issue();
        let a = f.good(&o, 0);
        assert_eq!(
            f.store
                .consume_checked(&o, &a, || Err("state drift".into()))
                .unwrap_err()
                .to_string(),
            "state drift"
        );
        f.store.consume_at(&o, &a, 100).unwrap();
        assert_eq!(
            f.store
                .consume_checked(&o, &a, || panic!(
                    "replay must fail before drift validation"
                ))
                .unwrap_err()
                .to_string(),
            "approval already consumed"
        );
        drop(f.store);
        f.store = Store::open(f.dir.path(), "node-a").unwrap();
        assert!(f.store.consume_at(&o, &a, 100).is_err());
    }
}
#[test]
fn expired() {
    for ed in [false, true] {
        let mut f = Fixture::new(ed);
        let o = f.issue();
        let a = f.good(&o, 1);
        assert!(f.store.consume_at(&o, &a, 200).is_err());
    }
}
#[test]
fn digest_mismatch_every_field() {
    for ed in [false, true] {
        let mut f = Fixture::new(ed);
        let o = f.issue();
        let a = f.good(&o, 1);
        for field in 0..7 {
            let mut changed = o.clone();
            match field {
                0 => changed.kind.push('x'),
                1 => changed.node.push('x'),
                2 => changed.target.push('x'),
                3 => {
                    changed.parameters.insert("x".into(), "y".into());
                }
                4 => changed.id[0] ^= 1,
                5 => changed.expires += 1,
                _ => *changed.parameters.get_mut("snapshot").unwrap() = "other".into(),
            }
            assert!(f.store.consume_at(&changed, &a, 100).is_err());
        }
    }
}
#[test]
fn unpinned_key() {
    for ed in [false, true] {
        let mut f = Fixture::new(ed);
        let other = Fixture::new(ed);
        let o = f.issue();
        let a = other.good(&o, 1);
        assert!(f.store.consume_at(&o, &a, 100).is_err());
    }
}
#[test]
fn counter_regression() {
    for ed in [false, true] {
        let mut f = Fixture::new(ed);
        let mut o = f.issue();
        let a = f.good(&o, 8);
        f.store.consume_at(&o, &a, 100).unwrap();
        o = f.issue();
        let a = f.good(&o, 7);
        assert!(f.store.consume_at(&o, &a, 100).is_err());
        drop(f.store);
        f.store = Store::open(f.dir.path(), "node-a").unwrap();
        let a = f.good(&o, 8);
        assert!(f.store.consume_at(&o, &a, 100).is_err());
    }
}
#[test]
fn malformed_client_data() {
    for ed in [false, true] {
        let mut f = Fixture::new(ed);
        let o = f.issue();
        let a = f.sign_client(b"{", RP, 5, 1);
        assert!(f.store.consume_at(&o, &a, 100).is_err());
    }
}
#[test]
fn malformed_cbor() {
    for ed in [false, true] {
        let mut f = Fixture::new(ed);
        let o = f.issue();
        let client=serde_json::to_vec(&json!({"type":"webauthn.get","challenge":Base64UrlSafeData::from(o.digest().to_vec()),"origin":ORIGIN})).unwrap();
        let mut raw = auth_data(RP, 0x85, 1);
        raw.push(0xff);
        let a = f.sign_data(&client, &raw);
        assert!(f.store.consume_at(&o, &a, 100).is_err());
    }
}
#[test]
fn rotation_requires_old_key_and_survives_restart() {
    for ed in [false, true] {
        let mut f = Fixture::new(ed);
        let new = Fixture::new(ed);
        let response = registration(&mut f.store, &new.key, ed);
        assert!(f.store.registration_finish(&response, None).is_err());
        let rotation = f.store.rotation_operation(&response).unwrap();
        assert_eq!(rotation.parameters["rp_id"], RP);
        assert_eq!(rotation.parameters["origin"], ORIGIN);
        let forged = new.good(&rotation, 1);
        assert!(
            f.store
                .registration_finish(&response, Some((&rotation, &forged)))
                .is_err()
        );
        let signed = f.good(&rotation, 1);
        f.store
            .registration_finish(&response, Some((&rotation, &signed)))
            .unwrap();
        drop(f.store);
        f.store = Store::open(f.dir.path(), "node-a").unwrap();
        let o = f.issue();
        let old = f.good(&o, 2);
        assert!(f.store.consume_at(&o, &old, 100).is_err());
        f.store.consume_at(&o, &new.good(&o, 1), 100).unwrap();
    }
}
#[test]
fn digest_golden() {
    // Independently computed: python3 -c 'import hashlib,struct; f=lambda s:struct.pack(">Q",len(s))+s; print(hashlib.sha256(b"VegetableOS/owner-approval/v1\0"+b"".join(map(f,[b"restore",b"node-a",b"project"]))+struct.pack(">Q",1)+f(b"snapshot")+f(b"clean-1-0")+bytes([42])*32+struct.pack(">Q",200)).hexdigest())'

    let o = op();
    assert_eq!(
        hex(&o.digest()),
        "dc9156ba00fa142a2eed770e63ad1667418bfe7009f2d404c068ac4fb529612d"
    );
    let mut first = o.clone();
    first.parameters.insert("a".into(), "b".into());
    let mut second = o;
    second.parameters = BTreeMap::from([
        ("a".into(), "b".into()),
        ("snapshot".into(), "clean-1-0".into()),
    ]);
    assert_eq!(first.digest(), second.digest());
}

fn registration(store: &mut Store, key: &PKey<Private>, ed: bool) -> RegisterPublicKeyCredential {
    let challenge = store.registration_start(RP, ORIGIN).unwrap();
    registration_response(key, ed, &challenge)
}
fn registration_response(
    key: &PKey<Private>,
    ed: bool,
    challenge: &CreationChallengeResponse,
) -> RegisterPublicKeyCredential {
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

negative!(
    origin_slash,
    RP,
    "https://vegos.example.com/",
    "webauthn.get",
    5
);
negative!(
    origin_port,
    RP,
    "https://vegos.example.com:443",
    "webauthn.get",
    5
);
negative!(
    origin_uppercase,
    RP,
    "https://VEGOS.example.com",
    "webauthn.get",
    5
);
#[test]
fn cross_origin_and_top_origin() {
    for extra in [json!({"crossOrigin":true}), json!({"topOrigin":ORIGIN})] {
        let mut f = Fixture::new(false);
        let o = f.issue();
        let mut client = json!({"type":"webauthn.get","challenge":Base64UrlSafeData::from(o.digest().to_vec()),"origin":ORIGIN});
        client
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let a = f.sign_client(&serde_json::to_vec(&client).unwrap(), RP, 5, 0);
        assert!(f.store.consume_at(&o, &a, 100).is_err());
    }
}
#[test]
fn pending_ids_expiry_and_ttl() {
    let mut f = Fixture::new(false);
    let unissued = op();
    assert!(
        f.store
            .consume_at(&unissued, &f.good(&unissued, 0), 100)
            .is_err()
    );
    assert!(
        f.store
            .issue("restore", "p", BTreeMap::new(), MAX_TTL + 1)
            .is_err()
    );
    let mut future = f.issue();
    future.expires = u64::MAX;
    assert!(
        f.store
            .consume_at(&future, &f.good(&future, 0), 100)
            .is_err()
    );
    let o = f.issue();
    assert!(f.store.consume_at(&o, &f.good(&o, 0), 200).is_err());
}
#[test]
fn two_store_handles_race() {
    let mut f = Fixture::new(false);
    let o = f.issue();
    let a = f.good(&o, 0);
    let mut other = Store::open(f.dir.path(), "node-a").unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let b = barrier.clone();
    let op = o.clone();
    let assertion = a.clone();
    let thread = std::thread::spawn(move || {
        b.wait();
        other.consume_at(&op, &assertion, 100).is_ok()
    });
    barrier.wait();
    let first = f.store.consume_at(&o, &a, 100).is_ok();
    assert_ne!(first, thread.join().unwrap());
}
#[test]
fn store_rejects_unsafe_paths() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("state");
    drop(Store::open(&dir, "node-a").unwrap());
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Store::open(&dir, "node-a").is_err());
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let link = root.path().join("link");
    symlink(&dir, &link).unwrap();
    assert!(Store::open(&link, "node-a").is_err());
    let db = dir.join("owner.sqlite3");
    fs::set_permissions(&db, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(Store::open(&dir, "node-a").is_err());
    fs::rename(&db, dir.join("real")).unwrap();
    symlink(dir.join("real"), &db).unwrap();
    assert!(Store::open(&dir, "node-a").is_err());
}
#[test]
fn registration_negatives() {
    for case in 0..3 {
        let mut f = Fixture::new(false);
        let other = Fixture::new(false);
        let mut response = registration(&mut f.store, &other.key, false);
        if case == 0 {
            let mut client: serde_json::Value =
                serde_json::from_slice(response.response.client_data_json.as_ref()).unwrap();
            client["origin"] = json!("https://guest.example");
            response.response.client_data_json = serde_json::to_vec(&client).unwrap().into();
        } else if case == 1 {
            let mut attestation: Cbor =
                serde_cbor_2::from_slice(response.response.attestation_object.as_ref()).unwrap();
            let Cbor::Map(ref mut fields) = attestation else {
                panic!("expected attestation map")
            };
            let Some(Cbor::Bytes(data)) = fields.get_mut(&Cbor::Text("authData".into())) else {
                panic!("expected authData")
            };
            data[..32].copy_from_slice(&hash(b"other.example"));
            response.response.attestation_object =
                serde_cbor_2::to_vec(&attestation).unwrap().into();
        } else {
            f.store
                .db
                .execute("UPDATE registration SET expires=0", [])
                .unwrap();
        }
        assert!(f.store.rotation_operation(&response).is_err());
    }
}
#[test]
fn stable_handle_exclusion_and_import() {
    let mut f = Fixture::new(false);
    let options = f.store.registration_start(RP, ORIGIN).unwrap();
    let options = serde_json::to_value(options).unwrap();
    assert_eq!(
        options["publicKey"]["excludeCredentials"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let mut second = Store::open(dir.path(), "node-b").unwrap();
    second.pin_owner(&f.store.export_owner().unwrap()).unwrap();
    assert!(second.pin_owner(&f.store.export_owner().unwrap()).is_err());
    let options2 = serde_json::to_value(second.registration_start(RP, ORIGIN).unwrap()).unwrap();
    assert_eq!(
        options["publicKey"]["user"]["id"],
        options2["publicKey"]["user"]["id"]
    );
    let o = second
        .issue_at("restore", "p", BTreeMap::new(), 100, 100)
        .unwrap();
    second.consume_at(&o, &f.good(&o, 0), 100).unwrap();
}

#[test]
fn snapshot_a_assertion_cannot_restore_snapshot_b() {
    let mut f = Fixture::new(false);
    let a = f.issue();
    let assertion = f.good(&a, 0);
    let mut b = a.clone();
    b.parameters.insert("snapshot".into(), "snapshot-b".into());
    assert!(f.store.consume_at(&b, &assertion, 100).is_err());
    f.store.consume_at(&a, &assertion, 100).unwrap();
}

#[test]
fn signed_pending_b_cannot_approve_pending_a() {
    for ed in [false, true] {
        let mut f = Fixture::new(ed);
        let a = f.issue();
        let b = f.issue();
        assert_ne!(a.digest(), b.digest());
        let signed_b = f.good(&b, 0);
        let error = f.store.consume_at(&a, &signed_b, 100).unwrap_err();
        assert!(
            matches!(
                error.downcast_ref::<webauthn_rs_core::error::WebauthnError>(),
                Some(webauthn_rs_core::error::WebauthnError::MismatchedChallenge)
            ),
            "expected challenge rejection, got {error}"
        );
        // Failed verification leaves both pending rows and the counter untouched.
        f.store.consume_at(&a, &f.good(&a, 0), 100).unwrap();
        f.store.consume_at(&b, &signed_b, 100).unwrap();
    }
}

#[test]
fn consumed_id_rejects_reappearing_pending_row() {
    let mut f = Fixture::new(false);
    let o = f.issue();
    let signed = f.good(&o, 0);
    f.store.consume_at(&o, &signed, 100).unwrap();
    f.store
        .db
        .execute(
            "INSERT INTO pending VALUES (?1,?2)",
            params![o.id.as_slice(), serde_json::to_string(&o).unwrap()],
        )
        .unwrap();
    assert_eq!(
        f.store
            .consume_at(&o, &signed, 100)
            .unwrap_err()
            .to_string(),
        "approval already consumed"
    );
}

#[test]
fn issue_prunes_only_expired_pending_rows() {
    let mut f = Fixture::new(false);
    let expired = f.issue(); // expires at 200
    let live = f
        .store
        .issue_at("restore", "project", op().parameters, 200, 100)
        .unwrap();
    let new = f
        .store
        .issue_at("restore", "project", op().parameters, 100, 200)
        .unwrap();
    let count: i64 = f
        .store
        .db
        .query_row("SELECT COUNT(*) FROM pending", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 2);
    let expired_exists: bool = f
        .store
        .db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pending WHERE id=?1)",
            [expired.id.as_slice()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!expired_exists);
    f.store.consume_at(&live, &f.good(&live, 0), 200).unwrap();
    f.store.consume_at(&new, &f.good(&new, 0), 200).unwrap();
}

#[test]
fn egress_and_publish_actions_require_exact_live_single_use_owner_assertions() {
    for kind in ["egress", "publish"] {
        let mut f = Fixture::new(false);
        let parameters = if kind == "egress" {
            BTreeMap::from([
                ("workspace".into(), "project".into()),
                ("host".into(), "example.com".into()),
                ("port".into(), "443".into()),
                ("expiry".into(), "200".into()),
            ])
        } else {
            BTreeMap::from([
                ("operation_digest".into(), "a".repeat(64)),
                ("request".into(), "publish-1".into()),
            ])
        };
        let op = f
            .store
            .issue_at(kind, "project", parameters, 100, 100)
            .unwrap();
        let assertion = f.good(&op, 1);
        for key in op.parameters.keys() {
            let mut wrong = op.clone();
            wrong.parameters.insert(key.clone(), "wrong".into());
            assert!(f.store.consume_at(&wrong, &assertion, 100).is_err());
        }
        assert!(f.store.consume_at(&op, &assertion, 200).is_err());
        let guest = Fixture::new(false);
        assert!(f.store.consume_at(&op, &guest.good(&op, 1), 100).is_err());
        let mut fabricated = op.clone();
        fabricated.id = [99; 32];
        assert!(
            f.store
                .consume_at(&fabricated, &f.good(&fabricated, 1), 100)
                .is_err()
        );
        let mut actions = 0;
        f.store
            .consume_at(&op, &assertion, 100)
            .map(|()| actions += 1)
            .unwrap();
        assert!(
            f.store
                .consume_at(&op, &assertion, 100)
                .map(|()| actions += 1)
                .is_err()
        );
        assert_eq!(actions, 1);
    }
}

#[test]
fn shared_operation_digest_vectors() {
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("../../fixtures/operation-digests.json")).unwrap();
    for vector in vectors.as_array().unwrap() {
        let operation: Operation = serde_json::from_value(vector["operation"].clone()).unwrap();
        assert_eq!(
            crate::identity::hex(&operation.digest()),
            vector["digest"].as_str().unwrap(),
            "{}",
            vector["name"]
        );
    }
}

#[test]
fn sign_in_cannot_approve_an_operation() {
    let mut f = Fixture::new(false);
    let op = f.issue();
    let challenge = vec![91; 48];
    assert!(f.store.sign_in_options(RP, ORIGIN, &op.digest()).is_err());
    assert!(
        f.store
            .sign_in_options("wrong.example", ORIGIN, &challenge)
            .is_err()
    );
    assert!(f.store.sign_in_options(RP, ORIGIN, &challenge).is_ok());
    let client = serde_json::to_vec(&json!({"type":"webauthn.get","challenge":Base64UrlSafeData::from(challenge.clone()),"origin":ORIGIN})).unwrap();
    let assertion = f.sign_client(&client, RP, 5, 1);
    assert!(f.store.consume_at(&op, &assertion, 100).is_err());
    f.store
        .verify_sign_in(
            RP,
            ORIGIN,
            &challenge,
            serde_json::to_value(&assertion).unwrap(),
        )
        .unwrap();
    // Signing in did not consume the pending operation, and cannot replace its assertion.
    assert!(f.store.consume_at(&op, &assertion, 100).is_err());
    let approval = f.good(&op, 2);
    f.store.consume_at(&op, &approval, 100).unwrap();
}

#[test]
fn media_bootstrap_registers_once_and_refuses_wrong_expired_locked_and_replayed_codes() {
    let capture = TraceCapture::default();
    let _guard = tracing::subscriber::set_default(capture.clone());
    let code = "dead-beef-0123-4567-89ab-cdef-0123-4567";
    for mode in 0..4 {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let mut store = Store::open(dir.path(), "hub").unwrap();
        let config = crate::bootstrap::Bootstrap {
            hash: crate::bootstrap::hash(code).unwrap(),
            expires: if mode == 1 { 1 } else { now().unwrap() + 1000 },
            replaces: None,
        };
        if mode == 1 {
            assert!(store.bootstrap_start(&config, code, RP, ORIGIN).is_err());
            continue;
        }
        if mode == 2 {
            for _ in 0..5 {
                let error = store
                    .bootstrap_start(&config, "00000000000000000000000000000000", RP, ORIGIN)
                    .unwrap_err()
                    .to_string();
                assert!(!error.contains("00000000000000000000000000000000"));
                assert!(!error.contains(code));
            }
            drop(store);
            let mut store = Store::open(dir.path(), "hub").unwrap();
            assert!(store.bootstrap_start(&config, code, RP, ORIGIN).is_err());
            continue;
        }
        let options = store.bootstrap_start(&config, code, RP, ORIGIN).unwrap();
        let key = PKey::generate_ed25519().unwrap();
        if mode == 3 {
            // Root-console registration wins; media bootstrap cannot replace it.
            let local = store.registration_start(RP, ORIGIN).unwrap();
            let response = registration_response(&key, true, &local);
            store.registration_finish(&response, None).unwrap();
            assert!(store.bootstrap_start(&config, code, RP, ORIGIN).is_err());
            assert!(
                store
                    .bootstrap_finish(&config, &response, || Ok(()))
                    .is_err()
            );
            continue;
        }
        let stale = registration_response(&key, true, &options);
        let options = store.bootstrap_start(&config, code, RP, ORIGIN).unwrap();
        assert!(store.bootstrap_finish(&config, &stale, || Ok(())).is_err());
        let response = registration_response(&key, true, &options);
        store
            .bootstrap_finish(&config, &response, || Ok(()))
            .unwrap();
        assert!(store.has_owner().unwrap());
        assert!(
            store
                .bootstrap_finish(&config, &response, || Ok(()))
                .is_err()
        );
        assert!(store.bootstrap_start(&config, code, RP, ORIGIN).is_err());
    }
    let logs = capture.0.lock().unwrap();
    assert!(!logs.contains(code));
    assert!(!logs.contains("00000000000000000000000000000000"));
}

// Capture all tracing fields, including WebAuthn library diagnostics.
#[derive(Clone, Default)]
struct TraceCapture(std::sync::Arc<std::sync::Mutex<String>>);
impl tracing::Subscriber for TraceCapture {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        struct Visitor<'a>(&'a mut String);
        impl tracing::field::Visit for Visitor<'_> {
            fn record_debug(&mut self, _: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                use std::fmt::Write;
                write!(self.0, "{value:?}").unwrap();
            }
        }
        event.record(&mut Visitor(&mut self.0.lock().unwrap()));
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

#[test]
fn bootstrap_canonicalization_and_malformed_input_do_not_burn_attempts() {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let mut store = Store::open(dir.path(), "hub").unwrap();
    let code = "deadbeef0123456789abcdef01234567";
    let config = crate::bootstrap::Bootstrap {
        hash: crate::bootstrap::hash(code).unwrap(),
        expires: now().unwrap() + 1000,
        replaces: None,
    };
    let local = store.registration_start(RP, ORIGIN).unwrap();
    let key = PKey::generate_ed25519().unwrap();
    assert!(
        store
            .bootstrap_finish(&config, &registration_response(&key, true, &local), || Ok(
                ()
            ))
            .is_err()
    );
    for malformed in ["", "bad", "z".repeat(32).as_str(), &"a".repeat(33)] {
        assert!(
            store
                .bootstrap_start(&config, malformed, RP, ORIGIN)
                .is_err()
        );
        assert_eq!(store.bootstrap_attempts_left().unwrap(), 5);
    }
    for valid in [
        code.to_uppercase(),
        "dead-beef-0123-4567-89ab-cdef-0123-4567".into(),
        "dead beef 0123 4567 89ab cdef 0123 4567".into(),
        format!("{code}\n"),
    ] {
        let options = store.bootstrap_start(&config, &valid, RP, ORIGIN).unwrap();
        assert!(serde_json::to_value(options).unwrap()["publicKey"]["challenge"].is_string());
    }
    assert_eq!(store.bootstrap_attempts_left().unwrap(), 5);
}

#[test]
fn concurrent_bootstrap_starts_only_latest_can_finish() {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let config = crate::bootstrap::Bootstrap {
        hash: crate::bootstrap::hash("0123456789abcdef0123456789abcdef").unwrap(),
        expires: now().unwrap() + 1000,
        replaces: None,
    };
    let jobs: Vec<_> = (0..2)
        .map(|_| {
            let mut store = Store::open(dir.path(), "hub").unwrap();
            let (barrier, config) = (barrier.clone(), config.clone());
            std::thread::spawn(move || {
                barrier.wait();
                store
                    .bootstrap_start(&config, "0123456789abcdef0123456789abcdef", RP, ORIGIN)
                    .unwrap()
            })
        })
        .collect();
    let options: Vec<_> = jobs.into_iter().map(|j| j.join().unwrap()).collect();
    let mut store = Store::open(dir.path(), "hub").unwrap();
    let state: String = store
        .db
        .query_row("SELECT value FROM bootstrap_ceremony WHERE id=1", [], |r| {
            r.get(0)
        })
        .unwrap();
    let key = PKey::generate_ed25519().unwrap();
    let latest = options
        .iter()
        .position(|o| {
            state.contains(
                &serde_json::to_value(o).unwrap()["publicKey"]["challenge"]
                    .as_str()
                    .unwrap()
                    .to_string(),
            )
        })
        .unwrap();
    assert!(
        store
            .bootstrap_finish(
                &config,
                &registration_response(&key, true, &options[1 - latest]),
                || Ok(())
            )
            .is_err()
    );
    store
        .bootstrap_finish(
            &config,
            &registration_response(&key, true, &options[latest]),
            || Ok(()),
        )
        .unwrap();
}

#[test]
fn changeset_exact_diff_requires_node_passkey_and_rejects_replay() {
    let mut f = Fixture::new(false);
    let parameters = BTreeMap::from([(
        "canonical_diff".into(),
        "{\"ports\":[8080],\"recipe_digest\":\"pinned\"}".into(),
    )]);
    let o = f
        .store
        .issue_at("change-set", "bot", parameters, 100, 100)
        .unwrap();
    let assertion = f.good(&o, 1);
    let mut drifted = o.clone();
    drifted
        .parameters
        .insert("canonical_diff".into(), "{\"ports\":[22]}".into());
    assert!(f.store.consume_at(&drifted, &assertion, 100).is_err());
    f.store.consume_at(&o, &assertion, 100).unwrap();
    assert!(f.store.consume_at(&o, &assertion, 100).is_err());
}

#[test]
fn separate_sign_in_counters_and_root_pin_refresh() {
    let f = Fixture::new(false);
    let tmp = tempfile::tempdir().unwrap();
    let mut sign_in = Store::open(&tmp.path().join("sign-in"), "hub-sign-in").unwrap();
    let pin = f.store.export_owner().unwrap();
    sign_in.sync_sign_in_owner(&pin).unwrap();
    let challenge = [42; 48];
    let verified = sign_in.verify_sign_in(RP, ORIGIN, &challenge, serde_json::to_value(f.sign_client(&serde_json::to_vec(&json!({"type":"webauthn.get","challenge":Base64UrlSafeData::from(challenge.to_vec()),"origin":ORIGIN})).unwrap(), RP, 5, 1)).unwrap()).unwrap();
    let after = serde_json::to_value(sign_in.export_owner().unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(f.store.export_owner().unwrap()).unwrap(),
        serde_json::to_value(&pin).unwrap()
    );
    sign_in.sync_sign_in_owner(&pin).unwrap();
    assert_eq!(
        serde_json::to_value(sign_in.export_owner().unwrap()).unwrap(),
        after
    );
    let other = Fixture::new(false);
    let next = other.store.export_owner().unwrap();
    sign_in.sync_sign_in_owner(&next).unwrap();
    assert_eq!(
        serde_json::to_value(sign_in.export_owner().unwrap()).unwrap(),
        serde_json::to_value(next).unwrap()
    );
    // A sign-in counts for the passkey that signed it, also when another one is pinned by now.
    verified.matches_media(&pin.media_pin().unwrap()).unwrap();
}

#[test]
fn adoption_transaction_replay_expiry_replacement_and_receipt() {
    for ed in [false, true] {
        let f = Fixture::new(ed);
        let pin = f.store.export_owner().unwrap();
        let mut media = pin.media_pin().unwrap();
        pin.matches_media(&media).unwrap();
        media.origin = "https://other.example.com".into();
        assert!(pin.matches_media(&media).is_err());
        let other = Fixture::new(ed).store.export_owner().unwrap();
        assert!(other.matches_media(&pin.media_pin().unwrap()).is_err());
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let mut store = Store::open(dir.path(), "node-b").unwrap();
        let mut batch = op();
        batch.kind = "adopt".into();
        batch.node = "batch".into();
        batch.target = "fleet".into();
        let assertion = serde_json::to_value(f.good(&batch, 1)).unwrap();
        assert!(
            store
                .adopt(&pin, &batch, assertion.clone(), b"receipt", 200)
                .is_err()
        );
        assert!(!store.has_owner().unwrap());
        store
            .adopt(&pin, &batch, assertion.clone(), b"receipt", 100)
            .unwrap();
        drop(store);
        let mut store = Store::open(dir.path(), "node-b").unwrap();
        assert!(
            store
                .adopt(&pin, &batch, assertion.clone(), b"receipt", 100)
                .is_err()
        );
        assert!(
            store
                .adopt(&other, &batch, assertion.clone(), b"receipt", 100)
                .is_err()
        );
        let receipt: Vec<u8> = store
            .db
            .query_row("SELECT payload FROM adoption_receipt", [], |r| r.get(0))
            .unwrap();
        assert_eq!(receipt, b"receipt");
        // Even a damaged/recreated owner row cannot revive the consumed ID.
        store.db.execute("DELETE FROM owner", []).unwrap();
        assert!(
            store
                .adopt(&pin, &batch, assertion, b"receipt", 100)
                .is_err()
        );
        assert!(!store.has_owner().unwrap());
    }
}

#[test]
fn concurrent_adopters_have_exactly_one_durable_winner() {
    let first = Fixture::new(true);
    let second = Fixture::new(true);
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let mut one = Store::open(dir.path(), "node-b").unwrap();
    let mut two = Store::open(dir.path(), "node-b").unwrap();
    let mut batch = op();
    batch.kind = "adopt".into();
    batch.node = "batch".into();
    batch.target = "fleet".into();
    let pin1 = first.store.export_owner().unwrap();
    let pin2 = second.store.export_owner().unwrap();
    let assertion1 = serde_json::to_value(first.good(&batch, 1)).unwrap();
    let assertion2 = serde_json::to_value(second.good(&batch, 1)).unwrap();
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            barrier.wait();
            one.adopt(&pin1, &batch, assertion1, b"first", 100).is_ok()
        });
        let b = scope.spawn(|| {
            barrier.wait();
            two.adopt(&pin2, &batch, assertion2, b"second", 100).is_ok()
        });
        assert_ne!(a.join().unwrap(), b.join().unwrap());
    });
    drop(one);
    drop(two);
    let store = Store::open(dir.path(), "node-b").unwrap();
    let winner = store.export_owner().unwrap();
    let receipt = store.adoption_receipt().unwrap().unwrap();
    match receipt.as_slice() {
        b"first" => winner.matches_media(&pin1.media_pin().unwrap()).unwrap(),
        b"second" => winner.matches_media(&pin2.media_pin().unwrap()).unwrap(),
        _ => panic!("unexpected receipt"),
    }
}

#[test]
fn fleet_update_batch_verified_independently_and_replay_refused() {
    let mut first = Fixture::new(false);
    let dir = tempfile::tempdir().unwrap();
    let mut second = Store::open(&dir.path().join("auth"), "node-b").unwrap();
    second
        .pin_owner(&first.store.export_owner().unwrap())
        .unwrap();
    let op = first
        .store
        .issue_update(BTreeMap::from([
            ("nodes".into(), "[\"node-a\",\"node-b\"]".into()),
            ("version".into(), "v1".into()),
            ("image_digest".into(), "a".repeat(64)),
            ("manifest_digest".into(), "b".repeat(64)),
        ]))
        .unwrap();
    let assertion = first.good(&op, 1);
    first.store.consume_update(&op, &assertion).unwrap();
    second.consume_update(&op, &assertion).unwrap();
    assert!(first.store.consume_update(&op, &assertion).is_err());
    assert!(second.consume_update(&op, &assertion).is_err());
    let other = tempfile::tempdir().unwrap();
    let mut excluded = Store::open(&other.path().join("auth"), "node-c").unwrap();
    excluded
        .pin_owner(&first.store.export_owner().unwrap())
        .unwrap();
    assert!(excluded.consume_update(&op, &assertion).is_err());
}

#[test]
fn fleet_update_expiry_between_nodes_refuses_the_same_signed_batch() {
    let mut first = Fixture::new(false);
    let dir = tempfile::tempdir().unwrap();
    let mut second = Store::open(&dir.path().join("auth"), "node-b").unwrap();
    second
        .pin_owner(&first.store.export_owner().unwrap())
        .unwrap();
    let op = first
        .store
        .issue_update(BTreeMap::from([(
            "nodes".into(),
            "[\"node-a\",\"node-b\"]".into(),
        )]))
        .unwrap();
    let assertion = first.good(&op, 1);
    first
        .store
        .consume_update_at(&op, &assertion, || Ok(op.expires - 1))
        .unwrap();
    assert!(
        second
            .consume_update_at(&op, &assertion, || Ok(op.expires))
            .is_err()
    );
}

#[test]
fn fleet_rotation_binds_candidate_and_retries_partial_failure() {
    let mut old = Fixture::new(false);
    let new = Fixture::new(false);
    let response = registration(&mut old.store, &new.key, false);
    let candidate = old.store.rotation_candidate(&response).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut remote = Store::open(&dir.path().join("auth"), "node-b").unwrap();
    remote
        .pin_owner(&old.store.export_owner().unwrap())
        .unwrap();
    let op = old
        .store
        .issue_rotation(&candidate, &["node-a".into(), "node-b".into()])
        .unwrap();
    let signed = old.good(&op, 1);
    assert!(
        old.store
            .finish_rotation(&candidate, &op, &new.good(&op, 1), &new.good(&op, 1))
            .is_err()
    );
    for field in ["credential", "rp_id", "origin", "nodes"] {
        let mut changed = op.clone();
        changed.parameters.insert(field.into(), "changed".into());
        assert_ne!(op.digest(), changed.digest());
        assert!(
            remote
                .finish_rotation(&candidate, &changed, &signed, &new.good(&changed, 1))
                .is_err()
        );
    }
    old.store
        .finish_rotation(&candidate, &op, &signed, &new.good(&op, 1))
        .unwrap();
    assert!(
        old.store
            .finish_rotation(&candidate, &op, &signed, &new.good(&op, 1))
            .is_err()
    );
    // Remote was offline; it still accepts its old pin, even after hub rotated.
    assert_ne!(
        remote.export_owner().unwrap().credential.cred_id,
        candidate.credential.cred_id
    );
    let retry = old
        .store
        .issue_rotation(&candidate, &["node-b".into()])
        .unwrap();
    remote
        .finish_rotation(
            &candidate,
            &retry,
            &old.good(&retry, 2),
            &new.good(&retry, 1),
        )
        .unwrap();
    assert!(
        remote
            .finish_rotation(
                &candidate,
                &retry,
                &old.good(&retry, 3),
                &new.good(&retry, 1)
            )
            .is_err()
    );
    let next = old
        .store
        .issue_rotation(&new.store.export_owner().unwrap(), &["node-b".into()])
        .unwrap();
    assert!(
        remote
            .finish_rotation(
                &new.store.export_owner().unwrap(),
                &next,
                &old.good(&next, 4),
                &new.good(&next, 1)
            )
            .is_err()
    );
    // New key signs in after the atomic swap; the old one cannot.
    let challenge = [9; 48];
    let client = serde_json::to_vec(&json!({"type":"webauthn.get","challenge":Base64UrlSafeData::from(challenge.to_vec()),"origin":ORIGIN})).unwrap();
    remote
        .verify_sign_in(
            RP,
            ORIGIN,
            &challenge,
            serde_json::to_value(new.sign_client(&client, RP, 5, 2)).unwrap(),
        )
        .unwrap();
    assert!(
        remote
            .verify_sign_in(
                RP,
                ORIGIN,
                &challenge,
                serde_json::to_value(old.sign_client(&client, RP, 5, 5)).unwrap()
            )
            .is_err()
    );
}

#[test]
fn fleet_rotation_candidate_provenance_membership_expiry_and_history() {
    let mut old = Fixture::new(false);
    let new = Fixture::new(false);
    let unrelated = Fixture::new(false).store.export_owner().unwrap();
    let old_pin = old.store.export_owner().unwrap().media_pin().unwrap();
    assert!(
        old.store
            .issue_rotation(&unrelated, &["node-a".into()])
            .is_err()
    );
    let response = registration(&mut old.store, &new.key, false);
    let candidate = old.store.rotation_candidate(&response).unwrap();
    assert!(
        old.store
            .issue_rotation(&unrelated, &["node-a".into()])
            .is_err()
    );
    let operation = old
        .store
        .issue_rotation(&candidate, &["node-a".into()])
        .unwrap();
    let assertion = old.good(&operation, 1);
    assert!(old.store.complete_rotation().is_err());
    assert!(old.store.rotation_candidate(&response).is_err());
    assert!(
        old.store
            .finish_rotation(&unrelated, &operation, &assertion, &new.good(&operation, 1))
            .is_err()
    );
    let dir = tempfile::tempdir().unwrap();
    let mut excluded = Store::open(&dir.path().join("excluded"), "node-b").unwrap();
    excluded
        .pin_owner(&old.store.export_owner().unwrap())
        .unwrap();
    assert!(
        excluded
            .finish_rotation(&candidate, &operation, &assertion, &new.good(&operation, 1))
            .is_err()
    );
    let mut expired = operation.clone();
    expired.expires = now().unwrap() - 1;
    assert!(
        excluded
            .finish_rotation(
                &candidate,
                &expired,
                &old.good(&expired, 2),
                &new.good(&expired, 1)
            )
            .is_err()
    );
    // An expired, correctly signed selection on its actual member is also refused.
    assert!(
        old.store
            .finish_rotation(
                &candidate,
                &expired,
                &old.good(&expired, 2),
                &new.good(&expired, 1)
            )
            .is_err()
    );
    old.store
        .finish_rotation(&candidate, &operation, &assertion, &new.good(&operation, 1))
        .unwrap();
    old.store.matches_bootstrap_media(&old_pin).unwrap();
    assert!(
        old.store
            .matches_bootstrap_media(&unrelated.media_pin().unwrap())
            .is_err()
    );
    let recovered = old.store.rotation_recovery().unwrap();
    assert_eq!(
        old.store.rotation_saved().unwrap().as_ref(),
        Some(&recovered)
    );
    assert_eq!(
        recovered["candidate"],
        serde_json::to_value(&candidate).unwrap()
    );
    assert_eq!(recovered["nodes"], json!(["node-a"]));
    let reopened = Store::open(old.dir.path(), "node-a").unwrap();
    reopened.matches_bootstrap_media(&old_pin).unwrap();
    assert_eq!(reopened.rotation_recovery().unwrap(), recovered);
}

#[test]
fn replacement_requires_both_keys_and_abandonment_preserves_resumable_pins() {
    let mut old = Fixture::new(false);
    let new = Fixture::new(false);
    let attacker = Fixture::new(false);
    let response = registration(&mut old.store, &new.key, false);
    let candidate = old.store.rotation_candidate(&response).unwrap();
    let op = old
        .store
        .issue_rotation(&candidate, &["node-a".into()])
        .unwrap();
    assert!(
        old.store
            .finish_rotation(&candidate, &op, &old.good(&op, 1), &attacker.good(&op, 1))
            .is_err()
    );
    assert!(old.store.prepare_rotation_cancel().is_err());
    // Simulate expiration of every issued batch, not deletion of replay state.
    old.store
        .db
        .execute(
            "UPDATE rotation_candidate SET value=json_set(value,'$.expires',0)",
            [],
        )
        .unwrap();
    let cancel = old.store.prepare_rotation_cancel().unwrap();
    assert!(
        old.store
            .cancel_rotation(&cancel, &new.good(&cancel, 1))
            .is_err()
    );
    old.store
        .cancel_rotation(&cancel, &old.good(&cancel, 1))
        .unwrap();
    assert!(old.store.rotation_recovery().is_err());
    // Nothing in progress is a state to report, not a failure.
    assert_eq!(old.store.rotation_saved().unwrap(), None);
    assert!(
        old.store
            .cancel_rotation(&cancel, &old.good(&cancel, 2))
            .is_err()
    );
    let list = old.store.rotation_archives().unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_ne!(
        old.store.export_owner().unwrap().credential.cred_id,
        candidate.credential.cred_id
    );
    old.store
        .resume_rotation(list[0]["id"].as_str().unwrap())
        .unwrap();
    let retry = old
        .store
        .issue_rotation(&candidate, &["node-a".into()])
        .unwrap();
    old.store
        .finish_rotation(
            &candidate,
            &retry,
            &old.good(&retry, 2),
            &new.good(&retry, 1),
        )
        .unwrap();
    assert!(old.store.rotation_active().unwrap());
    old.store.complete_rotation().unwrap();
    assert!(!old.store.rotation_active().unwrap());
    old.store.complete_rotation().unwrap();
}

#[test]
fn concurrent_candidate_and_batch_cannot_overwrite_an_issued_replacement() {
    let mut old = Fixture::new(false);
    let first = Fixture::new(false);
    let second = Fixture::new(false);
    let options = old.store.registration_start(RP, ORIGIN).unwrap();
    let response_a = registration_response(&first.key, false, &options);
    let response_b = registration_response(&second.key, false, &options);
    let candidate = old.store.rotation_candidate(&response_a).unwrap();
    let mut one = Store::open(old.dir.path(), "node-a").unwrap();
    let mut two = Store::open(old.dir.path(), "node-a").unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let other = barrier.clone();
    let issue = std::thread::spawn(move || {
        barrier.wait();
        one.issue_rotation(&candidate, &["node-a".into()]).is_ok()
    });
    let replace = std::thread::spawn(move || {
        other.wait();
        two.rotation_candidate(&response_b).is_ok()
    });
    let issued = issue.join().unwrap();
    let replaced = replace.join().unwrap();
    assert!(!(issued && replaced));
}

#[test]
fn browser_rotation_wire_coordinates_are_base64url_strings() {
    for ed in [false, true] {
        let owner = Fixture::new(ed).store.export_owner().unwrap();
        let wire = serde_json::to_value(&owner).unwrap();
        assert!(wire["credential"]["cred_id"].is_string());
        let key = if ed {
            &wire["credential"]["cred"]["key"]["EC_OKP"]
        } else {
            &wire["credential"]["cred"]["key"]["EC_EC2"]
        };
        assert!(key["x"].is_string());
        if !ed {
            assert!(key["y"].is_string());
        }
    }
}

#[test]
fn node_rotation_browser_fixture() {
    let mut old = Fixture::new(false);
    let mut new = Fixture::new(true);
    // Public, deterministic software-authenticator test seed; never a real credential.
    new.key = PKey::private_key_from_raw_bytes(&[6; 32], openssl::pkey::Id::ED25519).unwrap();
    let response = registration(&mut old.store, &new.key, true);
    let candidate = old.store.rotation_candidate(&response).unwrap();
    let saved = old.store.rotation_recovery().unwrap();
    let candidate_json = saved["candidate_json"].as_str().unwrap();
    let issued = old
        .store
        .issue_rotation(&candidate, &["node-a".into()])
        .unwrap();
    assert_eq!(
        crate::identity::digest_hex(candidate_json.as_bytes()),
        issued.parameters["credential"]
    );
    let operation = Operation {
        id: [84; 32],
        expires: 4_000_000_000,
        ..issued
    };
    let assertion = new.good(&operation, 1);
    assert_eq!(
        authenticate(candidate, &operation, &assertion)
            .unwrap()
            .credential
            .counter,
        1
    );
    let fixture = json!({"candidate_json":candidate_json,"operation":operation,"digest":crate::identity::hex(&operation.digest()),"assertion":assertion});
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/owner-rotation-v1.json");
    if std::env::var_os("VEG_WRITE_ROTATION_FIXTURE").is_some() {
        fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&fixture).unwrap()),
        )
        .unwrap();
    }
    let expected: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(fixture, expected);
}

#[test]
fn a_lost_passkey_is_replaced_on_every_machine_and_stays_replaced() {
    let code = "dead-beef-0123-4567-89ab-cdef-0123-4567";
    let expires = now().unwrap() + 900;
    let mut hub = Fixture::new(false);
    let lost = hub.store.export_owner().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut member = Store::open(&dir.path().join("auth"), "node-b").unwrap();
    assert!(member.recover_owner(&lost).is_err(), "only replaces a pin");
    member.pin_owner(&lost).unwrap();
    // One approval was used and one is still open when the passkey is lost.
    let used = hub.issue();
    let approval = hub.good(&used, 1);
    hub.store.consume_at(&used, &approval, 100).unwrap();
    let open = hub
        .store
        .issue("restore", "project", BTreeMap::new(), 300)
        .unwrap();
    // The attempts of the first setup are used up.
    hub.store
        .db
        .execute("INSERT INTO bootstrap_attempts VALUES(1,5)", [])
        .unwrap();
    // A code that root did not tie to this very passkey replaces nothing.
    let mut config = crate::bootstrap::Bootstrap {
        hash: crate::bootstrap::hash(code).unwrap(),
        expires,
        replaces: None,
    };
    let store = &mut hub.store;
    assert!(store.bootstrap_start(&config, code, RP, ORIGIN).is_err());
    config = store.allow_recovery(config.hash, expires).unwrap();
    assert!(store.bootstrap_pending(&config).unwrap());
    assert!(!store.replaced_owner().unwrap());
    let wrong = "00000000000000000000000000000000";
    assert!(store.bootstrap_start(&config, wrong, RP, ORIGIN).is_err());
    assert_eq!(store.bootstrap_attempts_left().unwrap(), 4);
    let options = store.bootstrap_start(&config, code, RP, ORIGIN).unwrap();
    let new = PKey::generate_ed25519().unwrap();
    // An ordinary replacement that starts meanwhile needs the old passkey. The code does not
    // finish it, and refusing it leaves the published passkey alone.
    let ordinary = store.registration_start(RP, ORIGIN).unwrap();
    let ordinary = registration_response(&new, true, &ordinary);
    let untouched = || panic!("nothing was verified");
    assert!(
        store
            .bootstrap_finish(&config, &ordinary, untouched)
            .is_err()
    );
    let response = registration_response(&new, true, &options);
    // Nothing changes when the published passkey cannot be withdrawn first.
    let stuck = || Err("read-only".into());
    assert!(store.bootstrap_finish(&config, &response, stuck).is_err());
    assert!(!store.replaced_owner().unwrap());
    store
        .bootstrap_finish(&config, &response, || Ok(()))
        .unwrap();
    assert!(store.replaced_owner().unwrap());
    let pin = store.export_owner().unwrap();
    assert_ne!(pin.credential.cred_id, lost.credential.cred_id);
    // The code worked once, also when the machine lost power before it was put away.
    assert!(!store.bootstrap_pending(&config).unwrap());
    assert!(store.bootstrap_start(&config, code, RP, ORIGIN).is_err());
    assert!(
        store
            .bootstrap_finish(&config, &response, || Ok(()))
            .is_err()
    );
    // Install media still names the lost passkey; the hub must keep starting with it.
    store
        .matches_bootstrap_media(&lost.media_pin().unwrap())
        .unwrap();

    assert!(member.recover_owner(&pin).unwrap());
    assert!(
        !member.recover_owner(&pin).unwrap(),
        "asking again is harmless"
    );
    // A hub restored from an old copy cannot bring the lost passkey back.
    assert!(member.recover_owner(&lost).is_err());
    assert!(hub.store.recover_owner(&lost).is_err());
    let mut elsewhere = pin.clone();
    elsewhere.rp = "other.example.com".into();
    elsewhere.origin = "https://other.example.com".into();
    assert!(member.recover_owner(&elsewhere).is_err());
    // The lost passkey approves nothing and a used approval stays used.
    let approval = hub.good(&open, 2);
    assert!(hub.store.consume(&open, &approval).is_err());
    let owner = Fixture {
        dir: tempfile::tempdir().unwrap(),
        store: member,
        key: new,
        ed: true,
    };
    let again = owner.good(&used, 1);
    let error = hub.store.consume_at(&used, &again, 100).unwrap_err();
    assert!(error.to_string().contains("already consumed"));
    let approval = owner.good(&open, 1);
    hub.store.consume(&open, &approval).unwrap();
}

#[test]
fn recovery_ends_a_passkey_replacement_that_was_under_way() {
    let mut old = Fixture::new(false);
    let next = Fixture::new(false);
    let response = registration(&mut old.store, &next.key, false);
    let candidate = old.store.rotation_candidate(&response).unwrap();
    let op = old
        .store
        .issue_rotation(&candidate, &["node-a".into()])
        .unwrap();
    let pin = Fixture::new(true).store.export_owner().unwrap();
    assert!(old.store.recover_owner(&pin).unwrap());
    assert!(!old.store.rotation_active().unwrap());
    assert!(
        old.store
            .finish_rotation(&candidate, &op, &old.good(&op, 1), &next.good(&op, 1))
            .is_err()
    );
}
