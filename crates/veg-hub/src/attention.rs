//! Presentation-only client. No key, consent, ledger or model execution in the hub.
use std::path::Path;
use veg_vej::ipc::{self, Request, Response};
pub fn ask(request: &Request) -> Option<Response> {
    ipc::ask(Path::new(ipc::SOCKET), request)
}
pub fn route(
    socket: &Path,
    identity: Vec<u8>,
    description: String,
    rule_now: bool,
    approval: bool,
) -> bool {
    let (chosen_now, model_now) = match ipc::ask(
        socket,
        &Request::Route {
            identity: identity.clone(),
            description: description.clone(),
            rule_now,
            approval,
        },
    ) {
        Some(Response::Route {
            chosen_now,
            model_now,
        }) if model_now.map_or(chosen_now == rule_now, |m| m == chosen_now) => {
            (chosen_now, model_now)
        }
        _ => (rule_now, None),
    };
    ipc::tell(
        socket,
        &Request::Comparison {
            identity,
            description,
            rule_now,
            chosen_now,
            model_now,
        },
    );
    chosen_now
}
pub fn order(rows: &mut [(String, serde_json::Value)]) {
    order_at(rows, Path::new(ipc::SOCKET));
}
fn order_at(rows: &mut [(String, serde_json::Value)], socket: &Path) {
    if rows.len() > ipc::MAX_ORDER {
        return;
    }
    let Some(ids) = rows
        .iter()
        .map(|(_, body)| {
            // Parse just the identity. Never send operation parameters over the socket.
            serde_json::from_value::<[u8; 32]>(body["operation"]["id"].clone()).ok()
        })
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    let Some(Response::Order { probabilities }) = ipc::ask(socket, &Request::Order { ids }) else {
        return;
    };
    if probabilities.len() != rows.len() || probabilities.iter().any(|p| *p > 10000) {
        return;
    }
    let mut ranked: Vec<_> = rows.iter().cloned().zip(probabilities).collect();
    ranked.sort_by_key(|(_, p)| std::cmp::Reverse(*p));
    for (row, (value, _)) in rows.iter_mut().zip(ranked) {
        *row = value;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn hub_audits_effective_fallback_after_late_response() {
        use std::{
            os::unix::net::UnixListener,
            time::{Duration, Instant},
        };
        let d = tempfile::tempdir().unwrap();
        let socket = d.path().join("scores.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let worker = std::thread::spawn(move || {
            let (mut late, _) = listener.accept().unwrap();
            let _: Request =
                ipc::read_frame(&mut late, Instant::now() + Duration::from_secs(1)).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            let _ = ipc::write_frame(
                &mut late,
                &Response::Route {
                    chosen_now: false,
                    model_now: Some(false),
                },
            );
            let (mut audit, _) = listener.accept().unwrap();
            let req: Request =
                ipc::read_frame(&mut audit, Instant::now() + Duration::from_secs(1)).unwrap();
            assert!(matches!(
                req,
                Request::Comparison {
                    chosen_now: true,
                    model_now: None,
                    ..
                }
            ));
        });
        assert!(route(&socket, vec![1; 32], "approval".into(), true, true));
        worker.join().unwrap();
    }
    #[test]
    fn socket_order_is_stable_validated_and_preserves_canonical_queue() {
        use std::os::unix::net::UnixListener;
        for probabilities in [vec![1000, 9000, 9000], vec![9000], vec![10001, 0, 0]] {
            let d = tempfile::tempdir().unwrap();
            let socket = d.path().join("scores.sock");
            let listener = UnixListener::bind(&socket).unwrap();
            let valid = probabilities == [1000, 9000, 9000];
            let worker = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let req: Request = ipc::read_frame(
                    &mut stream,
                    std::time::Instant::now() + std::time::Duration::from_secs(1),
                )
                .unwrap();
                assert!(matches!(req, Request::Order { ids } if ids == vec![[1;32],[2;32],[3;32]]));
                ipc::write_frame(&mut stream, &Response::Order { probabilities }).unwrap();
            });
            let canonical: Vec<_> = (1..=3).map(|id| ("node".into(), serde_json::json!({"operation":{"id":([id;32].to_vec())}, "secret":"stays local"}))).collect();
            let mut display = canonical.clone();
            order_at(&mut display, &socket);
            if valid {
                assert_eq!(
                    display,
                    vec![
                        canonical[1].clone(),
                        canonical[2].clone(),
                        canonical[0].clone()
                    ]
                );
            } else {
                assert_eq!(display, canonical);
            }
            worker.join().unwrap();
        }
    }
}
