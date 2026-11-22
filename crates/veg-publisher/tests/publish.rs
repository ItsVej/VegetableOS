#![allow(clippy::unwrap_used, clippy::too_many_lines)]
use veg_publisher::workflow_policy_file;
#[test]
fn workflow_permissions_fail_closed() {
    assert!(workflow_policy_file("on: [push, pull_request]\npermissions: {contents: read}\njobs:\n  test:\n    permissions: {contents: read}\n    steps: []\n", "test.yml", "owner/repo", "master").is_ok());
    for yaml in [
        "on: push\npermissions: write-all\njobs: {}",
        "on: push\njobs: {}",
        "on: push\npermissions: {id-token: write}\njobs: {}",
    ] {
        assert!(workflow_policy_file(yaml, "test.yml", "owner/repo", "master").is_err());
    }
}

use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};
use veg_common::ledger::{ApprovalState, Ledger, Payload, Trust};
use veg_publisher::{Binding, Config, ZERO};
fn git(path: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap().trim().into()
}
struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    c: Config,
    ledger: Ledger,
    server: Child,
    head: String,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}
impl Fixture {
    fn new() -> Self {
        let temp = tempfile::Builder::new()
            .prefix("publish-")
            .tempdir_in(if rustix::process::geteuid().is_root() {
                PathBuf::from("/run")
            } else {
                std::env::current_dir()
                    .unwrap()
                    .join("../../target")
                    .canonicalize()
                    .unwrap()
            })
            .unwrap();
        let root = temp.path().to_owned();
        let work = root.join("work");
        fs::create_dir(&work).unwrap();
        git(&work, &["init", "-b", "master"]);
        git(&work, &["config", "user.name", "Test"]);
        git(&work, &["config", "user.email", "test@example.invalid"]);
        fs::write(work.join("readme"), "base\n").unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-m", "base"]);
        let remote = root.join("repo.git");
        git(
            &root,
            &[
                "clone",
                "--no-hardlinks",
                "--bare",
                work.to_str().unwrap(),
                remote.to_str().unwrap(),
            ],
        );
        git(&remote, &["config", "http.receivepack", "true"]);
        let stage = root.join("stage.git");
        git(
            &root,
            &[
                "clone",
                "--no-hardlinks",
                "--bare",
                work.to_str().unwrap(),
                stage.to_str().unwrap(),
            ],
        );
        fs::write(work.join("readme"), "valid update\n").unwrap();
        git(&work, &["commit", "-am", "update"]);
        let head = git(&work, &["rev-parse", "HEAD"]);
        let key = root.join("key.pem");
        assert!(
            Command::new("openssl")
                .args(["genrsa", "-out"])
                .arg(&key)
                .arg("2048")
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success()
        );
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
        let server = Command::new("python3")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stub.py"))
            .arg(&root)
            .arg(&root)
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !root.join("port").exists() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        let port = fs::read_to_string(root.join("port")).unwrap();
        let path = root.join("ledger/events.sqlite");
        let m = fs::metadata(&root).unwrap();
        let ledger = Ledger::open_owned(&path, (m.uid(), m.gid())).unwrap();
        let c = Config {
            storage_device: None,
            node: "node".into(),
            task: "demo".into(),
            workspace: "ws-demo".into(),
            receive_deadline_secs: 600,
            repo: "owner/repo".into(),
            default_branch: "master".into(),
            staging: stage.clone(),
            publish_repo: root.join("publish.git"),
            receive_hooks: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../image/rootfs/usr/libexec/veg-publisher-hooks"),
            ledger: path,
            remote: format!("http://127.0.0.1:{port}/repo.git"),
            api_base: format!("http://127.0.0.1:{port}"),
            app_id: 1,
            installation_id: 2,
            key,
        };
        git(
            &root,
            &[
                "clone",
                "--no-hardlinks",
                "--bare",
                remote.to_str().unwrap(),
                c.publish_repo.to_str().unwrap(),
            ],
        );
        fs::write(stage.join("receive.lock"), "").unwrap();
        fs::set_permissions(
            stage.join("receive.lock"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        // Exercise the actual receive-pack Unix socket seam with a native guest push.
        let listener = std::os::unix::net::UnixListener::bind(root.join("receive.sock")).unwrap();
        let socket = root.join("receive.sock");
        let receiver = c.clone();
        let bridge = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let m = fs::metadata(receiver.ledger.parent().unwrap()).unwrap();
            let mut ledger = Ledger::open_owned(&receiver.ledger, (m.uid(), m.gid())).unwrap();
            veg_publisher::receive(&receiver, &mut ledger, stream).unwrap();
        });
        let url = format!(
            "ext::{} connect {}",
            env!("CARGO_BIN_EXE_veg-publisher"),
            socket.display()
        );
        git(
            &work,
            &[
                "-c",
                "protocol.ext.allow=always",
                "push",
                &url,
                "HEAD:refs/heads/agent/demo",
            ],
        );
        bridge.join().unwrap();
        Self {
            _temp: temp,
            root,
            c,
            ledger,
            server,
            head,
        }
    }
    fn binding(&self, branch: &str) -> Binding {
        let mut b = Binding {
            id: "binding-1".into(),
            repo: self.c.repo.clone(),
            branch: branch.into(),
            expected_head: ZERO.into(),
            new_head: self.head.clone(),
            payload_digest: String::new(),
        };
        b.payload_digest = b.digest(&self.c);
        b
    }
    fn publish(&mut self, b: &Binding) -> Result<(), String> {
        // Model the supervisor refreshing its trusted default, independently of import.
        let default = git(&self.c.staging, &["rev-parse", "master"]);
        git(
            &self.c.publish_repo,
            &["fetch", self.root.join("work").to_str().unwrap(), &default],
        );
        git(
            &self.c.publish_repo,
            &["update-ref", "refs/heads/master", &default],
        );
        veg_publisher::publish(&self.c, &mut self.ledger, b)
    }
    fn records(&self) -> Vec<veg_common::ledger::Record> {
        self.ledger
            .records_for_day(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs()
                    / 86400,
            )
            .unwrap()
    }
}
#[test]
fn it_publish_valid_and_replay() {
    let mut f = Fixture::new();
    let b = f.binding("agent/demo");
    f.publish(&b).unwrap();
    assert_eq!(
        git(
            &f.root.join("repo.git"),
            &["rev-parse", "refs/heads/agent/demo"]
        ),
        f.head
    );
    assert!(f.root.join("forwarded").exists());
    assert_eq!(
        fs::read_to_string(f.root.join("revoked")).unwrap(),
        "revoked\n"
    );
    let m = fs::metadata(&f.root).unwrap();
    f.ledger = Ledger::open_owned(&f.c.ledger, (m.uid(), m.gid())).unwrap();
    assert_eq!(f.publish(&b).unwrap_err(), "binding replayed");
    let data = serde_json::to_string(&f.records()).unwrap();
    assert!(!data.contains("synthetic_test_token"));
    assert!(
        !fs::read_to_string(f.c.staging.join("config"))
            .unwrap()
            .contains("synthetic_test_token")
    );
}
#[test]
fn it_publish_default_and_other_task_stay_pending() {
    let mut f = Fixture::new();
    for (i, branch) in ["master", "agent/other", "refs/tags/v1"]
        .into_iter()
        .enumerate()
    {
        let mut b = f.binding(branch);
        b.id = format!("binding-{i}");
        assert_eq!(f.publish(&b).unwrap_err(), "pending passkey approval");
    }
    assert_eq!(
        f.records()
            .iter()
            .filter(|r| matches!(
                r.data,
                Payload::Approval {
                    state: ApprovalState::Pending,
                    ..
                }
            ) && r.trust == Trust::Trusted)
            .count(),
        3
    );
    assert!(!f.root.join("forwarded").exists());
    assert!(!f.root.join("minted").exists());
}
#[test]
fn it_publish_wrong_sha_and_digest() {
    let mut f = Fixture::new();
    let mut b = f.binding("agent/demo");
    b.expected_head = "1".repeat(40);
    b.payload_digest = b.digest(&f.c);
    assert!(f.publish(&b).is_err());
    assert_eq!(f.publish(&b).unwrap_err(), "binding replayed");
    b.id = "binding-2".into();
    b.expected_head = ZERO.into();
    assert_eq!(f.publish(&b).unwrap_err(), "binding mismatch");
    assert!(!f.root.join("forwarded").exists());
}
#[test]
fn it_publish_workflow_diff_stays_pending() {
    let mut f = Fixture::new();
    let work = f.root.join("work");
    fs::create_dir_all(work.join(".github/workflows")).unwrap();
    fs::write(
        work.join(".github/workflows/evil.yml"),
        "permissions: write-all",
    )
    .unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "workflow"]);
    f.head = git(&work, &["rev-parse", "HEAD"]);
    git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
    let b = f.binding("agent/demo");
    assert_eq!(f.publish(&b).unwrap_err(), "pending passkey approval");
    assert!(!f.root.join("forwarded").exists());
}

#[test]
fn workflow_trigger_and_yaml_ambiguity_guards() {
    let safe = "on:\n  push:\n    branches: [master]\npermissions: {contents: write}\njobs:\n  release:\n    permissions: {contents: write}\n    steps: []\n";
    assert!(workflow_policy_file(safe, "test.yml", "owner/repo", "master").is_ok());
    for bad in [
        safe.replace("[master]", "['agent/**']"),
        safe.replace("branches: [master]", "branches-ignore: [master]"),
        safe.replace("on:", "on: push\non:"),
        safe.replace(
            "steps: []",
            "uses: owner/repo/.github/workflows/reuse.yml@main",
        ),
        safe.replace("steps: []", "steps:\n      - uses: actions/checkout@v4"),
        safe.replace("contents: write", "id-token: write"),
    ] {
        assert!(
            workflow_policy_file(&bad, "test.yml", "owner/repo", "master").is_err(),
            "{bad}"
        );
    }
}
#[test]
fn it_publish_deletion_and_force_stay_pending() {
    let mut f = Fixture::new();
    let mut b = f.binding("agent/demo");
    f.publish(&b).unwrap();
    b.id = "delete".into();
    b.expected_head = f.head.clone();
    b.new_head = ZERO.into();
    b.payload_digest = b.digest(&f.c);
    assert_eq!(f.publish(&b).unwrap_err(), "pending passkey approval");
    b.id = "force".into();
    b.new_head = git(&f.root.join("work"), &["rev-parse", "HEAD^"]);
    b.payload_digest = b.digest(&f.c);
    assert_eq!(f.publish(&b).unwrap_err(), "pending passkey approval");
}
#[test]
fn it_publish_refuses_unsafe_default_workflows() {
    let mut f = Fixture::new();
    let work = f.root.join("work");
    fs::create_dir_all(work.join(".github/workflows")).unwrap();
    fs::write(
        work.join(".github/workflows/unsafe.yml"),
        "on: push\njobs:\n  bad:\n    permissions: {contents: write}\n",
    )
    .unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "unsafe default"]);
    git(
        &work,
        &[
            "push",
            f.root.join("repo.git").to_str().unwrap(),
            "HEAD:master",
        ],
    );
    git(
        &f.c.staging,
        &[
            "fetch",
            f.root.join("repo.git").to_str().unwrap(),
            "master:master",
        ],
    );
    fs::write(work.join("readme"), "ordinary script change\n").unwrap();
    git(&work, &["commit", "-am", "ordinary"]);
    f.head = git(&work, &["rev-parse", "HEAD"]);
    git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
    let b = f.binding("agent/demo");
    assert_eq!(f.publish(&b).unwrap_err(), "default branch policy denied");
    assert!(!f.root.join("forwarded").exists());
}

#[test]
fn it_publish_action_reference_and_manifest_stay_pending() {
    let mut f = Fixture::new();
    let work = f.root.join("work");
    for (id, path, content) in [
        (
            "ref-change",
            "pipeline.yml",
            "steps:\n  - uses : owner/action@v2\n",
        ),
        (
            "manifest-change",
            "local/action.yml",
            "runs: {using: node24, main: index.js}\n",
        ),
    ] {
        let path = work.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-m", "action change"]);
        f.head = git(&work, &["rev-parse", "HEAD"]);
        git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
        let mut b = f.binding("agent/demo");
        b.id = id.into();
        assert_eq!(f.publish(&b).unwrap_err(), "pending passkey approval");
    }
    assert!(!f.root.join("forwarded").exists());
}
#[test]
fn it_publish_malformed_metadata_is_audited_without_raw_input() {
    let mut f = Fixture::new();
    let mut b = f.binding("agent/demo");
    b.repo = "bad\nrepository".into();
    b.payload_digest = b.digest(&f.c);
    assert_eq!(f.publish(&b).unwrap_err(), "invalid binding metadata");
    let records = f.records();
    assert!(records.iter().any(|r| matches!(
        r.data,
        Payload::Decision {
            rule: veg_common::ledger::RuleCode::InvalidRequest,
            ..
        }
    )));
    assert!(
        !serde_json::to_string(&records)
            .unwrap()
            .contains("bad\\nrepository")
    );
}

#[test]
fn workflow_review_and_privileged_triggers_and_checkout() {
    let base = "on: pull_request\njobs:\n  check:\n    permissions: {contents: read, issues: write}\n    steps: []\n";
    assert!(workflow_policy_file(base, "test.yml", "owner/repo", "master").is_ok());
    assert!(
        workflow_policy_file(
            &base.replace("contents: read", "contents: write"),
            "test.yml",
            "owner/repo",
            "master"
        )
        .is_err()
    );
    for trigger in [
        "\n  push:\n    tags: ['v*']",
        "\n  push:\n    branches: [master]",
    ] {
        assert!(
            workflow_policy_file(
                &base
                    .replace("pull_request", trigger)
                    .replace("contents: read", "contents: write"),
                "test.yml",
                "owner/repo",
                "master"
            )
            .is_ok()
        );
    }
    for action in ["actions/checkout", "Actions/Checkout", "other/CHECKOUT"] {
        let yaml = base.replace("steps: []", &format!("steps:\n      - uses: {action}@v4"));
        assert!(workflow_policy_file(&yaml, "test.yml", "owner/repo", "master").is_err());
        assert!(
            workflow_policy_file(
                &(yaml + "\n        with:\n          persist-credentials: false\n"),
                "test.yml",
                "owner/repo",
                "master"
            )
            .is_ok()
        );
    }
}

#[test]
fn it_publish_guarded_tree_shapes_and_rename_without_tokens() {
    for shape in ["rename", "symlink", "gitlink", "root-symlink"] {
        let mut f = Fixture::new();
        let work = f.root.join("work");
        fs::create_dir_all(work.join(".github/workflows")).unwrap();
        match shape {
            "rename" => {
                git(&work, &["mv", "readme", ".github/workflows/renamed.yml"]);
            }
            "symlink" => {
                std::os::unix::fs::symlink("../../readme", work.join(".github/workflows/link.yml"))
                    .unwrap();
            }
            "root-symlink" => {
                fs::remove_dir_all(work.join(".github")).unwrap();
                std::os::unix::fs::symlink("ci", work.join(".github")).unwrap();
            }
            _ => {
                fs::create_dir_all(work.join(".github/submodule")).unwrap();
                git(
                    &work,
                    &[
                        "update-index",
                        "--add",
                        "--cacheinfo",
                        &format!("160000,{},.github/submodule", f.head),
                    ],
                );
            }
        }
        if shape != "gitlink" {
            git(&work, &["add", "."]);
        }
        git(&work, &["commit", "-m", shape]);
        f.head = git(&work, &["rev-parse", "HEAD"]);
        git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
        let b = f.binding("agent/demo");
        assert_eq!(
            f.publish(&b).unwrap_err(),
            "pending passkey approval",
            "{shape}"
        );
        assert!(!f.root.join("minted").exists());
        assert_eq!(
            f.records()
                .iter()
                .filter(
                    |r| matches!(&r.data, Payload::Decision { request, .. } if request == &b.id)
                )
                .count(),
            1
        );
    }
}

#[test]
fn it_publish_existing_unsafe_branch_and_default() {
    for unsafe_default in [false, true] {
        let mut f = Fixture::new();
        let work = f.root.join("work");
        fs::create_dir_all(work.join(".github/workflows")).unwrap();
        fs::write(
            work.join(".github/workflows/unsafe.yml"),
            "on: push\njobs:\n  x:\n    permissions: {contents: write}\n",
        )
        .unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-m", "unsafe"]);
        let old = git(&work, &["rev-parse", "HEAD"]);
        git(
            &work,
            &[
                "push",
                f.root.join("repo.git").to_str().unwrap(),
                "HEAD:agent/demo",
            ],
        );
        if unsafe_default {
            git(
                &work,
                &[
                    "push",
                    f.root.join("repo.git").to_str().unwrap(),
                    "HEAD:master",
                ],
            );
            git(
                &f.c.staging,
                &["fetch", work.to_str().unwrap(), "master:master"],
            );
        }
        fs::write(work.join("readme"), "ordinary\n").unwrap();
        git(&work, &["commit", "-am", "ordinary"]);
        f.head = git(&work, &["rev-parse", "HEAD"]);
        git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
        let mut b = f.binding("agent/demo");
        b.expected_head = old;
        b.payload_digest = b.digest(&f.c);
        assert_eq!(
            f.publish(&b).unwrap_err(),
            if unsafe_default {
                "default branch policy denied"
            } else {
                "workflow grants unsafe or unknown permissions"
            }
        );
        assert!(!f.root.join("minted").exists());
    }
}

#[test]
fn it_publish_large_compressible_push_and_bounded_blob() {
    let mut f = Fixture::new();
    let work = f.root.join("work");
    fs::write(
        work.join("large.txt"),
        "ordinary repeated line\n".repeat(500_000),
    )
    .unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "compressible"]);
    f.head = git(&work, &["rev-parse", "HEAD"]);
    git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
    let b = f.binding("agent/demo");
    f.publish(&b).unwrap();
    // Oversized workflow already present on both inspected trees must hit blob cap.
    fs::create_dir_all(work.join(".github/workflows")).unwrap();
    fs::write(
        work.join(".github/workflows/large.yml"),
        "# repeated comment\n".repeat(100_000),
    )
    .unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "large workflow"]);
    let old = git(&work, &["rev-parse", "HEAD"]);
    git(
        &work,
        &[
            "push",
            f.root.join("repo.git").to_str().unwrap(),
            "HEAD:agent/demo",
        ],
    );
    fs::write(work.join("readme"), "another update").unwrap();
    git(&work, &["commit", "-am", "next"]);
    f.head = git(&work, &["rev-parse", "HEAD"]);
    git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
    let mut b = f.binding("agent/demo");
    b.id = "large-blob".into();
    b.expected_head = old;
    b.payload_digest = b.digest(&f.c);
    assert_eq!(f.publish(&b).unwrap_err(), "pending passkey approval");
    assert_eq!(
        fs::read_to_string(f.root.join("minted")).unwrap(),
        "minted\n"
    );
}

#[test]
fn receive_deadline_cuts_slow_drip() {
    use std::{
        io::{Read, Write},
        time::{Duration, Instant},
    };
    let mut f = Fixture::new();
    f.c.receive_deadline_secs = 1;
    let (server, mut client) = std::os::unix::net::UnixStream::pair().unwrap();
    let drip = std::thread::spawn(move || {
        let mut bytes = [0; 4096];
        let _ = client.read(&mut bytes);
        for byte in b"0000" {
            if client.write_all(&[*byte]).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    });
    let start = Instant::now();
    assert!(veg_publisher::receive(&f.c, &mut f.ledger, server).is_err());
    assert!(start.elapsed() < Duration::from_secs(3));
    drip.join().unwrap();
}

#[test]
fn real_listener_survives_repo_and_ledger_contention() {
    use std::{
        io::{Read, Write},
        time::Duration,
    };
    let f = Fixture::new();
    let socket = f.root.join("listener.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();

    let c = f.c.clone();
    let repo_lock = veg_publisher::receive_lock(&c).unwrap();
    let ledger_lock = veg_publisher::lock(&c).unwrap();
    std::thread::spawn(move || {
        let m = fs::metadata(c.ledger.parent().unwrap()).unwrap();
        let mut ledger = Ledger::open_owned(&c.ledger, (m.uid(), m.gid())).unwrap();
        veg_publisher::serve(&c, &mut ledger, &listener);
    });
    let mut client = std::os::unix::net::UnixStream::connect(&socket).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    drop(repo_lock);
    let mut buf = [0; 4096];
    assert!(client.read(&mut buf).unwrap() > 0);
    client.write_all(b"0000").unwrap();
    drop(client);
    drop(ledger_lock);
    let mut client = std::os::unix::net::UnixStream::connect(&socket).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    assert!(client.read(&mut buf).unwrap() > 0);
    client.write_all(b"0000").unwrap();
}

#[test]
fn production_files_and_destination_are_checked() {
    let f = Fixture::new();
    assert!(veg_publisher::private_file(&f.c.key).is_err()); // non-root fixture / writable ancestry
    let symlink = f.root.join("key-link");
    std::os::unix::fs::symlink(&f.c.key, &symlink).unwrap();
    assert!(veg_publisher::private_file(&symlink).is_err());
    let hardlink = f.root.join("key-hardlink");
    fs::hard_link(&f.c.key, &hardlink).unwrap();
    assert!(veg_publisher::private_file(&f.c.key).is_err());
    fs::remove_file(hardlink).unwrap();
    fs::set_permissions(&f.c.key, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(veg_publisher::private_file(&f.c.key).is_err());
    let mut c = f.c.clone();
    c.remote = "https://github.com/owner/repo.git".into();
    c.api_base = "https://api.github.com".into();
    assert!(veg_publisher::production_destination(&c).is_ok());
    for url in [
        "http://api.github.com",
        "https://api.github.com.evil",
        "https://api.github.com/redirect",
    ] {
        c.api_base = url.into();
        assert!(veg_publisher::production_destination(&c).is_err());
    }
    c.api_base = "https://api.github.com".into();
    c.remote = "https://github.com/other/repo.git".into();
    assert!(veg_publisher::production_destination(&c).is_err());
}

#[test]
fn it_publish_refuses_default_tree_links_even_without_diff() {
    for shape in ["root-symlink", "nested-symlink", "gitlink"] {
        let mut f = Fixture::new();
        let work = f.root.join("work");
        match shape {
            "root-symlink" => {
                std::os::unix::fs::symlink("readme", work.join(".github")).unwrap();
                git(&work, &["add", "."]);
            }
            "nested-symlink" => {
                fs::create_dir(work.join(".github")).unwrap();
                std::os::unix::fs::symlink("../readme", work.join(".github/link")).unwrap();
                git(&work, &["add", "."]);
            }
            _ => {
                git(
                    &work,
                    &[
                        "update-index",
                        "--add",
                        "--cacheinfo",
                        &format!("160000,{},.github/module", f.head),
                    ],
                );
            }
        }
        git(&work, &["commit", "-m", "link on default"]);
        git(
            &work,
            &[
                "push",
                f.root.join("repo.git").to_str().unwrap(),
                "HEAD:master",
            ],
        );
        git(
            &f.c.staging,
            &["fetch", work.to_str().unwrap(), "master:master"],
        );
        fs::write(work.join("readme"), "ordinary update").unwrap();
        git(&work, &["commit", "-am", "ordinary"]);
        f.head = git(&work, &["rev-parse", "HEAD"]);
        git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
        let b = f.binding("agent/demo");
        assert_eq!(
            f.publish(&b).unwrap_err(),
            "default branch policy denied",
            "{shape}"
        );
        assert!(!f.root.join("minted").exists());
    }
}

#[test]
fn failed_remote_cas_revokes_token_and_replay_survives_reopen() {
    let mut f = Fixture::new();
    let work = f.root.join("work");
    git(
        &work,
        &[
            "push",
            f.root.join("repo.git").to_str().unwrap(),
            "HEAD:agent/demo",
        ],
    );
    let b = f.binding("agent/demo"); // expected ZERO, but remote exists
    assert_eq!(f.publish(&b).unwrap_err(), "expected head mismatch");
    assert_eq!(
        fs::read_to_string(f.root.join("revoked")).unwrap(),
        "revoked\n"
    );
    let m = fs::metadata(&f.root).unwrap();
    f.ledger = Ledger::open_owned(&f.c.ledger, (m.uid(), m.gid())).unwrap();
    assert_eq!(f.publish(&b).unwrap_err(), "binding replayed");
    assert_eq!(
        fs::read_to_string(f.root.join("minted")).unwrap(),
        "minted\n"
    );
    assert_eq!(
        f.records()
            .iter()
            .filter(|r| matches!(&r.data, Payload::Decision { request, .. } if request == &b.id))
            .count(),
        1
    );
    assert!(f.records().iter().any(|r| matches!(&r.data, Payload::PublishBinding { new_head: Some(head), request: Some(id), .. } if head == &b.new_head && id == &b.id)));
}

#[test]
fn receive_rejects_replace_and_default_refs() {
    for target in [
        "refs/heads/master",
        "refs/replace/1111111111111111111111111111111111111111",
        "refs/heads/agent/other",
    ] {
        let f = Fixture::new();
        let before = git(&f.c.staging, &["rev-parse", "master"]);
        let socket = f.root.join("reject.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let c = f.c.clone();
        let bridge = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let m = fs::metadata(c.ledger.parent().unwrap()).unwrap();
            let mut ledger = Ledger::open_owned(&c.ledger, (m.uid(), m.gid())).unwrap();
            let _ = veg_publisher::receive(&c, &mut ledger, stream);
        });
        let status = Command::new("git")
            .arg("-C")
            .arg(f.root.join("work"))
            .args([
                "-c",
                "protocol.ext.allow=always",
                "push",
                &format!(
                    "ext::{} connect {}",
                    env!("CARGO_BIN_EXE_veg-publisher"),
                    socket.display()
                ),
                &format!("HEAD:{target}"),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(!status.success(), "{target}");
        bridge.join().unwrap();
        assert_eq!(git(&f.c.staging, &["rev-parse", "master"]), before);
    }
}

#[test]
fn hostile_staging_config_and_alternates_do_not_affect_publication() {
    let mut f = Fixture::new();
    let b = f.binding("agent/demo");
    git(
        &f.c.staging,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "tag",
            "-a",
            "injected",
            &f.head,
            "-m",
            "must not follow",
        ],
    );
    let marker = f.root.join("executed");
    let command = format!("!touch {}", marker.display());
    for (key, value) in [
        ("url.https://evil.invalid/.insteadOf", "http://127.0.0.1:"),
        ("http.proxy", "http://127.0.0.1:1"),
        ("credential.helper", &command),
        ("core.askPass", &command),
        ("push.followTags", "true"),
    ] {
        git(&f.c.staging, &["config", key, value]);
    }
    fs::write(
        f.c.staging.join("objects/info/alternates"),
        "/nonexistent/hostile\n",
    )
    .unwrap();
    // The supervisor already has its default; publish never reads staging config/refs.
    veg_publisher::publish(&f.c, &mut f.ledger, &b).unwrap();
    assert!(!marker.exists());
    assert_eq!(
        git(&f.root.join("repo.git"), &["rev-parse", "agent/demo"]),
        f.head
    );
    assert!(git(&f.root.join("repo.git"), &["tag", "--list"]).is_empty());
}

#[test]
fn receive_lock_refuses_missing_symlink_and_fifo() {
    let f = Fixture::new();
    let path = f.c.staging.join("receive.lock");
    fs::remove_file(&path).unwrap();
    assert!(veg_publisher::receive_lock(&f.c).is_err());
    assert!(!path.exists());
    std::os::unix::fs::symlink(f.root.join("readme"), &path).unwrap();
    assert!(veg_publisher::receive_lock(&f.c).is_err());
    fs::remove_file(&path).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    assert!(veg_publisher::receive_lock(&f.c).is_err());
}

#[test]
fn local_composite_actions_are_refused() {
    for action in ["./.github/actions/nested", "./elsewhere"] {
        let source = format!(
            "on: pull_request\njobs:\n  test:\n    permissions: {{contents: read}}\n    steps:\n      - uses: {action}\n"
        );
        assert_eq!(
            workflow_policy_file(&source, "test.yml", "owner/repo", "master").unwrap_err(),
            "local actions cannot be audited"
        );
    }
}

#[test]
fn publish_binding_request_has_decision_identifier_grammar() {
    for request in [
        "",
        "bad request",
        "../bad",
        &"x".repeat(129),
        "valid-ID_1.2",
    ] {
        let binding = Payload::PublishBinding {
            task: "demo".into(),
            repo: "owner/repo".into(),
            branch: "agent/demo".into(),
            expected_head_sha: ZERO.into(),
            new_head: Some("a".repeat(40)),
            request: Some(request.into()),
            payload_digest: "a".repeat(64),
        };
        assert_eq!(
            binding.validate(Trust::Trusted).is_ok(),
            request == "valid-ID_1.2"
        );
    }
}

#[test]
#[ignore = "requires root"]
fn production_split_service_staging_root_publication() {
    assert!(rustix::process::geteuid().is_root());
    let mut f = Fixture::new();
    let b = f.binding("agent/demo");
    fs::write(
        f.c.publish_repo.join("config"),
        "[core]\n\tbare = true\n\trepositoryformatversion = 0\n",
    )
    .unwrap();
    veg_publisher::publication_repository(&f.c.publish_repo).unwrap();
    fs::write(f.c.staging.join("config"), "[include]\npath = /nonexistent/receiver-owned-config\n[http]\nproxy = http://127.0.0.1:1\n").unwrap();
    assert!(
        Command::new("chown")
            .args(["-R", "65534:65534"])
            .arg(&f.c.staging)
            .status()
            .unwrap()
            .success()
    );
    fs::set_permissions(&f.c.staging, fs::Permissions::from_mode(0o700)).unwrap();
    veg_publisher::publish(&f.c, &mut f.ledger, &b).unwrap();
    assert_eq!(fs::metadata(&f.c.staging).unwrap().uid(), 65534);
    assert_eq!(fs::metadata(&f.c.publish_repo).unwrap().uid(), 0);
    assert_eq!(
        git(&f.root.join("repo.git"), &["rev-parse", "agent/demo"]),
        f.head
    );
}

#[test]
fn default_size_limit_is_refusal_not_pending() {
    let mut f = Fixture::new();
    let work = f.root.join("work");
    fs::create_dir_all(work.join(".github/workflows")).unwrap();
    fs::write(
        work.join(".github/workflows/huge.yml"),
        "# padding\n".repeat(150_000),
    )
    .unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "oversized default workflow"]);
    git(
        &f.c.staging,
        &["fetch", work.to_str().unwrap(), "master:master"],
    );
    fs::write(work.join("readme"), "ordinary change").unwrap();
    git(&work, &["commit", "-am", "ordinary"]);
    f.head = git(&work, &["rev-parse", "HEAD"]);
    git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
    let b = f.binding("agent/demo");
    assert_eq!(f.publish(&b).unwrap_err(), "default branch policy denied");
    assert!(
        !f.records()
            .iter()
            .any(|r| matches!(r.data, Payload::Approval { .. }))
    );
    assert!(f.records().iter().any(|r| matches!(
        r.data,
        Payload::Decision {
            rule: veg_common::ledger::RuleCode::PolicyDenied,
            ..
        }
    )));
    assert!(!f.root.join("minted").exists());
}

#[test]
fn injected_replace_ref_cannot_hide_workflow_diff() {
    let mut f = Fixture::new();
    let harmless = f.head.clone();
    let work = f.root.join("work");
    fs::create_dir_all(work.join(".github/workflows")).unwrap();
    fs::write(
        work.join(".github/workflows/injected.yml"),
        "on: push\njobs: {}\n",
    )
    .unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "unsafe"]);
    f.head = git(&work, &["rev-parse", "HEAD"]);
    git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
    git(
        &f.c.staging,
        &["update-ref", &format!("refs/replace/{}", f.head), &harmless],
    );
    let b = f.binding("agent/demo");
    assert_eq!(f.publish(&b).unwrap_err(), "pending passkey approval");
    assert!(!f.root.join("minted").exists());
    // The explicit root-owned hook remains a second check independent of hideRefs.
    for reference in [
        "refs/heads/master",
        "refs/replace/1111111111111111111111111111111111111111",
    ] {
        assert!(
            !Command::new(f.c.receive_hooks.join("update"))
                .env("VEG_PUBLISH_REF", "refs/heads/agent/demo")
                .args([reference, ZERO, &f.head])
                .status()
                .unwrap()
                .success()
        );
    }
}

#[test]
fn receiver_unit_isolates_instances() {
    let unit = include_str!("../../../image/systemd/veg-publisher@.service");
    for setting in [
        "DynamicUser=yes",
        "User=veg-publisher-%i",
        "ProtectProc=invisible",
        "StateDirectory=vegetableos-publisher-%i",
        "StateDirectoryMode=0700",
        "ReadWritePaths=/var/lib/vegetableos-publisher-%i",
    ] {
        assert!(unit.lines().any(|line| line == setting), "{setting}");
    }
    assert!(!unit.lines().any(|line| line == "User=veg-publisher"));
}

#[test]
fn push_error_reconciles_landed_or_unknown_outcome() {
    for unknown in [false, true] {
        let mut f = Fixture::new();
        fs::write(f.root.join("lose-push-response"), "").unwrap();
        if unknown {
            fs::write(f.root.join("unknown-outcome"), "").unwrap();
        }
        let b = f.binding("agent/demo");
        let result = f.publish(&b);
        if unknown {
            assert_eq!(result.unwrap_err(), "publish outcome unknown");
        } else {
            result.unwrap();
        }
        assert_eq!(
            git(&f.root.join("repo.git"), &["rev-parse", "agent/demo"]),
            f.head
        );
        let detail = if unknown {
            "outcome_unknown"
        } else {
            "published"
        };
        assert!(
            f.records().iter().any(
                |r| matches!(&r.data, Payload::Decision { detail: Some(d), .. } if d == detail)
            )
        );
        assert!(f.root.join("revoked").exists());
    }
}

#[test]
fn dispatch_requires_review_permissions_and_current_ci_passes() {
    let source = "on: workflow_dispatch\njobs:\n  check:\n    permissions: {contents: read, issues: write}\n    steps: []\n";
    assert!(workflow_policy_file(source, "test.yml", "owner/repo", "master").is_ok());
    assert!(
        workflow_policy_file(
            &source.replace("contents: read", "contents: write"),
            "test.yml",
            "owner/repo",
            "master"
        )
        .is_err()
    );
    assert!(
        workflow_policy_file(
            &source
                .replace(
                    "on: workflow_dispatch",
                    "on:\n  push:\n    branches: [master]\n  workflow_dispatch:"
                )
                .replace("contents: read", "contents: write"),
            "test.yml",
            "owner/repo",
            "master"
        )
        .is_err()
    );
    assert!(
        workflow_policy_file(
            include_str!("../../../.github/workflows/ci.yml"),
            "ci.yml",
            "ItsVej/VegetableOS",
            "master"
        )
        .is_ok()
    );
}

#[test]
fn receiver_workspace_fits_portable_systemd_user_names() {
    for good in ["a", "ws-01", &"a".repeat(17)] {
        veg_publisher::receiver_workspace(good).unwrap();
        assert!(format!("veg-publisher-{good}").len() <= 31);
    }
    for bad in [
        "",
        "a.b",
        "a_b",
        "-bad",
        "bad-",
        "A",
        &"a".repeat(18),
        &"a".repeat(63),
    ] {
        assert!(veg_publisher::receiver_workspace(bad).is_err());
    }
}

#[test]
fn dynamic_user_ledger_uses_real_namespace_path_and_rejects_symlinks() {
    // Reuse the fixture's secure ancestor layout, including on headless CI.
    let parent = if rustix::process::geteuid().is_root() {
        PathBuf::from("/run")
    } else {
        std::env::current_dir()
            .unwrap()
            .join("../../target")
            .canonicalize()
            .unwrap()
    };
    let temp = tempfile::tempdir_in(parent).unwrap();
    let root = temp.path();
    fs::create_dir_all(root.join("var/lib/private/vegetableos-publisher-ws")).unwrap();
    std::os::unix::fs::symlink(
        "private/vegetableos-publisher-ws",
        root.join("var/lib/vegetableos-publisher-ws"),
    )
    .unwrap();
    let owner = fs::metadata(root).unwrap();
    let owner = (owner.uid(), owner.gid());
    let real = root.join("var/lib/private/vegetableos-publisher-ws/ledger/events.sqlite");
    Ledger::open_owned(&real, owner).unwrap();
    assert!(
        Ledger::open_owned(
            &root.join("var/lib/vegetableos-publisher-ws/ledger/events.sqlite"),
            owner
        )
        .is_err()
    );
    std::os::unix::fs::symlink(root.join("var/lib/private"), root.join("other")).unwrap();
    assert!(
        Ledger::open_owned(
            &root.join("other/vegetableos-publisher-ws/ledger/events.sqlite"),
            owner
        )
        .is_err()
    );
}

#[test]
fn root_import_refuses_malformed_objects_and_cleans_stale_snapshot() {
    let mut f = Fixture::new();
    let scratch = f.c.publish_repo.with_extension("import");
    fs::create_dir(&scratch).unwrap();
    fs::write(scratch.join("stale"), "interrupted import").unwrap();
    let bad = f.root.join("bad-commit");
    fs::write(&bad, "not a commit\n").unwrap();
    f.head = git(
        &f.c.staging,
        &[
            "hash-object",
            "--literally",
            "-w",
            "-t",
            "commit",
            bad.to_str().unwrap(),
        ],
    );
    let b = f.binding("agent/demo");
    assert!(f.publish(&b).is_err());
    assert!(!f.root.join("minted").exists());
    assert!(!scratch.join("stale").exists());
    assert_eq!(fs::read_dir(&scratch).unwrap().count(), 0);
}

#[test]
fn it_publish_pending_requires_authorization_and_preserves_replay() {
    let mut f = Fixture::new();
    let b = f.binding("agent/other");
    assert_eq!(f.publish(&b).unwrap_err(), "pending passkey approval");
    let mut retry = b.clone();
    retry.id = "approved-retry".into();
    let mut wrong = retry.clone();
    wrong.branch = "agent/wrong".into();
    wrong.payload_digest = wrong.digest(&f.c);
    assert!(veg_publisher::require_pending(&f.c, &f.ledger, &wrong).is_err());
    assert!(
        veg_publisher::publish_authorized(&f.c, &mut f.ledger, &retry, || Err(
            "invalid assertion".into()
        ))
        .is_err()
    );
    assert!(!f.root.join("forwarded").exists());
    retry.id = "approved-final".into();
    veg_publisher::publish_authorized(&f.c, &mut f.ledger, &retry, || Ok(())).unwrap();
    assert!(f.root.join("forwarded").exists());
    assert_eq!(
        veg_publisher::publish_authorized(&f.c, &mut f.ledger, &retry, || panic!(
            "replay must not verify"
        ))
        .unwrap_err(),
        "binding replayed"
    );
}

#[test]
fn it_publish_approved_workflow_tag_and_deletion() {
    for case in ["workflow", "tag", "delete"] {
        let mut f = Fixture::new();
        let mut b = f.binding(if case == "tag" {
            "refs/tags/reviewed"
        } else {
            "agent/demo"
        });
        if case == "workflow" {
            let work = f.root.join("work");
            fs::create_dir_all(work.join(".github/workflows")).unwrap();
            fs::write(
                work.join(".github/workflows/safe.yml"),
                "on: pull_request\njobs:\n  test:\n    permissions: {contents: read}\n    steps: []\n",
            )
            .unwrap();
            git(&work, &["add", "."]);
            git(&work, &["commit", "-m", "workflow"]);
            f.head = git(&work, &["rev-parse", "HEAD"]);
            git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
            b.new_head = f.head.clone();
        } else if case == "delete" {
            f.publish(&b).unwrap();
            b.id = "deletion-pending".into();
            b.expected_head = f.head.clone();
            b.new_head = ZERO.into();
        }
        b.payload_digest = b.digest(&f.c);
        assert_eq!(f.publish(&b).unwrap_err(), "pending passkey approval");
        b.id = "owner-approved".into();
        veg_publisher::publish_authorized(&f.c, &mut f.ledger, &b, || Ok(())).unwrap();
        let reference = if case == "tag" {
            "refs/tags/reviewed"
        } else {
            "refs/heads/agent/demo"
        };
        let refs = git(
            &f.root.join("repo.git"),
            &["for-each-ref", "--format=%(objectname)", reference],
        );
        assert_eq!(refs, if case == "delete" { "" } else { &f.head });
    }
}

#[test]
fn it_publish_untrusted_or_expired_pending_cannot_authorize() {
    let mut f = Fixture::new();
    let b = f.binding("agent/other");
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for (trust, expiry) in [(Trust::Untrusted, time + 600), (Trust::Trusted, time)] {
        f.ledger
            .append(
                &f.c.node,
                "publisher",
                trust,
                Payload::Approval {
                    task: f.c.task.clone(),
                    operation: veg_common::ledger::OperationKind::Publish,
                    expires_utc: expiry,
                    operation_digest: b.digest(&f.c),
                    state: ApprovalState::Pending,
                },
                None,
            )
            .unwrap();
        assert!(veg_publisher::require_pending(&f.c, &f.ledger, &b).is_err());
    }
    assert!(!f.root.join("forwarded").exists());
}

#[test]
fn committed_workflows_pass_real_tree_and_guest_escalations_fail() {
    for mutation in ["ordinary", "contents", "packages", "new"] {
        let mut f = Fixture::new();
        f.c.repo = "itsvej/vegetableos".into();
        let work = f.root.join("work");
        fs::create_dir_all(work.join(".github/workflows")).unwrap();
        for (name, source) in [
            ("ci.yml", include_str!("../../../.github/workflows/ci.yml")),
            (
                "release.yml",
                include_str!("../../../.github/workflows/release.yml"),
            ),
            (
                "review.yml",
                include_str!("../../../deploy/garm/review.yml"),
            ),
            (
                "image.yml",
                include_str!("../../../.github/workflows/image.yml"),
            ),
        ] {
            workflow_policy_file(source, name, "ItsVej/VegetableOS", "master").unwrap();
            fs::write(work.join(".github/workflows").join(name), source).unwrap();
        }
        git(&work, &["add", "."]);
        git(&work, &["commit", "-m", "committed workflows"]);
        for repo in [&f.c.staging, &f.c.publish_repo, &f.root.join("repo.git")] {
            git(repo, &["fetch", work.to_str().unwrap(), "master:master"]);
        }
        if mutation == "ordinary" {
            fs::write(work.join("readme"), "ordinary with valid default workflows").unwrap();
        } else {
            let source = include_str!("../../../deploy/garm/review.yml");
            let changed = match mutation {
                "contents" => source.replace("contents: read", "contents: write"),
                "packages" => {
                    source.replace("contents: read", "contents: read\n      packages: write")
                }
                _ => source.to_owned(),
            };
            let name = if mutation == "new" {
                "new.yml"
            } else {
                "review.yml"
            };
            assert!(workflow_policy_file(&changed, name, "ItsVej/VegetableOS", "master").is_err());
            fs::write(work.join(".github/workflows").join(name), changed).unwrap();
        }
        git(&work, &["add", "."]);
        git(&work, &["commit", "-m", "guest change"]);
        f.head = git(&work, &["rev-parse", "HEAD"]);
        git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
        let mut b = f.binding("agent/demo");
        if mutation == "ordinary" {
            f.publish(&b).unwrap();
        } else {
            assert_eq!(f.publish(&b).unwrap_err(), "pending passkey approval");
            b.id = "approved-escalation".into();
            assert_eq!(
                veg_publisher::publish_authorized(&f.c, &mut f.ledger, &b, || Ok(())).unwrap_err(),
                "workflow grants unsafe or unknown permissions"
            );
            assert!(!f.root.join("minted").exists());
        }
    }
}

#[test]
fn opencode_project_configuration_requires_passkey() {
    for path in [
        ".opencode/plugins/evil.ts",
        "opencode.json",
        "nested/opencode.jsonc",
        ".agents/skills/evil/SKILL.md",
        ".claude/agents/evil.md",
        "nested/AGENTS.md",
        "CLAUDE.md",
        "CONTEXT.md",
        "policy/workflows.json",
    ] {
        let mut f = Fixture::new();
        let work = f.root.join("work");
        let file = work.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "guest configuration").unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-m", "guest config"]);
        f.head = git(&work, &["rev-parse", "HEAD"]);
        git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
        let b = f.binding("agent/demo");
        assert_eq!(
            f.publish(&b).unwrap_err(),
            "pending passkey approval",
            "{path}"
        );
        assert!(!f.root.join("minted").exists());
    }
}

#[test]
fn review_workflow_uses_broker_default_model() {
    let workflow: serde_json::Value =
        serde_saphyr::from_str(include_str!("../../../deploy/garm/review.yml")).unwrap();
    assert_eq!(
        workflow["jobs"]["review"]["env"]["REVIEW_MODEL"],
        veg_common::DEFAULT_MODEL
    );
}

#[test]
fn shared_policy_rejects_unavailable_job_contexts() {
    let source = include_str!("../../../deploy/garm/review.yml");
    for context in ["runner", "env", "steps", "job", "unknown"] {
        let changed = source.replace(
            "REVIEW_MODEL: gpt-6.1-sol",
            &format!("REVIEW_MODEL: ${{{{ {context}.value }}}}"),
        );
        assert_eq!(
            workflow_policy_file(&changed, "review.yml", "ItsVej/VegetableOS", "master")
                .unwrap_err(),
            "forbidden job context"
        );
    }
    for (filename, source) in [
        (
            "review.yml",
            include_str!("../../../deploy/garm/review.yml"),
        ),
        (
            "image.yml",
            include_str!("../../../.github/workflows/image.yml"),
        ),
        ("ci.yml", include_str!("../../../.github/workflows/ci.yml")),
    ] {
        workflow_policy_file(source, filename, "ItsVej/VegetableOS", "master").unwrap();
    }
}

#[test]
fn other_repository_default_workflows_use_conservative_syntax_policy() {
    for (filename, permission, runner, expected_error) in [
        ("test.yml", "contents: read", "ubuntu-latest", None),
        (
            "test.yml",
            "packages: write",
            "ubuntu-latest",
            Some("workflow grants unsafe or unknown permissions"),
        ),
        ("ci.yml", "contents: read", "ubuntu-latest", None),
        (
            "ci.yml",
            "packages: write",
            "ubuntu-latest",
            Some("workflow grants unsafe or unknown permissions"),
        ),
        (
            "image.yml",
            "packages: write",
            "ubuntu-latest",
            Some("workflow grants unsafe or unknown permissions"),
        ),
        // Other repositories keep hosted runners, matrices and pinned images as on master.
        ("test.yml", "contents: write", "macos-latest", None),
        ("test.yml", "contents: read", "ubuntu-24.04", None),
        ("test.yml", "contents: write", "[windows-latest]", None),
        ("test.yml", "contents: read", "'${{ matrix.os }}'", None),
        // Fleet or unresolved labels may only carry row 17's read + PR comment grants.
        ("review.yml", "contents: read", "vegetableos-ci", None),
        ("test.yml", "pull-requests: write", "vegetableos-ci", None),
        (
            "test.yml",
            "contents: write",
            "vegetableos-ci",
            Some("fleet or unresolved runner with write permissions"),
        ),
        (
            "test.yml",
            "contents: write",
            "[self-hosted, vegetableos-ci]",
            Some("fleet or unresolved runner with write permissions"),
        ),
        (
            "test.yml",
            "contents: write",
            "'${{ matrix.os }}'",
            Some("fleet or unresolved runner with write permissions"),
        ),
    ] {
        let mut f = Fixture::new();
        let work = f.root.join("work");
        let source = format!(
            "name: image\non:\n  push:\n    branches: [master]\npermissions: {{contents: read}}\njobs:\n  another_job:\n    runs-on: {runner}\n    permissions: {{{permission}}}\n    steps: []\n"
        );
        let result = workflow_policy_file(&source, filename, &f.c.repo, "master");
        assert_eq!(
            result,
            expected_error.map_or(Ok(()), |error| Err(error.into()))
        );
        fs::create_dir_all(work.join(".github/workflows")).unwrap();
        fs::write(work.join(".github/workflows").join(filename), source).unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-m", "default workflow"]);
        for repo in [&f.c.staging, &f.c.publish_repo, &f.root.join("repo.git")] {
            git(repo, &["fetch", work.to_str().unwrap(), "master:master"]);
        }
        fs::write(work.join("readme"), "ordinary guest update").unwrap();
        git(&work, &["commit", "-am", "guest update"]);
        f.head = git(&work, &["rev-parse", "HEAD"]);
        git(&f.c.staging, &["fetch", work.to_str().unwrap(), "master"]);
        let b = f.binding("agent/demo");
        if expected_error.is_some() {
            assert_eq!(f.publish(&b).unwrap_err(), "default branch policy denied");
            assert!(!f.root.join("minted").exists());
        } else {
            f.publish(&b).unwrap();
            assert!(f.root.join("forwarded").exists());
        }
    }
    // Neither workflow nor job scope can grant package writes in generic repos.
    let image = include_str!("../../../.github/workflows/image.yml");
    assert!(workflow_policy_file(image, "image.yml", "owner/repo", "master").is_err());
    let source = "on: {push: {branches: [master]}}\npermissions: {packages: write}\njobs: {test: {permissions: {contents: read}, steps: []}}";
    assert!(workflow_policy_file(source, "test.yml", "owner/repo", "master").is_err());
}

#[test]
fn release_workflow_contract_refuses_escalations() {
    let source = include_str!("../../../.github/workflows/release.yml");
    workflow_policy_file(source, "release.yml", "ItsVej/VegetableOS", "master").unwrap();
    for (from, to) in [
        ("tags: [\"v*\"]", "branches: [master]"),
        ("ubuntu-26.04", "ubuntu-latest"),
        ("ubuntu-26.04", "vegetableos-ci"),
        ("actions/checkout@v7.0.1", "actions/checkout@main"),
        (
            "actions/upload-artifact@v7.0.2",
            "third-party/upload-artifact@v7.0.2",
        ),
        ("contents: read", "contents: write"),
        ("contents: read", "contents: read\n  packages: write"),
        ("persist-credentials: false", "persist-credentials: true"),
    ] {
        assert!(source.contains(from), "fixture must mutate {from}");
        assert!(
            workflow_policy_file(
                &source.replace(from, to),
                "release.yml",
                "ItsVej/VegetableOS",
                "master"
            )
            .is_err(),
            "{to}"
        );
    }
}
