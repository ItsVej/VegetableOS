//! Deadline-bound HTTP/1.1 ingress. One request per connection; no upgrades.
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{Shutdown, TcpStream},
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Response};
#[derive(Debug)]
pub enum Request {
    Tiny(tiny_http::Request),
    Socket {
        stream: TcpStream,
        method: Method,
        path: String,
        headers: Vec<Header>,
        body: BufReader<Deadline>,
    },
}
impl From<tiny_http::Request> for Request {
    fn from(r: tiny_http::Request) -> Self {
        Self::Tiny(r)
    }
}
#[derive(Debug)]
pub struct Deadline {
    stream: TcpStream,
    end: Instant,
}
impl Read for Deadline {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let remaining = self
            .end
            .checked_duration_since(Instant::now())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "request deadline"))?;
        self.stream.set_read_timeout(Some(remaining))?;
        self.stream.read(out)
    }
}
impl Request {
    pub fn read(stream: TcpStream, timeout: Duration) -> io::Result<Self> {
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        let mut body = BufReader::new(Deadline {
            stream: stream.try_clone()?,
            end: Instant::now() + timeout,
        });
        let mut head = Vec::new();
        loop {
            let n = body
                .by_ref()
                .take(16_385 - head.len() as u64)
                .read_until(b'\n', &mut head)?;
            if n == 0 || head.len() > 16_384 {
                return Err(io::Error::other("invalid headers"));
            }
            if head.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        let text = std::str::from_utf8(&head).map_err(io::Error::other)?;
        let mut lines = text.split("\r\n");
        let parts: Vec<_> = lines.next().unwrap_or("").split(' ').collect();
        if parts.len() != 3 || parts[2] != "HTTP/1.1" {
            return Err(io::Error::other("invalid request"));
        }
        let method = parts[0]
            .parse()
            .map_err(|()| io::Error::other("invalid method"))?;
        let mut headers: Vec<Header> = Vec::new();
        for line in lines.filter(|s| !s.is_empty()) {
            let (k, v) = line
                .split_once(':')
                .ok_or_else(|| io::Error::other("invalid header"))?;
            if headers
                .iter()
                .any(|h| h.field.as_str().as_str().eq_ignore_ascii_case(k))
                || ["transfer-encoding", "expect", "upgrade"]
                    .contains(&k.to_ascii_lowercase().as_str())
            {
                return Err(io::Error::other("unsupported framing"));
            }
            headers.push(
                Header::from_bytes(k, v.trim()).map_err(|()| io::Error::other("invalid header"))?,
            );
        }
        // Length is mandatory for POST, bounded before allocating or reading.
        let length = headers
            .iter()
            .find(|h| h.field.equiv("Content-Length"))
            .map(|h| h.value.as_str().parse::<u64>())
            .transpose()
            .map_err(io::Error::other)?;
        if method == Method::Post && length.is_none() || length.is_some_and(|n| n > 1_048_576) {
            return Err(io::Error::other("invalid length"));
        }
        Ok(Self::Socket {
            stream,
            method,
            path: parts[1].into(),
            headers,
            body,
        })
    }
    #[must_use]
    pub fn headers(&self) -> &[Header] {
        match self {
            Self::Tiny(r) => r.headers(),
            Self::Socket { headers, .. } => headers,
        }
    }
    #[must_use]
    pub fn method(&self) -> &Method {
        match self {
            Self::Tiny(r) => r.method(),
            Self::Socket { method, .. } => method,
        }
    }
    #[must_use]
    pub fn url(&self) -> &str {
        match self {
            Self::Tiny(r) => r.url(),
            Self::Socket { path, .. } => path,
        }
    }
    pub fn body(&mut self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        match self {
            Self::Tiny(r) => {
                r.as_reader().take(1_048_577).read_to_end(&mut bytes)?;
            }
            Self::Socket { body, headers, .. } => {
                if Instant::now() >= body.get_ref().end {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "request deadline"));
                }
                let length = headers
                    .iter()
                    .find(|h| h.field.equiv("Content-Length"))
                    .and_then(|h| h.value.as_str().parse::<u64>().ok())
                    .unwrap_or(0);
                body.take(length).read_to_end(&mut bytes)?;
                if bytes.len() as u64 != length {
                    return Err(io::Error::other("incomplete body"));
                }
            }
        }
        Ok(bytes)
    }
    pub fn respond<R: Read>(self, response: Response<R>) -> io::Result<()> {
        match self {
            Self::Tiny(r) => r.respond(response),
            Self::Socket {
                mut stream,
                headers,
                ..
            } => {
                response.raw_print(
                    &mut stream,
                    tiny_http::HTTPVersion(1, 1),
                    &headers,
                    false,
                    None,
                )?;
                stream.flush()?;
                // Complete the one-response connection before dropping the
                // request's reader, which may still own an unread POST body.
                stream.shutdown(Shutdown::Write)
            }
        }
    }
}
