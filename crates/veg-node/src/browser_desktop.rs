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
    native: (u16, u16),
}

enum Frame {
    Unchanged,
    Png(String),
    TooLarge,
}

// Never expose a large screenshot to the relay, a command line or a file.
fn fit_frame(png: &[u8]) -> Result<Vec<u8>, Closed> {
    let mut child = Command::new("/usr/bin/timeout")
        .env_clear()
        .args([
            "--kill-after=1s",
            "4s",
            "/usr/bin/python3",
            "-I",
            "/usr/libexec/vegetableos-console-frame",
        ])
        .arg(desktop::MAX_PNG.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Closed::Unavailable)?;
    let written = child
        .stdin
        .take()
        .is_some_and(|mut pipe| pipe.write_all(png).is_ok());
    let output = child.wait_with_output().map_err(|_| Closed::Unavailable)?;
    if !written || !output.status.success() || desktop::png_size(&output.stdout).is_none() {
        return Err(Closed::Unavailable);
    }
    Ok(output.stdout)
}

fn native_coordinate(pixel: u16, displayed: u16, native: u16) -> u16 {
    // Map both edges exactly, including the last row of the taskbar.
    if displayed <= 1 {
        return native / 2;
    }
    let span = u32::from(displayed - 1);
    u16::try_from((u32::from(pixel) * u32::from(native - 1) + span / 2) / span)
        .unwrap_or(native - 1)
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
    command: &mut desktop::Command,
    session: &mut Option<Session>,
    probe: impl Fn(&desktop::Command, &str) -> Result<String, Closed>,
    capture: impl FnOnce(&str) -> Result<Option<Vec<u8>>, String>,
    fit: impl FnOnce(&[u8]) -> Result<Vec<u8>, Closed>,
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
        native: (0, 0),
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
            // Windows sends relative motion, which is already in guest units.
            for event in &mut command.input {
                if let Input::Click { x, y, .. } = event {
                    *x = native_coordinate(*x, width, active.native.0);
                    *y = native_coordinate(*y, height, active.native.1);
                }
            }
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
    let digest = veg_common::identity::digest_hex(&png);
    if active.frame_digest == digest {
        return Ok(Frame::Unchanged);
    }
    // Validate the native IHDR before decoding. Small and unchanged captures
    // never need to spawn the image helper.
    let native =
        desktop::png_size(png.get(..24).ok_or(Closed::Unavailable)?).ok_or(Closed::Unavailable)?;
    let png = if png.len() > desktop::MAX_PNG {
        let fitted = fit(&png)?;
        if probe(command, &instance)? != active.uuid {
            return Err(Closed::Stopped);
        }
        crate::panic::allow_narrowing().map_err(|_| Closed::Frozen)?;
        fitted
    } else {
        png
    };
    active.size = desktop::png_size(&png).ok_or(Closed::Unavailable)?;
    active.native = native;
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
        report = if let Some(mut command) = reply {
            if session
                .as_ref()
                .is_some_and(|active| active.id != command.session)
            {
                session = None;
            }
            let (frame, frame_too_large, closed) = match step(
                &mut command,
                &mut session,
                running_uuid,
                crate::incus::console_image,
                fit_frame,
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
    let mut command = desktop::Command {
        session: "session".into(),
        name: "demo".into(),
        windows: false,
        input: Vec::new(),
    };
    let replaced = std::cell::Cell::new(false);
    let mut session = None;
    let mut acquired = false;
    let result = step(
        &mut command,
        &mut session,
        |_, _| Ok(if replaced.get() { "next" } else { "original" }.into()),
        |_| {
            acquired = crate::workspace::operation_lock().is_ok();
            replaced.set(true);
            Ok(Some(
                b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01".to_vec(),
            ))
        },
        |_| panic!("replaced VM"),
    );
    crate::panic::TEST_ROOT.with(|p| *p.borrow_mut() = None);
    assert!(acquired);
    assert!(matches!(result, Err(Closed::Stopped)));
}

#[test]
fn windows_relay_fits_only_changed_large_frames_and_rechecks_identity() {
    let root = tempfile::tempdir().unwrap();
    crate::panic::TEST_ROOT.with(|p| *p.borrow_mut() = Some(root.path().into()));
    let mut command = desktop::Command {
        session: "test".into(),
        name: "desktop".into(),
        windows: true,
        input: vec![],
    };
    let mut session = None;
    let small = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x07\x80\0\0\x04\x38";
    let mut large = small.to_vec();
    large[16..].copy_from_slice(b"\0\0\x0f\x00\0\0\x08\x70");
    large.resize(desktop::MAX_PNG + 1, 0);
    let uuid = std::cell::Cell::new("one");
    let probe = |_: &desktop::Command, _: &str| Ok(uuid.get().to_owned());
    let result = step(
        &mut command,
        &mut session,
        probe,
        |_| Ok(Some(large.clone())),
        |_| Ok(small.to_vec()),
    );
    assert!(matches!(result, Ok(Frame::Png(s)) if s == openssl::base64::encode_block(small)));
    let active = session.as_mut().unwrap();
    assert_eq!(active.native, (3840, 2160));
    assert_eq!(active.size, (1920, 1080));
    active.last_capture = None;
    let result = step(
        &mut command,
        &mut session,
        probe,
        |_| Ok(Some(large.clone())),
        |_| panic!("unchanged"),
    );
    assert!(matches!(result, Ok(Frame::Unchanged)));
    session.as_mut().unwrap().last_capture = None;
    let result = step(
        &mut command,
        &mut session,
        probe,
        |_| Ok(Some(small.to_vec())),
        |_| panic!("already fits"),
    );
    assert!(matches!(result, Ok(Frame::Png(_))));
    session.as_mut().unwrap().last_capture = None;
    let result = step(
        &mut command,
        &mut session,
        probe,
        |_| Ok(Some(large)),
        |_| {
            uuid.set("two");
            Ok(small.to_vec())
        },
    );
    crate::panic::TEST_ROOT.with(|p| *p.borrow_mut() = None);
    assert!(matches!(result, Err(Closed::Stopped)));
}

#[test]
fn scaled_clicks_cover_the_native_desktop() {
    assert_eq!(native_coordinate(0, 1920, 3840), 0);
    assert_eq!(native_coordinate(1919, 1920, 3840), 3839);
    assert_eq!(native_coordinate(1079, 1080, 2160), 2159);
    assert_eq!(native_coordinate(500, 1001, 2001), 1000);
    assert_eq!(native_coordinate(0, 1, 1), 0);
    for x in 0..4096 {
        assert_eq!(native_coordinate(x, 4096, 4096), x);
    }
}
