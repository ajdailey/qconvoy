//! The window messages both programs handle the same way, the watchdog
//! start, the worker drain and the ordered quit.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use log::warn;
use qconvoy_app::parts;
use qconvoy_app::prefs::WindowSize;
use qconvoy_app::watchdog::Probe;
use qconvoy_app::{CloseReport, logs};

use super::{ANNOUNCE_TIMER, BOUND, Frame, FrameController, OPEN_TIMER, WATCHDOG_TIMER};
use crate::dispatch::Wake;
use crate::shell::Stop;
use crate::sys::window::{self, ColorKind, Cursor, Event};
use crate::sys::{Hwnd, controls};

impl<C: FrameController> Frame<C> {
    /// Starts the watchdog once the window has painted: the first paint
    /// is a one-time cost the watchdog would report as a stall.
    pub fn start_watchdog_after_first_paint(&self) {
        self.window.set_timer(WATCHDOG_TIMER, 1);
    }

    fn start_watchdog(&self) {
        let probe = Arc::new(Probe::default());
        *self.probe.borrow_mut() = Some(Arc::clone(&probe));
        let window = self.window;
        let post: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            Wake::Probe.post(window);
        });
        let crumbs = self.shell.crumbs();
        self.shell
            .with("start-watchdog", |c| c.start_watchdog(probe, crumbs, post));
    }

    /// Puts the controller in and starts the panic-storm quit and the log
    /// listener.
    pub fn install(self: &Rc<Self>, controller: C) {
        self.shell.install(controller);
        let window = self.window;
        self.shell.on_panic_storm(move || window.post_close());
        let pending = Arc::clone(&self.log_pending);
        if let Some(l) = logs::get() {
            l.set_listener(Some(Arc::new(move || {
                if !pending.swap(true, Ordering::AcqRel) {
                    Wake::Log.post(window);
                }
            })));
        }
    }

    /// The window messages both programs handle the same way.
    pub fn event(self: &Rc<Self>, hwnd: Hwnd, event: Event<'_>) -> Option<isize> {
        match event {
            Event::Command { id, code, control } if control.is_none() => {
                if let Some(cmd) = self.commands.command(id) {
                    let _ = code;
                    self.run_command(cmd);
                }
                Some(0)
            }
            Event::Command { code, control, .. } if control == self.profiles => {
                if code == controls::COMBO_CHANGED
                    && let Some(i) = controls::selected_item(self.profiles)
                    && i < self.names.borrow().len()
                {
                    self.shell.with("switch-profile", |c| c.switch_profile(i));
                }
                Some(0)
            }
            Event::Command { code, control, .. } if control == self.warning => {
                if code == controls::CLICKED {
                    self.show_log();
                }
                Some(0)
            }
            Event::ContextMenu { from, at } if controls::is_edit(from) => {
                crate::fieldmenu::open(self, from, at);
                Some(0)
            }
            Event::Close => {
                self.quit();
                hwnd.destroy();
                parts::mark("destroy");
                Some(0)
            }
            Event::Destroy => {
                window::quit_loop();
                Some(0)
            }
            Event::SetCursor if self.busy_cursor() => {
                window::set_cursor(Cursor::Busy);
                Some(1)
            }
            Event::App(code) => {
                match crate::dispatch::Wake::of(code) {
                    Some(Wake::Drain) => self.drain(),
                    Some(Wake::Probe) => {
                        if let Some(p) = self.probe.borrow().as_ref() {
                            p.ran(std::time::Instant::now());
                        }
                    }
                    Some(Wake::Log) => self.log_changed(),
                    Some(Wake::Deferred) => self.run_deferred(),
                    Some(Wake::Icons) => self.shell.run("icons-rendered", || self.icons_rendered()),
                    None => {}
                }
                Some(0)
            }
            Event::Timer(OPEN_TIMER) => {
                self.window.kill_timer(OPEN_TIMER);
                self.opening.set(false);
                self.render_cursor();
                Some(0)
            }
            Event::Timer(WATCHDOG_TIMER) => {
                self.window.kill_timer(WATCHDOG_TIMER);
                let open = crate::announce::OPEN_DELAY.as_millis();
                self.window
                    .set_timer(ANNOUNCE_TIMER, u32::try_from(open).unwrap_or(500));
                self.start_watchdog();
                self.render_icons();
                self.warm_password_edit();
                Some(0)
            }
            Event::Timer(ANNOUNCE_TIMER) => {
                self.window.kill_timer(ANNOUNCE_TIMER);
                if self.announcing.open() {
                    self.announcing.raise();
                }
                Some(0)
            }
            Event::DpiChanged(r) => {
                hwnd.place_window(r);
                hwnd.fit_to_work_area();
                self.rebuild_ui();
                Some(0)
            }
            Event::SettingChange => {
                self.shell.run("system-theme", || self.system_changed());
                Some(0)
            }
            Event::QueryEndSession => Some(1),
            Event::EndSession(true) => {
                warn!("stop requested: the session ends");
                self.quit();
                Some(0)
            }
            Event::Color { dc, control, kind } => {
                let kind = if controls::is_edit(control) {
                    ColorKind::Edit
                } else if self.hints.borrow().contains(&control) {
                    ColorKind::Hint
                } else {
                    kind
                };
                self.current.palette().color(dc, kind)
            }
            Event::Erase(dc) => {
                self.current.palette().erase(dc, hwnd);
                Some(1)
            }
            Event::Activate(false) => {
                let f = Hwnd::focused();
                if !f.is_none() && f.root() == self.window {
                    self.last_focus.set(f);
                }
                None
            }
            Event::Activate(true) => {
                let f = self.last_focus.get();
                if f.exists() {
                    f.focus();
                    return Some(0);
                }
                None
            }
            _ => None,
        }
    }

    fn drain(&self) {
        let Some(d) = self.dispatcher.borrow().clone() else {
            return;
        };
        let label = self.label.get();
        d.drain(|msg| {
            let name = label(&msg);
            self.shell.with(name, |c| c.handle(msg))
        });
    }

    /// The logical (96 DPI) size of the window's client area.
    pub fn logical_size(&self) -> WindowSize {
        let (w, h) = self.window.client_size();
        let dpi = self.window.dpi();
        let logical = |px: i32| super::dip::to_logical(px, dpi);
        WindowSize {
            width: logical(w),
            height: logical(h),
        }
    }

    /// The ordered quit: publish the window size, close the dialogs, hide
    /// the window, close the controller within the bound, stop every
    /// callback. Idempotent; the caller destroys the window after.
    pub fn quit(&self) {
        if self.quitting.replace(true) {
            return;
        }
        let size = self.logical_size();
        if size.width > 0 && size.height > 0 {
            self.shell.with("resized", |c| c.resized(size));
        }
        parts::mark("resized");
        for d in self.dialogs.borrow_mut().drain(..) {
            if d.exists() {
                d.destroy();
            }
        }
        parts::mark("dialogs");
        self.window.enable(true);
        self.window.show(false);
        parts::mark("hide");
        if let Some(l) = logs::get() {
            l.set_listener(None);
        }
        self.deferred.borrow_mut().clear();
        let stop = match self.shell.take() {
            Some(c) => close_report(c.close(BOUND)),
            None => Stop::Clean,
        };
        self.shell.set_stop(stop);
        if let Some(d) = self.dispatcher.borrow_mut().take() {
            d.dispose();
        }
        parts::mark("dispose");
    }

    /// True once the ordered quit ran.
    pub fn quitting(&self) -> bool {
        self.quitting.get()
    }
}

/// How a controller's close ended.
pub fn close_report(report: CloseReport) -> Stop {
    if report.is_clean() {
        Stop::Clean
    } else {
        warn!(
            "quit forced: still running {:?}, panicked {:?}",
            report.still_running, report.panicked
        );
        Stop::Forced
    }
}
