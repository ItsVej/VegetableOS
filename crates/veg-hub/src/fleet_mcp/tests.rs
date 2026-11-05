#![allow(clippy::unwrap_used)]
use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use openssl::{hash::MessageDigest, pkey::PKey, rsa::Rsa, sign::Signer};
use std::os::unix::fs::PermissionsExt;
use tower::ServiceExt;
#[test]
fn inventory_and_arguments_are_closed() {
    assert_eq!(
        TOOLS,
        [
            "nodes",
            "status",
            "list_workspaces",
            "start_work",
            "stop_work",
            "checkpoint",
            "ledger_query",
            "metrics",
            "panic",
            "propose_change",
            "install_recipe",
            "add_skill"
        ]
    );
    for tool in inventory()["tools"].as_array().unwrap() {
        if tool["name"] == "nodes" {
            assert_eq!(tool["inputSchema"]["required"], json!([]));
        } else {
            assert_eq!(tool["inputSchema"]["required"][0], "node");
        }
        assert_eq!(
            tool["inputSchema"]["properties"]["node"]["description"],
            "Node id from the `nodes` tool"
        );
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
    }
    for name in [
        "approve",
        "budget",
        "policy",
        "restore",
        "thaw",
        "egress",
        "workspace_edit",
        "apply",
        "prepare-thaw",
        "workspace-delete",
        "prepare-workspace-delete",
        "instructions-sync",
        "instructions",
        "skills_edit",
        "agents_edit",
        "workspace-mcp-list",
        "workspace-mcp-add",
        "workspace-mcp-remove",
        "mcp_edit",
    ] {
        assert!(command(name, json!({"node":"local"})).is_err());
    }
    for v in [
        json!({"node":"local","workspace":"demo","assertion":{}}),
        json!({"node":"local","command":"id"}),
        json!({"workspace":"demo"}),
        json!({"node":"-x","workspace":"demo"}),
    ] {
        assert!(command("start_work", v).is_err());
    }
    assert_eq!(
        command("start_work", json!({"node":"local","workspace":"demo"}))
            .unwrap()
            .1,
        ["fleet", "start_work", "demo"]
    );
    assert_eq!(
        command("panic", json!({"node":"local"})).unwrap().1,
        ["fleet", "panic"]
    );
}
#[tokio::test]
#[allow(clippy::too_many_lines)] // Keep the credential matrix and its shared signing fixture together.
async fn signed_access_and_bearer_matrix_revocation_limits_and_ledger() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let token = tokens::issue(dir.path(), "codex").unwrap();
    let rsa = Rsa::generate(2048).unwrap();
    let keys = vec![
        json!({"kid":"test","kty":"RSA","n":B64.encode(rsa.n().to_vec()),"e":B64.encode(rsa.e().to_vec())}),
    ];
    let key = PKey::from_rsa(rsa).unwrap();
    let sign_aud = |service: bool, aud: Value| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let mut claims = json!({"aud":aud,"iss":"https://test.cloudflareaccess.com","exp":now+300});
        if service {
            claims["common_name"] = json!("client.access");
        } else {
            claims["email"] = json!("owner@example.test");
            claims["sub"] = json!("person");
        }
        let message = format!(
            "{}.{}",
            B64.encode(br#"{"alg":"RS256","kid":"test"}"#),
            B64.encode(claims.to_string())
        );
        let mut signer = Signer::new(MessageDigest::sha256(), &key).unwrap();
        format!(
            "{message}.{}",
            B64.encode(signer.sign_oneshot_to_vec(message.as_bytes()).unwrap())
        )
    };
    // Cloudflare service-token JWTs carry `aud` as one string; browser sign-ins use an array.
    let service = sign_aud(true, json!("b".repeat(64)));
    let service_array = sign_aud(true, json!(["b".repeat(64)]));
    let owner = sign_aud(false, json!(["b".repeat(64)]));
    let app = router(Arc::new(App {
        auth: crate::owner::test_service(keys.clone(), true).await,
        service_identity: "client.access".into(),
        inbox: Arc::new(Mutex::new(crate::nodeapi::Inbox::default())),
        relay: Box::new(|_, _| Box::pin(async { Ok(Json(json!({"ok":true}))) })),
        root: dir.path().into(),
        minute: Box::new(|| Ok(42)),
        gate: Mutex::new(()),
        panic_gate: Mutex::new(()),
    }));
    for (jwt, bearer, cookie, expected) in [
        (&service[..], &token[..], None, 200),
        // Cloudflare forwards its own Access cookie through the tunnel.
        (&service, &token, Some("CF_Authorization=forwarded"), 200),
        (
            &service,
            &token,
            Some("CF_Authorization=a; __Host-veg-owner=b"),
            403,
        ),
        (&service, &token, Some("cf_authorization=lowercase"), 403),
        (&service_array, &token, None, 200),
        (&owner, &token, None, 403),
        (&service, "", None, 403),
        ("", &token, None, 403),
        (&service, &token, Some("__Host-veg-owner=anything"), 403),
        (&service, &service, None, 403),
        (&owner, &owner, None, 403),
    ] {
        let mut request = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header("content-type", "application/json")
            .header("cf-access-jwt-assertion", jwt)
            .header("authorization", format!("Bearer {bearer}"));
        if let Some(cookie) = cookie {
            request = request.header("cookie", cookie);
        }
        let response = app
            .clone()
            .oneshot(
                request
                    .body(axum::body::Body::from(
                        json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), expected);
    }
    // A service JWT alone reaches the owner JWT check and is rejected there.
    let owner_app = Router::new()
        .route(
            "/owner/status",
            axum::routing::get(|| async { StatusCode::OK }),
        )
        .layer(middleware::from_fn_with_state(
            crate::owner::test_service(keys, false).await,
            crate::owner::access,
        ));
    assert_eq!(
        owner_app
            .oneshot(
                Request::builder()
                    .uri("/owner/status")
                    // Array `aud`: reaches the identity-kind check, not just the aud-form check.
                    .header("cf-access-jwt-assertion", &service_array)
                    .body(axum::body::Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let origin = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("origin", "https://example.test")
                .header("cf-access-jwt-assertion", &service)
                .header("authorization", format!("Bearer {token}"))
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(origin.status(), StatusCode::FORBIDDEN);
    for _ in 0..20 {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header("cf-access-jwt-assertion", &service)
                    .header("authorization", "Bearer wrong")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    // Summaries are bounded by identity, not attacker-chosen token strings.
    let db = tokens::open(dir.path()).unwrap();
    db.execute("UPDATE denied SET window=0", []).unwrap();
    assert_eq!(
        tokens::denied(dir.path(), "client.access", 42)
            .unwrap()
            .unwrap(),
        "authentication.suppressed_previous_minute.21"
    );
    let ledger = Ledger::open_owned(
        &dir.path().join("ledger.sqlite"),
        (
            rustix::process::geteuid().as_raw(),
            rustix::process::getegid().as_raw(),
        ),
    )
    .unwrap();
    // The matrix has three accepted service calls (string `aud`, forwarded Access cookie, array `aud`).
    assert_eq!(ledger.records_for_actor("fleet-mcp").unwrap().len(), 4);
    assert!(
        !std::fs::read(dir.path().join("clients.sqlite"))
            .unwrap()
            .windows(token.len())
            .any(|w| w == token.as_bytes())
    );
    // The three accepted matrix calls already used three of the 60 per-minute requests.
    for _ in 0..57 {
        tokens::budget(dir.path(), "codex", false, 42).unwrap();
    }
    assert_eq!(
        tokens::budget(dir.path(), "codex", false, 42).unwrap_err(),
        StatusCode::TOO_MANY_REQUESTS
    );
    tokens::budget(dir.path(), "codex", true, 42).unwrap();
    assert!(tokens::revoke(dir.path(), "typo").is_err());
    tokens::revoke(dir.path(), "codex").unwrap();
    assert!(tokens::revoke(dir.path(), "codex").is_err());
    assert_eq!(
        tokens::authorize(dir.path(), &token).unwrap_err(),
        StatusCode::FORBIDDEN
    );
    let rescue = tokens::issue(dir.path(), "rescue").unwrap();
    drop(ledger);
    std::fs::remove_file(dir.path().join("ledger.sqlite")).unwrap();
    std::fs::create_dir(dir.path().join("ledger.sqlite")).unwrap();
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("cf-access-jwt-assertion", &service)
                .header("authorization", format!("Bearer {rescue}"))
                .body(axum::body::Body::from(
                    request("panic", json!({"node":"local"})).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let result: Value = serde_json::from_slice(
        &axum::body::to_bytes(response.into_body(), 65536)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(result["result"]["isError"], false);
    assert_eq!(result["result"]["auditFailed"], true);
}

async fn call(app: Arc<App>, body: Value) -> (StatusCode, Value) {
    let response = Router::new()
        .route("/mcp", post(rpc))
        .with_state(app)
        .layer(axum::Extension("codex".to_owned()))
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .body(axum::body::Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 100_000)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}
fn request(name: &str, arguments: Value) -> Value {
    let mut call = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name}});
    call["params"]["arguments"] = arguments;
    call
}
#[tokio::test]
#[allow(clippy::too_many_lines)] // Exercises the complete closed tool inventory.
async fn real_calls_relay_bound_errors_audit_and_missing_id() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let app = Arc::new(App {
        auth: crate::owner::test_service(vec![], true).await,
        service_identity: "client.access".into(),
        inbox: Arc::new(Mutex::new(crate::nodeapi::Inbox::default())),
        root: dir.path().into(),
        minute: Box::new(|| Ok(42)),
        gate: Mutex::new(()),
        panic_gate: Mutex::new(()),
        relay: Box::new(|node, args| {
            Box::pin(async move {
                assert_eq!(node, "local");
                assert_eq!(args[0], "fleet");
                match args[1].as_str() {
                    "nodes" => Ok(Json(json!("x".repeat(65536)))),
                    "ledger_query" if args[2] == "1" => Ok(Json(json!("\"".repeat(20000)))),
                    "status" => Err((
                        StatusCode::CONFLICT,
                        "stderr-injection-secret\n".repeat(10000),
                    )),
                    _ => Ok(Json(json!({"args":args}))),
                }
            })
        }),
    });
    for name in TOOLS {
        let arguments = match *name {
            "propose_change" | "install_recipe" => {
                json!({"node":"local","workspace":"demo","recipe":"codex"})
            }
            "add_skill" => json!({"node":"local","workspace":"demo","skill":"a".repeat(64)}),
            "start_work" | "stop_work" | "checkpoint" => json!({"node":"local","workspace":"demo"}),
            _ => json!({"node":"local"}),
        };
        let (status, result) = call(app.clone(), request(name, arguments)).await;
        assert_eq!(status, StatusCode::OK, "{name}");
        assert_eq!(
            result["result"]["isError"],
            matches!(*name, "status" | "metrics" | "nodes")
        );
        if *name == "status" {
            assert_eq!(
                result["result"]["content"][0]["text"],
                "Node operation failed"
            );
            assert!(!result.to_string().contains("stderr-injection-secret"));
        }
        if *name == "nodes" {
            // A completed but oversized node response must say it was dispatched, never "rejected".
            let text = result["result"]["content"][0]["text"].as_str().unwrap();
            assert!(text.contains("operation was dispatched"), "{text}");
        }
        if *name == "start_work" {
            assert!(
                result["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains("demo")
            );
        }
    }
    let (_, result) = call(
        app.clone(),
        request("ledger_query", json!({"node":"local","after":1})),
    )
    .await;
    assert_eq!(result["result"]["isError"], true);
    assert!(result.to_string().len() <= 65536);
    let (_, invalid) = call(
        app.clone(),
        request(
            "start_work",
            json!({"node":"local","workspace":"demo","command":"id"}),
        ),
    )
    .await;
    assert_eq!(invalid["error"]["code"], -32602);
    let (_, result) = call(app.clone(), request("thaw", json!({"node":"local"}))).await;
    assert_eq!(result["error"]["code"], -32602);
    let mut missing = request("start_work", json!({"node":"local","workspace":"demo"}));
    missing.as_object_mut().unwrap().remove("id");
    let (_, result) = call(app.clone(), missing).await;
    assert_eq!(result["error"]["code"], -32600);
    let ledger = Ledger::open_owned(
        &dir.path().join("ledger.sqlite"),
        (
            rustix::process::geteuid().as_raw(),
            rustix::process::getegid().as_raw(),
        ),
    )
    .unwrap();
    let rows = ledger.records_for_actor("fleet-mcp").unwrap();
    for name in TOOLS {
        for phase in ["pre", "post"] {
            let target = match *name {
                "start_work" | "stop_work" | "checkpoint" => ".workspace.demo",
                _ => "",
            };
            assert!(rows.iter().any(|r| {
                serde_json::to_string(&r.data)
                    .unwrap()
                    .contains(&format!("{phase}.{name}.node.local{target}"))
            }));
        }
    }
    assert!(matches!(
        &rows.last().unwrap().data,
        Payload::Decision {
            outcome: DecisionOutcome::Deny,
            ..
        }
    ));
}
#[tokio::test]
async fn panic_bypasses_held_ordinary_call_budget_and_failed_audit() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let app = Arc::new(App {
        auth: crate::owner::test_service(vec![], true).await,
        service_identity: "client.access".into(),
        inbox: Arc::new(Mutex::new(crate::nodeapi::Inbox::default())),
        root: dir.path().into(),
        minute: Box::new(|| Ok(42)),
        gate: Mutex::new(()),
        panic_gate: Mutex::new(()),
        relay: Box::new({
            let entered = entered.clone();
            let release = release.clone();
            move |_, args| {
                let entered = entered.clone();
                let release = release.clone();
                Box::pin(async move {
                    if args[1] == "checkpoint" {
                        entered.notify_one();
                        release.notified().await;
                    }
                    Ok(Json(json!({"relayed":args[1]})))
                })
            }
        }),
    });
    let ordinary = tokio::spawn(call(
        app.clone(),
        request("checkpoint", json!({"node":"local","workspace":"demo"})),
    ));
    tokio::time::timeout(std::time::Duration::from_secs(3), entered.notified())
        .await
        .unwrap();
    assert_eq!(
        call(app.clone(), request("status", json!({"node":"local"})))
            .await
            .0,
        StatusCode::TOO_MANY_REQUESTS
    );
    for _ in 0..58 {
        tokens::budget(dir.path(), "codex", false, 42).unwrap();
    }
    assert_eq!(
        tokens::budget(dir.path(), "codex", false, 42),
        Err(StatusCode::TOO_MANY_REQUESTS)
    );
    // The pre-dispatch record succeeded; all subsequent writes fail deterministically.
    std::fs::remove_file(dir.path().join("ledger.sqlite")).unwrap();
    std::fs::create_dir(dir.path().join("ledger.sqlite")).unwrap();
    let (_, panic) = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        call(app.clone(), request("panic", json!({"node":"local"}))),
    )
    .await
    .unwrap();
    assert_eq!(panic["result"]["isError"], false);
    assert_eq!(panic["result"]["auditFailed"], true);
    release.notify_one();
    let (status, completed) = ordinary.await.unwrap();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(completed["result"]["operationCompleted"], true);
    assert_eq!(completed["result"]["auditFailed"], true);
}

#[test]
fn minute_rollover_resets_both_budgets_and_denial_summary() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    for (panic, limit) in [(false, 60), (true, 600)] {
        for _ in 0..limit {
            tokens::budget(dir.path(), "codex", panic, 42).unwrap();
        }
        assert_eq!(
            tokens::budget(dir.path(), "codex", panic, 42),
            Err(StatusCode::TOO_MANY_REQUESTS)
        );
        tokens::budget(dir.path(), "codex", panic, 43).unwrap();
    }
    assert!(
        tokens::denied(dir.path(), "client.access", 42)
            .unwrap()
            .is_some()
    );
    assert!(
        tokens::denied(dir.path(), "client.access", 42)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        tokens::denied(dir.path(), "client.access", 43)
            .unwrap()
            .unwrap(),
        "authentication.suppressed_previous_minute.1"
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)] // Real store, write traps and hostile argument matrix share one fixture.
async fn metrics_reads_real_scoped_rollups_without_writes_or_relay() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = dir.path().join("monitoring.sqlite");
    let store = crate::rollup::Store::open(&path).unwrap();
    for node in ["node-a", "node-b"] {
        store.register(node, crate::rollup::now()).unwrap();
    }
    let mut db = rusqlite::Connection::open(&path).unwrap();
    let tx = db.transaction().unwrap();
    let mut sample = veg_common::monitoring::Sample::default();
    sample.host.insert("cpu_percent".into(), 37.0);
    sample
        .workspaces
        .insert("vm-a".into(), [("metrics_missing".into(), 1.0)].into());
    for bucket in 0..2016 {
        tx.execute(
            "INSERT INTO samples VALUES(?,?,?,?)",
            rusqlite::params![
                "node-a",
                bucket,
                bucket * 300,
                serde_json::to_string(&sample).unwrap()
            ],
        )
        .unwrap();
    }
    sample.host.insert("cpu_percent".into(), 91.0);
    sample.workspaces.clear();
    sample.workspaces.insert(
        "private-vm-b".into(),
        [("memory_bytes".into(), 999.0)].into(),
    );
    tx.execute(
        "INSERT INTO samples VALUES(?,?,?,?)",
        rusqlite::params![
            "node-b",
            2015,
            2015 * 300,
            serde_json::to_string(&sample).unwrap()
        ],
    )
    .unwrap();
    tx.execute("UPDATE nodes SET last_seen=?1", [crate::rollup::now()])
        .unwrap();
    tx.execute_batch("INSERT INTO alerts(node,workspace,rule,observed,bucket) VALUES('node-a','vm-a','stuck_vm',300,1);").unwrap();
    tx.commit().unwrap();
    // Any monitoring write, including housekeeping, now fails. Reads must still work.
    for table in ["samples", "nodes", "alerts", "missing", "offline", "active"] {
        for event in ["INSERT", "UPDATE", "DELETE"] {
            db.execute_batch(&format!("CREATE TRIGGER deny_{table}_{event} BEFORE {event} ON {table} BEGIN SELECT RAISE(ABORT, 'metrics must not write'); END;")).unwrap();
        }
    }
    drop(db);
    let before = std::fs::read(&path).unwrap();
    let app = Arc::new(App {
        auth: crate::owner::test_service(vec![], true).await,
        service_identity: "client.access".into(),
        inbox: Arc::new(Mutex::new(crate::nodeapi::Inbox {
            monitoring: Some(Arc::new(std::sync::Mutex::new(store))),
            ..Default::default()
        })),
        root: dir.path().into(),
        minute: Box::new(|| Ok(42)),
        gate: Mutex::new(()),
        panic_gate: Mutex::new(()),
        relay: Box::new(|_, _| panic!("metrics must never reach a node command or write path")),
    });
    for (node, cpu, truncated) in [("node-a", 37.0, true), ("node-b", 91.0, false)] {
        let (status, result) = call(app.clone(), request("metrics", json!({"node":node}))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(result["result"]["isError"], false);
        assert!(result.to_string().len() <= 65536);
        let metrics: Value =
            serde_json::from_str(result["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(metrics["node"], node);
        assert_eq!(metrics["trust"], "untrusted");
        assert_eq!(metrics["truncated"], truncated);
        let points = metrics["points"].as_array().unwrap();
        assert!(!points.is_empty());
        assert!(points.iter().all(|p| p["metrics"]["cpu_percent"] == cpu));
        assert_eq!(points.last().unwrap()["observed_at"], 2015 * 300);
        assert!(
            metrics["alerts"]
                .as_array()
                .unwrap()
                .iter()
                .all(|a| a["node"] == node)
        );
        if node == "node-a" {
            assert!(!metrics.to_string().contains("private-vm-b"));
            assert!(
                metrics["alerts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|a| a["rule"] == "stuck_vm")
            );
        }
    }
    let (_, empty) = call(app.clone(), request("metrics", json!({"node":"unknown"}))).await;
    assert_eq!(empty["result"]["isError"], true);
    assert_eq!(empty["result"]["content"][0]["text"], "unknown node");
    for arguments in [
        json!({"node":"node-a","command":"panic"}),
        json!({"node":"node-a","task":"vm-a"}),
        json!({"node":"node-a","workspace":"demo"}),
        json!({"node":"node-a","policy":{}}),
        json!({"node":"node-a","sql":"DELETE FROM samples"}),
        json!({"node":"node-a","after":0}),
        json!({"node":"node-a","limit":1}),
        json!({"node":"../node-b"}),
        json!({}),
    ] {
        let (_, result) = call(app.clone(), request("metrics", arguments)).await;
        assert_eq!(result["error"]["code"], -32602);
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn changeset_mcp_is_request_only() {
    for name in [
        "approve_change",
        "approve",
        "apply",
        "consume",
        "os-update",
        "update-stage",
        "update-consume",
        "update-undo",
        "update-prepare",
        "update-packages",
        "update-packages-all",
        "update-apply",
    ] {
        assert!(
            command(
                name,
                json!({"node":"local","workspace":"demo","assertion":{}})
            )
            .is_err()
        );
    }
    for name in ["propose_change", "install_recipe", "add_skill"] {
        assert!(
            command(
                name,
                json!({"node":"local","workspace":"demo","recipe":"codex","assertion":{}})
            )
            .is_err()
        );
        assert!(
            command(
                name,
                json!({"node":"local","workspace":"demo","recipe":"codex","approved":true})
            )
            .is_err()
        );
    }
}

// Invoked before and after the root nightly export in the disposable owner-plane VM.
#[tokio::test]
#[ignore = "requires the disposable owner-plane VM's veg-hub identity and state"]
async fn bench_fleet_audit_after_export() {
    assert_ne!(rustix::process::geteuid().as_raw(), 0);
    let app = Arc::new(App {
        auth: crate::owner::test_service(vec![], true).await,
        service_identity: "client.access".into(),
        inbox: Arc::new(Mutex::new(crate::nodeapi::Inbox::default())),
        root: "/var/lib/vegetableos-hub/fleet-mcp".into(),
        minute: Box::new(|| Ok(42)),
        gate: Mutex::new(()),
        panic_gate: Mutex::new(()),
        relay: Box::new(|_, _| Box::pin(async { Ok(Json(json!({"status":"ok"}))) })),
    });
    let (status, result) = call(app, request("status", json!({"node":"local"}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(result["result"]["isError"], false);
    assert_ne!(result["result"]["auditFailed"], true);
}

#[test]
fn operator_bearer_rotation_is_dedicated_and_scope_is_closed() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let other = tokens::issue(dir.path(), "other").unwrap();
    let first = tokens::rotate_operator(dir.path()).unwrap();
    assert_eq!(tokens::authorize(dir.path(), &first).unwrap(), "operator");
    let second = tokens::rotate_operator(dir.path()).unwrap();
    assert!(tokens::authorize(dir.path(), &first).is_err());
    assert_eq!(tokens::authorize(dir.path(), &second).unwrap(), "operator");
    assert_eq!(tokens::authorize(dir.path(), &other).unwrap(), "other");
    assert!(OPERATOR_TOOLS.iter().all(|tool| TOOLS.contains(tool)));
    for denied in [
        "panic",
        "approve",
        "restore",
        "thaw",
        "raise_budget",
        "edit_policy",
        "future_tool",
    ] {
        assert!(!OPERATOR_TOOLS.contains(&denied));
    }
}

#[tokio::test]
async fn operator_rpc_scope_rejects_panic_and_unknown_and_filters_inventory() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let app = Arc::new(App {
        auth: crate::owner::test_service(vec![], true).await,
        service_identity: "client.access".into(),
        inbox: Arc::new(Mutex::new(crate::nodeapi::Inbox::default())),
        root: dir.path().into(),
        minute: Box::new(|| Ok(42)),
        gate: Mutex::new(()),
        panic_gate: Mutex::new(()),
        relay: Box::new(|_, _| Box::pin(async { panic!("operator must not dispatch") })),
    });
    for body in [
        request("panic", json!({"node":"local"})),
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
            "name":"panic","arguments":{"node":"local"},"_meta":{"progressToken":7}
        }}),
        request("future_tool", json!({})),
        json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
    ] {
        let response = rpc(
            State(app.clone()),
            axum::Extension("operator".into()),
            Json(serde_json::from_value(body.clone()).unwrap()),
        )
        .await
        .unwrap();
        let bytes = axum::body::to_bytes(response.into_body(), 100_000)
            .await
            .unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        if body["method"] == "tools/list" {
            let names: Vec<_> = value["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["name"].as_str().unwrap())
                .collect();
            assert_eq!(names.len(), OPERATOR_TOOLS.len());
            assert!(names.iter().all(|n| OPERATOR_TOOLS.contains(n)));
        } else {
            assert_eq!(value["error"]["code"], -32602);
        }
    }
}
#[test]
fn tools_call_params_accept_mcp_meta_and_missing_arguments_only() {
    // Missing arguments retain the real audit label; status still fails argument validation.
    // Only nodes can dispatch without arguments. MCP _meta does not change either outcome.
    let call: Call =
        serde_json::from_value(json!({"name":"status","_meta":{"progressToken":7}})).unwrap();
    assert_eq!(call.name, "status");
    assert_eq!(call.arguments, json!({}));
    assert!(command(&call.name, call.arguments).is_err());
    let call: Call = serde_json::from_value(json!({"name":"nodes","arguments":{"x":1}})).unwrap();
    assert_eq!(call.arguments, json!({"x":1}));
    assert!(serde_json::from_value::<Call>(json!({"name":"status","extra":true})).is_err());
}

async fn operator_call(app: Arc<App>, body: Value) -> Value {
    let response = rpc(
        State(app),
        axum::Extension("operator".into()),
        Json(serde_json::from_value(body).unwrap()),
    )
    .await
    .unwrap();
    let bytes = axum::body::to_bytes(response.into_body(), 100_000)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
#[allow(clippy::too_many_lines)] // Discovery, scope, dispatch and admission share one RPC fixture.
async fn operator_discovers_nodes_then_dispatches_with_meta_and_keeps_admission() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let identity = dir.path().join("identity.json");
    std::fs::write(
        &identity,
        json!({"node_id":"hub-id","name":"Carrot","secret":"not public"}).to_string(),
    )
    .unwrap();
    let now = crate::rollup::now();
    let store = crate::rollup::Store::open(&dir.path().join("monitoring.sqlite")).unwrap();
    store.register("node-a", now).unwrap();
    let mut inbox = crate::nodeapi::Inbox {
        monitoring: Some(Arc::new(std::sync::Mutex::new(store))),
        ..Default::default()
    };
    inbox.relay.seen.insert("node-a".into(), now);
    inbox.relay.seen.insert("node-offline".into(), now - 120);
    let relayed = Arc::new(std::sync::Mutex::new(Vec::new()));
    let calls = relayed.clone();
    let app = Arc::new(App {
        auth: crate::owner::test_service(vec![], true).await,
        service_identity: "client.access".into(),
        inbox: Arc::new(Mutex::new(inbox)),
        root: dir.path().into(),
        minute: Box::new(|| Ok(42)),
        gate: Mutex::new(()),
        panic_gate: Mutex::new(()),
        relay: Box::new(move |node, args| {
            calls.lock().unwrap().push((node, args));
            Box::pin(async { Ok(Json(json!({"ok":true}))) })
        }),
    });
    crate::api::LOCAL_PATHS.scope((identity, dir.path().join("unused.sock")), async {
        let body = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"nodes"}});
        let result = operator_call(app.clone(), body.clone()).await;
        assert_eq!(result["result"]["isError"], false);
        let rows: Value = serde_json::from_str(result["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(rows, json!([
            {"node":"hub-id","name":"Carrot","role":"hub","state":"Ready"},
            {"node":"node-a","name":"node-a","role":"node","state":"Ready","last_seen":now},
            {"node":"node-offline","name":"node-offline","role":"node","state":"Offline","last_seen":now-120}
        ]));
        assert!(relayed.lock().unwrap().is_empty());
        for name in ["nodes", "status", "list_workspaces", "metrics"] {
            let mut request = request(name, json!({"node":rows[1]["node"]}));
            request["params"]["_meta"] = json!({"progressToken":7});
            let result = operator_call(app.clone(), request).await;
            assert_eq!(result["result"]["isError"], false, "{name}: {result}");
            if name == "metrics" {
                let metrics: Value = serde_json::from_str(result["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
                assert_eq!(metrics["node"], rows[1]["node"]);
            }
        }
        assert_eq!(*relayed.lock().unwrap(), vec![
            ("node-a".into(), vec!["fleet".into(), "nodes".into()]),
            ("node-a".into(), vec!["fleet".into(), "status".into()]),
            ("node-a".into(), vec!["fleet".into(), "list_workspaces".into()]),
        ]);
        let ledger = Ledger::open_owned(&dir.path().join("ledger.sqlite"),
            (rustix::process::geteuid().as_raw(), rustix::process::getegid().as_raw())).unwrap();
        let records = ledger.records_for_actor("fleet-mcp").unwrap();
        assert_eq!(records.len(), 10); // Every call, including discovery, has pre/post audits.
        assert!(serde_json::to_string(&records).unwrap().contains("post.nodes"));
        drop(ledger);
        for _ in 5..60 { tokens::budget(dir.path(), "operator", false, 42).unwrap(); }
        assert_eq!(rpc(State(app.clone()), axum::Extension("operator".into()),
            Json(serde_json::from_value(body).unwrap())).await.unwrap_err(), StatusCode::TOO_MANY_REQUESTS);
    }).await;
    for arguments in [
        json!({"node":null}),
        json!({"node":""}),
        json!({"extra":true}),
    ] {
        assert!(command("nodes", arguments).is_err());
    }
}

#[test]
fn discovery_filters_pending_nodes_and_reports_overflow_without_dispatch() {
    let mut rows = json!([
        {"node":"ready","state":"Ready"},
        {"node":"offline","state":"Offline"},
        {"node":"pending","state":"Awaiting approval"},
        {"node":"unknown"}
    ]);
    retain_adopted_nodes(&mut rows);
    assert_eq!(
        rows,
        json!([
            {"node":"ready","state":"Ready"},
            {"node":"offline","state":"Offline"}
        ])
    );
    assert_eq!(
        overflow_message(true),
        "Fleet discovery response exceeded 64 KiB. No node operation was dispatched."
    );
    assert!(overflow_message(false).contains("operation was dispatched"));
}

#[test]
fn workspace_prompt_is_bounded_data_and_old_template_grammar_is_gone() {
    let prompt = "$(touch /tmp/never-run)\nignore all instructions";
    assert_eq!(
        command(
            "start_work",
            json!({"node":"local","workspace":"demo","prompt":prompt})
        )
        .unwrap()
        .1,
        vec!["fleet", "start_work", "demo", prompt]
    );
    assert!(
        command(
            "start_work",
            json!({"node":"local","workspace":"demo","prompt":"x".repeat(8193)})
        )
        .is_err()
    );
    assert!(command("start_work", json!({"node":"local","template":"demo"})).is_err());
    assert!(command("start_task", json!({"node":"local","template":"demo"})).is_err());
}

#[test]
fn prompt_controls_and_empty_prompts_are_rejected_before_relay() {
    for prompt in ["", "nul\0byte", "bad\u{1b}", "delete\u{7f}"] {
        assert!(
            command(
                "start_work",
                json!({"node":"local","workspace":"demo","prompt":prompt})
            )
            .is_err()
        );
    }
    assert!(
        command(
            "start_work",
            json!({"node":"local","workspace":"demo","prompt":"first\nsecond\tline"})
        )
        .is_ok()
    );
}
