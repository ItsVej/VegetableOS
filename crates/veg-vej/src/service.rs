//! Unprivileged spool collection and an independent socket server.
use crate::{
    Action, Duration, Ledger, MetadataExt, Observation, Path, Payload, Profile, Reversibility,
    Score, Source, Trust, fs, identifier,
    ipc::{self, Request, Response},
    observe, operation, routing_config_digest,
};
use std::{
    collections::BTreeMap,
    os::unix::{fs::PermissionsExt, net::UnixListener},
    time::Instant,
};
struct Ranking {
    probability: Option<u16>,
    config: Option<String>,
    time: Instant,
}
struct Service {
    ledger: Ledger,
    rankings: BTreeMap<String, Ranking>,
}
impl Service {
    fn score(&mut self, record: &Observation) {
        let before = routing_config_digest();
        let (score, routing) = observe(record, &mut self.ledger);
        let after = routing_config_digest();
        let probability = match score {
            Score::Scored {
                urgency_basis_points,
                ..
            } if routing && before.is_some() && before == after => Some(urgency_basis_points),
            _ => None,
        };
        self.rankings
            .retain(|_, r| r.time.elapsed() < Duration::from_secs(60));
        if self.rankings.len() >= 1024 {
            self.rankings.clear();
        }
        self.rankings.insert(
            record.task_scope_id.clone(),
            Ranking {
                probability,
                config: after,
                time: Instant::now(),
            },
        );
    }
    fn probability(&self, key: &str) -> Option<u16> {
        let r = self.rankings.get(key)?;
        (r.time.elapsed() < Duration::from_secs(60)
            && r.config.is_some()
            && r.config == routing_config_digest())
        .then_some(r.probability)
        .flatten()
    }
    fn handle(&mut self, req: Request) -> Response {
        match req {
            Request::Observe {
                id,
                kind,
                node,
                target,
            } => {
                if kind.len() > 64 || node.len() > 256 || target.len() > 256 {
                    return Response::Abstain {};
                }
                self.score(&operation(&kind, &node, &target, &id));
                Response::Observed {}
            }
            Request::Route {
                identity,
                description,
                rule_now,
                approval,
            } => {
                if identity.len() > 128 || description.len() > 512 {
                    return Response::Abstain {};
                }
                let key = identifier(&identity);
                if !approval
                    && self
                        .rankings
                        .get(&key)
                        .is_none_or(|r| r.time.elapsed() >= Duration::from_secs(60))
                {
                    self.score(&Observation {
                        source: Source::Host,
                        action: Action::Alert,
                        reversibility: Reversibility::Notification,
                        profile: Profile::Unknown,
                        task_scope_id: key.clone(),
                        target_slug: key.clone(),
                    });
                }
                let model_now = self.probability(&key).map(|p| p >= 5000);
                let chosen_now = model_now.unwrap_or(rule_now);
                let _ = description; // Only the hub's effective decision is audited below.
                Response::Route {
                    chosen_now,
                    model_now,
                }
            }
            Request::Comparison {
                identity,
                description,
                rule_now,
                chosen_now,
                model_now,
            } => {
                if identity.len() > 128 || description.len() > 512 {
                    return Response::Abstain {};
                }
                let row = Payload::AttentionComparison {
                    phase: veg_common::ledger::ComparisonPhase::Route,
                    event_digest: identifier(&identity),
                    description,
                    rule_now,
                    model_now,
                    chosen_now,
                    rules_urgent_deferred: rule_now && !chosen_now,
                };
                let _ = self
                    .ledger
                    .append("local", "attention", Trust::Untrusted, row, None);
                Response::Observed {}
            }
            Request::Order { ids } => {
                if ids.len() > ipc::MAX_ORDER {
                    return Response::Abstain {};
                }
                let Some(probabilities) = ids
                    .iter()
                    .map(|id| self.probability(&identifier(id)))
                    .collect()
                else {
                    return Response::Abstain {};
                };
                Response::Order { probabilities }
            }
        }
    }
}
/// Run collection and scoring in this process. A worker failure terminates the unit.
/// # Errors
/// Returns initialization, collection or socket errors for systemd restart/status.
pub fn serve(state: &Path, socket: &Path, hub_uid: u32) -> Result<(), String> {
    if crate::credential_read("key").is_none_or(|b| b.len() != 32) {
        return Err("Vej disabled: key unavailable or invalid".into());
    }
    crate::check_live_inputs()?;
    let service = Service {
        ledger: owned_ledger(&state.join("scoring/ledger.sqlite"))?,
        rankings: BTreeMap::new(),
    };
    if socket.exists() {
        fs::remove_file(socket).map_err(|e| e.to_string())?;
    }
    let listener = UnixListener::bind(socket).map_err(|e| e.to_string())?;
    let directory =
        fs::File::open(socket.parent().ok_or("socket parent")?).map_err(|e| e.to_string())?;
    let gid = directory.metadata().map_err(|e| e.to_string())?.gid();
    rustix::fs::chownat(
        rustix::fs::CWD,
        socket,
        None,
        Some(rustix::process::Gid::from_raw(gid)),
        rustix::fs::AtFlags::empty(),
    )
    .map_err(|e| e.to_string())?;
    fs::set_permissions(socket, fs::Permissions::from_mode(0o660)).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let collector_state = state.to_path_buf();
    std::thread::spawn(move || {
        if let Err(e) = collect_spools(&collector_state) {
            eprintln!("Vej collector: {e}");
            std::process::exit(1);
        }
    });
    let (sender, receiver) = std::sync::mpsc::sync_channel(16);
    std::thread::spawn(move || run_worker(service, receiver));
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let cred =
                    rustix::net::sockopt::socket_peercred(&stream).map_err(|e| e.to_string())?;
                if cred.uid.as_raw() != hub_uid {
                    continue;
                }
                let arrived = Instant::now();
                let deadline = arrived + Duration::from_millis(250);
                stream
                    .set_write_timeout(Some(Duration::from_millis(250)))
                    .map_err(|e| e.to_string())?;
                if let Ok(req) = ipc::read_frame(&mut stream, deadline) {
                    // Full queue: disconnect and let the hub keep its rule answer.
                    let _ = sender.try_send((arrived, stream, req));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

type Work = (Instant, std::os::unix::net::UnixStream, Request);
fn run_worker(mut service: Service, receiver: std::sync::mpsc::Receiver<Work>) {
    work(receiver, |req| service.handle(req));
}
fn work(receiver: std::sync::mpsc::Receiver<Work>, mut handle: impl FnMut(Request) -> Response) {
    for (arrived, mut stream, req) in receiver {
        if arrived.elapsed() >= Duration::from_millis(250) {
            continue;
        }
        let response = handle(req);
        let _ = ipc::write_frame(&mut stream, &response);
    }
}

fn owned_ledger(path: &Path) -> Result<Ledger, String> {
    Ledger::open_owned(
        path,
        (
            rustix::process::getuid().as_raw(),
            rustix::process::getgid().as_raw(),
        ),
    )
}
fn collect_spools(state: &Path) -> Result<(), String> {
    use veg_common::ledger::spool;
    let mut output = owned_ledger(&state.join("collection/ledger.sqlite"))?;
    let mut readers = [spool::Reader::default(), spool::Reader::default()];
    loop {
        crate::check_live_inputs()?;
        for (source, reader) in ["node", "broker"].into_iter().zip(&mut readers) {
            let checkpoint = state.join(format!("{source}.cursor"));
            let cursor = spool::read_cursor(&checkpoint)?;
            let path = std::path::PathBuf::from("/var/lib/vegetableos-vej-spool").join(source);
            for (end, events) in reader.read(&path, cursor)? {
                for event in events {
                    let action = match event.action {
                        spool::Action::BudgetRaise => Action::BudgetRaise,
                        spool::Action::Restore => Action::Restore,
                        spool::Action::ChangeSet => Action::ChangeSet,
                    };
                    let identity =
                        serde_json::to_vec(&(source, event.id)).map_err(|e| e.to_string())?;
                    let key = identifier(&identity);
                    let record = Observation {
                        source: Source::Host,
                        action,
                        reversibility: match action {
                            Action::Restore => Reversibility::LocalDiskOnly,
                            Action::ChangeSet => Reversibility::ExternalEffect,
                            _ => Reversibility::EnvelopeChange,
                        },
                        profile: Profile::Unknown,
                        task_scope_id: key.clone(),
                        target_slug: key,
                    };
                    let _ = observe(&record, &mut output);
                }
                spool::checkpoint(&checkpoint, end.to_string().as_bytes())?;
            }
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn vej_shadow_worker_drops_expired_requests_and_accepts_during_slow_score() {
        use std::os::unix::net::UnixStream;
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (resume_tx, resume_rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut count = 0;
            work(receiver, |_| {
                count += 1;
                started_tx.send(()).unwrap();
                resume_rx.recv().unwrap();
                Response::Observed {}
            });
            count
        });
        let request = || Request::Route {
            identity: vec![1],
            description: String::new(),
            rule_now: true,
            approval: false,
        };
        let (client, stream) = UnixStream::pair().unwrap();
        sender.send((Instant::now(), stream, request())).unwrap();
        started_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        let (_client2, stream) = UnixStream::pair().unwrap();
        sender
            .try_send((
                Instant::now().checked_sub(Duration::from_secs(1)).unwrap(),
                stream,
                request(),
            ))
            .unwrap();
        let (_client3, stream) = UnixStream::pair().unwrap();
        assert!(
            sender
                .try_send((Instant::now(), stream, request()))
                .is_err()
        );
        resume_tx.send(()).unwrap();
        drop(sender);
        assert_eq!(worker.join().unwrap(), 1);
        drop(client);
    }
    #[test]
    fn vej_shadow_approval_is_observed_once_and_only_confirmed_routes_are_logged() {
        let d = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let mut service = Service {
            ledger: owned_ledger(&d.path().join("scoring/ledger.sqlite")).unwrap(),
            rankings: BTreeMap::new(),
        };
        service.handle(Request::Observe {
            id: [3; 32],
            kind: "publish".into(),
            node: "node".into(),
            target: "workspace".into(),
        });
        for identity in [vec![3; 32], vec![4; 32]] {
            assert!(matches!(
                service.handle(Request::Route {
                    identity,
                    description: "approval".into(),
                    rule_now: true,
                    approval: true
                }),
                Response::Route {
                    chosen_now: true,
                    model_now: None
                }
            ));
        }
        assert_eq!(
            service.ledger.records_for_actor("scoring").unwrap().len(),
            1
        );
        assert!(
            service
                .ledger
                .records_for_actor("attention")
                .unwrap()
                .is_empty()
        );
        service.handle(Request::Comparison {
            identity: vec![3; 32],
            description: "approval".into(),
            rule_now: true,
            chosen_now: true,
            model_now: None,
        });
        let rows = service.ledger.records_for_actor("attention").unwrap();
        assert_eq!(rows.len(), 1);
        assert!(matches!(
            rows[0].data,
            Payload::AttentionComparison {
                chosen_now: true,
                rules_urgent_deferred: false,
                model_now: None,
                ..
            }
        ));
    }
}
