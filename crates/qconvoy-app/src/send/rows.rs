//! Rendering of the Send table and the handling of row events from a batch.

use std::ops::Range;
use std::path::PathBuf;

use qconvoy_core::escape;
use qconvoy_core::sender::{Item, ItemOutcome};

use super::change::Rows;
use super::{RowView, SendController, actions};
use crate::catalog::{self, Text};
use crate::send::batch::Wait;
use crate::send::engine::Progress;
use crate::send::table::{Row, RowId, RowState, Source};
use crate::tasks::Site;
use crate::view::{Request, SendView};

impl<V: SendView> SendController<V> {
    /// Renders `count` rows inserted at `at`, then the selection.
    pub(super) fn render_inserted(&mut self, at: usize, count: usize) {
        let end = at.saturating_add(count);
        let shown: Vec<RowView> = self
            .table
            .rows()
            .get(at..end)
            .unwrap_or_default()
            .iter()
            .map(|r| row_view(r))
            .collect();
        crate::parts::mark("row-views");
        self.view.rows_inserted(at, &shown);
        crate::parts::mark("view-rows");
        self.render_selection();
        crate::parts::mark("selection");
    }

    /// Renders a move, then the selection; an empty `order` moved nothing.
    pub(super) fn render_moved(&mut self, order: &[Range<usize>]) {
        if !order.is_empty() {
            self.view.rows_moved(order);
        }
        crate::parts::mark("view-rows");
        self.render_selection();
        crate::parts::mark("selection");
    }

    pub(super) fn render_selection(&mut self) {
        self.view.set_selection(self.table.selected());
        self.render_details();
    }

    pub(super) fn render_row(&mut self, id: RowId) {
        if let Some((index, row)) = self.table.find(id) {
            let shown = row_view(row);
            self.view.set_row(index, &shown);
            if self.single().is_some_and(|r| r.id == id) {
                self.render_details();
            }
        }
    }

    pub(super) fn render_details(&mut self) {
        let text = self.single().map(details).unwrap_or_default();
        self.view.set_details(&text);
    }

    /// The one selected row.
    pub(super) fn single(&self) -> Option<&Row> {
        match self.table.selected() {
            [one] => self.table.rows().get(*one).map(Box::as_ref),
            _ => None,
        }
    }

    /// Renders busy, status and the enabled state of every control and
    /// command.
    pub(super) fn refresh(&mut self) {
        let c = self.connection();
        self.base.set_connection(&mut self.view, c);
        self.view.set_busy(self.base.busy());
        let controls = self.shown_controls.changes(self.controls());
        if !controls.is_empty() {
            self.view.set_controls(&controls);
        }
        let commands = self.shown_commands.changes(self.commands());
        if !commands.is_empty() {
            self.view.set_commands(&commands);
        }
        // Last: a worker that frees rows while the view changes its own makes
        // the view wait for the allocator.
        if !self.gone.is_empty() {
            let gone = std::mem::take(&mut self.gone);
            self.drop_rows(gone);
        }
    }

    pub(super) fn set_state(&mut self, id: RowId, state: RowState, note: Option<String>) {
        if let Some((_, row)) = self.table.get_mut(id) {
            row.state = state;
            row.note = note;
        }
        self.render_row(id);
    }

    pub(super) fn progress(&mut self, id: RowId, progress: Progress) {
        if let Some(b) = &mut self.batch {
            b.connected = match &progress {
                Progress::Connected | Progress::Done(_) => true,
                Progress::Retrying { connected, .. } => *connected,
                Progress::RetryStarted => b.connected,
            };
            b.ever_connected |= b.connected;
            b.waiting = match &progress {
                Progress::Retrying {
                    why, source: true, ..
                } => {
                    let name = self.table.rows().iter().find(|r| r.id == id);
                    name.map(|r| Wait {
                        row: id,
                        status: catalog::source_retry_wait(
                            &escape::escape(r.item.name.as_bytes()),
                            why,
                        ),
                        source: true,
                    })
                }
                Progress::Retrying {
                    why,
                    connected: false,
                    source: false,
                } => Some(Wait {
                    row: id,
                    status: catalog::send_retry_wait(why),
                    source: false,
                }),
                _ => None,
            };
        }
        if matches!(progress, Progress::Retrying { .. } | Progress::RetryStarted) {
            self.batch_status();
        }
        let Some((_, row)) = self.table.get_mut(id) else {
            return;
        };
        match progress {
            // The row stays Connecting until the receiver accepts the offer.
            Progress::Connected => return,
            Progress::Done(done) if done >= row.size => {
                row.state = RowState::AwaitingAck;
                row.note = None;
            }
            Progress::Done(done) => {
                row.state = RowState::Sending { done };
                row.note = None;
            }
            Progress::Retrying { why, .. } => {
                row.state = RowState::Connecting;
                row.note = Some(why);
            }
            Progress::RetryStarted => {}
        }
        self.render_row(id);
    }

    pub(super) fn finished(&mut self, id: RowId, outcome: ItemOutcome) {
        if let Some(pos) = self.orphans.iter().position(|(o, _)| *o == id) {
            let (_, text) = self.orphans.swap_remove(pos);
            self.remove_texts(text.into_iter().collect());
            return;
        }
        if let Some(b) = &mut self.batch {
            match &outcome {
                ItemOutcome::Landed { .. } => b.ever_connected = true,
                ItemOutcome::Failed(_) | ItemOutcome::Unknown(_) => b.failed = true,
                ItemOutcome::Canceled => {}
            }
            if matches!(outcome, ItemOutcome::Canceled)
                && b.waiting.as_ref().is_some_and(|w| w.row == id)
            {
                b.waiting = None;
            }
        }
        let (state, announce) = match outcome {
            ItemOutcome::Landed { name, earlier } => (RowState::Landed { name, earlier }, true),
            ItemOutcome::Failed(why) => (RowState::Failed(why), true),
            ItemOutcome::Unknown(why) => (RowState::Unknown(why), true),
            ItemOutcome::Canceled => (RowState::Canceled, false),
        };
        let name = self.table.find(id).map(|(_, r)| r.item.name.clone());
        let landed = matches!(state, RowState::Landed { .. });
        let shown = catalog::row_state(&state).to_string();
        self.set_state(id, state, None);
        if announce && let Some(name) = name {
            self.view
                .request(Request::Announce(catalog::row_announcement(&name, &shown)));
        }
        if landed {
            let text = self.table.find(id).and_then(|(_, r)| match &r.source {
                Source::Text(p) => Some(p.clone()),
                Source::File => None,
            });
            self.remove_texts(text.into_iter().collect());
        }
        self.batch_status();
    }

    pub(super) fn session_ended(&mut self) {
        let ended = match &mut self.batch {
            Some(b) => {
                b.live = b.live.saturating_sub(1);
                b.live == 0
            }
            None => false,
        };
        if ended {
            if let Some(b) = self.batch.take() {
                self.last_link = b.result();
            }
            // Rows a canceled batch never claimed go back to Queued; rows
            // claimed but never finished are Canceled.
            let stranded: Vec<RowId> = self
                .table
                .rows()
                .iter()
                .filter(|r| r.state.in_transfer())
                .map(|r| r.id)
                .collect();
            stranded
                .into_iter()
                .for_each(|id| self.set_state(id, RowState::Canceled, None));
            let text = catalog::batch_done(&self.counts());
            self.base.set_status(&mut self.view, text);
        }
    }

    /// Returns every Canceled row to Queued. The outbox keeps a canceled
    /// file's message id, so its next delivery resumes from the last
    /// confirmed chunk.
    pub(super) fn requeue_canceled(&mut self) {
        let canceled: Vec<RowId> = self
            .table
            .rows()
            .iter()
            .filter(|r| r.state == RowState::Canceled)
            .map(|r| r.id)
            .collect();
        canceled
            .into_iter()
            .for_each(|id| self.set_state(id, RowState::Queued, None));
    }

    /// The status line while a batch runs: the wait's line while a delivery
    /// waits to retry, else the counts.
    pub(super) fn batch_status(&mut self) {
        let text = match &self.batch {
            Some(b) => match &b.waiting {
                Some(w) => w.status.clone(),
                None => catalog::batch_running(&self.counts()),
            },
            None => return,
        };
        self.base.set_status(&mut self.view, text);
    }

    pub(super) fn counts(&self) -> catalog::Counts {
        let mut c = catalog::Counts::default();
        for r in self.table.rows() {
            c.total = c.total.saturating_add(1);
            let slot = match r.state {
                RowState::Queued => &mut c.queued,
                RowState::Connecting | RowState::Sending { .. } | RowState::AwaitingAck => {
                    &mut c.sending
                }
                RowState::Landed { .. } => &mut c.landed,
                RowState::Failed(_) => &mut c.failed,
                RowState::Canceled => &mut c.canceled,
                RowState::Unknown(_) => &mut c.unknown,
            };
            *slot = slot.saturating_add(1);
        }
        c
    }

    /// Keeps a running batch's queue equal to the Queued rows in order.
    pub(super) fn sync_queue(&self) {
        if let Some(b) = &self.batch {
            b.set_queue(self.queued_items());
        }
    }

    pub(super) fn queued_items(&self) -> Vec<(RowId, Item)> {
        self.table
            .rows()
            .iter()
            .filter(|r| r.state == RowState::Queued)
            .map(|r| (r.id, r.item.clone()))
            .collect()
    }

    /// Deletes the Text tab files of removed rows on a worker. A removal of
    /// [`DROP_ON_WORKER`] rows or more is freed on that worker too: freeing
    /// 100,000 rows on the UI thread measured 9 to 39 ms (debug build).
    fn drop_rows(&mut self, gone: Rows<Row>) {
        if gone.len() < DROP_ON_WORKER {
            return self.remove_texts(gone.into_iter().filter_map(|r| text_path(*r)).collect());
        }
        let started = self.base.tasks.start(Site::SendRemoveText, None, move |_| {
            let texts: Vec<PathBuf> = gone.into_iter().filter_map(|r| text_path(*r)).collect();
            actions::remove_texts(&texts);
            None
        });
        if let Err(e) = started {
            self.base.fail(&mut self.view, e.to_string());
        }
    }

    pub(super) fn remove_texts(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let started = self.base.tasks.start(Site::SendRemoveText, None, move |_| {
            actions::remove_texts(&paths);
            None
        });
        if let Err(e) = started {
            self.base.fail(&mut self.view, e.to_string());
        }
    }

    /// Replaces the status line after a removal from a table of `before`
    /// rows: the batch counts while one runs, else Ready over an empty
    /// table or the number removed.
    pub(super) fn removal_status(&mut self, before: usize) {
        let gone = before.saturating_sub(self.table.rows().len());
        if gone == 0 {
            return;
        }
        if self.batch.is_some() {
            return self.batch_status();
        }
        let text = if self.table.rows().is_empty() {
            catalog::text(Text::Ready).to_string()
        } else {
            catalog::removed(gone)
        };
        self.base.set_status(&mut self.view, text);
    }

    /// Removes the selected rows not in transfer and renders the removal; the
    /// refresh that ends the command frees them.
    pub(super) fn removed(&mut self) {
        let (mut gone, ranges) = self.table.remove_free_selected();
        self.gone.append(&mut gone);
        crate::parts::mark("table");
        self.sync_queue();
        crate::parts::mark("queue");
        if !ranges.is_empty() {
            self.view.rows_removed(&ranges);
        }
        crate::parts::mark("view-rows");
        self.render_selection();
        crate::parts::mark("selection");
    }
}

/// Removed rows at or past this count are dropped on a worker.
const DROP_ON_WORKER: usize = super::ADD_CHUNK;

fn text_path(row: Row) -> Option<PathBuf> {
    match row.source {
        Source::Text(p) => Some(p),
        Source::File => None,
    }
}

pub(super) fn row_view(row: &Row) -> RowView {
    let progress = match row.state {
        RowState::Sending { done } => Some((done, row.size)),
        _ => None,
    };
    RowView {
        name: escape::escape(row.item.name.as_bytes()),
        size: row.size,
        status: catalog::row_state(&row.state).to_string(),
        progress,
    }
}

pub(super) fn details(row: &Row) -> String {
    catalog::row_details(
        &escape::escape(row.item.name.as_bytes()),
        &match &row.source {
            Source::File => escape::path(&row.item.path),
            Source::Text(_) => catalog::text(catalog::Text::TextRowSource).to_string(),
        },
        row.size,
        &row.state,
        row.note.as_deref(),
    )
}

/// Log lines Copy Details adds.
pub(super) const COPIED_LOG_LINES: usize = 20;

/// Copy Details text: the details of `row`, then the last
/// [`COPIED_LOG_LINES`] of `log` that name its file.
pub(super) fn copied_details(row: &Row, log: &[String]) -> String {
    let name = escape::escape(row.item.name.as_bytes());
    let lines = crate::logs::naming(log, &name, COPIED_LOG_LINES);
    catalog::copied_details(&details(row), &lines)
}
