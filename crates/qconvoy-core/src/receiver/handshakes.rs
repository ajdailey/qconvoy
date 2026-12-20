//! Admission of connections still in the preamble or handshake, the cause of
//! a failed handshake, and the rate of the WARN lines for both.

use std::collections::HashMap;
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use qconvoy_proto::framing::{Header, header};
use qconvoy_proto::reason::Reason;
use qconvoy_proto::receiver::{Action, ReceiverOutput};

use super::describe::{MALFORMED_PREAMBLE, describe_reason};

/// Connections in the preamble or handshake at once. The default session
/// limit, so every default session can reconnect together after a restart.
pub const MAX_HANDSHAKES: usize = 16;

/// Connections in the preamble or handshake at once from one source: an
/// IPv4 address or an IPv6 /64. One host floods no more than this many of
/// [`MAX_HANDSHAKES`].
pub const MAX_HANDSHAKES_PER_SOURCE: usize = 4;

/// The window of the WARN rate limits.
pub(crate) const WARN_WINDOW: Duration = Duration::from_secs(60);

/// WARN lines for failed handshakes per [`WARN_WINDOW`]; the rest are counted.
pub const FAILURE_WARNS: u32 = 10;

/// WARN lines for connections closed at accept per [`WARN_WINDOW`].
pub(crate) const REFUSAL_WARNS: u32 = 1;

/// The limit a connection met at accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Limit {
    Connections(usize),
    Handshakes(usize),
    PerSource(usize),
}

impl fmt::Display for Limit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Limit::Connections(n) => write!(f, "connection limit {n} reached"),
            Limit::Handshakes(n) => write!(f, "handshake limit {n} reached"),
            Limit::PerSource(n) => write!(f, "handshake limit {n} per source reached"),
        }
    }
}

/// The source a per-source count is kept for.
fn source(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => {
            let mut octets = v6.octets();
            octets[8..].fill(0);
            IpAddr::from(octets)
        }
        v4 => v4,
    }
}

#[derive(Default)]
struct Counts {
    total: usize,
    by_source: HashMap<IpAddr, usize>,
}

/// Counts of connections in the preamble or handshake, in total and per
/// source. The map holds at most `total` entries.
pub(crate) struct Handshakes {
    total: usize,
    per_source: usize,
    counts: Mutex<Counts>,
}

impl Handshakes {
    pub fn new(total: usize, per_source: usize) -> Arc<Handshakes> {
        Arc::new(Handshakes {
            total,
            per_source,
            counts: Mutex::new(Counts::default()),
        })
    }

    /// Counts a connection from `ip`, or names the limit it meets.
    pub fn enter(self: &Arc<Self>, ip: IpAddr) -> Result<Ticket, Limit> {
        let key = source(ip);
        let mut c = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        if c.total >= self.total {
            return Err(Limit::Handshakes(self.total));
        }
        let n = c.by_source.entry(key).or_insert(0);
        if *n >= self.per_source {
            return Err(Limit::PerSource(self.per_source));
        }
        *n = n.saturating_add(1);
        c.total = c.total.saturating_add(1);
        Ok(Ticket {
            gate: Arc::clone(self),
            key,
        })
    }

    #[cfg(test)]
    fn total(&self) -> usize {
        self.counts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .total
    }
}

/// One counted connection; dropping it, at authentication or at the end of
/// the connection, uncounts it.
pub(crate) struct Ticket {
    gate: Arc<Handshakes>,
    key: IpAddr,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut c = self
            .gate
            .counts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        c.total = c.total.saturating_sub(1);
        if let Some(n) = c.by_source.get_mut(&self.key) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                c.by_source.remove(&self.key);
            }
        }
    }
}

/// The cause of a handshake that ended in `out`: the reason of the cleartext
/// refusal sent, else `fallback`. `None` when `out` does not close.
pub(crate) fn failure(out: &[ReceiverOutput], fallback: &str) -> Option<String> {
    let closes = out
        .iter()
        .any(|o| matches!(o, ReceiverOutput::Act(Action::Close)));
    if !closes {
        return None;
    }
    let refused = out.iter().find_map(|o| match o {
        ReceiverOutput::Wire(b) => match b.as_slice() {
            [h0, h1, code] if header([*h0, *h1]) == Header::Refusal => Reason::from_code(*code),
            _ => None,
        },
        _ => None,
    });
    Some(refused.map_or_else(|| fallback.into(), describe_reason))
}

/// The cause of a preamble answered by `out` that closes: a receiver
/// preamble sent means no common version.
pub(crate) fn preamble_cause(out: &[ReceiverOutput]) -> String {
    if out.iter().any(|o| matches!(o, ReceiverOutput::Wire(_))) {
        describe_reason(Reason::VersionUnsupported)
    } else {
        MALFORMED_PREAMBLE.into()
    }
}

/// Up to `per_window` WARN lines per [`WARN_WINDOW`]; later events in the
/// window are counted, and the count is reported once the window ends.
pub(crate) struct WarnRate {
    per_window: u32,
    window: Option<Instant>,
    logged: u32,
    suppressed: u64,
}

impl WarnRate {
    pub fn new(per_window: u32) -> WarnRate {
        WarnRate {
            per_window,
            window: None,
            logged: 0,
            suppressed: 0,
        }
    }

    /// True when the event at `now` gets a WARN line; else it is counted.
    pub fn admit(&mut self, now: Instant) -> bool {
        if self
            .window
            .is_none_or(|start| now.saturating_duration_since(start) >= WARN_WINDOW)
        {
            self.window = Some(now);
            self.logged = 0;
        }
        if self.logged < self.per_window {
            self.logged = self.logged.saturating_add(1);
            true
        } else {
            self.suppressed = self.suppressed.saturating_add(1);
            false
        }
    }

    /// The count of events left without a line, once their window has
    /// ended at `now`; it is reported once.
    pub fn take_suppressed(&mut self, now: Instant) -> Option<u64> {
        let ended = self
            .window
            .is_some_and(|start| now.saturating_duration_since(start) >= WARN_WINDOW);
        if !ended || self.suppressed == 0 {
            return None;
        }
        Some(std::mem::take(&mut self.suppressed))
    }
}

/// `peer` as a log line shows it.
pub(crate) fn shown(peer: SocketAddr) -> String {
    crate::escape::escape(peer.to_string().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn a_source_past_its_cap_is_refused_and_others_still_enter() {
        let g = Handshakes::new(5, 2);
        let a1 = g.enter(ip("192.0.2.1")).unwrap();
        let _a2 = g.enter(ip("192.0.2.1")).unwrap();
        assert_eq!(g.enter(ip("192.0.2.1")).err(), Some(Limit::PerSource(2)));
        let _b = g.enter(ip("192.0.2.2")).unwrap();
        drop(a1);
        let _a3 = g.enter(ip("192.0.2.1")).unwrap();
        assert_eq!(g.total(), 3);
    }

    #[test]
    fn the_total_cap_refuses_every_source() {
        let g = Handshakes::new(2, 2);
        let held = [g.enter(ip("192.0.2.1")), g.enter(ip("192.0.2.2"))];
        assert!(held.iter().all(Result::is_ok));
        assert_eq!(g.enter(ip("192.0.2.3")).err(), Some(Limit::Handshakes(2)));
        drop(held);
        assert_eq!(g.total(), 0);
        assert!(g.counts.lock().unwrap().by_source.is_empty());
    }

    #[test]
    fn an_ipv6_64_is_one_source_and_a_mapped_ipv4_is_its_address() {
        let g = Handshakes::new(10, 1);
        let _a = g.enter(ip("2001:db8:1:2::1")).unwrap();
        assert!(g.enter(ip("2001:db8:1:2:ffff::9")).is_err());
        assert!(g.enter(ip("2001:db8:1:3::1")).is_ok());
        let _v4 = g.enter(ip("192.0.2.7")).unwrap();
        assert!(g.enter(ip("::ffff:192.0.2.7")).is_err());
    }

    #[test]
    fn the_cause_is_the_refusal_sent_else_the_fallback() {
        let close = ReceiverOutput::Act(Action::Close);
        let refusal =
            ReceiverOutput::Wire(qconvoy_proto::framing::refusal(Reason::AuthFailed).to_vec());
        assert_eq!(
            failure(&[refusal, close.clone()], "x").as_deref(),
            Some("the sender holds a different key (AUTH_FAILED)")
        );
        let preamble = ReceiverOutput::Wire(vec![0; 8]);
        let version = preamble_cause(std::slice::from_ref(&preamble));
        assert!(version.ends_with("(VERSION_UNSUPPORTED)"), "{version}");
        assert_eq!(
            failure(&[preamble.clone(), close.clone()], &version),
            Some(version)
        );
        assert_eq!(preamble_cause(&[]), "not a QConvoy sender");
        assert_eq!(
            failure(&[close], "connection closed").as_deref(),
            Some("connection closed")
        );
        assert_eq!(failure(&[preamble], "x"), None);
    }

    #[test]
    fn warn_lines_are_capped_per_window_and_the_rest_reported_once() {
        let t0 = Instant::now();
        let mut r = WarnRate::new(2);
        assert!(r.admit(t0));
        assert!(r.admit(t0));
        for _ in 0..5 {
            assert!(!r.admit(t0 + Duration::from_secs(1)));
        }
        assert_eq!(r.take_suppressed(t0 + Duration::from_secs(59)), None);
        let later = t0 + WARN_WINDOW;
        assert_eq!(r.take_suppressed(later), Some(5));
        assert_eq!(r.take_suppressed(later), None);
        assert!(r.admit(later));
        assert!(r.admit(later));
        assert!(!r.admit(later));
    }
}
