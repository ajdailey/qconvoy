//! The application menu's Settings: the commands that are settings, in
//! one sheet. Theme (Light, Dark, System), Receive at Startup (Receive)
//! and Debug Log File each run their menu command, and each shows the
//! command's last check state, so the menu and the sheet never disagree.
//! The update options stay in the update dialog, as on the other
//! platforms.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSControlStateValueOff, NSControlStateValueOn, NSPopUpButton};
use objc2_foundation::NSString;
use qconvoy_app::catalog;
use qconvoy_app::keymap::{self, CommandId, Program};

use crate::dialogs::{Row, Sheet, view};
use crate::frame::{Frame, FrameController};
use crate::widgets;

/// The theme commands, in the drop-down's order.
const THEMES: [CommandId; 3] = [
    CommandId::ThemeLight,
    CommandId::ThemeDark,
    CommandId::ThemeSystem,
];

/// The open sheet.
pub struct Settings {
    sheet: Rc<Sheet>,
    theme: Retained<NSPopUpButton>,
    checks: Vec<(CommandId, Retained<NSButton>)>,
}

/// Opens the sheet over the main window, unless it is open.
pub fn open<C: FrameController>(frame: &Rc<Frame<C>>) {
    if frame
        .settings
        .borrow()
        .as_ref()
        .is_some_and(|s| !s.sheet.ended())
    {
        return;
    }
    let s = Sheet::new(&frame.window, catalog::SETTINGS_TITLE, 320.0, false);
    let theme = widgets::popup();
    for id in THEMES {
        theme.addItemWithTitle(&NSString::from_str(&keymap::display(catalog::command(id))));
    }
    let weak = Rc::downgrade(frame);
    s.on_action(&theme, move || {
        let Some(f) = weak.upgrade() else { return };
        let i = f
            .settings
            .borrow()
            .as_ref()
            .map(|s| s.theme.indexOfSelectedItem());
        if let Some(id) = i
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| THEMES.get(i))
        {
            (f.run)(*id);
        }
    });
    let label = widgets::label(catalog::SETTINGS_THEME);
    s.add(Row::Line(vec![view(&label), view(&theme)]));
    let mut checks = Vec::new();
    let ids: &[CommandId] = match frame.program {
        Program::Receive => &[CommandId::ReceiveAtStartup, CommandId::DebugLogFile],
        Program::Send => &[CommandId::DebugLogFile],
    };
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
    *frame.settings.borrow_mut() = Some(Settings {
        sheet: Rc::clone(&s),
        theme: theme.clone(),
        checks,
    });
    refresh(frame);
    s.present(Some(&theme));
}

/// Shows the commands' check states in an open sheet.
pub fn refresh<C: FrameController>(frame: &Rc<Frame<C>>) {
    let settings = frame.settings.borrow();
    let Some(s) = settings.as_ref() else { return };
    let checks = frame.checks.borrow();
    if let Some(i) = THEMES.iter().position(|id| checks.get(id) == Some(&true)) {
        s.theme.selectItemAtIndex(isize::try_from(i).unwrap_or(0));
    }
    for (id, b) in &s.checks {
        b.setState(if checks.get(id) == Some(&true) {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
    }
}
