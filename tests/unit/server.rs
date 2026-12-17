use super::*;
use std::io::{Read, Write};

fn exchange(raw: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let handler = Box::leak(Box::new(|request: &Request| {
        Response::json(200, format!("{{\"echo\":{}}}", request.body.len()))
    }));
    thread::spawn(move || serve(listener, handler));
    let mut stream = TcpStream::connect(address).unwrap();
    stream.write_all(raw.as_bytes()).unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    reply
}

#[test]
fn keeps_connections_open_and_limits_requests() {
    let two = "\r\nPOST /a HTTP/1.1\r\nContent-Length: 2\r\n\r\nhiGET /b HTTP/1.1\r\nConnection: close\r\n\r\n";
    let reply = exchange(two);
    assert_eq!(reply.matches("HTTP/1.1 200 ").count(), 2, "{reply}");
    assert!(reply.contains("{\"echo\":2}") && reply.ends_with("{\"echo\":0}"));

    let chunked = "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n2\r\nhi\r\n0\r\n\r\n";
    assert!(exchange(chunked).ends_with(r#"{"echo":2}"#));
    let large = "POST / HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n";
    assert!(exchange(large).starts_with("HTTP/1.1 413"));
    assert!(exchange("nonsense\r\n\r\n").starts_with("HTTP/1.1 400"));
    // Ambiguous lengths could let a proxy and this server split requests differently.
    for head in [
        "Content-Length: 1\r\nContent-Length: 2",
        "Content-Length : 1",
        "Content-Length: +1",
        "X: a\nContent-Length: 1",
        "Host: x\r\n\nContent-Length: 1",
    ] {
        let raw = format!("POST / HTTP/1.1\r\n{head}\r\n\r\nxx");
        assert!(exchange(&raw).starts_with("HTTP/1.1 400"), "{head}");
    }
    let huge = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(20_000));
    assert!(exchange(&huge).starts_with("HTTP/1.1 431"));
}

#[test]
fn decodes_chunks_without_consuming_the_next_request() {
    let mut head = Head {
        start: String::new(),
        headers: vec![("Transfer-Encoding".into(), "Chunked".into())],
    };
    let mut input = &b"2;ext=x\r\nhi\r\n1\r\n!\r\n0\r\nX-End: yes\r\n\r\nGET"[..];
    assert_eq!(request_body(&mut input, &head).unwrap(), b"hi!");
    assert_eq!(input, b"GET");
    for bad in [
        "+2\r\nhi\r\n0\r\n\r\n",
        "1\r\naX\r\n0\r\n\r\n",
        "0\n\n",
        "1\r\n",
    ] {
        assert!(request_body(&mut bad.as_bytes(), &head).is_err());
    }
    assert_eq!(
        request_body(&mut &b"100001\r\n"[..], &head)
            .unwrap_err()
            .kind(),
        io::ErrorKind::FileTooLarge
    );
    for extra in ["Content-Length", "Transfer-Encoding"] {
        head.headers.push((extra.into(), "0".into()));
        assert!(request_body(&mut &b"0\r\n\r\n"[..], &head).is_err());
        head.headers.pop();
    }
}
