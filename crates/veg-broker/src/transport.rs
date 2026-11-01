//! Literal-loopback HTTP transport with exact first-byte accounting.
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use ureq::{
    Error,
    unversioned::transport::{
        Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, ShutdownHandle, Transport,
    },
};

#[derive(Debug)]
pub struct TrackedConnector(pub Arc<AtomicBool>);
impl Connector for TrackedConnector {
    type Out = TrackedTransport;
    fn connect(
        &self,
        details: &ConnectionDetails,
        _: Option<()>,
    ) -> Result<Option<Self::Out>, Error> {
        // Routing validation permits one literal loopback address only, no TLS/proxy.
        if details.timeout.after.is_zero() {
            return Err(Error::Timeout(details.timeout.reason));
        }
        let addr = details.addrs.first().ok_or(Error::ConnectionFailed)?;
        let timeout = details.timeout.not_zero().ok_or(Error::ConnectionFailed)?;
        let stream = Arc::new(TcpStream::connect_timeout(addr, *timeout)?);
        (details.register_shutdown)(Arc::downgrade(&stream) as std::sync::Weak<dyn ShutdownHandle>)?;
        Ok(Some(TrackedTransport {
            stream,
            buffers: LazyBuffers::new(
                details.config.input_buffer_size(),
                details.config.output_buffer_size(),
            ),
            sent: self.0.clone(),
        }))
    }
}
#[derive(Debug)]
pub struct TrackedTransport {
    stream: Arc<TcpStream>,
    buffers: LazyBuffers,
    sent: Arc<AtomicBool>,
}
fn write_tracked(
    mut write: impl FnMut(&[u8]) -> io::Result<usize>,
    mut bytes: &[u8],
    sent: &AtomicBool,
) -> io::Result<()> {
    while !bytes.is_empty() {
        match write(bytes) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => {
                sent.store(true, Ordering::Relaxed);
                bytes = &bytes[n..];
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
impl Transport for TrackedTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }
    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        let timeout = timeout.for_write();
        if timeout.after.is_zero() {
            return Err(Error::Timeout(timeout.reason));
        }
        let started = std::time::Instant::now();
        let budget = timeout.not_zero().map(|v| *v);
        write_tracked(
            |bytes| {
                let remaining = budget.map(|d| d.saturating_sub(started.elapsed()));
                if remaining.is_some_and(|d| d.is_zero()) {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                self.stream.set_write_timeout(remaining)?;
                (&*self.stream).write(bytes)
            },
            &self.buffers.output()[..amount],
            &self.sent,
        )?;
        Ok(())
    }
    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        let timeout = timeout.for_read();
        if timeout.after.is_zero() {
            return Err(Error::Timeout(timeout.reason));
        }
        self.stream
            .set_read_timeout(timeout.not_zero().map(|v| *v))?;
        let n = (&*self.stream).read(self.buffers.input_append_buf())?;
        self.buffers.input_appended(n);
        Ok(n > 0)
    }
    fn is_open(&mut self) -> bool {
        true
    } // One request per agent, no pooled reuse.
}
#[cfg(test)]
mod tests {
    use super::*;
    struct FailsAfter(usize);
    impl Write for FailsAfter {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            if self.0 == 0 {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            let n = self.0.min(b.len());
            self.0 -= n;
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    #[test]
    fn first_byte_distinguishes_release_from_partial_write() {
        for n in [0, 1] {
            let sent = AtomicBool::new(false);
            let mut writer = FailsAfter(n);
            assert!(write_tracked(|b| writer.write(b), b"request", &sent).is_err());
            assert_eq!(sent.load(Ordering::Relaxed), n > 0);
        }
    }
}
