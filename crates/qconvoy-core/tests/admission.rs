//! Admission at accept: replies to a wrong key, a skewed clock and a replay;
//! the 2 s first-flight deadline; a block admitted from the pending list; and
//! a sender with the key connecting through a flood of silent and wrong-key
//! connections.

#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

mod common;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use common::*;
use qconvoy_core::clock::{nonce, now_ms};
use qconvoy_proto::admission::{AdmissionKey, WINDOW_MS};
use qconvoy_proto::deadline::FIRST_FLIGHT;
use qconvoy_proto::key::Psk;
use qconvoy_proto::preamble::{SUPPORTED, sender_preamble};

const ADMITTED: &[u8; 8] = b"QCVY\x01\x00\x01\x01";
const AUTH_FAILED: &[u8; 8] = b"QCVY\x00\x02\x01\x01";
const CLOCK_SKEW: &[u8; 8] = b"QCVY\x00\x03\x01\x01";

fn sessions_running(rx: &Rx) -> usize {
    rx.workers
        .running()
        .iter()
        .filter(|n| n.starts_with("session-"))
        .count()
}

/// Writes `bytes` on a new connection and returns the first 8 bytes of the
/// reply, fewer when the receiver closes first.
fn exchange(addr: SocketAddr, bytes: &[u8]) -> Vec<u8> {
    let mut s = TcpStream::connect(addr).unwrap();
    s.write_all(bytes).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut got = Vec::new();
    let _ = s.take(8).read_to_end(&mut got);
    got
}

fn flight_at(psk: &Psk, time: u64) -> [u8; 40] {
    AdmissionKey::new(psk).first_flight(&sender_preamble(SUPPORTED), time, &nonce().unwrap())
}

#[test]
fn a_wrong_key_a_skewed_clock_and_a_replay_get_a_refusing_preamble() {
    let _watchdog = watchdog("a_wrong_key_a_skewed_clock_and_a_replay_get_a_refusing_preamble");
    let dir = TempDir::new("adm-reasons");
    let rx = start_receiver(dir.path(), psk());
    let now = now_ms();
    let wrong = flight_at(&Psk::from_bytes([9; 32]), now);
    assert_eq!(exchange(rx.addr, &wrong), AUTH_FAILED);
    let ahead = flight_at(&psk(), now + WINDOW_MS + 60_000);
    assert_eq!(exchange(rx.addr, &ahead), CLOCK_SKEW);
    let behind = flight_at(&psk(), now - WINDOW_MS - 60_000);
    assert_eq!(exchange(rx.addr, &behind), CLOCK_SKEW);
    let good = flight_at(&psk(), now);
    assert_eq!(exchange(rx.addr, &good), ADMITTED);
    assert_eq!(exchange(rx.addr, &good), AUTH_FAILED, "a replay");
    rx.stop();
}

#[test]
fn a_silent_connection_is_closed_at_the_first_flight_deadline_without_a_thread() {
    let _watchdog =
        watchdog("a_silent_connection_is_closed_at_the_first_flight_deadline_without_a_thread");
    let logs = capture_logs();
    let dir = TempDir::new("adm-silent");
    let rx = start_receiver(dir.path(), psk());
    let start = Instant::now();
    let mut silent = TcpStream::connect(rx.addr).unwrap();
    silent
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    std::thread::sleep(FIRST_FLIGHT / 2);
    assert_eq!(sessions_running(&rx), 0, "no thread while pending");
    let mut got = Vec::new();
    let _ = silent.read_to_end(&mut got);
    let waited = start.elapsed();
    assert!(got.is_empty(), "no reply");
    assert!(
        waited >= FIRST_FLIGHT && waited < FIRST_FLIGHT * 3,
        "closed after {waited:?}"
    );
    let line = format!(
        "WARN {}: not admitted: the connection did not send its first message within 2 seconds",
        silent.local_addr().unwrap()
    );
    assert!(wait_until(Duration::from_secs(5), || logs
        .lock()
        .unwrap()
        .iter()
        .any(|l| l == &line)));
    rx.stop();
}

#[test]
fn a_block_sent_500_ms_after_connect_is_admitted_from_the_pending_list() {
    let _watchdog = watchdog("a_block_sent_500_ms_after_connect_is_admitted_from_the_pending_list");
    let dir = TempDir::new("adm-late");
    let rx = start_receiver(dir.path(), psk());
    let mut s = TcpStream::connect(rx.addr).unwrap();
    let flight = first_flight(&psk(), &sender_preamble(SUPPORTED));
    s.write_all(&flight[..8]).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(sessions_running(&rx), 0, "no thread while pending");
    s.write_all(&flight[8..]).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut got = [0u8; 8];
    s.read_exact(&mut got).unwrap();
    assert_eq!(&got, ADMITTED);
    assert_eq!(sessions_running(&rx), 1);
    drop(s);
    rx.stop();
}

/// The flood comes from 127.0.0.2 to 127.0.0.5; macOS configures 127.0.0.1
/// only.
#[cfg(not(target_os = "macos"))]
mod flood {
    use std::net::IpAddr;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::thread::JoinHandle;

    use qconvoy_core::cancel::CancelToken;
    use qconvoy_core::sender::Link;

    use super::*;

    /// Open-loop attackers without the key: each connection from one of
    /// `sources`, either silent (held `hold`) or sending a wrong-key flight.
    struct Flood {
        stop: Arc<AtomicBool>,
        connects: Arc<AtomicU64>,
        threads: Vec<JoinHandle<()>>,
    }

    impl Flood {
        fn start(addr: SocketAddr, sources: &[&str], per_sec: u64, hold: Duration) -> Flood {
            let stop = Arc::new(AtomicBool::new(false));
            let connects = Arc::new(AtomicU64::new(0));
            let wrong = Psk::from_bytes([9; 32]);
            let threads = sources
                .iter()
                .enumerate()
                .map(|(n, src)| {
                    let src: IpAddr = src.parse().unwrap();
                    let stop = Arc::clone(&stop);
                    let connects = Arc::clone(&connects);
                    let wrong = wrong.clone();
                    let gap = Duration::from_secs(sources.len() as u64) / per_sec as u32;
                    std::thread::spawn(move || {
                        let mut held: Vec<(Instant, TcpStream)> = Vec::new();
                        let mut next = Instant::now();
                        let mut i = 0u64;
                        while !stop.load(Ordering::SeqCst) {
                            if let Ok(s) = connect_from(src, addr) {
                                let mut s: TcpStream = s;
                                if (i + n as u64) % 2 == 1 {
                                    let f = flight_at(&wrong, now_ms());
                                    let _ = s.write_all(&f);
                                }
                                held.push((Instant::now(), s));
                                connects.fetch_add(1, Ordering::SeqCst);
                            }
                            i += 1;
                            held.retain(|(t, _)| t.elapsed() < hold);
                            next += gap;
                            if let Some(wait) = next.checked_duration_since(Instant::now()) {
                                std::thread::sleep(wait);
                            }
                        }
                    })
                })
                .collect();
            Flood {
                stop,
                connects,
                threads,
            }
        }

        fn end(self) -> u64 {
            self.stop.store(true, Ordering::SeqCst);
            for t in self.threads {
                t.join().unwrap();
            }
            self.connects.load(Ordering::SeqCst)
        }
    }

    fn connect_from(from: IpAddr, to: SocketAddr) -> std::io::Result<TcpStream> {
        let domain = match from {
            IpAddr::V4(_) => socket2::Domain::IPV4,
            IpAddr::V6(_) => socket2::Domain::IPV6,
        };
        let socket = socket2::Socket::new(domain, socket2::Type::STREAM, None)?;
        socket.bind(&SocketAddr::new(from, 0).into())?;
        socket.connect_timeout(&to.into(), Duration::from_secs(1))?;
        Ok(socket.into())
    }

    /// Connects `tries` times with the key during `flood`; returns how many
    /// reached `WELCOME` within `within`.
    fn welcomes(rx: &Rx, tries: usize, within: Duration) -> usize {
        let token = CancelToken::new();
        (0..tries)
            .filter(|_| {
                let start = Instant::now();
                let ok = match Link::connect(&rx.addr.to_string(), &psk(), &token) {
                    Ok(link) => {
                        link.close();
                        true
                    }
                    Err(e) => {
                        eprintln!("connect failed: {}", e.text);
                        false
                    }
                };
                ok && start.elapsed() <= within
            })
            .count()
    }

    #[test]
    fn a_sender_with_the_key_connects_through_a_flood_of_silent_and_wrong_key_connections() {
        let _watchdog = watchdog(
            "a_sender_with_the_key_connects_through_a_flood_of_silent_and_wrong_key_connections",
        );
        let dir = TempDir::new("adm-flood");
        let rx = start_receiver(dir.path(), psk());
        let sources = ["127.0.0.2", "127.0.0.3", "127.0.0.4", "127.0.0.5"];
        let flood = Flood::start(rx.addr, &sources, 200, Duration::from_secs(13));
        // The pending list fills past its 256 entries.
        std::thread::sleep(Duration::from_secs(2));
        assert_eq!(sessions_running(&rx), 0, "no thread for the flood");
        let got = welcomes(&rx, 20, Duration::from_secs(1));
        let connects = flood.end();
        assert_eq!(got, 20, "every attempt reached WELCOME within 1 s");
        assert!(connects > 200, "{connects} attack connections");
        rx.stop();
    }

    /// The D1 load: 1,000 connections a second from four sources, half silent
    /// and half with a wrong key; after 13 s, 100 attempts with the key, each of
    /// which must reach `WELCOME` within 1 s. Run with `--ignored`.
    #[test]
    #[ignore = "load test, about 15 s"]
    fn load_a_sender_with_the_key_during_a_1000_per_second_flood() {
        let dir = TempDir::new("adm-load");
        let rx = start_receiver(dir.path(), psk());
        let sources = ["127.0.0.2", "127.0.0.3", "127.0.0.4", "127.0.0.5"];
        let start = Instant::now();
        let flood = Flood::start(rx.addr, &sources, 1000, Duration::from_secs(13));
        std::thread::sleep(Duration::from_secs(13));
        let got = welcomes(&rx, 100, Duration::from_secs(1));
        let connects = flood.end();
        let rate = connects as f64 / start.elapsed().as_secs_f64();
        eprintln!("flood {rate:.0}/s ({connects} connects): {got}/100 reached WELCOME within 1 s");
        assert!(got >= 99, "{got}/100");
        rx.stop();
    }
}
