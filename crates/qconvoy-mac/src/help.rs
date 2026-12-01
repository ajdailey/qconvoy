//! Help > Show Log and Help > Keyboard Shortcuts.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSTextView};
use objc2_foundation::NSString;
use qconvoy_app::catalog;
use qconvoy_app::keymap::{self, KeyForm, Program};

use crate::dialogs::{self, Row, Sheet, view};
use crate::frame::{Frame, FrameController};
use crate::icons::Icon;
use crate::{sys, table, widgets};

/// The open Show Log window over the logger's ring.
pub struct LogWindow {
    sheet: Rc<Sheet>,
    text: Option<Retained<NSTextView>>,
}

impl LogWindow {
    /// Shows the ring's current lines, scrolled to the end.
    pub fn refresh(&self) {
        let lines = qconvoy_app::logs::get()
            .map(|l| l.lines())
            .unwrap_or_default();
        if let Some(t) = &self.text {
            t.setString(&NSString::from_str(&lines.join("\n")));
            t.scrollRangeToVisible(objc2_foundation::NSRange::new(t.string().length(), 0));
        }
    }
}

/// Opens Show Log over the frame's owner window, or leaves it open.
pub fn show_log<C: FrameController>(frame: &Rc<Frame<C>>) {
    if frame
        .log_window
        .borrow()
        .as_ref()
        .is_some_and(|w| !w.sheet.ended())
    {
        return;
    }
    let sheet = dialogs::text_window(&frame.owner(), catalog::LOG_TITLE, "");
    let text = sheet
        .content
        .subviews()
        .iter()
        .find_map(|v| v.downcast::<objc2_app_kit::NSScrollView>().ok())
        .and_then(|s| s.documentView())
        .and_then(|d| d.downcast::<NSTextView>().ok());
    if let Some(t) = &text {
        t.setFont(Some(
            &objc2_app_kit::NSFont::monospacedSystemFontOfSize_weight(
                widgets::scaled(widgets::BODY - 1.0),
                0.0,
            ),
        ));
    }
    let weak = Rc::downgrade(frame);
    sheet.on_end(move || {
        if let Some(f) = weak.upgrade() {
            f.log_window.borrow_mut().take();
        }
    });
    let w = LogWindow { sheet, text };
    w.refresh();
    *frame.log_window.borrow_mut() = Some(w);
}

/// One row of Keyboard Shortcuts: command, menu path, keys in the macOS
/// form.
pub fn shortcut_rows(program: Program) -> Vec<[String; 3]> {
    keymap::commands(program)
        .iter()
        .map(|c| {
            [
                keymap::display(c.label()),
                catalog::menu_path(c.menu),
                c.keys_for(KeyForm::Mac)
                    .map(|k| k.text(KeyForm::Mac))
                    .unwrap_or_default(),
            ]
        })
        .collect()
}

/// The longest Keys entry of `rows`.
fn widest_keys(rows: &[[String; 3]]) -> String {
    rows.iter()
        .map(|r| r[2].clone())
        .max_by_key(|k| k.chars().count())
        .unwrap_or_default()
}

/// Opens Help > Keyboard Shortcuts: every command, its menu path and keys,
/// a filter field and Copy of the rows shown.
pub fn shortcuts<C: FrameController>(frame: &Rc<Frame<C>>) {
    let rows = shortcut_rows(frame.program);
    let keys = widest_keys(&rows);
    let s = Sheet::new(&frame.owner(), catalog::SHORTCUTS_TITLE, 560.0, true);
    let filter = widgets::field();
    filter.setPlaceholderString(Some(&NSString::from_str(catalog::FILTER)));
    filter.setAccessibilityLabel(Some(&NSString::from_str(catalog::FILTER)));
    s.add(Row::View {
        view: view(&filter),
        height: None,
        fill: false,
    });
    let columns = [
        (catalog::COLUMN_COMMAND.to_string(), String::new()),
        (
            catalog::COLUMN_MENU.to_string(),
            catalog::menu_path(keymap::Menu::Theme),
        ),
        (catalog::COLUMN_KEYS.to_string(), keys),
    ];
    let (scroll, list) = table::new(&table::borrowed(&columns));
    list.setAccessibilityLabel(Some(&NSString::from_str(catalog::SHORTCUTS_TITLE)));
    let shown: Rc<RefCell<Vec<[String; 3]>>> = Rc::new(RefCell::new(rows.clone()));
    let count = Rc::clone(&shown);
    let cell = Rc::clone(&shown);
    list.hooks(|h| {
        h.count = Some(Box::new(move || count.borrow().len()));
        h.cell = Some(Box::new(move |r, c| {
            cell.borrow()
                .get(r)
                .and_then(|row| row.get(c))
                .cloned()
                .unwrap_or_default()
        }));
    });
    s.add(Row::View {
        view: view(&scroll),
        height: Some(360.0),
        fill: true,
    });
    let copied = Rc::clone(&shown);
    let copy = s.button(catalog::DIALOG_COPY, Some(Icon::Copy), move || {
        let text: Vec<String> = copied.borrow().iter().map(|r| r.join("\t")).collect();
        sys::copy_text(&text.join("\n"));
    });
    let close = s.close_button();
    s.add(Row::Buttons {
        left: vec![copy],
        right: vec![close],
    });
    let reload = list.clone();
    let read = filter.clone();
    s.watch_field(
        &filter,
        move || {
            let q = read.stringValue().to_string().to_lowercase();
            *shown.borrow_mut() = rows
                .iter()
                .filter(|r| q.is_empty() || r.join(" ").to_lowercase().contains(&q))
                .cloned()
                .collect();
            reload.reloadData();
        },
        |_| false,
    );
    let fit = list.clone();
    let sized = Rc::downgrade(&s);
    s.content.on_layout(move || {
        if let Some(s) = sized.upgrade() {
            s.layout();
            let w = scroll.contentSize().width;
            table::fit_columns(&fit, &table::borrowed(&columns), 0, w);
        }
    });
    s.present(Some(&filter));
}
