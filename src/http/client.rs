//! The client side: HTTPS requests to Barbora over kept-alive connections.

use super::{Conn, Head, read_body, read_head};
use rustls::{ClientConfig, ClientConnection, RootCertStore, pki_types::ServerName};
use serde_json::Value;
use std::{
    fmt::Write as _,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

const MAX_HEAD: u64 = 64 * 1024;
const MAX_BODY: usize = 16 * 1024 * 1024;
const MAX_IDLE: usize = 4;
/// Idle connections older than this are closed rather than reused: a
/// network path may have dropped them without telling either end.
const MAX_IDLE_AGE: Duration = Duration::from_secs(60);
/// Time for each address but the last, so one unreachable address family
/// (often IPv6) does not use up the whole request.
const CONNECT_ATTEMPT: Duration = Duration::from_secs(5);

/// A finished HTTP exchange.
pub struct Reply {
    pub status: u16,
    pub cookies: Vec<String>,
    pub body: Vec<u8>,
}

/// A client for one origin, such as `https://barbora.lv`.
pub struct Client {
    /// The origin's host and port, as sent in the Host header.
    authority: String,
    host: String,
    port: u16,
    /// TLS settings and the expected certificate name, for https.
    tls: Option<(Arc<ClientConfig>, ServerName<'static>)>,
    idle: Mutex<Vec<(Instant, BufReader<Conn>)>>,
    /// Time for each request, from connecting to the end of the reply.
    timeout: Duration,
}

impl Client {
    /// Panics unless `origin` is `http://` or `https://` and a host, with an optional port.
    pub fn new(origin: &str) -> Self {
        let (https, authority) = match origin.split_once("://") {
            Some(("https", authority)) => (true, authority),
            Some(("http", authority)) => (false, authority),
            _ => panic!("unsupported origin {origin}"),
        };
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => (host, port.parse().expect("a numeric port")),
            None => (authority, if https { 443 } else { 80 }),
        };
        let tls = https.then(|| {
            // ring rather than aws-lc-rs, which adds post-quantum key
            // exchange but needs cmake to build.
            #[allow(deprecated)]
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let roots = RootCertStore {
                roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
            };
            let config = ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("ring supports the default TLS versions")
                .with_root_certificates(roots)
                .with_no_client_auth();
            let name = ServerName::try_from(host.to_string()).expect("a valid host name");
            (Arc::new(config), name)
        });
        Self {
            authority: authority.into(),
            host: host.into(),
            port,
            tls,
            idle: Mutex::default(),
            timeout: Duration::from_secs(20),
        }
    }

    /// Sends a request with an optional JSON body and reads the whole reply.
    pub fn send(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<&Value>,
    ) -> io::Result<Reply> {
        let version = env!("CARGO_PKG_VERSION");
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nhost: {}\r\nuser-agent: barbora-mcp/{version}\r\naccept: */*\r\n",
            self.authority
        );
        for (name, value) in headers {
            let _ = write!(request, "{name}: {value}\r\n");
        }
        let body = body.map(Value::to_string);
        if let Some(body) = &body {
            let _ = write!(
                request,
                "content-type: application/json\r\ncontent-length: {}\r\n",
                body.len()
            );
        }
        request.push_str("\r\n");
        request.push_str(body.as_deref().unwrap_or_default());

        let until = Instant::now() + self.timeout;
        let (mut conn, reused) = match self.take_idle() {
            Some(conn) => (conn, true),
            None => (self.connect(until)?, false),
        };
        let mut result = exchange(&mut conn, until, &request);
        // A server may close an idle connection just as a request arrives.
        // The request may or may not have been handled, so only methods that
        // are safe to repeat are sent again.
        let repeatable = matches!(method, "GET" | "HEAD" | "PUT" | "DELETE");
        if reused
            && repeatable
            && result
                .as_ref()
                .is_err_and(|e| e.kind() != io::ErrorKind::TimedOut)
        {
            conn = self.connect(until)?;
            result = exchange(&mut conn, until, &request);
        }
        let (reply, reusable) = result?;
        // Bytes past the reply would be misread as the next one.
        if reusable && conn.buffer().is_empty() {
            let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
            if idle.len() < MAX_IDLE {
                idle.push((Instant::now(), conn));
            }
        }
        Ok(reply)
    }

    /// An idle connection that is recent and that the server has not closed.
    /// A closed one has something to read: its end, or a TLS alert.
    fn take_idle(&self) -> Option<BufReader<Conn>> {
        let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
        while let Some((since, conn)) = idle.pop() {
            let tcp = &conn.get_ref().tcp;
            let quiet = tcp.set_nonblocking(true).is_ok()
                && tcp
                    .peek(&mut [0])
                    .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock)
                && tcp.set_nonblocking(false).is_ok();
            if quiet && since.elapsed() < MAX_IDLE_AGE {
                return Some(conn);
            }
        }
        None
    }

    fn connect(&self, until: Instant) -> io::Result<BufReader<Conn>> {
        let addresses: Vec<_> = (self.host.as_str(), self.port).to_socket_addrs()?.collect();
        let mut failure = io::Error::from(io::ErrorKind::NotFound);
        for (i, address) in addresses.iter().enumerate() {
            let mut left = until.saturating_duration_since(Instant::now());
            if i + 1 < addresses.len() {
                left = left.min(CONNECT_ATTEMPT);
            }
            match TcpStream::connect_timeout(address, left.max(Duration::from_millis(1))) {
                Ok(tcp) => {
                    tcp.set_nodelay(true)?;
                    let tls = match &self.tls {
                        Some((config, name)) => Some(
                            ClientConnection::new(config.clone(), name.clone())
                                .map_err(io::Error::other)?,
                        ),
                        None => None,
                    };
                    return Ok(BufReader::new(Conn { tcp, tls, until }));
                }
                Err(error) => failure = error,
            }
        }
        Err(failure)
    }
}

/// Sends a request and reads its reply. Returns whether the connection can
/// carry another request.
fn exchange(
    conn: &mut BufReader<Conn>,
    until: Instant,
    request: &str,
) -> io::Result<(Reply, bool)> {
    conn.get_mut().until = until;
    conn.get_mut().write_all(request.as_bytes())?;
    conn.get_mut().flush()?;
    let bad = || io::Error::from(io::ErrorKind::InvalidData);
    let (status, head) = loop {
        let head = read_head(conn, MAX_HEAD)?.ok_or_else(bad)?;
        let status: u16 = head
            .start
            .split(' ')
            .nth(1)
            .and_then(|s| s.parse().ok())
            .ok_or_else(bad)?;
        // Skip interim replies such as 100 Continue.
        if !(100..200).contains(&status) {
            break (status, head);
        }
    };
    let (body, framed) = read_framed(conn, &head, status)?;
    let reply = Reply {
        status,
        cookies: head.values("set-cookie").map(String::from).collect(),
        body,
    };
    Ok((reply, framed && !head.has_token("connection", "close")))
}

/// Reads a reply body. Returns it and whether its end was marked, rather than
/// implied by the connection closing.
fn read_framed(
    conn: &mut BufReader<Conn>,
    head: &Head,
    status: u16,
) -> io::Result<(Vec<u8>, bool)> {
    let mut body = Vec::new();
    if matches!(status, 204 | 304) {
        return Ok((body, true));
    }
    if head.has_token("transfer-encoding", "chunked") {
        loop {
            let size = chunk_size(conn)?;
            if size == 0 {
                while !read_chunk_line(conn)?.is_empty() {} // trailers
                return Ok((body, true));
            }
            read_body(conn, &mut body, size, MAX_BODY)?;
            if !read_chunk_line(conn)?.is_empty() {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
    }
    if let Some(length) = head.content_length()? {
        read_body(conn, &mut body, length, MAX_BODY)?;
        return Ok((body, true));
    }
    conn.take(MAX_BODY as u64 + 1).read_to_end(&mut body)?;
    if body.len() > MAX_BODY {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok((body, false))
}

fn read_chunk_line(conn: &mut BufReader<Conn>) -> io::Result<String> {
    let mut line = Vec::new();
    conn.by_ref().take(1024).read_until(b'\n', &mut line)?;
    match line.strip_suffix(b"\r\n") {
        Some(line) => {
            String::from_utf8(line.to_vec()).map_err(|_| io::ErrorKind::InvalidData.into())
        }
        None => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// A chunk's size line, such as `1a` or `1a;name=value`.
fn chunk_size(conn: &mut BufReader<Conn>) -> io::Result<usize> {
    let line = read_chunk_line(conn)?;
    let size = line.split(';').next().unwrap_or_default().trim();
    usize::from_str_radix(size, 16).map_err(|_| io::ErrorKind::InvalidData.into())
}

#[cfg(test)]
#[path = "../../tests/unit/client.rs"]
mod tests;
