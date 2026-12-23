use super::*;
use p256::{Sec1Point, SecretKey};
use tower::ServiceExt;
fn sub() -> Subscription {
    Subscription { endpoint: "https://fcm.googleapis.com/fcm/send/test".into(), keys: Keys {
        p256dh: "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4".into(), auth: "BTBZMqHH6r4Tts7J_aSIgg".into() } }
}
#[test]
fn encryption_rfc8291_vector_and_randomized_roundtrip() {
    let secret =
        SecretKey::from_slice(&decode("q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94").unwrap())
            .unwrap();
    let auth = decode(&sub().keys.auth).unwrap();
    let cipher = decode("DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN").unwrap();
    assert_eq!(
        encryption::decrypt(&cipher, &secret, &auth).unwrap(),
        b"When I grow up, I want to be a watermelon"
    );
    let plain = Event::Approval([42; 32]).payload();
    let first = encryption::encrypt(
        &plain,
        Sec1Point::from(secret.public_key()).as_bytes(),
        &auth,
    )
    .unwrap();
    let second = encryption::encrypt(
        &plain,
        Sec1Point::from(secret.public_key()).as_bytes(),
        &auth,
    )
    .unwrap();
    assert_ne!(first, second);
    let mut damaged = first.clone();
    *damaged.last_mut().unwrap() ^= 1;
    assert!(encryption::decrypt(&damaged, &secret, &auth).is_err());
    assert!(encryption::decrypt(&first, &secret, &[0; 16]).is_err());
    assert_eq!(encryption::decrypt(&first, &secret, &auth).unwrap(), plain);
}
#[test]
fn vapid_signature_claims_and_persistence() {
    let d = tempfile::tempdir().unwrap();
    let p = configured(d.path());
    let a = p.authorization("https://fcm.googleapis.com", 4600).unwrap();
    let token = a
        .strip_prefix("vapid t=")
        .unwrap()
        .split(',')
        .next()
        .unwrap();
    let parts: Vec<_> = token.split('.').collect();
    let claims: serde_json::Value = serde_json::from_slice(&decode(parts[1]).unwrap()).unwrap();
    assert_eq!(claims["aud"], "https://fcm.googleapis.com");
    assert_eq!(claims["exp"], 4600);
    assert_eq!(claims["sub"], "https://owner.example.com");
    verify_independently(&a);
    signature::UnparsedPublicKey::new(
        &signature::ECDSA_P256_SHA256_FIXED,
        p.key.public_key().as_ref(),
    )
    .verify(
        format!("{}.{}", parts[0], parts[1]).as_bytes(),
        &decode(parts[2]).unwrap(),
    )
    .unwrap();
    let id = p.subscribe(sub()).unwrap();
    assert_eq!(
        configured(d.path()).key.public_key().as_ref(),
        p.key.public_key().as_ref()
    );
    assert!(
        Push::open(d.path())
            .unwrap()
            .stored
            .lock()
            .unwrap()
            .devices
            .contains_key(&id)
    );
    p.revoke(&id).unwrap();
    assert!(
        Push::open(d.path())
            .unwrap()
            .stored
            .lock()
            .unwrap()
            .devices
            .is_empty()
    );
    fs::set_permissions(
        d.path().join("push/vapid.pk8"),
        std::os::unix::fs::PermissionsExt::from_mode(0o644),
    )
    .unwrap();
    assert!(Push::open(d.path()).is_err());
}
#[test]
fn members_hold_finished_messages_about_the_hub_and_nothing_else() {
    let d = tempfile::tempdir().unwrap();
    let p = configured(d.path());
    assert!(p.hub_messages().unwrap().down.is_empty());
    p.subscribe(sub()).unwrap();
    let messages = p.hub_messages().unwrap();
    let secret =
        SecretKey::from_slice(&decode("q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94").unwrap())
            .unwrap();
    let auth = decode(&sub().keys.auth).unwrap();
    for (held, state) in [(&messages.down, "down"), (&messages.back, "back")] {
        let [message] = held.as_slice() else {
            panic!("one device")
        };
        assert_eq!(message.url, sub().endpoint);
        verify_independently(&message.authorization);
        let token = message.authorization.split('.').nth(1).unwrap();
        let claims: serde_json::Value = serde_json::from_slice(&decode(token).unwrap()).unwrap();
        let left = claims["exp"].as_u64().unwrap() - now();
        assert!((22 * 3600..24 * 3600).contains(&left), "{left}");
        let text = encryption::decrypt(&message.body, &secret, &auth).unwrap();
        let text: serde_json::Value = serde_json::from_slice(&text).unwrap();
        assert_eq!(text["hub"], state);
        assert_eq!(text["url"], "/#monitoring");
    }
    // A delivery in progress must not look like a dead hub.
    let delivering = p.stored.lock().unwrap();
    assert!(p.hub_messages().is_err());
    drop(delivering);
    // Holding them must not reveal what would be needed to write another one.
    let held = serde_json::to_string(&messages).unwrap();
    assert!(!held.contains(&sub().keys.auth) && !held.contains(&sub().keys.p256dh));
}
#[test]
fn endpoints_payloads_urgency_and_digest() {
    for endpoint in [
        "http://fcm.googleapis.com/a",
        "https://fcm.googleapis.com.evil.test/a",
        "https://127.0.0.1/a",
        "https://evil@fcm.googleapis.com/a",
        "https://fcm.googleapis.com:8443/a",
        "https://x.y.notify.windows.com/a",
        "https://web.push.apple.com/a#secret",
    ] {
        let mut s = sub();
        s.endpoint = endpoint.into();
        assert!(s.validate().is_err(), "{endpoint}");
    }
    for kind in [
        AlertKind::Pool,
        AlertKind::Memory,
        AlertKind::OnBattery,
        AlertKind::BatteryLow,
        AlertKind::Offline,
        AlertKind::Stuck,
        AlertKind::Spend,
    ] {
        let e = Event::Alert(kind, 1);
        assert_eq!(e.immediate(), kind != AlertKind::Spend);
        let v: serde_json::Value = serde_json::from_slice(&e.payload()).unwrap();
        assert_eq!(v.as_object().unwrap().len(), 2);
        assert_eq!(v["title"], "Fleet needs attention");
        assert_eq!(v["url"], "/#alert-1");
    }
    let d = tempfile::tempdir().unwrap();
    let p = configured(d.path());
    p.notify(Event::Alert(AlertKind::Spend, 1)).unwrap();
    assert!(configured(d.path()).stored.lock().unwrap().digest);
    p.stored.lock().unwrap().next_digest = 8 * 3600;
    p.digest(8 * 3600).unwrap();
    assert!(!p.stored.lock().unwrap().digest);
    p.notify(Event::Alert(AlertKind::Spend, 1)).unwrap();
    p.digest(9 * 3600).unwrap();
    assert!(p.stored.lock().unwrap().digest);
    let secret = SecretKey::from_slice(&[1; 32]).unwrap();
    assert_eq!(Sec1Point::from(secret.public_key()).as_bytes().len(), 65);
}
#[tokio::test]
async fn api_requires_passkey_session_and_supports_revocation() {
    let d = tempfile::tempdir().unwrap();
    let p = configured(d.path());
    let app = router(p)
        .layer(axum::middleware::from_fn_with_state(
            crate::owner::test_session(),
            crate::owner::session,
        ))
        .layer(axum::Extension(crate::owner::test_identity()));
    for path in ["/owner/push", "/owner/push/revoke"] {
        let req = axum::http::Request::builder()
            .uri(path)
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(req).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
    }
    let req = axum::http::Request::builder()
        .uri("/owner/push")
        .header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)))
        .body(axum::body::Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::OK
    );
    let request = |path: &str, body: serde_json::Value| {
        axum::http::Request::builder()
            .method("POST")
            .uri(path)
            .header("cookie", format!("__Host-veg-owner={}", "ab".repeat(32)))
            .header("content-type", "application/json")
            .body(axum::body::Body::from(body.to_string()))
            .unwrap()
    };
    assert_eq!(
        app.clone()
            .oneshot(request("/owner/push", serde_json::to_value(sub()).unwrap()))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        app.clone()
            .oneshot(request(
                "/owner/push/revoke",
                serde_json::json!({"id":sub().id()})
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let mut bad = sub();
    bad.endpoint = "https://127.0.0.1/secret".into();
    assert_eq!(
        app.oneshot(request("/owner/push", serde_json::to_value(bad).unwrap()))
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
}

#[test]
fn rfc8292_example_signature_verification_only() {
    // RFC 8292 section 2.4, Figures 1 and 2 (public test material).
    let input = concat!(
        "eyJ0eXAiOiJKV1QiLCJhbGciOiJFUzI1NiJ9.",
        "eyJhdWQiOiJodHRwczovL3B1c2guZXhhbXBsZS5uZXQiLCJleHAiOjE0NTM1MjM3NjgsInN1YiI6Im1haWx0bzpwdXNoQGV4YW1wbGUuY29tIn0"
    );
    let sig = decode(
        "i3CYb7t4xfxCDquptFOepC9GAu_HLGkMlMuCGSK2rpiUfnK9ojFwDXb1JrErtmysazNjjvW2L9OkSSHzvoD1oA",
    )
    .unwrap();
    let key = decode(
        "BA1Hxzyi1RUM1b5wjxsn7nGxAszw2u61m164i3MrAIxHF6YK5h4SDYic-dRuU_RCPCfA5aq9ojSwk5Y2EmClBPs",
    )
    .unwrap();
    signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, key)
        .verify(input.as_bytes(), &sig)
        .unwrap();
}

fn configured(path: &Path) -> Arc<Push> {
    let p = Push::open(path).unwrap();
    p.configure_subject(&veg_common::install_config::OwnerAccess {
        hostname: "owner.example.com".into(),
        team: "owner".into(),
        audience: "a".repeat(64),
        email: "owner@example.com".into(),
    })
    .unwrap();
    p
}
fn verify_independently(authorization: &str) {
    use openssl::{
        bn::{BigNum, BigNumContext},
        ec::{EcGroup, EcKey, EcPoint},
        ecdsa::EcdsaSig,
        nid::Nid,
    };
    let (token, public) = authorization
        .strip_prefix("vapid t=")
        .unwrap()
        .split_once(", k=")
        .unwrap();
    let parts: Vec<_> = token.split('.').collect();
    assert_eq!(parts.len(), 3);
    let group = EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap();
    let point = EcPoint::from_bytes(
        &group,
        &decode(public).unwrap(),
        &mut BigNumContext::new().unwrap(),
    )
    .unwrap();
    let key = EcKey::from_public_key(&group, &point).unwrap();
    let signature = decode(parts[2]).unwrap();
    let signature = EcdsaSig::from_private_components(
        BigNum::from_slice(&signature[..32]).unwrap(),
        BigNum::from_slice(&signature[32..]).unwrap(),
    )
    .unwrap();
    let input = format!("{}.{}", parts[0], parts[1]);
    assert!(
        signature
            .verify(&openssl::sha::sha256(input.as_bytes()), &key)
            .unwrap()
    );
}
// Only this test build accepts loopback HTTP. Production validation remains HTTPS allowlist-only.
fn mock_push(path: &Path, statuses: &[u16]) -> (Arc<Push>, std::thread::JoinHandle<Vec<Vec<u8>>>) {
    mock_push_delayed(path, statuses, Duration::ZERO)
}
fn mock_push_delayed(
    path: &Path,
    statuses: &[u16],
    delay: Duration,
) -> (Arc<Push>, std::thread::JoinHandle<Vec<Vec<u8>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let mut p = configured(path);
    Arc::get_mut(&mut p).unwrap().test_endpoint = Some(base.clone());
    let mut subscription = sub();
    subscription.endpoint = format!("{base}/send");
    p.stored
        .lock()
        .unwrap()
        .devices
        .insert(subscription.id(), subscription);
    let statuses = statuses.to_vec();
    let task = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for status in statuses {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            let mut socket = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e)
                        if e.kind() == io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => panic!("mock accept: {e}"),
                }
            };
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut bytes = Vec::new();
            let mut byte = [0];
            while !bytes.ends_with(b"\r\n\r\n") {
                socket.read_exact(&mut byte).unwrap();
                bytes.push(byte[0]);
            }
            let headers = String::from_utf8(bytes.clone()).unwrap();
            let length: usize = headers
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length: ")
                        .map(str::to_owned)
                })
                .unwrap()
                .parse()
                .unwrap();
            let start = bytes.len();
            bytes.resize(start + length, 0);
            socket.read_exact(&mut bytes[start..]).unwrap();
            std::thread::sleep(delay);
            write!(socket, "HTTP/1.1 {status} Result\r\nContent-Length: 0\r\nLocation: {base}/redirect-target\r\nConnection: close\r\n\r\n").unwrap();
            requests.push(bytes);
        }
        // A redirected request would connect here; never acknowledge it as a successful test.
        std::thread::sleep(Duration::from_millis(100));
        assert!(matches!(listener.accept(), Err(e) if e.kind() == io::ErrorKind::WouldBlock));
        requests
    });
    (p, task)
}
fn inspected(request: &[u8], urgency: &str) -> serde_json::Value {
    let end = request.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let headers = String::from_utf8(request[..end].to_vec()).unwrap();
    let header = |name: &str| {
        headers
            .lines()
            .find_map(|l| {
                l.split_once(':')
                    .filter(|(k, _)| k.eq_ignore_ascii_case(name))
                    .map(|(_, v)| v.trim())
            })
            .unwrap()
    };
    assert_eq!(header("Content-Encoding"), "aes128gcm");
    assert_eq!(header("TTL"), "3600");
    assert_eq!(header("Urgency"), urgency);
    verify_independently(header("Authorization"));
    let secret =
        SecretKey::from_slice(&decode("q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94").unwrap())
            .unwrap();
    serde_json::from_slice(
        &encryption::decrypt(&request[end..], &secret, &decode(&sub().keys.auth).unwrap()).unwrap(),
    )
    .unwrap()
}
#[test]
fn transport_approval_digest_pruning_redirect_and_bad_entry() {
    assert!(Event::Approval([1; 32]).immediate());
    for status in [201, 404, 410, 302, 403] {
        let d = tempfile::tempdir().unwrap();
        let (p, task) = mock_push(d.path(), &[status]);
        let mut bad = sub();
        bad.endpoint = "https://invalid.example/secret".into();
        p.stored.lock().unwrap().devices.insert("!bad".into(), bad);
        assert!(p.notify(Event::Approval([1; 32])).is_err()); // bad device never stops the good one
        let requests = task.join().unwrap();
        assert_eq!(requests.len(), 1);
        let payload = inspected(&requests[0], "high");
        assert_eq!(
            payload,
            serde_json::json!({"title":"Approval needs attention","url":format!("/#approvals-{}", "01".repeat(32))})
        );
        let stored = p.stored.lock().unwrap();
        assert!(!stored.devices.contains_key("!bad"));
        assert_eq!(
            stored.devices.len(),
            usize::from(!matches!(status, 404 | 410))
        );
        assert!(p.failures.load(Ordering::Relaxed) >= 1);
    }
    let d = tempfile::tempdir().unwrap();
    let (p, task) = mock_push(d.path(), &[201]);
    p.notify(Event::Alert(AlertKind::Spend, 1)).unwrap();
    p.notify(Event::Alert(AlertKind::Spend, 2)).unwrap();
    p.stored.lock().unwrap().next_digest = 8 * 3600;
    p.digest(8 * 3600).unwrap();
    p.digest(8 * 3600 + 60).unwrap();
    let requests = task.join().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        inspected(&requests[0], "normal"),
        serde_json::json!({"title":"Fleet digest needs attention","url":"/#monitoring"})
    );
}
#[tokio::test]
async fn monitoring_transitions_push_once_with_shared_id() {
    let d = tempfile::tempdir().unwrap();
    let (p, task) = mock_push(d.path(), &[201, 201]);
    let inbox = Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox {
        push: Some(p),
        monitoring: Some(Arc::new(Mutex::new(
            crate::rollup::Store::open(&d.path().join("metrics.sqlite")).unwrap(),
        ))),
        ..Default::default()
    }));
    let events = crate::rollup::run(&inbox, |store| {
        let mut sample = veg_common::monitoring::Sample::default();
        sample.host.insert("pool_data_percent".into(), 80.0);
        store.ingest("node", &sample, 1000)?;
        store.ingest("node", &sample, 1301)?; // another bucket, still no repeat
        sample.host.clear();
        store.ingest("node", &sample, 1302)?;
        store.notifications("node", 0)
    })
    .await
    .unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].rule, "pool_recovered");
    let requests = task.join().unwrap();
    assert_eq!(requests.len(), 2);
    for (request, event) in requests.iter().zip(events) {
        assert_eq!(
            inspected(request, "high"),
            serde_json::json!({"title":"Fleet needs attention","url":format!("/#alert-{}",event.id)})
        );
    }
}
#[test]
fn unset_subject_refuses_signing() {
    let d = tempfile::tempdir().unwrap();
    assert!(
        Push::open(d.path())
            .unwrap()
            .authorization("https://web.push.apple.com", 1000)
            .is_err()
    );
}

#[tokio::test]
async fn slow_failed_push_does_not_delay_metrics_or_maintenance() {
    use crate::authz::{Listener, Principal};
    let d = tempfile::tempdir().unwrap();
    let (p, task) = mock_push_delayed(d.path(), &[503], Duration::from_secs(2));
    let inbox = Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox {
        push: Some(p.clone()),
        monitoring: Some(Arc::new(Mutex::new(
            crate::rollup::Store::open(&d.path().join("metrics.sqlite")).unwrap(),
        ))),
        ..Default::default()
    }));
    let app = crate::nodeapi::router(
        Listener::Node,
        Principal::Node("node".into()),
        inbox.clone(),
    );
    let response = tokio::time::timeout(
        Duration::from_secs(1),
        app.oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/nodes/node/metrics")
                .body(axum::body::Body::from(
                    r#"{"host":{"pool_data_percent":80},"workspaces":{}}"#,
                ))
                .unwrap(),
        ),
    )
    .await
    .expect("metrics must not wait for the push service")
    .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    tokio::time::timeout(
        Duration::from_secs(1),
        crate::rollup::run(&inbox, |store| {
            store.maintain(crate::rollup::now())?;
            assert_eq!(
                store.query("node", None)?["points"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
            Ok(())
        }),
    )
    .await
    .expect("maintenance must not wait for delivery or its database guard")
    .unwrap();
    let requests = tokio::task::spawn_blocking(move || task.join().unwrap())
        .await
        .unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(p.failures.load(Ordering::Relaxed), 1);
}

#[test]
fn scoring_socket_failures_preserve_notification_and_digest() {
    use std::io::Write;
    use std::os::unix::net::UnixListener;
    for mode in ["timeout", "garbage", "crash", "absent"] {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("scoring.sock");
        let p = Push::open(dir.path()).unwrap();
        let worker = if mode == "absent" {
            None
        } else {
            let listener = UnixListener::bind(&socket).unwrap();
            Some(std::thread::spawn(move || {
                for _ in 0..2 {
                    let (mut stream, _) = listener.accept().unwrap();
                    match mode {
                        "timeout" => std::thread::sleep(Duration::from_millis(300)),
                        "garbage" => {
                            let _ = stream.write_all(b"garbage\n");
                        }
                        _ => {
                            let status = std::process::Command::new("sh")
                                .args(["-c", "ulimit -c 0; kill -ABRT $$"])
                                .stdin(std::process::Stdio::from(std::os::fd::OwnedFd::from(
                                    stream,
                                )))
                                .status()
                                .unwrap();
                            assert!(!status.success());
                        }
                    }
                }
            }))
        };
        p.notify_at(Event::Approval([7; 32]), &socket).unwrap();
        assert!(!p.stored.lock().unwrap().digest, "{mode}");
        p.notify_at(Event::Alert(AlertKind::Spend, 77), &socket)
            .unwrap();
        assert!(p.stored.lock().unwrap().digest, "{mode}");
        if let Some(worker) = worker {
            worker.join().unwrap();
        }
    }
}
