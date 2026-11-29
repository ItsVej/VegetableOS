//! Only the running, validated workspace can supply a screen or receive input.
use std::{
    io::Write,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use veg_common::desktop::{self, Closed, Input, Report};

struct Session {
    id: String,
    uuid: String,
    last_capture: Option<Instant>,
    frame_digest: String,
    size: (u16, u16),
}

enum Frame {
    Unchanged,
    Png(String),
    TooLarge,
}

fn input(instance: &str, windows: bool, events: &[Input]) -> Result<(), Closed> {
    let mut process = Command::new("/usr/bin/timeout")
        .env_clear()
        .args([
            "--kill-after=1s",
            "4s",
            "/usr/bin/python3",
            "-I",
            "/usr/libexec/vegetableos-console-input",
            if windows { "windows" } else { "ubuntu" },
            instance,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Closed::Unavailable)?;
    let written = process.stdin.take().is_some_and(|mut input| {
        serde_json::to_writer(&mut input, events).is_ok() && input.write_all(b"\n").is_ok()
    });
    let status = process.wait().map_err(|_| Closed::Unavailable)?;
    match status.code() {
        Some(0) if written => Ok(()),
        Some(75) => Err(Closed::ConsoleBusy),
        _ => Err(Closed::Unavailable),
    }
}

fn running_uuid(command: &desktop::Command, instance: &str) -> Result<String, Closed> {
    let (vm, _) = crate::incus::within(Duration::from_secs(2), || {
        crate::browser_shell::running_instance(&command.name, command.windows)
    })
    .map_err(|error| match error.as_str() {
        "frozen" => Closed::Frozen,
        "workspace not running" => Closed::Stopped,
        _ => Closed::Unavailable,
    })?;
    if vm["type"] != "virtual-machine" || vm["name"] != instance {
        return Err(Closed::Unavailable);
    }
    vm["config"]["volatile.uuid"]
        .as_str()
        .filter(|id| veg_common::validation::valid_uuid(id))
        .map(str::to_owned)
        .ok_or(Closed::Unavailable)
}

fn step(
    command: &desktop::Command,
    session: &mut Option<Session>,
    probe: impl Fn(&desktop::Command, &str) -> Result<String, Closed>,
    capture: impl FnOnce(&str) -> Result<Option<Vec<u8>>, String>,
) -> Result<Frame, Closed> {
    let capture_due = session
        .as_ref()
        .and_then(|active| active.last_capture)
        .is_none_or(|last| last.elapsed() >= Duration::from_millis(650));
    if !capture_due && command.input.is_empty() {
        return Ok(Frame::Unchanged);
    }
    // A stalled broker or nft probe must never hold the lifecycle lock.
    crate::panic::allow_operations().map_err(|_| Closed::Frozen)?;
    let input_lock = if command.input.is_empty() {
        None
    } else {
        Some(
            crate::workspace::operation_lock_within(Duration::from_millis(250))
                .map_err(|_| Closed::Busy)?,
        )
    };
    let instance = if command.windows {
        command.name.clone()
    } else {
        format!("ws-{}", command.name)
    };
    let uuid = probe(command, &instance)?;
    let active = session.get_or_insert_with(|| Session {
        id: command.session.clone(),
        uuid: uuid.clone(),
        last_capture: None,
        frame_digest: String::new(),
        size: (0, 0),
    });
    if active.uuid != uuid {
        return Err(Closed::Stopped);
    }
    if !command.input.is_empty() {
        crate::panic::allow_narrowing().map_err(|_| Closed::Frozen)?;
        let (width, height) = active.size;
        if width != 0
            && height != 0
            && !command.input.iter().any(
                |event| matches!(event, Input::Click { x, y, .. } if *x >= width || *y >= height),
            )
        {
            input(&instance, command.windows, &command.input)?;
        }
    }
    drop(input_lock);
    if !capture_due {
        return Ok(Frame::Unchanged);
    }
    crate::panic::allow_narrowing().map_err(|_| Closed::Frozen)?;
    let image = capture(&instance).map_err(|_| Closed::Unavailable)?;
    // A lifecycle operation can replace a VM while Incus takes its screenshot.
    // Verify the identity before the frame can leave this node.
    if probe(command, &instance)? != active.uuid {
        return Err(Closed::Stopped);
    }
    crate::panic::allow_narrowing().map_err(|_| Closed::Frozen)?;
    active.last_capture = Some(Instant::now());
    let Some(png) = image else {
        active.frame_digest.clear();
        active.size = (0, 0);
        return Ok(Frame::TooLarge);
    };
    active.size = desktop::png_size(&png).ok_or(Closed::Unavailable)?;
    let digest = veg_common::identity::digest_hex(&png);
    if active.frame_digest == digest {
        return Ok(Frame::Unchanged);
    }
    active.frame_digest = digest;
    Ok(Frame::Png(openssl::base64::encode_block(&png)))
}

pub(crate) fn serve() {
    let mut session: Option<Session> = None;
    let mut report = Report::default();
    loop {
        let reply = crate::telemetry::send("desktop", &serde_json::json!(report))
            .ok()
            .and_then(|value| serde_json::from_value::<desktop::Command>(value).ok())
            .filter(|command| {
                veg_common::install_config::fleet::valid_hex(&command.session, 24)
                    && crate::workspace::validate_name(&command.name).is_ok()
                    && command.input.len() <= desktop::MAX_INPUT
                    && command.input.iter().all(Input::valid)
            });
        report = if let Some(command) = reply {
            if session
                .as_ref()
                .is_some_and(|active| active.id != command.session)
            {
                session = None;
            }
            let (frame, frame_too_large, closed) = match step(
                &command,
                &mut session,
                running_uuid,
                crate::incus::console_image,
            ) {
                Ok(Frame::Unchanged) => (None, false, None),
                Ok(Frame::Png(png)) => (Some(png), false, None),
                Ok(Frame::TooLarge) => (None, true, None),
                Err(reason) => {
                    session = None;
                    (None, false, Some(reason))
                }
            };
            Report {
                session: Some(command.session),
                frame,
                frame_too_large,
                closed,
            }
        } else {
            session = None;
            Report::default()
        };
        std::thread::sleep(if report.session.is_some() {
            Duration::from_millis(240)
        } else {
            Duration::from_secs(2)
        });
    }
}

#[test]
fn captures_without_blocking_lifecycle_and_discards_frames_after_replacement() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|p| *p.borrow_mut() = Some(root.path().into()));
    let command = desktop::Command {
        session: "session".into(),
        name: "demo".into(),
        windows: false,
        input: Vec::new(),
    };
    let replaced = std::cell::Cell::new(false);
    let mut session = None;
    let mut acquired = false;
    let result = step(
        &command,
        &mut session,
        |_, _| Ok(if replaced.get() { "next" } else { "original" }.into()),
        |_| {
            acquired = crate::workspace::operation_lock().is_ok();
            replaced.set(true);
            Ok(Some(
                b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01".to_vec(),
            ))
        },
    );
    crate::panic::TEST_ROOT.with(|p| *p.borrow_mut() = None);
    assert!(acquired);
    assert!(matches!(result, Err(Closed::Stopped)));
}
