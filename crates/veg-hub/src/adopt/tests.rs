use super::*;
use std::os::unix::fs::PermissionsExt;
fn owner() -> Owner {
    let vector: Value = serde_json::from_str(include_str!(
        "../../../veg-common/fixtures/adoption-v1.json"
    ))
    .unwrap();
    serde_json::from_value(vector["owner"].clone()).unwrap()
}
fn assertion(op: &Operation) -> Value {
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
pub(crate) fn hub(path: &Path) -> Shared {
    let (identity_key, _) = identity::generate().unwrap();
    Hub::open(path,Config { owner_username:Some("devuser".into()), fleet_id:"11111111-1111-4111-8111-111111111111".into(),identity_key:identity_key.to_string(),owner:owner(),owner_ssh_keys:vec!["ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA FAKE-public-test-key".into()],interface:"test".into(),listen:"127.0.0.1:0".parse().unwrap() },veg_common::tls::FleetTls::generate("hub").unwrap().serving()).unwrap()
}
fn machine(n: u8) -> Machine {
    Machine {
        fingerprint: identity::digest_hex(&[n; 32]),
        public_key: vec![n; 32],
        address: None,
        state: "Awaiting approval".into(),
        model: "test model".into(),
        disk_serial: "test disk serial".into(),
        name: String::new(),
    }
}
/// A hub that knows one enrolled machine for each of these disks, and their node names.
pub(crate) fn enrolled(dir: &Path, disks: &[&str]) -> (Shared, Vec<String>) {
    let hub = hub(&dir.join("adoption.sqlite"));
    let mut nodes = Vec::new();
    for (n, disk) in (1..).zip(disks) {
        let mut machine = machine(n);
        machine.disk_serial = (*disk).into();
        let record = serde_json::to_string(&machine).unwrap();
        hub.lock()
            .unwrap()
            .db
            .execute(
                "INSERT INTO machines(fingerprint,record,client) VALUES(?1,?2,?3)",
                params![machine.fingerprint, record, [n]],
            )
            .unwrap();
        nodes.push(format!("node-{}", &machine.fingerprint[..58]));
    }
    (hub, nodes)
}
#[test]
fn adoption_spoofing_join_expiry_cap_revocation_and_race() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite");
    let h = hub(&path);
    let verifier = "ab".repeat(32);
    h.lock()
        .unwrap()
        .credential("stick", &verifier, 200, 1)
        .unwrap();
    let message = fields(b"VegetableOS/node-join/v1\0", &[b"bound channel"]);
    let proof = ring::hmac::sign(
        &ring::hmac::Key::new(
            ring::hmac::HMAC_SHA256,
            &identity::unhex(&verifier).unwrap(),
        ),
        &message,
    )
    .as_ref()
    .to_vec();
    {
        let mut h = h.lock().unwrap();
        assert!(
            h.join(b"spoofed channel", &proof, &machine(1), 100)
                .is_err()
        );
        assert!(h.join(b"bound channel", &proof, &machine(1), 200).is_err());
    }
    // Separate SQLite connections race for one credential use.
    let mut threads = Vec::new();
    for n in [1, 2] {
        let other = hub(&path);
        let proof = proof.clone();
        threads.push(std::thread::spawn(move || {
            other
                .lock()
                .unwrap()
                .join(b"bound channel", &proof, &machine(n), 100)
                .is_ok()
        }));
    }
    assert_eq!(
        threads
            .into_iter()
            .map(|t| usize::from(t.join().unwrap()))
            .sum::<usize>(),
        1
    );
    let mut h = h.lock().unwrap();
    assert!(h.join(b"bound channel", &proof, &machine(3), 100).is_err());
    h.credential("revoked", &"cd".repeat(32), 300, 5).unwrap();
    h.db.execute("UPDATE credentials SET revoked=1 WHERE id='revoked'", [])
        .unwrap();
    let revoked = ring::hmac::sign(
        &ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &[0xcd; 32]),
        &message,
    );
    assert!(
        h.join(b"bound channel", revoked.as_ref(), &machine(4), 100)
            .is_err()
    );
    assert_eq!(h.list().unwrap().len(), 1);
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::too_many_lines)] // Complete cross-crate protocol fixture in one place.
async fn adoption_spoofing_shared_node_vector_over_real_tls() {
    real_tls(false, false).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn adoption_spoofing_lost_delivery_reconnect_resend_ack() {
    real_tls(true, false).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn adoption_expired_resend_reapproval_delivery_and_ack() {
    real_tls(true, true).await;
}
#[allow(clippy::too_many_lines)]
async fn real_tls(reconnect: bool, expire: bool) {
    use tokio_rustls::rustls::{
        self,
        pki_types::{PrivatePkcs8KeyDer, ServerName},
    };
    let h = hub(Path::new(":memory:"));
    let (server_config, client_config, media) = {
        let h = h.lock().unwrap();
        h.credential(
            "stick",
            &identity::digest_hex("ab".repeat(32).as_bytes()),
            now() + 300,
            1,
        )
        .unwrap();
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let server = rustls::ServerConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![h.tls.server.clone().into()],
                PrivatePkcs8KeyDer::from(h.tls.server_key.clone()).into(),
            )
            .unwrap();
        let mut roots = rustls::RootCertStore::empty();
        roots.add(h.tls.ca.clone().into()).unwrap();
        let client = rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let media=serde_json::from_value::<veg_node::adopt::fleet::Media>(json!({"fleet_id":h.config.fleet_id,"hub_public_key":identity::public_key(&h.config.identity_key).unwrap(),"owner_passkey":owner().media_pin().unwrap(),"join":{"secret":"ab".repeat(32),"expires_at":now()+300,"use_cap":1},"model":"Test laptop","disk_serial":"SERIAL-1","verifier":null})).unwrap();
        (server, client, media)
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server_h = h.clone();
    let (lost_tx, lost_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server_config));
        if reconnect {
            let (socket, _) = listener.accept().await.unwrap();
            let mut tls = acceptor.accept(socket).await.unwrap();
            let session = authenticate(&mut tls, &server_h).await.unwrap();
            lost_rx.await.unwrap();
            drop(session);
            drop(tls);
        }
        let (socket, _) = listener.accept().await.unwrap();
        let mut tls = acceptor.accept(socket).await.unwrap();
        exchange(&mut tls, &server_h).await.unwrap();
    });
    let (done_tx, done_rx) = tokio::sync::oneshot::channel();
    let node = tokio::task::spawn_blocking(move || {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut store = veg_common::authz::Store::open(dir.path(), "node").unwrap();
        let pending = veg_node::adopt::Pending::new().unwrap();
        let fingerprint = identity::digest_hex(&pending.public);
        let socket = std::net::TcpStream::connect(address).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let connection = rustls::ClientConnection::new(
            Arc::new(client_config.clone()),
            ServerName::try_from("veg-hub.local").unwrap(),
        )
        .unwrap();
        let mut stream = rustls::StreamOwned::new(connection, socket);
        // Use T1's unchanged exchange, including independent key agreement,
        // signed TLS exporter, owner pin, passkey verification and receipt commit.
        if reconnect {
            assert!(
                veg_node::adopt::fleet::exchange(&mut stream, &media, &pending, &mut store)
                    .is_err()
            );
            let socket = std::net::TcpStream::connect(address).unwrap();
            let connection = rustls::ClientConnection::new(
                Arc::new(client_config.clone()),
                ServerName::try_from("veg-hub.local").unwrap(),
            )
            .unwrap();
            stream = rustls::StreamOwned::new(connection, socket);
        }
        let result = veg_node::adopt::fleet::exchange(&mut stream, &media, &pending, &mut store);
        done_tx.send(()).unwrap();
        result.unwrap();
        let receipt = store.adoption_receipt().unwrap().unwrap();
        let payload: Provisioning = serde_json::from_slice(&receipt).unwrap();
        assert_eq!(
            payload.node_credential["node_id"],
            format!("node-{}", &fingerprint[..58])
        );
        assert_eq!(payload.owner_ssh_keys.len(), 1);
        assert_eq!(payload.owner_username.as_deref(), Some("devuser"));
        assert!(store.has_owner().unwrap());
    });
    let batch = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let fp = {
                let h = h.lock().unwrap();
                h.list().unwrap().first().map(|m| m.fingerprint.clone())
            };
            if let Some(fp) = fp {
                break prepare(
                    State(h.clone()),
                    Json(Selection {
                        machines: BTreeMap::from([(fp, "Carrot".into())]),
                    }),
                )
                .await
                .unwrap()
                .0;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    if !reconnect {
        // The real node times out after 45 s without complete heartbeats.
        tokio::time::sleep(Duration::from_secs(46)).await;
        let h = h.lock().unwrap();
        assert_eq!(h.list().unwrap()[0].model, "Test laptop");
        assert_eq!(h.list().unwrap()[0].disk_serial, "SERIAL-1");
    }
    let operation: Operation = serde_json::from_value(batch["operation"].clone()).unwrap();
    let _ = deliver(
        State(h.clone()),
        Json(Delivery {
            id: identity::hex(&operation.id),
            assertion: assertion(&operation),
            codes: BTreeMap::new(),
        }),
    )
    .await
    .unwrap();
    if expire {
        {
            let mut hub = h.lock().unwrap();
            let fp = hub.list().unwrap()[0].fingerprint.clone();
            let bytes: Vec<u8> = hub
                .db
                .query_row(
                    "SELECT envelope FROM deliveries WHERE fingerprint=?1",
                    [&fp],
                    |r| r.get(0),
                )
                .unwrap();
            let mut envelope: veg_common::authz::adoption::Envelope =
                serde_json::from_slice(&bytes).unwrap();
            envelope.operation.expires = now() - 1;
            hub.db
                .execute(
                    "UPDATE deliveries SET envelope=?2 WHERE fingerprint=?1",
                    params![fp, serde_json::to_vec(&envelope).unwrap()],
                )
                .unwrap();
            hub.state(&fp, "Delivering").unwrap();
            hub.expire_deliveries().unwrap();
            assert_eq!(hub.list().unwrap()[0].state, "Awaiting approval");
            assert_eq!(
                hub.db
                    .query_row("SELECT count(*) FROM deliveries", [], |r| r
                        .get::<_, u32>(0))
                    .unwrap(),
                0
            );
            assert!(hub.channels[&fp].borrow().is_none());
        }
        let fp = h.lock().unwrap().list().unwrap()[0].fingerprint.clone();
        let batch = prepare(
            State(h.clone()),
            Json(Selection {
                machines: BTreeMap::from([(fp, "Carrot".into())]),
            }),
        )
        .await
        .unwrap()
        .0;
        let op: Operation = serde_json::from_value(batch["operation"].clone()).unwrap();
        let _ = deliver(
            State(h.clone()),
            Json(Delivery {
                id: identity::hex(&op.id),
                assertion: assertion(&op),
                codes: BTreeMap::new(),
            }),
        )
        .await
        .unwrap();
    }
    let _ = lost_tx.send(());
    done_rx.await.unwrap();
    node.await.unwrap();
    server.await.unwrap();
    let mut h = h.lock().unwrap();
    assert_eq!(h.list().unwrap()[0].state, "Delivered");
    assert_eq!(
        h.db.query_row("SELECT count(*) FROM deliveries", [], |r| r
            .get::<_, u32>(0))
            .unwrap(),
        0
    );
    // Even a legacy completed row surviving expiry cannot reset delivery.
    let fp = h.list().unwrap()[0].fingerprint.clone();
    let payload: Vec<u8> =
        h.db.query_row(
            "SELECT payload FROM machines WHERE fingerprint=?1",
            [&fp],
            |r| r.get(0),
        )
        .unwrap();
    let mut expired = seal(
        &h.list().unwrap()[0].public_key,
        &payload,
        owner(),
        operation.clone(),
        assertion(&operation),
        None,
    )
    .unwrap();
    expired.operation.expires = now() - 1;
    h.db.execute(
        "INSERT INTO deliveries VALUES(?1,?2)",
        params![fp, serde_json::to_vec(&expired).unwrap()],
    )
    .unwrap();
    h.expire_deliveries().unwrap();
    assert_eq!(h.list().unwrap()[0].state, "Delivered");
    let id = format!("node-{}", &h.list().unwrap()[0].fingerprint[..58]);
    h.seen(&id, &json!({}));
    assert_eq!(h.list().unwrap()[0].state, "Ready");
    let used: u32 =
        h.db.query_row("SELECT used FROM credentials", [], |r| r.get(0))
            .unwrap();
    assert_eq!(used, 1);
}

#[tokio::test]
async fn adoption_spoofing_discovery_cannot_register_authority() {
    let h = hub(Path::new(":memory:"));
    assert!(
        discover(
            State(h.clone()),
            Json(Discovery {
                fingerprint: "00".into(),
                address: "192.168.1.2:4761".parse().unwrap()
            })
        )
        .await
        .is_err()
    );
    assert!(h.lock().unwrap().list().unwrap().is_empty());
    assert!(h.lock().unwrap().principal(&[1; 32]).is_none());
}
#[test]
fn authenticated_activation_and_offline_identity_listing() {
    let h = hub(Path::new(":memory:"));
    let h = h.lock().unwrap();
    let m = machine(1);
    h.db.execute(
        "INSERT INTO machines(fingerprint,record,client) VALUES(?1,?2,?3)",
        params![
            m.fingerprint,
            serde_json::to_string(&m).unwrap(),
            [8u8; 32].as_slice()
        ],
    )
    .unwrap();
    let id = h.principal(&[8; 32]).unwrap();
    h.seen(
        &id,
        &json!({"model":"Test laptop","disk_serial":"SERIAL-1"}),
    );
    let row = &h.list().unwrap()[0];
    assert_eq!(row.state, "Ready");
    assert_eq!(row.model, "test model");
    assert_eq!(row.disk_serial, "test disk serial");
    assert_eq!(row.fingerprint, m.fingerprint);
    h.db.execute(
        "UPDATE machines SET last_seen=?1",
        [crate::rollup::now() - 121],
    )
    .unwrap();
    assert_eq!(h.list().unwrap()[0].state, "Offline");
}
#[test]
fn access_session_without_batch_passkey_cannot_register_certificate() {
    let operation = Operation {
        kind: "adopt".into(),
        node: "batch".into(),
        target: "fleet".into(),
        parameters: BTreeMap::from([("a".repeat(64), "b".repeat(64))]),
        id: [9; 32],
        expires: now() + 300,
    };
    assert!(
        owner()
            .check_adoption(
                &operation,
                json!({"bearer":"owner","access":"session"}),
                now()
            )
            .is_err()
    );
    owner()
        .check_adoption(&operation, assertion(&operation), now())
        .unwrap();
    let mut changed = operation;
    changed.parameters.insert("c".repeat(64), "d".repeat(64));
    assert!(
        owner()
            .check_adoption(
                &changed,
                assertion(&Operation {
                    parameters: BTreeMap::from([("a".repeat(64), "b".repeat(64))]),
                    ..changed.clone()
                }),
                now()
            )
            .is_err()
    );
}

#[test]
fn shared_vector_matches_t1_mac_and_payload_encoding() {
    let owner = owner();
    let digest = identity::digest_hex(b"ciphertext with tag");
    let expected = veg_node::adopt::mac_message(&[7; 32], &owner, &digest).unwrap();
    let actual = fields(
        b"VegetableOS/adoption-mac/v1\0",
        &[
            &[7; 32],
            &serde_json::to_vec(&owner).unwrap(),
            digest.as_bytes(),
        ],
    );
    assert_eq!(actual, expected);
}

#[tokio::test]
async fn adoption_spoofing_typed_code_fingerprint_mismatch() {
    for mismatch in [false, true] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let request: Value = read(&mut stream).await.unwrap();
            assert_eq!(request, json!({"get_key":true}));
            write(&mut stream, &json!({"node_key":vec![7u8;32]}))
                .await
                .unwrap();
        });
        let fp = identity::digest_hex(&[if mismatch { 8 } else { 7 }; 32]);
        assert_eq!(fetch_key(address, &fp).await.is_err(), mismatch);
        server.await.unwrap();
    }
}
#[tokio::test]
async fn adoption_spoofing_batch_count_and_encoded_size() {
    let h = hub(Path::new(":memory:"));
    let too_many = (0..1025)
        .map(|n| (format!("{n:064x}"), "Carrot".into()))
        .collect();
    assert!(
        prepare(State(h.clone()), Json(Selection { machines: too_many }))
            .await
            .is_err()
    );
    let m = machine(7);
    let (sender, _) = tokio::sync::watch::channel(None);
    {
        let mut h = h.lock().unwrap();
        h.channels.insert(m.fingerprint.clone(), sender);
        let payload = serde_json::to_vec(&Provisioning {
            owner_username: None,
            node_credential: json!({"oversized":"x".repeat(200_000)}),
            owner_ssh_keys: vec!["public".into()],
            hostname: None,
        })
        .unwrap();
        h.db.execute(
            "INSERT INTO machines(fingerprint,record,payload) VALUES(?1,?2,?3)",
            params![m.fingerprint, serde_json::to_string(&m).unwrap(), payload],
        )
        .unwrap();
    }
    assert!(
        prepare(
            State(h),
            Json(Selection {
                machines: BTreeMap::from([(m.fingerprint, "Carrot".into())])
            })
        )
        .await
        .is_err()
    );
}
#[test]
fn adoption_spoofing_same_key_rejoin_uses_and_expiry() {
    let h = hub(Path::new(":memory:"));
    let mut h = h.lock().unwrap();
    h.credential("stick", &"ab".repeat(32), 200, 2).unwrap();
    let proof = ring::hmac::sign(
        &ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &[0xab; 32]),
        &fields(b"VegetableOS/node-join/v1\0", &[b"session"]),
    );
    for n in [1, 1, 2, 2] {
        h.join(b"session", proof.as_ref(), &machine(n), 100)
            .unwrap();
    }
    assert!(
        h.join(b"session", proof.as_ref(), &machine(3), 100)
            .is_err()
    );
    assert!(
        h.join(b"session", proof.as_ref(), &machine(1), 200)
            .is_err()
    );
    let uses: u32 =
        h.db.query_row("SELECT used FROM credentials", [], |r| r.get(0))
            .unwrap();
    assert_eq!(uses, 2);
    h.db.execute("UPDATE credentials SET revoked=1", [])
        .unwrap();
    assert!(
        h.join(b"session", proof.as_ref(), &machine(1), 100)
            .is_err()
    );
}
#[test]
fn adoption_spoofing_console_secret_hkdf_and_hostname() {
    let node = openssl::pkey::PKey::generate_x25519().unwrap();
    let public = node.raw_public_key().unwrap();
    let plaintext = b"console plaintext";
    let op = Operation {
        kind: "adopt".into(),
        node: "batch".into(),
        target: "fleet".into(),
        parameters: BTreeMap::from([(
            identity::digest_hex(&public),
            identity::digest_hex(plaintext),
        )]),
        id: [1; 32],
        expires: now() + 300,
    };
    let envelope = seal(
        &public,
        plaintext,
        owner(),
        op.clone(),
        assertion(&op),
        Some(&"ab".repeat(32)),
    )
    .unwrap();
    let peer = openssl::pkey::PKey::public_key_from_raw_bytes(
        &envelope.ephemeral_key,
        openssl::pkey::Id::X25519,
    )
    .unwrap();
    let mut derive = openssl::derive::Deriver::new(&node).unwrap();
    derive.set_peer(&peer).unwrap();
    let shared = derive.derive_to_vec().unwrap();
    let key =
        veg_node::adopt::encryption_key(&shared, &public, &envelope.ephemeral_key, &[0xab; 32])
            .unwrap();
    let key = ring::aead::LessSafeKey::new(
        ring::aead::UnboundKey::new(&ring::aead::CHACHA20_POLY1305, key.as_ref()).unwrap(),
    );
    let mut ciphertext = envelope.ciphertext;
    assert_eq!(
        key.open_in_place(
            ring::aead::Nonce::assume_unique_for_key(envelope.nonce),
            ring::aead::Aad::from(&public),
            &mut ciphertext
        )
        .unwrap(),
        plaintext
    );
    assert_eq!(hostname("Carrot 🥕").unwrap(), "carrot");
    for invalid in ["bad.name", "-carrot", "carrot-", "Carrot extra", ""] {
        assert!(hostname(invalid).is_err());
    }
}

#[test]
fn adoption_spoofing_shared_fixture() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../veg-common/fixtures/adoption-v1.json");
    let mut fixture: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    if std::env::var_os("VEG_UPDATE_ADOPTION_FIXTURE").is_some() {
        // Public synthetic test material only. Never use this seed outside tests.
        let node =
            openssl::pkey::PKey::private_key_from_raw_bytes(&[7; 32], openssl::pkey::Id::X25519)
                .unwrap();
        let public = node.raw_public_key().unwrap();
        let plaintext = serde_json::to_vec(&Provisioning {
            owner_username: None,
            node_credential: json!({"test_only":true}),
            owner_ssh_keys: vec![fixture["owner_ssh_keys"][0].as_str().unwrap().into()],
            hostname: Some("carrot".into()),
        })
        .unwrap();
        let operation = Operation {
            kind: "adopt".into(),
            node: "batch".into(),
            target: "fleet".into(),
            parameters: BTreeMap::from([(
                identity::digest_hex(&public),
                identity::digest_hex(&plaintext),
            )]),
            id: [1; 32],
            expires: 2_000_000_000,
        };
        let envelope = seal(
            &public,
            &plaintext,
            owner(),
            operation.clone(),
            assertion(&operation),
            Some(&"ab".repeat(32)),
        )
        .unwrap();
        fixture["console_vector"] = json!({"node_seed":vec![7;32],"pairing_secret":"ab".repeat(32),"plaintext":plaintext,"envelope":envelope});
        std::fs::write(&path, serde_json::to_vec_pretty(&fixture).unwrap()).unwrap();
    }
    let vector = &fixture["console_vector"];
    let seed: Vec<u8> = serde_json::from_value(vector["node_seed"].clone()).unwrap();
    let node =
        openssl::pkey::PKey::private_key_from_raw_bytes(&seed, openssl::pkey::Id::X25519).unwrap();
    let public = node.raw_public_key().unwrap();
    let envelope: veg_common::authz::adoption::Envelope =
        serde_json::from_value(vector["envelope"].clone()).unwrap();
    let peer = openssl::pkey::PKey::public_key_from_raw_bytes(
        &envelope.ephemeral_key,
        openssl::pkey::Id::X25519,
    )
    .unwrap();
    let mut derive = openssl::derive::Deriver::new(&node).unwrap();
    derive.set_peer(&peer).unwrap();
    let secret = identity::unhex(vector["pairing_secret"].as_str().unwrap()).unwrap();
    let key = veg_node::adopt::encryption_key(
        &derive.derive_to_vec().unwrap(),
        &public,
        &envelope.ephemeral_key,
        &secret,
    )
    .unwrap();
    ring::hmac::verify(
        &ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &secret),
        &veg_node::adopt::mac_message(
            &public,
            &envelope.owner,
            &identity::digest_hex(&envelope.ciphertext),
        )
        .unwrap(),
        &envelope.mac,
    )
    .unwrap();
    let mut ciphertext = envelope.ciphertext;
    let key = ring::aead::LessSafeKey::new(
        ring::aead::UnboundKey::new(&ring::aead::CHACHA20_POLY1305, key.as_ref()).unwrap(),
    );
    let plaintext = key
        .open_in_place(
            ring::aead::Nonce::assume_unique_for_key(envelope.nonce),
            ring::aead::Aad::from(&public),
            &mut ciphertext,
        )
        .unwrap();
    let expected: Vec<u8> = serde_json::from_value(vector["plaintext"].clone()).unwrap();
    assert_eq!(plaintext, expected);
    veg_node::adopt::verify_membership(&public, plaintext, &envelope.operation, 1_999_999_700)
        .unwrap();
    envelope
        .owner
        .check_adoption(&envelope.operation, envelope.assertion, 1_999_999_700)
        .unwrap();
}

fn insert_machine(h: &Shared, m: &Machine) {
    h.lock()
        .unwrap()
        .db
        .execute(
            "INSERT INTO machines(fingerprint,record) VALUES(?1,?2)",
            params![m.fingerprint, serde_json::to_string(m).unwrap()],
        )
        .unwrap();
}
async fn route(h: &Shared, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;
    let response = router(h.clone())
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let verifiers = {
        let h = h.lock().unwrap();
        let mut q = h.db.prepare("SELECT verifier FROM credentials").unwrap();
        q.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap()
    };
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let response_text = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
    for verifier in verifiers {
        // Any prefix longer than eight contains this nine-character prefix.
        for representation in [&verifier, &identity::hex(verifier.as_bytes())] {
            assert!(
                !response_text.contains(&representation[..9]),
                "join verifier leaked"
            );
        }
    }
    for forbidden in [
        "private key",
        "pkcs8",
        "server_key",
        "client_key",
        "ca_key",
        "identity_key",
        "private_key",
    ] {
        assert!(
            !response_text.contains(forbidden),
            "adoption response exposed {forbidden}"
        );
    }
    (status, value)
}
async fn prepare_machine(h: &Shared, m: &Machine) -> Operation {
    let (status, batch) = route(
        h,
        "POST",
        "/owner/adoption/prepare",
        json!({"machines":{&m.fingerprint:"Carrot"}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        batch["machines"][&m.fingerprint]["disk_serial"],
        m.disk_serial
    );
    serde_json::from_value(batch["operation"].clone()).unwrap()
}
#[tokio::test]
async fn adoption_routes_public_views_revocation_forget_and_duplicates() {
    let h = hub(Path::new(":memory:"));
    let verifier = "ab".repeat(32);
    let id = credential_id(&verifier);
    h.lock()
        .unwrap()
        .credential(&id, &verifier, now() + 300, 3)
        .unwrap();
    h.lock()
        .unwrap()
        .db
        .execute("UPDATE credentials SET used=1", [])
        .unwrap();
    let (status, rows) = route(&h, "GET", "/owner/adoption/credentials", Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rows[0]["remaining"], 2);
    assert_eq!(rows[0]["cap"], 3);
    assert_eq!(
        route(
            &h,
            "POST",
            "/owner/adoption/revoke",
            json!({"credential_id":"unknown"})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        route(
            &h,
            "POST",
            "/owner/adoption/revoke",
            json!({"credential_id":id})
        )
        .await
        .0,
        StatusCode::OK
    );
    let mut m = machine(7);
    m.address = Some("127.0.0.1:4761".parse().unwrap());
    insert_machine(&h, &m);
    let op = prepare_machine(&h, &m).await;
    let second = Machine {
        name: "Corn".into(),
        ..machine(8)
    };
    insert_machine(&h, &second);
    for selection in [
        json!({&m.fingerprint:"corn"}),
        json!({&m.fingerprint:"Carrot",&second.fingerprint:"carrot"}),
    ] {
        assert_eq!(
            route(
                &h,
                "POST",
                "/owner/adoption/prepare",
                json!({"machines":selection})
            )
            .await
            .0,
            StatusCode::CONFLICT
        );
    }
    assert_eq!(
        route(
            &h,
            "POST",
            "/owner/adoption/forget",
            json!({"fingerprint":m.fingerprint})
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        route(
            &h,
            "POST",
            "/owner/adoption/deliver",
            json!({"id":identity::hex(&op.id),"assertion":assertion(&op),"codes":{}})
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        route(&h, "GET", "/owner/adoption", Value::Null)
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
#[tokio::test]
async fn adoption_route_tampered_payload_and_set_refuse_before_delivery() {
    for set in [false, true] {
        let h = hub(Path::new(":memory:"));
        let mut m = machine(7);
        m.address = Some("127.0.0.1:4761".parse().unwrap());
        insert_machine(&h, &m);
        let op = prepare_machine(&h, &m).await;
        {
            let mut h = h.lock().unwrap();
            let batch = h.pending.get_mut(&identity::hex(&op.id)).unwrap();
            if set {
                batch
                    .operation
                    .parameters
                    .insert("ab".repeat(32), "cd".repeat(32));
            } else {
                batch.payloads.get_mut(&m.fingerprint).unwrap().push(b' ');
            }
        }
        assert_eq!(route(&h,"POST","/owner/adoption/deliver",json!({"id":identity::hex(&op.id),"assertion":assertion(&op),"codes":{&m.fingerprint:"ab".repeat(32)}})).await.0,StatusCode::BAD_REQUEST);
        assert!(h.lock().unwrap().principal(&[7; 32]).is_none());
    }
}
#[test]
fn adoption_discovery_replaces_spoofed_address_without_authority() {
    let h = hub(Path::new(":memory:"));
    let mut m = machine(7);
    m.state = "Discovered".into();
    m.address = Some("192.168.1.2:4761".parse().unwrap());
    insert_machine(&h, &m);
    m.address = Some("192.168.1.3:4761".parse().unwrap());
    let mut h = h.lock().unwrap();
    h.remember_discovery(&m).unwrap();
    assert_eq!(h.list().unwrap()[0].address, m.address);
    assert!(h.principal(&[7; 32]).is_none());
    h.db.execute("UPDATE machines SET last_seen=?1", [crate::rollup::now()])
        .unwrap();
    assert!(h.remember_discovery(&m).is_err());
}
#[tokio::test]
async fn adoption_spoofed_console_ok_stays_delivered() {
    let h = hub(Path::new(":memory:"));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut m = machine(7);
    m.address = Some(listener.local_addr().unwrap());
    insert_machine(&h, &m);
    let server = tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        let (mut stream, _) = listener.accept().await.unwrap();
        let _: Value = read(&mut stream).await.unwrap();
        stream.write_all(b"OK\n").await.unwrap();
    });
    let op = prepare_machine(&h, &m).await;
    assert_eq!(route(&h,"POST","/owner/adoption/deliver",json!({"id":identity::hex(&op.id),"assertion":assertion(&op),"codes":{&m.fingerprint:"ab".repeat(32)}})).await.0,StatusCode::OK);
    server.await.unwrap();
    assert_eq!(h.lock().unwrap().list().unwrap()[0].state, "Delivered");
}

#[tokio::test]
async fn adoption_console_delivery_refusal_from_t1_verifier() {
    let h = hub(Path::new(":memory:"));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let pending = veg_node::adopt::Pending::new().unwrap();
    let m = Machine {
        fingerprint: identity::digest_hex(&pending.public),
        public_key: pending.public.clone(),
        address: Some(listener.local_addr().unwrap()),
        ..machine(1)
    };
    insert_machine(&h, &m);
    let server = tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut store = veg_common::authz::Store::open(dir.path(), "node").unwrap();
        let (mut stream, _) = listener.accept().await.unwrap();
        let envelope: veg_node::adopt::Envelope = read(&mut stream).await.unwrap();
        // Real T1 console verifier refuses the wrong pairing secret and commits nothing.
        assert!(pending.accept(&mut store, &envelope, now()).is_err());
        assert!(!store.has_owner().unwrap());
        stream.write_all(b"REJECTED\n").await.unwrap();
    });
    let op = prepare_machine(&h, &m).await;
    let (status, result) = route(&h,"POST","/owner/adoption/deliver",json!({"id":identity::hex(&op.id),"assertion":assertion(&op),"codes":{&m.fingerprint:"ab".repeat(32)}})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(result["results"][&m.fingerprint]["status"], "failed");
    assert_eq!(
        h.lock().unwrap().list().unwrap()[0].state,
        "Awaiting approval"
    );
    server.await.unwrap();
    assert_ne!(h.lock().unwrap().list().unwrap()[0].state, "Ready");
}

#[tokio::test]
async fn adoption_discovery_routes_refuse_unsafe_addresses_hermetically() {
    let h = hub(Path::new(":memory:"));
    for address in [
        "127.0.0.1:4761",
        "192.168.1.2:80",
        "8.8.8.8:4761",
        "[::1]:4761",
    ] {
        assert_eq!(
            route(
                &h,
                "POST",
                "/owner/adoption/discover",
                json!({"fingerprint":"ab".repeat(32),"address":address})
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert!(h.lock().unwrap().list().unwrap().is_empty());
}

#[tokio::test]
async fn adoption_console_batch_attempts_every_machine() {
    let h = hub(Path::new(":memory:"));
    let mut machines = [machine(7), machine(8), machine(9)];
    machines.sort_by(|a, b| a.fingerprint.cmp(&b.fingerprint));
    let mut servers = Vec::new();
    for (i, m) in machines.iter_mut().enumerate() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        m.address = Some(listener.local_addr().unwrap());
        insert_machine(&h, m);
        servers.push(tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let (mut stream, _) = listener.accept().await.unwrap();
            let _: Value = read(&mut stream).await.unwrap();
            // The third node commits but its OK is lost: the hub must not call that a failure.
            if i < 2 {
                stream
                    .write_all(if i == 0 { b"NO\n" } else { b"OK\n" })
                    .await
                    .unwrap();
            }
        }));
    }
    // Exactly the startup registration used by main, checked on every route response.
    let verifier = identity::digest_hex(b"synthetic join secret");
    h.lock()
        .unwrap()
        .credential(&credential_id(&verifier), &verifier, now() + 300, 3)
        .unwrap();
    let (_, credentials) = route(&h, "GET", "/owner/adoption/credentials", Value::Null).await;
    assert_eq!(credentials[0]["id"], credential_id(&verifier));
    let (status, batch) = route(
        &h,
        "POST",
        "/owner/adoption/prepare",
        json!({"machines":{&machines[0].fingerprint:"Carrot",&machines[1].fingerprint:"Corn",&machines[2].fingerprint:"Garlic"}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let op: Operation = serde_json::from_value(batch["operation"].clone()).unwrap();
    let (status, response) = route(&h, "POST", "/owner/adoption/deliver",
        json!({"id":identity::hex(&op.id),"assertion":assertion(&op),"codes":{&machines[0].fingerprint:"ab".repeat(32),&machines[1].fingerprint:"ab".repeat(32),&machines[2].fingerprint:"ab".repeat(32)}})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        response["results"][&machines[0].fingerprint]["status"],
        "failed"
    );
    assert!(response["results"][&machines[0].fingerprint]["reason"].is_string());
    assert_eq!(
        response["results"][&machines[1].fingerprint]["status"],
        "delivered"
    );
    for server in servers {
        server.await.unwrap();
    }
    assert_eq!(
        response["results"][&machines[2].fingerprint]["status"],
        "unknown"
    );
    let (_, rows) = route(&h, "GET", "/owner/adoption", Value::Null).await;
    assert_eq!(rows[0]["state"], "Awaiting approval");
    assert_eq!(rows[1]["state"], "Delivered");
    assert_eq!(rows[2]["state"], "Delivering");
    let client: Option<Vec<u8>> = h
        .lock()
        .unwrap()
        .db
        .query_row(
            "SELECT client FROM machines WHERE fingerprint=?1",
            [&machines[2].fingerprint],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        client.is_some(),
        "an unknown outcome keeps the issued client"
    );
    prepare_machine(&h, &machines[0]).await;
    // Only the unknown-outcome machine keeps its delivery, until expiry or telemetry settles it.
    assert_eq!(
        h.lock()
            .unwrap()
            .db
            .query_row("SELECT fingerprint FROM deliveries", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        machines[2].fingerprint
    );
}

#[test]
fn adoption_legacy_credential_ids_migrate_without_resetting_uses() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("adoption.sqlite");
    let verifier = identity::digest_hex(b"synthetic join secret");
    {
        let h = hub(&path);
        let h = h.lock().unwrap();
        h.db.execute(
            "INSERT INTO credentials VALUES(?1,?1,200,3,2,1)",
            [&verifier],
        )
        .unwrap();
        h.db.execute("INSERT INTO joins VALUES(?1,'fingerprint')", [&verifier])
            .unwrap();
    }
    let h = hub(&path);
    let h = h.lock().unwrap();
    let row: (String, u32, bool) =
        h.db.query_row("SELECT id,used,revoked FROM credentials", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap();
    assert_eq!(row, (credential_id(&verifier), 2, true));
    assert_eq!(
        h.db.query_row("SELECT credential FROM joins", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        credential_id(&verifier)
    );
    h.credential(&credential_id(&verifier), &verifier, 400, 10)
        .unwrap();
    assert_eq!(
        h.db.query_row("SELECT used FROM credentials", [], |r| r.get::<_, u32>(0))
            .unwrap(),
        2
    );
}

#[tokio::test]
async fn slow_root_signer_leaves_owner_route_available() {
    use tower::ServiceExt;
    let hub = hub(Path::new(":memory:"));
    let pause = Arc::new(std::sync::Barrier::new(2));
    let mut issuer = hub.lock().unwrap().issuer();
    issuer.pause = Some(pause.clone());
    let message = fields(
        b"VegetableOS/hub-adoption/v1\0",
        &[b"11111111-1111-4111-8111-111111111111", &[1; 32], &[2; 32]],
    );
    let signer = tokio::spawn(issuer.sign_async(message));
    let gate = pause.clone();
    tokio::task::spawn_blocking(move || gate.wait())
        .await
        .unwrap();
    let response = tokio::time::timeout(
        Duration::from_secs(1),
        router(hub).oneshot(
            axum::http::Request::builder()
                .uri("/owner/adoption")
                .body(axum::body::Body::empty())
                .unwrap(),
        ),
    )
    .await;
    pause.wait();
    signer.await.unwrap().unwrap();
    assert_eq!(response.unwrap().unwrap().status(), StatusCode::OK);
}

#[tokio::test]
#[allow(clippy::too_many_lines)] // Keep the complete cross-node security scenario together.
async fn multinode_real_tls_stolen_credential_is_bound_to_one_node() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_rustls::rustls::{
        self,
        pki_types::{PrivatePkcs8KeyDer, ServerName},
    };
    let h = hub(Path::new(":memory:"));
    let mut clients = Vec::new();
    {
        let hub = h.lock().unwrap();
        for n in [21, 22] {
            let mut m = machine(n);
            m.state = "Delivered".into();
            let mut credential: veg_common::tls::FleetTls =
                serde_json::from_slice(&serde_json::to_vec(&hub.tls).unwrap()).unwrap();
            credential.node_id = format!("node-{}", &m.fingerprint[..58]);
            credential.renew_node_leaves().unwrap();
            hub.db
                .execute(
                    "INSERT INTO machines(fingerprint,record,client) VALUES(?,?,?)",
                    params![
                        m.fingerprint,
                        serde_json::to_string(&m).unwrap(),
                        credential.client
                    ],
                )
                .unwrap();
            clients.push(credential);
        }
    }
    let tls = Arc::new(h.lock().unwrap().tls.serving());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls.server_config().unwrap()));
    let inbox = Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox {
        adoption: Some(h.clone()),
        ..Default::default()
    }));
    let serve = tokio::spawn(async move {
        crate::serve_nodes(listener, acceptor, tls, inbox, Duration::from_secs(3600))
            .await
            .unwrap();
    });
    let stolen = &clients[1];
    let mut roots = rustls::RootCertStore::empty();
    roots.add(stolen.ca.clone().into()).unwrap();
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .unwrap()
    .with_root_certificates(roots)
    .with_client_auth_cert(
        vec![stolen.client.clone().into()],
        PrivatePkcs8KeyDer::from(stolen.client_key.clone()).into(),
    )
    .unwrap();
    for (method, path, status) in [
        (
            "POST",
            format!("/nodes/{}/telemetry", stolen.node_id),
            "204",
        ),
        (
            "POST",
            format!("/nodes/{}/telemetry", clients[0].node_id),
            "403",
        ),
        (
            "POST",
            format!("/nodes/{}/control", clients[0].node_id),
            "403",
        ),
        (
            "POST",
            format!("/nodes/{}/ledger", clients[0].node_id),
            "403",
        ),
        (
            "GET",
            format!("/owner/nodes/{}/metrics", clients[0].node_id),
            "404",
        ),
        ("GET", "/owner/status".into(), "404"),
        ("POST", "/owner/approvals".into(), "404"),
    ] {
        let connector = tokio_rustls::TlsConnector::from(Arc::new(config.clone()));
        let socket = tokio::net::TcpStream::connect(address).await.unwrap();
        let mut stream = connector
            .connect(ServerName::try_from("veg-hub.local").unwrap(), socket)
            .await
            .unwrap();
        stream.write_all(format!("{method} {path} HTTP/1.1\r\nHost: veg-hub.local\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}").as_bytes()).await.unwrap();
        let mut response = Vec::new();
        let _ = stream.read_to_end(&mut response).await;
        assert!(
            String::from_utf8_lossy(&response).starts_with(&format!("HTTP/1.1 {status}")),
            "{path}: {}",
            String::from_utf8_lossy(&response)
        );
    }
    assert_eq!(
        h.lock()
            .unwrap()
            .list()
            .unwrap()
            .iter()
            .filter(|m| m.state == "Ready")
            .count(),
        1
    );
    serve.abort();
    assert!(serve.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn multinode_hub_delivers_to_real_console_listener() {
    let dir = tempfile::tempdir().unwrap();
    let h = hub(&dir.path().join("hub.sqlite"));
    let pending = veg_node::adopt::Pending::new().unwrap();
    let code = pending.test_pairing_code();
    let fp = identity::digest_hex(&pending.public);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let machine = Machine {
        fingerprint: fp.clone(),
        public_key: pending.public.clone(),
        address: Some(listener.local_addr().unwrap()),
        state: "Awaiting approval".into(),
        model: "test".into(),
        disk_serial: "test".into(),
        name: String::new(),
    };
    h.lock()
        .unwrap()
        .db
        .execute(
            "INSERT INTO machines(fingerprint,record) VALUES(?,?)",
            params![fp, serde_json::to_string(&machine).unwrap()],
        )
        .unwrap();
    let node_dir = dir.path().join("node");
    let check_dir = node_dir.clone();
    let listener_task = tokio::task::spawn_blocking(move || {
        let mut store = veg_common::authz::Store::open(&node_dir, "local").unwrap();
        veg_node::adopt::test_listener(listener, pending, &mut store).unwrap();
    });
    let prepared = prepare(
        State(h.clone()),
        Json(Selection {
            machines: BTreeMap::from([(fp.clone(), "Carrot".into())]),
        }),
    )
    .await
    .unwrap()
    .0;
    let operation: Operation = serde_json::from_value(prepared["operation"].clone()).unwrap();
    let _ = deliver(
        State(h.clone()),
        Json(Delivery {
            id: identity::hex(&operation.id),
            assertion: assertion(&operation),
            codes: BTreeMap::from([(fp, code)]),
        }),
    )
    .await
    .unwrap();
    listener_task.await.unwrap();
    assert!(
        veg_common::authz::Store::open(&check_dir, "local")
            .unwrap()
            .adoption_receipt()
            .unwrap()
            .is_some()
    );
    assert_eq!(h.lock().unwrap().list().unwrap()[0].state, "Delivered");
}

#[test]
fn multinode_refuses_legacy_hub_leaf_as_node_client() {
    let dir = tempfile::tempdir().unwrap();
    let shared = hub(&dir.path().join("state.sqlite"));
    let h = shared.lock().unwrap();
    let fp = identity::digest_hex(&[1; 32]);
    h.db.execute(
        "INSERT INTO machines(fingerprint,record,client) VALUES (?1,?2,?3)",
        params![fp, "{}", h.tls.server],
    )
    .unwrap();
    assert!(h.principal(&h.tls.server).is_none());
}

#[tokio::test]
async fn fleet_nodes_preserves_database_heartbeat_and_pending_state() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub(&dir.path().join("adoption.sqlite"));
    for (n, enrolled, seen, expected) in [
        (1, true, None, "Offline"),
        (2, true, Some(now()), "Ready"),
        (3, false, None, "Awaiting approval"),
        (4, true, Some(now() - 120), "Offline"),
    ] {
        let machine = machine(n);
        hub.lock()
            .unwrap()
            .db
            .execute(
                "INSERT INTO machines(fingerprint,record,client,last_seen) VALUES(?1,?2,?3,?4)",
                params![
                    machine.fingerprint,
                    serde_json::to_string(&machine).unwrap(),
                    enrolled.then_some(vec![1u8]),
                    seen.map(|v| i64::try_from(v).unwrap())
                ],
            )
            .unwrap();
        let inbox = Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox {
            adoption: Some(hub.clone()),
            ..Default::default()
        }));
        let rows = crate::api::fleet_nodes(&inbox).await.unwrap().0;
        let id = format!("node-{}", &machine.fingerprint[..58]);
        let row = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["node"] == id)
            .unwrap();
        assert_eq!(row["state"], expected);
    }
}

#[test]
fn discovery_flood_cannot_block_join_or_evict_real_machines() {
    let dir = tempfile::tempdir().unwrap();
    let shared = hub(&dir.path().join("state.sqlite"));
    let mut h = shared.lock().unwrap();
    h.credential("stick", &"ab".repeat(32), 200, 2).unwrap();
    let proof = ring::hmac::sign(
        &ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &[0xab; 32]),
        &fields(b"VegetableOS/node-join/v1\0", &[b"channel"]),
    );
    h.join(b"channel", proof.as_ref(), &machine(1), 100)
        .unwrap();
    for n in 0..1100 {
        let mut advert = machine(2);
        advert.fingerprint = format!("advert-{n}");
        advert.state = "Discovered".into();
        h.discover(&advert).unwrap();
    }
    let listed = h.list().unwrap();
    assert_eq!(listed.len(), 33);
    assert!(
        listed
            .iter()
            .any(|m| m.fingerprint == machine(1).fingerprint)
    );
    assert!(!listed.iter().any(|m| m.fingerprint == "advert-0"));
    // Fill the verified budget to one slot below its cap. Discovery never consumes it.
    for n in 0..1022 {
        let mut verified = machine(3);
        verified.fingerprint = format!("verified-{n}");
        h.db.execute(
            "INSERT INTO machines(fingerprint,record) VALUES(?1,?2)",
            params![
                verified.fingerprint,
                serde_json::to_string(&verified).unwrap()
            ],
        )
        .unwrap();
    }
    let mut advert = machine(2);
    advert.state = "Discovered".into();
    h.discover(&advert).unwrap();
    h.join(b"channel", proof.as_ref(), &machine(2), 100)
        .unwrap();
    assert!(
        h.list()
            .unwrap()
            .iter()
            .any(|m| m.fingerprint == machine(2).fingerprint && m.state == "Awaiting approval")
    );
}

#[tokio::test]
async fn adoption_refreshes_the_rotated_pin_before_verification() {
    let h = hub(Path::new(":memory:"));
    let mut m = machine(7);
    m.address = Some("127.0.0.1:4761".parse().unwrap());
    h.lock()
        .unwrap()
        .db
        .execute(
            "INSERT INTO machines(fingerprint,record) VALUES(?1,?2)",
            params![m.fingerprint, serde_json::to_string(&m).unwrap()],
        )
        .unwrap();
    // Root's new pin supersedes the boot-time config. The old signer must fail.
    let mut next = serde_json::to_value(owner()).unwrap();
    next["credential"]["cred_id"] = json!("BAUG");
    let next: Owner = serde_json::from_value(next).unwrap();
    h.lock().unwrap().current_owner = Some(next.clone());
    let operation = prepare_machine(&h, &m).await;
    assert_eq!(
        serde_json::to_value(&h.lock().unwrap().config.owner).unwrap(),
        serde_json::to_value(&next).unwrap()
    );
    let result = deliver(
        State(h.clone()),
        Json(Delivery {
            id: identity::hex(&operation.id),
            assertion: assertion(&operation),
            codes: BTreeMap::new(),
        }),
    )
    .await;
    assert!(result.is_err());
}

// December 2026 outage: a node's request handler queued for the inbox lock while the same
// connection's revocation tick awaited that lock too. The FIFO mutex granted the handler, which
// nothing polled any more, so the whole hub waited forever while systemd called it healthy.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revocation_check_never_strands_the_inbox_lock() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_rustls::rustls::{
        self,
        pki_types::{PrivatePkcs8KeyDer, ServerName},
    };
    let h = hub(Path::new(":memory:"));
    let node = {
        let h = h.lock().unwrap();
        let mut m = machine(1);
        m.state = "Ready".into();
        let mut issued: veg_common::tls::FleetTls =
            serde_json::from_slice(&serde_json::to_vec(&h.tls).unwrap()).unwrap();
        issued.node_id = format!("node-{}", &m.fingerprint[..58]);
        issued.renew_node_leaves().unwrap();
        h.db.execute(
            "INSERT INTO machines(fingerprint,record,client) VALUES(?,?,?)",
            params![
                m.fingerprint,
                serde_json::to_string(&m).unwrap(),
                issued.client
            ],
        )
        .unwrap();
        issued
    };
    let tls = Arc::new(h.lock().unwrap().tls.serving());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls.server_config().unwrap()));
    let inbox = Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox {
        adoption: Some(h.clone()),
        ..Default::default()
    }));
    let served = inbox.clone();
    let serve = tokio::spawn(async move {
        let _ =
            crate::serve_nodes(listener, acceptor, tls, served, Duration::from_secs(3600)).await;
    });
    let mut roots = rustls::RootCertStore::empty();
    roots.add(node.ca.clone().into()).unwrap();
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .unwrap()
    .with_root_certificates(roots)
    .with_client_auth_cert(
        vec![node.client.clone().into()],
        PrivatePkcs8KeyDer::from(node.client_key.clone()).into(),
    )
    .unwrap();
    let socket = tokio::net::TcpStream::connect(address).await.unwrap();
    let mut stream = tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(ServerName::try_from("veg-hub.local").unwrap(), socket)
        .await
        .unwrap();
    let request = format!(
        "POST /nodes/{}/telemetry HTTP/1.1\r\nHost: veg-hub.local\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}",
        node.node_id
    );
    let mut reply = [0; 12];
    stream.write_all(request.as_bytes()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut reply))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&reply, b"HTTP/1.1 204");
    // Ordinary contention, held just long enough for one revocation tick to pass.
    let held = inbox.lock().await;
    stream.write_all(request.as_bytes()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(5500)).await;
    drop(held);
    // The queued request must be answered, which also proves the lock went round again.
    let mut rest = Vec::new();
    let answered = tokio::time::timeout(Duration::from_secs(5), async {
        while !rest.windows(12).any(|w| w == b"HTTP/1.1 204") {
            assert_ne!(stream.read_buf(&mut rest).await.unwrap(), 0);
        }
        drop(inbox.lock().await);
    });
    assert!(answered.await.is_ok(), "the hub inbox lock is stranded");
    serve.abort();
}

/// A connection that stays open.
async fn connect(
    address: std::net::SocketAddr,
    credential: &veg_common::tls::FleetTls,
) -> hyper::client::conn::http1::SendRequest<String> {
    let stream = member_stream(address, credential).await.unwrap();
    let stream = hyper_util::rt::TokioIo::new(stream);
    let (send, connection) = hyper::client::conn::http1::handshake(stream).await.unwrap();
    tokio::spawn(connection);
    send
}
async fn member_stream(
    address: std::net::SocketAddr,
    credential: &veg_common::tls::FleetTls,
) -> Option<tokio_rustls::client::TlsStream<tokio::net::TcpStream>> {
    let mut roots = tokio_rustls::rustls::RootCertStore::empty();
    roots.add(credential.ca.clone().into()).unwrap();
    let config = tokio_rustls::rustls::ClientConfig::builder_with_provider(Arc::new(
        tokio_rustls::rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&tokio_rustls::rustls::version::TLS13])
    .unwrap()
    .with_root_certificates(roots)
    .with_client_auth_cert(
        vec![credential.client.clone().into()],
        tokio_rustls::rustls::pki_types::PrivatePkcs8KeyDer::from(credential.client_key.clone())
            .into(),
    )
    .unwrap();
    let socket = tokio::net::TcpStream::connect(address).await.unwrap();
    tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect("veg-hub.local".try_into().unwrap(), socket)
        .await
        .ok()
}
/// One request over the real node listener. `None` means the hub closed the connection unanswered.
async fn as_member(
    address: std::net::SocketAddr,
    credential: &veg_common::tls::FleetTls,
    route: &str,
) -> Option<(u16, Value)> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = member_stream(address, credential).await?;
    let request = format!(
        "POST /nodes/{}/{route} HTTP/1.1\r\nHost: veg-hub.local\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
        credential.node_id
    );
    stream.write_all(request.as_bytes()).await.ok()?;
    let mut response = Vec::new();
    let _ = stream.read_to_end(&mut response).await;
    let text = String::from_utf8(response).unwrap();
    let status = text.split(' ').nth(1)?.parse().unwrap();
    let body = text.split_once("\r\n\r\n").map_or("", |(_, body)| body);
    Some((status, serde_json::from_str(body).unwrap_or(Value::Null)))
}

/// A hub serving nodes, and one member whose certificate is `age` days old.
async fn serving_member(
    path: &Path,
    age: i64,
) -> (
    Shared,
    std::net::SocketAddr,
    veg_common::tls::FleetTls,
    crate::api::Shared,
) {
    let h = hub(path);
    let machine = machine(41);
    let mut credential: veg_common::tls::FleetTls =
        serde_json::from_value(serde_json::to_value(&h.lock().unwrap().tls).unwrap()).unwrap();
    credential.node_id = format!("node-{}", &machine.fingerprint[..58]);
    credential
        .issue_node_leaves(time::OffsetDateTime::now_utc() - time::Duration::days(age))
        .unwrap();
    h.lock()
        .unwrap()
        .db
        .execute(
            "INSERT INTO machines(fingerprint,record,client) VALUES(?,?,?)",
            params![
                machine.fingerprint,
                serde_json::to_string(&machine).unwrap(),
                credential.client
            ],
        )
        .unwrap();
    let tls = Arc::new(h.lock().unwrap().tls.serving());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls.server_config().unwrap()));
    let store = crate::rollup::Store::open(Path::new(":memory:")).unwrap();
    let inbox = Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox {
        adoption: Some(h.clone()),
        monitoring: Some(Arc::new(Mutex::new(store))),
        ..Default::default()
    }));
    let served = inbox.clone();
    tokio::spawn(async move {
        crate::serve_nodes(listener, acceptor, tls, served, Duration::from_secs(3600))
            .await
            .unwrap();
    });
    (h, address, credential, inbox)
}

#[tokio::test]
async fn member_renews_its_own_certificate_and_keeps_the_old_one_until_it_expires() {
    let (h, address, old, _) = serving_member(Path::new(":memory:"), 61).await;
    let (status, issued) = as_member(address, &old, "renew").await.unwrap();
    assert_eq!(status, 200);
    let mut renewed: veg_common::tls::FleetTls =
        serde_json::from_value(serde_json::to_value(&old).unwrap()).unwrap();
    renewed.client = serde_json::from_value(issued["client"].clone()).unwrap();
    renewed.client_key = serde_json::from_value(issued["client_key"].clone()).unwrap();
    assert_eq!(issued["node_id"], old.node_id);
    assert!(issued.get("ca_key").is_none());

    // The reply may be lost, or the member rolled back or restored: both certificates work.
    assert_eq!(as_member(address, &old, "telemetry").await.unwrap().0, 204);
    assert_eq!(as_member(address, &old, "renew").await.unwrap().0, 429);
    assert_eq!(
        as_member(address, &renewed, "telemetry").await.unwrap().0,
        204
    );
    assert_eq!(
        h.lock().unwrap().member(&old.node_id).unwrap().1,
        renewed.client
    );
    assert_eq!(as_member(address, &old, "telemetry").await.unwrap().0, 204);
    assert_eq!(
        h.lock().unwrap().member(&old.node_id).unwrap().1,
        renewed.client,
        "an older certificate never replaces the pinned one"
    );
    // Otherwise a stolen copy of a replaced certificate could renew itself forever.
    h.lock().unwrap().renewals.clear();
    assert_eq!(as_member(address, &old, "renew").await.unwrap().0, 403);
    assert_eq!(as_member(address, &renewed, "renew").await.unwrap().0, 200);

    // A machine the owner removed cannot return with either certificate.
    h.lock()
        .unwrap()
        .db
        .execute("UPDATE machines SET client=NULL", [])
        .unwrap();
    assert!(as_member(address, &renewed, "telemetry").await.is_none());
    assert!(as_member(address, &old, "telemetry").await.is_none());
}

#[tokio::test]
async fn restored_hub_accepts_members_that_renewed_after_the_backup() {
    let (h, address, backed_up, _) = serving_member(Path::new(":memory:"), 40).await;
    let reissue = |age| {
        let mut credential: veg_common::tls::FleetTls =
            serde_json::from_value(serde_json::to_value(&backed_up).unwrap()).unwrap();
        credential
            .issue_node_leaves(time::OffsetDateTime::now_utc() - time::Duration::days(age))
            .unwrap();
        credential
    };
    let newer = reissue(5);
    let earlier_adoption = reissue(41);
    assert!(
        as_member(address, &earlier_adoption, "telemetry")
            .await
            .is_none()
    );
    assert_eq!(
        as_member(address, &newer, "telemetry").await.unwrap().0,
        204
    );
    // Renewing does not move the line: this adoption's certificates count, earlier ones never.
    assert_eq!(
        as_member(address, &reissue(20), "telemetry")
            .await
            .unwrap()
            .0,
        204
    );
    assert!(
        as_member(address, &earlier_adoption, "telemetry")
            .await
            .is_none()
    );
    // A certificate names one machine; it cannot be used for an unknown one.
    let mut stranger = reissue(1);
    stranger.node_id = format!("node-{}", "ab".repeat(29));
    stranger.renew_node_leaves().unwrap();
    assert!(as_member(address, &stranger, "telemetry").await.is_none());
    assert_eq!(
        h.lock().unwrap().member(&backed_up.node_id).unwrap().1,
        newer.client
    );
    let known: Vec<String> = h
        .lock()
        .unwrap()
        .db
        .prepare("SELECT address FROM addresses JOIN machines USING(fingerprint)")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<std::result::Result<_, _>>()
        .unwrap();
    assert_eq!(known, ["127.0.0.1"], "`veg owner recover` finds the member");
}

/// A request to the owner API, after sign-in.
async fn owner_api(inbox: &crate::api::Shared, path: &str, body: Value) -> (StatusCode, Value) {
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;
    let response = crate::api::router(inbox.clone())
        .oneshot(
            Request::post(path)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}
/// What Canopy sends once the owner used their passkey.
fn signed(pending: &Value) -> Value {
    let op: Operation = serde_json::from_value(pending["operation"].clone()).unwrap();
    assert_eq!(pending["digest"], identity::hex(&op.digest()));
    json!({"operation":op,"assertion":assertion(&op)})
}

#[tokio::test]
async fn owner_removes_an_enrolled_machine_and_it_cannot_come_back_by_itself() {
    let (h, address, member, inbox) = serving_member(Path::new(":memory:"), 61).await;
    let node = member.node_id.clone();
    let remove = format!("/owner/nodes/{node}/remove");
    let telemetry = || {
        axum::http::Request::post(format!("/nodes/{node}/telemetry"))
            .header("content-type", "application/json")
            .body("{}".to_owned())
            .unwrap()
    };
    // It has its certificate, so it may act as a member before it ever reported. Forgetting
    // without a passkey, or discovering it again, is only for machines that never joined.
    let fingerprint = h.lock().unwrap().member(&node).unwrap().0;
    let rediscovered = Machine {
        address: Some("192.168.1.2:4761".parse().unwrap()),
        ..machine(41)
    };
    for state in ["Delivering", "Delivered", "Awaiting approval"] {
        h.lock().unwrap().state(&fingerprint, state).unwrap();
        let without_passkey = json!({"fingerprint":fingerprint});
        let (status, _) = route(&h, "POST", "/owner/adoption/forget", without_passkey).await;
        assert_eq!(status, StatusCode::CONFLICT);
        let mut h = h.lock().unwrap();
        assert!(h.remember_discovery(&rediscovered).is_err());
        assert!(h.member(&node).is_some());
    }
    let mut open = connect(address, &member).await;
    assert_eq!(open.send_request(telemetry()).await.unwrap().status(), 204);
    inbox.lock().await.relay.seen.insert(node.clone(), 1);
    let seen = node.clone();
    crate::rollup::run(&inbox, move |store| {
        store.register(&seen, now().cast_signed() - 3600)?;
        store.maintain(now().cast_signed())
    })
    .await
    .unwrap();
    let monitored = || crate::rollup::run(&inbox, |store| store.nodes());
    assert_eq!(monitored().await.unwrap()[0]["node"], node);
    let without_passkey = json!({"fingerprint":fingerprint});
    let (status, _) = route(&h, "POST", "/owner/adoption/forget", without_passkey).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _) = owner_api(&inbox, "/owner/nodes/hub/remove", Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, pending) = owner_api(&inbox, &remove, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    // Without the owner's passkey nothing changes, and the request is spent.
    let mut forged = signed(&pending);
    forged["assertion"]["response"]["signature"] = json!(vec![0; 64]);
    let (status, _) = owner_api(&inbox, "/owner/approvals", forged).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = owner_api(&inbox, "/owner/approvals", signed(&pending)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(open.send_request(telemetry()).await.unwrap().status(), 204);

    // The hub makes these requests itself. A machine cannot put one in the queue.
    let (_, pending) = owner_api(&inbox, &remove, Value::Null).await;
    inbox.lock().await.requests.clear();
    let again = axum::http::Request::post(format!("/nodes/{node}/requests"))
        .header("content-type", "application/json")
        .body(pending.to_string())
        .unwrap();
    assert_eq!(open.send_request(again).await.unwrap().status(), 400);
    let approval = signed(&pending);
    let (status, _) = owner_api(&inbox, "/owner/approvals", approval.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let queued = (node.clone(), pending);
    inbox.lock().await.requests.push(queued.clone());
    let (status, done) = owner_api(&inbox, "/owner/approvals", approval.clone()).await;
    assert_eq!(
        (status, done),
        (StatusCode::OK, json!({"status":"applied"}))
    );
    // Even a connection that was open before stops at its next request.
    assert_eq!(open.send_request(telemetry()).await.unwrap().status(), 403);
    assert!(as_member(address, &member, "telemetry").await.is_none());
    assert!(as_member(address, &member, "renew").await.is_none());
    // Nor does a certificate it was given just before help.
    let fresh = h.lock().unwrap().issuer().mint(&node).unwrap();
    let mut renewed: veg_common::tls::FleetTls =
        serde_json::from_value(serde_json::to_value(&member).unwrap()).unwrap();
    renewed.client = serde_json::from_value(fresh["client"].clone()).unwrap();
    renewed.client_key = serde_json::from_value(fresh["client_key"].clone()).unwrap();
    assert!(as_member(address, &renewed, "telemetry").await.is_none());
    let rows = crate::api::fleet_nodes(&inbox).await.unwrap().0;
    assert!(rows.as_array().unwrap().iter().all(|r| r["node"] != node));
    assert_eq!(monitored().await.unwrap(), json!([]));
    let (status, _) = owner_api(&inbox, &remove, Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Should it belong here again, a kept copy of that approval does not remove it a second time.
    h.lock()
        .unwrap()
        .db
        .execute(
            "INSERT INTO machines(fingerprint,record,client) VALUES(?1,?2,?3)",
            params![
                fingerprint,
                serde_json::to_string(&machine(41)).unwrap(),
                member.client
            ],
        )
        .unwrap();
    inbox.lock().await.requests.push(queued);
    let (status, _) = owner_api(&inbox, "/owner/approvals", approval).await;
    assert_ne!(status, StatusCode::OK);
    assert!(h.lock().unwrap().member(&node).is_some());
}

/// The owner's request to remove this machine.
fn removal(node: &str, id: u8) -> Operation {
    Operation {
        kind: "remove-machine".into(),
        node: node.into(),
        target: "fleet".into(),
        parameters: BTreeMap::new(),
        id: [id; 32],
        expires: now() + 300,
    }
}

#[tokio::test]
async fn machine_that_fills_the_queue_can_still_be_removed() {
    let (h, address, member, inbox) = serving_member(Path::new(":memory:"), 5).await;
    let node = member.node_id.clone();
    // A request that never expires would stay there for good.
    let mut forever = removal(&node, 9);
    forever.kind = "restore".into();
    let mut open = connect(address, &member).await;
    for (expires, expected) in [(u64::MAX, 400), (now() + 3600, 400), (now() + 900, 204)] {
        forever.expires = expires;
        let digest = identity::hex(&forever.digest());
        let request = axum::http::Request::post(format!("/nodes/{node}/requests"))
            .body(json!({"operation":forever,"digest":digest}).to_string())
            .unwrap();
        assert_eq!(open.send_request(request).await.unwrap().status(), expected);
    }
    // Canopy offers this for a member only.
    insert_machine(&h, &machine(42));
    let rows = crate::api::fleet_nodes(&inbox).await.unwrap().0;
    let rows = rows.as_array().unwrap().iter();
    for row in rows.filter(|row| row["role"] == "node") {
        assert_eq!(row["member"], row["node"] == node, "{row}");
    }
    let filler = json!({"operation":{"kind":"restore","expires":now() + 600}});
    inbox.lock().await.requests = vec![(node.clone(), filler); 128];
    let remove = format!("/owner/nodes/{node}/remove");
    let (_, first) = owner_api(&inbox, &remove, Value::Null).await;
    let (status, second) = owner_api(&inbox, &remove, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    // Asking twice leaves one request.
    assert_eq!(inbox.lock().await.requests.len(), 129);
    let (status, _) = owner_api(&inbox, "/owner/approvals", signed(&first)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = owner_api(&inbox, "/owner/approvals", signed(&second)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(inbox.lock().await.requests.is_empty());
}

#[tokio::test]
async fn hub_that_stopped_right_after_a_removal_raises_no_alert_for_it() {
    let (h, _, member, inbox) = serving_member(Path::new(":memory:"), 5).await;
    let node = member.node_id.clone();
    let seen = node.clone();
    let register =
        move |store: &mut crate::rollup::Store| store.register(&seen, now().cast_signed() - 3600);
    crate::rollup::run(&inbox, register).await.unwrap();
    let (_, pending) = owner_api(&inbox, &format!("/owner/nodes/{node}/remove"), Value::Null).await;
    let operation = serde_json::from_value(pending["operation"].clone()).unwrap();
    // The removal is stored, and the hub starts again before it did anything else.
    h.lock().unwrap().remove(&operation).unwrap();
    crate::api::machines::forget_removed(&inbox).await;
    let alerts = move |store: &mut crate::rollup::Store| {
        store.maintain(now().cast_signed())?;
        store.notifications(&node, 0)
    };
    assert!(crate::rollup::run(&inbox, alerts).await.unwrap().is_empty());
}

#[tokio::test]
async fn report_that_arrives_during_a_removal_leaves_nothing_behind() {
    use tower::ServiceExt;
    let (_, _, member, inbox) = serving_member(Path::new(":memory:"), 5).await;
    let node = member.node_id.clone();
    let operation = Operation {
        kind: "restore".into(),
        node: node.clone(),
        target: "project".into(),
        parameters: BTreeMap::new(),
        id: [1; 32],
        expires: now() + 60,
    };
    let digest = identity::hex(&operation.digest());
    let sample = serde_json::to_value(veg_common::monitoring::Sample::default()).unwrap();
    for (path, body) in [
        ("telemetry", json!({})),
        ("metrics", sample),
        ("requests", json!({"operation":operation,"digest":digest})),
        // These hand out the owner's instructions and typing.
        ("control", json!({})),
        ("shell", json!({})),
        ("desktop", json!({})),
    ] {
        for removed in [true, false] {
            inbox.lock().await.forget(&node);
            let earlier = node.clone();
            let forget = move |store: &mut crate::rollup::Store| store.forget(&earlier);
            crate::rollup::run(&inbox, forget).await.unwrap();
            // Accepted when the request starts, and perhaps not any more when all of it is here.
            let first = Arc::new(std::sync::atomic::AtomicBool::new(true));
            let accepted =
                move || first.swap(false, std::sync::atomic::Ordering::SeqCst) || !removed;
            let principal = crate::authz::Principal::Node(node.clone());
            let app =
                crate::nodeapi::router(crate::authz::Listener::Node, principal, inbox.clone());
            // The desktop waits for work in a request of its own.
            let method = if path == "desktop" { "GET" } else { "POST" };
            let request = axum::http::Request::builder()
                .method(method)
                .uri(format!("/nodes/{node}/{path}"))
                .header("content-type", "application/json")
                .body(axum::body::Body::from(body.to_string()))
                .unwrap();
            let answer = crate::nodeapi::while_accepted(app, accepted)
                .oneshot(request)
                .await
                .unwrap();
            assert_eq!(answer.status().is_success(), !removed, "{path}");
            if removed {
                let inbox = inbox.lock().await;
                assert!(inbox.telemetry.is_empty() && inbox.relay.seen.is_empty());
                assert!(inbox.requests.is_empty());
                let store = inbox.monitoring.as_ref().unwrap().lock().unwrap();
                assert_eq!(store.nodes().unwrap(), json!([]));
            }
        }
    }
    // Should something remain all the same, no work is queued for it.
    let stranger = format!("node-{}", "ab".repeat(29));
    let time = crate::rollup::now();
    inbox.lock().await.relay.seen.insert(stranger.clone(), time);
    let refused = crate::aggregate::dispatch(inbox, stranger, vec!["update-status".into()]);
    assert_eq!(refused.await.unwrap_err().0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn name_that_was_taken_since_the_request_refuses_the_adoption() {
    let h = hub(Path::new(":memory:"));
    let mut m = machine(7);
    m.address = Some("127.0.0.1:4761".parse().unwrap());
    insert_machine(&h, &m);
    let op = prepare_machine(&h, &m).await;
    let mut other = machine(8);
    other.name = "carrot".into();
    insert_machine(&h, &other);
    let delivery = json!({"id":identity::hex(&op.id),"assertion":assertion(&op),"codes":{&m.fingerprint:"ab".repeat(32)}});
    let (status, _) = route(&h, "POST", "/owner/adoption/deliver", delivery).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(h.lock().unwrap().enrolled().unwrap().is_empty());
}

/// The listener where machines join, as the hub runs it.
async fn joining(h: &Shared) -> std::net::SocketAddr {
    let config = h.lock().unwrap().tls.serving().joining_config().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    tokio::spawn(bootstrap(listener, acceptor, h.clone()));
    address
}
async fn ask_to_return(
    address: std::net::SocketAddr,
    credential: &veg_common::tls::FleetTls,
    key: [u8; 32],
) -> std::result::Result<Value, &'static str> {
    ask_as(address, credential, key, "garlic").await
}
/// What a member does when the hub does not accept it: the machine's own code.
async fn ask_as(
    address: std::net::SocketAddr,
    credential: &veg_common::tls::FleetTls,
    key: [u8; 32],
    hostname: &'static str,
) -> std::result::Result<Value, &'static str> {
    use tokio_rustls::rustls::{self, pki_types::PrivatePkcs8KeyDer};
    let mut roots = rustls::RootCertStore::empty();
    roots.add(credential.ca.clone().into()).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let key_der = PrivatePkcs8KeyDer::from(credential.client_key.clone());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(roots)
        .with_client_auth_cert(vec![credential.client.clone().into()], key_der.into())
        .unwrap();
    tokio::task::spawn_blocking(move || {
        let name = "veg-hub.local".try_into().unwrap();
        let connection = rustls::ClientConnection::new(Arc::new(config), name).unwrap();
        let socket = std::net::TcpStream::connect(address).unwrap();
        let mut stream = rustls::StreamOwned::new(connection, socket);
        let facts = json!({"model":"ThinkCentre"});
        veg_node::adopt::fleet::ask_to_return(&mut stream, &key, hostname, &facts)
    })
    .await
    .unwrap()
}
fn aged(member: &veg_common::tls::FleetTls, days: i64) -> veg_common::tls::FleetTls {
    let mut credential: veg_common::tls::FleetTls =
        serde_json::from_value(serde_json::to_value(member).unwrap()).unwrap();
    let issued = time::OffsetDateTime::now_utc() - time::Duration::days(days);
    credential.issue_node_leaves(issued).unwrap();
    credential
}
async fn state(inbox: &crate::api::Shared, node: &str) -> Option<Value> {
    let rows = crate::api::fleet_nodes(inbox).await.unwrap().0;
    let row = rows.as_array().unwrap().iter().find(|r| r["node"] == node);
    row.map(|r| r["state"].clone())
}

/// The same hub after its process started again: only what is on its disk is left.
fn restarted(h: &Shared, path: &Path) -> Shared {
    let again = hub(path);
    let tls = serde_json::to_value(&h.lock().unwrap().tls).unwrap();
    again.lock().unwrap().tls = serde_json::from_value(tls).unwrap();
    again
}

#[tokio::test]
async fn machine_with_an_expired_certificate_comes_back_when_the_owner_approves() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("adoption.sqlite");
    let (h, address, expired, inbox) = serving_member(&path, 100).await;
    let door = joining(&h).await;
    let node = expired.node_id.clone();
    let back = format!("/owner/nodes/{node}/return");
    assert!(as_member(address, &expired, "telemetry").await.is_none());
    let (status, _) = owner_api(&inbox, &back, Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT, "it has not asked");

    let waiting = Ok(json!({"status":"waiting"}));
    assert_eq!(ask_to_return(door, &expired, [41; 32]).await, waiting);
    assert_eq!(state(&inbox, &node).await.unwrap(), "Wants to come back");
    // It still belongs here and trusts the owner's passkey, so replacing that includes it.
    let identity = dir.path().join("identity.json");
    std::fs::write(&identity, r#"{"node_id":"hub"}"#).unwrap();
    let inventory = json!({"action":"inventory"});
    let asked = owner_api(&inbox, "/owner/passkey", inventory);
    let paths = (identity, dir.path().join("none.sock"));
    let (_, machines) = crate::api::LOCAL_PATHS.scope(paths, asked).await;
    let machines = machines.as_array().unwrap();
    assert!(machines.iter().any(|m| m["node"] == node.as_str()));
    // A copy of a certificate from before, or another machine's key, gets nowhere.
    let older = aged(&expired, 160);
    assert!(ask_to_return(door, &older, [41; 32]).await.is_err());
    assert!(ask_to_return(door, &expired, [42; 32]).await.is_err());

    let (status, pending) = owner_api(&inbox, &back, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    let mut forged = signed(&pending);
    forged["assertion"]["response"]["signature"] = json!(vec![0; 64]);
    let (status, _) = owner_api(&inbox, "/owner/approvals", forged).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(ask_to_return(door, &expired, [41; 32]).await, waiting);

    let (_, pending) = owner_api(&inbox, &back, Value::Null).await;
    // So that the owner can tell whether it is theirs.
    assert_eq!(pending["operation"]["parameters"]["model"], "ThinkCentre");
    assert_eq!(pending["operation"]["parameters"]["disk_serial"], "unknown");
    let (status, _) = owner_api(&inbox, "/owner/approvals", signed(&pending)).await;
    assert_eq!(status, StatusCode::OK);
    // The hub may restart before the machine asks again. The approval stands.
    let door = joining(&restarted(&h, &path)).await;
    assert!(ask_to_return(door, &older, [41; 32]).await.is_err());
    let (first, second) = tokio::join!(
        ask_to_return(door, &expired, [41; 32]),
        ask_to_return(door, &expired, [41; 32])
    );
    let mut answer = first.unwrap();
    assert_eq!(answer["status"], "approved");
    assert_eq!(second.unwrap(), answer, "one approval, one certificate");
    // Until it uses that, not even its own expired certificate works.
    assert!(as_member(address, &expired, "telemetry").await.is_none());
    // The answer may be lost on the way; asking again gives the same certificate.
    let door = joining(&restarted(&h, &path)).await;
    assert_eq!(
        ask_to_return(door, &expired, [41; 32]).await.unwrap(),
        answer
    );
    let renewed =
        veg_node::activation::accept_renewal(&expired, answer["credential"].take()).unwrap();
    assert_eq!(
        as_member(address, &renewed, "telemetry").await.unwrap().0,
        204
    );
    assert_eq!(state(&inbox, &node).await.unwrap(), "Ready");
    // Once it is back, the expired certificate is worth nothing and the hub keeps no copy.
    assert!(ask_to_return(door, &expired, [41; 32]).await.is_err());
    let kept = "SELECT COUNT(*) FROM let_back";
    let kept: i64 = h
        .lock()
        .unwrap()
        .db
        .query_row(kept, [], |r| r.get(0))
        .unwrap();
    assert_eq!(kept, 0);
}

#[tokio::test]
async fn machine_the_hub_does_not_know_comes_back_only_when_the_owner_approves() {
    let (h, address, member, inbox) = serving_member(Path::new(":memory:"), 5).await;
    let door = joining(&h).await;
    let node = member.node_id.clone();
    // Accepted machines have no business here.
    assert!(ask_to_return(door, &member, [41; 32]).await.is_err());
    h.lock().unwrap().remove(&removal(&node, 9)).unwrap();
    assert_eq!(state(&inbox, &node).await, None);
    // A copy of an older certificate gets nowhere, even if it asks first.
    let older = aged(&member, 30);
    assert!(ask_to_return(door, &older, [41; 32]).await.is_err());
    for _ in 0..2 {
        let answer = ask_to_return(door, &member, [41; 32]).await.unwrap();
        assert_eq!(answer, json!({"status":"waiting"}));
        assert!(as_member(address, &member, "telemetry").await.is_none());
    }

    let back = format!("/owner/nodes/{node}/return");
    let mut other = machine(7);
    other.name = "Garlic".into();
    insert_machine(&h, &other);
    // A machine that only waits to join holds no name. Nor does what is left of an unfinished
    // adoption of this machine itself.
    let mut left = machine(41);
    left.name = "Garlic".into();
    insert_machine(&h, &left);
    let (status, _) = owner_api(&inbox, &back, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    let enrol = |client: Option<Vec<u8>>| {
        let h = h.lock().unwrap();
        let set = "UPDATE machines SET client=?2 WHERE fingerprint=?1";
        h.db.execute(set, params![other.fingerprint, client])
            .unwrap();
    };
    enrol(Some(vec![1]));
    let (status, _) = owner_api(&inbox, &back, Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT, "the name is taken");
    enrol(None);

    // The owner approves one certificate. Another one in its place needs another approval.
    let (_, pending) = owner_api(&inbox, &back, Value::Null).await;
    let newer = aged(&member, 2);
    ask_to_return(door, &newer, [41; 32]).await.unwrap();
    let (status, _) = owner_api(&inbox, "/owner/approvals", signed(&pending)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(as_member(address, &newer, "telemetry").await.is_none());
    // Nor may it take another name than the one the owner saw.
    let (_, pending) = owner_api(&inbox, &back, Value::Null).await;
    assert_eq!(pending["operation"]["parameters"]["name"], "garlic");
    ask_as(door, &newer, [41; 32], "leek").await.unwrap();
    let (status, _) = owner_api(&inbox, "/owner/approvals", signed(&pending)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    ask_to_return(door, &newer, [41; 32]).await.unwrap();

    let (_, pending) = owner_api(&inbox, &back, Value::Null).await;
    let (status, _) = owner_api(&inbox, "/owner/approvals", signed(&pending)).await;
    assert_eq!(status, StatusCode::OK);
    let used = signed(&pending);
    // Only the certificate made for this approval counts: not the one it showed, an older one, or
    // one it was given before the owner removed it and never showed.
    let unseen = aged(&member, 1);
    for other in [&newer, &member, &unseen] {
        assert!(as_member(address, other, "telemetry").await.is_none());
    }
    let waiting = json!({"status":"waiting"});
    assert_eq!(
        ask_to_return(door, &unseen, [41; 32]).await.unwrap(),
        waiting
    );
    let machines = h.lock().unwrap().list().unwrap();
    let back_again: Vec<_> = machines
        .iter()
        .filter(|m| m.fingerprint == machine(41).fingerprint)
        .map(|m| (m.name.as_str(), m.model.as_str()))
        .collect();
    assert_eq!(back_again, [("garlic", "ThinkCentre")]);
    // Workspaces on other machines find it where it asked from.
    let found = machines
        .iter()
        .find(|m| m.fingerprint == machine(41).fingerprint);
    assert_eq!(
        found.unwrap().address,
        Some("127.0.0.1:4761".parse().unwrap())
    );

    // Removed before it picked up its certificate, it can still ask with the one it has. The
    // approval from before is used up.
    h.lock().unwrap().asking.clear();
    h.lock().unwrap().remove(&removal(&node, 10)).unwrap();
    assert_eq!(
        ask_to_return(door, &newer, [41; 32]).await.unwrap(),
        waiting
    );
    let queued = (node.clone(), json!({"operation":used["operation"]}));
    inbox.lock().await.requests.push(queued);
    let (status, _) = owner_api(&inbox, "/owner/approvals", used).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(h.lock().unwrap().member(&node).is_none());
}

#[tokio::test]
async fn machine_that_never_picked_up_its_new_certificate_can_ask_again() {
    let (h, _, expired, inbox) = serving_member(Path::new(":memory:"), 200).await;
    let door = joining(&h).await;
    let node = expired.node_id.clone();
    let back = format!("/owner/nodes/{node}/return");
    let waiting = Ok(json!({"status":"waiting"}));
    assert_eq!(ask_to_return(door, &expired, [41; 32]).await, waiting);
    let (_, pending) = owner_api(&inbox, &back, Value::Null).await;
    let (status, _) = owner_api(&inbox, "/owner/approvals", signed(&pending)).await;
    assert_eq!(status, StatusCode::OK);
    // It stayed off until the new one had expired too.
    let unused = aged(&expired, 95).client.clone();
    let set = "UPDATE machines SET client=?1";
    h.lock().unwrap().db.execute(set, [unused]).unwrap();
    assert_eq!(ask_to_return(door, &expired, [41; 32]).await, waiting);
    let (_, pending) = owner_api(&inbox, &back, Value::Null).await;
    let (status, _) = owner_api(&inbox, "/owner/approvals", signed(&pending)).await;
    assert_eq!(status, StatusCode::OK);
    let answer = ask_to_return(door, &expired, [41; 32]).await.unwrap();
    assert_eq!(answer["status"], "approved");
}
