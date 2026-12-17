use super::*;
use serde_json::{Value, json};

fn config(key: Option<&str>) -> HttpConfig {
    HttpConfig {
        bind: "127.0.0.1:0".into(),
        public_host: Some("mcp.example.invalid".into()),
        access_key: key.map(String::from),
    }
}

fn post(headers: &[(&str, &str)], body: &Value) -> Request {
    Request::new("POST", "/mcp", headers, body.to_string().into())
}

const PING: &str = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

#[test]
fn checks_key_host_and_origin_before_answering() {
    let barbora = Barbora::new("https://barbora.lv", None);
    let ping: Value = serde_json::from_str(PING).unwrap();
    let key = "k".repeat(32);
    let bearer = format!("Bearer {key}");
    let status = |headers: &[(&str, &str)], key: Option<&str>| {
        endpoint(&barbora, &config(key), &post(headers, &ping)).status
    };
    assert_eq!(status(&[("host", "localhost:8080")], None), 200);
    assert_eq!(status(&[("host", "[::1]:8080")], None), 200);
    assert_eq!(status(&[("host", "MCP.example.invalid")], None), 200);
    assert_eq!(status(&[("host", "evil.example")], None), 403);
    assert_eq!(status(&[], None), 403);
    let foreign = [("host", "localhost"), ("origin", "https://evil.example")];
    assert_eq!(status(&foreign, None), 403);
    let local = [("host", "localhost"), ("origin", "http://localhost:6274")];
    assert_eq!(status(&local, None), 200);
    assert_eq!(status(&[("host", "localhost")], Some(&key)), 401);
    let wrong = [("host", "localhost"), ("authorization", "Bearer nope")];
    assert_eq!(status(&wrong, Some(&key)), 401);
    let signed = [("host", "localhost"), ("authorization", bearer.as_str())];
    assert_eq!(status(&signed, Some(&key)), 200);
    let lower = bearer.replace("Bearer", "bearer");
    let signed = [("host", "localhost"), ("authorization", lower.as_str())];
    assert_eq!(status(&signed, Some(&key)), 200);

    let notification = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    let request = post(&[("host", "localhost")], &notification);
    assert_eq!(endpoint(&barbora, &config(None), &request).status, 202);
    let mut get = post(&[("host", "localhost")], &Value::Null);
    get.method = "GET".into();
    assert_eq!(endpoint(&barbora, &config(None), &get).status, 405);
    get.target = "/other".into();
    assert_eq!(endpoint(&barbora, &config(None), &get).status, 404);
}
