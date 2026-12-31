//! `send`: a list of files and walked folders, or a watched directory.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use log::{info, warn};
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::escape;
use qconvoy_core::sender::{self, Item, ItemOutcome, OnEvent, SendEvent, SenderSettings};
use qconvoy_core::source;
use qconvoy_core::workers::Workers;
use qconvoy_proto::key::Psk;

use crate::output;
use crate::usage::Exit;

/// How often a watched directory is scanned. A file is sent once its size
/// and modification time are unchanged across two scans.
pub const WATCH_INTERVAL: Duration = Duration::from_secs(2);

/// The result line for one item: the state, the path, then the reason, which
/// names the operation that failed and not the path.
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
                output::out_line(&outcome_line(p, &outcome));
            }
        }
        SendEvent::Retrying {
            index,
            reason,
            wait,
            ..
        } => {
            if let Some(p) = paths.get(index) {
                info!("{}: retrying in {wait:?}: {reason}", escape::path(p));
            }
        }
        SendEvent::Connected { .. }
        | SendEvent::Progress { .. }
        | SendEvent::RetryStarted { .. } => {}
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
    let (items, errors) = sender::collect(paths, usize::MAX, token);
    for e in &errors {
        output::out_line(&format!("failed {e}"));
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
/// [`WATCH_INTERVAL`], then removes it once it lands
/// ([`SenderSettings::remove_landed`]). A file that fails for another reason
/// than disk space, or is still there after it landed, is skipped until it
/// changes. Runs on a worker until
/// `token` is canceled.
pub fn watch(
    mut settings: SenderSettings,
    psk: Psk,
    dir: &Path,
    workers: &Workers,
    token: &CancelToken,
) -> Exit {
    let mut last: HashMap<PathBuf, Stamp> = HashMap::new();
    let mut skip: HashMap<PathBuf, Stamp> = HashMap::new();
    settings.remove_landed = true;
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
            // The scan skips links; a link here replaced a file since the scan.
            let mut items = Vec::new();
            for path in ready {
                match sender::named_item(path.clone(), &path) {
                    Ok(i) => items.push(i),
                    Err(e) => warn!("{e}"),
                }
            }
            let stamps: Vec<Option<Stamp>> =
                items.iter().map(|i| last.get(&i.path).copied()).collect();
            let shown = Arc::new(items.iter().map(|i| i.path.clone()).collect::<Vec<_>>());
            match sender::send(
                settings.clone(),
                psk.clone(),
                items.clone(),
                workers,
                on_event(shown),
            ) {
                Ok(outcomes) => {
                    for ((chosen, stamp), outcome) in items.iter().zip(stamps).zip(outcomes) {
                        settle(chosen, stamp, &outcome, &mut skip);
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

/// Records a file to skip until it changes: one that failed, or one still at
/// its path after it landed, which the sender did not remove. A file refused
/// for disk space can fit once other transfers end, so it is offered again.
fn settle(
    chosen: &Item,
    stamp: Option<Stamp>,
    outcome: &ItemOutcome,
    skip: &mut HashMap<PathBuf, Stamp>,
) {
    let path = chosen.path.as_path();
    let keep = match outcome {
        ItemOutcome::Landed { .. } => source::identify(path).is_ok_and(|f| f == chosen.file),
        ItemOutcome::Failed(why) => !why.contains("(INSUFFICIENT_SPACE)"),
        ItemOutcome::Unknown(_) | ItemOutcome::Canceled => false,
    };
    if keep && let Some(s) = stamp {
        skip.insert(path.to_path_buf(), s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TempDir;
    use qconvoy_core::sender::describe_code;
    use qconvoy_proto::reason::Reason;

    #[test]
    fn a_result_line_names_the_path_once() {
        let path = Path::new("a.txt");
        let cases = [
            (
                ItemOutcome::Failed("open: denied".into()),
                "failed a.txt: open: denied",
            ),
            (
                ItemOutcome::Unknown("canceled".into()),
                "unknown a.txt: canceled",
            ),
            (ItemOutcome::Canceled, "canceled a.txt"),
        ];
        for (outcome, line) in cases {
            assert_eq!(outcome_line(path, &outcome), line);
        }
    }

    // A file refused for disk space stays eligible for the next scan.
    #[test]
    fn a_failed_file_is_skipped_unless_the_receiver_lacked_space() {
        let dir = TempDir::new("settle");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, b"a").unwrap();
        let item = sender::named_item(path.clone(), &path).unwrap();
        let stamp = scan(dir.path()).unwrap().get(&path).copied();
        assert!(stamp.is_some());
        let refused = |r: Reason| {
            let why = describe_code(r.into());
            ItemOutcome::Failed(format!("gave up after 3600.0s without progress: {why}"))
        };
        for (reason, skipped) in [(Reason::InsufficientSpace, false), (Reason::TooLarge, true)] {
            let mut skip = HashMap::new();
            settle(&item, stamp, &refused(reason), &mut skip);
            assert_eq!(skip.contains_key(&path), skipped, "{reason}");
        }
    }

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
