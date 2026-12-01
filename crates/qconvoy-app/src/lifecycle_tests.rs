//! Window close against running work: fixed "close right after starting X"
//! cases, a seeded random sequence of actions with the seed printed first,
//! and one real transfer between the two controllers over loopback.
//!
//! `QCONVOY_APP_STRESS_SEED` replays a seed; `QCONVOY_APP_STRESS_ROUNDS`
//! sets the rounds (default 20).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::dispatch::{Dispatcher, ManualDispatcher};
use crate::enablement::Reason;
use crate::fields::{ReceiveFields, SendFields};
use crate::keymap::CommandId;
use crate::receive::engine::{CoreReceive, ReceiveEngine};
use crate::receive::{ReceiveController, ReceiveMsg};
use crate::send::engine::{CoreSend, SendEngine};
use crate::send::{SendController, SendMsg};
use crate::testkit::{
    FakeEngine, FakeReceive, FakeReceiver, FakeSend, TempDir, Utc, key_file, pump, startup,
};
use crate::view::Answer;

/// The close bound the frontends use.
const BOUND: Duration = Duration::from_secs(10);

struct Send {
    d: Arc<ManualDispatcher<SendMsg>>,
    c: SendController<FakeSend>,
    engine: Arc<FakeEngine>,
    dir: TempDir,
}

fn send_rig(hold: bool) -> Send {
    let dir = TempDir::new("life");
    let d = Arc::new(ManualDispatcher::default());
    let engine = FakeEngine::new(hold);
    let post: Arc<dyn Dispatcher<SendMsg>> = d.clone();
    let e: Arc<dyn SendEngine> = engine.clone();
    let mut c = SendController::new(FakeSend::new(), startup::<SendFields>(dir.path()), post, e);
    let (key, _) = key_file(dir.path());
    c.set_host("receiver.example.test");
    c.set_key_file(Some(key));
    pump(&d, &mut c, SendController::handle, |c| {
        c.view().rec.fingerprint.is_some() && !c.view().rec.busy
    });
    let src = dir.path().join("src");
    std::fs::create_dir_all(src.join("sub")).unwrap();
    for n in ["a", "b", "sub/c"] {
        std::fs::write(src.join(n), n.as_bytes()).unwrap();
    }
    c.add_paths(vec![src], None);
    // The add worker posts its rows before it lowers the busy count, and Send
    // is refused while busy.
    pump(&d, &mut c, SendController::handle, |c| {
        c.view().rows.len() == 3 && !c.view().rec.busy
    });
    Send { d, c, engine, dir }
}

struct Recv {
    d: Arc<ManualDispatcher<ReceiveMsg>>,
    c: ReceiveController<FakeReceive>,
    dir: TempDir,
}

fn receive_rig(engine: Arc<dyn ReceiveEngine>) -> Recv {
    let dir = TempDir::new("life");
    let d = Arc::new(ManualDispatcher::default());
    let post: Arc<dyn Dispatcher<ReceiveMsg>> = d.clone();
    let mut c = ReceiveController::new(
        FakeReceive::new(),
        startup::<ReceiveFields>(dir.path()),
        post,
        engine,
        Arc::new(Utc),
    );
    let (key, _) = key_file(dir.path());
    c.set_bind("127.0.0.1");
    c.set_port("1");
    c.set_landing(Some(dir.path().join("in")));
    c.set_key_file(Some(key));
    pump(&d, &mut c, ReceiveController::handle, |c| {
        c.view().rec.fingerprint.is_some() && !c.view().rec.busy
    });
    Recv { d, c, dir }
}

fn close_send(r: Send) {
    let Send { d, c, engine, dir } = r;
    let report = c.close(BOUND);
    assert!(report.is_clean(), "{report:?}");
    assert_eq!(engine.active.load(std::sync::atomic::Ordering::SeqCst), 0);
    d.dispose();
    drop(dir);
}

fn close_receive(r: Recv) {
    let Recv { d, c, dir } = r;
    let report = c.close(BOUND);
    assert!(report.is_clean(), "{report:?}");
    d.dispose();
    drop(dir);
}

#[test]
fn close_right_after_starting_each_send_operation() {
    type Start = fn(&mut SendController<FakeSend>);
    let cases: [(&str, Start); 7] = [
        ("send", |c| c.command(CommandId::Send)),
        ("test connection", |c| c.command(CommandId::TestConnection)),
        ("add folder", |c| {
            c.add_paths(vec![std::env::temp_dir()], None)
        }),
        ("key read", |c| {
            let key = c.view().fields.key_file.clone();
            c.set_key_file(key);
        }),
        ("text", |c| {
            c.set_text_length(1);
            c.queue_text("x".into());
        }),
        ("theme save", |c| c.command(CommandId::ThemeLight)),
        ("delete while sending", |c| {
            c.command(CommandId::Send);
            c.select(&[0]);
            c.command(CommandId::DeleteRows);
        }),
    ];
    for (name, start) in cases {
        let mut r = send_rig(true);
        start(&mut r.c);
        let started = Instant::now();
        close_send(r);
        assert!(started.elapsed() < BOUND, "{name}");
    }
}

#[test]
fn close_right_after_starting_each_receive_operation() {
    let start_and_run = |c: &mut ReceiveController<FakeReceive>,
                         d: &ManualDispatcher<ReceiveMsg>| {
        c.command(CommandId::Receive);
        pump(
            d,
            c,
            ReceiveController::handle,
            ReceiveController::receiving,
        );
    };
    for case in 0..5 {
        let mut r = receive_rig(FakeReceiver::new());
        match case {
            0 => r.c.command(CommandId::Receive),
            1 => {
                start_and_run(&mut r.c, &r.d);
                r.c.command(CommandId::Stop);
            }
            2 => start_and_run(&mut r.c, &r.d),
            3 => {
                r.c.command(CommandId::GenerateKey);
                let ask = r.c.view().rec.last_ask();
                let path = r.dir.path().join("gen.key");
                r.c.answer(ask, Answer::Path(path));
            }
            _ => r.c.command(CommandId::ReceiveAtStartup),
        }
        close_receive(r);
    }
}

/// xorshift64*: the stress test's replayable generator.
struct Rng(u64);

impl Rng {
    fn next(&mut self, below: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) % below.max(1)
    }
}

fn env_u64(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

#[test]
fn random_actions_then_close_leave_no_thread() {
    let seed = env_u64("QCONVOY_APP_STRESS_SEED").unwrap_or_else(|| {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        u64::try_from(t.as_nanos() % u128::from(u64::MAX)).unwrap() | 1
    });
    eprintln!("stress seed {seed} (QCONVOY_APP_STRESS_SEED replays it)");
    let rounds = env_u64("QCONVOY_APP_STRESS_ROUNDS").unwrap_or(20);
    let mut rng = Rng(seed);
    for round in 0..rounds {
        let mut s = send_rig(rng.next(2) == 0);
        let mut r = receive_rig(FakeReceiver::new());
        for _ in 0..rng.next(12) {
            match rng.next(10) {
                0 => s.c.command(CommandId::Send),
                1 => s.c.command(CommandId::Cancel),
                2 => s.c.command(CommandId::TestConnection),
                3 => {
                    let n = usize::try_from(rng.next(3)).unwrap();
                    s.c.select(&[n]);
                    s.c.command(CommandId::DeleteRows);
                }
                4 => {
                    s.c.select(&[usize::try_from(rng.next(3)).unwrap()]);
                    s.c.command(CommandId::MoveToTop);
                }
                5 => s.engine.release(),
                6 => r.c.command(CommandId::Receive),
                7 => r.c.command(CommandId::Stop),
                8 => std::thread::sleep(Duration::from_millis(rng.next(20))),
                _ => {
                    s.d.drain(|m| s.c.handle(m)).unwrap();
                    r.d.drain(|m| r.c.handle(m)).unwrap();
                }
            }
        }
        let started = Instant::now();
        if rng.next(2) == 0 {
            close_send(s);
            close_receive(r);
        } else {
            close_receive(r);
            close_send(s);
        }
        assert!(started.elapsed() < BOUND, "round {round} of seed {seed}");
    }
}

#[test]
fn a_real_transfer_between_the_two_controllers() {
    let core: Arc<dyn ReceiveEngine> = Arc::new(CoreReceive);
    let mut r = receive_rig(core);
    r.c.set_port(&ephemeral().to_string());
    r.c.command(CommandId::Receive);
    pump(
        &r.d,
        &mut r.c,
        ReceiveController::handle,
        ReceiveController::receiving,
    );
    let port = r.c.address().unwrap().port();

    let dir = TempDir::new("life");
    let d = Arc::new(ManualDispatcher::default());
    let post: Arc<dyn Dispatcher<SendMsg>> = d.clone();
    let e: Arc<dyn SendEngine> = Arc::new(CoreSend);
    let mut c = SendController::new(FakeSend::new(), startup::<SendFields>(dir.path()), post, e);
    c.set_host("127.0.0.1");
    c.set_port(&port.to_string());
    c.set_key_file(r.c.view().fields.key_file.clone());
    pump(&d, &mut c, SendController::handle, |c| {
        c.view().rec.fingerprint.is_some() && !c.view().rec.busy
    });
    // Larger than every chunk and buffer size of the transfer path (8 MiB).
    let body: Vec<u8> = (0..9 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
    let file: PathBuf = dir.path().join("big.bin");
    std::fs::write(&file, &body).unwrap();
    c.add_paths(vec![file], None);
    pump(&d, &mut c, SendController::handle, |c| {
        c.view().rows.len() == 1 && !c.view().rec.busy
    });
    c.command(CommandId::Send);
    assert_eq!(c.command_state(CommandId::Send), Err(Reason::Sending));
    // Bounded by progress: on a loaded runner the debug build moves 9 MiB
    // in more than 10 s while the row's state keeps changing.
    let mut seen = (String::new(), None);
    let mut last = Instant::now();
    while !(c.view().rows[0].status == "Landed" && !c.view().rec.status.starts_with("Sending")) {
        let row = &c.view().rows[0];
        let now = (row.status.clone(), row.progress);
        if now != seen {
            seen = now;
            last = Instant::now();
        }
        assert!(
            last.elapsed() < Duration::from_secs(10),
            "no progress in 10 s at {seen:?}"
        );
        d.wait(Duration::from_millis(20));
        d.drain(|m| c.handle(m)).unwrap();
    }
    pump(&r.d, &mut r.c, ReceiveController::handle, |c| {
        c.log().rows().len() == 1
    });
    let landed = r.c.log().rows()[0].path.clone();
    assert_eq!(std::fs::read(landed).unwrap(), body);
    let report = c.close(BOUND);
    assert!(report.is_clean(), "{report:?}");
    close_receive(r);
}

/// A port free now on loopback. The port field refuses 0, so the test
/// binds port 0 once to find a free one.
fn ephemeral() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}
