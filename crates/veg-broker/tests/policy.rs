#![allow(clippy::unwrap_used, clippy::many_single_char_names)]
#[path = "support/passkey.rs"]
mod passkey_fixture;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use veg_broker::{Broker, Config, Limits};
use veg_common::ledger::{Payload, RuleCode};
#[test]
fn reserves_before_forwarding_and_recovers_conservatively() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let config = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 100,
            tokens: 10,
            requests: 2,
        },
    );
    let token;
    {
        let mut broker = Broker::open_owned(
            config.clone(),
            (
                dir.path().metadata().unwrap().uid(),
                dir.path().metadata().unwrap().gid(),
            ),
        )
        .unwrap();
        token = broker.issue("workspace", "task", 60).unwrap();
        broker.reserve(&token, "workspace", "task", 6).unwrap();
        assert!(broker.reserve(&token, "workspace", "task", 6).is_err());
    }
    let mut broker = Broker::open_owned(
        config,
        (
            dir.path().metadata().unwrap().uid(),
            dir.path().metadata().unwrap().gid(),
        ),
    )
    .unwrap();
    assert!(broker.reserve(&token, "workspace", "task", 5).is_err());
    assert!(broker.reserve(&token, "workspace", "task", 4).is_ok());
}

fn owner(dir: &std::path::Path) -> (u32, u32) {
    let m = dir.metadata().unwrap();
    (m.uid(), m.gid())
}
#[test]
fn scope_expiry_revocation_and_restore_are_immediate() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 100,
            tokens: 100,
            requests: 100,
        },
    );
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    let t = b.issue("workspace", "task", 1).unwrap();
    assert!(b.reserve(&t, "other", "task", 1).is_err());
    assert!(b.reserve(&t, "workspace", "other", 1).is_err());
    std::thread::sleep(std::time::Duration::from_millis(1100));
    assert!(b.reserve(&t, "workspace", "task", 1).is_err());
    let t = b.issue("workspace", "task", 60).unwrap();
    let start = std::time::Instant::now();
    b.revoke(&t).unwrap();
    assert!(b.reserve(&t, "workspace", "task", 1).is_err());
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
    let t = b.issue("workspace", "task", 60).unwrap();
    std::fs::create_dir_all(c.workspace_dir.join("workspace")).unwrap();
    std::fs::write(
        c.workspace_dir.join("workspace/broker-refresh-required"),
        "refresh",
    )
    .unwrap();
    assert!(b.reserve(&t, "workspace", "task", 1).is_err());
    assert!(
        b.tenant(&t, br#"{"tool":"status","arguments":{}}"#)
            .is_err()
    );
    let replacements = b.reissue_workspace("workspace").unwrap();
    assert!(b.authenticate(&replacements["task"]).is_err());
    std::fs::remove_file(c.workspace_dir.join("workspace/broker-refresh-required")).unwrap();
    drop(b);
    let mut b = Broker::open_owned(c, owner(dir.path())).unwrap();
    assert!(b.reserve(&t, "workspace", "task", 1).is_err());
    let fresh = &replacements["task"];
    assert!(b.reserve(fresh, "workspace", "task", 1).is_ok());
}
#[test]
fn property_concurrent_reservations_obey_all_three_limits() {
    // Exhaustive small-domain property: worker interleavings vary on every run.
    for cap in 1..12 {
        for dimension in 0..3 {
            let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
            let mut limit = Limits {
                dollars_micros: 100,
                tokens: 100,
                requests: 100,
            };
            match dimension {
                0 => limit.tokens = cap,
                1 => limit.dollars_micros = cap,
                _ => limit.requests = cap,
            }
            let c = Config::test(dir.path(), limit);
            let mut b = Broker::open_owned(c, owner(dir.path())).unwrap();
            let t = b.issue("workspace", "task", 60).unwrap();
            let b = std::sync::Arc::new(std::sync::Mutex::new(b));
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(16));
            let accepted = std::thread::scope(|scope| {
                let handles: Vec<_> = (0..16)
                    .map(|_| {
                        let b = b.clone();
                        let t = t.clone();
                        let barrier = barrier.clone();
                        scope.spawn(move || {
                            barrier.wait();
                            b.lock()
                                .unwrap()
                                .reserve(&t, "workspace", "task", 1)
                                .is_ok()
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| u64::from(h.join().unwrap()))
                    .sum::<u64>()
            });
            assert_eq!(accepted, cap);
            drop(b);
            let ledger = veg_common::ledger::Ledger::open_owned(
                &dir.path().join("broker/ledger.sqlite"),
                owner(dir.path()),
            )
            .unwrap();
            let total: u64 = ledger
                .records_for_actor("broker")
                .unwrap()
                .iter()
                .filter_map(|r| match r.data {
                    Payload::Reservation { tokens, .. } => Some(tokens),
                    _ => None,
                })
                .sum();
            assert_eq!(total, accepted);
        }
    }
}
#[test]
fn daily_ceiling_applies_across_tasks_and_settlement_is_single_use() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let mut c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 10,
            tokens: 10,
            requests: 2,
        },
    );
    c.task_limit = Limits {
        dollars_micros: 100,
        tokens: 100,
        requests: 100,
    };
    let mut b = Broker::open_owned(c, owner(dir.path())).unwrap();
    let a = b.issue("workspace", "a", 60).unwrap();
    let z = b.issue("workspace", "z", 60).unwrap();
    let r = b.reserve(&a, "workspace", "a", 8).unwrap();
    b.settle(&r, Some(5), false).unwrap();
    assert!(b.settle(&r, Some(0), false).is_err());
    assert!(b.reserve(&z, "workspace", "z", 6).is_err());
    assert!(b.reserve(&z, "workspace", "z", 5).is_ok());
}
#[test]
fn exclusive_owner_and_dollar_price_survive_policy_change() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 20,
            tokens: 100,
            requests: 100,
        },
    );
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    assert!(Broker::open_owned(c.clone(), owner(dir.path())).is_err());
    let t = b.issue("workspace", "task", 60).unwrap();
    let r = b.reserve(&t, "workspace", "task", 20).unwrap();
    b.config.price_micros = 0; // pending reservations retain their original price
    b.settle(&r, Some(10), false).unwrap();
    drop(b);
    let mut b = Broker::open_owned(c, owner(dir.path())).unwrap();
    assert!(b.reserve(&t, "workspace", "task", 11).is_err());
    assert!(b.reserve(&t, "workspace", "task", 10).is_ok());
}
#[test]
fn crash_child() {
    let Ok(path) = std::env::var("VEG_BROKER_CRASH_TEST_DIR") else {
        return;
    };
    let path = std::path::Path::new(&path);
    let c = Config::test(
        path,
        Limits {
            dollars_micros: 10,
            tokens: 10,
            requests: 1,
        },
    );
    let mut b = Broker::open_owned(c, owner(path)).unwrap();
    let t = b.issue("workspace", "task", 60).unwrap();
    b.reserve(&t, "workspace", "task", 10).unwrap();
    // Exit without dropping Broker, mirroring a killed host process after fsync.
    std::process::exit(0);
}
#[test]
fn abrupt_process_exit_does_not_refund_or_double_charge() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash_child"])
        .env("VEG_BROKER_CRASH_TEST_DIR", dir.path())
        .status()
        .unwrap();
    assert!(status.success());
    let c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 10,
            tokens: 10,
            requests: 1,
        },
    );
    for _ in 0..2 {
        let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
        let t = b.issue("workspace", "task", 60).unwrap();
        assert!(b.reserve(&t, "workspace", "task", 1).is_err());
    }
}
#[test]
fn zero_price_subscription_still_pauses_at_request_quota() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let mut c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 0,
            tokens: 100,
            requests: 1,
        },
    );
    c.price_micros = 0;
    let mut b = Broker::open_owned(c, owner(dir.path())).unwrap();
    let token = b.issue("workspace", "task", 60).unwrap();
    let r = b.reserve(&token, "workspace", "task", 10).unwrap();
    b.settle(&r, Some(2), false).unwrap();
    assert!(b.reserve(&token, "workspace", "task", 1).is_err());
}

#[test]
fn overrun_is_recorded_in_full_and_pauses_across_restart() {
    use veg_common::ledger::{Ledger, Payload, ReservationState, RuleCode};
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 100,
            tokens: 100,
            requests: 100,
        },
    );
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    let token = b.issue("ws", "task", 60).unwrap();
    let r = b.reserve(&token, "ws", "task", 10).unwrap();
    b.settle(&r, Some(25), false).unwrap();
    assert!(b.authenticate(&token).is_err());
    drop(b);
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    assert!(b.authenticate(&token).is_err());
    assert!(b.issue("ws", "task", 60).is_err());
    approve_unpause(&mut b);
    let fresh = b.issue("ws", "task", 60).unwrap();
    drop(b);
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    assert!(b.authenticate(&fresh).is_ok());
    assert!(b.reserve(&fresh, "ws", "task", 76).is_err());
    let ledger = Ledger::open_owned(&c.state_dir.join("ledger.sqlite"), owner(dir.path())).unwrap();
    let rows = ledger.records_for_actor("broker").unwrap();
    for detail in ["overrun_pause_set", "overrun_pause_cleared_node_relay"] {
        let decisions: Vec<_> = rows
            .iter()
            .filter(|r| {
                matches!(
                    &r.data, Payload::Decision { detail: Some(d), .. } if d == detail
                )
            })
            .collect();
        assert_eq!(decisions.len(), 1);
        assert_eq!(decisions[0].trust, veg_common::ledger::Trust::Trusted);
    }
    assert!(rows.iter().any(|r| matches!(
        r.data,
        Payload::Reservation {
            state: ReservationState::Committed,
            tokens: 25,
            dollars_micros: 25,
            ..
        }
    )));
    assert!(rows.iter().any(|r| matches!(
        r.data,
        Payload::Decision {
            rule: RuleCode::UsageOverrun,
            ..
        }
    )));
}
#[test]
fn stale_temporary_files_dot_ids_expiry_pruning_and_nonsecret_revocation() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 100,
            tokens: 100,
            requests: 100,
        },
    );
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    for id in [".", "..", "..."] {
        assert!(b.issue(id, "task", 60).is_err());
        assert!(b.issue("ws", id, 60).is_err());
    }
    let expired = b.issue("ws", "old", 1).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    std::fs::write(c.state_dir.join("tokens.new"), "stale").unwrap();
    let token = b.issue("ws", "task", 60).unwrap();
    let tokens: serde_json::Value =
        serde_json::from_slice(&std::fs::read(c.state_dir.join("tokens.json")).unwrap()).unwrap();
    assert_eq!(tokens.as_object().unwrap().len(), 1);
    assert!(b.authenticate(&expired).is_err());
    b.revoke_task("ws", "task").unwrap();
    drop(b);
    let b = Broker::open_owned(c, owner(dir.path())).unwrap();
    assert!(b.authenticate(&token).is_err());
}
#[test]
fn upstream_policy_is_validated_before_open_and_private_listen_is_supported() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 100,
            tokens: 100,
            requests: 100,
        },
    );
    for base in [
        "garbage",
        "http://example.com",
        "http://user@127.0.0.1",
        "https://example.com/path",
        "https://example.com/#fragment",
        "https://example.com/?x=1",
    ] {
        let mut bad = c.clone();
        bad.upstream = Some(base.into());
        assert!(Broker::open_owned(bad, owner(dir.path())).is_err());
    }
    let mut bad = c.clone();
    bad.credential_file = Some(dir.path().join("missing"));
    assert!(Broker::open_owned(bad, owner(dir.path())).is_err());
    for addr in ["10.231.0.1:8444", "172.16.0.1:8444", "192.168.1.1:8444"] {
        let mut private = c.clone();
        private.listen = addr.parse().unwrap();
        assert_eq!(
            Broker::open_owned(private, owner(dir.path())).is_ok(),
            addr == "10.231.0.1:8444"
        );
    }
}

#[test]
fn overrun_crash_replay_blocks_issue_without_deleting_persisted_tokens() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 100,
            tokens: 100,
            requests: 100,
        },
    );
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    let token = b.issue("ws", "task", 60).unwrap();
    let bytes = std::fs::read(c.state_dir.join("tokens.json")).unwrap();
    let r = b.reserve(&token, "ws", "task", 10).unwrap();
    // Simulate a persistence failure after the overrun settlement reaches disk.
    std::fs::create_dir(c.state_dir.join("tokens.new")).unwrap();
    assert!(b.settle(&r, Some(25), false).is_err());
    assert!(b.issue("ws", "task", 60).is_err());
    drop(b);
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    assert!(b.authenticate(&token).is_err());
    assert!(b.issue("ws", "task", 60).is_err());
    assert_eq!(
        std::fs::read(c.state_dir.join("tokens.json")).unwrap(),
        bytes
    );
    drop(b);
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    approve_unpause(&mut b);
    drop(b);
    let b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    assert!(b.authenticate(&token).is_ok());
    let ledger = veg_common::ledger::Ledger::open_owned(
        &c.state_dir.join("ledger.sqlite"),
        owner(dir.path()),
    )
    .unwrap();
    let decisions: Vec<_> = ledger
        .records_for_actor("broker")
        .unwrap()
        .into_iter()
        .filter(|record| {
            matches!(&record.data, Payload::Decision {
                rule: RuleCode::UsageOverrun, detail: Some(d), reservation: Some(key), ..
            } if d == "overrun_pause_set" && key == &r)
        })
        .collect();
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0].trust, veg_common::ledger::Trust::Trusted);
}

#[test]
fn startup_rejects_unsafe_bridge_directory_and_oversized_capacity() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 100,
            tokens: 100,
            requests: 100,
        },
    );
    for addr in [
        "0.0.0.0",
        "::",
        "127.0.0.1",
        "::1",
        "224.0.0.1",
        "ff02::1",
        "255.255.255.255",
        "::ffff:0.0.0.0",
        "::ffff:127.0.0.1",
        "::ffff:255.255.255.255",
        "::ffff:224.0.0.1",
    ] {
        let mut bad = c.clone();
        bad.guest_bridge_address = addr.parse().unwrap();
        bad.listen.set_ip(bad.guest_bridge_address);
        assert!(
            Broker::open_owned(bad, owner(dir.path())).is_err(),
            "{addr}"
        );
    }
    for (workspaces, concurrency, headers) in [
        (17, 4, 4),
        (usize::MAX, 2, 1),
        (1, 1, 257),
        (2, 1, usize::MAX),
    ] {
        let mut bad = c.clone();
        bad.max_workspaces = workspaces;
        bad.workspace_concurrency = concurrency;
        bad.header_readers_per_peer = headers;
        assert!(Broker::open_owned(bad, owner(dir.path())).is_err());
    }
    let mut bad = c.clone();
    bad.workspace_dir = dir.path().join("missing");
    assert!(Broker::open_owned(bad.clone(), owner(dir.path())).is_err());
    std::fs::write(&bad.workspace_dir, "file").unwrap();
    assert!(Broker::open_owned(bad.clone(), owner(dir.path())).is_err());
    std::fs::remove_file(&bad.workspace_dir).unwrap();
    std::os::unix::fs::symlink(dir.path(), &bad.workspace_dir).unwrap();
    assert!(Broker::open_owned(bad, owner(dir.path())).is_err());
    assert_eq!(
        Broker::open(c.clone()).unwrap_err(),
        "workspace directory must match snapshots bind"
    );
    let unsafe_dir = dir.path().join("writable");
    std::fs::create_dir(&unsafe_dir).unwrap();
    std::fs::set_permissions(&unsafe_dir, std::fs::Permissions::from_mode(0o777)).unwrap();
    let mut bad = c.clone();
    bad.workspace_dir = unsafe_dir;
    assert!(Broker::open_owned(bad, owner(dir.path())).is_err());
    let mut valid = c;
    valid.max_workspaces = 64;
    valid.workspace_concurrency = 1;
    assert_eq!(valid.streaming_capacity(), 64);
    assert_eq!(valid.header_capacity(), 256);
    assert!(Broker::open_owned(valid, owner(dir.path())).is_ok());
}

fn approve_unpause(b: &mut Broker) {
    let mut f = passkey_fixture::Fixture::new(false);
    let epoch = b.pause_epoch("task").unwrap();
    let op = f
        .store
        .issue(
            "clear-pause",
            "task",
            std::collections::BTreeMap::from([("pause".into(), epoch)]),
            300,
        )
        .unwrap();
    let assertion = f.good(&op, 1);
    f.store.consume(&op, &assertion).unwrap(); // node's responsibility
    let mut wrong = op.clone();
    wrong.parameters.insert("pause".into(), "stale".into());
    assert!(b.clear_pause(&wrong, true).is_err());
    b.clear_pause(&op, true).unwrap();
    assert!(b.clear_pause(&op, true).is_err());
    assert!(f.store.consume(&op, &assertion).is_err());
}

#[test]
fn direct_root_clear_records_host_provenance() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let config = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 100,
            tokens: 100,
            requests: 100,
        },
    );
    let mut broker = Broker::open_owned(config.clone(), owner(dir.path())).unwrap();
    let token = broker.issue("ws", "task", 60).unwrap();
    let reservation = broker.reserve(&token, "ws", "task", 10).unwrap();
    broker.settle(&reservation, Some(25), false).unwrap();
    let mut fixture = passkey_fixture::Fixture::new(false);
    let operation = fixture
        .store
        .issue(
            "clear-pause",
            "task",
            std::collections::BTreeMap::from([(
                "pause".into(),
                broker.pause_epoch("task").unwrap(),
            )]),
            300,
        )
        .unwrap();
    // Trusted host root can clear directly without consuming an assertion.
    broker.clear_pause(&operation, false).unwrap();
    drop(broker);
    let ledger = veg_common::ledger::Ledger::open_owned(
        &config.state_dir.join("ledger.sqlite"),
        owner(dir.path()),
    )
    .unwrap();
    let rows = ledger.records_for_actor("broker").unwrap();
    assert!(matches!(&rows.last().unwrap().data,
        Payload::Decision { detail: Some(detail), operation_digest: Some(_), .. }
        if detail == "overrun_pause_cleared"));
    assert!(
        Broker::open_owned(config, owner(dir.path()))
            .unwrap()
            .paused_tasks()
            .is_empty()
    );
}

#[test]
fn failed_reissue_blocks_old_tokens_and_retains_barrier_across_restart() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 100,
            tokens: 100,
            requests: 100,
        },
    );
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    let old = b.issue("workspace", "task", 60).unwrap();
    assert!(b.reissue_workspace("workspace").is_err()); // no restore barrier
    std::fs::create_dir(c.state_dir.join("tokens.new")).unwrap();
    let barrier = c.workspace_dir.join("workspace/broker-refresh-required");
    std::fs::create_dir_all(barrier.parent().unwrap()).unwrap();
    std::fs::write(&barrier, "pending").unwrap();
    assert!(b.reissue_workspace("workspace").is_err());
    assert!(barrier.exists());
    assert!(b.authenticate(&old).is_err());
    drop(b);
    std::fs::remove_dir(c.state_dir.join("tokens.new")).unwrap();
    let b = Broker::open_owned(c, owner(dir.path())).unwrap();
    assert!(barrier.exists());
    assert!(b.authenticate(&old).is_err());
}

#[test]
fn reissue_preserves_paused_and_multiple_tasks_and_longest_ttl() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 1000,
            tokens: 1000,
            requests: 100,
        },
    );
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    let old = b.issue("ws", "task", 600).unwrap();
    b.issue("ws", "task", 60).unwrap();
    let other = b.issue("ws", "other", 300).unwrap();
    let original: serde_json::Value =
        serde_json::from_slice(&std::fs::read(c.state_dir.join("tokens.json")).unwrap()).unwrap();
    let r = b.reserve(&old, "ws", "task", 10).unwrap();
    b.settle(&r, Some(25), false).unwrap();
    // Crash after durable overrun but before revoked-token persistence.
    std::fs::write(
        c.state_dir.join("tokens.json"),
        serde_json::to_vec(&original).unwrap(),
    )
    .unwrap();
    drop(b);
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    let pause = b.pause_epoch("task").unwrap();
    assert!(b.pause_epoch("other").is_err());
    std::fs::create_dir_all(c.workspace_dir.join("ws")).unwrap();
    std::fs::write(
        c.workspace_dir.join("ws/broker-refresh-required"),
        b"restore",
    )
    .unwrap();
    let replacements = b.reissue_workspace("ws").unwrap();
    assert_eq!(replacements.len(), 2);
    assert!(b.authenticate(&replacements["task"]).is_err());
    assert_eq!(b.pause_epoch("task").unwrap(), pause);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(c.state_dir.join("tokens.json")).unwrap()).unwrap();
    let expiry = |rows: &serde_json::Value| {
        rows.as_object()
            .unwrap()
            .values()
            .filter(|b| b["task"] == "task")
            .map(|b| b["expires"].as_u64().unwrap())
            .max()
            .unwrap()
    };
    assert_eq!(expiry(&saved), expiry(&original));
    std::fs::remove_file(c.workspace_dir.join("ws/broker-refresh-required")).unwrap();
    assert!(b.authenticate(&other).is_err());
    assert!(b.authenticate(&replacements["other"]).is_ok());
    approve_unpause(&mut b);
    assert!(b.authenticate(&old).is_err());
    assert!(b.authenticate(&replacements["task"]).is_ok());
    drop(b);
    let b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    assert!(b.authenticate(&replacements["task"]).is_ok());
    let ledger = veg_common::ledger::Ledger::open_owned(
        &c.state_dir.join("ledger.sqlite"),
        owner(dir.path()),
    )
    .unwrap();
    assert_eq!(ledger.records_for_actor("broker").unwrap().iter().filter(|r| matches!(&r.data, Payload::Decision {detail:Some(d), ..} if d == "workspace_token_rotated")).count(), 2);
}

#[test]
fn runner_scope_is_bounded_persistent_and_revocable() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let mut config = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 10_000_000,
            tokens: 10_000_000,
            requests: 1000,
        },
    );
    config.models = vec![veg_common::DEFAULT_MODEL.into(), "gpt-other".into()];
    let mut broker = Broker::open_owned(config.clone(), owner(dir.path())).unwrap();
    for (job, ttl) in [("ci-test", 0), ("ci-test", 1201), ("workspace", 60)] {
        assert!(broker.issue_runner(job, ttl).is_err());
    }
    let token = broker.issue_runner("ci-test", 1200).unwrap();
    assert!(broker.model_allowed(&token, veg_common::DEFAULT_MODEL));
    assert!(!broker.model_allowed(&token, "gpt-other"));
    assert!(!broker.model_allowed(&token, "unknown"));
    assert!(
        broker
            .reserve(&token, "ci-test", "ci-test", 1_000_001)
            .is_err()
    );
    let token2 = broker.issue_runner("ci-second", 60).unwrap();
    drop(broker);
    let mut broker = Broker::open_owned(config, owner(dir.path())).unwrap();
    assert!(!broker.model_allowed(&token2, "gpt-other"));
    assert!(broker.reserve(&token2, "ci-second", "ci-second", 1).is_ok());
    broker.invalidate_workspace("ci-second").unwrap();
    assert!(broker.authenticate(&token2).is_err());
    assert!(!broker.model_allowed(&token2, veg_common::DEFAULT_MODEL));
}

#[test]
fn runner_request_cap_and_restore_cannot_upgrade() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let mut config = Config::test(
        dir.path(),
        Limits {
            dollars_micros: 10_000_000,
            tokens: 10_000_000,
            requests: 1000,
        },
    );
    config.models.push(veg_common::DEFAULT_MODEL.into());
    let mut b = Broker::open_owned(config.clone(), owner(dir.path())).unwrap();
    let token = b.issue_runner("ci-cap", 1200).unwrap();
    for _ in 0..100 {
        let key = b.reserve(&token, "ci-cap", "ci-cap", 1).unwrap();
        b.settle(&key, Some(0), false).unwrap();
    }
    assert!(b.reserve(&token, "ci-cap", "ci-cap", 1).is_err());
    let token = b.issue_runner("ci-restore", 1200).unwrap();
    let workspace = config.workspace_dir.join("ci-restore");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(workspace.join("broker-refresh-required"), "").unwrap();
    assert!(b.reissue_workspace("ci-restore").unwrap().is_empty());
    assert!(b.authenticate(&token).is_err());
}
