use std::path::Path;
use std::sync::mpsc;

use super::*;
use crate::dispatch::ManualDispatcher;

/// The start-site table: every site and what it shows. A site added to
/// [`Site`], a changed display or a site no code starts fails
/// `every_site_is_listed_and_started`.
const TABLE: [(Site, Shows); 25] = [
    (Site::SendAddPaths, Shows::Busy),
    (Site::SendQueueText, Shows::Busy),
    (Site::SendReadKey, Shows::Busy),
    (Site::SendShowKey, Shows::Busy),
    (Site::SendWriteKey, Shows::Busy),
    (Site::SendTestConnection, Shows::Busy),
    (Site::SendSession, Shows::Progress),
    (Site::SendRemoveText, Shows::Upkeep),
    (Site::ReceiveStart, Shows::Busy),
    (Site::ReceiveStop, Shows::Busy),
    (Site::ReceiveReadKey, Shows::Busy),
    (Site::ReceiveGenerateKey, Shows::Busy),
    (Site::ReceiveExportKey, Shows::Busy),
    (Site::SavePrefs, Shows::Upkeep),
    (Site::SaveProfiles, Shows::Upkeep),
    (Site::ExportProfile, Shows::Busy),
    (Site::ImportProfile, Shows::Busy),
    (Site::ExportCliConfig, Shows::Busy),
    (Site::UpdateCheck, Shows::Busy),
    (Site::UpdateCheckStartup, Shows::Upkeep),
    (Site::Watchdog, Shows::Upkeep),
    (Site::LogFile, Shows::Upkeep),
    (Site::LogFolder, Shows::Upkeep),
    (Site::LogPrune, Shows::Upkeep),
    (Site::ViewRender, Shows::Upkeep),
];

fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let name = path.to_string_lossy().replace('\\', "/");
            out.push((name, std::fs::read_to_string(&path).unwrap()));
        }
    }
}

fn is_test_source(name: &str) -> bool {
    name.ends_with("tests.rs") || name.ends_with("/testkit.rs")
}

#[test]
fn every_site_is_listed_and_started() {
    assert_eq!(Site::ALL.len(), TABLE.len());
    for ((site, shows), listed) in TABLE.iter().zip(Site::ALL) {
        assert_eq!(*site, listed, "table order");
        assert_eq!(site.shows(), *shows, "{site:?} shows");
        assert!(site.thread_name().len() <= 15, "{site:?} thread name");
    }
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let product: Vec<_> = files
        .iter()
        .filter(|(name, _)| !is_test_source(name) && !name.ends_with("/tasks.rs"))
        .collect();
    let mut started = std::collections::BTreeSet::new();
    // A site starts through `Tasks::start`, or through a `Flush` writer.
    for (_, text) in &product {
        let starts = text
            .match_indices(".start(")
            .chain(text.match_indices("Flush::new("));
        for (at, call) in starts {
            let rest = text.get(at + call.len()..).unwrap().trim_start();
            if let Some(site) = rest.strip_prefix("Site::") {
                let end = site.find(|c: char| !c.is_alphanumeric()).unwrap();
                started.insert(site[..end].to_string());
            }
        }
    }
    let listed: std::collections::BTreeSet<_> =
        TABLE.iter().map(|(s, _)| format!("{s:?}")).collect();
    assert_eq!(started, listed, "sites started against sites listed");
    // Threads start only through Tasks: no other file names Workers::spawn.
    for (name, text) in &product {
        assert!(!text.contains(".spawn("), "{name} spawns a thread");
    }
}

#[derive(Debug, PartialEq)]
enum Msg {
    Busy,
    Done(usize),
}

fn tasks() -> (Arc<ManualDispatcher<Msg>>, Tasks<Msg>) {
    let d = Arc::new(ManualDispatcher::default());
    let post: Arc<dyn Dispatcher<Msg>> = d.clone();
    (d, Tasks::new(post, || Msg::Busy))
}

#[test]
fn a_busy_site_raises_the_count_and_lowers_it_on_every_path() {
    let (d, tasks) = tasks();
    let (go, wait) = mpsc::channel::<()>();
    tasks
        .start(Site::ExportProfile, None, move |_| {
            let _ = wait.recv_timeout(Duration::from_secs(30));
            Some(Msg::Done(1))
        })
        .unwrap();
    assert_eq!(tasks.busy_count(), 1);
    tasks
        .start(Site::SendSession, None, |_| Some(Msg::Done(2)))
        .unwrap();
    assert!(tasks.busy_count() <= 1, "a progress site is not busy");
    tasks
        .start(Site::ImportProfile, None, |_| panic!("test panic"))
        .unwrap();
    go.send(()).unwrap();
    tasks.close(Duration::from_secs(5)).unwrap();
    assert_eq!(tasks.busy_count(), 0);
    assert_eq!(tasks.take_panicked(), vec!["import-profile".to_string()]);
    let mut seen = Vec::new();
    d.drain(|m| seen.push(m)).unwrap();
    assert!(seen.contains(&Msg::Done(1)) && seen.contains(&Msg::Done(2)));
    // One busy message per busy task, the panicking one included, each after
    // its task's result.
    assert_eq!(seen.iter().filter(|m| **m == Msg::Busy).count(), 2);
    let done = seen.iter().position(|m| *m == Msg::Done(1)).unwrap();
    assert!(seen.iter().skip(done).any(|m| *m == Msg::Busy));
}

#[test]
fn a_start_after_close_is_refused_with_the_count_lowered() {
    let (d, tasks) = tasks();
    tasks.close(Duration::from_secs(1)).unwrap();
    let r = tasks.start(Site::ExportProfile, None, |_| Some(Msg::Done(0)));
    assert!(matches!(r, Err(SpawnError::Closed)));
    assert!(tasks.run().is_err());
    assert_eq!(tasks.busy_count(), 0);
    let mut seen = Vec::new();
    d.drain(|m| seen.push(m)).unwrap();
    assert_eq!(seen, vec![Msg::Busy]);
}

#[test]
fn close_cancels_runs_and_their_work() {
    let (_d, tasks) = tasks();
    let run = tasks.run().unwrap();
    run.workers()
        .spawn("in-run", |token| {
            token.wait(Duration::from_secs(30));
        })
        .unwrap();
    let token = run.token().clone();
    tasks
        .start(Site::SendTestConnection, Some(token), |t| {
            t.wait(Duration::from_secs(30));
            None
        })
        .unwrap();
    let started = Instant::now();
    tasks.close(Duration::from_secs(5)).unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(run.workers().running().is_empty());
}
