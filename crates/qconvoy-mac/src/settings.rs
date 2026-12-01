//! The application menu's Preferences (`Cmd+,`): the settings no menu
//! holds, in one sheet. Theme is in View and Debug Log File in Help, so
//! Preferences holds Receive at Startup, on Receive only; Send has no item.
//! The check box runs its menu command and shows the command's last check
//! state, so the menu, the window's check box and the sheet never disagree.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSControlStateValueOff, NSControlStateValueOn};
use qconvoy_app::catalog;
use qconvoy_app::keymap::{CommandId, Program};

use crate::dialogs::{Row, Sheet, view};
use crate::frame::{Frame, FrameController};

/// The commands Preferences holds for `program`.
pub fn commands(program: Program) -> &'static [CommandId] {
    match program {
        Program::Receive => &[CommandId::ReceiveAtStartup],
        Program::Send => &[],
    }
}

/// The open sheet.
pub struct Settings {
    sheet: Rc<Sheet>,
    checks: Vec<(CommandId, Retained<NSButton>)>,
}

/// Opens the sheet over the main window, unless it is open or the program
/// has no preferences.
pub fn open<C: FrameController>(frame: &Rc<Frame<C>>) {
    let ids = commands(frame.program);
    if ids.is_empty()
        || frame
            .settings
            .borrow()
            .as_ref()
            .is_some_and(|s| !s.sheet.ended())
    {
        return;
    }
    let s = Sheet::new(&frame.window, catalog::PREFERENCES_TITLE, 320.0, false);
    let mut checks = Vec::new();
    for id in ids {
        let weak = Rc::downgrade(frame);
        let id = *id;
        let b = s.button(catalog::command(id), None, move || {
            if let Some(f) = weak.upgrade() {
                (f.run)(id);
            }
        });
        b.setButtonType(objc2_app_kit::NSButtonType::Switch);
        s.add(Row::View {
            view: view(&b),
            height: None,
            fill: false,
        });
        checks.push((id, b));
    }
    let close = s.close_button();
    s.add(Row::Buttons {
        left: Vec::new(),
        right: vec![close],
    });
    let weak = Rc::downgrade(frame);
    s.on_end(move || {
        if let Some(f) = weak.upgrade() {
            f.settings.borrow_mut().take();
        }
    });
    let first = checks.first().map(|(_, b)| view(b));
    *frame.settings.borrow_mut() = Some(Settings {
        sheet: Rc::clone(&s),
        checks,
    });
    refresh(frame);
    s.present(first.as_deref());
}

/// Shows the commands' check states in an open sheet.
pub fn refresh<C: FrameController>(frame: &Rc<Frame<C>>) {
    let settings = frame.settings.borrow();
    let Some(s) = settings.as_ref() else { return };
    let checks = frame.checks.borrow();
    for (id, b) in &s.checks {
        b.setState(if checks.get(id) == Some(&true) {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
    }
}
