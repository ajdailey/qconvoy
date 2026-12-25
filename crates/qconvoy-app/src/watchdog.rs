//! The event-loop watchdog: task timing, the breadcrumb and the probe.
//!
//! - [`Runner`] runs each UI-thread task under a static label: it times the
//!   task against [`BUDGET`] and logs one WARN per stall, catches a panic and
//!   logs it with the breadcrumb, and answers [`Ran::Quit`] past
//!   [`MAX_PANICS`] panics within [`PANIC_WINDOW`], when the frontend runs
//!   the ordered quit and exits nonzero.
//! - [`Breadcrumb`] holds the labels open on the UI thread and the last
//!   ones closed. Its slots are atomics; the label table takes a write lock
//!   only on a label's first use, and the watchdog thread holds the read
//!   lock only to copy names, so it never stops the UI thread.
//! - [`watch`], on the watchdog thread, posts a probe every [`PROBE_EVERY`];
//!   a probe not run [`BUDGET`] after its post logs a WARN with the innermost
//!   open label, or names an empty breadcrumb (time in the toolkit or the
//!   OS), and the total delay at INFO once it runs. It never interrupts the
//!   UI thread. A frontend that can see its loop wait counts only the time
//!   the loop is awake: see [`Probe::with_waiting`].
//! - [`record`] counts and keeps every stall WARN for display tests.

use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use log::{error, info, warn};
use qconvoy_core::cancel::CancelToken;

/// The longest a UI-thread task runs before it is a stall.
pub const BUDGET: Duration = Duration::from_millis(100);
/// How often the watchdog posts a probe.
pub const PROBE_EVERY: Duration = Duration::from_millis(250);
/// More panics than this within [`PANIC_WINDOW`] quit the program.
pub const MAX_PANICS: usize = 10;
/// The panic window.
pub const PANIC_WINDOW: Duration = Duration::from_secs(1);
/// Labels open at once that the breadcrumb records; deeper ones are counted.
pub const DEPTH: usize = 8;
/// Closed labels the breadcrumb keeps.
pub const RECENT: usize = 8;

const NONE: u32 = u32::MAX;

/// Labels by number, so a slot holds a `u32`. Only the UI thread adds one,
/// on a label's first use; the watchdog thread only reads.
#[derive(Default)]
struct Labels {
    names: Vec<&'static str>,
    ids: HashMap<&'static str, u32>,
}

/// The labels open on the UI thread and the last ones closed.
pub struct Breadcrumb {
    epoch: Instant,
    labels: RwLock<Labels>,
    depth: AtomicUsize,
    open: [(AtomicU32, AtomicU64); DEPTH],
    recent: [AtomicU32; RECENT],
    closed: AtomicUsize,
}

/// Pops its label from the breadcrumb on drop, a panic included.
pub struct Entered<'a>(&'a Breadcrumb, u32);

impl Drop for Entered<'_> {
    fn drop(&mut self) {
        self.0.leave(self.1);
    }
}

/// What the breadcrumb held at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trail {
    /// Open labels, outermost first, with how long each has been open.
    pub open: Vec<(&'static str, Duration)>,
    /// Closed labels, newest first.
    pub recent: Vec<&'static str>,
}

impl Trail {
    /// One log line: `open a > b (120 ms); recent c, d`, or `none open`.
    pub fn line(&self) -> String {
        let open = self
            .open
            .iter()
            .map(|(l, _)| *l)
            .collect::<Vec<_>>()
            .join(" > ");
        let open = match self.open.last() {
            Some((_, d)) => format!("open {open} ({} ms)", d.as_millis()),
            None => "none open".to_string(),
        };
        if self.recent.is_empty() {
            open
        } else {
            format!("{open}; recent {}", self.recent.join(", "))
        }
    }
}

impl Default for Breadcrumb {
    fn default() -> Breadcrumb {
        Breadcrumb {
            epoch: Instant::now(),
            labels: RwLock::new(Labels::default()),
            depth: AtomicUsize::new(0),
            open: std::array::from_fn(|_| (AtomicU32::new(NONE), AtomicU64::new(0))),
            recent: std::array::from_fn(|_| AtomicU32::new(NONE)),
            closed: AtomicUsize::new(0),
        }
    }
}

impl Breadcrumb {
    fn id(&self, label: &'static str) -> u32 {
        let known = self
            .labels
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .ids
            .get(label)
            .copied();
        if let Some(id) = known {
            return id;
        }
        let mut labels = self.labels.write().unwrap_or_else(PoisonError::into_inner);
        let next = u32::try_from(labels.names.len()).unwrap_or(NONE);
        let id = *labels.ids.entry(label).or_insert(next);
        if id == next {
            labels.names.push(label);
        }
        id
    }

    fn micros(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_micros()).unwrap_or(u64::MAX)
    }

    /// Pushes `label` until the guard drops. Call on the UI thread only.
    pub fn enter(&self, label: &'static str) -> Entered<'_> {
        let id = self.id(label);
        let depth = self.depth.load(Ordering::Acquire);
        if let Some((slot, start)) = self.open.get(depth) {
            start.store(self.micros(), Ordering::Release);
            slot.store(id, Ordering::Release);
        }
        self.depth.store(depth.saturating_add(1), Ordering::Release);
        Entered(self, id)
    }

    fn leave(&self, id: u32) {
        let depth = self.depth.load(Ordering::Acquire).saturating_sub(1);
        self.depth.store(depth, Ordering::Release);
        if let Some((slot, _)) = self.open.get(depth) {
            slot.store(NONE, Ordering::Release);
        }
        let n = self.closed.fetch_add(1, Ordering::AcqRel);
        if let Some(r) = self.recent.get(n % RECENT) {
            r.store(id, Ordering::Release);
        }
    }

    /// The labels now. From another thread a label may have changed while
    /// it was read; the trail is for a log line.
    pub fn trail(&self) -> Trail {
        let now = self.micros();
        let labels = self.labels.read().unwrap_or_else(PoisonError::into_inner);
        let name = |id: u32| {
            usize::try_from(id)
                .ok()
                .and_then(|i| labels.names.get(i))
                .copied()
        };
        let depth = self.depth.load(Ordering::Acquire).min(DEPTH);
        let open = self
            .open
            .iter()
            .take(depth)
            .filter_map(|(slot, start)| {
                let since = now.saturating_sub(start.load(Ordering::Acquire));
                name(slot.load(Ordering::Acquire)).map(|l| (l, Duration::from_micros(since)))
            })
            .collect();
        let closed = self.closed.load(Ordering::Acquire);
        let recent = (1..=RECENT.min(closed))
            .filter_map(|back| {
                let i = closed.wrapping_sub(back) % RECENT;
                self.recent
                    .get(i)
                    .and_then(|r| name(r.load(Ordering::Acquire)))
            })
            .collect();
        Trail { open, recent }
    }
}

/// How a task ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ran {
    /// Inside the budget.
    Done,
    /// Past [`BUDGET`]; logged at WARN.
    Stalled(Duration),
    /// Panicked; logged at ERROR, and the loop continues.
    Panicked,
    /// More than [`MAX_PANICS`] panics within [`PANIC_WINDOW`]: run the
    /// ordered quit and exit nonzero.
    Quit,
}

/// Runs UI-thread tasks. Lives on the UI thread with the dispatcher.
pub struct Runner {
    crumbs: Arc<Breadcrumb>,
    now: Box<dyn Fn() -> Instant>,
    panics: VecDeque<Instant>,
}

impl Runner {
    /// A runner writing `crumbs`.
    pub fn new(crumbs: Arc<Breadcrumb>) -> Runner {
        Runner::with_clock(crumbs, Box::new(Instant::now))
    }

    fn with_clock(crumbs: Arc<Breadcrumb>, now: Box<dyn Fn() -> Instant>) -> Runner {
        Runner {
            crumbs,
            now,
            panics: VecDeque::new(),
        }
    }

    /// Runs `task` under `label`, timing it and catching a panic.
    pub fn run(&mut self, label: &'static str, task: impl FnOnce()) -> Ran {
        let start = (self.now)();
        let result = {
            let _entered = self.crumbs.enter(label);
            catch_unwind(AssertUnwindSafe(task))
        };
        let end = (self.now)();
        if result.is_err() {
            error!("UI task {label} panicked; {}", self.crumbs.trail().line());
            self.panics.push_back(end);
            while self
                .panics
                .front()
                .is_some_and(|t| end.saturating_duration_since(*t) > PANIC_WINDOW)
            {
                self.panics.pop_front();
            }
            if self.panics.len() > MAX_PANICS {
                error!("more than {MAX_PANICS} UI task panics within 1 s; quitting");
                return Ran::Quit;
            }
            return Ran::Panicked;
        }
        let took = end.saturating_duration_since(start);
        if took > BUDGET {
            let line = format!(
                "UI task {label} took {} ms; {}",
                took.as_millis(),
                self.crumbs.trail().line()
            );
            warn!("{line}");
            record::add(record::Kind::Task, &line);
            return Ran::Stalled(took);
        }
        Ran::Done
    }
}

/// The probe the watchdog thread posts to the UI loop.
pub struct Probe {
    epoch: Instant,
    /// Microseconds since `epoch` when the outstanding probe was posted; 0
    /// for none.
    posted: AtomicU64,
    /// The `posted` value of the probe already warned about.
    warned: AtomicU64,
    /// Open [`Modal`] guards.
    modal: AtomicU32,
    /// Microseconds since `epoch` of the UI loop's last reported wake; 0
    /// for none.
    woke: AtomicU64,
    /// Microseconds since `epoch` of the last check that found the UI loop
    /// waiting; 0 for none.
    seen_waiting: AtomicU64,
    /// True while the last check found the UI loop waiting.
    was_waiting: AtomicBool,
    /// Microseconds since `epoch` from which a wait with no reported wake
    /// counts as ended: the first check that found the loop awake after it;
    /// 0 for none.
    resumed: AtomicU64,
    /// True while the UI loop waits for an event, read on the watchdog
    /// thread.
    waiting: Box<dyn Fn() -> bool + Send + Sync>,
}

/// A platform modal loop (a native file chooser) owns the UI thread while
/// this guard lives: the probe does not warn, and dropping the guard clears
/// the outstanding probe. The loop disables the program's windows, and the
/// time it spends before it pumps messages is the chooser's own startup.
pub struct Modal<'a>(&'a Probe);

impl Drop for Modal<'_> {
    fn drop(&mut self) {
        self.0.modal.fetch_sub(1, Ordering::AcqRel);
        self.0.posted.store(0, Ordering::Release);
    }
}

impl Default for Probe {
    /// A probe for a loop whose waits are not visible: lateness counts from
    /// the post.
    fn default() -> Probe {
        Probe::with_waiting(|| false)
    }
}

impl Probe {
    fn micros(&self, at: Instant) -> u64 {
        u64::try_from(at.saturating_duration_since(self.epoch).as_micros())
            .unwrap_or(u64::MAX)
            .max(1)
    }

    /// A probe whose `waiting` reports, from any thread, whether the UI
    /// loop waits for an event now, in any mode. A waiting loop is idle, so
    /// an outstanding probe is the OS's delay in waking it or a loop mode
    /// that does not run posted tasks, not a stall: lateness counts only
    /// from the later of the post, the last wake reported to
    /// [`Self::woke`], and, for a wait whose wake is not reported, the
    /// first check that found the loop awake after it, so time the loop may
    /// have waited between two checks never counts.
    pub fn with_waiting(waiting: impl Fn() -> bool + Send + Sync + 'static) -> Probe {
        Probe {
            epoch: Instant::now(),
            posted: AtomicU64::new(0),
            warned: AtomicU64::new(0),
            modal: AtomicU32::new(0),
            woke: AtomicU64::new(0),
            seen_waiting: AtomicU64::new(0),
            was_waiting: AtomicBool::new(false),
            resumed: AtomicU64::new(0),
            waiting: Box::new(waiting),
        }
    }

    /// The UI loop woke from a wait at `now`. Call on the UI thread.
    pub fn woke(&self, now: Instant) {
        self.woke.store(self.micros(now), Ordering::Release);
    }

    /// Holds off probe warnings while a platform modal loop runs.
    pub fn modal(&self) -> Modal<'_> {
        self.modal.fetch_add(1, Ordering::AcqRel);
        Modal(self)
    }

    /// Records a probe posted at `now`; false while one is outstanding.
    pub fn post(&self, now: Instant) -> bool {
        self.posted
            .compare_exchange(0, self.micros(now), Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    /// The breadcrumb when the outstanding probe is late at `now`, logged
    /// at WARN once per probe.
    pub fn check(&self, now: Instant, crumbs: &Breadcrumb) -> Option<Trail> {
        let posted = self.posted.load(Ordering::Acquire);
        if posted == 0 || self.modal.load(Ordering::Acquire) > 0 {
            return None;
        }
        if (self.waiting)() {
            self.seen_waiting.store(self.micros(now), Ordering::Release);
            self.was_waiting.store(true, Ordering::Release);
            return None;
        }
        let woke = self.woke.load(Ordering::Acquire);
        if self.was_waiting.swap(false, Ordering::AcqRel) {
            // The wait ended between the last check and this one. A wake
            // reported since that check times it; otherwise count from now.
            let seen = self.seen_waiting.load(Ordering::Acquire);
            let resumed = if woke >= seen { seen } else { self.micros(now) };
            self.resumed.store(resumed, Ordering::Release);
        }
        let since = posted.max(woke).max(self.resumed.load(Ordering::Acquire));
        let late = Duration::from_micros(self.micros(now).saturating_sub(since));
        if late <= BUDGET || self.warned.swap(posted, Ordering::AcqRel) == posted {
            return None;
        }
        let trail = crumbs.trail();
        let what = if trail.open.is_empty() {
            "no task open: time in the toolkit or the OS".to_string()
        } else {
            trail.line()
        };
        let line = format!(
            "UI loop has not run a probe in {} ms; {what}",
            late.as_millis()
        );
        warn!("{line}");
        record::add(record::Kind::Probe, &line);
        Some(trail)
    }

    /// The probe ran on the UI thread at `now`; its delay when it was late,
    /// logged at INFO.
    pub fn ran(&self, now: Instant) -> Option<Duration> {
        let posted = self.posted.swap(0, Ordering::AcqRel);
        let delay = Duration::from_micros(self.micros(now).saturating_sub(posted));
        (posted != 0 && self.warned.load(Ordering::Acquire) == posted).then(|| {
            info!("UI loop ran the late probe after {} ms", delay.as_millis());
            delay
        })
    }
}

/// The watchdog thread's loop until `token` is canceled. `post` queues a
/// UI-thread task that calls [`Probe::ran`].
pub fn watch(probe: &Probe, crumbs: &Breadcrumb, post: &dyn Fn(), token: &CancelToken) {
    let mut next = Instant::now();
    while !token.wait(Duration::from_millis(50)) {
        let now = Instant::now();
        probe.check(now, crumbs);
        if now >= next && probe.post(now) {
            next = now.checked_add(PROBE_EVERY).unwrap_or(now);
            post();
        }
    }
}

pub mod record;

#[cfg(test)]
mod tests;
