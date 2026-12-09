//! One sender connection: connect, handshake, `WELCOME`, then one message at
//! a time.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use log::debug;
use qconvoy_proto::admission::{AdmissionKey, WINDOW_MS};
use qconvoy_proto::deadline::{Deadline, DeadlineKind};
use qconvoy_proto::frame::{Disposition, Offer};
use qconvoy_proto::id::MessageId;
use qconvoy_proto::key::Psk;
use qconvoy_proto::limits::{CHUNK_SIZE, chunk_len};
use qconvoy_proto::preamble::SUPPORTED;
use qconvoy_proto::reason::Reason;
use qconvoy_proto::sender::{Outcome, SenderAction, SenderOutput, SenderSession, SessionEnd};

use super::Item;
use super::verify;
use crate::cancel::CancelToken;
use crate::clock::now_ms;
use crate::source::{self, Stamp};
use crate::wire::{Conn, Input};
use crate::workers::Workers;

/// One chunk: `CHUNK_SIZE` as a buffer length.
const CHUNK_BYTES: usize = 32_768;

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
    /// The file changed or could not be read during the attempt.
    SourceChanged(String),
    /// `ACK` carried a hash other than the sender's: the id landed with other
    /// content. The message is finished and the source is kept.
    Conflict(String),
    /// The path names nothing, a link, a non-regular file or a file other
    /// than the one chosen, or access to it is denied; nothing was offered
    /// and the item is not retried.
    Unusable(String),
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
    digest: Option<[u8; 32]>,
    sent: Option<Stamp>,
}

impl Link {
    /// Connects to `peer`, writes the preamble and admission block in one
    /// write, runs the handshake and waits for `WELCOME`, within the 15 s
    /// `WELCOME` deadline.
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
                Err(e) => {
                    last_err = match crate::platform::connect_hint(addr, &e) {
                        Some(hint) => format!("connect {addr}: {e}; {hint}"),
                        None => format!("connect {addr}: {e}"),
                    }
                }
            }
        }
        let (stream, addr) = stream.ok_or_else(|| retryable(last_err))?;
        let conn = Conn::new(stream).map_err(|e| retryable(format!("{addr}: {e}")))?;
        let nonce = crate::clock::nonce().map_err(|e| LinkError {
            retry: false,
            text: format!("random source: {e}"),
        })?;
        let (session, preamble) = SenderSession::new(psk.clone(), SUPPORTED);
        let flight = AdmissionKey::new(psk).first_flight(&preamble, now_ms(), &nonce);
        let mut link = Link {
            conn,
            session,
            peer: addr,
            ended: None,
            accepted: None,
            outcome: None,
            digest: None,
            sent: None,
        };
        link.write(&flight);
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

    /// The stamp of the file the last [`Self::deliver`] reported landed.
    pub fn sent(&self) -> Option<Stamp> {
        self.sent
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
                    if self.ended.is_none() {
                        debug!("{}: session ended: {}", self.peer, describe_end(&end));
                    }
                    self.ended.get_or_insert(end);
                }
            }
        }
    }

    /// Reads one input, without blocking when `now`, and hands it to the session.
    fn feed(&mut self, now: bool) {
        let polled = if now {
            self.conn.poll_now()
        } else {
            self.conn.poll_input()
        };
        let out = match polled {
            Ok(None) => return,
            Ok(Some(Input::Refusal(r))) => self.session.on_refusal(r),
            Ok(Some(Input::Message(m))) => {
                let out = self.session.on_message(m);
                let lost = SenderOutput::Act(SenderAction::Ended(SessionEnd::Lost));
                if out.contains(&lost) {
                    debug!("{}: a frame failed to decrypt", self.peer);
                }
                out
            }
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
        self.feed(false);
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
    /// position, `DIGEST`, then the outcome. Every open of the source goes
    /// through [`crate::source::open`] against `item.file`. `DIGEST` is sent
    /// only when the read ended at the offered size and the file's [`Stamp`]
    /// is unchanged since the offer; a landed outcome only when the `ACK`
    /// hash equals the sender's.
    pub fn deliver(
        &mut self,
        id: MessageId,
        item: &Item,
        workers: &Workers,
        token: &CancelToken,
        progress: Progress<'_>,
    ) -> Attempt {
        self.accepted = None;
        self.outcome = None;
        self.digest = None;
        self.sent = None;
        let path = item.path.as_path();
        let mut file = match source::open(path, item.file) {
            Ok(f) => f,
            Err(e) if source::is_replaced(&e) => {
                return Attempt::Unusable(format!("{}: {e}", crate::escape::path(path)));
            }
            Err(e) if source::is_denied_or_missing(&e) => {
                return Attempt::Unusable(format!("open {}: {e}", crate::escape::path(path)));
            }
            Err(e) => {
                return Attempt::SourceChanged(format!("open {}: {e}", crate::escape::path(path)));
            }
        };
        let stamp = match Stamp::of(&file) {
            Ok(s) => s,
            Err(e) => {
                return Attempt::SourceChanged(format!("stat {}: {e}", crate::escape::path(path)));
            }
        };
        let size = stamp.size;
        let offer = Offer {
            id,
            size,
            name: item.name.as_bytes().to_vec(),
            extras: Vec::new(),
        };
        match self.session.offer(offer) {
            Ok(wire) => self.write(&wire),
            Err(e) => return Attempt::SourceChanged(e.to_string()),
        }
        crate::oplog::start(self.peer, "sending", id, item.name.as_bytes(), size);
        if !self.wait_reply(token, DeadlineKind::OfferReply) {
            return Attempt::Canceled;
        }
        let Some(first) = self.accepted.take() else {
            return self.finished(&mut file, &stamp, token);
        };
        crate::oplog::resume(self.peer, id, first, size);
        if let Err(changed) = self.stream(&mut file, item, &stamp, first, workers, token, progress)
        {
            return changed;
        }
        if self.ended.is_some() || self.outcome.is_some() {
            return self.finished(&mut file, &stamp, token);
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
        self.finished(&mut file, &stamp, token)
    }

    /// The outcome of the attempt. A landed outcome is checked against the
    /// `DIGEST` hash, or for a file landed earlier against a hash of the
    /// open file.
    fn finished(&mut self, file: &mut File, stamp: &Stamp, token: &CancelToken) -> Attempt {
        let outcome = self.outcome.take().unwrap_or(Outcome::Retry(None));
        if let Outcome::Landed { name, hash, .. } = &outcome {
            if let Err(failed) = verify::landed(name, hash, self.digest, file, stamp, token) {
                return failed;
            }
            self.sent = Some(*stamp);
        }
        Attempt::Done(outcome)
    }

    #[allow(clippy::too_many_arguments)]
    fn stream(
        &mut self,
        file: &mut File,
        item: &Item,
        stamp: &Stamp,
        first: u64,
        workers: &Workers,
        token: &CancelToken,
        progress: Progress<'_>,
    ) -> Result<(), Attempt> {
        let path = item.path.as_path();
        let size = stamp.size;
        let prefix = if first > 0 {
            Some(hash_on_second_read(item, size, workers)?)
        } else {
            None
        };
        let mut hasher = blake3::Hasher::new();
        file.seek(SeekFrom::Start(first.saturating_mul(CHUNK_SIZE)))
            .map_err(|e| {
                Attempt::SourceChanged(format!("seek {}: {e}", crate::escape::path(path)))
            })?;
        let mut buf = vec![0u8; CHUNK_BYTES];
        let mut wire = Vec::new();
        let mut index = first;
        let mut sent = 0u64;
        while let Some(len) = chunk_len(size, index) {
            if index.saturating_sub(first).is_multiple_of(POLL_EVERY) {
                self.feed(true);
                if self.ended.is_some() || self.outcome.is_some() {
                    return Ok(());
                }
                if token.is_canceled() {
                    self.abort(Disposition::Retain);
                    return Err(Attempt::Canceled);
                }
                progress(sent, first);
            }
            let Some(chunk) = buf.get_mut(..len) else {
                return Err(Attempt::SourceChanged(
                    "chunk longer than the buffer".into(),
                ));
            };
            if let Err(e) = file.read_exact(chunk) {
                self.abort(Disposition::Discard);
                return Err(Attempt::SourceChanged(format!(
                    "read {}: {e}",
                    crate::escape::path(path)
                )));
            }
            if prefix.is_none() {
                hasher.update(chunk);
            }
            match self.session.data(chunk, &mut wire) {
                Ok(()) => self.write(&wire),
                Err(e) => return Err(Attempt::SourceChanged(e.to_string())),
            }
            if self.ended.is_some() {
                return Ok(());
            }
            sent = sent.saturating_add(u64::try_from(len).unwrap_or(u64::MAX));
            index = index.saturating_add(1);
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
                        self.feed(true);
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
        if let Err(e) = verify::at_end(file, stamp) {
            self.abort(Disposition::Discard);
            return Err(Attempt::SourceChanged(format!(
                "{}: {e}",
                crate::escape::path(path)
            )));
        }
        match self.session.digest(hash) {
            Ok(wire) => self.write(&wire),
            Err(e) => return Err(Attempt::SourceChanged(e.to_string())),
        }
        self.digest = Some(hash);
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

/// Hashes the whole file on a worker, through a second open checked against
/// the item's identity, while the caller sends the chunks after the resumed
/// prefix. A read that does not end at `size` fails.
fn hash_on_second_read(
    item: &Item,
    size: u64,
    workers: &Workers,
) -> Result<mpsc::Receiver<HashResult>, Attempt> {
    let (tx, rx) = mpsc::channel();
    let path = item.path.clone();
    let expect = item.file;
    workers
        .spawn("prefix-hash", move |token| {
            let shown = crate::escape::path(&path);
            let hashed = source::open(&path, expect)
                .map_err(|e| format!("open {shown}: {e}"))
                .and_then(|mut f| {
                    verify::hash_to_end(&mut f, &token).map_err(|e| format!("read {shown}: {e}"))
                })
                .and_then(|(hash, len)| {
                    (len == size)
                        .then_some(hash)
                        .ok_or_else(|| format!("{shown}: read {len} bytes, offered {size}"))
                });
            let _ = tx.send(hashed);
        })
        .map_err(|e| Attempt::SourceChanged(e.to_string()))?;
    Ok(rx)
}

/// The BLAKE3 hash of a whole file, stopping when `token` is canceled.
pub fn hash_file(path: &Path, token: &CancelToken) -> HashResult {
    let shown = crate::escape::path(path);
    let mut file = File::open(path).map_err(|e| format!("open {shown}: {e}"))?;
    verify::hash_to_end(&mut file, token)
        .map(|(hash, _)| hash)
        .map_err(|e| {
            if e == "canceled" {
                e
            } else {
                format!("read {shown}: {e}")
            }
        })
}

fn retryable(text: String) -> LinkError {
    LinkError { retry: true, text }
}

/// Operator text for a session end.
pub fn describe_end(end: &SessionEnd) -> String {
    match end {
        SessionEnd::Closed => "closed".into(),
        SessionEnd::Refused(code) => match code.known() {
            Some(Reason::AuthFailed) => {
                "refused: AUTH_FAILED, the receiver holds a different key".into()
            }
            Some(Reason::ClockSkew) => format!(
                "refused: CLOCK_SKEW, this clock and the receiver's differ by more than {} minutes",
                WINDOW_MS / 60_000
            ),
            _ => format!("refused: {}", describe_code(*code)),
        },
        SessionEnd::VersionRefused { receiver, sender } => format!(
            "no common protocol version (receiver {}-{}, sender {}-{})",
            receiver.lowest, receiver.highest, sender.lowest, sender.highest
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
