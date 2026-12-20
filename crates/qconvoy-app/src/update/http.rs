//! [`HttpsFetch`], the update check's HTTPS client over `ureq` and `rustls`
//! with `aws-lc-rs`, verifying the server against the operating system's trust
//! store.

use std::sync::Arc;
use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Error};

use super::Fetch;
use crate::catalog;

/// The whole request, from resolving to the last body byte.
pub const TIMEOUT: Duration = Duration::from_secs(8);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// HTTPS GET only: a plain `http` URL or redirect is refused, a non-2xx
/// status is an error, and the body is read up to the caller's limit. Each
/// [`Fetch::get`] runs on its own agent, so no connection outlives the
/// request.
pub struct HttpsFetch {
    user_agent: String,
    https_only: bool,
}

impl HttpsFetch {
    /// A client sending `qconvoy/<version>` as its user agent.
    pub fn new(version: &str) -> HttpsFetch {
        HttpsFetch {
            user_agent: format!("qconvoy/{version}"),
            https_only: true,
        }
    }

    fn agent(&self) -> Agent {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(Arc::new(
                rustls::crypto::aws_lc_rs::default_provider(),
            ))
            .build();
        Agent::config_builder()
            .tls_config(tls)
            .https_only(self.https_only)
            .max_redirects(3)
            .timeout_global(Some(TIMEOUT))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .user_agent(self.user_agent.as_str())
            .accept("application/vnd.github+json")
            .build()
            .new_agent()
    }
}

impl Fetch for HttpsFetch {
    fn get(&self, url: &str, limit: u64) -> Result<Vec<u8>, String> {
        // The agent and its pooled connection drop on return.
        let agent = self.agent();
        let mut response = agent
            .get(url)
            .header("X-GitHub-Api-Version", "2022-11-28")
            .call()
            .map_err(describe)?;
        response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(describe)
    }
}

/// The text of a failed request: what failed, with the error as the cause.
fn describe(e: Error) -> String {
    match e {
        Error::Io(io) if is_tls(&io) => catalog::update_insecure(&io.to_string()),
        Error::Io(io) => catalog::update_unreachable(&io.to_string()),
        Error::HostNotFound | Error::ConnectionFailed | Error::Timeout(_) => {
            catalog::update_unreachable(&e.to_string())
        }
        Error::Tls(_) | Error::Rustls(_) | Error::Pem(_) => {
            catalog::update_insecure(&e.to_string())
        }
        Error::StatusCode(status) => catalog::update_status(status),
        other => other.to_string(),
    }
}

/// True when `e` carries a TLS failure, as `rustls` reports a handshake error.
fn is_tls(e: &std::io::Error) -> bool {
    e.get_ref().is_some_and(|inner| inner.is::<rustls::Error>())
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Instant;

    use super::*;

    #[test]
    fn plain_http_is_refused_without_a_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        assert!(HttpsFetch::new("0.0.0").get(&url, 1024).is_err());
        assert!(listener.accept().is_err(), "no connection was made");
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "a local server for the test")]
    fn a_server_without_tls_fails_inside_the_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut hello = [0u8; 512];
            let _ = conn.read(&mut hello);
            let _ = conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
            // Drain until the client closes: closing with unread data resets
            // the connection on Windows, which discards the client's unread
            // reply.
            let _ = std::io::copy(&mut conn, &mut std::io::sink());
        });
        let start = Instant::now();
        let err = HttpsFetch::new("0.0.0").get(&url, 1024).unwrap_err();
        assert!(start.elapsed() < TIMEOUT + Duration::from_secs(2));
        assert!(
            err.starts_with("could not make a secure connection to the update server ("),
            "{err}"
        );
        server.join().unwrap();
    }

    #[test]
    fn a_closed_port_is_unreachable_and_an_error_status_is_named() {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let err = HttpsFetch::new("0.0.0")
            .get(&format!("https://127.0.0.1:{port}/"), 1024)
            .unwrap_err();
        assert!(
            err.starts_with("could not reach the update server (") && !err.contains("io:"),
            "{err}"
        );
        assert_eq!(
            describe(Error::StatusCode(404)),
            "the update server returned an error (HTTP status 404)"
        );
        assert_eq!(
            describe(Error::HostNotFound),
            "could not reach the update server (host not found)"
        );
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "a local server for the test")]
    fn the_connection_is_closed_when_the_request_ends() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") {
                assert_eq!(conn.read(&mut byte).unwrap(), 1, "request cut short");
                request.push(byte[0]);
            }
            // A keep-alive response: the client may pool the connection.
            conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                .unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            conn.read(&mut byte)
        });
        let fetch = HttpsFetch {
            https_only: false,
            ..HttpsFetch::new("0.0.0")
        };
        assert_eq!(fetch.get(&url, 1024).unwrap(), b"{}");
        // `fetch` is still alive; the client end is already closed.
        assert_eq!(server.join().unwrap().unwrap(), 0, "the client closed");
    }
}
