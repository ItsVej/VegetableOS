//! Workspace starts and stops the hub is still waiting on.
//!
//! A start can take minutes. The owner request that began it may be gone long before the
//! machine answers: the page was reloaded, or a proxy gave up. Each wait is therefore listed
//! here until the machine replies, and the listing rides along with the machine's workspace
//! status so Canopy can show a start it did not itself begin. The list is memory only: after a
//! hub restart a workspace is described by its state alone.
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Seconds after which a wait may be given up as lost. A machine that restarted midway never
/// answers, and its wait stays here until the relay gives up at fifteen minutes. Canopy offers
/// the workspace again once a wait is older than this and the machine reports the workspace as
/// settled, so a new request must be able to take the entry over from then on. Canopy's
/// `LOST_AFTER` in apps/ui/src/lib/machines.ts is the same number; a UI test reads this line.
pub(super) const LOST_AFTER: u64 = 360;

type Key = (String, String);
struct Wait {
    /// Which request this wait belongs to: one that was replaced must not remove its successor.
    id: u64,
    action: &'static str,
    /// For people: the wall clock, which may be set while we wait.
    started_at: i64,
    /// For counting: it only goes forward.
    since: Instant,
    /// Time a test says has passed.
    #[cfg(test)]
    older: Duration,
}
impl Wait {
    fn waited(&self) -> Duration {
        #[cfg(test)]
        return self.since.elapsed() + self.older;
        #[cfg(not(test))]
        self.since.elapsed()
    }
}
static WAITING: Mutex<BTreeMap<Key, Wait>> = Mutex::new(BTreeMap::new());
static NEXT: AtomicU64 = AtomicU64::new(0);

/// Held for as long as the hub waits on one machine for one workspace.
pub(super) struct Waiting(Key, u64);
impl Drop for Waiting {
    fn drop(&mut self) {
        if let Ok(mut waiting) = WAITING.lock()
            && waiting.get(&self.0).is_some_and(|wait| wait.id == self.1)
        {
            waiting.remove(&self.0);
        }
    }
}

/// Record that `action` on `workspace` has been sent to `node`. None if one is already listed
/// and may still be running: the machine runs one at a time and will refuse the second itself.
/// A wait older than `LOST_AFTER` gives way, so the request that follows a lost one is listed.
pub(super) fn begin(node: &str, workspace: &str, action: &'static str) -> Option<Waiting> {
    let key = (node.to_owned(), workspace.to_owned());
    let mut waiting = WAITING.lock().ok()?;
    if waiting
        .get(&key)
        .is_some_and(|wait| wait.waited() <= Duration::from_secs(LOST_AFTER))
    {
        return None;
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    waiting.insert(
        key.clone(),
        Wait {
            id,
            action,
            started_at: crate::rollup::now(),
            since: Instant::now(),
            #[cfg(test)]
            older: Duration::ZERO,
        },
    );
    Some(Waiting(key, id))
}

/// What the hub is waiting on from `node`: workspace names, actions and start times only.
/// `waited` is the hub's own count of seconds, so a reader never compares its clock with ours.
pub(super) fn waiting(node: &str) -> Value {
    let Ok(waiting) = WAITING.lock() else {
        return json!([]);
    };
    waiting
        .iter()
        .filter(|((n, _), _)| n == node)
        .map(|((_, workspace), wait)| {
            json!({"workspace": workspace, "action": wait.action, "started_at": wait.started_at,
                "waited": wait.waited().as_secs()})
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Make a listed wait `seconds` older, as time passing would.
    fn age(node: &str, workspace: &str, seconds: u64) {
        let mut waiting = WAITING.lock().unwrap();
        let key = (node.to_owned(), workspace.to_owned());
        waiting.get_mut(&key).unwrap().older += Duration::from_secs(seconds);
    }

    #[test]
    fn lists_a_wait_for_its_machine_only_until_it_ends() {
        let first = begin("lifecycle-a", "demo", "start").unwrap();
        let other = begin("lifecycle-b", "demo", "stop").unwrap();
        assert!(begin("lifecycle-a", "demo", "stop").is_none());
        let listed = waiting("lifecycle-a");
        assert_eq!(listed.as_array().unwrap().len(), 1);
        assert_eq!(listed[0]["workspace"], "demo");
        assert_eq!(listed[0]["action"], "start");
        assert!(listed[0]["started_at"].as_i64().unwrap() > 0);
        assert!((0..60).contains(&listed[0]["waited"].as_i64().unwrap()));
        assert_eq!(waiting("lifecycle-b")[0]["action"], "stop");
        drop(first);
        assert_eq!(waiting("lifecycle-a"), json!([]));
        assert_eq!(waiting("lifecycle-b").as_array().unwrap().len(), 1);
        drop(other);
        assert_eq!(waiting("lifecycle-b"), json!([]));
    }

    #[test]
    fn counts_a_wait_on_a_clock_that_only_goes_forward() {
        let wait = begin("lifecycle-c", "demo", "start").unwrap();
        let began = waiting("lifecycle-c")[0]["started_at"].clone();
        age("lifecycle-c", "demo", 90);
        let listed = waiting("lifecycle-c");
        assert!((90..150).contains(&listed[0]["waited"].as_u64().unwrap()));
        // The time of day it began at is for people, and is not what is counted.
        assert_eq!(listed[0]["started_at"], began);
        drop(wait);
    }

    #[test]
    fn a_request_after_a_lost_wait_takes_its_place() {
        // The machine restarted midway: this wait is never answered.
        let lost = begin("lifecycle-d", "demo", "start").unwrap();
        age("lifecycle-d", "demo", LOST_AFTER - 1);
        assert!(begin("lifecycle-d", "demo", "start").is_none());
        age("lifecycle-d", "demo", 2);
        // Canopy offers the workspace again, and the owner asks for a stop.
        let next = begin("lifecycle-d", "demo", "stop").unwrap();
        let listed = waiting("lifecycle-d");
        assert_eq!(listed.as_array().unwrap().len(), 1);
        assert_eq!(listed[0]["action"], "stop");
        assert!(listed[0]["waited"].as_u64().unwrap() < 60);
        // While it runs, a third request is still refused a place.
        assert!(begin("lifecycle-d", "demo", "start").is_none());
        // The relay gives up on the lost wait at last: that must not end the one in its place.
        drop(lost);
        assert_eq!(waiting("lifecycle-d").as_array().unwrap().len(), 1);
        drop(next);
        assert_eq!(waiting("lifecycle-d"), json!([]));
    }
}
