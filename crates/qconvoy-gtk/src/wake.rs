//! Posting from any thread to the GTK main loop.
//!
//! [`Waker`] runs one UI-thread callback after any number of `wake` calls
//! from any thread: a `wake` sets a flag and adds one idle source, and the
//! callback clears the flag before it runs. The callback lives in a
//! thread-local table on the UI thread, so nothing that touches a widget
//! crosses a thread. [`GlibDispatcher`] is the frontend's
//! `qconvoy_app::dispatch::Dispatcher` over a `Waker`.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use gtk4::glib;
use qconvoy_app::dispatch::Dispatcher;

type Callback = Rc<dyn Fn()>;

thread_local! {
    static CALLBACKS: RefCell<HashMap<u64, Callback>> = RefCell::new(HashMap::new());
}

static NEXT: AtomicU64 = AtomicU64::new(1);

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
    /// Registers `callback`. Call on the UI thread.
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
        glib::idle_add_once(move || {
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

    /// Drops the callback; later wakes do nothing. Call on the UI thread.
    pub fn dispose(&self) {
        self.0.disposed.store(true, Ordering::Release);
        CALLBACKS.with(|c| c.borrow_mut().remove(&self.0.id));
    }
}

/// The GTK frontend's dispatcher: messages queue from any thread and drain
/// on the UI thread in order.
pub struct GlibDispatcher<M> {
    queue: Arc<Mutex<VecDeque<M>>>,
    waker: Waker,
}

fn lock<M>(q: &Mutex<VecDeque<M>>) -> MutexGuard<'_, VecDeque<M>> {
    q.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<M: Send + 'static> GlibDispatcher<M> {
    /// A dispatcher handing each message to `apply` on the UI thread.
    /// `apply` returns false when it cannot take the message now; the rest
    /// of the queue then waits for the next wake. Call on the UI thread.
    pub fn new(apply: impl Fn(&mut VecDeque<M>) -> bool + 'static) -> Arc<GlibDispatcher<M>> {
        let queue: Arc<Mutex<VecDeque<M>>> = Arc::new(Mutex::new(VecDeque::new()));
        let drained = Arc::clone(&queue);
        let again: Rc<RefCell<Option<Waker>>> = Rc::new(RefCell::new(None));
        let retry = Rc::clone(&again);
        let waker = Waker::new(move || {
            let mut batch = std::mem::take(&mut *lock(&drained));
            if !apply(&mut batch) || !batch.is_empty() {
                // Put the rest back in front of anything posted meanwhile.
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
        Arc::new(GlibDispatcher { queue, waker })
    }

    /// Drops every queued message and every later post. Call on the UI
    /// thread once the window is gone.
    pub fn dispose(&self) {
        self.waker.dispose();
        lock(&self.queue).clear();
    }
}

impl<M: Send + 'static> Dispatcher<M> for GlibDispatcher<M> {
    fn post(&self, msg: M) {
        if self.waker.0.disposed.load(Ordering::Acquire) {
            return;
        }
        lock(&self.queue).push_back(msg);
        self.waker.wake();
    }
}
