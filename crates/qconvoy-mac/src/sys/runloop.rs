//! The main run loop's waits, which the watchdog probe reads.

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_core_foundation::{
    CFRetained, CFRunLoop, CFRunLoopActivity, CFRunLoopObserver, kCFRunLoopCommonModes,
};

/// True while the main run loop waits for an event, in any mode, nested
/// runs included. Callable from any thread.
pub fn main_loop_waiting() -> bool {
    CFRunLoop::main().is_some_and(|l| l.is_waiting())
}

/// Runs a callback each time the main run loop wakes from a wait in its
/// common modes, until dropped.
pub struct WakeObserver(CFRetained<CFRunLoopObserver>);

impl WakeObserver {
    /// Adds `woke` to the main run loop; `None` when Core Foundation creates
    /// no observer.
    pub fn new(_mtm: MainThreadMarker, woke: impl Fn() + 'static) -> Option<WakeObserver> {
        let block = RcBlock::new(move |_: *mut CFRunLoopObserver, _: CFRunLoopActivity| woke());
        // SAFETY: the block has the observer callout's signature and the
        // call copies it; it runs only on the main thread, whose run loop
        // it is added to and where `woke` was made (`_mtm`).
        let observer = unsafe {
            CFRunLoopObserver::with_handler(
                None,
                CFRunLoopActivity::AfterWaiting.0,
                true,
                0,
                Some(&block),
            )
        }?;
        // SAFETY: Core Foundation's constant mode name, set before any
        // caller runs.
        let common = unsafe { kCFRunLoopCommonModes };
        CFRunLoop::main()?.add_observer(Some(&observer), common);
        Some(WakeObserver(observer))
    }
}

impl Drop for WakeObserver {
    fn drop(&mut self) {
        self.0.invalidate();
    }
}

/// Runs the main run loop for `d` in a mode of its own, which holds only an
/// idle timer: the main queue does not run there, so a posted task waits
/// while the thread waits. The display tests' stand-in for a loop mode that
/// runs no posted task. Call on the main thread.
#[cfg(feature = "test-input")]
pub fn wait_in_own_mode(d: std::time::Duration) {
    use objc2_core_foundation::{CFAbsoluteTimeGetCurrent, CFRunLoopTimer, CFString};
    let Some(main) = CFRunLoop::main() else {
        return;
    };
    let mode = CFString::from_static_str("qconvoy.test.own-mode");
    let block = RcBlock::new(|_: *mut CFRunLoopTimer| {});
    // SAFETY: the block has the timer callout's signature and the call
    // copies it; the timer fires an hour out, past the run below, and is
    // invalidated after it.
    let Some(timer) = (unsafe {
        CFRunLoopTimer::with_handler(
            None,
            CFAbsoluteTimeGetCurrent() + 3600.0,
            0.0,
            0,
            0,
            Some(&block),
        )
    }) else {
        return;
    };
    main.add_timer(Some(&timer), Some(&mode));
    CFRunLoop::run_in_mode(Some(&mode), d.as_secs_f64(), false);
    timer.invalidate();
}
