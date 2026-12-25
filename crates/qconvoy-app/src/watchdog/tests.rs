use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use super::*;

/// A runner whose clock advances by the step each task sets.
fn runner(crumbs: &Arc<Breadcrumb>) -> (Runner, Rc<Cell<Duration>>) {
    let base = Instant::now();
    let elapsed = Rc::new(Cell::new(Duration::ZERO));
    let step = Rc::new(Cell::new(Duration::ZERO));
    let (e, s) = (Rc::clone(&elapsed), Rc::clone(&step));
    let clock = move || {
        // Each call is one end of a task: the end reads the advanced time.
        let t = base + e.get();
        e.set(e.get() + s.get());
        t
    };
    (
        Runner::with_clock(Arc::clone(crumbs), Box::new(clock)),
        step,
    )
}

#[test]
fn a_stall_is_reported_once_under_its_label() {
    let crumbs = Arc::new(Breadcrumb::default());
    let (mut r, step) = runner(&crumbs);
    assert_eq!(r.run("quick", || {}), Ran::Done);
    step.set(Duration::from_millis(150));
    assert_eq!(
        r.run("paint", || {}),
        Ran::Stalled(Duration::from_millis(150))
    );
    let trail = crumbs.trail();
    assert!(trail.open.is_empty());
    assert_eq!(trail.recent, vec!["paint", "quick"]);
    assert_eq!(trail.line(), "none open; recent paint, quick");
}

#[test]
fn nested_labels_show_while_open() {
    let crumbs = Arc::new(Breadcrumb::default());
    let outer = crumbs.enter("dispatch");
    {
        let _inner = crumbs.enter("layout");
        let trail = crumbs.trail();
        let open: Vec<_> = trail.open.iter().map(|(l, _)| *l).collect();
        assert_eq!(open, vec!["dispatch", "layout"]);
        assert!(trail.line().starts_with("open dispatch > layout ("));
    }
    drop(outer);
    assert_eq!(crumbs.trail().recent, vec!["dispatch", "layout"]);
    // Past DEPTH labels are counted and not recorded.
    let held: Vec<_> = (0..DEPTH + 2).map(|_| crumbs.enter("deep")).collect();
    assert_eq!(crumbs.trail().open.len(), DEPTH);
    drop(held);
    assert!(crumbs.trail().open.is_empty());
}

#[test]
fn panics_are_caught_and_a_burst_quits() {
    let crumbs = Arc::new(Breadcrumb::default());
    let (mut r, step) = runner(&crumbs);
    step.set(Duration::from_millis(10));
    for _ in 0..MAX_PANICS {
        assert_eq!(r.run("handler", || panic!("test panic")), Ran::Panicked);
    }
    assert!(crumbs.trail().open.is_empty(), "the guard popped on unwind");
    assert_eq!(r.run("handler", || panic!("test panic")), Ran::Quit);
    // Panics spread past the window do not quit.
    let (mut slow, step) = runner(&crumbs);
    step.set(Duration::from_millis(200));
    for _ in 0..3 * MAX_PANICS {
        assert_eq!(slow.run("handler", || panic!("test panic")), Ran::Panicked);
    }
}

#[test]
fn a_late_probe_warns_once_then_reports_its_delay() {
    let crumbs = Arc::new(Breadcrumb::default());
    let probe = Probe::default();
    let t0 = Instant::now();
    let at = |ms| t0 + Duration::from_millis(ms);
    assert!(probe.post(at(0)));
    assert!(!probe.post(at(10)), "one probe outstanding");
    assert_eq!(probe.check(at(50), &crumbs), None);
    let held = crumbs.enter("theme-rebuild");
    let trail = probe.check(at(150), &crumbs).unwrap();
    assert_eq!(trail.open.first().map(|(l, _)| *l), Some("theme-rebuild"));
    assert_eq!(probe.check(at(300), &crumbs), None, "one WARN per probe");
    drop(held);
    let delay = probe.ran(at(400)).unwrap();
    assert!(delay >= Duration::from_millis(390), "{delay:?}");
    assert!(probe.post(at(410)));
    assert_eq!(probe.ran(at(420)), None, "an on-time probe is not reported");
    // An empty breadcrumb is its own case.
    assert!(probe.post(at(500)));
    assert!(probe.check(at(700), &crumbs).unwrap().open.is_empty());
}

#[test]
fn a_modal_loop_holds_off_the_probe_warning() {
    let crumbs = Breadcrumb::default();
    let probe = Probe::default();
    let t0 = Instant::now();
    let at = |ms| t0 + Duration::from_millis(ms);
    let modal = probe.modal();
    assert!(probe.post(at(0)));
    assert_eq!(
        probe.check(at(500), &crumbs),
        None,
        "no WARN inside the loop"
    );
    drop(modal);
    assert_eq!(probe.check(at(600), &crumbs), None, "the probe is cleared");
    assert!(probe.post(at(610)), "a new probe after the loop");
    assert!(
        probe.check(at(800), &crumbs).is_some(),
        "warns again outside"
    );
}

#[test]
fn a_waiting_loop_counts_only_its_awake_time() {
    let crumbs = Breadcrumb::default();
    let waiting = Arc::new(AtomicBool::new(true));
    let w = Arc::clone(&waiting);
    let probe = Probe::with_waiting(move || w.load(Ordering::Acquire));
    let t0 = Instant::now();
    let at = |ms| t0 + Duration::from_millis(ms);
    let wake = |probe: &Probe, ms| {
        waiting.store(false, Ordering::Release);
        probe.woke(at(ms));
    };
    assert!(probe.post(at(0)));
    assert_eq!(probe.check(at(300), &crumbs), None, "asleep: not a stall");
    wake(&probe, 310);
    assert_eq!(probe.check(at(400), &crumbs), None, "90 ms awake");
    assert!(probe.check(at(420), &crumbs).is_some(), "110 ms awake");
    probe.ran(at(430));
    // A wait the frontend sees but whose wake it does not report (a loop
    // mode its wake callback is not in) ends, for the count, at the first
    // check that finds the loop awake: the wake may have come just before.
    waiting.store(true, Ordering::Release);
    assert!(probe.post(at(500)));
    assert_eq!(probe.check(at(650), &crumbs), None);
    waiting.store(false, Ordering::Release);
    assert_eq!(probe.check(at(700), &crumbs), None, "first seen awake");
    assert_eq!(
        probe.check(at(790), &crumbs),
        None,
        "90 ms awake, 140 ms since the check that saw the wait"
    );
    assert!(probe.check(at(810), &crumbs).is_some(), "110 ms awake");
    probe.ran(at(820));
    // A reported wake after the last check that saw the wait times it.
    waiting.store(true, Ordering::Release);
    assert!(probe.post(at(900)));
    assert_eq!(probe.check(at(950), &crumbs), None);
    wake(&probe, 960);
    assert_eq!(probe.check(at(1000), &crumbs), None, "40 ms awake");
    assert!(probe.check(at(1070), &crumbs).is_some(), "110 ms awake");
}

#[test]
#[allow(clippy::disallowed_methods, reason = "the watchdog thread under test")]
fn the_watch_loop_posts_probes_until_canceled() {
    let crumbs = Arc::new(Breadcrumb::default());
    let probe = Arc::new(Probe::default());
    let token = CancelToken::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let (p, c, t) = (Arc::clone(&probe), Arc::clone(&crumbs), token.clone());
    let thread = std::thread::spawn(move || {
        let post = move || {
            let _ = tx.send(());
        };
        watch(&p, &c, &post, &t);
    });
    for _ in 0..2 {
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        probe.ran(Instant::now());
    }
    token.cancel();
    thread.join().unwrap();
}
