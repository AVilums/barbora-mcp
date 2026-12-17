//! HTTP/1.1 as this program needs it: a client for Barbora and a server for
//! MCP clients, sharing one strict message reader.

mod client;
mod server;

pub use client::{Client, Reply};
pub use server::{Request, Response, serve};

use rustls::ClientConnection;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpStream,
    time::Instant,
};

/// A TCP connection, TLS-encrypted for https, whose reads and writes fail
/// once `until` passes, however slowly data trickles in.
struct Conn {
    tcp: TcpStream,
    tls: Option<ClientConnection>,
    until: Instant,
}

impl Conn {
    /// Bounds the next socket operation by the deadline. Both directions
    /// are bounded, because a TLS write may read to finish the handshake.
    fn arm(&self) -> io::Result<()> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.tcp.set_read_timeout(Some(left))?;
        self.tcp.set_write_timeout(Some(left))
    }
}

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.arm()?;
        match &mut self.tls {
            Some(tls) => rustls::Stream::new(tls, &mut self.tcp).read(buf),
            None => self.tcp.read(buf),
        }
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.arm()?;
        match &mut self.tls {
            Some(tls) => rustls::Stream::new(tls, &mut self.tcp).write(buf),
            None => self.tcp.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.arm()?;
        match &mut self.tls {
            Some(tls) => rustls::Stream::new(tls, &mut self.tcp).flush(),
            None => Ok(()),
        }
    }
}

/// A message's start line and headers.
struct Head {
    start: String,
    headers: Vec<(String, String)>,
}

impl Head {
    fn header(&self, name: &str) -> Option<&str> {
        self.values(name).next()
    }

    fn values(&self, name: &str) -> impl Iterator<Item = &str> {
        self.headers
            .iter()
            .filter(move |(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Whether a comma-separated header such as Connection lists `token`.
    fn has_token(&self, name: &str, token: &str) -> bool {
        self.values(name)
            .flat_map(|value| value.split(','))
            .any(|item| item.trim().eq_ignore_ascii_case(token))
    }

    /// The Content-Length, if there is exactly one and it is all digits.
    /// Anything looser could let a proxy split messages differently.
    fn content_length(&self) -> io::Result<Option<usize>> {
        let mut values = self.values("content-length");
        match (values.next(), values.next()) {
            (None, _) => Ok(None),
            (Some(value), None)
                if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) =>
            {
                value
                    .parse()
                    .map(Some)
                    .map_err(|_| io::ErrorKind::FileTooLarge.into())
            }
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

/// Reads a message head of up to `limit` bytes. Returns None if the peer
/// closed the connection before sending anything. Lines must end in CRLF, as
/// a bare LF could split headers differently here than in a proxy.
fn read_head(reader: &mut BufReader<Conn>, limit: u64) -> io::Result<Option<Head>> {
    let mut raw = Vec::new();
    while !raw.ends_with(b"\r\n\r\n") {
        let room = limit.saturating_sub(raw.len() as u64);
        if room == 0 {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        if reader.by_ref().take(room).read_until(b'\n', &mut raw)? == 0 {
            if raw.is_empty() {
                return Ok(None);
            }
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if raw.ends_with(b"\n") && !raw.ends_with(b"\r\n") {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if raw == b"\r\n" {
            raw.clear(); // An empty line before a message is allowed.
        }
    }
    let text = String::from_utf8(raw).map_err(|_| io::ErrorKind::InvalidData)?;
    let mut lines = text.trim_end_matches("\r\n").split("\r\n");
    let start = lines.next().unwrap_or_default().to_string();
    let mut headers = Vec::new();
    for line in lines {
        match line.split_once(':') {
            Some((name, value)) if !name.is_empty() && !name.contains(char::is_whitespace) => {
                headers.push((name.to_string(), value.trim().to_string()));
            }
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }
    Ok(Some(Head { start, headers }))
}

/// Appends `size` body bytes, keeping the whole body within `limit`.
fn read_body(
    reader: &mut impl Read,
    body: &mut Vec<u8>,
    size: usize,
    limit: usize,
) -> io::Result<()> {
    if body.len().saturating_add(size) > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let start = body.len();
    body.resize(start + size, 0);
    reader.read_exact(&mut body[start..])
}

/// Limit framing overhead independently of the decoded body.
fn read_chunked(reader: &mut impl BufRead, limit: usize) -> io::Result<Vec<u8>> {
    let mut budget = 64 * 1024u64;
    let mut line = Vec::new();
    let mut read_line = |input: &mut dyn BufRead| -> io::Result<Vec<u8>> {
        line.clear();
        let n = input.take(budget.min(1024)).read_until(b'\n', &mut line)?;
        budget -= n as u64;
        line.strip_suffix(b"\r\n")
            .map(|s| s.to_vec())
            .ok_or(io::ErrorKind::InvalidData.into())
    };
    let mut body = Vec::new();
    loop {
        let header = read_line(reader)?;
        let digits = header.split(|b| *b == b';').next().unwrap_or_default();
        if digits.is_empty() || !digits.iter().all(u8::is_ascii_hexdigit) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let size = usize::from_str_radix(std::str::from_utf8(digits).unwrap(), 16)
            .map_err(|_| io::ErrorKind::FileTooLarge)?;
        if size == 0 {
            while !read_line(reader)?.is_empty() {} // Discard trailers.
            return Ok(body);
        }
        read_body(reader, &mut body, size, limit)?;
        if !read_line(reader)?.is_empty() {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
}
