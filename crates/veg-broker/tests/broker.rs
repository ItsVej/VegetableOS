//! IT broker: real local HTTP, SQLite persistence, no model network or VMs.
#![allow(clippy::unwrap_used)]
use std::{
    io::{BufRead, Read},
    os::unix::fs::{MetadataExt, PermissionsExt},
    sync::{Arc, Mutex},
};
use veg_broker::{Broker, Config, Limits, proxy};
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
    let mut c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 10_000,
            tokens: 10_000,
            requests: 2,
        },
    );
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
        assert_eq!(
            send(&b, &token, "/v1/chat/completions", false),
            (429, "{\"error\":{\"message\":\"paused\"}}".into())
        );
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
                veg_common::ledger::Payload::Reservation {
                    state: veg_common::ledger::ReservationState::Committed,
                    tokens: 5,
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
    let c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 10_000,
            tokens: 10_000,
            requests: 1,
        },
    );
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
        let mut c = Config::test(
            dir.path(),
            Limits {
                dollars_micros: 1,
                tokens: 1,
                requests: 1,
            },
        );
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
    let mut c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 10000,
            tokens: 10000,
            requests: 10,
        },
    );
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
fn error_release_and_ambiguous_failure_keep_accounting_safe() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let upstream = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 10000,
            tokens: 10000,
            requests: 1,
        },
    );
    c.upstream = Some(format!("http://{}", upstream.server_addr()));
    let b = Arc::new(Mutex::new(
        Broker::open_owned(c, owner(dir.path())).unwrap(),
    ));
    let token = b.lock().unwrap().issue("ws", "task", 60).unwrap();
    std::thread::scope(|s| {
        s.spawn(|| {
            for status in [400, 404, 422, 401, 403, 429, 500] {
                upstream
                    .recv()
                    .unwrap()
                    .respond(
                        tiny_http::Response::from_string("private diagnostics")
                            .with_status_code(status),
                    )
                    .unwrap();
            }
        });
        for upstream_status in [400, 404, 422, 401, 403, 429, 500] {
            let (status, out) = send(&b, &token, "/v1/chat/completions", false);
            assert_eq!(
                status,
                if upstream_status >= 500 || [401, 403, 429].contains(&upstream_status) {
                    503
                } else {
                    502
                }
            );
            assert_eq!(
                out.contains("models paused"),
                [401, 403, 429, 500].contains(&upstream_status)
            );
            assert!(!out.contains("private"));
        }
        assert_eq!(send(&b, &token, "/v1/chat/completions", false).0, 429);
    });
}

#[test]
fn terminal_subscription_auth_failure_releases_but_generic_5xx_stays_charged() {
    let upstream = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let (_dir, _c, b, token) = setup(Some(format!("http://{}", upstream.server_addr())));
    b.lock().unwrap().config.task_limit.requests = 1;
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
        assert_eq!(send(&b, &token, "/v1/responses", false).0, 429);
    });
}

fn setup(upstream: Option<String>) -> (tempfile::TempDir, Config, proxy::Shared, String) {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let mut c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 100_000,
            tokens: 100_000,
            requests: 1000,
        },
    );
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
                veg_common::ledger::Payload::Reservation {
                    state: veg_common::ledger::ReservationState::Committed,
                    tokens: 5,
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
fn in_flight_revocation_silent_upstream_and_client_disconnect_commit_worst_case() {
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
                    veg_common::ledger::Payload::Reservation {
                        state: veg_common::ledger::ReservationState::Committed,
                        tokens: 5120,
                        ..
                    }
                ))
        );
    }
}

#[test]
fn upstream_usage_overrun_is_not_clipped() {
    let upstream = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let (dir, c, b, token) = setup(Some(format!("http://{}", upstream.server_addr())));
    std::thread::scope(|s| {
        s.spawn(|| {
            upstream
                .recv()
                .unwrap()
                .respond(tiny_http::Response::from_string(
                    r#"{"usage":{"input_tokens":4000,"output_tokens":2000,"total_tokens":6000}}"#,
                ))
                .unwrap();
        });
        assert_eq!(send(&b, &token, "/v1/responses", false).0, 200);
    });
    assert!(b.lock().unwrap().authenticate(&token).is_err());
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
                veg_common::ledger::Payload::Reservation {
                    state: veg_common::ledger::ReservationState::Committed,
                    tokens: 6000,
                    ..
                }
            ))
    );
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
        let mut c = Config::test(
            dir.path(),
            Limits {
                dollars_micros: 100_000,
                tokens: 100_000,
                requests: 10,
            },
        );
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
    let mut c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 100_000,
            tokens: 100_000,
            requests: 10,
        },
    );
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
        let mut c = Config::test(
            dir.path(),
            Limits {
                dollars_micros: 1,
                tokens: 1,
                requests: 1,
            },
        );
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
        let mut c = Config::test(
            dir.path(),
            Limits {
                dollars_micros: 1,
                tokens: 1,
                requests: 1,
            },
        );
        c.upstream = Some(origin.into());
        assert!(Broker::open_owned(c, owner(dir.path())).is_err());
    }
}

#[test]
fn missing_credential_pauses_without_contact_or_quota_charge() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let stub = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let mut c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 100_000,
            tokens: 100_000,
            requests: 1,
        },
    );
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
        let mut c = Config::test(
            dir.path(),
            Limits {
                dollars_micros: 1,
                tokens: 1,
                requests: 1,
            },
        );
        c.route = route;
        c.upstream = upstream;
        drop(Broker::open_owned(c.clone(), owner(dir.path())).unwrap());
        let ledger =
            Ledger::open_owned(&c.state_dir.join("ledger.sqlite"), owner(dir.path())).unwrap();
        assert!(ledger.records_for_actor("broker").unwrap().iter().any(|r| matches!(&r.data, Payload::Decision { task, outcome: DecisionOutcome::Deny, rule: RuleCode::PolicyDenied, detail: Some(d), .. } if task == "host" && d == "paused")));
    }
}

#[test]
fn subscription_reserves_host_maximum_despite_guest_limit() {
    use veg_common::ledger::{Ledger, Payload, ReservationState};
    // Missing usage makes the final charge conservative as well as admission.
    for path in ["/v1/responses", "/v1/chat/completions"] {
        let upstream = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let (dir, c, b, token) = setup(Some(format!("http://{}", upstream.server_addr())));
        std::thread::scope(|s| {
            s.spawn(|| {
                upstream
                    .recv()
                    .unwrap()
                    .respond(tiny_http::Response::from_string("{}"))
                    .unwrap();
            });
            let data = r#"{"model":"gpt-test","input":"hello","max_output_tokens":1,"max_completion_tokens":1}"#;
            assert_eq!(send_data(&b, &token, path, data).0, 200);
        });
        let ledger =
            Ledger::open_owned(&c.state_dir.join("ledger.sqlite"), owner(dir.path())).unwrap();
        let records = ledger.records_for_actor("broker").unwrap();
        for state in [ReservationState::Reserved, ReservationState::Committed] {
            assert!(records.iter().any(|r| matches!(r.data,
                Payload::Reservation { state: actual, tokens, .. }
                if actual == state && tokens == c.max_input_tokens + c.max_output_tokens)));
        }
    }
}

#[test]
fn runner_proxy_refuses_other_models_and_filters_inventory() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let mut config = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 10_000_000,
            tokens: 10_000_000,
            requests: 1000,
        },
    );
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
