//! Local host contract. One bounded JSON frame per connection; never an authority API.
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::{Duration, Instant},
};
pub const SOCKET: &str = "/run/vegetableos-vej/scoring.sock";
pub const LIMIT: usize = 16384;
// Worst case 32*4+brackets bytes per id, comfortably inside LIMIT.
pub const MAX_ORDER: usize = 100;
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "request", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Observe {
        id: [u8; 32],
        kind: String,
        node: String,
        target: String,
    },
    Route {
        identity: Vec<u8>,
        description: String,
        rule_now: bool,
        approval: bool,
    },
    Comparison {
        identity: Vec<u8>,
        description: String,
        rule_now: bool,
        chosen_now: bool,
        model_now: Option<bool>,
    },
    Order {
        ids: Vec<[u8; 32]>,
    },
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "response", rename_all = "snake_case", deny_unknown_fields)]
pub enum Response {
    Observed {},
    Route {
        chosen_now: bool,
        model_now: Option<bool>,
    },
    Order {
        probabilities: Vec<u16>,
    },
    Abstain {},
}
/// Read a single newline frame with both a byte cap and a whole-frame deadline.
/// # Errors
/// Returns malformed, oversized or timed-out frames.
pub fn read_frame<T: serde::de::DeserializeOwned>(
    stream: &mut UnixStream,
    deadline: Instant,
) -> std::io::Result<T> {
    let mut bytes = Vec::new();
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| std::io::Error::other("Vej timeout"))?;
        stream.set_read_timeout(Some(remaining))?;
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        if byte[0] == b'\n' {
            break;
        }
        if bytes.len() == LIMIT {
            return Err(std::io::Error::other("Vej frame too large"));
        }
        bytes.push(byte[0]);
    }
    serde_json::from_slice(&bytes).map_err(std::io::Error::other)
}
/// # Errors
/// Returns serialization, size or socket errors.
pub fn write_frame<T: Serialize>(stream: &mut UnixStream, value: &T) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(value)?;
    if bytes.len() > LIMIT {
        return Err(std::io::Error::other("Vej frame too large"));
    }
    bytes.push(b'\n');
    stream.write_all(&bytes)
}
#[must_use]
pub fn ask(path: &Path, request: &Request) -> Option<Response> {
    let deadline = Instant::now() + Duration::from_millis(250);
    // Nonblocking connect prevents a full accept backlog from blocking the hub.
    let fd = rustix::net::socket_with(
        rustix::net::AddressFamily::UNIX,
        rustix::net::SocketType::STREAM,
        rustix::net::SocketFlags::NONBLOCK | rustix::net::SocketFlags::CLOEXEC,
        None,
    )
    .ok()?;
    rustix::net::connect(&fd, &rustix::net::SocketAddrUnix::new(path).ok()?).ok()?;
    let mut stream = UnixStream::from(fd);
    stream.set_nonblocking(false).ok()?;
    stream
        .set_write_timeout(Some(deadline.checked_duration_since(Instant::now())?))
        .ok()?;
    write_frame(&mut stream, request).ok()?;
    read_frame(&mut stream, deadline).ok()
}

/// Send the hub's already-effective decision without waiting for a reply.
pub fn tell(path: &Path, request: &Request) {
    let Ok(fd) = rustix::net::socket_with(
        rustix::net::AddressFamily::UNIX,
        rustix::net::SocketType::STREAM,
        rustix::net::SocketFlags::NONBLOCK | rustix::net::SocketFlags::CLOEXEC,
        None,
    ) else {
        return;
    };
    let Ok(addr) = rustix::net::SocketAddrUnix::new(path) else {
        return;
    };
    if rustix::net::connect(&fd, &addr).is_err() {
        return;
    }
    // Keep the write nonblocking: missing audit data must never delay delivery.
    let mut stream = UnixStream::from(fd);
    let _ = write_frame(&mut stream, request);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn vej_shadow_maximum_order_fits_frame() {
        let req = Request::Order {
            ids: vec![[255; 32]; MAX_ORDER],
        };
        assert!(serde_json::to_vec(&req).unwrap().len() < LIMIT);
    }
    #[test]
    fn vej_shadow_socket_contract_is_strict_and_bounded() {
        for body in [
            b"{\"response\":\"abstain\",\"extra\":true}\n".to_vec(),
            vec![b'x'; LIMIT + 1],
        ] {
            let (mut client, mut server) = UnixStream::pair().unwrap();
            let writer = std::thread::spawn(move || {
                let _ = server.write_all(&body);
            });
            assert!(
                read_frame::<Response>(&mut client, Instant::now() + Duration::from_millis(250))
                    .is_err()
            );
            drop(client);
            writer.join().unwrap();
        }
        let (mut client, mut server) = UnixStream::pair().unwrap();
        write_frame(
            &mut server,
            &Response::Route {
                chosen_now: false,
                model_now: Some(false),
            },
        )
        .unwrap();
        assert!(matches!(
            read_frame::<Response>(&mut client, Instant::now() + Duration::from_millis(250))
                .unwrap(),
            Response::Route {
                chosen_now: false,
                model_now: Some(false)
            }
        ));
    }
}
