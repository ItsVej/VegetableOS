//! Node-only download/cache; guest extraction runs as ubuntu, never as guest root.
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Stdio},
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use veg_common::t3_runtime::{INSTALL, READY, URL, VERSION, verify};

fn guest(project: &str, script: &str) -> Command {
    let request = veg_common::workspace_access::Run {
        target: format!("ws-{project}"),
        cwd: Some("/home/ubuntu".into()),
        timeout_seconds: Some(120),
        command: script.into(),
    };
    let inner = crate::workspace_access::exec_command(&request, 120);
    let mut command = Command::new("/usr/bin/timeout");
    command
        .args(["--signal=KILL", "130", "/usr/bin/incus"])
        .args(inner.get_args())
        .env_clear()
        .env("PATH", "/usr/bin:/bin");
    crate::workspace::incus_environment(&mut command);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

pub(crate) fn provision(project: &str) {
    if provider_settings(project).is_err() {
        eprintln!(
            "T3 provider settings unavailable; inspect guest settings.json for invalid JSON, unsafe paths or concurrent edits; retry workspace start"
        );
    }
    if crate::t3_connect::enabled(project)
        && ensure(
            project,
            &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(120),
        )
        .is_err()
    {
        eprintln!("T3 runtime unavailable; retry managed T3 setup to see the reason");
    }
}

/// Refresh for SSH and Connect alike, even when runtime delivery is skipped.
fn provider_settings(project: &str) -> Result<(), String> {
    crate::workspace::validate_name(project)?;
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("t3-provider-settings", serde_json::json!(project)) {
        return result.map(|_| ());
    }
    let script = format!(
        "/usr/bin/python3 -I - <<'VEG_T3_SETTINGS'\n{}\nVEG_T3_SETTINGS",
        include_str!("../../../templates/ubuntu-26.04/t3-provider-settings.py")
    );
    checked(
        &mut guest(project, &script),
        "T3 provider settings merge failed",
        &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(10),
    )
}

fn check_cancelled(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        Err("T3 login cancelled".into())
    } else {
        Ok(())
    }
}

pub(crate) fn ensure(
    project: &str,
    cancelled: &AtomicBool,
    deadline: Instant,
) -> Result<(), String> {
    check_cancelled(cancelled)?;
    crate::workspace::validate_name(project)?;
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("t3-runtime-ready", serde_json::json!(project)) {
        if result?.as_bool() == Some(true) {
            return Ok(());
        }
        return crate::panic::effect(
            "t3-runtime-deliver",
            serde_json::json!({"user":1000,"group":1000,"home":"/home/ubuntu","script":INSTALL}),
        )
        .unwrap()
        .map(|_| ());
    }
    let (ready, _) = run(&mut guest(project, READY), cancelled, deadline)?;
    if ready.success() {
        return Ok(());
    }
    if ready.code() != Some(1) {
        return Err("T3 runtime check failed".into());
    }
    let dir = Path::new("/var/lib/vegetableos/t3-runtime");
    crate::init::safe_path(dir)?;
    let file = cached_archive(
        dir,
        |path| {
            check_cancelled(cancelled)?;
            let mut download = Command::new("/usr/bin/curl");
            download
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .args([
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--location",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "--connect-timeout",
                    "30",
                    "--max-time",
                    "600",
                    "--output",
                ])
                .arg(path)
                .arg(URL)
                .stdout(Stdio::null())
                .stderr(Stdio::piped());
            checked(
                &mut download,
                "T3 runtime download failed",
                cancelled,
                deadline,
            )?;
            check_cancelled(cancelled)
        },
        |file| verify(file),
    )?;
    check_cancelled(cancelled)?;
    checked(
        guest(project, INSTALL).stdin(file),
        "T3 runtime transfer/install failed",
        cancelled,
        deadline,
    )?;
    Ok(())
}

#[test]
fn missing_runtime_delivers_once_and_present_runtime_skips() {
    use serde_json::json;
    for ready in [false, true] {
        let delivered = std::rc::Rc::new(std::cell::Cell::new(false));
        let calls = delivered.clone();
        crate::panic::EFFECT.with(|e| {
            *e.borrow_mut() = Some(Box::new(move |name, data| match name {
                "t3-runtime-ready" => Ok(json!(ready)),
                "t3-runtime-deliver" => {
                    assert!(!ready);
                    assert_eq!(data["user"], 1000);
                    assert_eq!(data["group"], 1000);
                    assert_eq!(data["home"], "/home/ubuntu");
                    assert!(
                        data["script"]
                            .as_str()
                            .unwrap()
                            .contains("dest=\"$base/0.1.11\"")
                    );
                    assert!(
                        data["script"]
                            .as_str()
                            .unwrap()
                            .contains(".install-complete")
                    );
                    calls.set(true);
                    Ok(json!(null))
                }
                _ => panic!("unexpected {name}"),
            }));
        });
        ensure(
            "demo",
            &AtomicBool::new(false),
            Instant::now() + Duration::from_secs(600),
        )
        .unwrap();
        assert_eq!(delivered.get(), !ready);
        crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    }
    let command = guest("demo", INSTALL);
    let args: Vec<_> = command.get_args().map(|s| s.to_str().unwrap()).collect();
    assert!(args.windows(2).any(|w| w == ["--user", "1000"]));
    assert!(args.contains(&"HOME=/home/ubuntu"));
}

/// Drain continuously without retaining unbounded or persistent guest diagnostics.
fn run(
    command: &mut Command,
    cancelled: &AtomicBool,
    deadline: Instant,
) -> Result<(std::process::ExitStatus, Vec<u8>), String> {
    use std::{io::Read, os::unix::process::CommandExt};
    check_cancelled(cancelled)?;
    let reason = "T3 runtime command unavailable";
    let mut child = command
        .process_group(0)
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| reason)?;
    let mut stderr = child.stderr.take().ok_or(reason)?;
    let reader = std::thread::spawn(move || {
        let mut tail = Vec::new();
        let mut buffer = [0; 1024];
        while let Ok(n) = stderr.read(&mut buffer) {
            if n == 0 {
                break;
            }
            tail.extend_from_slice(&buffer[..n]);
            if tail.len() > 2048 {
                let excess = tail.len() - 2048;
                tail.drain(..excess);
            }
        }
        tail
    });
    let status = loop {
        if cancelled.load(Ordering::Relaxed) || Instant::now() >= deadline {
            if let Some(pid) = rustix::process::Pid::from_raw(child.id().cast_signed()) {
                let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
            }
            break child.wait().map_err(|_| reason);
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => {
                let _ = child.kill();
                break child.wait().map_err(|_| reason);
            }
        }
    };
    let tail = reader.join().map_err(|_| reason)?;
    check_cancelled(cancelled)?;
    if Instant::now() >= deadline {
        return Err("T3 sign-in timed out after 10 minutes".into());
    }
    Ok((status?, tail))
}

fn checked(
    command: &mut Command,
    reason: &str,
    cancelled: &AtomicBool,
    deadline: Instant,
) -> Result<(), String> {
    let (status, tail) = run(command, cancelled, deadline)?;
    if status.success() {
        return Ok(());
    }
    let detail = crate::workspace_access::sanitise_t3_tail(&tail);
    Err(if detail.is_empty() {
        reason.into()
    } else {
        format!("{reason}: {detail}")
    })
}

/// Exercise cache validation and the exact verified transfer handle together.
fn cached_archive(
    dir: &Path,
    mut download: impl FnMut(&Path) -> Result<(), String>,
    mut validate: impl FnMut(&mut fs::File) -> Result<(), String>,
) -> Result<fs::File, String> {
    fs::create_dir_all(dir).map_err(|_| "T3 runtime cache unavailable")?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
        .map_err(|_| "T3 runtime cache unavailable")?;
    let _lock = crate::workspace::lock_file(&dir.join("install.lock"))
        .map_err(|_| "T3 runtime download already in progress; retry shortly")?;
    let archive = dir.join(format!("{VERSION}.tar.gz"));
    if !fs::File::open(&archive).is_ok_and(|mut file| validate(&mut file).is_ok()) {
        let temp =
            tempfile::NamedTempFile::new_in(dir).map_err(|_| "T3 runtime cache unavailable")?;
        download(temp.path())?;
        validate(&mut temp.reopen().map_err(|_| "T3 runtime cache unavailable")?)?;
        temp.persist(&archive)
            .map_err(|_| "T3 runtime cache unavailable")?;
    }
    let mut file = fs::File::open(&archive).map_err(|_| "T3 runtime cache unavailable")?;
    validate(&mut file)?;
    std::io::Seek::rewind(&mut file).map_err(|_| "T3 runtime cache unavailable")?;
    Ok(file)
}

#[test]
fn cache_refuses_bad_download_repairs_corruption_and_reverifies_cache_hits() {
    use std::io::Read;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("cache");
    assert!(
        cached_archive(
            &dir,
            |path| {
                fs::write(path, "corrupt").unwrap();
                Ok(())
            },
            |file| verify(file)
        )
        .is_err()
    );
    assert!(!dir.join("0.1.11.tar.gz").exists());
    fs::write(dir.join("0.1.11.tar.gz"), "corrupt").unwrap();
    let downloads = std::cell::Cell::new(0);
    let checks = std::cell::Cell::new(0);
    for expected_downloads in [1, 1] {
        let mut file = cached_archive(
            &dir,
            |path| {
                downloads.set(downloads.get() + 1);
                fs::write(path, "verified fixture").unwrap();
                Ok(())
            },
            |file| {
                checks.set(checks.get() + 1);
                let mut content = String::new();
                file.read_to_string(&mut content).unwrap();
                if content == "verified fixture" {
                    Ok(())
                } else {
                    Err("bad digest".into())
                }
            },
        )
        .unwrap();
        let mut content = String::new();
        file.read_to_string(&mut content).unwrap();
        assert_eq!(content, "verified fixture");
        assert_eq!(downloads.get(), expected_downloads);
    }
    assert_eq!(checks.get(), 5);
    assert_eq!(
        fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
}

#[test]
fn every_start_merges_settings_and_failed_settings_or_delivery_are_nonfatal() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(root.path().into()));
    let called = std::rc::Rc::new(std::cell::Cell::new(false));
    let observed = called.clone();
    let merges = std::rc::Rc::new(std::cell::Cell::new(0));
    let observed_merges = merges.clone();
    crate::panic::EFFECT.with(|e| {
        *e.borrow_mut() = Some(Box::new(move |name, _| {
            if name == "t3-provider-settings" {
                observed_merges.set(observed_merges.get() + 1);
                return Err("invalid settings".into());
            }
            assert_eq!(name, "t3-runtime-ready");
            observed.set(true);
            Err("offline".into())
        }));
    });
    provision("demo");
    assert_eq!(merges.get(), 1);
    assert!(!called.get());
    let grants = root.path().join("t3-connect");
    fs::create_dir_all(&grants).unwrap();
    // Use the same host-owned grant shape as admission tests.
    fs::write(
        grants.join("demo.json"),
        r#"{"address":"10.231.2.3","install_until":0}"#,
    )
    .unwrap();
    assert!(crate::t3_connect::enabled("demo"));
    provision("demo");
    assert_eq!(merges.get(), 2);
    assert!(called.get());
    crate::panic::EFFECT.with(|e| *e.borrow_mut() = None);
    crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
}

#[test]
fn delivery_cancellation_reaps_running_host_commands() {
    let cancelled = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(50));
            cancelled.store(true, Ordering::Relaxed);
        });
        let start = Instant::now();
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "sleep 30"]);
        assert!(
            run(
                &mut command,
                &cancelled,
                Instant::now() + Duration::from_secs(600)
            )
            .unwrap_err()
            .contains("cancelled")
        );
        assert!(start.elapsed() < Duration::from_secs(2));
    });
}

#[test]
fn guest_template_and_diagnostic_version_match_shared_pin() {
    let script = include_str!("../../../templates/ubuntu-26.04/t3-login.sh");
    assert!(script.contains(&format!("/versions/{VERSION}/t3")));
    assert!(script.contains(&format!(
        "PATH=/home/ubuntu/.t3/runtime/versions/{VERSION}:"
    )));
    let diagnostic = format!(
        "T3 runtime install already locked; if no installation is running remove .{VERSION}.install.lock and retry"
    );
    assert!(INSTALL.contains(&diagnostic));
    assert_eq!(
        crate::workspace_access::sanitise_t3_tail(diagnostic.as_bytes()),
        diagnostic
    );
}
