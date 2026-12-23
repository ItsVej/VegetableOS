//! Start a workspace whose virtual machine process died, and say so when it does not stay on. Our
//! Incus patch asks for this, and only when nobody had asked for a stop.
use crate::workspace as ws;
use std::{fs, path::PathBuf, time::Duration};

/// So many times within an hour. One that keeps dying takes the machine's memory each time.
const TIMES: usize = 3;
/// How long another workspace's start or stop may keep this one waiting. Windows takes minutes.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 600 });
/// The last line while a workspace has to start again. Only that; a machine that restarts reads it too.
const PENDING: &str = "pending";
/// The last line for a workspace that stays off although nobody turned it off.
const OFF: &str = "off";

/// When this workspace was started again, in Unix seconds, and what is still to happen.
fn record(instance: &str) -> PathBuf {
    #[cfg(test)]
    if let Some(root) = crate::panic::TEST_ROOT.with(|r| r.borrow().clone()) {
        return root.join(format!("return-{instance}"));
    }
    PathBuf::from("/var/lib/vegetableos/workspace-return").join(instance)
}
fn write(instance: &str, lines: &[String]) -> Result<(), String> {
    let path = record(instance);
    fs::create_dir_all(path.parent().ok_or("invalid record")?)
        .and_then(|()| fs::write(path, lines.join("\n")))
        .map_err(|e| format!("cannot record the restart of {instance}: {e}"))
}
fn ends_with(instance: &str, last: &str) -> bool {
    fs::read_to_string(record(instance)).is_ok_and(|text| text.lines().last() == Some(last))
}
/// Its earlier starts of the last hour.
fn times(instance: &str, now: u64) -> Vec<String> {
    fs::read_to_string(record(instance))
        .unwrap_or_default()
        .lines()
        .filter(|line| line.parse().is_ok_and(|then: u64| then + 3600 > now))
        .map(ToOwned::to_owned)
        .collect()
}
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |now| now.as_secs())
}
/// Monitoring tells the owner about these while the workspace is off.
pub(crate) fn gave_up(instance: &str) -> bool {
    ends_with(instance, OFF)
}
pub(crate) fn give_up(instance: &str) {
    if let Err(e) = write(instance, &[OFF.into()]) {
        eprintln!("veg-node: {e}");
    }
}
pub(crate) fn pending(instance: &str) -> bool {
    ends_with(instance, PENDING)
}
/// Somebody started, stopped or deleted it: whatever happens next is new, and nothing starts it.
/// Under the lock that the return also takes, so neither can overlook the other.
pub(crate) fn forget(instance: &str) {
    let _ = fs::remove_file(record(instance));
}
/// Somebody has to start this workspace. The answer turns false when its owner decides otherwise.
/// A disk without space for the record must not keep a workspace off.
pub(crate) fn expect(instance: &str) -> impl Fn() -> bool {
    let mut lines = times(instance, now());
    lines.push(PENDING.into());
    let written = write(instance, &lines).inspect_err(|e| eprintln!("veg-node: {e}"));
    let instance = instance.to_owned();
    move || written.is_err() || pending(&instance)
}

pub(crate) fn run(instance: &str) -> Result<(), String> {
    ws::validate_instance_name(instance)?;
    let started = std::time::Instant::now();
    if times(instance, now()).len() >= TIMES {
        give_up(instance);
        return Err(format!("{instance} keeps dying, so it stays off"));
    }
    let wanted = expect(instance);
    loop {
        let found = crate::incus::api("GET", &format!("/instances/{instance}"), None, true);
        let mut times = times(instance, now());
        if !wanted() {
            return Ok(());
        }
        if crate::updates::about_to_restart() {
            // This ends with the machine, and then `update-resume` finds the record. Or the update fails.
            if started.elapsed() >= PATIENCE {
                return Ok(());
            }
            std::thread::sleep(Duration::from_secs(10));
            continue;
        }
        let status = match found {
            Ok(None) => {
                forget(instance);
                return Ok(());
            }
            // Somebody else was first.
            Ok(Some(found)) if found["status_code"] != 102 => return write(instance, &times),
            Ok(Some(found)) => {
                let Some(status) = crate::updates::start_again(&found, &wanted) else {
                    forget(instance);
                    return Err("not a workspace".into());
                };
                status
            }
            Err(e) => e.into(),
        };
        eprintln!("veg-node: the virtual machine of {instance} died: start {status}");
        match status.as_str() {
            Some("ok") => {
                times.push(now().to_string());
                return write(instance, &times);
            }
            Some("withdrawn") => return Ok(()),
            _ => {}
        }
        if started.elapsed() >= PATIENCE {
            if !wanted() {
                return Ok(());
            }
            give_up(instance);
            return Err(format!("{instance} did not start again: {status}"));
        }
        std::thread::sleep(Duration::from_secs(10));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn a_dead_virtual_machine_is_started_again_unless_somebody_was_first() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        let (asked, status) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(102)));
        let (seen, now) = (asked.clone(), status.clone());
        crate::incus::TEST_API.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move |_, path| {
                assert!(path.starts_with("/instances/"), "{path}");
                seen.set(seen.get() + 1);
                Ok(Some(json!({
                    "name":path.trim_start_matches("/instances/"),"status_code":now.get()
                })))
            }));
        });
        // Its start is tried, and refused here because it is no proper workspace.
        assert!(run("ws-demo").unwrap_err().contains("refused"));
        assert!(asked.get() > 1);
        assert_eq!(run("other").unwrap_err(), "not a workspace");
        assert!(run("../demo").is_err());
        // The longest name that an owner can give.
        let longest = format!("ws-{}", "n".repeat(40));
        assert!(run(&longest).unwrap_err().contains("refused"));

        asked.set(0);
        status.set(103);
        run("ws-demo").unwrap();
        status.set(102);
        fs::write(dir.path().join("update.json"), r#"{"state":"restarting"}"#).unwrap();
        run("ws-demo").unwrap();
        assert_eq!(asked.get(), 2, "it only looked");
        assert!(
            pending("ws-demo"),
            "after its restart, the machine starts it"
        );
        fs::remove_file(dir.path().join("update.json")).unwrap();

        // The owner turns it off while it waits for its turn.
        crate::incus::TEST_API.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(|_, _| {
                forget("ws-demo");
                Ok(Some(json!({"name":"ws-demo","status_code":102})))
            }));
        });
        run("ws-demo").unwrap();
        assert!(!pending("ws-demo") && !gave_up("ws-demo"));
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::incus::TEST_API.with(|slot| *slot.borrow_mut() = None);
    }

    #[test]
    fn one_that_keeps_dying_stays_off_until_it_runs_again() {
        let dir = tempfile::tempdir().unwrap();
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = Some(dir.path().into()));
        crate::incus::TEST_API.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(|_, _| {
                Ok(Some(json!({"name":"ws-demo","status_code":102})))
            }));
        });
        let now = now();
        let died = |ago: [u64; 3]| {
            write("ws-demo", &ago.map(|s| (now - s).to_string())).unwrap();
            run("ws-demo").unwrap_err()
        };
        assert!(died([3700, 900, 60]).contains("refused"));
        assert!(died([1800, 900, 60]).contains("keeps dying"));
        assert!(gave_up("ws-demo") && !gave_up("ws-other"));
        forget("ws-demo");
        assert!(!gave_up("ws-demo"));
        crate::panic::TEST_ROOT.with(|r| *r.borrow_mut() = None);
        crate::incus::TEST_API.with(|slot| *slot.borrow_mut() = None);
    }
}
