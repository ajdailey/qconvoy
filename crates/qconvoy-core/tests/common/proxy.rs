//! A TCP proxy that closes the first connection after a byte count.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// A TCP proxy to `target` that closes the first connection after
/// forwarding `cut_after` bytes from client to server. It logs each accept,
/// and each direction's byte count and what ended it.
pub struct Proxy {
    pub addr: SocketAddr,
    stop: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl Proxy {
    pub fn new(target: SocketAddr, cut_after: u64) -> Proxy {
        Proxy::stalling(target, cut_after, Duration::ZERO)
    }

    /// As [`Proxy::new`], but the first connection stays open for `stall`
    /// after the cut before both sockets are shut down.
    pub fn stalling(target: SocketAddr, cut_after: u64, stall: Duration) -> Proxy {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let addr = socket.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let error = Arc::new(Mutex::new(None));
        let (s, e) = (Arc::clone(&stop), Arc::clone(&error));
        let thread = std::thread::spawn(move || {
            let mut pumps = Vec::new();
            guarded(&e, "proxy accept thread", || {
                accept_loop(&socket, target, cut_after, stall, &s, &e, &mut pumps)
            });
            for p in pumps {
                let _ = p.join();
            }
        });
        Proxy {
            addr,
            stop,
            error,
            thread: Some(thread),
        }
    }

    /// The first failure on the proxy's threads (a failed accept, a failed
    /// connect to the target, a panic), or the accept thread ending before
    /// drop.
    pub fn error(&self) -> Option<String> {
        if let Some(e) = self.error.lock().unwrap().clone() {
            return Some(e);
        }
        let ended = self.thread.as_ref().is_some_and(|t| t.is_finished());
        ended.then(|| "proxy accept thread ended".to_string())
    }
}

/// Logs `text` and keeps it unless an earlier error is kept.
fn record(error: &Mutex<Option<String>>, text: String) {
    log::warn!("{text}");
    error.lock().unwrap().get_or_insert(text);
}

/// Runs `f` and records a panic in it as a failure of `what`.
fn guarded(error: &Mutex<Option<String>>, what: &str, f: impl FnOnce()) {
    if let Err(p) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        let text = p
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| p.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        record(error, format!("{what} panicked: {text}"));
    }
}

fn accept_loop(
    socket: &TcpListener,
    target: SocketAddr,
    cut_after: u64,
    stall: Duration,
    stop: &AtomicBool,
    error: &Arc<Mutex<Option<String>>>,
    pumps: &mut Vec<JoinHandle<()>>,
) {
    let mut n = 0u64;
    while !stop.load(Ordering::SeqCst) {
        let (client, peer) = match socket.accept() {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            Err(e) => {
                record(error, format!("proxy accept failed: {e}"));
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
        };
        n += 1;
        let limit = if n == 1 { cut_after } else { u64::MAX };
        let streams = client.set_nonblocking(false).and_then(|()| {
            let server = TcpStream::connect(target)?;
            Ok((client.try_clone()?, server.try_clone()?, server))
        });
        let (c2, s2, server) = match streams {
            Ok(s) => s,
            Err(e) => {
                record(
                    error,
                    format!("proxy #{n} from {peer}: connect to {target}: {e}"),
                );
                continue;
            }
        };
        if n == 1 {
            log::debug!("proxy #{n}: accepted {peer}; cut after {limit} bytes to the server");
        } else {
            log::debug!("proxy #{n}: accepted {peer}");
        }
        for (from, to, limit, dir) in [
            (client, server, limit, "client->server"),
            (s2, c2, u64::MAX, "server->client"),
        ] {
            let e = Arc::clone(error);
            let what = format!("proxy #{n} {dir}");
            pumps.push(std::thread::spawn(move || {
                guarded(&e, &what, || pump(from, to, limit, stall, &what))
            }));
        }
    }
}

fn pump(mut from: TcpStream, mut to: TcpStream, limit: u64, stall: Duration, what: &str) {
    let mut buf = vec![0u8; 64 * 1024];
    let mut moved = 0u64;
    let end = loop {
        let want = buf
            .len()
            .min((limit - moved).min(buf.len() as u64) as usize);
        if want == 0 {
            break "the cut".to_string();
        }
        match from.read(&mut buf[..want]) {
            Ok(0) => break "end of stream from the source".to_string(),
            Err(e) => break format!("read from the source: {e}"),
            Ok(n) => {
                if let Err(e) = to.write_all(&buf[..n]) {
                    break format!("write to the destination: {e}");
                }
                moved += n as u64;
            }
        }
    };
    log::debug!("{what}: {moved} bytes, ended by {end}");
    if limit != u64::MAX && !stall.is_zero() {
        std::thread::sleep(stall);
    }
    let _ = from.shutdown(Shutdown::Both);
    let _ = to.shutdown(Shutdown::Both);
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
