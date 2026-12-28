//! Carries a workspace's console between its helper and the hub.
//!
//! The helper holds one connection to the running VM's own console socket. That connection
//! ends with the VM, so once the workspace is verified the session cannot reach another one.
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex, atomic::AtomicBool, atomic::Ordering},
    time::{Duration, Instant},
};
use veg_common::desktop::{self, Closed, Input, MAX_INPUT, MAX_MESSAGE, Start};

const HELPER: &str = "/usr/libexec/vegetableos-console-stream";
/// How long Windows' own agent gets to answer before Canopy checks that it is installed.
const AGENT_PATIENCE: Duration = Duration::from_secs(6);

/// A freeze needs the owner; a broker that is only restarting does not.
fn refused() -> Closed {
    if crate::panic::contained() {
        Closed::Frozen
    } else {
        Closed::Unavailable
    }
}

fn running_uuid(start: &Start, instance: &str) -> Result<String, Closed> {
    let (vm, _) = crate::incus::within(Duration::from_secs(2), || {
        crate::browser_shell::running_instance(&start.name, start.windows)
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

/// The next message of the helper with its length in front, or nothing at its end.
fn message(output: &mut impl Read) -> Option<Vec<u8>> {
    let mut head = [0; 4];
    output.read_exact(&mut head).ok()?;
    let length = usize::try_from(u32::from_be_bytes(head)).ok()?;
    if length == 0 || length > MAX_MESSAGE {
        return None;
    }
    let mut out = vec![0; 4 + length];
    out[..4].copy_from_slice(&head);
    output.read_exact(&mut out[4..]).ok()?;
    Some(out)
}

fn framed(message: &[u8]) -> Vec<u8> {
    let mut out = u32::try_from(message.len())
        .unwrap_or_default()
        .to_be_bytes()
        .to_vec();
    out.extend_from_slice(message);
    out
}

struct Console {
    child: Child,
    input: ChildStdin,
    output: ChildStdout,
    /// Its first message, read before the workspace was verified again.
    first: Vec<u8>,
    uuid: String,
}

fn helper_closed(child: &mut Child) -> Closed {
    match child.wait().ok().and_then(|status| status.code()) {
        Some(75) => Closed::ConsoleBusy,
        _ => Closed::Unavailable,
    }
}

fn open(
    start: &Start,
    instance: &str,
    probe: impl Fn(&Start, &str) -> Result<String, Closed>,
    helper: impl FnOnce() -> Command,
) -> Result<Console, Closed> {
    // A stalled broker or nft probe must never hold the lifecycle lock.
    crate::panic::allow_operations().map_err(|_| refused())?;
    let _lock = crate::workspace::operation_lock_within(Duration::from_secs(2))
        .map_err(|_| Closed::Busy)?;
    let uuid = probe(start, instance)?;
    let mut child = helper()
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Closed::Unavailable)?;
    let (Some(input), Some(mut output)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Closed::Unavailable);
    };
    // The helper gives up by itself when the console does not answer.
    let Some(first) = message(&mut output) else {
        return Err(helper_closed(&mut child));
    };
    // A lifecycle operation outside VegetableOS can replace a VM while the helper connects.
    let checked = probe(start, instance).and_then(|now| {
        if now == uuid {
            Ok(())
        } else {
            Err(Closed::Stopped)
        }
    });
    if let Err(reason) = checked {
        let _ = child.kill();
        let _ = child.wait();
        return Err(reason);
    }
    Ok(Console {
        child,
        input,
        output,
        first,
        uuid,
    })
}

/// What the parts of one session tell each other.
struct Shared {
    over: AtomicBool,
    reason: Mutex<Option<Closed>>,
    child: Mutex<Child>,
    upload: Mutex<Option<veg_node::long_request::Upload<crate::telemetry::Stream>>>,
    clipboard: AtomicBool,
}

impl Shared {
    fn stop(&self, reason: Option<Closed>) {
        if let Ok(mut current) = self.reason.lock() {
            *current = current.or(reason);
        }
        self.over.store(true, Ordering::Relaxed);
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
        }
    }
    fn send(&self, framed: &[u8]) -> Result<(), String> {
        self.upload
            .lock()
            .map_err(|_| "desktop upload")?
            .as_mut()
            .ok_or("desktop closed")?
            .send(framed)
    }
}

fn take_input(shared: &Shared, input: impl Read, mut console: ChildStdin) {
    let mut lines = BufReader::new(input);
    loop {
        let mut line = String::new();
        let limit = u64::try_from(MAX_INPUT).unwrap_or(u64::MAX);
        match lines.by_ref().take(limit).read_line(&mut line) {
            Ok(1..) => {}
            _ => break,
        }
        if shared.over.load(Ordering::Relaxed) {
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        if crate::panic::allow_narrowing().is_err() {
            return shared.stop(Some(Closed::Frozen));
        }
        let Some(line) = Input::line(line.trim_end()) else {
            break;
        };
        if console.write_all(line.as_bytes()).is_err() {
            break;
        }
    }
    // The end of its input makes the helper let go of every key before it leaves.
    drop(console);
    std::thread::sleep(Duration::from_millis(700));
    shared.stop(None);
}

/// Checks the workspace while it is on screen, and brings the clipboard to Windows once.
fn watch(shared: &Arc<Shared>, start: &Start, instance: &str, uuid: &str) {
    let began = Instant::now();
    let mut prepared = !start.windows;
    while !shared.over.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_secs(1));
        if crate::panic::allow_operations().is_err() {
            return shared.stop(Some(refused()));
        }
        match running_uuid(start, instance) {
            Ok(now) if now == uuid => {}
            Ok(_) => return shared.stop(Some(Closed::Stopped)),
            Err(reason @ (Closed::Frozen | Closed::Stopped)) => return shared.stop(Some(reason)),
            // Incus can be slow for a moment. The console connection still belongs to this VM.
            Err(_) => {}
        }
        if !prepared && began.elapsed() >= AGENT_PATIENCE {
            prepared = true;
            if !shared.clipboard.load(Ordering::Relaxed) {
                let (shared, start) = (Arc::clone(shared), start.clone());
                let (instance, uuid) = (instance.to_owned(), uuid.to_owned());
                std::thread::spawn(move || prepare_clipboard(&shared, &start, &instance, &uuid));
            }
        }
    }
}

/// Installs the SPICE guest agent, which owns Windows' side of the clipboard and pointer.
/// It goes on when the owner leaves; the next session then finds it done.
fn prepare_clipboard(shared: &Shared, start: &Start, instance: &str, uuid: &str) {
    static ONE: Mutex<()> = Mutex::new(());
    const SCRIPT: &str = include_str!("../../../templates/windows-11/enable-clipboard.ps1");
    let tell = |state: &str| {
        let state = desktop::message(desktop::STATE, &serde_json::json!({ "setup": state }));
        let _ = shared.send(&framed(&state));
    };
    tell("running");
    // Another workspace, or an earlier session of this one, can be busy with it.
    let _one = ONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if shared.over.load(Ordering::Relaxed) || shared.clipboard.load(Ordering::Relaxed) {
        return;
    }
    let done = (|| {
        let (mut command, _hosts) = crate::browser_shell::windows_command(&start.name).ok()?;
        // The command accepts only this VM's own host key, so a later one cannot get the script.
        if running_uuid(start, instance).ok()? != uuid {
            return None;
        }
        let mut child = command
            .args([
                "powershell.exe",
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "\"& ([scriptblock]::Create([Console]::In.ReadToEnd()))\"",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let sent = child
            .stdin
            .take()
            .is_some_and(|mut stdin| stdin.write_all(SCRIPT.as_bytes()).is_ok());
        let deadline = Instant::now() + Duration::from_mins(10);
        while sent && Instant::now() < deadline {
            if let Some(status) = child.try_wait().ok()? {
                return Some(status.success());
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let _ = child.kill();
        let _ = child.wait();
        None
    })();
    tell(if done == Some(true) { "done" } else { "failed" });
}

fn session(start: &Start) -> Result<(), String> {
    let route = |end: &str| format!("desktop/{}/{end}", start.session);
    let mut upload = crate::telemetry::upload(&route("screen"))?;
    let instance = if start.windows {
        start.name.clone()
    } else {
        format!("ws-{}", start.name)
    };
    let console = open(start, &instance, running_uuid, || {
        let mut command = Command::new("/usr/bin/python3");
        command.args([
            "-I",
            HELPER,
            if start.windows { "windows" } else { "ubuntu" },
            &instance,
        ]);
        command
    });
    let mut console = match console {
        Ok(console) => console,
        Err(reason) => {
            upload.send(&framed(&desktop::closed(Some(reason))))?;
            upload.finish();
            return Ok(());
        }
    };
    let input = match crate::telemetry::listen(&route("input"), Duration::from_secs(15)) {
        Ok(input) => input,
        Err(error) => {
            let _ = console.child.kill();
            let _ = console.child.wait();
            return Err(error);
        }
    };
    let shared = Arc::new(Shared {
        over: AtomicBool::new(false),
        reason: Mutex::new(None),
        child: Mutex::new(console.child),
        upload: Mutex::new(Some(upload)),
        clipboard: AtomicBool::new(false),
    });
    std::thread::scope(|scope| {
        scope.spawn(|| take_input(&shared, input, console.input));
        scope.spawn(|| watch(&shared, start, &instance, &console.uuid));
        let mut next = Some(console.first);
        while let Some(message) = next {
            if message[4] == desktop::STATE
                && serde_json::from_slice::<serde_json::Value>(&message[5..])
                    .is_ok_and(|state| state["clipboard"] == true)
            {
                shared.clipboard.store(true, Ordering::Relaxed);
            }
            // Nothing leaves a frozen machine.
            if crate::panic::allow_narrowing().is_err() {
                shared.stop(Some(Closed::Frozen));
                break;
            }
            if shared.send(&message).is_err() {
                break;
            }
            next = self::message(&mut console.output);
        }
        shared.stop(None);
        let ended = shared
            .child
            .lock()
            .map_or(Closed::Unavailable, |mut child| helper_closed(&mut child));
        let reason = shared.reason.lock().ok().and_then(|reason| *reason);
        if let Some(mut upload) = shared.upload.lock().ok().and_then(|mut u| u.take()) {
            let _ = upload.send(&framed(&desktop::closed(Some(reason.unwrap_or(ended)))));
            upload.finish();
        }
    });
    Ok(())
}

pub(crate) fn serve() {
    loop {
        // The hub answers when the owner opens a desktop here, and otherwise after a while.
        match crate::telemetry::ask("desktop", Duration::from_secs(40)) {
            Ok(serde_json::Value::Null) => {}
            Ok(value) => {
                let start = serde_json::from_value::<Start>(value).ok().filter(|start| {
                    veg_common::install_config::fleet::valid_hex(&start.session, 24)
                        && crate::workspace::validate_name(&start.name).is_ok()
                });
                if start.is_none_or(|start| session(&start).is_err()) {
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
            // The hub is away, or older than this machine.
            Err(_) => std::thread::sleep(Duration::from_secs(2)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn helper(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }
    fn start() -> Start {
        Start {
            session: "ab".repeat(24),
            name: "demo".into(),
            windows: true,
        }
    }
    fn within<T>(test: impl FnOnce() -> T) -> T {
        let root = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|p| *p.borrow_mut() = Some(root.path().into()));
        let out = test();
        crate::panic::TEST_ROOT.with(|p| *p.borrow_mut() = None);
        out
    }

    #[test]
    fn a_vm_replaced_while_connecting_shows_nothing() {
        within(|| {
            let calls = std::cell::Cell::new(0);
            let probe = |_: &Start, _: &str| {
                calls.set(calls.get() + 1);
                Ok(if calls.get() == 1 { "one" } else { "two" }.to_owned())
            };
            let console = open(&start(), "demo", probe, || {
                helper(r"printf '\000\000\000\001\004'; exec sleep 30")
            });
            assert!(matches!(console, Err(Closed::Stopped)));
        });
    }

    #[test]
    fn a_console_in_use_is_reported_and_a_verified_one_opens() {
        within(|| {
            let probe = |_: &Start, _: &str| Ok("one".to_owned());
            assert!(matches!(
                open(&start(), "demo", probe, || helper("exit 75")),
                Err(Closed::ConsoleBusy)
            ));
            let mut console = open(&start(), "demo", probe, || {
                helper(r"printf '\000\000\000\002\004x\000\000\000\001\004'")
            })
            .ok()
            .unwrap();
            assert_eq!(console.first, b"\0\0\0\x02\x04x");
            assert_eq!(message(&mut console.output).unwrap(), b"\0\0\0\x01\x04");
            assert!(message(&mut console.output).is_none());
            let _ = console.child.wait();
        });
    }

    #[test]
    fn oversized_messages_end_the_session() {
        assert!(message(&mut &b"\xff\xff\xff\xffabc"[..]).is_none());
        assert!(message(&mut &b"\0\0\0\0"[..]).is_none());
    }
}
