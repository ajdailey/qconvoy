//! Posting to the AppKit main thread through the main dispatch queue,
//! which the main run loop drains in its common modes: a post runs while a
//! menu tracks or a sheet is open, and in the display tests' pump.
//!
//! [`Waker`] runs one UI-thread callback after any number of `wake` calls
//! from any thread. Callbacks live in thread-local tables on the main
//! thread, and a queued block carries only an id, so nothing that touches
//! a view crosses a thread. [`MacDispatcher`] is the frontend's
//! `qconvoy_app::dispatch::Dispatcher` over a `Waker`; [`later`] and
//! [`after`] run main-thread work on a later turn.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use qconvoy_app::dispatch::Dispatcher;

type Callback = Rc<dyn Fn()>;
type Once = Box<dyn FnOnce()>;

thread_local! {
    static CALLBACKS: RefCell<HashMap<u64, Callback>> = RefCell::new(HashMap::new());
    static ONCE: RefCell<HashMap<u64, Once>> = RefCell::new(HashMap::new());
}

static NEXT: AtomicU64 = AtomicU64::new(1);

fn run_once(id: u64) {
    if let Some(f) = ONCE.with(|o| o.borrow_mut().remove(&id)) {
        f();
    }
}

/// Runs `f` on the main thread from a later run-loop turn. Call on the main
/// thread.
pub fn later(f: impl FnOnce() + 'static) {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    ONCE.with(|o| o.borrow_mut().insert(id, Box::new(f)));
    DispatchQueue::main().exec_async(move || run_once(id));
}

/// Runs `f` on the main thread after `delay`. Call on the main thread.
pub fn after(delay: Duration, f: impl FnOnce() + 'static) {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    ONCE.with(|o| o.borrow_mut().insert(id, Box::new(f)));
    let when = DispatchTime::try_from(delay).unwrap_or(DispatchTime::NOW);
    if DispatchQueue::main()
        .after(when, move || run_once(id))
        .is_err()
    {
        DispatchQueue::main().exec_async(move || run_once(id));
    }
}

struct State {
    id: u64,
    scheduled: AtomicBool,
    disposed: AtomicBool,
}

/// Runs a UI-thread callback once per burst of `wake` calls. Clones share
/// the callback; `wake` may be called on any thread.
#[derive(Clone)]
pub struct Waker(Arc<State>);

impl Waker {
    /// Registers `callback`. Call on the main thread.
    pub fn new(callback: impl Fn() + 'static) -> Waker {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        CALLBACKS.with(|c| c.borrow_mut().insert(id, Rc::new(callback)));
        Waker(Arc::new(State {
            id,
            scheduled: AtomicBool::new(false),
            disposed: AtomicBool::new(false),
        }))
    }

    /// Schedules the callback unless it is already scheduled or disposed.
    pub fn wake(&self) {
        if self.0.disposed.load(Ordering::Acquire) || self.0.scheduled.swap(true, Ordering::AcqRel)
        {
            return;
        }
        let state = Arc::clone(&self.0);
        DispatchQueue::main().exec_async(move || {
            state.scheduled.store(false, Ordering::Release);
            if state.disposed.load(Ordering::Acquire) {
                return;
            }
            let callback = CALLBACKS.with(|c| c.borrow().get(&state.id).cloned());
            if let Some(callback) = callback {
                callback();
            }
        });
    }

    /// Drops the callback; later wakes do nothing. Call on the main thread.
    pub fn dispose(&self) {
        self.0.disposed.store(true, Ordering::Release);
        CALLBACKS.with(|c| c.borrow_mut().remove(&self.0.id));
    }
}

/// The AppKit frontend's dispatcher: messages queue from any thread and
/// drain on the main thread in order.
pub struct MacDispatcher<M> {
    queue: Arc<Mutex<VecDeque<M>>>,
    waker: Waker,
}

fn lock<M>(q: &Mutex<VecDeque<M>>) -> MutexGuard<'_, VecDeque<M>> {
    q.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<M: Send + 'static> MacDispatcher<M> {
    /// A dispatcher handing the queue to `apply` on the main thread.
    /// `apply` returns false when it stopped early; the rest then waits for
    /// the next wake. Call on the main thread.
    pub fn new(apply: impl Fn(&mut VecDeque<M>) -> bool + 'static) -> Arc<MacDispatcher<M>> {
        let queue: Arc<Mutex<VecDeque<M>>> = Arc::new(Mutex::new(VecDeque::new()));
        let drained = Arc::clone(&queue);
        let again: Rc<RefCell<Option<Waker>>> = Rc::new(RefCell::new(None));
        let retry = Rc::clone(&again);
        let waker = Waker::new(move || {
            let mut batch = std::mem::take(&mut *lock(&drained));
            if !apply(&mut batch) || !batch.is_empty() {
                // The rest goes back in front of anything posted meanwhile.
                let mut q = lock(&drained);
                while let Some(m) = batch.pop_back() {
                    q.push_front(m);
                }
                drop(q);
                if let Some(w) = retry.borrow().as_ref() {
                    w.wake();
                }
            }
        });
        *again.borrow_mut() = Some(waker.clone());
        Arc::new(MacDispatcher { queue, waker })
    }

    /// Drops every queued message and every later post. Call on the main
    /// thread once the window is gone.
    pub fn dispose(&self) {
        self.waker.dispose();
        lock(&self.queue).clear();
    }
}

impl<M: Send + 'static> Dispatcher<M> for MacDispatcher<M> {
    fn post(&self, msg: M) {
        if self.waker.0.disposed.load(Ordering::Acquire) {
            return;
        }
        lock(&self.queue).push_back(msg);
        self.waker.wake();
    }
}
