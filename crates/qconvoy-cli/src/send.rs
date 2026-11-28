//! `send`: a list of files and walked folders, or a watched directory.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use log::{debug, info, warn};
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::escape;
use qconvoy_core::sender::{self, Item, ItemOutcome, OnEvent, SendEvent, SenderSettings};
use qconvoy_core::workers::Workers;
use qconvoy_proto::key::Psk;

use crate::usage::Exit;

/// How often a watched directory is scanned. A file is sent once its size
/// and modification time are unchanged across two scans.
pub const WATCH_INTERVAL: Duration = Duration::from_secs(2);

/// The files under `paths`: files as given, folders walked without
/// following symbolic links, each path once. The walk stops early when
/// `token` is canceled. Errors name the path.
pub fn collect(paths: &[PathBuf], token: &CancelToken) -> (Vec<Item>, Vec<String>) {
    let mut files = BTreeSet::new();
    let mut errors = Vec::new();
    for path in paths {
        match fs::metadata(path) {
            Ok(m) if m.is_file() => {
                files.insert(path.clone());
            }
            Ok(m) if m.is_dir() => walk(path, &mut files, &mut errors, token),
            Ok(_) => errors.push(format!("{}: not a file or folder", escape::path(path))),
            Err(e) => errors.push(format!("{}: {e}", escape::path(path))),
        }
    }
    let mut items = Vec::new();
    for path in files {
        match sender::offered_name(&path) {
            Some(name) => items.push(Item { path, name }),
            None => errors.push(format!("{}: name is not UTF-8", escape::path(&path))),
        }
    }
    (items, errors)
}

fn walk(root: &Path, files: &mut BTreeSet<PathBuf>, errors: &mut Vec<String>, token: &CancelToken) {
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        if token.is_canceled() {
            return;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) => {
                errors.push(format!("{}: {e}", escape::path(&dir)));
                continue;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(t) if t.is_file() => {
                    files.insert(path);
                }
                Ok(t) if t.is_dir() => dirs.push(path),
                Ok(t) if t.is_symlink() => debug!("{}: symbolic link skipped", escape::path(&path)),
                Ok(_) => debug!("{}: not a regular file; skipped", escape::path(&path)),
                Err(e) => errors.push(format!("{}: {e}", escape::path(&path))),
            }
        }
    }
}

/// Prints one outcome line to stdout; a closed stdout is ignored.
fn print(line: &str) {
    let _ = writeln!(io::stdout().lock(), "{line}");
}

fn outcome_line(path: &Path, outcome: &ItemOutcome) -> String {
    let shown = escape::path(path);
    match outcome {
        ItemOutcome::Landed { name, earlier } => format!(
            "landed {shown} as {name}{}",
            if *earlier { " (landed earlier)" } else { "" }
        ),
        ItemOutcome::Failed(why) => format!("failed {shown}: {why}"),
        ItemOutcome::Unknown(why) => format!("unknown {shown}: {why}"),
        ItemOutcome::Canceled => format!("canceled {shown}"),
    }
}

fn on_event(paths: Arc<Vec<PathBuf>>) -> OnEvent {
    Arc::new(move |event| match event {
        SendEvent::Finished { index, outcome } => {
            if let Some(p) = paths.get(index) {
                print(&outcome_line(p, &outcome));
            }
        }
        SendEvent::Retrying {
            index,
            reason,
            wait,
        } => {
            if let Some(p) = paths.get(index) {
                info!("{}: retrying in {wait:?}: {reason}", escape::path(p));
            }
        }
        SendEvent::Progress { .. } => {}
    })
}

/// The exit code for a finished list: failed beats incomplete beats ok.
pub fn exit_for(outcomes: &[ItemOutcome]) -> Exit {
    outcomes
        .iter()
        .map(|o| match o {
            ItemOutcome::Landed { .. } => Exit::Ok,
            ItemOutcome::Unknown(_) | ItemOutcome::Canceled => Exit::Incomplete,
            ItemOutcome::Failed(_) => Exit::Failed,
        })
        .fold(Exit::Ok, |worst, e| match (worst, e) {
            (Exit::Failed, _) | (_, Exit::Failed) => Exit::Failed,
            (Exit::Incomplete, _) | (_, Exit::Incomplete) => Exit::Incomplete,
            _ => Exit::Ok,
        })
}

/// Sends `paths` once. Runs on a worker.
pub fn send_list(
    settings: SenderSettings,
    psk: Psk,
    paths: &[PathBuf],
    workers: &Workers,
    token: &CancelToken,
) -> Exit {
    let (items, errors) = collect(paths, token);
    for e in &errors {
        print(&format!("failed {e}"));
    }
    if token.is_canceled() {
        return Exit::Incomplete;
    }
    let shown = Arc::new(items.iter().map(|i| i.path.clone()).collect::<Vec<_>>());
    match sender::send(settings, psk, items, workers, on_event(shown)) {
        Ok(outcomes) if errors.is_empty() => exit_for(&outcomes),
        Ok(_) => Exit::Failed,
        Err(e) => {
            warn!("send: {e}");
            Exit::Failed
        }
    }
}

type Stamp = (u64, Option<SystemTime>);

/// Regular files directly in `dir` whose names do not start with `.`.
fn scan(dir: &Path) -> io::Result<HashMap<PathBuf, Stamp>> {
    let mut found = HashMap::new();
    for entry in fs::read_dir(dir)?.flatten() {
        if entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_file() {
            found.insert(entry.path(), (meta.len(), meta.modified().ok()));
        }
    }
    Ok(found)
}

/// Sends each file that appears in `dir` and is unchanged for one
/// [`WATCH_INTERVAL`], then removes it once it lands. A file that fails, or
/// cannot be removed, is skipped until it changes. Runs on a worker until
/// `token` is canceled.
pub fn watch(
    settings: SenderSettings,
    psk: Psk,
    dir: &Path,
    workers: &Workers,
    token: &CancelToken,
) -> Exit {
    let mut last: HashMap<PathBuf, Stamp> = HashMap::new();
    let mut skip: HashMap<PathBuf, Stamp> = HashMap::new();
    info!("watching {}", escape::path(dir));
    loop {
        let now = match scan(dir) {
            Ok(n) => n,
            Err(e) => {
                warn!("watch {}: {e}", escape::path(dir));
                HashMap::new()
            }
        };
        skip.retain(|p, stamp| now.get(p) == Some(stamp));
        let ready: Vec<PathBuf> = now
            .iter()
            .filter(|(p, stamp)| last.get(*p) == Some(*stamp) && !skip.contains_key(*p))
            .map(|(p, _)| p.clone())
            .collect();
        last = now;
        if !ready.is_empty() {
            let (items, errors) = collect(&ready, token);
            for e in errors {
                warn!("{e}");
            }
            let stamps: Vec<Option<Stamp>> =
                items.iter().map(|i| last.get(&i.path).copied()).collect();
            let paths: Vec<PathBuf> = items.iter().map(|i| i.path.clone()).collect();
            let shown = Arc::new(paths.clone());
            match sender::send(
                settings.clone(),
                psk.clone(),
                items,
                workers,
                on_event(shown),
            ) {
                Ok(outcomes) => {
                    for ((path, stamp), outcome) in paths.iter().zip(stamps).zip(outcomes) {
                        settle(path, stamp, &outcome, &mut skip);
                    }
                }
                Err(e) => warn!("send: {e}"),
            }
        }
        if token.wait(WATCH_INTERVAL) {
            return Exit::Ok;
        }
    }
}

fn settle(
    path: &Path,
    stamp: Option<Stamp>,
    outcome: &ItemOutcome,
    skip: &mut HashMap<PathBuf, Stamp>,
) {
    let keep = match outcome {
        ItemOutcome::Landed { .. } => match qconvoy_core::durable::remove(path) {
            Ok(()) => false,
            Err(e) => {
                warn!("{}: landed but not removed: {e}", escape::path(path));
                true
            }
        },
        ItemOutcome::Failed(_) => true,
        ItemOutcome::Unknown(_) | ItemOutcome::Canceled => false,
    };
    if keep && let Some(s) = stamp {
        skip.insert(path.to_path_buf(), s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_beats_incomplete_beats_ok() {
        let landed = ItemOutcome::Landed {
            name: "a".into(),
            earlier: false,
        };
        assert_eq!(exit_for(std::slice::from_ref(&landed)), Exit::Ok);
        assert_eq!(
            exit_for(&[landed.clone(), ItemOutcome::Canceled]),
            Exit::Incomplete
        );
        assert_eq!(
            exit_for(&[ItemOutcome::Failed("x".into()), ItemOutcome::Canceled]),
            Exit::Failed
        );
        assert_eq!(exit_for(&[]), Exit::Ok);
    }
}
