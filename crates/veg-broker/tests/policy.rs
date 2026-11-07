#![allow(clippy::unwrap_used, clippy::many_single_char_names)]
#[path = "support/passkey.rs"]
mod passkey_fixture;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use veg_broker::{Broker, Config};
use veg_common::ledger::Payload;
fn owner(dir: &std::path::Path) -> (u32, u32) {
    let m = dir.metadata().unwrap();
    (m.uid(), m.gid())
}
#[test]
fn catalog_access_requires_an_explicit_grant_and_legacy_models_stay_exact() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let mut config = Config::test(dir.path());
    config.models.push(veg_common::CLAUDE_MODEL.into());
    let legacy = serde_json::to_value(&config).unwrap();
    assert!(legacy.get("catalog_providers").is_none());
    let legacy: Config = serde_json::from_value(legacy).unwrap();
    assert!(legacy.catalog_providers.is_empty());
    let mut broker = Broker::open_owned(legacy, owner(dir.path())).unwrap();
    let token = broker.issue("ws", "task", 60).unwrap();
    assert!(broker.model_allowed(&token, veg_common::CLAUDE_MODEL));
    assert!(!broker.model_allowed(&token, "claude-opus-4-7"));
    drop(broker);
    for providers in [vec!["xai"], vec!["claude", "claude"]] {
        config.catalog_providers = providers.into_iter().map(String::from).collect();
        assert!(config.validate_policy().is_err());
    }
    config.catalog_providers = vec!["claude".into()];
    config.models.push(veg_common::GROK_MODEL.into());
    let mut broker = Broker::open_owned(config, owner(dir.path())).unwrap();
    let token = broker.issue("ws", "task", 60).unwrap();
    assert!(broker.model_allowed(&token, "claude-opus-4-7"));
    assert!(!broker.model_allowed(&token, "gpt-unapproved"));
    assert!(broker.model_allowed(&token, veg_common::GROK_MODEL));
    assert!(!broker.model_allowed(&token, "grok-4.7-fast"));
    assert!(!broker.model_allowed(&token, "claude-Opus-4-7"));
}
#[test]
fn scope_expiry_revocation_and_restore_are_immediate() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(dir.path());
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    let t = b.issue("workspace", "task", 1).unwrap();
    assert!(b.begin_request(&t, "other", "task").is_err());
    assert!(b.begin_request(&t, "workspace", "other").is_err());
    std::thread::sleep(std::time::Duration::from_millis(1100));
    assert!(b.begin_request(&t, "workspace", "task").is_err());
    let t = b.issue("workspace", "task", 60).unwrap();
    let start = std::time::Instant::now();
    b.revoke(&t).unwrap();
    assert!(b.begin_request(&t, "workspace", "task").is_err());
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
    let t = b.issue("workspace", "task", 60).unwrap();
    std::fs::create_dir_all(c.workspace_dir.join("workspace")).unwrap();
    std::fs::write(
        c.workspace_dir.join("workspace/broker-refresh-required"),
        "refresh",
    )
    .unwrap();
    assert!(b.begin_request(&t, "workspace", "task").is_err());
    assert!(
        b.tenant(&t, br#"{"tool":"status","arguments":{}}"#)
            .is_err()
    );
    let replacements = b.reissue_workspace("workspace").unwrap();
    assert!(b.authenticate(&replacements["task"]).is_err());
    std::fs::remove_file(c.workspace_dir.join("workspace/broker-refresh-required")).unwrap();
    drop(b);
    let mut b = Broker::open_owned(c, owner(dir.path())).unwrap();
    assert!(b.begin_request(&t, "workspace", "task").is_err());
    let fresh = &replacements["task"];
    assert!(b.begin_request(fresh, "workspace", "task").is_ok());
}
#[test]
fn stale_temporary_files_dot_ids_expiry_pruning_and_nonsecret_revocation() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(dir.path());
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
    let c = Config::test(dir.path());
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
fn startup_rejects_unsafe_bridge_directory_and_oversized_capacity() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(dir.path());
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
    let config = Config::test(dir.path());
    let mut broker = Broker::open_owned(config.clone(), owner(dir.path())).unwrap();
    broker.issue("ws", "task", 60).unwrap();
    broker.pause_workspace("ws").unwrap();
    approve_unpause(&mut broker);
    let renewed = broker.issue("ws", "task", 60).unwrap();
    broker.pause_workspace("ws").unwrap();
    assert!(broker.authenticate(&renewed).is_err());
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
    let c = Config::test(dir.path());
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
fn runner_scope_is_bounded_persistent_and_revocable() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let mut config = Config::test(dir.path());
    config.models = vec![veg_common::DEFAULT_MODEL.into(), "gpt-other".into()];
    let mut broker = Broker::open_owned(config.clone(), owner(dir.path())).unwrap();
    for (job, ttl) in [("ci-test", 0), ("ci-test", 1201), ("workspace", 60)] {
        assert!(broker.issue_runner(job, ttl).is_err());
    }
    let token = broker.issue_runner("ci-test", 1200).unwrap();
    assert!(broker.model_allowed(&token, veg_common::DEFAULT_MODEL));
    assert!(!broker.model_allowed(&token, "gpt-other"));
    assert!(!broker.model_allowed(&token, "unknown"));
    assert!(broker.begin_request(&token, "ci-test", "ci-test").is_ok());
    let token2 = broker.issue_runner("ci-second", 60).unwrap();
    drop(broker);
    let mut broker = Broker::open_owned(config, owner(dir.path())).unwrap();
    assert!(!broker.model_allowed(&token2, "gpt-other"));
    assert!(
        broker
            .begin_request(&token2, "ci-second", "ci-second")
            .is_ok()
    );
    broker.invalidate_workspace("ci-second").unwrap();
    assert!(broker.authenticate(&token2).is_err());
    assert!(!broker.model_allowed(&token2, veg_common::DEFAULT_MODEL));
}

#[test]
fn reissue_preserves_paused_and_multiple_tasks_and_longest_ttl() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let c = Config::test(dir.path());
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    let old = b.issue("ws", "task", 600).unwrap();
    b.issue("ws", "task", 60).unwrap();
    let other = b.issue("ws", "other", 300).unwrap();
    let original: serde_json::Value =
        serde_json::from_slice(&std::fs::read(c.state_dir.join("tokens.json")).unwrap()).unwrap();
    b.pause_workspace("ws").unwrap();
    // Crash after durable update pause but before revoked-token persistence.
    std::fs::write(
        c.state_dir.join("tokens.json"),
        serde_json::to_vec(&original).unwrap(),
    )
    .unwrap();
    drop(b);
    let mut b = Broker::open_owned(c.clone(), owner(dir.path())).unwrap();
    let pause = b.pause_epoch("task").unwrap();
    assert!(b.pause_epoch("other").is_ok());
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
    assert!(b.authenticate(&replacements["other"]).is_err());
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
fn restore_never_reissues_a_runner_token() {
    let dir = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let mut config = Config::test(dir.path());
    config.models.push(veg_common::DEFAULT_MODEL.into());
    let mut b = Broker::open_owned(config.clone(), owner(dir.path())).unwrap();
    let token = b.issue_runner("ci-restore", 1200).unwrap();
    let workspace = config.workspace_dir.join("ci-restore");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(workspace.join("broker-refresh-required"), "").unwrap();
    assert!(b.reissue_workspace("ci-restore").unwrap().is_empty());
    assert!(b.authenticate(&token).is_err());
}
