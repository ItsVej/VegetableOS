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

fn step(command: &desktop::Command, session: &mut Option<Session>) -> Result<Frame, Closed> {
    let capture_due = session
        .as_ref()
        .and_then(|active| active.last_capture)
        .is_none_or(|last| last.elapsed() >= Duration::from_millis(650));
    if !capture_due && command.input.is_empty() {
        return Ok(Frame::Unchanged);
    }
    // A stalled broker or nft probe must never hold the lifecycle lock.
    crate::panic::allow_operations().map_err(|_| Closed::Frozen)?;
    let _lock = crate::workspace::operation_lock_within(Duration::from_millis(250))
        .map_err(|_| Closed::Busy)?;
    let (vm, _) = crate::incus::within(Duration::from_secs(2), || {
        crate::browser_shell::running_instance(&command.name, command.windows)
    })
    .map_err(|error| match error.as_str() {
        "frozen" => Closed::Frozen,
        "workspace not running" => Closed::Stopped,
        _ => Closed::Unavailable,
    })?;
    let instance = if command.windows {
        command.name.clone()
    } else {
        format!("ws-{}", command.name)
    };
    if vm["type"] != "virtual-machine" || vm["name"] != instance {
        return Err(Closed::Unavailable);
    }
    let uuid = vm["config"]["volatile.uuid"]
        .as_str()
        .filter(|id| veg_common::validation::valid_uuid(id))
        .ok_or(Closed::Unavailable)?;
    let active = session.get_or_insert_with(|| Session {
        id: command.session.clone(),
        uuid: uuid.into(),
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
    if !capture_due {
        return Ok(Frame::Unchanged);
    }
    crate::panic::allow_narrowing().map_err(|_| Closed::Frozen)?;
    let image = crate::incus::console_image(&instance).map_err(|_| Closed::Unavailable)?;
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
            let (frame, frame_too_large, closed) = match step(&command, &mut session) {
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
