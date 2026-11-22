use super::*;
use ring::signature::KeyPair;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
pub(super) fn owner() -> Owner {
    serde_json::from_value(json!({"rp":"vegos.example.com","origin":"https://vegos.example.com","credential":{
        "cred_id":[1,2,3], "cred":{"type_":"EDDSA","key":{"EC_OKP":{"curve":"ED25519","x":ring::signature::Ed25519KeyPair::from_seed_unchecked(&[5;32]).unwrap().public_key().as_ref()}}},
        "counter":0,"transports":null,"user_verified":true,"backup_eligible":false,"backup_state":false,"registration_policy":"required",
        "extensions":{},"attestation":{"data":"None","metadata":"None"},"attestation_format":"none"
    }})).unwrap()
}
pub(super) fn envelope(p: &Pending) -> Envelope {
    make_envelope(p, &p.secret)
}
pub(super) fn make_envelope(p: &Pending, secret: &[u8]) -> Envelope {
    let owner = owner();
    let plaintext = br#"{"node_credential":{"certificate":"test"},"owner_ssh_keys":["ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA FAKE-public-test-key"]}"#;
    let ephemeral = openssl::pkey::PKey::generate_x25519().unwrap();
    let peer = openssl::pkey::PKey::public_key_from_raw_bytes(&p.public, openssl::pkey::Id::X25519)
        .unwrap();
    let mut derive = openssl::derive::Deriver::new(&ephemeral).unwrap();
    derive.set_peer(&peer).unwrap();
    let public = ephemeral.raw_public_key().unwrap();
    let key = encryption_key(&derive.derive_to_vec().unwrap(), &p.public, &public, secret).unwrap();
    let mut ciphertext = plaintext.to_vec();
    aead::LessSafeKey::new(aead::UnboundKey::new(&aead::CHACHA20_POLY1305, key.as_ref()).unwrap())
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key([0; 12]),
            aead::Aad::from(p.public.as_slice()),
            &mut ciphertext,
        )
        .unwrap();
    let mac = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, &p.secret),
        &mac_message(&p.public, &owner, &identity::digest_hex(&ciphertext)).unwrap(),
    )
    .as_ref()
    .to_vec();
    Envelope {
        ephemeral_key: public,
        nonce: [0; 12],
        owner,
        ciphertext,
        mac,
        operation: Operation {
            kind: "adopt".into(),
            node: "batch".into(),
            target: "fleet".into(),
            parameters: BTreeMap::from([(
                identity::digest_hex(&p.public),
                identity::digest_hex(plaintext),
            )]),
            id: [4; 32],
            expires: 200,
        },
        assertion: json!({}),
    }
}
#[test]
fn wrong_mac_and_interception() {
    let pending = Pending::new().unwrap();
    let mut e = envelope(&pending);
    assert!(pending.decrypt(&e).is_ok());
    e.mac[0] ^= 1;
    assert!(pending.decrypt(&e).is_err());
    e.mac[0] ^= 1;
    e.ciphertext[0] ^= 1;
    assert!(pending.decrypt(&e).is_err());
    assert!(Pending::new().unwrap().decrypt(&e).is_err());
}
#[test]
fn batch_binds_self_payload_expiry_and_action() {
    let p = Pending::new().unwrap();
    let mut e = envelope(&p);
    let bytes = p.decrypt(&e).unwrap();
    verify_membership(&p.public, &bytes, &e.operation, 100).unwrap();
    assert!(verify_membership(&p.public, &bytes, &e.operation, 200).is_err());
    assert!(verify_membership(&[0; 32], &bytes, &e.operation, 100).is_err());
    assert!(verify_membership(&p.public, b"different payload", &e.operation, 100).is_err());
    e.operation.kind = "restore".into();
    assert!(verify_membership(&p.public, &bytes, &e.operation, 100).is_err());
}
#[test]
fn closed_endpoint_rejects_replay_and_second_adopter_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut store = Store::open(dir.path(), "node").unwrap();
    let p = Pending::new().unwrap();
    let mut e = envelope(&p);
    e.assertion = assertion(&e.operation);
    p.accept(&mut store, &e, 100).unwrap();
    drop(store);
    let mut store = Store::open(dir.path(), "node").unwrap();
    let p = Pending::new().unwrap();
    let e = envelope(&p);
    assert_eq!(p.accept(&mut store, &e, 100).unwrap_err(), ERROR);
    assert_eq!(
        Pending::new()
            .unwrap()
            .accept(&mut store, &e, 100)
            .unwrap_err(),
        ERROR
    );
}
#[derive(Clone)]
struct Capture(Arc<Mutex<Vec<u8>>>);
impl std::io::Write for Capture {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
#[test]
fn secret_never_in_tracing_or_errors() {
    let p = Pending::new().unwrap();
    let secret = identity::hex(&p.secret);
    let output = Arc::new(Mutex::new(Vec::new()));
    let capture = output.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_writer(move || Capture(capture.clone()))
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        let mut e = envelope(&p);
        e.mac.clear();
        let error = p.decrypt(&e).unwrap_err();
        tracing::warn!(error, "adoption refused");
        assert!(!format!("{error:?}").contains(&secret));
    });
    let log = String::from_utf8(output.lock().unwrap().clone()).unwrap();
    assert!(log.contains("adoption refused"));
    assert!(!log.contains(&secret));
    assert!(
        !log.contains(
            &secret
                .as_bytes()
                .chunks(4)
                .map(|c| std::str::from_utf8(c).unwrap())
                .collect::<Vec<_>>()
                .join(" ")
        )
    );
}

pub(super) fn assertion(op: &Operation) -> serde_json::Value {
    let challenge = openssl::base64::encode_block(&op.digest())
        .replace('+', "-")
        .replace('/', "_")
        .trim_end_matches('=')
        .to_owned();
    let client = serde_json::to_vec(
        &json!({"type":"webauthn.get","origin":"https://vegos.example.com","challenge":challenge}),
    )
    .unwrap();
    let mut data = identity::unhex(&identity::digest_hex(b"vegos.example.com"))
        .unwrap()
        .to_vec();
    data.push(5);
    data.extend_from_slice(&1u32.to_be_bytes());
    let mut message = data.clone();
    message.extend_from_slice(&identity::unhex(&identity::digest_hex(&client)).unwrap());
    let key = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[5; 32]).unwrap();
    json!({"id":"AQID","rawId":[1,2,3],"type":"public-key","response":{"clientDataJSON":client,"authenticatorData":data,"signature":key.sign(&message).as_ref()},"extensions":{}})
}

#[test]
fn substituted_key_cannot_decrypt_without_console_secret() {
    let real = Pending::new().unwrap();
    let attacker = Pending::new().unwrap();
    // Hub learned attacker's key, but still uses the owner's real console code.
    let e = make_envelope(&attacker, &real.secret);
    assert!(attacker.decrypt_with_secret(&e, &attacker.secret).is_err());
    assert!(attacker.decrypt_with_secret(&e, &[]).is_err());
    assert!(attacker.decrypt_with_secret(&e, &real.secret).is_ok());
    assert!(real.decrypt(&e).is_err());
}

#[test]
fn hostname_is_one_lowercase_rfc1123_label() {
    for name in ["pea", "veg-hub-01", "a", "1"] {
        assert!(valid_hostname(name));
    }
    for name in [
        "",
        "Pea",
        "-pea",
        "pea-",
        "pea.local",
        "a_b",
        "pea\n",
        &"a".repeat(64),
    ] {
        assert!(!valid_hostname(name));
    }
}

#[test]
fn provisioning_username_is_validated_and_bound_to_operation() {
    let mut payload = json!({"node_credential":{}, "owner_ssh_keys":["ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"]});
    let legacy = serde_json::to_vec(&payload).unwrap();
    assert!(validate_payload(&legacy).is_ok());
    payload["owner_username"] = json!("devuser");
    let custom = serde_json::to_vec(&payload).unwrap();
    assert!(validate_payload(&custom).is_ok());
    let pending = Pending::new().unwrap();
    let mut e = envelope(&pending);
    e.operation.parameters.insert(
        identity::digest_hex(&pending.public),
        identity::digest_hex(&custom),
    );
    assert!(verify_membership(&pending.public, &custom, &e.operation, 100).is_ok());
    payload["owner_username"] = json!("someone-else");
    assert!(
        verify_membership(
            &pending.public,
            &serde_json::to_vec(&payload).unwrap(),
            &e.operation,
            100
        )
        .is_err()
    );
    for name in ["root", "wheel", "../devuser", "Devuser", ""] {
        payload["owner_username"] = json!(name);
        assert!(validate_payload(&serde_json::to_vec(&payload).unwrap()).is_err());
    }
}
