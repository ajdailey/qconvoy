//! `MacSendView`: the `SendView` and `WindowView` of `qconvoy-send`. Every
//! method renders what the controller passes and decides nothing; the
//! `WindowView` calls go to the shared frame.

use std::ops::Range;
use std::rc::{Rc, Weak};

use objc2_app_kit::NSTableViewAnimationOptions;
use objc2_foundation::{NSIndexSet, NSMutableIndexSet, NSRange, NSString};
use qconvoy_app::connection::Connection;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::fields::SendFields;
use qconvoy_app::keymap::{CommandId, Program};
use qconvoy_app::labels::Control;
use qconvoy_app::parts;
use qconvoy_app::prefs::Theme;
use qconvoy_app::send::change::Rows;
use qconvoy_app::send::{RowView, SendControl, change};
use qconvoy_app::tasks::CancelToken;
use qconvoy_app::view::{Ask, AskId, Request, SendView, WindowView};

use super::App;
use crate::menus;
use crate::widgets::{self, Weight, set_text};

/// Removals of more rows than this reload the table, since AppKit's
/// `removeRowsAtIndexes:` also unwinds the selection of every removed row,
/// and free the removed rows on a worker: freeing 100,000 on the UI thread
/// measured 17 to 83 ms (release build, macos-15-intel).
const BULK_REMOVE: usize = 1000;

/// The view of the Send window.
pub struct MacSendView {
    app: Weak<App>,
}

impl MacSendView {
    /// A view over the window of `app`.
    pub fn new(app: Weak<App>) -> MacSendView {
        MacSendView { app }
    }

    fn app(&self) -> Option<Rc<App>> {
        self.app.upgrade()
    }
}

/// `ranges` as an index set.
fn index_set(
    ranges: impl IntoIterator<Item = Range<usize>>,
) -> objc2::rc::Retained<NSMutableIndexSet> {
    let set = NSMutableIndexSet::new();
    for r in ranges {
        set.addIndexesInRange(NSRange::new(r.start, r.len()));
    }
    set
}

/// Frees `rows` on a worker. The start runs on a later turn, because the
/// controller is borrowed while it renders a removal; a refused start frees
/// them on the UI thread.
fn free_on_worker(app: &Weak<App>, rows: Rows<RowView>) {
    let app = app.clone();
    crate::wake::later(move || {
        let Some(app) = app.upgrade() else { return };
        let work = Box::new(move |_: &CancelToken| drop(rows));
        app.frame
            .shell
            .with("free-rows", |c| c.start_view_render(work));
    });
}

impl WindowView for MacSendView {
    fn set_busy(&mut self, busy: bool) {
        if let Some(app) = self.app() {
            app.frame.set_busy(busy);
        }
    }

    fn set_status(&mut self, text: &str) {
        if let Some(app) = self.app() {
            app.frame.set_status(text);
        }
    }

    fn set_connection(&mut self, state: Connection, announce: bool) {
        if let Some(app) = self.app() {
            app.frame.set_connection(state, announce);
        }
    }

    fn set_theme(&mut self, theme: Theme) {
        if let Some(app) = self.app() {
            app.frame.set_theme(theme);
        }
    }

    fn set_zoom(&mut self, percent: u16) {
        if let Some(app) = self.app() {
            app.frame.set_zoom(percent);
            let w = &app.w;
            crate::table::zoom(&w.table);
            parts::mark("table-zoom");
            w.tabs.setFont(&widgets::font(Weight::Body));
            for t in [&w.text, &w.details] {
                t.setFont(Some(&widgets::font(Weight::Body)));
            }
            app.frame.layout();
        }
    }

    fn set_profiles(&mut self, names: &[String], selected: Option<usize>) {
        if let Some(app) = self.app() {
            app.frame.set_profiles(names, selected);
        }
    }

    fn set_fingerprint(&mut self, text: Option<&str>) {
        if let Some(app) = self.app() {
            app.frame.set_fingerprint(text);
        }
    }

    fn set_commands(&mut self, states: &[(CommandId, Enabled, Option<bool>)]) {
        let Some(app) = self.app() else { return };
        app.frame.set_commands(states);
        menus::render(&app.w.context, states);
    }

    fn ask(&mut self, id: AskId, ask: Ask) {
        if let Some(app) = self.app() {
            app.frame.ask(id, ask);
        }
    }

    fn request(&mut self, request: Request) {
        if let Some(app) = self.app() {
            app.frame.request(request);
        }
    }
}

impl SendView for MacSendView {
    fn set_fields(&mut self, fields: &SendFields) {
        let Some(app) = self.app() else { return };
        let w = &app.w;
        set_text(&w.host, &fields.host);
        set_text(
            &w.port,
            &fields.port.map(|p| p.to_string()).unwrap_or_default(),
        );
        let at = isize::from(fields.sessions.clamp(1, 4)) - 1;
        if w.sessions.indexOfSelectedItem() != at {
            w.sessions.selectItemAtIndex(at);
        }
        let key = fields
            .key_file
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        set_text(&w.key, &key);
    }

    fn rows_inserted(&mut self, at: usize, shown: &[RowView]) {
        let Some(app) = self.app() else { return };
        let at = {
            let mut rows = app.w.rows.borrow_mut();
            let at = at.min(rows.len());
            rows.splice(at..at, shown.iter().cloned().map(Box::new));
            at
        };
        parts::mark("view-model");
        // A cell-based table takes inserts and removals only between
        // `beginUpdates` and `endUpdates`.
        let t = &app.w.table;
        t.beginUpdates();
        t.insertRowsAtIndexes_withAnimation(
            &index_set(std::iter::once(at..at + shown.len())),
            NSTableViewAnimationOptions::empty(),
        );
        t.endUpdates();
        parts::mark("appkit-insert");
    }

    fn rows_removed(&mut self, ranges: &[Range<usize>]) {
        let Some(app) = self.app() else { return };
        let t = &app.w.table;
        let count: usize = ranges.iter().map(ExactSizeIterator::len).sum();
        if count > BULK_REMOVE {
            let gone = change::take(&mut app.w.rows.borrow_mut(), ranges);
            free_on_worker(&self.app, gone);
            parts::mark("view-model");
            // The controller renders the selection next.
            t.reloadData();
        } else {
            change::remove(&mut app.w.rows.borrow_mut(), ranges);
            parts::mark("view-model");
            t.beginUpdates();
            t.removeRowsAtIndexes_withAnimation(
                &index_set(ranges.iter().cloned()),
                NSTableViewAnimationOptions::empty(),
            );
            t.endUpdates();
        }
        parts::mark("appkit-remove");
    }

    fn rows_moved(&mut self, order: &[Range<usize>]) {
        let Some(app) = self.app() else { return };
        let span = change::reorder(&mut app.w.rows.borrow_mut(), order);
        parts::mark("view-model");
        if !span.is_empty() {
            let all = NSIndexSet::indexSetWithIndexesInRange(NSRange::new(0, 4));
            app.w
                .table
                .reloadDataForRowIndexes_columnIndexes(&index_set(std::iter::once(span)), &all);
        }
        parts::mark("appkit-reload");
    }

    fn set_row(&mut self, index: usize, shown: &RowView) {
        let Some(app) = self.app() else { return };
        let changed = {
            let mut rows = app.w.rows.borrow_mut();
            match rows.get_mut(index) {
                Some(r) if **r != *shown => {
                    (**r).clone_from(shown);
                    true
                }
                _ => false,
            }
        };
        if changed {
            let all = NSIndexSet::indexSetWithIndexesInRange(NSRange::new(0, 4));
            app.w
                .table
                .reloadDataForRowIndexes_columnIndexes(&NSIndexSet::indexSetWithIndex(index), &all);
        }
    }

    fn set_selection(&mut self, selected: &[usize]) {
        let Some(app) = self.app() else { return };
        let t = &app.w.table;
        let set = index_set(change::runs(selected));
        if t.selectedRowIndexes().isEqualToIndexSet(&set) {
            return;
        }
        t.selectRowIndexes_byExtendingSelection(&set, false);
        parts::mark("appkit-select");
        if let Some(first) = selected.first().and_then(|r| isize::try_from(*r).ok()) {
            t.scrollRowToVisible(first);
        }
        parts::mark("appkit-scroll");
    }

    fn set_details(&mut self, text: &str) {
        if let Some(app) = self.app()
            && app.w.details.string().to_string() != text
        {
            app.w.details.setString(&NSString::from_str(text));
        }
    }

    fn set_controls(&mut self, states: &[(SendControl, Enabled)]) {
        let Some(app) = self.app() else { return };
        let controls: Vec<_> = app
            .w
            .controls(&app.frame.profiles)
            .into_iter()
            .map(|(c, v)| (Control::Send(c), v))
            .collect();
        let states: Vec<_> = states
            .iter()
            .map(|(c, e)| (Control::Send(*c), *e))
            .collect();
        app.frame.handoff.render(
            &app.frame.window,
            &controls,
            &states,
            |v, control, enabled| widgets::render(v, Program::Send, control, enabled),
        );
    }
}
