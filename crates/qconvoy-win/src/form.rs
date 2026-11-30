//! The dialog window helper every dialog is built on: owned by the window
//! that opened it, the program icon, the theme, the window font, modal
//! (the owner is disabled while it is open), Enter runs the default
//! button, Escape closes, and the focus returns to the control that had it.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use crate::icons::Icons;
use crate::layout::{self, Metrics, Width};
use crate::sys::controls::{self, Kind, Tips};
use crate::sys::gdi::Font;
use crate::sys::window::{self, ColorKind, Event};
use crate::sys::{Handler, Hwnd};
use crate::theme::{self, Palette};

/// `IDOK`: Enter, and the default button's id.
pub const OK: u16 = 1;
/// `IDCANCEL`: Escape and the close box.
pub const CANCEL: u16 = 2;

/// A window handler set after its window exists; the window owns it.
#[derive(Default)]
pub struct Late(RefCell<Option<Rc<dyn Handler>>>);

impl Late {
    /// Routes the window's messages to `handler` from now on.
    pub fn set(&self, handler: Rc<dyn Handler>) {
        *self.0.borrow_mut() = Some(handler);
    }
}

impl Handler for Late {
    fn event(&self, hwnd: Hwnd, event: Event<'_>) -> Option<isize> {
        let handler = self.0.borrow().clone()?;
        handler.event(hwnd, event)
    }
}

/// What every dialog shares.
pub struct Dialog {
    /// The dialog window.
    pub hwnd: Hwnd,
    /// The window that opened it.
    pub owner: Hwnd,
    /// The dialog font, the owner's size.
    pub font: Font,
    /// Sizes from the font.
    pub m: Metrics,
    /// The tooltips.
    pub tips: Tips,
    /// The program window's UI icons.
    pub icons: Rc<Icons>,
    palette: Palette,
    back: Hwnd,
    closed: Cell<bool>,
    late: Weak<Late>,
}

/// The theme, zoom and icons a dialog takes from its program window.
#[derive(Clone)]
pub struct Look {
    /// Dark theme.
    pub dark: bool,
    /// Zoom in percent.
    pub zoom: u16,
    /// The window's UI icons.
    pub icons: Rc<Icons>,
}

impl Dialog {
    /// A hidden dialog titled `title` over `owner`.
    pub fn new(owner: Hwnd, title: &str, resizable: bool, look: Look) -> Dialog {
        let late = Rc::new(Late::default());
        let handler: Rc<dyn Handler> = late.clone();
        let hwnd = window::create(
            window::Kind::Dialog { resizable },
            owner,
            title,
            400,
            200,
            handler,
        );
        let font = Font::message(hwnd.dpi(), look.zoom, false);
        let m = Metrics::of(hwnd, &font);
        crate::sys::gdi::copy_window_icons(owner, hwnd);
        let tips = Tips::new(hwnd);
        tips.set_font(&font);
        Dialog {
            hwnd,
            owner,
            font,
            m,
            tips,
            icons: look.icons,
            palette: Palette::new(look.dark),
            back: Hwnd::focused(),
            closed: Cell::new(false),
            late: Rc::downgrade(&late),
        }
    }

    /// Routes the dialog's messages to `handler`, which owns this dialog.
    pub fn route(&self, handler: Rc<dyn Handler>) {
        if let Some(late) = self.late.upgrade() {
            late.set(handler);
        }
    }

    /// Adds control `id` of `kind` showing `text`, in the dialog font.
    pub fn add(&self, kind: Kind, id: u16, text: &str) -> Hwnd {
        let c = controls::create(self.hwnd, kind, id, text);
        controls::set_font(c, &self.font);
        if controls::is_edit(c) {
            c.subclass();
        }
        c
    }

    /// Sizes the client area to `w` by `h`, centers the dialog over its
    /// owner within the monitor's work area, applies the theme, disables the owner and shows the dialog
    /// with the focus on `focus`.
    pub fn show(&self, w: i32, h: i32, focus: Hwnd) {
        let outer = self.hwnd.window_rect();
        let (cw, ch) = self.hwnd.client_size();
        self.hwnd.resize(
            w.saturating_add(outer.w.saturating_sub(cw)),
            h.saturating_add(outer.h.saturating_sub(ch)),
        );
        self.hwnd.center_over(self.owner);
        self.hwnd.fit_to_work_area();
        theme::apply(self.hwnd, self.palette.dark());
        self.owner.enable(false);
        self.hwnd.show(true);
        self.hwnd.activate();
        focus.focus();
    }

    /// Places `rows` top down in a band `w` wide at the margin, each row
    /// `(controls, height)`; returns the content height with margins.
    pub fn lay(&self, w: i32, rows: &[(Vec<(Hwnd, Width)>, i32)]) -> i32 {
        let m = &self.m;
        let mut y = m.pad;
        let inner = w.saturating_sub(m.pad.saturating_mul(2));
        for (items, h) in rows {
            layout::row(items, m.pad, y, inner, *h, m.gap);
            y = y.saturating_add(*h).saturating_add(m.gap);
        }
        y.saturating_add(m.pad).saturating_sub(m.gap)
    }

    /// A right-aligned row of `buttons`, each sized to its text.
    pub fn buttons(&self, buttons: &[(Hwnd, &str)]) -> Vec<(Hwnd, Width)> {
        let mut row = vec![(Hwnd::NONE, Width::Fill)];
        for (b, text) in buttons {
            row.push((
                *b,
                Width::Fixed(self.m.button(self.hwnd, &self.font, text, false)),
            ));
        }
        row
    }

    /// The width of a dialog `chars` average characters wide.
    pub fn width(&self, chars: i32) -> i32 {
        self.m.text.saturating_mul(chars) / 2
    }

    /// The field context menu of an edit in the dialog.
    pub fn field_menu(&self, field: Hwnd, at: Option<(i32, i32)>) {
        crate::fieldmenu::show(&self.icons, self.hwnd, field, at);
    }

    /// True once closed.
    pub fn closed(&self) -> bool {
        self.closed.get()
    }

    /// Re-enables the owner, returns the focus and destroys the dialog.
    /// Idempotent.
    pub fn close(&self) {
        if self.closed.replace(true) {
            return;
        }
        self.owner.enable(true);
        self.owner.activate();
        if self.back.exists() {
            self.back.focus();
        }
        self.hwnd.destroy();
    }

    /// The messages every dialog handles the same way: colors, the
    /// background, and the close box as Cancel.
    pub fn common(&self, event: &Event<'_>) -> Option<isize> {
        match event {
            Event::Color { dc, control, kind } => {
                let kind = if controls::is_edit(*control) {
                    ColorKind::Edit
                } else {
                    *kind
                };
                self.palette.color(*dc, kind, false)
            }
            Event::Erase(dc) => {
                self.palette.erase(*dc, self.hwnd);
                Some(1)
            }
            Event::ContextMenu { from, at } if controls::is_edit(*from) => {
                self.field_menu(*from, *at);
                Some(0)
            }
            Event::Destroy => {
                self.closed.set(true);
                self.owner.enable(true);
                None
            }
            _ => None,
        }
    }
}
