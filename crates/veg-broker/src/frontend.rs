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
    end: Option<Instant>,
}
impl Read for Deadline {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let remaining = self
            .end
            .map(|end| {
                end.checked_duration_since(Instant::now())
                    .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "header deadline"))
            })
            .transpose()?;
        self.stream.set_read_timeout(remaining)?;
        self.stream.read(out)
    }
}
impl Request {
    pub fn read(stream: TcpStream, timeout: Duration) -> io::Result<Self> {
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        let mut body = BufReader::new(Deadline {
            stream: stream.try_clone()?,
            end: Some(Instant::now() + timeout),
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
        // Length is mandatory for POST; provider request bodies have no broker cap.
        let length = headers
            .iter()
            .find(|h| h.field.equiv("Content-Length"))
            .map(|h| h.value.as_str().parse::<u64>())
            .transpose()
            .map_err(io::Error::other)?;
        if method == Method::Post && length.is_none() {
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
        let tenant = self.url() == "/tenant";
        let limit = veg_common::TENANT_REQUEST_BYTES;
        if tenant
            && self
                .headers()
                .iter()
                .find(|h| h.field.equiv("Content-Length"))
                .and_then(|h| h.value.as_str().parse::<u64>().ok())
                .is_some_and(|n| n > limit)
        {
            return Err(io::Error::other("tenant body too large"));
        }
        let mut bytes = Vec::new();
        match self {
            Self::Tiny(r) => {
                r.as_reader()
                    .take(if tenant { limit + 1 } else { u64::MAX })
                    .read_to_end(&mut bytes)?;
            }
            Self::Socket { body, headers, .. } => {
                if !tenant {
                    body.get_mut().end = None;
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
        if tenant && bytes.len() as u64 > limit {
            return Err(io::Error::other("tenant body too large"));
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    #[test]
    fn oversized_tenant_body_is_refused_before_reading() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client
            .write_all(b"POST /tenant HTTP/1.1\r\nContent-Length: 1048577\r\n\r\n")
            .unwrap();
        client.shutdown(Shutdown::Write).unwrap();
        let mut request =
            Request::read(listener.accept().unwrap().0, Duration::from_secs(1)).unwrap();
        assert_eq!(
            request.body().unwrap_err().to_string(),
            "tenant body too large"
        );
    }
    #[test]
    fn tenant_deadline_is_retained_while_model_bodies_have_no_deadline() {
        for path in ["/tenant", "/v1/messages"] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            write!(client, "POST {path} HTTP/1.1\r\nContent-Length: 2\r\n\r\n").unwrap();
            let mut request =
                Request::read(listener.accept().unwrap().0, Duration::from_secs(1)).unwrap();
            if let Request::Socket { body, .. } = &mut request {
                body.get_mut().end =
                    Some(Instant::now().checked_sub(Duration::from_secs(1)).unwrap());
            }
            client.write_all(b"{}").unwrap();
            if path == "/tenant" {
                assert_eq!(request.body().unwrap_err().kind(), io::ErrorKind::TimedOut);
            } else {
                assert_eq!(request.body().unwrap(), b"{}");
            }
        }
    }
}
