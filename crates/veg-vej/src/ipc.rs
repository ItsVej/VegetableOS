//! Local host contract. One bounded JSON frame per connection; never an authority API.
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    time::Instant,
};
pub const SOCKET: &str = "/run/vegetableos-vej/scoring.sock";
pub const LIMIT: usize = 16384;
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "request", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Observe {
        id: [u8; 32],
        kind: String,
        node: String,
        target: String,
    },
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "response", rename_all = "snake_case", deny_unknown_fields)]
pub enum Response {
    Observed {},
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
