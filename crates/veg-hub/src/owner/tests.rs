#![allow(clippy::unwrap_used)]
use super::*;
use openssl::{hash::MessageDigest, pkey::PKey, rsa::Rsa, sign::Signer};
use tower::ServiceExt;
fn config() -> OwnerAccess {
    OwnerAccess {
        hostname: "vegos.example.com".into(),
        team: "test".into(),
        audience: "a".repeat(64),
        email: "owner@example.test".into(),
    }
}
#[test]
fn jwt_security_checks() {
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let rsa = key.rsa().unwrap();
    let keys = vec![
        json!({"kid":"test","kty":"RSA","n":B64.encode(rsa.n().to_vec()),"e":B64.encode(rsa.e().to_vec())}),
    ];
    let c = config();
    let good = json!({"aud":[c.audience],"iss":issuer(&c),"exp":200,"nbf":90,"email":c.email,"sub":"person"});
    let sign = |claims: &Value| {
        let message = format!(
            "{}.{}",
            B64.encode(br#"{"alg":"RS256","kid":"test"}"#),
            B64.encode(serde_json::to_vec(claims).unwrap())
        );
        let mut signer = Signer::new(MessageDigest::sha256(), &key).unwrap();
        let signature = signer.sign_oneshot_to_vec(message.as_bytes()).unwrap();
        format!("{message}.{}", B64.encode(signature))
    };
    assert!(verify(&sign(&good), &keys, &c, 100).is_ok());
    for (field, value) in [
        ("aud", json!(["wrong"])),
        ("aud", json!(c.audience)),
        ("aud", json!([c.audience, "other"])),
        ("sub", json!("")),
        ("sub", Value::Null),
        ("iss", json!("https://other.cloudflareaccess.com")),
        ("exp", json!(70)),
        ("nbf", json!(161)),
        ("email", json!("other@example.test")),
    ] {
        let mut bad = good.clone();
        bad[field] = value;
        assert!(verify(&sign(&bad), &keys, &c, 100).is_err(), "{field}");
    }
    let mut missing = good.clone();
    missing.as_object_mut().unwrap().remove("sub");
    assert!(verify(&sign(&missing), &keys, &c, 100).is_err());
    // Service tokens: Cloudflare's single-string `aud` (live format) and the array form pass;
    // a wrong string, two, empty or non-string audiences, or another service name never do.
    let service =
        json!({"iss":issuer(&c),"exp":200,"nbf":90,"common_name":"client.access","sub":""});
    for (aud, ok) in [
        (json!(c.audience), true),
        (json!([c.audience]), true),
        (json!("wrong"), false),
        (json!([c.audience, "other"]), false),
        (json!([]), false),
        (json!(7), false),
    ] {
        let mut claims = service.clone();
        claims["aud"] = aud.clone();
        let result = verify_kind(&sign(&claims), &keys, &c, 100, Some("client.access"));
        assert_eq!(result.is_ok(), ok, "{aud}");
    }
    let mut other = service.clone();
    other["aud"] = json!(c.audience);
    assert!(verify_kind(&sign(&other), &keys, &c, 100, Some("other.access")).is_err());
    for (field, value, accepted) in [
        ("exp", json!(71), true),
        ("exp", json!(70), false),
        ("nbf", json!(160), true),
        ("nbf", json!(161), false),
        ("email", json!("OWNER@EXAMPLE.TEST"), true),
    ] {
        let mut claims = good.clone();
        claims[field] = value;
        assert_eq!(verify(&sign(&claims), &keys, &c, 100).is_ok(), accepted);
    }
    let mut mixed = c.clone();
    mixed.email = "Owner@Example.Test".into();
    assert!(Auth::new(mixed.clone()).is_ok());
    assert_eq!(
        verify(&sign(&good), &keys, &mixed, 100).unwrap().email,
        c.email
    );
    for header in [
        json!({"alg":"none","kid":"test"}),
        json!({"alg":"HS256","kid":"test"}),
        json!({"alg":"RS256","kid":"unknown"}),
    ] {
        let token = format!(
            "{}.{}.{}",
            B64.encode(serde_json::to_vec(&header).unwrap()),
            B64.encode(serde_json::to_vec(&good).unwrap()),
            B64.encode([0; 256])
        );
        assert!(verify(&token, &keys, &c, 100).is_err());
    }
    assert!(verify(&"x".repeat(16385), &keys, &c, 100).is_err());
    let token = sign(&good);
    let (message, _) = token.rsplit_once('.').unwrap();
    assert!(
        verify(
            &format!("{message}.{}", B64.encode([0; 256])),
            &keys,
            &c,
            100
        )
        .is_err()
    );
}
#[tokio::test]
async fn access_missing_header_rejects_without_network() {
    let auth = Auth::new(config()).unwrap();
    let app = Router::new()
        .route("/", get(|| async { "shell" }))
        .layer(axum::middleware::from_fn_with_state(auth, access));
    let response = app
        .oneshot(
            Request::builder()
                .uri("/")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}
#[tokio::test]
async fn session_renews_on_use_up_to_its_cap() {
    let auth = Auth::new(config()).unwrap();
    let identity = Identity {
        sub: "person".into(),
        email: config().email,
    };
    let time = now();
    {
        let mut sessions = auth.sessions.lock().await;
        sessions
            .sessions
            .insert("idle".into(), (identity.clone(), time + 10, time + MAX));
        sessions
            .sessions
            .insert("capped".into(), (identity.clone(), time + 10, time + 60));
        sessions
            .sessions
            .insert("expired".into(), (identity.clone(), time, time + MAX));
    }
    let app = Router::new()
        .route("/", get(|| async { "ok" }))
        .layer(axum::middleware::from_fn_with_state(auth.clone(), session));
    for (token, status) in [("idle", 200), ("capped", 200), ("expired", 403)] {
        let mut req = Request::builder()
            .uri("/")
            .header("cookie", format!("{COOKIE}={token}"))
            .body(axum::body::Body::empty())
            .unwrap();
        req.extensions_mut().insert(identity.clone());
        assert_eq!(
            app.clone().oneshot(req).await.unwrap().status().as_u16(),
            status
        );
    }
    let sessions = auth.sessions.lock().await;
    assert!(sessions.sessions["idle"].1 >= time + IDLE);
    assert_eq!(sessions.sessions["capped"].1, time + 60);
    assert!(!sessions.sessions.contains_key("expired"));
}
#[tokio::test]
async fn session_is_short_lived_identity_bound_and_cannot_replay_challenge() {
    let auth = Auth::new(config()).unwrap();
    let identity = Identity {
        sub: "person".into(),
        email: config().email,
    };
    auth.sessions
        .lock()
        .await
        .sessions
        .insert("token".into(), (identity.clone(), now() + 300, now() + 600));
    let app = Router::new()
        .route("/", get(|| async { "ok" }))
        .layer(axum::middleware::from_fn_with_state(auth.clone(), session));
    for (sub, cookie, status) in [
        ("person", "__Host-veg-owner=token", 200),
        ("other", "__Host-veg-owner=token", 403),
        ("person", "__Host-veg-owner=missing", 403),
        ("person", "", 403),
    ] {
        let mut req = Request::builder()
            .uri("/")
            .header("cookie", cookie)
            .body(axum::body::Body::empty())
            .unwrap();
        req.extensions_mut().insert(Identity {
            sub: sub.into(),
            email: config().email,
        });
        assert_eq!(
            app.clone().oneshot(req).await.unwrap().status().as_u16(),
            status
        );
    }
    let challenge = random(48).unwrap();
    assert_eq!(challenge.len(), 48);
    assert_ne!(challenge.len(), 32);
    auth.sessions
        .lock()
        .await
        .challenges
        .insert("id".into(), (identity.clone(), now() + 120, challenge));
    // Invalid assertion burns the challenge; a replay fails even before opening the store.
    let wrong_identity = Identity {
        sub: "other".into(),
        email: config().email,
    };
    assert!(
        finish(
            State(auth.clone()),
            axum::Extension(wrong_identity),
            Json(Finish {
                id: "id".into(),
                assertion: json!({})
            })
        )
        .await
        .is_err()
    );
    assert!(
        finish(
            State(auth.clone()),
            axum::Extension(identity),
            Json(Finish {
                id: "id".into(),
                assertion: json!({})
            })
        )
        .await
        .is_err()
    );
    assert!(auth.sessions.lock().await.challenges.is_empty());
    let value = cookie("token");
    for flag in [
        "Secure",
        "HttpOnly",
        "SameSite=Strict",
        "Path=/",
        "Max-Age=604800",
    ] {
        assert!(value.contains(flag));
    }
    assert!(!value.contains("Domain="));
}

fn signing_key() -> (PKey<openssl::pkey::Private>, Vec<Value>) {
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let rsa = key.rsa().unwrap();
    let keys = vec![
        json!({"kid":"test","kty":"RSA","n":B64.encode(rsa.n().to_vec()),"e":B64.encode(rsa.e().to_vec())}),
    ];
    (key, keys)
}
fn signed_token(key: &PKey<openssl::pkey::Private>, time: u64) -> String {
    let c = config();
    let claims = json!({"aud":[c.audience],"iss":issuer(&c),"exp":time+300,"nbf":time,"email":c.email,"sub":"person"});
    let message = format!(
        "{}.{}",
        B64.encode(br#"{"alg":"RS256","kid":"test"}"#),
        B64.encode(serde_json::to_vec(&claims).unwrap())
    );
    let mut signer = Signer::new(MessageDigest::sha256(), key).unwrap();
    format!(
        "{message}.{}",
        B64.encode(signer.sign_oneshot_to_vec(message.as_bytes()).unwrap())
    )
}

#[tokio::test]
async fn unknown_kid_refresh_is_rate_limited_including_failures() {
    let (key, keys) = signing_key();
    let auth = Auth::new(config()).unwrap();
    let token = signed_token(&key, 100);
    *auth.keys.lock().await = Cache {
        keys: vec![],
        expires: 1000,
        last_fetch: Some(100),
    };
    assert!(
        auth.identity_with_fetch(&token, 159, async { panic!("early fetch") })
            .await
            .is_err()
    );
    assert!(
        auth.identity_with_fetch(&token, 160, async { Err(StatusCode::SERVICE_UNAVAILABLE) })
            .await
            .is_err()
    );
    assert!(
        auth.identity_with_fetch(&token, 219, async {
            panic!("failed fetch was not throttled")
        })
        .await
        .is_err()
    );
    // Successful refresh still missing kid fails closed and is throttled too.
    assert!(
        auth.identity_with_fetch(&token, 220, async { Ok((vec![], 1000)) })
            .await
            .is_err()
    );
    assert!(
        auth.identity_with_fetch(&token, 279, async { panic!("repeated unknown kid fetch") })
            .await
            .is_err()
    );
    assert!(
        auth.identity_with_fetch(&token, 280, async { Ok((keys, 1000)) })
            .await
            .is_ok()
    );
    assert!(
        auth.identity_with_fetch(&token, 281, async { panic!("cached key refetched") })
            .await
            .is_ok()
    );
    assert!(
        auth.identity_with_fetch(&token, 1280, async { Err(StatusCode::SERVICE_UNAVAILABLE) })
            .await
            .is_err()
    );
}

#[tokio::test]
async fn composed_owner_router_protects_static_fallback_api_and_auth() {
    let (key, keys) = signing_key();
    let time = now();
    let token = signed_token(&key, time);
    let auth = Auth::new(config()).unwrap();
    *auth.keys.lock().await = Cache {
        keys,
        expires: time + 3600,
        last_fetch: Some(time),
    };
    auth.sessions.lock().await.sessions.insert(
        "token".into(),
        (
            Identity {
                sub: "person".into(),
                email: config().email,
            },
            time + 300,
            time + 600,
        ),
    );
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    std::fs::write(dir.path().join("index.html"), "shell").unwrap();
    std::fs::write(dir.path().join("assets/app.js"), "app").unwrap();
    let app = crate::authenticated_owner_router(Arc::default(), dir.path().into(), auth);
    for (path, method, authorized_status) in [
        ("/", "GET", 200),
        ("/assets/app.js", "GET", 200),
        ("/unknown", "GET", 200),
        ("/assets/missing.js", "GET", 404),
        ("/owner/status", "GET", 200),
        ("/owner/unknown", "GET", 403),
        // Absent features answer "not configured", still behind Access and the session.
        ("/owner/adoption", "GET", 404),
        ("/owner/adoption/prepare", "POST", 404),
        ("/owner/push", "GET", 404),
        // Invalid bodies reach the auth handler/extractor only with Access.
        ("/auth/start", "GET", 405),
        ("/auth/finish", "POST", 422),
        ("/auth/unknown", "GET", 200),
    ] {
        for header in [false, true] {
            for session in [false, true] {
                let mut req = Request::builder().uri(path).method(method);
                if header {
                    req = req.header("cf-access-jwt-assertion", &token);
                }
                if session {
                    req = req.header("cookie", "__Host-veg-owner=token");
                }
                if method == "POST" {
                    req = req.header("content-type", "application/json");
                }
                let response = app
                    .clone()
                    .oneshot(req.body(axum::body::Body::from("{}")).unwrap())
                    .await
                    .unwrap();
                let needs_session = path == "/owner/status"
                    || path.starts_with("/owner/adoption")
                    || path == "/owner/push";
                let expected = if !header || (needs_session && !session) {
                    403
                } else {
                    authorized_status
                };
                assert_eq!(
                    response.status().as_u16(),
                    expected,
                    "{path} header={header} session={session}"
                );
            }
        }
    }
    // /auth/start must be protected even before it can open the local passkey store.
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/auth/start")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn bootstrap_access_boundary_and_node_errors() {
    let (key, keys) = signing_key();
    let time = now();
    let token = signed_token(&key, time);
    let auth = Auth::new(config()).unwrap();
    *auth.keys.lock().await = Cache {
        keys,
        expires: time + 3600,
        last_fetch: Some(time),
    };
    let app = Router::new()
        .route("/auth/bootstrap", post(bootstrap))
        .layer(axum::middleware::from_fn_with_state(auth.clone(), access))
        .with_state(auth);
    // A valid signed service token still cannot act as the owner.
    let message = format!("{}.{}", B64.encode(br#"{"alg":"RS256","kid":"test"}"#),
        B64.encode(serde_json::to_vec(&json!({"aud":[config().audience],"iss":issuer(&config()),"exp":time+300,"nbf":time-1,"sub":"service","common_name":"client.access"})).unwrap()));
    let mut signer = Signer::new(MessageDigest::sha256(), &key).unwrap();
    let service = format!(
        "{message}.{}",
        B64.encode(signer.sign_oneshot_to_vec(message.as_bytes()).unwrap())
    );
    for (jwt, authorization) in [
        (None, false),
        (Some(token.as_str()), true),
        (Some(service.as_str()), false),
    ] {
        let mut req = Request::builder()
            .method("POST")
            .uri("/auth/bootstrap")
            .header("content-type", "application/json");
        if let Some(jwt) = jwt {
            req = req.header("cf-access-jwt-assertion", jwt);
        }
        if authorization {
            req = req.header("authorization", "Bearer forbidden");
        }
        assert_eq!(
            app.clone()
                .oneshot(
                    req.body(axum::body::Body::from(r#"{"action":"start"}"#))
                        .unwrap()
                )
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        bootstrap_response(r#"{"error":"refused"}"#).unwrap_err(),
        StatusCode::FORBIDDEN
    );
    // Sessions end with the passkey that opened them, also when the browser left meanwhile.
    let auth = test_session();
    let (answer, relay) = tokio::sync::oneshot::channel::<()>();
    let request = then_sign_out(auth.clone(), relay, || Some("new".into()));
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(20), request)
            .await
            .is_err()
    );
    assert_eq!(auth.sessions.lock().await.sessions.len(), 1);
    answer.send(()).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !auth.sessions.lock().await.sessions.is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn only_a_new_passkey_ends_sessions() {
    let auth = Auth::new(config()).unwrap();
    let open = async |key: &str| {
        let pinned = Some(key.to_owned());
        open_session(&auth, test_identity(), key, || pinned)
            .await
            .unwrap();
        auth.sessions.lock().await.sessions.len()
    };
    let finish = async |pinned: Option<&str>| {
        let pinned = pinned.map(str::to_owned);
        then_sign_out(auth.clone(), async {}, move || pinned)
            .await
            .unwrap();
        auth.sessions.lock().await.sessions.len()
    };
    assert_eq!(open("old").await, 1);
    assert_eq!(open("old").await, 2);
    // Anyone past Access can send an attempt that is refused.
    assert_eq!(finish(Some("old")).await, 2);
    assert_eq!(finish(Some("new")).await, 0);
    assert_eq!(open("old").await, 1);
    assert_eq!(finish(None).await, 0, "withdrawn, and not published again");
    // Should the hub have missed the change, the first sign-in with the new passkey ends them.
    assert_eq!(open("old").await, 1);
    assert_eq!(open("new").await, 1);
}

#[tokio::test]
async fn sign_in_with_a_passkey_that_was_just_replaced_opens_no_session() {
    let auth = Auth::new(config()).unwrap();
    // Verified against the old passkey; then another one was published, or none for a moment.
    for now in [Some("new".to_owned()), None] {
        let refused = open_session(&auth, test_identity(), "old", || now).await;
        assert_eq!(refused.unwrap_err(), StatusCode::FORBIDDEN);
    }
    assert!(auth.sessions.lock().await.sessions.is_empty());
    let current = open_session(&auth, test_identity(), "old", || Some("old".into())).await;
    assert!(
        auth.sessions
            .lock()
            .await
            .sessions
            .contains_key(&current.unwrap())
    );
}
