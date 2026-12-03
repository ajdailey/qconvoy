//! Read-only text in dialogs: the scrolling text area and the text window
//! (Show Log, Licenses, Command-Line Options), whose text runs the default
//! button on Return.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSScrollView, NSTextView, NSWindow};
use qconvoy_app::catalog;

use super::{Row, Sheet, ns, view};
use crate::icons::Icon;
use crate::sys::{self, TextDelegate, mtm};
use crate::widgets::{self, Weight};

impl Sheet {
    /// Runs the default button on Return in the read-only `text`, as in
    /// a field: a text view takes Return as `insertNewline:` before the
    /// sheet's key equivalent sees it.
    pub fn watch_text(self: &Rc<Self>, text: &NSTextView) {
        let weak = Rc::downgrade(self);
        let delegate = TextDelegate::with_command(
            || {},
            move |sel| {
                if sel != "insertNewline:" {
                    return false;
                }
                if let Some(s) = weak.upgrade() {
                    s.run_default();
                }
                true
            },
        );
        text.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        self.texts.borrow_mut().push(delegate);
    }

    /// Clicks the default button, the last of the button row's right.
    fn run_default(&self) {
        let button = match self.rows.borrow().last() {
            Some(Row::Buttons { right, .. }) => right.last().cloned(),
            _ => None,
        };
        if let Some(b) = button {
            sys::fire(&b);
        }
    }
}

/// A read-only text area in a scroll view with a vertical scroll bar that
/// shows only while the text overflows.
pub fn text_area(text: &str) -> (Retained<NSScrollView>, Option<Retained<NSTextView>>) {
    let scroll = NSTextView::scrollableTextView(mtm());
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    let view = scroll
        .documentView()
        .and_then(|v| v.downcast::<NSTextView>().ok());
    if let Some(v) = &view {
        v.setEditable(false);
        v.setSelectable(true);
        v.setString(&ns(text));
        v.setFont(Some(&widgets::font(Weight::Body)));
    }
    (scroll, view)
}

/// A resizable text window over `owner`: the text, Copy and Close.
pub fn text_window(owner: &NSWindow, title: &str, text: &str) -> Rc<Sheet> {
    let s = Sheet::new(owner, title, 560.0, true);
    let (scroll, area) = text_area(text);
    s.add(Row::View {
        view: view(&scroll),
        height: Some(320.0),
        fill: true,
    });
    let copy = s.button(catalog::DIALOG_COPY, Some(Icon::Copy), move || {
        if let Some(a) = &area {
            sys::copy_text(&a.string().to_string());
        }
    });
    let close = s.close_button();
    s.add(Row::Buttons {
        left: vec![copy],
        right: vec![close.clone()],
    });
    if let Some(t) = scroll
        .documentView()
        .and_then(|v| v.downcast::<NSTextView>().ok())
    {
        s.watch_text(&t);
    }
    s.present(Some(&scroll));
    s
}
