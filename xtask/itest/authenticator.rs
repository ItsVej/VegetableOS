//! Disposable software authenticator for NIC-less restore itests only.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use openssl::{
    pkey::{PKey, Private},
    sign::Signer,
};
use serde_cbor_2::Value as Cbor;
use serde_json::json;
use std::{collections::BTreeMap, fs, path::Path};
use veg_common::authz::Operation;
use webauthn_rs_core::proto::Base64UrlSafeData;
use webauthn_rs_core::proto::{CreationChallengeResponse, RegisterPublicKeyCredential};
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
fn registration(
    challenge: &CreationChallengeResponse,
    key: &PKey<Private>,
) -> RegisterPublicKeyCredential {
    let cose = BTreeMap::from([
        (Cbor::Integer(1), Cbor::Integer(1)),
        (Cbor::Integer(3), Cbor::Integer(-8)),
        (Cbor::Integer(-1), Cbor::Integer(6)),
        (
            Cbor::Integer(-2),
            Cbor::Bytes(key.raw_public_key().unwrap()),
        ),
    ]);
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args[0].as_str() {
        "access-issuer" => {
            // Ephemeral synthetic issuer; the RSA private key never leaves this process.
            let rsa = openssl::rsa::Rsa::generate(2048).unwrap();
            let jwks = json!({"keys":[{"kty":"RSA","kid":"bench","alg":"RS256","use":"sig",
                "n":Base64UrlSafeData::from(rsa.n().to_vec()),
                "e":Base64UrlSafeData::from(rsa.e().to_vec())}]});
            let config: serde_json::Value =
                serde_json::from_slice(&fs::read(&args[1]).unwrap()).unwrap();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs();
            let header = json!({"alg":"RS256","kid":"bench"});
            let claims = json!({"iss":format!("https://{}.cloudflareaccess.com",config["team"].as_str().unwrap()),
                "aud":[config["audience"]],"email":config["email"],"sub":"bench-owner","exp":now+3600,"nbf":now-1});
            let encode = |v: &serde_json::Value| {
                serde_json::to_value(Base64UrlSafeData::from(serde_json::to_vec(v).unwrap()))
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned()
            };
            let message = format!("{}.{}", encode(&header), encode(&claims));
            let key = PKey::from_rsa(rsa).unwrap();
            let mut signer = Signer::new(openssl::hash::MessageDigest::sha256(), &key).unwrap();
            signer.update(message.as_bytes()).unwrap();
            let signature =
                serde_json::to_value(Base64UrlSafeData::from(signer.sign_to_vec().unwrap()))
                    .unwrap();
            println!(
                "{}",
                json!({"jwks":jwks,"token":format!("{message}.{}",signature.as_str().unwrap())})
            );
        }
        "sign-in" => {
            let key = PKey::private_key_from_pem(&fs::read(&args[1]).unwrap()).unwrap();
            let request: serde_json::Value =
                serde_json::from_slice(&fs::read(&args[2]).unwrap()).unwrap();
            let challenge: Base64UrlSafeData =
                serde_json::from_value(request["publicKey"]["challenge"].clone()).unwrap();
            println!(
                "{}",
                json!({"id":request["id"],"assertion":sign_challenge(challenge, &key)})
            );
        }
        "owner-requests" => {
            use veg_common::ledger::{ApprovalState, Ledger, OperationKind, Payload, Trust};
            let mut ledger = Ledger::open(Path::new(veg_common::ledger::DEFAULT_PATH)).unwrap();
            let expiry = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs()
                + 600;
            let id = veg_broker::egress::request_egress(
                &mut ledger,
                "restore-test-node",
                "alpha",
                "test",
                "example.com",
                443,
                expiry,
            )
            .unwrap();
            fs::write("/run/egress-id", id.to_string()).unwrap();
            let config: veg_publisher::Config =
                serde_json::from_slice(&fs::read(&args[1]).unwrap()).unwrap();
            let mut binding = veg_publisher::Binding {
                id: "bench-approval".into(),
                repo: config.repo.clone(),
                branch: "agent/test".into(),
                expected_head: veg_publisher::ZERO.into(),
                new_head: args[2].clone(),
                payload_digest: String::new(),
            };
            binding.payload_digest = binding.digest(&config);
            ledger
                .append(
                    &config.node,
                    "publisher",
                    Trust::Trusted,
                    Payload::Approval {
                        task: config.task.clone(),
                        operation: OperationKind::Publish,
                        expires_utc: expiry,
                        operation_digest: binding.digest(&config),
                        state: ApprovalState::Pending,
                    },
                    None,
                )
                .unwrap();
            fs::write(
                "/run/publish-binding.json",
                serde_json::to_vec(&binding).unwrap(),
            )
            .unwrap();
        }
        "check-publish-consumed" => {
            use veg_common::ledger::{ApprovalState, Ledger, OperationKind, Payload};
            let ledger = Ledger::open(Path::new(veg_common::ledger::DEFAULT_PATH)).unwrap();
            assert!(
                ledger
                    .records_for_actor("publisher")
                    .unwrap()
                    .iter()
                    .any(|r| matches!(
                        &r.data,
                        Payload::Approval {
                            operation: OperationKind::Publish,
                            state: ApprovalState::Consumed,
                            ..
                        }
                    ))
            );
        }
        "identity" => {
            let tls = veg_common::tls::FleetTls::generate("restore-test-node").unwrap();
            fs::write(&args[1], serde_json::to_vec(&tls).unwrap()).unwrap();
        }
        "register" => {
            let key = PKey::generate_ed25519().unwrap();
            fs::write(&args[1], key.private_key_to_pem_pkcs8().unwrap()).unwrap();
            let challenge = serde_json::from_slice(&fs::read(&args[2]).unwrap()).unwrap();
            println!(
                "{}",
                serde_json::to_string(&registration(&challenge, &key)).unwrap()
            );
        }
        "pause" => {
            // Budgets are gone (#VOBP9T61); pause through the durable workspace pause instead.
            let config = veg_broker::Config::load(Path::new(&args[1])).unwrap();
            let mut broker = veg_broker::Broker::open(config).unwrap();
            let token = fs::read_to_string(&args[2]).unwrap();
            let (workspace, task) = broker.authenticate(token.trim()).unwrap();
            assert_eq!(task, "restore-test");
            broker.pause_workspace(&workspace).unwrap();
            assert!(broker.paused_tasks().contains(&task));
            assert!(broker.pause_epoch("restore-test").is_ok());
        }
        "sign" => {
            let key = PKey::private_key_from_pem(&fs::read(Path::new(&args[1])).unwrap()).unwrap();
            let request: serde_json::Value =
                serde_json::from_slice(&fs::read(&args[2]).unwrap()).unwrap();
            let op: Operation = serde_json::from_value(request["operation"].clone()).unwrap();
            println!("{}", assertion(&op, &key));
        }
        _ => panic!(
            "usage: restore-authenticator identity <file> | register <key> <options> | sign <key> <pending> | pause <broker-config> <token-file>"
        ),
    }
}

fn assertion(op: &Operation, key: &PKey<Private>) -> serde_json::Value {
    json!({"id":op.id,"expires":op.expires,"assertion":sign_challenge(Base64UrlSafeData::from(op.digest().to_vec()), key)})
}
fn sign_challenge(challenge: Base64UrlSafeData, key: &PKey<Private>) -> serde_json::Value {
    let client =
        serde_json::to_vec(&json!({"type":"webauthn.get","challenge":challenge,"origin":ORIGIN}))
            .unwrap();
    let auth = auth_data(RP, 5, 0);
    let mut message = auth.clone();
    message.extend(hash(&client));
    let signature = Signer::new_without_digest(key)
        .unwrap()
        .sign_oneshot_to_vec(&message)
        .unwrap();
    let id = hash(&key.public_key_to_der().unwrap());
    json!({"id":Base64UrlSafeData::from(id.clone()),"rawId":id,"type":"public-key","response":{"clientDataJSON":client,"authenticatorData":auth,"signature":signature},"extensions":{}})
}
#[cfg(test)]
mod tests {
    use super::*;
    use veg_common::authz::{DEFAULT_TTL, Store};
    #[test]
    fn software_authenticator_bootstraps_and_approves_only_its_snapshot() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let mut store = Store::open(dir.path(), "restore-test-node").unwrap();
        let key = PKey::generate_ed25519().unwrap();
        let challenge = store.registration_start(RP, ORIGIN).unwrap();
        store
            .registration_finish(&registration(&challenge, &key), None)
            .unwrap();
        let sign_in = vec![7; 48];
        let signed = sign_challenge(Base64UrlSafeData::from(sign_in.clone()), &key);
        store
            .verify_sign_in(RP, ORIGIN, &sign_in, signed.clone())
            .unwrap();
        assert!(store.verify_sign_in(RP, ORIGIN, &[8; 48], signed).is_err());
        let a = store
            .issue(
                "restore",
                "alpha",
                BTreeMap::from([("snapshot".into(), "a".into())]),
                DEFAULT_TTL,
            )
            .unwrap();
        let approval = assertion(&a, &key);
        let signed = serde_json::from_value(approval["assertion"].clone()).unwrap();
        let mut b = a.clone();
        b.parameters.insert("snapshot".into(), "b".into());
        assert!(store.consume(&b, &signed).is_err());
        store.consume(&a, &signed).unwrap();
        assert!(store.consume(&a, &signed).is_err());
    }
}
