//! Every machine, the hub's own included, notices when the hub stops answering and tells the
//! owner's phone. The hub prepared the messages while it still could.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};
use veg_common::push::{HubMessages, Message};

/// Longer than a hub restart or update, well inside ten minutes.
const PATIENCE: Duration = Duration::from_mins(5);
/// The prepared messages carry signatures that expire after a day.
const EXPIRY: Duration = Duration::from_hours(23);
const EVERY: Duration = Duration::from_mins(1);
const RETRY: Duration = Duration::from_secs(20);
const KEPT: &str = "/var/lib/vegetableos/hub-messages.json";

enum Hub {
    /// Any complete answer proves it works. An older or busy hub sends no messages.
    Answers(Option<HubMessages>),
    /// It works, but this machine does not belong to it, or not yet again.
    Refuses,
    /// Also when it closes the connection: that is how a hub dies in the middle of a request.
    Silent,
}
/// The hub's locked recovery copy. Only the owner's code opens it, so any member may keep it.
const COPY: &str = "/var/lib/vegetableos/recovery-copy";

fn ask(copy: Option<&str>) -> Result<serde_json::Value, String> {
    let silent = || crate::telemetry::INCOMPLETE.to_owned();
    let (mut stream, node) =
        crate::telemetry::connect(Duration::from_secs(10)).map_err(|_| silent())?;
    let has = copy.map(|c| format!("?copy={c}")).unwrap_or_default();
    let request = format!(
        "POST /nodes/{node}/hub-messages{has} HTTP/1.1\r\nHost: veg-hub.local\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).map_err(|_| silent())?;
    crate::telemetry::receive(&mut stream)
}
/// Whether the hub answers this machine and still accepts it.
pub(crate) fn answers() -> bool {
    #[cfg(test)]
    if let Some(result) = crate::panic::effect("hub-answers", serde_json::Value::Null) {
        return result.is_ok();
    }
    accepts(&ask(None))
}
fn accepts(answer: &Result<serde_json::Value, String>) -> bool {
    answer
        .as_ref()
        .map_or_else(|error| error == crate::telemetry::UNKNOWN, |_| true)
}
fn understand(
    answer: Result<serde_json::Value, String>,
    come_back: impl FnOnce() -> Result<bool, String>,
) -> Hub {
    match answer {
        // It may be up and no longer accept this machine. That is not worth an alarm.
        Err(error) if error == crate::telemetry::INCOMPLETE => match come_back() {
            Ok(true) => Hub::Refuses,
            _ => Hub::Silent,
        },
        answer => Hub::Answers(answer.ok().and_then(|a| serde_json::from_value(a).ok())),
    }
}

/// What must survive a restart, or a power cut that only the hub does not come back from.
#[derive(Default, Serialize, Deserialize)]
struct Kept {
    /// At least one phone knows that the hub is down.
    told: bool,
    messages: HubMessages,
}
impl Kept {
    /// What was said, and which devices can be told more.
    fn state(&self) -> String {
        let devices: Vec<_> = self.messages.down.iter().map(|m| m.url.as_str()).collect();
        format!("{} {}", self.told, devices.join(" "))
    }
}
struct Watch {
    since: Instant,
    down: bool,
    kept: Kept,
    unsent: Vec<Message>,
}
impl Watch {
    fn new(kept: Kept, now: Instant) -> Self {
        Self {
            since: now,
            down: kept.told,
            kept,
            unsent: Vec::new(),
        }
    }
    /// Decide what to send after asking the hub.
    fn heard(&mut self, hub: Hub, now: Instant) {
        match hub {
            Hub::Silent => {
                let silent = now.duration_since(self.since);
                if silent >= EXPIRY {
                    self.unsent.clear();
                } else if !self.down && silent >= PATIENCE {
                    self.down = true;
                    self.unsent.clone_from(&self.kept.messages.down);
                }
            }
            Hub::Refuses => {
                self.heard(Hub::Answers(None), now);
                // The phone is not this machine's to warn any more.
                self.kept.messages = HubMessages::default();
            }
            Hub::Answers(messages) => {
                self.since = now;
                if let Some(messages) = messages {
                    self.kept.messages = messages;
                }
                if std::mem::take(&mut self.down) {
                    self.unsent = if std::mem::take(&mut self.kept.told) {
                        self.kept.messages.back.clone()
                    } else {
                        Vec::new() // Nobody heard that it was down.
                    };
                }
            }
        }
    }
    /// Send what is waiting and keep only what is worth another try.
    fn send(&mut self, post: impl Fn(&Message) -> Result<bool, String>) {
        let waiting = std::mem::take(&mut self.unsent);
        let (total, mut sent) = (waiting.len(), 0);
        for message in waiting {
            match post(&message) {
                Ok(accepted) => sent += usize::from(accepted),
                Err(error) => {
                    eprintln!("hub alert: {error}");
                    self.unsent.push(message);
                }
            }
        }
        if total > 0 {
            let state = if self.down { "not answering" } else { "back" };
            eprintln!("hub alert: told {sent} of {total} devices that the hub is {state}");
        }
        self.kept.told |= self.down && sent > 0;
    }
}

/// Ok when there is nothing left to do: the push service took it, or never will.
fn post(message: &Message) -> Result<bool, String> {
    let known = message.url.parse::<ureq::http::Uri>().is_ok_and(|url| {
        url.scheme_str() == Some("https")
            && url.port().is_none()
            && url.host().is_some_and(veg_common::push::known_host)
    });
    if !known {
        return Ok(false);
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    match agent
        .post(&message.url)
        .header("Authorization", &message.authorization)
        .header("Urgency", "high")
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .header("TTL", "86400")
        // Every machine sends its own; a phone that was offline gets only the latest.
        .header("Topic", "hub")
        .send(&message.body)
    {
        Ok(_) => Ok(true),
        Err(ureq::Error::StatusCode(400..=428 | 430..=499)) => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

fn keep(kept: &Kept) -> Result<(), String> {
    let bytes = serde_json::to_vec(kept).map_err(|e| e.to_string())?;
    save(Path::new(KEPT), &bytes)
}
/// Fetch the hub's recovery copy when it has a newer one, and remember which one this is.
fn keep_copy(ours: &mut Option<String>, current: Option<&str>) -> Result<(), String> {
    let Some(current) = current.filter(|current| ours.as_deref() != Some(*current)) else {
        return Ok(());
    };
    let answer = crate::telemetry::send("recovery-copy", &serde_json::json!({}))?;
    let copy = veg_common::recovery::decode(answer["copy"].as_str().ok_or("no copy")?)?;
    let digest = veg_common::identity::digest_hex(&copy);
    if digest != current || !veg_common::recovery::is_locked(&copy) {
        return Err("the hub made another copy meanwhile".into()); // Next minute, then.
    }
    save(Path::new(COPY), &copy)?;
    *ours = Some(digest);
    Ok(())
}
fn save(path: &Path, bytes: &[u8]) -> Result<(), String> {
    crate::init::safe_path(path)?;
    let directory = path.parent().ok_or("no directory")?;
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
    file.write_all(bytes)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.to_string())?;
    fs::File::open(directory)
        .and_then(|d| d.sync_all())
        .map_err(|e| e.to_string())
}

pub(crate) fn serve() {
    let kept: Kept = fs::read(KEPT)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut saved: Option<(Instant, String)> = None;
    let mut watch = Watch::new(kept, Instant::now());
    // On the hub's own disk a copy would die with it.
    let is_hub = fs::read_to_string("/etc/vegetableos/role").is_ok_and(|role| role.trim() == "hub");
    let mut copy = fs::read(COPY)
        .ok()
        .map(|bytes| veg_common::identity::digest_hex(&bytes));
    loop {
        let hub = understand(ask(copy.as_deref()), crate::telemetry::come_back);
        let silent = matches!(hub, Hub::Silent);
        let settled = matches!(hub, Hub::Answers(Some(_)));
        if !is_hub
            && let Hub::Answers(Some(messages)) = &hub
            && let Err(error) = keep_copy(&mut copy, messages.copy.as_deref())
        {
            eprintln!("recovery copy: {error}");
        }
        // A PC that sleeps, or is taken out of the house, cannot tell that from a hub that is gone.
        if !veg_node::fleet::inside_a_pc() {
            watch.heard(hub, Instant::now());
            watch.send(post);
        }
        // Signatures change every minute; save when something else does, and hourly.
        let state = watch.kept.state();
        if saved.as_ref().is_none_or(|(at, before)| {
            state != *before || (!silent && at.elapsed() >= Duration::from_hours(1))
        }) {
            match keep(&watch.kept) {
                Ok(()) => saved = Some((Instant::now(), state)),
                Err(error) => eprintln!("hub alert: cannot keep messages: {error}"),
            }
        }
        std::thread::sleep(if settled { EVERY } else { RETRY });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn message(url: &str) -> Message {
        Message {
            url: url.into(),
            authorization: String::new(),
            body: Vec::new(),
        }
    }
    fn messages() -> HubMessages {
        HubMessages {
            down: vec![message("down")],
            back: vec![message("back")],
            copy: None,
        }
    }
    fn answers() -> Hub {
        Hub::Answers(Some(messages()))
    }
    fn waiting(watch: &Watch) -> Vec<&str> {
        watch.unsent.iter().map(|m| m.url.as_str()).collect()
    }
    fn minutes(n: u64) -> Duration {
        Duration::from_mins(n)
    }
    #[test]
    fn the_owner_hears_once_that_the_hub_is_gone_and_once_that_it_is_back() {
        let start = Instant::now();
        let mut watch = Watch::new(Kept::default(), start);
        watch.heard(answers(), start);
        // A restart is not worth a message.
        watch.heard(Hub::Silent, start + minutes(4));
        assert!(waiting(&watch).is_empty());
        watch.heard(answers(), start + minutes(5));
        // A busy hub, or an older one, is alive and costs nothing that was held.
        watch.heard(Hub::Answers(None), start + minutes(6));
        watch.heard(Hub::Silent, start + minutes(11));
        assert_eq!(waiting(&watch), ["down"]);
        // Without internet it stays waiting, then goes out once.
        watch.send(|_| Err("offline".into()));
        assert_eq!(waiting(&watch), ["down"]);
        assert!(!watch.kept.told);
        watch.send(|_| Ok(true));
        watch.heard(Hub::Silent, start + minutes(600));
        assert!(waiting(&watch).is_empty());
        // The same after this machine restarts in between.
        let mut watch = Watch::new(watch.kept, start);
        watch.heard(Hub::Silent, start + minutes(10));
        assert!(waiting(&watch).is_empty());
        watch.heard(answers(), start + minutes(11));
        assert_eq!(waiting(&watch), ["back"]);
        watch.send(|_| Ok(true));
        watch.heard(answers(), start + minutes(12));
        assert!(waiting(&watch).is_empty());
    }
    #[test]
    fn a_machine_the_hub_does_not_accept_raises_no_alarm_later() {
        let start = Instant::now();
        let mut watch = Watch::new(Kept::default(), start);
        watch.heard(answers(), start);
        // Someone may still have to hear that the hub is back.
        watch.heard(Hub::Silent, start + minutes(5));
        watch.send(|_| Ok(true));
        watch.heard(Hub::Refuses, start + minutes(6));
        assert_eq!(waiting(&watch), ["back"]);
        watch.send(|_| Ok(true));
        // Sold and plugged in elsewhere, for example.
        watch.heard(Hub::Silent, start + minutes(20));
        assert!(waiting(&watch).is_empty());
    }
    #[test]
    fn nobody_hears_back_without_having_heard_down() {
        let start = Instant::now();
        let mut watch = Watch::new(Kept::default(), start);
        watch.heard(answers(), start);
        watch.heard(Hub::Silent, start + minutes(5));
        watch.send(|_| Err("offline".into()));
        watch.heard(answers(), start + minutes(6));
        assert!(waiting(&watch).is_empty());
    }
    #[test]
    fn expired_messages_and_refusing_push_services_are_not_retried() {
        let start = Instant::now();
        let mut watch = Watch::new(Kept::default(), start);
        watch.heard(answers(), start);
        watch.heard(Hub::Silent, start + minutes(5));
        watch.send(|_| Ok(false));
        assert!(waiting(&watch).is_empty() && !watch.kept.told);
        watch.heard(answers(), start + minutes(6));
        watch.heard(Hub::Silent, start + minutes(11));
        assert_eq!(waiting(&watch), ["down"]);
        watch.heard(Hub::Silent, start + minutes(6) + EXPIRY);
        assert!(waiting(&watch).is_empty());
    }
    #[test]
    fn a_hub_that_dies_during_the_request_is_silent() {
        let answer = |bytes: &[u8]| crate::telemetry::receive(&mut { bytes });
        let hear = |bytes| understand(answer(bytes), || Err("refused".into()));
        // The hub is up, but this machine does not belong to it any more, or not yet again.
        let refused = understand(answer(b""), || Ok(true));
        assert!(matches!(refused, Hub::Refuses));
        for cut in [
            "",
            "HTTP/1.1 200 OK\r\nconte",
            "HTTP/1.1 200 OK\r\ncontent-length: 9\r\n\r\n{",
        ] {
            assert!(matches!(hear(cut.as_bytes()), Hub::Silent), "{cut:?}");
        }
        for complete in [
            "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n",
            "HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\n\r\n",
        ] {
            assert!(matches!(hear(complete.as_bytes()), Hub::Answers(None)));
        }
        // Alive is not enough for a new version: the hub must take this machine's requests.
        for (status, accepted) in [
            ("404 ", true),
            ("204 ", true),
            ("403 ", false),
            ("503 ", false),
        ] {
            let answer = format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\n\r\n");
            let answer = crate::telemetry::receive(&mut answer.as_bytes());
            assert_eq!(accepts(&answer), accepted, "{status}");
        }
        let body = serde_json::to_string(&messages()).unwrap();
        let answer = format!(
            "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        assert!(matches!(hear(answer.as_bytes()), Hub::Answers(Some(m)) if m.down.len() == 1));
    }
    #[test]
    fn messages_go_only_to_browser_push_services() {
        for url in [
            "http://fcm.googleapis.com/x",
            "https://fcm.googleapis.com:444/x",
            "https://192.168.1.1/x",
            "https://fcm.googleapis.com.example.org/x",
        ] {
            assert!(!post(&message(url)).unwrap());
        }
    }
}
