//! Dialogs: the sheet helper every dialog is built on, and the
//! controller's `Ask` dialogs.
//!
//! Every dialog is a sheet on the window that opened it: modal to that
//! window, with no nested run loop, so worker results and the watchdog's
//! probe keep running while it is open. A sheet opened from a sheet
//! (Manage Profiles, About) sits on that sheet. [`Sheet`] lays out rows top
//! to bottom with the dialog margins, puts the title in a bold first row
//! (a sheet has no title bar), closes on Escape and runs its default
//! button on Enter. Text prompts and questions are `NSAlert` sheets and
//! file choosers `NSOpenPanel` and `NSSavePanel` sheets, which order their
//! buttons default last and confirm a replacement. Each dialog answers
//! once.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use block2::RcBlock;
use objc2::Message;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSAlert, NSButton, NSControl, NSModalResponse, NSModalResponseOK, NSOpenPanel,
    NSSavePanel, NSScrollView, NSSecureTextField, NSTextField, NSTextView, NSView, NSWindow,
};
use objc2_foundation::{NSSize, NSString};
use qconvoy_app::catalog;
use qconvoy_app::keymap::display;
use qconvoy_app::labels::{self, Control, Part};
use qconvoy_app::view::{Answer, Ask, AskId, FileKind, Secret};
use zeroize::Zeroizing;

use crate::icons::Icon;
use crate::sys::{self, FieldDelegate, Flipped, Panel, Target, mtm};
use crate::widgets::{self, Weight};

/// Where a dialog's answer goes.
pub type Respond = Rc<dyn Fn(AskId, Answer)>;

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

/// One row of a sheet.
pub enum Row {
    /// A view across the row; `height` `None` takes the view's own height,
    /// and a `fill` row takes the extra height of a resizable sheet.
    View {
        /// The view.
        view: Retained<NSView>,
        /// Its height, or its own.
        height: Option<f64>,
        /// Takes the extra height.
        fill: bool,
    },
    /// Views left to right at their own widths, a unit apart, centered on
    /// the row.
    Line(Vec<Retained<NSView>>),
    /// The button row: `left` at the left, `right` at the right, the last
    /// of `right` the default.
    Buttons {
        /// Extra buttons (Licenses, Copy).
        left: Vec<Retained<NSButton>>,
        /// The dialog's own buttons, default last.
        right: Vec<Retained<NSButton>>,
    },
}

type Action = Rc<dyn Fn()>;

/// A sheet over its owner window.
pub struct Sheet {
    /// The sheet's window.
    pub panel: Retained<Panel>,
    /// Its content view, y down.
    pub content: Retained<Flipped>,
    owner: Retained<NSWindow>,
    target: Retained<Target>,
    actions: Rc<RefCell<HashMap<isize, Action>>>,
    rows: Rc<RefCell<Vec<Row>>>,
    on_end: Rc<RefCell<Vec<Action>>>,
    width: Cell<f64>,
    fields: RefCell<Vec<Retained<FieldDelegate>>>,
    ended: Rc<Cell<bool>>,
}

impl Sheet {
    /// A sheet titled `title` over `owner`, at least `width` points wide;
    /// `resizable` adds a resize edge.
    pub fn new(owner: &NSWindow, title: &str, width: f64, resizable: bool) -> Rc<Sheet> {
        let panel = Panel::new(resizable);
        panel.setTitle(&ns(title));
        let content = Flipped::new();
        panel.setContentView(Some(content.view()));
        let actions: Rc<RefCell<HashMap<isize, Action>>> = Rc::default();
        let run = Rc::clone(&actions);
        let target = Target::new(move |tag| {
            let f = run.borrow().get(&tag).cloned();
            if let Some(f) = f {
                f();
            }
        });
        let sheet = Rc::new(Sheet {
            panel,
            content,
            owner: owner.retain(),
            target,
            actions,
            rows: Rc::default(),
            on_end: Rc::default(),
            width: Cell::new(widgets::scaled(width)),
            fields: RefCell::new(Vec::new()),
            ended: Rc::default(),
        });
        let heading = widgets::label(title);
        heading.setFont(Some(&widgets::font(Weight::Bold)));
        sheet.add(Row::View {
            view: Retained::into_super(Retained::into_super(heading)),
            height: None,
            fill: false,
        });
        let weak = Rc::downgrade(&sheet);
        sheet.panel.on_cancel(move || {
            if let Some(s) = weak.upgrade() {
                s.close();
            }
        });
        let weak = Rc::downgrade(&sheet);
        sheet.content.on_layout(move || {
            if let Some(s) = weak.upgrade() {
                s.layout();
            }
        });
        sheet
    }

    /// Adds `row` below the others.
    pub fn add(&self, row: Row) {
        match &row {
            Row::View { view, .. } => self.content.addSubview(view),
            Row::Line(views) => views.iter().for_each(|v| self.content.addSubview(v)),
            Row::Buttons { left, right } => {
                left.iter()
                    .chain(right)
                    .for_each(|b| self.content.addSubview(b));
            }
        }
        self.rows.borrow_mut().push(row);
    }

    /// Runs `f` on `control`'s action (a click, a drop-down choice).
    pub fn on_action(&self, control: &NSControl, f: impl Fn() + 'static) {
        let tag = isize::try_from(self.actions.borrow().len())
            .unwrap_or(0)
            .saturating_add(1);
        self.actions.borrow_mut().insert(tag, Rc::new(f));
        sys::bind(control, &self.target, tag);
    }

    /// A button running `f`; `icon` before its text.
    pub fn button(
        &self,
        text: &str,
        icon: Option<Icon>,
        f: impl Fn() + 'static,
    ) -> Retained<NSButton> {
        let b = widgets::button(text, icon);
        self.on_action(&b, f);
        b
    }

    /// A Close button: it closes the sheet.
    pub fn close_button(self: &Rc<Self>) -> Retained<NSButton> {
        let weak = Rc::downgrade(self);
        self.button(catalog::CLOSE, None, move || {
            if let Some(s) = weak.upgrade() {
                s.close();
            }
        })
    }

    /// Runs `f` when the sheet ends, however it closes.
    pub fn on_end(&self, f: impl Fn() + 'static) {
        self.on_end.borrow_mut().push(Rc::new(f));
    }

    /// Calls `changed` after each edit of `field` and `command` with each
    /// command its editor is about to run; Escape in the field closes the
    /// sheet unless `command` takes it.
    pub fn watch_field(
        self: &Rc<Self>,
        field: &NSTextField,
        changed: impl Fn() + 'static,
        command: impl Fn(&str) -> bool + 'static,
    ) {
        let weak = Rc::downgrade(self);
        let delegate = FieldDelegate::new(
            move |_| changed(),
            move |_, sel| {
                if command(sel) {
                    return true;
                }
                if sel == "cancelOperation:" {
                    if let Some(s) = weak.upgrade() {
                        s.close();
                    }
                    return true;
                }
                false
            },
        );
        sys::set_field_delegate(field, &delegate);
        self.fields.borrow_mut().push(delegate);
    }

    fn natural(&self) -> NSSize {
        let u = widgets::unit();
        let mut w = self.width.get();
        let mut h = 2.0 * u;
        for (i, row) in self.rows.borrow().iter().enumerate() {
            if i > 0 {
                h += if matches!(row, Row::Buttons { .. }) {
                    2.0 * u
                } else {
                    u
                };
            }
            let (rw, rh) = row_size(row);
            w = w.max(rw);
            h += rh;
        }
        NSSize::new(w + 4.0 * u, h + 2.0 * u)
    }

    /// Lays the rows out in the content view's size.
    pub fn layout(&self) {
        let u = widgets::unit();
        let size = self.content.frame().size;
        let natural = self.natural();
        let rows = self.rows.borrow();
        let fills = rows
            .iter()
            .filter(|r| matches!(r, Row::View { fill: true, .. }))
            .count();
        let extra = if fills > 0 {
            (size.height - natural.height).max(0.0) / fills as f64
        } else {
            0.0
        };
        let x = 2.0 * u;
        let w = size.width - 4.0 * u;
        let mut y = 2.0 * u;
        for (i, row) in rows.iter().enumerate() {
            if i > 0 {
                y += if matches!(row, Row::Buttons { .. }) {
                    2.0 * u
                } else {
                    u
                };
            }
            let (_, rh) = row_size(row);
            match row {
                Row::View { view, fill, .. } => {
                    let h = rh + if *fill { extra } else { 0.0 };
                    widgets::place(view, x, y, w, h);
                    y += h;
                }
                Row::Line(views) => {
                    let mut at = x;
                    for v in views {
                        let s = widgets::fit(v);
                        widgets::place(v, at, y + (rh - s.height) / 2.0, s.width, s.height);
                        at += s.width + u;
                    }
                    y += rh;
                }
                Row::Buttons { left, right } => {
                    let mut at = x;
                    for b in left {
                        let s = widgets::fit(b);
                        widgets::place(b, at, y, s.width, rh);
                        at += s.width + u;
                    }
                    let mut end = x + w;
                    for b in right.iter().rev() {
                        let s = widgets::fit(b);
                        end -= s.width;
                        widgets::place(b, end, y, s.width, rh);
                        end -= u;
                    }
                    y += rh;
                }
            }
        }
    }

    /// Shows the sheet over its owner, sized to its rows, with `first`
    /// focused; the last right-hand button is the default.
    pub fn present(self: &Rc<Self>, first: Option<&NSView>) {
        if let Some(Row::Buttons { right, .. }) = self.rows.borrow().last()
            && let Some(b) = right.last()
        {
            b.setKeyEquivalent(&ns("\r"));
        }
        let size = self.natural();
        self.panel.setContentSize(size);
        self.panel.setContentMinSize(size);
        self.layout();
        if let Some(v) = first {
            self.panel.setInitialFirstResponder(Some(v));
        }
        let keep = Rc::clone(self);
        let done = RcBlock::new(move |_: NSModalResponse| {
            keep.ended.set(true);
            keep.panel.orderOut(None);
            let ends: Vec<Action> = keep.on_end.borrow().clone();
            ends.iter().for_each(|f| f());
        });
        self.owner
            .beginSheet_completionHandler(self.panel.window(), Some(&done));
    }

    /// Ends the sheet; its end callbacks run.
    pub fn close(&self) {
        if !self.ended.get() {
            self.owner.endSheet(self.panel.window());
        }
    }

    /// True once the sheet ended.
    pub fn ended(&self) -> bool {
        self.ended.get()
    }
}

fn row_size(row: &Row) -> (f64, f64) {
    let u = widgets::unit();
    match row {
        Row::View { view, height, .. } => {
            let s = widgets::fit(view);
            (s.width, height.map_or(s.height, widgets::scaled))
        }
        Row::Line(views) => {
            let sizes: Vec<NSSize> = views.iter().map(|v| widgets::fit(v)).collect();
            let w = sizes.iter().map(|s| s.width).sum::<f64>()
                + u * sizes.len().saturating_sub(1) as f64;
            (w, sizes.iter().map(|s| s.height).fold(0.0, f64::max))
        }
        Row::Buttons { left, right } => {
            let sizes: Vec<NSSize> = left.iter().chain(right).map(|b| widgets::fit(b)).collect();
            let w = sizes.iter().map(|s| s.width).sum::<f64>() + u * (sizes.len() + 1) as f64;
            (w, sizes.iter().map(|s| s.height).fold(0.0, f64::max))
        }
    }
}

/// `view` as an `NSView`.
pub fn view<T: AsRef<NSView>>(v: &T) -> Retained<NSView> {
    v.as_ref().retain()
}

/// A wrapping label for a dialog's message, at most `width` points wide.
pub fn message(text: &str, width: f64) -> Retained<NSTextField> {
    let l = NSTextField::wrappingLabelWithString(&ns(text), mtm());
    l.setPreferredMaxLayoutWidth(widgets::scaled(width));
    widgets::zoomed(&l, Weight::Body);
    l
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

/// Answers once: the first call wins, later ones do nothing.
pub fn once(respond: Respond, id: AskId) -> Rc<dyn Fn(Answer)> {
    let done = Rc::new(Cell::new(false));
    Rc::new(move |answer| {
        if !done.replace(true) {
            respond(id, answer);
        }
    })
}

/// Opens the dialog for `ask` over `owner`. `Ask::Update` is opened by
/// `crate::about::update`.
pub fn ask(owner: &NSWindow, id: AskId, ask: Ask, respond: Respond) {
    let answer = once(respond, id);
    match ask {
        Ask::Text {
            title,
            prompt,
            initial,
        } => text(owner, title, prompt, &initial, false, answer),
        Ask::Confirm { title, text } => confirm(owner, title, &text, answer),
        Ask::KeyText => text(
            owner,
            catalog::ENTER_KEY_TITLE,
            catalog::ENTER_KEY_PROMPT,
            "",
            true,
            answer,
        ),
        Ask::OpenFiles(kind) => choose(owner, kind, Pick::Many, answer),
        Ask::Open(kind) => {
            let pick = match kind {
                FileKind::SendFolder | FileKind::Directory => Pick::Folder,
                _ => Pick::One,
            };
            choose(owner, kind, pick, answer);
        }
        Ask::Save(kind) => choose(owner, kind, Pick::Save, answer),
        Ask::Update(_) => answer(Answer::Canceled),
    }
}

/// The first button's response of an `NSAlert`.
const FIRST_BUTTON: NSModalResponse = 1000;

fn alert(title: &str, text: &str, buttons: [&str; 2]) -> Retained<NSAlert> {
    let a = NSAlert::new(mtm());
    a.setMessageText(&ns(title));
    a.setInformativeText(&ns(text));
    for b in buttons {
        a.addButtonWithTitle(&ns(&display(b)));
    }
    a
}

fn text(
    owner: &NSWindow,
    title: &str,
    prompt: &str,
    initial: &str,
    secret: bool,
    answer: Rc<dyn Fn(Answer)>,
) {
    let a = alert(title, prompt, [catalog::OK, catalog::CANCEL]);
    let field: Retained<NSTextField> = if secret {
        let f = NSSecureTextField::new(mtm());
        let l = labels::label(Control::Part(Part::KeyText));
        f.setAccessibilityLabel(Some(&ns(l.name)));
        f.setAccessibilityHelp(Some(&ns(l.hint)));
        Retained::into_super(f)
    } else {
        let f = widgets::field();
        f.setStringValue(&ns(initial));
        f.setAccessibilityLabel(Some(&ns(prompt)));
        f
    };
    field.setFrameSize(NSSize::new(
        widgets::scaled(320.0),
        widgets::fit(&field).height,
    ));
    a.setAccessoryView(Some(&field));
    a.window().setInitialFirstResponder(Some(&field));
    let read = field.clone();
    let done = RcBlock::new(move |response: NSModalResponse| {
        let value = Zeroizing::new(read.stringValue().to_string());
        // The masked field's text leaves AppKit's copy in the field.
        read.setStringValue(&ns(""));
        answer(match (response, secret) {
            (FIRST_BUTTON, true) => Answer::Secret(Secret(value)),
            (FIRST_BUTTON, false) => Answer::Text(value.to_string()),
            _ => Answer::Canceled,
        });
    });
    a.beginSheetModalForWindow_completionHandler(owner, Some(&done));
}

fn confirm(owner: &NSWindow, title: &str, text: &str, answer: Rc<dyn Fn(Answer)>) {
    let a = alert(title, text, [catalog::YES, catalog::NO]);
    let done = RcBlock::new(move |response: NSModalResponse| {
        answer(if response == FIRST_BUTTON {
            Answer::Yes
        } else {
            Answer::Canceled
        });
    });
    a.beginSheetModalForWindow_completionHandler(owner, Some(&done));
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pick {
    One,
    Many,
    Folder,
    Save,
}

fn choose(owner: &NSWindow, kind: FileKind, pick: Pick, answer: Rc<dyn Fn(Answer)>) {
    let title = catalog::chooser_title(kind, pick == Pick::Save);
    if pick == Pick::Save {
        let panel = NSSavePanel::savePanel(mtm());
        panel.setMessage(Some(&ns(title)));
        panel.setCanCreateDirectories(true);
        if let Some(name) = catalog::chooser_name(kind) {
            panel.setNameFieldStringValue(&ns(name));
        }
        let read = panel.clone();
        let done = RcBlock::new(move |response: NSModalResponse| {
            let path = (response == NSModalResponseOK)
                .then(|| read.URL().and_then(|u| u.to_file_path()))
                .flatten();
            answer(path.map_or(Answer::Canceled, Answer::Path));
        });
        panel.beginSheetModalForWindow_completionHandler(owner, &done);
        return;
    }
    let panel = NSOpenPanel::openPanel(mtm());
    panel.setMessage(Some(&ns(title)));
    panel.setCanChooseFiles(pick != Pick::Folder);
    panel.setCanChooseDirectories(pick == Pick::Folder || kind == FileKind::SendFolder);
    panel.setCanCreateDirectories(pick == Pick::Folder);
    panel.setAllowsMultipleSelection(pick == Pick::Many);
    let read = panel.clone();
    let done = RcBlock::new(move |response: NSModalResponse| {
        if response != NSModalResponseOK {
            answer(Answer::Canceled);
            return;
        }
        let paths: Vec<PathBuf> = read
            .URLs()
            .iter()
            .filter_map(|u| u.to_file_path())
            .collect();
        answer(match (pick, paths.first()) {
            (_, None) => Answer::Canceled,
            (Pick::Many, Some(_)) => Answer::Paths(paths),
            (_, Some(p)) => Answer::Path(p.clone()),
        });
    });
    panel.beginSheetModalForWindow_completionHandler(owner, &done);
}

/// The Show Key dialog: the note, the key text (read-only, selectable),
/// Copy Key and Close. The text stays in AppKit's field until it closes.
pub fn show_key(owner: &NSWindow, key: Secret) {
    let s = Sheet::new(owner, catalog::SHOW_KEY_TITLE, 420.0, false);
    s.add(Row::View {
        view: view(&message(catalog::SHOW_KEY_TEXT, 420.0)),
        height: None,
        fill: false,
    });
    let field = widgets::read_only();
    field.setStringValue(&ns(&key));
    let l = labels::label(Control::Part(Part::KeyText));
    field.setAccessibilityLabel(Some(&ns(l.name)));
    s.add(Row::View {
        view: view(&field),
        height: None,
        fill: false,
    });
    drop(key);
    let copied = field.clone();
    let copy = s.button(catalog::COPY_KEY, Some(Icon::Copy), move || {
        sys::copy_text(&copied.stringValue().to_string());
    });
    let close = s.close_button();
    let cleared = field.clone();
    s.on_end(move || cleared.setStringValue(&ns("")));
    s.add(Row::Buttons {
        left: vec![copy],
        right: vec![close.clone()],
    });
    s.present(Some(&close));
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
    s.present(Some(&scroll));
    s
}

/// The sheet showing on `owner`, if any.
pub fn open_sheet(owner: &NSWindow) -> Option<Retained<NSWindow>> {
    owner.attachedSheet()
}

/// A weak sheet handle, for callbacks.
pub type WeakSheet = Weak<Sheet>;
