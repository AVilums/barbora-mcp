use super::*;
use crate::http::{Request, Response, serve};
use serde_json::json;
use std::{
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

const SITE: &str = "https://barbora.ee";

fn credentials(password: &str) -> Credentials {
    Credentials {
        email: "test@example.invalid".into(),
        password: password.into(),
    }
}

/// Serves `handler` on a loopback port for the rest of the test run.
fn mock(handler: impl Fn(&Request) -> Response + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let handler = Box::leak(Box::new(handler));
    std::thread::spawn(move || serve(listener, handler));
    base
}

/// The request path after the API prefix.
fn route(request: &Request) -> &str {
    request.target.strip_prefix(API).unwrap_or(&request.target)
}

fn reply(body: Value) -> Response {
    match body {
        Value::Null => Response::empty(204),
        body => Response::json(200, body.to_string()),
    }
}

fn missing() -> Response {
    Response::empty(404)
}

/// A store whose requests go to `base`.
fn store(base: &str, password: &str) -> Barbora {
    let mut store = Barbora::new(SITE, Some(credentials(password)));
    store.client = Client::new(base);
    store
}

fn signed_in(base: &str) -> Barbora {
    let store = store(base, "fixture");
    store.account().unwrap().sign_in_as("fixture");
    store
}

fn change(id: &str, quantity: f64) -> Change {
    Change {
        id: id.into(),
        quantity,
    }
}

#[test]
fn renews_once_and_rejects_bad_credentials() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let count = attempts.clone();
    let base = mock(
        move |request| match (request.method.as_str(), route(request)) {
            ("POST", "/auth/login") => {
                assert_eq!(request.header("origin"), Some(SITE));
                assert_eq!(request.header("referer"), Some("https://barbora.ee/login"));
                let body: Value = serde_json::from_slice(&request.body).unwrap();
                let attempt = count.fetch_add(1, Ordering::SeqCst) + 1;
                if body["password"] != "fixture" {
                    return Response::empty(401);
                }
                let cookie = format!(".BRBAUTH={attempt}; Path=/; HttpOnly");
                Response::empty(200).with("set-cookie", cookie)
            }
            ("GET", "/cart") => {
                assert_eq!(request.header("referer"), Some("https://barbora.ee/cart"));
                match request.header("cookie") {
                    Some(".BRBAUTH=2") => reply(json!({"ok": true})),
                    _ => Response::empty(401),
                }
            }
            _ => missing(),
        },
    );

    let store = store(&base, "fixture");
    for _ in 0..2 {
        assert_eq!(store.account_json("GET", "cart", None).unwrap()["ok"], true);
    }
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    let rejected = super::tests::store(&base, "");
    assert!(matches!(
        rejected.account_json("GET", "cart", None),
        Err(Error::Auth)
    ));
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
    assert!(matches!(rejected.search("piens", 1), Err(Error::Auth)));
}

#[test]
fn cleans_up_only_new_inactive_lines() {
    let milk = "000000000000117516";
    let fruit = "000000000000117517";
    let old = json!({"id":"000000000000117518","status":"inactive","title":"Bread","quantity":1});
    let cart = Arc::new(Mutex::new(vec![old.clone()]));
    let lines = cart.clone();
    let base = mock(move |request| {
        let mut lines = lines.lock().unwrap();
        match (request.method.as_str(), route(request)) {
            ("GET", "/cart") => {
                reply(json!({"items":*lines,"summary":{"prices":{"totalPrice":3}}}))
            }
            ("POST", "/cart/item") => {
                let mut line: Value = serde_json::from_slice(&request.body).unwrap();
                line["title"] = json!("Product");
                line["status"] = json!(if line["id"] == milk {
                    "active"
                } else {
                    "inactive"
                });
                lines.push(line);
                reply(Value::Null)
            }
            ("DELETE", "/cart/item/000000000000117517") => {
                lines.retain(|line| line["id"] != fruit);
                reply(Value::Null)
            }
            _ => missing(),
        }
    });
    let store = signed_in(&base);
    let result = store
        .apply(
            &[change(milk, 2.0), change(fruit, 1.0)],
            &store.read_cart().unwrap(),
        )
        .unwrap();
    assert_eq!(result["processed"], 2);
    assert_eq!(result["verified"], false);
    assert_eq!(result["outOfStock"], json!([fruit]));
    let lines = cart.lock().unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], old);
    assert_eq!(lines[1]["id"], milk);
    assert_eq!(lines[1]["quantity"], 2.0);
}

#[test]
fn skips_unchanged_lines_and_reports_partial_failure() {
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    let base = mock(move |request| {
        if route(request) != "/cart" {
            return missing();
        }
        count.fetch_add(1, Ordering::Relaxed);
        reply(
            json!({"items":[{"id":"a","title":"Milk","quantity":1,"status":"active"}],
            "summary":{"prices":{"totalPrice":1}}}),
        )
    });
    let store = signed_in(&base);
    let unchanged = store
        .apply(&[change("a", 1.0)], &store.read_cart().unwrap())
        .unwrap();
    assert_eq!(unchanged["verified"], true);
    assert_eq!(reads.load(Ordering::Relaxed), 1);
    // The mock has no POST route, so the first new item fails.
    let partial = store
        .apply(
            &[change("a", 1.0), change("b", 1.0), change("c", 1.0)],
            &store.read_cart().unwrap(),
        )
        .unwrap();
    assert_eq!(partial["verified"], false);
    assert_eq!(partial["unconfirmed"], json!(["b", "c"]));
    assert_eq!(reads.load(Ordering::Relaxed), 3);
}

#[test]
fn reads_order_history_without_fees() {
    let base = mock(|request| match route(request) {
        "/order/list" => reply(json!({"items":[{"id":42}]})),
        "/order/42/history-summary" => reply(json!({"id":"42","items":[
            {"id":"000000000000117516","name":"Milk","quantity":2},
            {"id":"000000000000009170","name":"Fee","quantity":1},
            {"id":"000000000000117517","name":null,"quantity":1,"isDonation":true}
        ]})),
        _ => missing(),
    });
    let store = signed_in(&base);
    let orders = store.orders(5).unwrap();
    let detail = store.order(orders[0]["id"].as_str().unwrap()).unwrap();
    assert_eq!(detail["items"].as_array().unwrap().len(), 1);
    assert_eq!(detail["items"][0]["name"], "Milk");
}

#[test]
fn catalog_and_cart_share_store_and_quantity_rules() {
    let id = "000000000001120592";
    let unavailable = "000000000001318516";
    let product = json!({
        "id":id, "title":"Butternut", "url":"butternut", "price":1.0,
        "shopCode":"R637", "status":"active",
        "unit":{"type":"kg","min":2.5,"step":2.5,"max":10}
    });
    let items = Arc::new(Mutex::new(Vec::<Value>::new()));
    let base = mock(move |request| {
        let target = route(request);
        if target == "/auth/login" {
            return reply(Value::Null);
        }
        let mut cart = items.lock().unwrap();
        match (request.method.as_str(), target) {
            (
                "GET",
                "/search/constructor/search?SearchText=%C4%B7irbis+%26+co&Offset=0&Limit=5",
            ) => {
                assert_eq!(request.header("cookie"), Some(".BRBAUTH=fixture"));
                reply(json!({"inventories":[product]}))
            }
            ("GET", path) if path.starts_with("/product/") => {
                assert_eq!(request.header("cookie"), Some(".BRBAUTH=fixture"));
                let mut item = product.clone();
                if path.ends_with(unavailable) {
                    item["id"] = json!(unavailable);
                    item["status"] = json!("outOfStock");
                }
                reply(item)
            }
            ("GET", "/cart") => reply(
                json!({"shopCode":"R637","items":*cart,"summary":{"prices":{"totalPrice":5}}}),
            ),
            ("POST", "/cart/item") => {
                let mut line: Value = serde_json::from_slice(&request.body).unwrap();
                assert_eq!(line["quantity"], 2.5);
                line["title"] = json!("Butternut");
                line["status"] = json!("active");
                cart.push(line);
                reply(Value::Null)
            }
            _ => missing(),
        }
    });
    let store = signed_in(&base);
    let found = store.search("ķirbis & co", 5).unwrap();
    assert!(found[0]["status"].is_null() && found[0].get("url").is_none());
    assert_eq!(found[0]["unit"]["step"], 2.5);
    for invalid in [change(id, 3.0), change(unavailable, 1.0)] {
        assert!(matches!(store.set_cart(&[invalid]), Err(Error::Message(_))));
    }
    assert_eq!(
        store.set_cart(&[change(id, 2.5)]).unwrap()["verified"],
        true
    );
}

#[test]
fn reports_server_rounded_quantity() {
    let base = mock(|request| match (request.method.as_str(), route(request)) {
        ("GET", "/cart") => reply(
            json!({"items":[{"id":"a","title":"Pumpkin","quantity":3.6,"status":"active"}],
                "summary":{"prices":{"totalPrice":5}}}),
        ),
        ("PATCH", "/cart/item/a") => reply(Value::Null),
        _ => missing(),
    });
    let store = signed_in(&base);
    let result = store
        .apply(&[change("a", 2.5)], &store.read_cart().unwrap())
        .unwrap();
    assert_eq!(result["verified"], false);
    assert_eq!(
        result["errors"],
        json!([{
            "id":"a", "error":"Quantity mismatch", "requestedQuantity":2.5, "actualQuantity":3.6
        }])
    );
}

/// A failing product check must leave the cart untouched, even though the
/// cart read runs alongside the checks, and an expired session found by the
/// parallel requests is renewed only once.
#[test]
fn failing_check_writes_nothing_and_renews_once() {
    let ids: Vec<String> = (0..6).map(|i| format!("00000000000011751{i}")).collect();
    let bad = ids[4].clone();
    let writes = Arc::new(AtomicUsize::new(0));
    let logins = Arc::new(AtomicUsize::new(0));
    let (w, l) = (writes.clone(), logins.clone());
    let base = mock(move |request| {
        let target = route(request);
        if target == "/auth/login" {
            let n = l.fetch_add(1, Ordering::SeqCst) + 1;
            return Response::empty(200).with("set-cookie", format!(".BRBAUTH=new{n}; Path=/"));
        }
        if request.header("cookie") == Some(".BRBAUTH=fixture") {
            return Response::empty(401);
        }
        match (request.method.as_str(), target) {
            ("GET", "/cart") => reply(json!({"items":[],"summary":{"prices":{"totalPrice":0}}})),
            ("GET", path) if path.starts_with("/product/") => {
                let id = path.trim_start_matches("/product/");
                let status = if id == bad { "outOfStock" } else { "active" };
                reply(json!({"id":id,"title":"P","price":1.0,"status":status,
                    "unit":{"type":"pcs","min":1,"step":1,"max":10}}))
            }
            _ => {
                w.fetch_add(1, Ordering::SeqCst);
                reply(Value::Null)
            }
        }
    });
    let store = signed_in(&base);
    let items: Vec<_> = ids.iter().map(|id| change(id, 1.0)).collect();
    let error = store.set_cart(&items).unwrap_err().to_string();
    assert!(error.contains("unavailable"), "{error}");
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    assert_eq!(logins.load(Ordering::SeqCst), 1);
}

/// A record without a status is not taken as available.
#[test]
fn product_without_status_is_not_added() {
    let id = "000000000000117516";
    let writes = Arc::new(AtomicUsize::new(0));
    let w = writes.clone();
    let base = mock(
        move |request| match (request.method.as_str(), route(request)) {
            ("GET", "/cart") => reply(json!({"items":[],"summary":{"prices":{"totalPrice":0}}})),
            ("GET", _) => reply(json!({"id":id,"title":"P","price":1.0,
            "unit":{"type":"pcs","min":1,"step":1,"max":10}})),
            _ => {
                w.fetch_add(1, Ordering::SeqCst);
                reply(Value::Null)
            }
        },
    );
    let store = signed_in(&base);
    let _ = store.set_cart(&[change(id, 1.0)]);
    assert_eq!(
        writes.load(Ordering::SeqCst),
        0,
        "a product with no status was written"
    );
}

/// Signed out, a 403 from the catalogue is not a credentials problem.
#[test]
fn anonymous_forbidden_is_not_reported_as_bad_credentials() {
    let base = mock(|_| Response::empty(403));
    let mut store = Barbora::new(SITE, None);
    store.client = Client::new(&base);
    let error = store.search("piens", 1).unwrap_err();
    assert!(!matches!(error, Error::Auth), "{error}");
}
