//! The sync thread of one staging file: `sync_data`, then the resume record
//! with the new confirmed count, off the session thread.
//!
//! At most one sync is in flight. A request covers the chunks written before
//! it, since a sync flushes every write that completed before the call, on any
//! handle of the file. Dropping a [`Syncer`] waits for the sync in flight, so
//! no record write of a closed staging file lands after a later
//! `Staging::begin` of the same id and the thread's file handle is closed.

use std::fs::File;
use std::io;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use crate::clock::now_ms;
use crate::records::{Records, ResumeEntry};
use crate::workers::Workers;

/// The handle a staging file keeps to its sync thread.
pub(super) struct Syncer {
    jobs: Option<Sender<u64>>,
    done: Receiver<io::Result<()>>,
    /// Chunk count of the newest request.
    requested: u64,
    pending: bool,
    failed: bool,
}

impl Syncer {
    /// Starts the sync thread for `file`, whose resume record is `entry`;
    /// `entry.confirmed` is the count already recorded.
    pub(super) fn start(
        workers: &Workers,
        records: &Records,
        file: File,
        entry: ResumeEntry,
    ) -> io::Result<Syncer> {
        let (jobs, rx) = mpsc::channel::<u64>();
        let (tx, done) = mpsc::channel();
        let records = records.clone();
        let requested = entry.confirmed;
        workers
            .spawn("staging-sync", move |_| {
                let mut entry = entry;
                for count in rx {
                    let result = file.sync_data().and_then(|()| {
                        entry.confirmed = count;
                        entry.touched_ms = now_ms();
                        records.put_resume(&entry)
                    });
                    let failed = result.is_err();
                    if tx.send(result).is_err() || failed {
                        break;
                    }
                }
                // The handle closes before `Drop` returns: Windows does not
                // remove or rename an open file.
                drop(file);
                drop(tx);
            })
            .map_err(io::Error::other)?;
        Ok(Syncer {
            jobs: Some(jobs),
            done,
            requested,
            pending: false,
            failed: false,
        })
    }

    /// Chunk count of the newest request.
    pub(super) fn requested(&self) -> u64 {
        self.requested
    }

    /// The error of a finished sync, without waiting.
    pub(super) fn check(&mut self) -> io::Result<()> {
        if !self.pending {
            return self.healthy();
        }
        match self.done.try_recv() {
            Ok(result) => self.finish(result),
            Err(TryRecvError::Empty) => Ok(()),
            Err(TryRecvError::Disconnected) => self.finish(Err(ended())),
        }
    }

    /// Waits for the sync in flight and returns its error.
    pub(super) fn wait(&mut self) -> io::Result<()> {
        if !self.pending {
            return self.healthy();
        }
        let result = self.done.recv().unwrap_or_else(|_| Err(ended()));
        self.finish(result)
    }

    /// Waits for the sync in flight, then requests a sync of the first
    /// `count` chunks.
    pub(super) fn request(&mut self, count: u64) -> io::Result<()> {
        self.wait()?;
        let sent = self.jobs.as_ref().is_some_and(|j| j.send(count).is_ok());
        if !sent {
            return self.finish(Err(ended()));
        }
        self.requested = count;
        self.pending = true;
        Ok(())
    }

    fn finish(&mut self, result: io::Result<()>) -> io::Result<()> {
        self.pending = false;
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    fn healthy(&self) -> io::Result<()> {
        if self.failed {
            Err(io::Error::other("an earlier staging sync failed"))
        } else {
            Ok(())
        }
    }
}

impl Drop for Syncer {
    fn drop(&mut self) {
        self.jobs = None;
        // The thread drops its sender when it ends.
        while self.done.recv().is_ok() {}
    }
}

fn ended() -> io::Error {
    io::Error::other("staging sync thread ended")
}
