//! File > Manage Profiles: the profile list with Rename, Delete, Export and
//! Import, each run by the controller's `manage_profile` on the selected
//! row. Each button's enabled state comes from the controller's
//! `manage_state`; the list follows `set_profiles` while the sheet is open.
//! A dialog a button opens (a name, a confirmation, a chooser) is a sheet
//! on this one.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSButton};
use objc2_foundation::NSString;
use qconvoy_app::catalog;
use qconvoy_app::keymap::CommandId;

use crate::dialogs::{Row, Sheet, view};
use crate::frame::{Frame, FrameController};
use crate::sys::Table;
use crate::{table, wake, widgets};

/// The buttons, in order.
const BUTTONS: [(CommandId, &str); 4] = [
    (CommandId::RenameProfile, catalog::MANAGE_RENAME),
    (CommandId::DeleteProfile, catalog::MANAGE_DELETE),
    (CommandId::ExportProfile, catalog::MANAGE_EXPORT),
    (CommandId::ImportProfile, catalog::MANAGE_IMPORT),
];

/// The open sheet.
pub struct Manage {
    /// The sheet, owner of the dialogs its buttons open.
    pub sheet: Rc<Sheet>,
    list: Retained<Table>,
    names: Rc<RefCell<Vec<String>>>,
    buttons: Vec<(CommandId, Retained<NSButton>)>,
    refresh_due: Rc<Cell<bool>>,
}

impl Manage {
    fn index(&self) -> Option<usize> {
        table::selected(&self.list).first().copied()
    }
}

/// Opens the sheet, unless it is open.
pub fn open<C: FrameController>(frame: &Rc<Frame<C>>) {
    if frame
        .manage
        .borrow()
        .as_ref()
        .is_some_and(|m| !m.sheet.ended())
    {
        return;
    }
    let s = Sheet::new(&frame.window, catalog::MANAGE_TITLE, 420.0, true);
    let (scroll, list) = table::new(&[("", "")]);
    list.setHeaderView(None);
    list.setAccessibilityLabel(Some(&NSString::from_str(catalog::MANAGE_TITLE)));
    let names: Rc<RefCell<Vec<String>>> = Rc::default();
    let (count, cell) = (Rc::clone(&names), Rc::clone(&names));
    let weak = Rc::downgrade(frame);
    list.hooks(|h| {
        h.count = Some(Box::new(move || count.borrow().len()));
        h.cell = Some(Box::new(move |r, _| {
            cell.borrow().get(r).cloned().unwrap_or_default()
        }));
        h.selected = Some(Box::new(move || {
            if let Some(f) = weak.upgrade() {
                refresh(&f);
            }
        }));
    });
    s.add(Row::View {
        view: view(&scroll),
        height: Some(240.0),
        fill: true,
    });
    let mut buttons = Vec::new();
    for (id, text) in BUTTONS {
        let weak = Rc::downgrade(frame);
        let b = s.button(text, None, move || {
            let Some(f) = weak.upgrade() else { return };
            let index = f.manage.borrow().as_ref().and_then(Manage::index);
            f.shell.with("manage-profile", |c| {
                c.manage_profile(index.unwrap_or(usize::MAX), id);
            });
        });
        buttons.push((id, b));
    }
    let close = s.close_button();
    s.add(Row::Buttons {
        left: buttons.iter().map(|(_, b)| b.clone()).collect(),
        right: vec![close],
    });
    let weak = Rc::downgrade(frame);
    s.on_end(move || {
        if let Some(f) = weak.upgrade() {
            f.manage.borrow_mut().take();
        }
    });
    let fit = list.clone();
    let sized = Rc::downgrade(&s);
    s.content.on_layout(move || {
        if let Some(s) = sized.upgrade() {
            s.layout();
            table::fit_columns(&fit, &[("", "")], 0, scroll.contentSize().width);
        }
    });
    *frame.manage.borrow_mut() = Some(Manage {
        sheet: Rc::clone(&s),
        list: list.clone(),
        names,
        buttons,
        refresh_due: Rc::new(Cell::new(false)),
    });
    names_changed(frame);
    s.present(Some(&list));
}

/// Shows the frame's profile names in an open sheet; the selection keeps
/// its row, or the last row.
pub fn names_changed<C: FrameController>(frame: &Rc<Frame<C>>) {
    let manage = frame.manage.borrow();
    let Some(m) = manage.as_ref() else { return };
    let at = m.index();
    *m.names.borrow_mut() = frame.names.borrow().clone();
    m.list.reloadData();
    let n = m.names.borrow().len();
    if n > 0 {
        table::select(&m.list, at.unwrap_or(0).min(n - 1));
    }
    drop(manage);
    schedule_refresh(frame);
}

/// Renders each button's state from a later run-loop turn: the controller
/// is borrowed while it renders.
pub fn schedule_refresh<C: FrameController>(frame: &Rc<Frame<C>>) {
    let manage = frame.manage.borrow();
    let Some(m) = manage.as_ref() else { return };
    if m.refresh_due.replace(true) {
        return;
    }
    let due = Rc::clone(&m.refresh_due);
    let weak = Rc::downgrade(frame);
    wake::later(move || {
        due.set(false);
        if let Some(f) = weak.upgrade() {
            refresh(&f);
        }
    });
}

/// Renders each button's enabled state and disabled reason from the
/// controller; retries from a later turn while the controller is borrowed.
pub fn refresh<C: FrameController>(frame: &Rc<Frame<C>>) {
    let index = frame.manage.borrow().as_ref().and_then(Manage::index);
    let mut states = Vec::new();
    let ran = frame.shell.with("manage-state", |c| {
        states = BUTTONS
            .iter()
            .map(|(id, _)| c.manage_state(*id, index))
            .collect();
    });
    if !ran {
        schedule_refresh(frame);
        return;
    }
    let manage = frame.manage.borrow();
    let Some(m) = manage.as_ref() else { return };
    for ((_, b), state) in m.buttons.iter().zip(states) {
        let reason = state.err().map(catalog::reason);
        if reason.is_some() {
            crate::focus::leave(m.sheet.panel.window(), b);
        }
        b.setEnabled(reason.is_none());
        widgets::tip(b, reason.unwrap_or(""));
        b.setAccessibilityHelp(Some(&NSString::from_str(reason.unwrap_or(""))));
    }
}
