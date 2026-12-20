//! The server side: one thread per connection, strict parsing, and a
//! deadline for each request.

use super::{Conn, Head, read_body, read_head};
use std::{
    fmt::Write as _,
    io::{self, BufReader, Write},
    net::{Shutdown, TcpListener, TcpStream},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

const MAX_HEAD: u64 = 16 * 1024;
const MAX_BODY: usize = 1024 * 1024;
const MAX_CONNECTIONS: usize = 64;
/// Time a client gets to send each request, so slow senders cannot hold a slot.
const REQUEST_TIME: Duration = Duration::from_secs(30);

pub struct Request {
    pub method: String,
    /// Path and query, as sent.
    pub target: String,
    head: Head,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.header(name)
    }

    #[cfg(test)]
    pub fn new(method: &str, target: &str, headers: &[(&str, &str)], body: Vec<u8>) -> Self {
        let headers = headers.iter().map(|(k, v)| (k.to_string(), v.to_string()));
        Self {
            method: method.into(),
            target: target.into(),
            head: Head {
                start: format!("{method} {target} HTTP/1.1"),
                headers: headers.collect(),
            },
            body,
        }
    }
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn empty(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn json(status: u16, body: String) -> Self {
        Self {
            status,
            headers: vec![("content-type", "application/json".into())],
            body: body.into(),
        }
    }

    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }
}

/// Accepts connections until the listener fails, one thread per connection.
pub fn serve(
    listener: TcpListener,
    handler: &(dyn Fn(&Request) -> Response + Sync),
) -> io::Result<()> {
    let open = AtomicUsize::new(0);
    thread::scope(|scope| {
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                // Usually a client that hung up early. Pause in case it is
                // a lasting condition, such as running out of file handles.
                thread::sleep(Duration::from_millis(50));
                continue;
            };
            if open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                open.fetch_sub(1, Ordering::SeqCst);
                continue;
            }
            let open = &open;
            scope.spawn(move || {
                // A failed connection only affects its own client.
                let _ = connection(stream, handler);
                open.fetch_sub(1, Ordering::SeqCst);
            });
        }
        Ok(())
    })
}

/// What a client sent next.
enum Incoming {
    Request(Request),
    /// A request this server will not read, with the status to refuse it.
    Refused(u16),
    Closed,
}

fn connection(tcp: TcpStream, handler: &(dyn Fn(&Request) -> Response + Sync)) -> io::Result<()> {
    // Send small response bodies without waiting for the header write to be acknowledged.
    tcp.set_nodelay(true)?;
    let mut reader = BufReader::new(Conn {
        tcp,
        tls: None,
        until: Instant::now(),
    });
    loop {
        reader.get_mut().until = Instant::now() + REQUEST_TIME;
        let (response, keep_alive) = match read_request(&mut reader)? {
            Incoming::Closed => return Ok(()),
            Incoming::Refused(status) => (Response::empty(status), false),
            Incoming::Request(request) => {
                let close = request.head.has_token("connection", "close");
                (handler(&request), !close)
            }
        };
        // The handler may have taken a while; give the reply its own time.
        reader.get_mut().until = Instant::now() + REQUEST_TIME;
        write_response(reader.get_mut(), &response, keep_alive)?;
        if !keep_alive {
            // Closing with unread input makes the OS reset the connection,
            // which can discard the reply. Let the client finish sending first.
            reader.get_ref().tcp.shutdown(Shutdown::Write)?;
            reader.get_mut().until = Instant::now() + Duration::from_secs(1);
            let _ = io::copy(&mut reader, &mut io::sink());
            return Ok(());
        }
    }
}

fn read_request(reader: &mut BufReader<Conn>) -> io::Result<Incoming> {
    let refuse = |error: io::Error, too_large| match error.kind() {
        io::ErrorKind::InvalidData => Ok(Incoming::Refused(400)),
        io::ErrorKind::FileTooLarge => Ok(Incoming::Refused(too_large)),
        _ => Err(error),
    };
    let head = match read_head(reader, MAX_HEAD) {
        Ok(Some(head)) => head,
        Ok(None) => return Ok(Incoming::Closed),
        Err(error) => return refuse(error, 431),
    };
    let mut start = head.start.split(' ');
    let (Some(method), Some(target), Some("HTTP/1.1"), None) =
        (start.next(), start.next(), start.next(), start.next())
    else {
        return Ok(Incoming::Refused(400));
    };
    let (method, target) = (method.to_string(), target.to_string());
    let body = match request_body(reader, &head) {
        Ok(body) => body,
        Err(error) => return refuse(error, 413),
    };
    Ok(Incoming::Request(Request {
        method,
        target,
        head,
        body,
    }))
}

fn request_body(reader: &mut impl io::BufRead, head: &Head) -> io::Result<Vec<u8>> {
    let mut encodings = head.values("transfer-encoding");
    if let Some(encoding) = encodings.next() {
        if head.header("content-length").is_some()
            || encodings.next().is_some()
            || !encoding.eq_ignore_ascii_case("chunked")
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        return super::read_chunked(reader, MAX_BODY);
    }
    let mut body = Vec::new();
    read_body(
        reader,
        &mut body,
        head.content_length()?.unwrap_or(0),
        MAX_BODY,
    )?;
    Ok(body)
}

fn write_response(stream: &mut Conn, response: &Response, keep_alive: bool) -> io::Result<()> {
    // The reason phrase may be empty; clients go by the code.
    let mut head = format!(
        "HTTP/1.1 {} \r\ncontent-length: {}\r\n",
        response.status,
        response.body.len()
    );
    for (name, value) in &response.headers {
        let _ = write!(head, "{name}: {value}\r\n");
    }
    if !keep_alive {
        head.push_str("connection: close\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(&response.body)
}

#[cfg(test)]
#[path = "../../tests/unit/server.rs"]
mod tests;
