//! The `WindowView` calls both programs' views pass to their frame, and
//! the dialogs and requests they open.

use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::atomic::Ordering;

use log::warn;
use qconvoy_app::connection::Connection;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::prefs::Theme;
use qconvoy_app::view::{Answer, Ask, AskId, Request};
use qconvoy_app::{catalog, logs, parts};

use super::{Frame, FrameController, Ui};
use crate::announce::Kind;
use crate::layout::{self, Width};
use crate::menus;
use crate::sys::{Hwnd, Rect, controls, menu, shell, theme as systheme};
use crate::theme::{self, Palette};

impl<C: FrameController> Frame<C> {
    /// Opens a fixed project URL.
    pub fn open_url(&self, url: &str) {
        self.opening();
        if let Err(e) = shell::open_url(url) {
            self.fail_open(Path::new(url), &e);
        }
    }

    /// Help > User Guide: the shipped `guide.html` beside the binary, or a
    /// status line naming it.
    pub fn open_guide(&self) {
        let guide = self.install_dir.join("guide.html");
        self.opening();
        if shell::open_file(&guide).is_err() {
            self.status
                .set_text(&catalog::guide_missing(&guide.to_string_lossy()));
        }
    }

    /// Opens Show Log and clears the marker.
    pub fn show_log(self: &Rc<Self>) {
        self.seen_warnings
            .set(logs::get().map_or(0, logs::Logs::warnings));
        self.warning.show(false);
        crate::help::show_log(self);
    }

    pub(super) fn log_changed(&self) {
        self.log_pending.store(false, Ordering::Release);
        let warnings = logs::get().map_or(0, logs::Logs::warnings);
        self.warning.show(warnings > self.seen_warnings.get());
        if let Some(w) = self.log_window.borrow().as_ref().and_then(Weak::upgrade) {
            w.refresh();
        }
    }

    /// `WindowView::set_busy`.
    pub fn set_busy(&self, busy: bool) {
        if self.busy.replace(busy) != busy {
            self.render_cursor();
        }
    }

    /// `WindowView::set_status`.
    pub fn set_status(&self, text: &str) {
        self.status.set_text(text);
    }

    /// `WindowView::set_connection`.
    pub fn set_connection(self: &Rc<Self>, state: Connection, announce: bool) {
        let side = self.ui.borrow().m.text;
        self.indicator
            .set(state, self.current.dark(), side, &self.tips);
        if announce {
            self.announce(
                Kind::Connection,
                catalog::connection_name(self.program, state),
            );
        }
    }

    /// Raises `text` from a later loop turn ([`crate::announce`]).
    pub fn announce(self: &Rc<Self>, kind: Kind, text: String) {
        if self.announcing.push(kind, text) {
            let weak = Rc::downgrade(self);
            self.defer(
                "announce",
                Box::new(move || {
                    if let Some(f) = weak.upgrade() {
                        f.announcing.raise();
                    }
                }),
            );
        }
    }

    /// Places the status row in the band `x..x + w` at `y`, `h` high: the
    /// indicator's dot and word, the message filling the rest, and the
    /// new-warning marker.
    pub fn place_status_row(&self, x: i32, y: i32, w: i32, h: i32) {
        let ui = self.ui.borrow();
        let (m, font, win) = (ui.m, &ui.font, self.window);
        let side = m.text;
        let warn_w = m.button(win, font, catalog::NEW_WARNING, false);
        let word_w = self.indicator.word_width(win, font, &m);
        layout::row(
            &[
                (self.indicator.dot, Width::Fixed(side)),
                (self.indicator.word, Width::Fixed(word_w)),
                (self.status, Width::Fill),
                (self.warning, Width::Fixed(warn_w)),
            ],
            x,
            y,
            w,
            h,
            m.gap,
        );
        let dy = (h.saturating_sub(m.text)) / 2;
        for label in [self.indicator.word, self.status] {
            let r = label.rect_in(win);
            label.place(Rect {
                y: y.saturating_add(dy),
                h: m.text.saturating_add(2),
                ..r
            });
        }
        let r = self.indicator.dot.rect_in(win);
        self.indicator.dot.place(Rect {
            y: y.saturating_add((h.saturating_sub(side)) / 2),
            h: side,
            ..r
        });
    }

    /// The theme in use.
    pub fn theme(&self) -> Theme {
        self.theme.get()
    }

    /// True when the theme in use resolves to dark now.
    pub fn dark(&self) -> bool {
        theme::is_dark(self.theme.get(), self.system_dark.get())
    }

    /// `WindowView::set_theme`: the main window and every open dialog take
    /// the side the theme resolves to.
    pub fn set_theme(self: &Rc<Self>, theme: Theme) {
        self.theme.set(theme);
        self.follow();
    }

    /// `WM_SETTINGCHANGE`: reads Windows' app mode again; under System a
    /// change of side restyles the windows.
    pub fn system_changed(self: &Rc<Self>) {
        self.system_dark.set(theme::system_dark());
        self.follow();
    }

    fn follow(self: &Rc<Self>) {
        let dark = self.dark();
        if self.current.dark() == dark {
            return;
        }
        // An open pop-up recolors but keeps its separators' old theme
        // until it is opened again, so a switch closes it.
        menu::close_open_menu();
        parts::mark("close-menu");
        theme::menus_follow(dark);
        parts::mark("menus-follow");
        let old = self.current.replace(
            Palette::new(dark),
            self.current
                .icons()
                .follow(dark, theme::menus_dark(), self.window.dpi()),
        );
        // Set before the controller renders the new menu states.
        self.icons_waiting.set(!self.current.icons().ready());
        parts::mark("palette");
        theme::apply(self.window, dark);
        // Every title bar changes in this task; the icons and the rest of
        // each dialog follow in later tasks, each timed on its own. The
        // icons come from the window's cache of both inks, and wait for the
        // worker's render while the cache lacks them.
        for d in self.dialogs.borrow().iter().filter(|d| d.exists()) {
            systheme::set_dark_title(*d, dark);
        }
        parts::mark("dialog-titles");
        let weak = Rc::downgrade(self);
        self.defer(
            "theme-icons",
            Box::new(move || {
                if let Some(f) = weak.upgrade() {
                    f.icons_follow();
                }
                drop(old);
                parts::mark("release");
            }),
        );
        let weak = Rc::downgrade(self);
        self.defer(
            "theme-dialogs",
            Box::new(move || {
                let Some(f) = weak.upgrade() else { return };
                let dialogs: Vec<Hwnd> = f.dialogs.borrow().clone();
                for d in dialogs.into_iter().filter(|d| d.exists()) {
                    theme::apply(d, f.current.dark());
                }
            }),
        );
    }

    /// Renders every menu item and the program's button icons from the
    /// icons in use.
    pub(super) fn reapply_icons(&self) {
        let side = self.ui.borrow().m.text;
        self.indicator.redraw(self.current.dark(), side);
        parts::mark("indicator");
        let states = self.states.borrow().clone();
        menus::render(
            self.window,
            &self.commands,
            &states,
            Some(&self.current.icons()),
        );
        parts::mark("menus");
        let hook = self.on_rebuild.borrow().clone();
        if let Some(hook) = hook {
            hook();
        }
        parts::mark("buttons");
    }

    /// `WindowView::set_zoom`.
    pub fn set_zoom(self: &Rc<Self>, percent: u16) {
        if self.ui.borrow().zoom != percent {
            self.ui.borrow_mut().zoom = percent;
            self.rebuild_ui();
        }
    }

    /// Rebuilds fonts for the window's DPI and zoom, then reapplies them
    /// and lays the window out again. A DPI change also renders the window
    /// icons and reapplies the theme; a zoom at the same DPI keeps both,
    /// which depend on the DPI only. The UI icons follow in a later task
    /// from the cache of their size: a new size keeps the old icons until
    /// the worker's render of the new one lands, as a theme switch does.
    pub fn rebuild_ui(self: &Rc<Self>) {
        let dark = self.dark();
        let (zoom, dpi_changed) = {
            let ui = self.ui.borrow();
            (ui.zoom, ui.dpi != self.window.dpi())
        };
        let kept = if dpi_changed {
            None
        } else {
            Some(std::mem::take(&mut self.ui.borrow_mut().window_icons))
        };
        let fresh = Ui::new(self.program, self.window, zoom, kept);
        for c in self.controls.borrow().iter() {
            controls::set_font(*c, &fresh.font);
        }
        for c in self.headings.borrow().iter() {
            controls::set_font(*c, &fresh.bold);
        }
        self.tips.set_font(&fresh.font);
        parts::mark("set-fonts");
        let old_ui = std::mem::replace(&mut *self.ui.borrow_mut(), fresh);
        let (old_palette, old_icons) = self.current.replace(
            Palette::new(dark),
            self.current
                .icons()
                .follow(dark, theme::menus_dark(), self.window.dpi()),
        );
        self.icons_waiting.set(!self.current.icons().ready());
        parts::mark("icon-cache");
        if dpi_changed {
            theme::apply(self.window, dark);
            parts::mark("theme");
        } else {
            self.window.redraw();
        }
        self.window.grow_to_min();
        parts::mark("grow");
        crate::sys::window::relayout(self.window);
        parts::mark("relayout");
        drop(old_palette);
        drop(old_ui);
        parts::mark("release");
        let weak = Rc::downgrade(self);
        self.defer(
            "rebuild-icons",
            Box::new(move || {
                let Some(f) = weak.upgrade() else { return };
                f.icons_follow();
                if f.icons_waiting.get() {
                    let side = f.ui.borrow().m.text;
                    f.indicator.redraw(f.current.dark(), side);
                    // A second change while waiting keeps the first old
                    // icons, which the menus and buttons still hold.
                    f.kept_icons.borrow_mut().get_or_insert(old_icons);
                }
            }),
        );
    }

    /// `WindowView::set_profiles`. With no profile the one placeholder row
    /// shows.
    pub fn set_profiles(self: &Rc<Self>, names: &[String], selected: Option<usize>) {
        let shown: Vec<String> = if names.is_empty() {
            vec![catalog::NO_PROFILE.to_string()]
        } else {
            names.to_vec()
        };
        let at = selected.or(names.is_empty().then_some(0));
        controls::set_items(self.profiles, &shown, at);
        *self.names.borrow_mut() = names.to_vec();
        crate::manage::names_changed(self);
    }

    /// `WindowView::set_fingerprint`.
    pub fn set_fingerprint(&self, text: Option<&str>) {
        self.fingerprint.set_text(text.unwrap_or(""));
    }

    /// `WindowView::set_commands`: the menu items that changed.
    pub fn set_commands(self: &Rc<Self>, states: &[(CommandId, Enabled, Option<bool>)]) {
        let mut changed = Vec::new();
        {
            let mut shown = self.states.borrow_mut();
            for s in states {
                match shown.iter_mut().find(|o| o.0 == s.0) {
                    Some(o) if o == s => {}
                    Some(o) => {
                        *o = *s;
                        changed.push(*s);
                    }
                    None => {
                        shown.push(*s);
                        changed.push(*s);
                    }
                }
            }
        }
        if !changed.is_empty() {
            // A switch waiting for the worker's render redraws every item
            // when it arrives; until then the items keep their icons.
            let icons = self.current.icons();
            let icons = (!self.icons_waiting.get()).then_some(&*icons);
            menus::render(self.window, &self.commands, &changed, icons);
        }
        crate::manage::schedule_refresh(self);
    }

    /// Moves the focus off `before` when a render disabled it
    /// ([`crate::focus::Handoff::settle`]).
    pub fn keep_focus(&self, before: Hwnd, takeovers: &[Hwnd]) {
        let before = if before.root() == self.window {
            before
        } else {
            Hwnd::NONE
        };
        self.handoff.settle(before, takeovers);
    }

    /// Queues `msg` as a worker would; tests post landings through it.
    pub fn post(&self, msg: C::Msg) {
        use qconvoy_app::dispatch::Dispatcher;
        if let Some(d) = self.dispatcher.borrow().as_ref() {
            d.post(msg);
        }
    }

    /// The menu states last rendered.
    pub fn states(&self) -> Vec<(CommandId, Enabled, Option<bool>)> {
        self.states.borrow().clone()
    }

    /// `WindowView::ask`: the dialog opens over [`Self::owner`] from a later
    /// loop turn; its answer reaches the controller from a later turn too.
    pub fn ask(self: &Rc<Self>, id: AskId, ask: Ask) {
        let weak = Rc::downgrade(self);
        let label = match ask {
            Ask::OpenFiles(_) | Ask::Open(_) | Ask::Save(_) => "chooser",
            _ => "ask",
        };
        self.defer(
            label,
            Box::new(move || {
                if let Some(f) = weak.upgrade() {
                    crate::dialogs::ask(&f, id, ask);
                }
            }),
        );
    }

    /// Answers the dialog `id` from a later loop turn.
    pub fn answer(self: &Rc<Self>, id: AskId, answer: Answer) {
        let weak = Rc::downgrade(self);
        self.defer(
            "answer",
            Box::new(move || {
                if let Some(f) = weak.upgrade() {
                    f.shell.with("answer", |c| c.answer(id, answer));
                }
            }),
        );
    }

    /// `WindowView::request`, carried out without waiting.
    pub fn request(self: &Rc<Self>, request: Request) {
        match request {
            Request::CopyText(text) => {
                if let Err(e) = shell::copy_text(self.window, &text) {
                    warn!("clipboard: {e}");
                }
            }
            Request::ShowInFolder(path) => {
                self.opening();
                if let Err(e) = shell::show_in_folder(&path) {
                    self.fail_open(&path, &e);
                }
            }
            Request::OpenFolder(path) => {
                self.opening();
                if let Err(e) = shell::open_folder(&path) {
                    self.fail_open(&path, &e);
                }
            }
            Request::OpenUrl(url) => self.open_url(&url),
            Request::About(model) => {
                let weak = Rc::downgrade(self);
                self.defer(
                    "about",
                    Box::new(move || {
                        if let Some(f) = weak.upgrade() {
                            crate::about::about(&f, &model);
                        }
                    }),
                );
            }
            Request::ManageProfiles => {
                let weak = Rc::downgrade(self);
                self.defer(
                    "manage",
                    Box::new(move || {
                        if let Some(f) = weak.upgrade() {
                            crate::manage::open(&f);
                        }
                    }),
                );
            }
            Request::ShowKeyText(key) => {
                let weak = Rc::downgrade(self);
                self.defer(
                    "show-key",
                    Box::new(move || {
                        if let Some(f) = weak.upgrade() {
                            crate::dialogs::show_key(&f, key);
                        }
                    }),
                );
            }
            Request::Announce(text) => {
                self.status.set_text(&text);
                self.announce(Kind::Status, text);
            }
            Request::CloseUpdate => {
                // The dialog's WM_DESTROY clears the handle, so a handle
                // still set names the open dialog, never a reused one.
                let dialog = self.update_dialog.replace(Hwnd::NONE);
                if !dialog.is_none() {
                    dialog.post_close();
                }
            }
            Request::CloseWindow => {
                // WM_CLOSE runs the ordered quit from the loop, as the close
                // box does: outside this controller call, which the quit
                // takes, and outside any timed task, since the quit waits up
                // to BOUND for the workers with the window hidden.
                self.window.post_close();
            }
        }
    }
}
