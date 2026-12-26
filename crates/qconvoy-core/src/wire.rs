//! A TCP connection with bounded, tick-sized reads.
//!
//! Every read waits at most one tick, so the thread that owns the connection
//! checks cancellation, deadlines and other sessions between reads. Partial
//! input is kept across ticks. The buffer never holds more than one maximal
//! frame plus one read. An input borrows the buffer; consumed bytes are
//! dropped at the next read, so a frame is not copied out of it.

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

#[cfg(test)]
thread_local! {
    /// Reads made by [`Conn::finish`] on this thread.
    static FINISH_READS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// One input from the peer.
#[derive(Debug, PartialEq, Eq)]
pub enum Input<'a> {
    /// A cleartext refusal and its reason byte.
    Refusal(u8),
    /// A Noise message, without its length.
    Message(&'a [u8]),
}

/// Where the next whole input lies in the buffer.
#[derive(Clone, Copy)]
enum Next {
    Refusal(u8),
    Message(usize, usize),
}

/// A connected socket and the bytes read from it; `buf[start..]` is not yet
/// consumed.
pub struct Conn {
    stream: TcpStream,
    buf: Vec<u8>,
    start: usize,
    eof: bool,
    /// Set by the first write; [`Conn::finish`] waits for the peer only after one.
    wrote: bool,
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
            start: 0,
            eof: false,
            wrote: false,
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
        self.buf.drain(..self.start);
        self.start = 0;
        let mut scratch = [0u8; READ_SIZE];
        match self.stream.read(&mut scratch) {
            Ok(0) => {
                self.eof = true;
                Ok(false)
            }
            Ok(n) => {
                self.buf
                    .extend_from_slice(scratch.get(..n).unwrap_or_default());
                Ok(true)
            }
            Err(e) if is_timeout(&e) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(true),
            Err(e) => Err(e),
        }
    }

    /// The 8-byte preamble, `Ok(None)` while incomplete; end of stream is `UnexpectedEof`.
    pub fn poll_preamble(&mut self) -> io::Result<Option<Preamble>> {
        if self.unread().len() < 8 && !self.fill()? {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let Some(pre) = self.unread().first_chunk::<8>().copied() else {
            return Ok(None);
        };
        self.start = self.start.saturating_add(8);
        Ok(Some(pre))
    }

    /// The next whole input, `Ok(None)` while incomplete; end of stream is `UnexpectedEof`.
    pub fn poll_input(&mut self) -> io::Result<Option<Input<'_>>> {
        let next = match self.next() {
            Some(next) => Some(next),
            None => {
                if !self.fill()? {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                self.next()
            }
        };
        Ok(next.map(|n| self.take(n)))
    }

    /// Whether a whole input is buffered or arrives without blocking.
    pub fn poll_now(&mut self) -> io::Result<Option<Input<'_>>> {
        let next = match self.next() {
            Some(next) => Some(next),
            None => {
                self.stream.set_nonblocking(true)?;
                let filled = self.fill();
                self.stream.set_nonblocking(false)?;
                if !filled? {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                self.next()
            }
        };
        Ok(next.map(|n| self.take(n)))
    }

    fn unread(&self) -> &[u8] {
        self.buf.get(self.start..).unwrap_or_default()
    }

    fn next(&self) -> Option<Next> {
        let unread = self.unread();
        match header(*unread.first_chunk::<2>()?) {
            Header::Refusal => unread.get(2).map(|r| Next::Refusal(*r)),
            Header::Message(len) => {
                let end = len.checked_add(2)?;
                unread.get(..end)?;
                Some(Next::Message(
                    self.start.saturating_add(2),
                    self.start.saturating_add(end),
                ))
            }
        }
    }

    fn take(&mut self, next: Next) -> Input<'_> {
        match next {
            Next::Refusal(reason) => {
                self.start = self.start.saturating_add(3);
                Input::Refusal(reason)
            }
            Next::Message(from, to) => {
                self.start = to;
                Input::Message(self.buf.get(from..to).unwrap_or_default())
            }
        }
    }

    /// Writes `bytes`; a write blocked past the deadline fails.
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.wrote = true;
        self.stream.write_all(bytes)
    }

    /// Shuts down the write side and, after any write, reads until end of
    /// stream or 1 s, so a final `ERROR`, refusal or `CLOSE` is not lost to a
    /// reset. With nothing written it returns at once.
    pub fn finish(mut self) {
        let _ = self.stream.shutdown(Shutdown::Write);
        if !self.wrote {
            return;
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(1) {
            self.buf.clear();
            self.start = 0;
            #[cfg(test)]
            FINISH_READS.with(|n| n.set(n.get() + 1));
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::net::TcpListener;

    use super::*;

    fn pair() -> (TcpStream, Conn) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        (client, Conn::new(server).unwrap())
    }

    fn poll(conn: &mut Conn) -> Option<Vec<u8>> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            match conn.poll_input().unwrap() {
                Some(Input::Message(m)) => return Some(m.to_vec()),
                Some(Input::Refusal(r)) => return Some(vec![0xff, r]),
                None => {}
            }
        }
        None
    }

    #[test]
    fn inputs_split_and_joined_across_reads_come_out_whole_and_in_order() {
        let (mut peer, mut conn) = pair();
        let big = vec![9u8; 65_535];
        let mut bytes = vec![0, 3, 1, 2, 3, 0xff, 0xff];
        bytes.extend_from_slice(&big);
        bytes.extend_from_slice(&[0, 1, 4, 0, 0, 0x02]);
        let (head, tail) = bytes.split_at(40_000);
        peer.write_all(&bytes[..8]).unwrap();
        assert_eq!(poll(&mut conn), Some(vec![1, 2, 3]));
        peer.write_all(&head[8..]).unwrap();
        peer.write_all(tail).unwrap();
        assert_eq!(poll(&mut conn), Some(big));
        assert_eq!(poll(&mut conn), Some(vec![4]));
        assert_eq!(poll(&mut conn), Some(vec![0xff, 0x02]));
        drop(peer);
        let start = Instant::now();
        let ended = loop {
            match conn.poll_input() {
                Err(e) => break e.kind(),
                Ok(_) => assert!(start.elapsed() < Duration::from_secs(5)),
            }
        };
        assert_eq!(ended, io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn finish_waits_for_the_peer_only_after_a_write() {
        let (_quiet, conn) = pair();
        conn.finish();
        assert_eq!(FINISH_READS.with(std::cell::Cell::get), 0, "no wait");
        let (_quiet, mut conn) = pair();
        conn.write(b"x").unwrap();
        let start = Instant::now();
        conn.finish();
        assert!(start.elapsed() >= Duration::from_secs(1), "the 1 s wait");
        assert!(FINISH_READS.with(std::cell::Cell::get) > 0, "reads counted");
    }

    #[test]
    fn a_preamble_then_a_frame_in_one_read() {
        let (mut peer, mut conn) = pair();
        peer.write_all(b"QCNVY\x00\x01\x01\x00\x02\xaa\xbb")
            .unwrap();
        let start = Instant::now();
        let pre = loop {
            if let Some(p) = conn.poll_preamble().unwrap() {
                break p;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
        };
        assert_eq!(&pre, b"QCNVY\x00\x01\x01");
        assert_eq!(poll(&mut conn), Some(vec![0xaa, 0xbb]));
    }
}
