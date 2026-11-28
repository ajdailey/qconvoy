//! One sender connection: connect, handshake, `WELCOME`, then one message at
//! a time.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use log::debug;
use qconvoy_proto::deadline::{Deadline, DeadlineKind};
use qconvoy_proto::frame::{Disposition, Offer};
use qconvoy_proto::id::MessageId;
use qconvoy_proto::key::Psk;
use qconvoy_proto::limits::{CHUNK_SIZE, chunk_len};
use qconvoy_proto::preamble::SUPPORTED;
use qconvoy_proto::sender::{Outcome, SenderAction, SenderOutput, SenderSession, SessionEnd};

use crate::cancel::CancelToken;
use crate::wire::{Conn, Input};
use crate::workers::Workers;

/// Chunks sent between checks for a receiver frame and for cancellation.
const POLL_EVERY: u64 = 32;

/// Why a connection could not be used.
#[derive(Debug, Clone)]
pub struct LinkError {
    /// True when a new connection can succeed without operator action.
    pub retry: bool,
    /// What failed, against which peer.
    pub text: String,
}

/// How one delivery attempt ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attempt {
    /// The state machine's outcome for the message.
    Done(Outcome),
    /// Canceled before `DIGEST`; `ABORT` with retain was sent.
    Canceled,
    /// Canceled after `DIGEST`, before the outcome.
    CanceledUnknown,
    /// The file changed size or could not be read during the attempt.
    SourceChanged(String),
}

/// Progress of the message in flight: bytes sent in this attempt, and the
/// chunk the attempt started from.
pub type Progress<'a> = &'a dyn Fn(u64, u64);

/// An established session.
pub struct Link {
    conn: Conn,
    session: SenderSession,
    peer: SocketAddr,
    ended: Option<SessionEnd>,
    accepted: Option<u64>,
    outcome: Option<Outcome>,
}

impl Link {
    /// Connects to `peer`, runs the handshake and waits for `WELCOME`, within
    /// the 15 s `WELCOME` deadline.
    pub fn connect(peer: &str, psk: &Psk, token: &CancelToken) -> Result<Link, LinkError> {
        let start = Instant::now();
        let limit = Deadline::new(DeadlineKind::Welcome, 0).after;
        let addrs: Vec<SocketAddr> = peer
            .to_socket_addrs()
            .map_err(|e| retryable(format!("resolve {peer}: {e}")))?
            .collect();
        let mut last_err = format!("resolve {peer}: no address");
        let mut stream = None;
        for addr in &addrs {
            let left = limit.saturating_sub(start.elapsed());
            if left.is_zero() {
                break;
            }
            match TcpStream::connect_timeout(addr, left) {
                Ok(s) => {
                    stream = Some((s, *addr));
                    break;
                }
                Err(e) => last_err = format!("connect {addr}: {e}"),
            }
        }
        let (stream, addr) = stream.ok_or_else(|| retryable(last_err))?;
        let conn = Conn::new(stream).map_err(|e| retryable(format!("{addr}: {e}")))?;
        let (session, preamble) = SenderSession::new(psk.clone(), SUPPORTED);
        let mut link = Link {
            conn,
            session,
            peer: addr,
            ended: None,
            accepted: None,
            outcome: None,
        };
        link.write(&preamble);
        while link.ended.is_none() {
            if token.is_canceled() {
                return Err(LinkError {
                    retry: false,
                    text: format!("{addr}: canceled"),
                });
            }
            if start.elapsed() >= limit {
                let out = link.session.deadline_expired();
                link.apply(out);
                break;
            }
            match link.conn.poll_preamble() {
                Ok(Some(pre)) => {
                    let out = link.session.on_preamble(&pre);
                    link.apply(out);
                    break;
                }
                Ok(None) => {}
                Err(e) => {
                    let out = link.session.connection_lost();
                    link.apply(out);
                    debug!("{addr}: {e}");
                }
            }
        }
        while link.ended.is_none()
            && link
                .session
                .machine()
                .is_none_or(|m| m.state() == qconvoy_proto::sender::SenderState::AwaitingWelcome)
        {
            if token.is_canceled() {
                return Err(LinkError {
                    retry: false,
                    text: format!("{addr}: canceled"),
                });
            }
            link.step(start, limit);
        }
        match link.ended {
            Some(end) => Err(LinkError {
                retry: end.retry(),
                text: format!("{addr}: {}", describe_end(&end)),
            }),
            None => Ok(link),
        }
    }

    /// The connected address.
    pub fn peer(&self) -> SocketAddr {
        self.peer
    }

    /// True while the session can carry another message.
    pub fn alive(&self) -> bool {
        self.ended.is_none()
    }

    /// Why the session ended, if it has.
    pub fn end(&self) -> Option<SessionEnd> {
        self.ended
    }

    fn write(&mut self, bytes: &[u8]) {
        if self.ended.is_some() {
            return;
        }
        if let Err(e) = self.conn.write(bytes) {
            debug!("{}: write failed: {e}", self.peer);
            let out = self.session.connection_lost();
            self.apply(out);
        }
    }

    fn apply(&mut self, out: Vec<SenderOutput>) {
        for o in out {
            match o {
                SenderOutput::Wire(bytes) => self.write(&bytes),
                SenderOutput::Act(SenderAction::Welcomed(_))
                | SenderOutput::Act(SenderAction::Send(_)) => {}
                SenderOutput::Act(SenderAction::Accepted { first_chunk }) => {
                    self.accepted = Some(first_chunk);
                }
                SenderOutput::Act(SenderAction::Outcome(o)) => self.outcome = Some(o),
                SenderOutput::Act(SenderAction::Ended(end)) => {
                    self.ended.get_or_insert(end);
                }
            }
        }
    }

    fn feed(&mut self, polled: io::Result<Option<Input>>) {
        let out = match polled {
            Ok(None) => return,
            Ok(Some(Input::Refusal(r))) => self.session.on_refusal(r),
            Ok(Some(Input::Message(m))) => self.session.on_message(&m),
            Err(e) => {
                debug!("{}: connection lost: {e}", self.peer);
                self.session.connection_lost()
            }
        };
        self.apply(out);
    }

    /// One tick of reading; expires the current deadline `limit` after `since`.
    fn step(&mut self, since: Instant, limit: Duration) {
        if since.elapsed() >= limit {
            let out = self.session.deadline_expired();
            self.apply(out);
            return;
        }
        let polled = self.conn.poll_input();
        self.feed(polled);
    }

    fn wait_reply(&mut self, token: &CancelToken, kind: DeadlineKind) -> bool {
        let since = Instant::now();
        let limit = Deadline::new(kind, 0).after;
        while self.outcome.is_none() && self.accepted.is_none() && self.ended.is_none() {
            if token.is_canceled() {
                return false;
            }
            self.step(since, limit);
        }
        true
    }

    /// Delivers one file under `id`: `OFFER`, chunks from the `ACCEPT`
    /// position, `DIGEST`, then the outcome.
    pub fn deliver(
        &mut self,
        id: MessageId,
        path: &Path,
        name: &str,
        workers: &Workers,
        token: &CancelToken,
        progress: Progress<'_>,
    ) -> Attempt {
        self.accepted = None;
        self.outcome = None;
        let mut file = match File::open(path) {
            Ok(f) => f,
            Err(e) => {
                return Attempt::SourceChanged(format!("open {}: {e}", crate::escape::path(path)));
            }
        };
        let size = match file.metadata() {
            Ok(m) => m.len(),
            Err(e) => {
                return Attempt::SourceChanged(format!("stat {}: {e}", crate::escape::path(path)));
            }
        };
        let offer = Offer {
            id,
            size,
            name: name.as_bytes().to_vec(),
            extras: Vec::new(),
        };
        match self.session.offer(offer) {
            Ok(wire) => self.write(&wire),
            Err(e) => return Attempt::SourceChanged(e.to_string()),
        }
        if !self.wait_reply(token, DeadlineKind::OfferReply) {
            return Attempt::Canceled;
        }
        let Some(first) = self.accepted.take() else {
            return self.finished();
        };
        if let Err(changed) = self.stream(&mut file, path, size, first, workers, token, progress) {
            return changed;
        }
        if self.ended.is_some() || self.outcome.is_some() {
            return self.finished();
        }
        let since = Instant::now();
        let limit = Deadline::new(DeadlineKind::Outcome, 0).after;
        while self.outcome.is_none() && self.ended.is_none() {
            if token.is_canceled() {
                self.ended = Some(SessionEnd::Closed);
                return Attempt::CanceledUnknown;
            }
            self.step(since, limit);
        }
        self.finished()
    }

    fn finished(&mut self) -> Attempt {
        let outcome = self.outcome.take().unwrap_or(Outcome::Retry(None));
        Attempt::Done(outcome)
    }

    #[allow(clippy::too_many_arguments)]
    fn stream(
        &mut self,
        file: &mut File,
        path: &Path,
        size: u64,
        first: u64,
        workers: &Workers,
        token: &CancelToken,
        progress: Progress<'_>,
    ) -> Result<(), Attempt> {
        let prefix = if first > 0 {
            Some(hash_on_second_read(path, workers)?)
        } else {
            None
        };
        let mut hasher = blake3::Hasher::new();
        file.seek(SeekFrom::Start(first * CHUNK_SIZE))
            .map_err(|e| {
                Attempt::SourceChanged(format!("seek {}: {e}", crate::escape::path(path)))
            })?;
        let mut buf = vec![0u8; CHUNK_SIZE as usize];
        let mut index = first;
        let mut sent = 0u64;
        while let Some(len) = chunk_len(size, index) {
            if (index - first).is_multiple_of(POLL_EVERY) {
                let polled = self.conn.poll_now();
                self.feed(polled);
                if self.ended.is_some() || self.outcome.is_some() {
                    return Ok(());
                }
                if token.is_canceled() {
                    self.abort(Disposition::Retain);
                    return Err(Attempt::Canceled);
                }
                progress(sent, first);
            }
            if let Err(e) = file.read_exact(&mut buf[..len]) {
                self.abort(Disposition::Discard);
                return Err(Attempt::SourceChanged(format!(
                    "read {}: {e}",
                    crate::escape::path(path)
                )));
            }
            if prefix.is_none() {
                hasher.update(&buf[..len]);
            }
            match self.session.data(&buf[..len]) {
                Ok(wire) => self.write(&wire),
                Err(e) => return Err(Attempt::SourceChanged(e.to_string())),
            }
            if self.ended.is_some() {
                return Ok(());
            }
            sent += len as u64;
            index += 1;
        }
        progress(sent, first);
        let hash = match prefix {
            None => *hasher.finalize().as_bytes(),
            Some(rx) => loop {
                match rx.recv_timeout(crate::wire::TICK) {
                    Ok(Ok(hash)) => break hash,
                    Ok(Err(e)) => {
                        self.abort(Disposition::Retain);
                        return Err(Attempt::SourceChanged(e));
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) if token.is_canceled() => {
                        self.abort(Disposition::Retain);
                        return Err(Attempt::Canceled);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        let polled = self.conn.poll_now();
                        self.feed(polled);
                        if self.ended.is_some() {
                            return Ok(());
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        self.abort(Disposition::Retain);
                        return Err(Attempt::SourceChanged("hash worker ended".into()));
                    }
                }
            },
        };
        match self.session.digest(hash) {
            Ok(wire) => self.write(&wire),
            Err(e) => return Err(Attempt::SourceChanged(e.to_string())),
        }
        Ok(())
    }

    fn abort(&mut self, disposition: Disposition) {
        if let Ok(wire) = self.session.abort(disposition) {
            self.write(&wire);
        }
    }

    /// Sends `CLOSE` when idle and closes the connection.
    pub fn close(mut self) {
        if self.ended.is_none()
            && let Ok(wire) = self.session.close()
        {
            self.write(&wire);
        }
        self.conn.finish();
    }
}

type HashResult = Result<[u8; 32], String>;

/// Hashes the whole file on a worker, through a second read, while the
/// caller sends the chunks after the resumed prefix.
fn hash_on_second_read(
    path: &Path,
    workers: &Workers,
) -> Result<mpsc::Receiver<HashResult>, Attempt> {
    let (tx, rx) = mpsc::channel();
    let path = path.to_path_buf();
    workers
        .spawn("prefix-hash", move |token| {
            let _ = tx.send(hash_file(&path, &token));
        })
        .map_err(|e| Attempt::SourceChanged(e.to_string()))?;
    Ok(rx)
}

/// The BLAKE3 hash of a whole file, stopping when `token` is canceled.
pub fn hash_file(path: &Path, token: &CancelToken) -> HashResult {
    let mut file =
        File::open(path).map_err(|e| format!("open {}: {e}", crate::escape::path(path)))?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        if token.is_canceled() {
            return Err("canceled".into());
        }
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("read {}: {e}", crate::escape::path(path)))?;
        if n == 0 {
            return Ok(*hasher.finalize().as_bytes());
        }
        hasher.update(&buf[..n]);
    }
}

fn retryable(text: String) -> LinkError {
    LinkError { retry: true, text }
}

/// Operator text for a session end.
pub fn describe_end(end: &SessionEnd) -> String {
    match end {
        SessionEnd::Closed => "closed".into(),
        SessionEnd::Refused(code) => format!("refused: {}", describe_code(*code)),
        SessionEnd::VersionRefused { listener, sender } => format!(
            "no common protocol version (receiver {}-{}, sender {}-{})",
            listener.lowest, listener.highest, sender.lowest, sender.highest
        ),
        SessionEnd::Sent(r) => format!("receiver broke the protocol ({r})"),
        SessionEnd::BadPeer => "not a QConvoy receiver, or the handshake failed".into(),
        SessionEnd::AuthFailed => "the receiver holds a different key".into(),
        SessionEnd::Lost => "connection lost".into(),
        SessionEnd::TimedOut(kind) => format!("timed out ({kind:?})"),
    }
}

/// A reason code's name, or its number when version 1 does not define it.
pub fn describe_code(code: qconvoy_proto::reason::ReasonCode) -> String {
    code.known().map_or_else(
        || format!("unknown reason 0x{:02x}", code.0),
        |r| r.name().to_string(),
    )
}
