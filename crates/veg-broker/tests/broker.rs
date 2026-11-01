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
    let data = serde_json::json!({"model":"test-model","messages":[{"role":"user","content":"hello"}],"max_tokens":10,"max_output_tokens":10,"stream":stream}).to_string();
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
            for status in [400, 500] {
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
        for _ in 0..2 {
            let (status, out) = send(&b, &token, "/v1/chat/completions", false);
            assert_eq!(status, 502);
            assert!(!out.contains("private"));
        }
        assert_eq!(send(&b, &token, "/v1/chat/completions", false).0, 429);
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
    assert!(ledger.records_for_actor("broker").unwrap().is_empty());
    let other = b.lock().unwrap().issue("other", "real-task", 60).unwrap();
    assert_eq!(send_data(&b, &other, "/invalid", "not json").0, 404);
    for r in ledger.records_for_actor("broker").unwrap() {
        if let veg_common::ledger::Payload::Decision { task, .. } = r.data {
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
                r#"{"model":"test-model","input":"hello","stream":true,"max_output_tokens":10}"#;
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
                        tokens: 4106,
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
