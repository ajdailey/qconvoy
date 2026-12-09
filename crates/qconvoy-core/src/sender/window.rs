//! [`RetryWindow`], how long the sender keeps retrying one file without
//! progress.

use std::time::{Duration, Instant};

/// The retry window of one file. It restarts when an attempt resumes from a
/// later chunk than every earlier attempt, that is, when the receiver has
/// confirmed more of the file. The receiver confirms a position only in its
/// reply to the next offer, so an attempt that sent data is granted one more
/// attempt past the window; the next grant needs a confirmed advance first.
pub(super) struct RetryWindow {
    start: Instant,
    best: Option<u64>,
    grant: bool,
}

/// What one failed attempt showed: the chunk it resumed from, if it reached
/// the stream, and the bytes it sent.
#[derive(Clone, Copy, Default)]
pub(super) struct Seen {
    pub first: Option<u64>,
    pub sent: u64,
}

impl RetryWindow {
    pub(super) fn new(now: Instant) -> RetryWindow {
        RetryWindow {
            start: now,
            best: None,
            grant: true,
        }
    }

    /// Time since the window started at `now`.
    pub(super) fn spent(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.start)
    }

    /// Records a failed attempt and returns whether the file is given up:
    /// the next attempt, `wait` from `now`, would start past `limit` from the
    /// window's start and no grant applies. `restarted` is set when the
    /// attempt confirmed progress, so the caller resets its backoff.
    pub(super) fn failed(
        &mut self,
        now: Instant,
        seen: Seen,
        wait: Duration,
        limit: Duration,
    ) -> Verdict {
        let advanced = match (seen.first, self.best) {
            (Some(f), Some(b)) => f > b,
            _ => false,
        };
        if seen.first.is_some() {
            self.best = self.best.max(seen.first);
        }
        if advanced {
            self.start = now;
            self.grant = true;
        }
        if seen.sent > 0 && self.grant {
            self.grant = false;
            return Verdict::Retry {
                restarted: advanced,
            };
        }
        if now
            .saturating_duration_since(self.start)
            .saturating_add(wait)
            > limit
        {
            Verdict::GiveUp
        } else {
            Verdict::Retry {
                restarted: advanced,
            }
        }
    }
}

/// `d` in seconds with one decimal, as `31.0s`.
pub(super) fn secs(d: Duration) -> String {
    format!("{:.1}s", d.as_secs_f64())
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Retry { restarted: bool },
    GiveUp,
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_secs(60);
    const WAIT: Duration = Duration::from_secs(1);

    fn at(t0: Instant, secs: u64) -> Instant {
        t0 + Duration::from_secs(secs)
    }

    fn seen(first: Option<u64>, sent: u64) -> Seen {
        Seen { first, sent }
    }

    #[test]
    fn a_cut_after_the_window_is_retried_and_its_resume_restarts_the_window() {
        let t0 = Instant::now();
        let mut w = RetryWindow::new(t0);
        // 90 s of streaming from chunk 0, then a cut.
        let v = w.failed(at(t0, 90), seen(Some(0), 3 << 30), WAIT, LIMIT);
        assert_eq!(v, Verdict::Retry { restarted: false });
        // The next attempt resumes further on, then fails again.
        let v = w.failed(at(t0, 95), seen(Some(49_152), 1 << 20), WAIT, LIMIT);
        assert_eq!(v, Verdict::Retry { restarted: true });
        // Connection refused from then on: the window counts from 95 s.
        assert_eq!(
            w.failed(at(t0, 150), seen(None, 0), WAIT, LIMIT),
            Verdict::Retry { restarted: false }
        );
        assert_eq!(
            w.failed(at(t0, 155), seen(None, 0), WAIT, LIMIT),
            Verdict::GiveUp
        );
    }

    #[test]
    fn attempts_without_progress_give_up_at_the_window() {
        let t0 = Instant::now();
        let mut w = RetryWindow::new(t0);
        assert_eq!(
            w.failed(at(t0, 30), seen(None, 0), WAIT, LIMIT),
            Verdict::Retry { restarted: false }
        );
        assert_eq!(
            w.failed(at(t0, 60), seen(None, 0), WAIT, LIMIT),
            Verdict::GiveUp
        );
    }

    #[test]
    fn data_the_receiver_never_keeps_earns_one_grant_only() {
        let t0 = Instant::now();
        let mut w = RetryWindow::new(t0);
        // Each attempt streams from chunk 0 and the receiver keeps nothing.
        assert_eq!(
            w.failed(at(t0, 70), seen(Some(0), 1 << 20), WAIT, LIMIT),
            Verdict::Retry { restarted: false }
        );
        assert_eq!(
            w.failed(at(t0, 80), seen(Some(0), 1 << 20), WAIT, LIMIT),
            Verdict::GiveUp
        );
    }

    #[test]
    fn a_zero_window_gives_up_at_the_first_failure_without_data() {
        let t0 = Instant::now();
        let mut w = RetryWindow::new(t0);
        assert_eq!(
            w.failed(t0, seen(None, 0), WAIT, Duration::ZERO),
            Verdict::GiveUp
        );
    }
}
