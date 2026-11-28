//! A TCP connection with bounded, tick-sized reads.
//!
//! Every read waits at most one tick, so the thread that owns the connection
//! checks cancellation, deadlines and other sessions between reads. Partial
//! input is kept across ticks. The buffer never holds more than one maximal
//! frame plus one read.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::{Duration, Instant};

use qconvoy_proto::deadline::BLOCKED_WRITE;
use qconvoy_proto::framing::{Header, header};
use qconvoy_proto::preamble::Preamble;
use socket2::{SockRef, TcpKeepalive};

/// The longest a read waits before the owner regains control.
pub const TICK: Duration = Duration::from_millis(50);

/// Idle time before the first keepalive probe.
pub const KEEPALIVE_TIME: Duration = Duration::from_secs(30);
/// Time between keepalive probes.
pub const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(10);
/// Unanswered probes before the connection is dropped.
pub const KEEPALIVE_PROBES: u32 = 3;

const READ_SIZE: usize = 64 * 1024;

/// One input from the peer.
#[derive(Debug, PartialEq, Eq)]
pub enum Input {
    /// A cleartext refusal and its reason byte.
    Refusal(u8),
    /// A Noise message, without its length.
    Message(Vec<u8>),
}

/// A connected socket and the bytes read from it that are not yet consumed.
pub struct Conn {
    stream: TcpStream,
    buf: Vec<u8>,
    eof: bool,
}

impl Conn {
    /// Sets `TCP_NODELAY`, `SO_KEEPALIVE` ([`KEEPALIVE_TIME`],
    /// [`KEEPALIVE_INTERVAL`], [`KEEPALIVE_PROBES`]), the tick read timeout
    /// and the blocked-write deadline.
    pub fn new(stream: TcpStream) -> io::Result<Conn> {
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        SockRef::from(&stream).set_tcp_keepalive(
            &TcpKeepalive::new()
                .with_time(KEEPALIVE_TIME)
                .with_interval(KEEPALIVE_INTERVAL)
                .with_retries(KEEPALIVE_PROBES),
        )?;
        stream.set_read_timeout(Some(TICK))?;
        stream.set_write_timeout(Some(BLOCKED_WRITE))?;
        Ok(Conn {
            stream,
            buf: Vec::with_capacity(2 * READ_SIZE),
            eof: false,
        })
    }

    /// The socket, for [`std::net::TcpStream::peer_addr`] and shutdown from another thread.
    pub fn stream(&self) -> &TcpStream {
        &self.stream
    }

    /// Reads for at most one tick. `Ok(false)` at end of stream.
    fn fill(&mut self) -> io::Result<bool> {
        if self.eof {
            return Ok(false);
        }
        let mut scratch = [0u8; READ_SIZE];
        match self.stream.read(&mut scratch) {
            Ok(0) => {
                self.eof = true;
                Ok(false)
            }
            Ok(n) => {
                self.buf.extend_from_slice(&scratch[..n]);
                Ok(true)
            }
            Err(e) if is_timeout(&e) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(true),
            Err(e) => Err(e),
        }
    }

    /// The 8-byte preamble, `Ok(None)` while incomplete; end of stream is `UnexpectedEof`.
    pub fn poll_preamble(&mut self) -> io::Result<Option<Preamble>> {
        if self.buf.len() < 8 && !self.fill()? {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if self.buf.len() < 8 {
            return Ok(None);
        }
        let mut pre = [0u8; 8];
        pre.copy_from_slice(&self.buf[..8]);
        self.buf.drain(..8);
        Ok(Some(pre))
    }

    /// The next whole input, `Ok(None)` while incomplete; end of stream is `UnexpectedEof`.
    pub fn poll_input(&mut self) -> io::Result<Option<Input>> {
        if let Some(input) = self.take_input() {
            return Ok(Some(input));
        }
        if !self.fill()? {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(self.take_input())
    }

    /// Whether a whole input is buffered or arrives without blocking.
    pub fn poll_now(&mut self) -> io::Result<Option<Input>> {
        if let Some(input) = self.take_input() {
            return Ok(Some(input));
        }
        self.stream.set_nonblocking(true)?;
        let filled = self.fill();
        self.stream.set_nonblocking(false)?;
        if !filled? {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(self.take_input())
    }

    fn take_input(&mut self) -> Option<Input> {
        if self.buf.len() < 2 {
            return None;
        }
        match header([self.buf[0], self.buf[1]]) {
            Header::Refusal if self.buf.len() >= 3 => {
                let reason = self.buf[2];
                self.buf.drain(..3);
                Some(Input::Refusal(reason))
            }
            Header::Message(len) if self.buf.len() >= 2 + len => {
                let msg = self.buf[2..2 + len].to_vec();
                self.buf.drain(..2 + len);
                Some(Input::Message(msg))
            }
            _ => None,
        }
    }

    /// Writes `bytes`; a write blocked past the deadline fails.
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)
    }

    /// Shuts down the write side and reads until end of stream or 1 s, so a
    /// final `ERROR`, refusal or `CLOSE` is not lost to a reset.
    pub fn finish(mut self) {
        let _ = self.stream.shutdown(Shutdown::Write);
        let end = Instant::now() + Duration::from_secs(1);
        while Instant::now() < end {
            self.buf.clear();
            match self.fill() {
                Ok(true) => {}
                _ => break,
            }
        }
    }
}

fn is_timeout(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}
