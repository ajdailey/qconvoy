//! The UI-thread owner of one program window's controller.
//!
//! Every handled message and every drained worker message reaches the
//! controller through [`Shell::with`], which runs it under a static label on
//! the event-loop watchdog's `Runner`: the task is timed, its label is on the
//! breadcrumb, and a panic is caught and logged. A view method that changes
//! a control can make the control notify its parent while the controller is
//! borrowed; that handler's call is skipped, since the change came from the
//! controller.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use qconvoy_app::parts;
use qconvoy_app::watchdog::{Breadcrumb, Ran, Runner};

/// What stopped the program, for its exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// Still running.
    Running,
    /// A clean ordered quit: exit 0.
    Clean,
    /// Threads still running past the bound, a panic in a worker, or more
    /// than 10 UI-task panics within 1 s: exit 1.
    Forced,
}

/// The controller slot and the watchdog runner of one window.
pub struct Shell<C> {
    controller: RefCell<Option<C>>,
    runner: RefCell<Runner>,
    crumbs: Arc<Breadcrumb>,
    stop: Cell<Stop>,
    on_panic_storm: RefCell<Option<Box<dyn Fn()>>>,
}

impl<C> Default for Shell<C> {
    fn default() -> Self {
        let crumbs = Arc::new(Breadcrumb::default());
        Shell {
            controller: RefCell::new(None),
            runner: RefCell::new(Runner::new(Arc::clone(&crumbs))),
            crumbs,
            stop: Cell::new(Stop::Running),
            on_panic_storm: RefCell::new(None),
        }
    }
}

impl<C> Shell<C> {
    /// The breadcrumb every task enters.
    pub fn crumbs(&self) -> Arc<Breadcrumb> {
        Arc::clone(&self.crumbs)
    }

    /// Puts the controller in.
    pub fn install(&self, controller: C) {
        *self.controller.borrow_mut() = Some(controller);
    }

    /// Takes the controller out for the ordered quit; later calls are
    /// skipped.
    pub fn take(&self) -> Option<C> {
        self.controller.try_borrow_mut().ok()?.take()
    }

    /// True while a controller is installed.
    pub fn has_controller(&self) -> bool {
        self.controller.try_borrow().map_or(true, |c| c.is_some())
    }

    /// Runs `quit` when the runner reports a panic storm.
    pub fn on_panic_storm(&self, quit: impl Fn() + 'static) {
        *self.on_panic_storm.borrow_mut() = Some(Box::new(quit));
    }

    /// How the program stopped.
    pub fn stop(&self) -> Stop {
        self.stop.get()
    }

    /// Records how the program stopped; a forced stop stays forced.
    pub fn set_stop(&self, stop: Stop) {
        if self.stop.get() != Stop::Forced {
            self.stop.set(stop);
        }
    }

    fn ran(&self, ran: Ran) {
        if ran == Ran::Quit {
            self.set_stop(Stop::Forced);
            if let Some(quit) = self.on_panic_storm.borrow().as_ref() {
                quit();
            }
        }
    }

    /// Runs `f` on the controller under `label`; false when it was skipped
    /// because the controller is borrowed or gone.
    pub fn with(&self, label: &'static str, f: impl FnOnce(&mut C)) -> bool {
        let Ok(mut slot) = self.controller.try_borrow_mut() else {
            return false;
        };
        let Some(controller) = slot.as_mut() else {
            return false;
        };
        // Inside a view task (a deferred answer) the call is part of that
        // task, which is already timed.
        let Ok(mut runner) = self.runner.try_borrow_mut() else {
            f(controller);
            return true;
        };
        let ran = {
            let _parts = parts::begin(label);
            runner.run(label, || f(controller))
        };
        drop(runner);
        drop(slot);
        self.ran(ran);
        true
    }

    /// Reads the controller; `None` while it is borrowed or gone.
    pub fn read<T>(&self, f: impl FnOnce(&C) -> T) -> Option<T> {
        let slot = self.controller.try_borrow().ok()?;
        slot.as_ref().map(f)
    }

    /// Runs a view-only task under `label`, timed, with its panic caught
    /// and its [`parts`] recorded. Inside another task it runs at once as part of that task,
    /// which is already timed.
    pub fn run(&self, label: &'static str, f: impl FnOnce()) {
        match self.runner.try_borrow_mut() {
            Ok(mut runner) => {
                let ran = {
                    let _parts = parts::begin(label);
                    runner.run(label, f)
                };
                drop(runner);
                self.ran(ran);
            }
            Err(_) => f(),
        }
    }
}
