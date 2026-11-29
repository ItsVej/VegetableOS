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

fn step(
    command: &desktop::Command,
    session: &mut Option<Session>,
) -> Result<Option<String>, Closed> {
    let capture_due = session
        .as_ref()
        .and_then(|active| active.last_capture)
        .is_none_or(|last| last.elapsed() >= Duration::from_millis(650));
    if !capture_due && command.input.is_empty() {
        return Ok(None);
    }
    let _lock = crate::workspace::operation_lock_within(Duration::from_millis(250))
        .map_err(|_| Closed::Busy)?;
    let (vm, _) = crate::browser_shell::instance(&command.name, command.windows).map_err(
        |error| match error.as_str() {
            "frozen" => Closed::Frozen,
            "workspace not running" => Closed::Stopped,
            _ => Closed::Unavailable,
        },
    )?;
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
        let (width, height) = active.size;
        if active.last_capture.is_none()
            || command.input.iter().any(
                |event| matches!(event, Input::Click { x, y, .. } if *x >= width || *y >= height),
            )
        {
            return Err(Closed::Unavailable);
        }
        input(&instance, command.windows, &command.input)?;
    }
    if !capture_due {
        return Ok(None);
    }
    let png = crate::incus::console_image(&instance).map_err(|_| Closed::Unavailable)?;
    active.size = desktop::png_size(&png).ok_or(Closed::Unavailable)?;
    active.last_capture = Some(Instant::now());
    let digest = veg_common::identity::digest_hex(&png);
    if active.frame_digest == digest {
        return Ok(None);
    }
    active.frame_digest = digest;
    Ok(Some(openssl::base64::encode_block(&png)))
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
            let (frame, closed) = match step(&command, &mut session) {
                Ok(frame) => (frame, None),
                Err(reason) => {
                    session = None;
                    (None, Some(reason))
                }
            };
            Report {
                session: Some(command.session),
                frame,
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
