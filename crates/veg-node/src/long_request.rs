//! HTTP/1.1 requests and answers that stay open, in chunks, over a connection the caller made.
use std::io::{Error, ErrorKind, Read, Write};

fn head(stream: &mut impl Read) -> Result<String, String> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream
            .read_exact(&mut byte)
            .map_err(|_| "incomplete hub response")?;
        head.push(byte[0]);
        if head.len() > 8192 {
            return Err("hub response header too large".into());
        }
    }
    Ok(String::from_utf8_lossy(&head).to_ascii_lowercase())
}

/// The body of an answer, as it comes.
#[derive(Debug)]
pub struct Chunks<R> {
    stream: R,
    left: usize,
}
impl<R: Read> Chunks<R> {
    /// Reads the head of the answer to a request that was just written.
    ///
    /// # Errors
    /// When the hub refused, or answers in another way.
    pub fn start(mut stream: R) -> Result<Self, String> {
        let head = head(&mut stream)?;
        let chunked = head
            .lines()
            .filter_map(|line| line.split_once(':'))
            .any(|(name, value)| name == "transfer-encoding" && value.trim() == "chunked");
        if !head.starts_with("http/1.1 200 ") || !chunked {
            return Err("hub refused node request".into());
        }
        Ok(Self { stream, left: 0 })
    }
}
impl<R: Read> Read for Chunks<R> {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, Error> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            let mut line = Vec::new();
            // Each chunk but the first follows the line end of the one before.
            while line.len() < 32 && !(line.len() > 2 && line.ends_with(b"\r\n")) {
                let mut byte = [0];
                self.stream.read_exact(&mut byte)?;
                line.push(byte[0]);
            }
            self.left = std::str::from_utf8(&line)
                .ok()
                .and_then(|size| usize::from_str_radix(size.trim(), 16).ok())
                .ok_or(ErrorKind::InvalidData)?;
            if self.left == 0 {
                return Ok(0);
            }
        }
        let wanted = out.len().min(self.left);
        let got = self.stream.read(&mut out[..wanted])?;
        if got == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        self.left -= got;
        Ok(got)
    }
}

/// The body of a request, as this machine has something to say.
#[derive(Debug)]
pub struct Upload<S>(S);
impl<S: Read + Write> Upload<S> {
    /// # Errors
    /// When the hub is gone.
    pub fn start(mut stream: S, node_id: &str, route: &str) -> Result<Self, String> {
        write!(stream, "POST /nodes/{node_id}/{route} HTTP/1.1\r\nHost: veg-hub.local\r\nContent-Type: application/octet-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n").map_err(|e| e.to_string())?;
        Ok(Self(stream))
    }
    /// # Errors
    /// When the hub is gone or stopped listening.
    pub fn send(&mut self, chunk: &[u8]) -> Result<(), String> {
        let mut out = format!("{:x}\r\n", chunk.len()).into_bytes();
        out.extend_from_slice(chunk);
        out.extend_from_slice(b"\r\n");
        self.0
            .write_all(&out)
            .and_then(|()| self.0.flush())
            .map_err(|_| "hub unavailable".into())
    }
    /// Its answer shows that the hub took everything before the connection closes.
    pub fn finish(mut self) {
        let _ = self.0.write_all(b"0\r\n\r\n");
        let _ = self.0.flush();
        let _ = head(&mut self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_answer_is_read_as_it_comes() {
        let chunks = |body: &'static [u8]| Chunks {
            stream: body,
            left: 0,
        };
        let mut all = String::new();
        chunks(b"3\r\none\r\n1\r\n\n\r\nA\r\n0123456789\r\n0\r\n\r\n")
            .read_to_string(&mut all)
            .unwrap();
        assert_eq!(all, "one\n0123456789");
        // A connection that broke is not the end of the answer.
        for broken in [&b"3\r\non"[..], b"3\r\none\r\n", b"zz\r\none"] {
            assert!(chunks(broken).read_to_end(&mut Vec::new()).is_err());
        }
    }
}
