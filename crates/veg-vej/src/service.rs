//! Unprivileged spool collection and an independent observation socket server.
use crate::{
    Action, Duration, Ledger, MetadataExt, Observation, Path, Profile, Reversibility, Source, fs,
    identifier,
    ipc::{self, Request, Response},
    observe, operation,
};
use std::{
    os::unix::{fs::PermissionsExt, net::UnixListener},
    time::Instant,
};
struct Service {
    ledger: Ledger,
}
impl Service {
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
                let _ = observe(&operation(&kind, &node, &target, &id), &mut self.ledger);
                Response::Observed {}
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
        let request = || Request::Observe {
            id: [1; 32],
            kind: "restore".into(),
            node: "node".into(),
            target: "workspace".into(),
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
}
