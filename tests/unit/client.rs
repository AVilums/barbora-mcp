use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";

/// Serves scripted replies, one per request, on any number of connections.
/// Request bodies are not read, so only the last request may have one.
/// An empty reply closes the connection after reading the request.
/// Returns the URL and counters of connections and requests.
fn script(replies: &'static [&'static str]) -> (String, &'static [AtomicUsize; 2]) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let counts: &'static [AtomicUsize; 2] = Box::leak(Box::default());
    let replies: &'static Mutex<_> = Box::leak(Box::new(Mutex::new(replies.iter())));
    thread::spawn(move || {
        for stream in listener.incoming() {
            counts[0].fetch_add(1, Ordering::SeqCst);
            let mut stream = stream.unwrap();
            thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                loop {
                    let mut line = String::new();
                    while reader.read_line(&mut line).unwrap_or(0) > 2 {
                        line.clear();
                    }
                    if line.is_empty() {
                        return;
                    }
                    counts[1].fetch_add(1, Ordering::SeqCst);
                    match replies.lock().unwrap().next() {
                        Some(reply) if !reply.is_empty() => {
                            stream.write_all(reply.as_bytes()).unwrap()
                        }
                        _ => return,
                    }
                }
            });
        }
    });
    (url, counts)
}

fn post(client: &Client) -> io::Result<Reply> {
    client.send("POST", "/", &[], Some(&serde_json::json!({})))
}

#[test]
fn reads_chunked_replies_and_reuses_connections() {
    let (url, counts) = script(&[
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nSet-Cookie: a=1\r\n\r\n3\r\n{\"a\r\n4;x=y\r\n\":1}\r\n0\r\n\r\n",
        "HTTP/1.1 204 No Content\r\n\r\n",
    ]);
    let client = Client::new(&url);
    let reply = client.send("GET", "/", &[], None).unwrap();
    assert_eq!(
        (reply.status, reply.body.as_slice()),
        (200, &b"{\"a\":1}"[..])
    );
    assert_eq!(reply.cookies, ["a=1"]);
    let reply = client.send("DELETE", "/", &[], None).unwrap();
    assert_eq!((reply.status, reply.body.len()), (204, 0));
    assert_eq!(counts[0].load(Ordering::SeqCst), 1);
}

#[test]
fn skips_idle_connections_the_server_closed() {
    const CLOSE: &str =
        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: keep-alive, close\r\n\r\nok";
    const EXTRA: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nokEXTRA";
    let (url, counts) = script(&[OK, EXTRA, OK, CLOSE, OK]);
    let client = Client::new(&url);
    for _ in 0..5 {
        assert_eq!(client.send("GET", "/", &[], None).unwrap().body, b"ok");
    }
    // The extra bytes and the close each cost a fresh connection.
    assert_eq!(counts[0].load(Ordering::SeqCst), 3);
}

#[test]
fn resends_only_requests_that_are_safe_to_repeat() {
    // The second request is read, then the connection drops without a reply.
    let (url, counts) = script(&[OK, "", OK]);
    let client = Client::new(&url);
    client.send("GET", "/", &[], None).unwrap();
    assert!(post(&client).is_err());
    assert_eq!(counts[1].load(Ordering::SeqCst), 2);

    let (url, counts) = script(&[OK, "", OK]);
    let client = Client::new(&url);
    client.send("GET", "/", &[], None).unwrap();
    assert_eq!(client.send("GET", "/", &[], None).unwrap().body, b"ok");
    assert_eq!(counts[1].load(Ordering::SeqCst), 3);
}

#[test]
fn gives_up_on_a_stalled_tls_handshake() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "https://localhost:{}",
        listener.local_addr().unwrap().port()
    );
    thread::spawn(move || {
        let held: Vec<_> = listener.incoming().take(1).collect();
        thread::sleep(Duration::from_secs(5));
        drop(held);
    });
    let mut client = Client::new(&url);
    client.timeout = Duration::from_millis(300);
    let started = Instant::now();
    assert!(client.send("GET", "/", &[], None).is_err());
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn rejects_oversized_and_malformed_replies() {
    let (url, _) = script(&["HTTP/1.1 200 OK\r\nContent-Length: 999999999\r\n\r\n"]);
    assert!(Client::new(&url).send("GET", "/", &[], None).is_err());
    let (url, _) = script(&["nonsense\r\n\r\n"]);
    assert!(Client::new(&url).send("GET", "/", &[], None).is_err());
}
