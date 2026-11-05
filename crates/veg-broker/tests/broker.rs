//! IT broker: real local HTTP, SQLite persistence, no model network or VMs.
#![allow(clippy::unwrap_used)]
use std::{
    io::{BufRead, Read},
    os::unix::fs::{MetadataExt, PermissionsExt},
    sync::{Arc, Mutex},
};
use veg_broker::{Broker, Config, proxy};
fn owner(p: &std::path::Path) -> (u32, u32) {
    let m = p.metadata().unwrap();
    (m.uid(), m.gid())
}
fn send(b: &proxy::Shared, token: &str, path: &str, stream: bool) -> (u16, String) {
    let data = serde_json::json!({"model":"gpt-test","messages":[{"role":"user","content":"hello"}],"max_tokens":10,"max_output_tokens":10,"stream":stream}).to_string();
    send_data(b, token, path, &data)
}
fn send_data(b: &proxy::Shared, token: &str, path: &str, data: &str) -> (u16, String) {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let addr = server.server_addr().to_ip().unwrap();
    std::thread::scope(|s| {
        s.spawn(|| proxy::handle(server.recv().unwrap(), b).unwrap());
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .build()
            .new_agent();
        let mut response = agent
            .post(format!("http://{addr}{path}"))
            .header("Authorization", format!("Bearer {token}"))
            .header("X-Veg-Workspace", "ws")
            .header("X-Veg-Task", "task")
            .send(data.as_bytes())
            .unwrap();
        let status = response.status().as_u16();
        let mut out = String::new();
        response
            .body_mut()
            .as_reader()
            .read_to_string(&mut out)
            .unwrap();
        (status, out)
    })
}
#[test]
fn it_broker_streams_settles_and_cap_survives_restart() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let upstream = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut c = Config::test(dir.path());
    c.upstream = Some(format!("http://{}", upstream.server_addr()));
    std::thread::scope(|s| {
        s.spawn(|| {
            let r=upstream.recv().unwrap();
            let h=tiny_http::Header::from_bytes("Content-Type","text/event-stream").unwrap();
            r.respond(tiny_http::Response::from_string("data: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\ndata: {\"usage\":{\"prompt_tokens\":2,\"completion_tokens\":3,\"total_tokens\":5}}\n\ndata: [DONE]\n\n").with_header(h)).unwrap();
            let r=upstream.recv().unwrap();
            r.respond(tiny_http::Response::from_string("event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":2,\"output_tokens\":3,\"total_tokens\":5}}}\n\n")).unwrap();
        });
        let b = Arc::new(Mutex::new(
            Broker::open_owned(c.clone(), owner(dir.path())).unwrap(),
        ));
        let token = b.lock().unwrap().issue("ws", "task", 60).unwrap();
        let (status, out) = send(&b, &token, "/v1/chat/completions", true);
        assert_eq!(status, 200);
        assert!(out.contains("hello"));
        drop(b);
        let b = Arc::new(Mutex::new(
            Broker::open_owned(c.clone(), owner(dir.path())).unwrap(),
        ));
        assert_eq!(send(&b, &token, "/v1/responses", true).0, 200);
    });
    let ledger = veg_common::ledger::Ledger::open_owned(
        &c.state_dir.join("ledger.sqlite"),
        owner(dir.path()),
    )
    .unwrap();
    let records = ledger.records_for_day(veg_broker::now() / 86400).unwrap();
    assert_eq!(
        records
            .iter()
            .filter(|r| matches!(
                r.data,
                veg_common::ledger::Payload::Usage {
                    tokens: Some(5),
                    ..
                }
            ) && r.trust == veg_common::ledger::Trust::Untrusted)
            .count(),
        2
    );
}
#[test]
fn unconfigured_upstream_fails_closed_and_releases() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(dir.path());
    let b = Arc::new(Mutex::new(
        Broker::open_owned(c, owner(dir.path())).unwrap(),
    ));
    let token = b.lock().unwrap().issue("ws", "task", 60).unwrap();
    for _ in 0..2 {
        assert_eq!(send(&b, &token, "/v1/chat/completions", false).0, 503);
    }
}
#[test]
fn listener_rejects_wildcard_and_public() {
    for addr in ["0.0.0.0:8080", "8.8.8.8:8080", "[::]:8080"] {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let mut c = Config::test(dir.path());
        c.listen = addr.parse().unwrap();
        assert!(Broker::open_owned(c, owner(dir.path())).is_err());
    }
}
#[test]
fn host_credential_is_injected_but_never_echoed_or_journaled() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    // Synthetic canary, not a credential for any service.
    let canary = "synthetic-host-canary-123";
    let path = dir.path().join("key");
    std::fs::write(&path, canary).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let upstream = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut c = Config::test(dir.path());
    c.credential_file = Some(path);
    c.upstream = Some(format!("http://{}", upstream.server_addr()));
    let b = Arc::new(Mutex::new(
        Broker::open_owned(c.clone(), owner(dir.path())).unwrap(),
    ));
    let token = b.lock().unwrap().issue("ws", "task", 60).unwrap();
    std::thread::scope(|s| {
        s.spawn(||for streaming in [false,true] {
            let r=upstream.recv().unwrap();
            assert_eq!(r.headers().iter().find(|h|h.field.equiv("Authorization")).unwrap().value.as_str(),format!("Bearer {canary}"));
            let v=serde_json::json!({"text":canary,"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}});
            let data=if streaming {format!("data: {v}\n\ndata: [DONE]\n\n")} else {v.to_string()};
            r.respond(tiny_http::Response::from_string(data).with_header(tiny_http::Header::from_bytes("X-Secret",canary).unwrap())).unwrap();
        });
        for streaming in [false, true] {
            let (code, out) = send(&b, &token, "/v1/chat/completions", streaming);
            assert_eq!(code, 200);
            assert!(!out.contains(canary));
            assert!(out.contains("[redacted]"));
        }
    });
    drop(b);
    for entry in std::fs::read_dir(&c.state_dir).unwrap() {
        let data = std::fs::read(entry.unwrap().path()).unwrap();
        assert!(!data.windows(canary.len()).any(|s| s == canary.as_bytes()));
        assert!(!data.windows(token.len()).any(|s| s == token.as_bytes()));
    }
}
#[test]
fn terminal_subscription_auth_failure_releases_but_generic_5xx_stays_charged() {
    let upstream = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let (_dir, _c, b, token) = setup(Some(format!("http://{}", upstream.server_addr())));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for code in [
                "upstream_authentication_required",
                "upstream_authentication_required",
                "internal_server_error",
            ] {
                upstream
                    .recv()
                    .unwrap()
                    .respond(
                        tiny_http::Response::from_string(
                            serde_json::json!({"error":{"code":code,"message":"private"}})
                                .to_string(),
                        )
                        .with_status_code(503),
                    )
                    .unwrap();
            }
        });
        for _ in 0..3 {
            let (status, body) = send(&b, &token, "/v1/responses", false);
            assert_eq!(status, 503);
            assert!(!body.contains("private"));
        }
    });
}

fn setup(upstream: Option<String>) -> (tempfile::TempDir, Config, proxy::Shared, String) {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let mut c = Config::test(dir.path());
    c.upstream = upstream;
    let b = Arc::new(Mutex::new(
        Broker::open_owned(c.clone(), owner(dir.path())).unwrap(),
    ));
    b.lock().unwrap().config.default_output_tokens = 16;
    let token = b.lock().unwrap().issue("ws", "task", 60).unwrap();
    (dir, c, b, token)
}
#[test]
fn codex_fixture_and_all_responses_terminal_events_settle_actual_usage() {
    let upstream = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let (dir, c, b, token) = setup(Some(format!("http://{}", upstream.server_addr())));
    std::thread::scope(|s| {
        s.spawn(|| {
            for terminal in ["completed","incomplete","failed"] {
                let mut r = upstream.recv().unwrap();
                let mut body = String::new();
                r.as_reader().read_to_string(&mut body).unwrap();
                let v:serde_json::Value = serde_json::from_str(&body).unwrap();
                assert_eq!(v["max_output_tokens"],1024);
                assert_eq!(v["store"],false);
                r.respond(tiny_http::Response::from_string(format!("event: response.{terminal}
data: {{\"type\":\"response.{terminal}\",\"response\":{{\"usage\":{{\"input_tokens\":2,\"output_tokens\":3,\"total_tokens\":5}}}}}}\n\n").replace("\\n","\n"))).unwrap();
            }
        });
        for terminal in ["completed", "incomplete", "failed"] {
            let (status, out) = send_data(
                &b,
                &token,
                "/v1/responses",
                include_str!("fixtures/codex-responses.json"),
            );
            assert_eq!(status, 200);
            assert!(out.contains(&format!("response.{terminal}")));
        }
    });
    drop(b);
    let ledger = veg_common::ledger::Ledger::open_owned(
        &c.state_dir.join("ledger.sqlite"),
        owner(dir.path()),
    )
    .unwrap();
    assert_eq!(
        ledger
            .records_for_actor("broker")
            .unwrap()
            .iter()
            .filter(|r| matches!(
                r.data,
                veg_common::ledger::Payload::Usage {
                    tokens: Some(5),
                    ..
                }
            ))
            .count(),
        3
    );
}
#[test]
fn unauthenticated_flood_writes_nothing_and_authenticated_identity_is_from_token() {
    let (dir, c, b, token) = setup(None);
    for _ in 0..64 {
        assert_eq!(send_data(&b, "invalid", "/invalid", "not json").0, 401);
    }
    let ledger = veg_common::ledger::Ledger::open_owned(
        &c.state_dir.join("ledger.sqlite"),
        owner(dir.path()),
    )
    .unwrap();
    assert_eq!(ledger.records_for_actor("broker").unwrap().len(), 1);
    let other = b.lock().unwrap().issue("other", "real-task", 60).unwrap();
    assert_eq!(send_data(&b, &other, "/invalid", "not json").0, 404);
    for r in ledger.records_for_actor("broker").unwrap() {
        if let veg_common::ledger::Payload::Decision { task, .. } = r.data {
            if task == "host" {
                continue;
            }
            assert_eq!(task, "real-task");
        }
    }
    for _ in 0..4 {
        assert!(b.lock().unwrap().enter("ws"));
    }
    assert_eq!(send_data(&b, &token, "/v1/responses", "{}").0, 429);
    assert_eq!(send_data(&b, &other, "/invalid", "{}").0, 404);
    for _ in 0..4 {
        b.lock().unwrap().leave("ws");
    }
    for bad in [r#"{"store":true}"#, r#"{"include":["unknown"]}"#] {
        assert_eq!(send_data(&b, &token, "/v1/responses", bad).0, 400);
    }
}

#[test]
fn subscription_down_pauses_and_metered_never_uses_configured_upstream() {
    for metered in [false, true] {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        // Reserve an ephemeral TCP port without listening. Connections are
        // refused, and no parallel test can claim the port until this case ends.
        let unavailable =
            socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).unwrap();
        unavailable
            .bind(
                &"127.0.0.1:0"
                    .parse::<std::net::SocketAddr>()
                    .unwrap()
                    .into(),
            )
            .unwrap();
        let addr = unavailable.local_addr().unwrap().as_socket().unwrap();
        let mut c = Config::test(dir.path());
        c.upstream = Some(format!("http://{addr}"));
        if metered {
            c.route = veg_common::ledger::ReservationRoute::Metered;
        }
        let b = Arc::new(Mutex::new(
            Broker::open_owned(c.clone(), owner(dir.path())).unwrap(),
        ));
        let token = b.lock().unwrap().issue("ws", "task", 60).unwrap();
        for _ in 0..30 {
            let (status, body) = send(&b, &token, "/v1/chat/completions", false);
            assert_eq!(status, 503, "{addr}");
            assert!(body.contains("models paused"));
        }
        drop(unavailable);
        drop(b);
        let ledger = veg_common::ledger::Ledger::open_owned(
            &c.state_dir.join("ledger.sqlite"),
            owner(dir.path()),
        )
        .unwrap();
        let records = ledger.records_for_actor("broker").unwrap();
        assert!(!records.iter().any(|r| matches!(
            r.data,
            veg_common::ledger::Payload::Reservation {
                state: veg_common::ledger::ReservationState::Committed,
                ..
            }
        )));
    }
}

#[test]
fn metered_switch_cannot_contact_even_a_healthy_subscription_stub() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let stub = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut c = Config::test(dir.path());
    c.upstream = Some(format!("http://{}", stub.server_addr()));
    c.route = veg_common::ledger::ReservationRoute::Metered;
    let b = Arc::new(Mutex::new(
        Broker::open_owned(c.clone(), owner(dir.path())).unwrap(),
    ));
    let token = b.lock().unwrap().issue("ws", "task", 60).unwrap();
    assert_eq!(send(&b, &token, "/v1/chat/completions", false).0, 503);
    assert!(
        stub.recv_timeout(std::time::Duration::from_millis(20))
            .unwrap()
            .is_none()
    );
    drop(b);
    let ledger = veg_common::ledger::Ledger::open_owned(
        &c.state_dir.join("ledger.sqlite"),
        owner(dir.path()),
    )
    .unwrap();
    assert!(ledger.records_for_day(veg_broker::now()/86400).unwrap().iter().any(|r| matches!(&r.data, veg_common::ledger::Payload::Decision { detail: Some(d), .. } if d == "paused")));
}

#[test]
fn host_policy_rejects_other_providers_and_non_loopback_origins() {
    for model in ["claude-opus", "gpt-claude", "gemini-pro", "grok-4"] {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let mut c = Config::test(dir.path());
        c.models = vec![model.into()];
        assert!(Broker::open_owned(c, owner(dir.path())).is_err());
    }
    for origin in [
        "https://api.openai.com",
        "http://192.168.1.1",
        "http://localhost:8317",
        "http://127.0.0.1:8317/v1",
        "http://user@127.0.0.1:8317",
    ] {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let mut c = Config::test(dir.path());
        c.upstream = Some(origin.into());
        assert!(Broker::open_owned(c, owner(dir.path())).is_err());
    }
}

#[test]
fn missing_credential_pauses_without_contact_or_quota_charge() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let stub = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut c = Config::test(dir.path());
    let key = dir.path().join("key");
    std::fs::write(&key, "synthetic-key").unwrap();
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).unwrap();
    c.credential_file = Some(key.clone());
    c.upstream = Some(format!("http://{}", stub.server_addr()));
    let b = Arc::new(Mutex::new(
        Broker::open_owned(c.clone(), owner(dir.path())).unwrap(),
    ));
    let token = b.lock().unwrap().issue("ws", "task", 60).unwrap();
    std::fs::remove_file(key).unwrap();
    for _ in 0..4 {
        let (status, out) = send(&b, &token, "/v1/chat/completions", false);
        assert_eq!(status, 503);
        assert!(out.contains("credential unavailable"));
    }
    assert!(
        stub.recv_timeout(std::time::Duration::from_millis(20))
            .unwrap()
            .is_none()
    );
}

#[test]
fn startup_ledger_reports_paused_for_metered_and_null_upstream() {
    use veg_common::ledger::{DecisionOutcome, Ledger, Payload, ReservationRoute, RuleCode};
    for (route, upstream) in [
        (
            ReservationRoute::Metered,
            Some("http://127.0.0.1:8317".into()),
        ),
        (ReservationRoute::Subscription, None),
    ] {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let mut c = Config::test(dir.path());
        c.route = route;
        c.upstream = upstream;
        drop(Broker::open_owned(c.clone(), owner(dir.path())).unwrap());
        let ledger =
            Ledger::open_owned(&c.state_dir.join("ledger.sqlite"), owner(dir.path())).unwrap();
        assert!(ledger.records_for_actor("broker").unwrap().iter().any(|r| matches!(&r.data, Payload::Decision { task, outcome: DecisionOutcome::Deny, rule: RuleCode::PolicyDenied, detail: Some(d), .. } if task == "host" && d == "paused")));
    }
}
#[test]
fn runner_proxy_refuses_other_models_and_filters_inventory() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let mut config = Config::test(dir.path());
    config.models = vec!["gpt-6.1-sol".into(), "gpt-other".into()];
    let mut broker = Broker::open_owned(config, owner(dir.path())).unwrap();
    let token = broker.issue_runner("ci-models", 1200).unwrap();
    let shared = Arc::new(Mutex::new(broker));
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = server.server_addr().to_ip().unwrap();
    std::thread::scope(|s| {
        s.spawn(|| {
            for _ in 0..2 {
                proxy::handle(server.recv().unwrap(), &shared).unwrap();
            }
        });
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .build()
            .new_agent();
        let mut response = agent
            .post(format!("http://{address}/v1/responses"))
            .header("Authorization", format!("Bearer {token}"))
            .header("X-Veg-Workspace", "ci-models")
            .header("X-Veg-Task", "ci-models")
            .send(
                serde_json::json!({"model":"gpt-other","input":"hello","max_output_tokens":10})
                    .to_string()
                    .as_bytes(),
            )
            .unwrap();
        assert_eq!(response.status().as_u16(), 400);
        let _ = response.body_mut().read_to_string().unwrap();
        let mut response = agent
            .get(format!("http://{address}/v1/models"))
            .header("Authorization", format!("Bearer {token}"))
            .header("X-Veg-Workspace", "ci-models")
            .header("X-Veg-Task", "ci-models")
            .call()
            .unwrap();
        assert_eq!(response.status().as_u16(), 200);
        let body: serde_json::Value =
            serde_json::from_str(&response.body_mut().read_to_string().unwrap()).unwrap();
        assert_eq!(body["data"].as_array().unwrap().len(), 1);
        assert_eq!(body["data"][0]["id"], "gpt-6.1-sol");
    });
}

#[test]
fn in_flight_revocation_silent_upstream_and_client_disconnect_record_unknown_usage() {
    use std::{
        io::Write,
        net::{Shutdown, TcpListener, TcpStream},
        time::{Duration, Instant},
    };
    for mode in ["token", "workspace", "active", "disconnect"] {
        let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
        let (dir, c, b, token) = setup(Some(format!("http://{}", upstream.local_addr().unwrap())));
        let guest = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = guest.local_addr().unwrap();
        let (ready, rx) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            s.spawn(|| {
                let (mut stream,_) = upstream.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut line=String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" { break; }
                    if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") { length=n.trim().parse().unwrap(); }
                }
                let mut body=vec![0;length]; reader.read_exact(&mut body).unwrap();
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap();
                let event=format!("data: {{\"text\":\"{}\"}}\n\n","a".repeat(40000));
                write!(stream,"{:x}\r\n{}\r\n",event.len(),event).unwrap();
                stream.flush().unwrap(); ready.send(()).unwrap();
                if ["active", "disconnect"].contains(&mode) {
                    for _ in 0..100 {
                        if write!(stream,"{:x}\r\n{}\r\n",event.len(),event).is_err() { break; }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                } else {
                    // No more bytes: only socket shutdown can wake this read.
                    let mut byte=[0];
                    assert_eq!(reader.read(&mut byte).unwrap(),0);
                }
            });
            s.spawn(|| {
                let (stream, _) = guest.accept().unwrap();
                let request =
                    veg_broker::frontend::Request::read(stream, Duration::from_secs(10)).unwrap();
                let _ = proxy::handle(request, &b);
            });
            let mut client = TcpStream::connect(addr).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let body =
                r#"{"model":"gpt-test","input":"hello","stream":true,"max_output_tokens":10}"#;
            write!(client,"POST /v1/responses HTTP/1.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
            rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let mut initial = vec![0; 30_000];
            client.read_exact(&mut initial).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            let start = Instant::now();
            match mode {
                "token" | "active" => b.lock().unwrap().revoke(&token).unwrap(),
                "workspace" => b.lock().unwrap().invalidate_workspace("ws").unwrap(),
                _ => {
                    client.shutdown(Shutdown::Both).unwrap();
                }
            }
            if mode != "disconnect" {
                let mut data = Vec::new();
                let _ = client.read_to_end(&mut data);
                assert!(start.elapsed() < Duration::from_secs(5));
            }
        });
        let ledger = veg_common::ledger::Ledger::open_owned(
            &c.state_dir.join("ledger.sqlite"),
            owner(dir.path()),
        )
        .unwrap();
        assert!(
            ledger
                .records_for_actor("broker")
                .unwrap()
                .iter()
                .any(|r| matches!(
                    r.data,
                    veg_common::ledger::Payload::Usage { tokens: None, .. }
                ))
        );
    }
}

#[test]
fn anthropic_messages_replace_guest_auth_and_record_cache_and_stream_usage() {
    for streaming in [false, true] {
        let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let upstream = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let mut config = Config::test(dir.path());
        config.models = vec!["claude-sonnet-4-5-20250929".into()];
        config.upstream = Some(format!("http://{}", upstream.server_addr()));
        let key = dir.path().join("key");
        std::fs::write(&key, "HOST-ONLY-SECRET").unwrap();
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).unwrap();
        config.credential_file = Some(key);
        let broker = Arc::new(Mutex::new(
            Broker::open_owned(config.clone(), owner(dir.path())).unwrap(),
        ));
        let token = broker.lock().unwrap().issue("ws", "task", 60).unwrap();
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut r = upstream.recv_timeout(std::time::Duration::from_secs(5)).unwrap().unwrap();
                assert_eq!(r.url(), "/v1/messages");
                assert!(r.headers().iter().any(|h| h.field.equiv("Authorization") && h.value.as_str() == "Bearer HOST-ONLY-SECRET"));
                assert!(!r.headers().iter().any(|h| h.value.as_str().contains(&token)));
                assert!(r.headers().iter().any(|h| h.field.equiv("anthropic-version") && h.value.as_str() == "2023-06-01"));
                let mut body = String::new(); r.as_reader().read_to_string(&mut body).unwrap();
                let v: serde_json::Value = serde_json::from_str(&body).unwrap();
                assert_eq!(v["max_tokens"], 10);
                assert!(v.get("max_completion_tokens").is_none());
                let output = if streaming {
                    "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":2,\"cache_read_input_tokens\":3,\"cache_creation_input_tokens\":4}}}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":1}}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":5}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
                } else { "{\"content\":[{\"type\":\"text\",\"text\":\"HOST-ONLY-SECRET\"}],\"usage\":{\"input_tokens\":2,\"cache_read_input_tokens\":3,\"cache_creation_input_tokens\":4,\"output_tokens\":5}}" };
                r.respond(tiny_http::Response::from_string(output)).unwrap();
            });
            let data = serde_json::json!({"model":"claude-sonnet-4-5-20250929","messages":[{"role":"user","content":"hi"},{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Grep","input":{"type":"rust","prompt":"find main"}}]},{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"found"}]}],"max_tokens":10,"stream":streaming}).to_string();
            let (status, body) = send_data(&broker, &token, "/v1/messages?beta=true", &data);
            assert_eq!(status, 200);
            assert!(!body.contains("HOST-ONLY-SECRET"));
        });
        let ledger = veg_common::ledger::Ledger::open_owned(
            &config.state_dir.join("ledger.sqlite"),
            owner(dir.path()),
        )
        .unwrap();
        assert!(
            ledger
                .records_for_day(veg_broker::now() / 86400)
                .unwrap()
                .iter()
                .any(|r| matches!(
                    r.data,
                    veg_common::ledger::Payload::Usage {
                        tokens: Some(14),
                        ..
                    }
                ))
        );
        for content in [
            serde_json::json!([{"type":"image","source":{"type":"url","url":"https://example.com"}}]),
            serde_json::json!([{"type":"server_tool_use"}]),
        ] {
            let body=serde_json::json!({"model":"claude-sonnet-4-5-20250929","messages":[{"role":"user","content":content}],"max_tokens":10}).to_string();
            assert_eq!(send_data(&broker, &token, "/v1/messages", &body).0, 400);
        }
    }
}

#[test]
fn first_party_workspaces_keep_codex_only_after_multi_provider_enablement() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let mut c = Config::test(dir.path());
    c.models = vec![
        veg_common::DEFAULT_MODEL.into(),
        veg_common::CLAUDE_MODEL.into(),
    ];
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    for workspace in ["assistant", "rakazo"] {
        let token = b.issue(workspace, workspace, 60).unwrap();
        assert!(b.model_allowed(&token, veg_common::DEFAULT_MODEL));
        assert!(!b.model_allowed(&token, veg_common::CLAUDE_MODEL));
    }
    let token = b.issue("ordinary", "ordinary", 60).unwrap();
    assert!(b.model_allowed(&token, veg_common::CLAUDE_MODEL));
    let token = b.issue_first_party("custom-bot", "bot-task", 60).unwrap();
    assert!(!b.model_allowed(&token, veg_common::CLAUDE_MODEL));
    drop(b);
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    assert!(!b.model_allowed(&token, veg_common::CLAUDE_MODEL));
    let state = c.workspace_dir.join("custom-bot");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("broker-refresh-required"), b"").unwrap();
    let replacements = b.reissue_workspace("custom-bot").unwrap();
    assert!(!replacements.is_empty());
    for token in replacements.values() {
        assert!(b.model_allowed(token, veg_common::DEFAULT_MODEL));
        assert!(!b.model_allowed(token, veg_common::CLAUDE_MODEL));
    }
}
