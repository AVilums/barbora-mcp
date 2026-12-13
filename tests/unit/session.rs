use super::*;
use crate::barbora::cart::Change;
use axum::{
    Json, Router,
    routing::{get, post},
};
use serde_json::json;
use std::sync::Arc;

async fn mock_session(app: Router) -> (Session, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut session = Session::new(
        "https://barbora.ee",
        Credentials {
            email: "test@example.invalid".into(),
            password: "fixture".into(),
        },
    );
    session.base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (session, server)
}

#[tokio::test]
async fn renews_once_and_rejects_bad_credentials() {
    use axum::http::{HeaderMap, StatusCode};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let count = Arc::new(AtomicUsize::new(0));
    let attempts = count.clone();
    let app = Router::new()
        .route(
            "/auth/login",
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    assert_eq!(headers["origin"], "https://barbora.ee");
                    assert_eq!(headers["referer"], "https://barbora.ee/login");
                    let attempt = attempts.fetch_add(1, Ordering::SeqCst) + 1;
                    if body["password"] != "fixture" {
                        return Err(StatusCode::UNAUTHORIZED);
                    }
                    Ok([(
                        "set-cookie",
                        format!(".BRBAUTH={attempt}; Path=/; HttpOnly"),
                    )])
                },
            ),
        )
        .route(
            "/cart",
            get(|headers: HeaderMap| async move {
                assert_eq!(headers["referer"], "https://barbora.ee/cart");
                if headers.get("cookie").is_some_and(|v| v == ".BRBAUTH=2") {
                    Ok(Json(json!({"ok":true})))
                } else {
                    Err(StatusCode::UNAUTHORIZED)
                }
            }),
        );
    let (mut session, server) = mock_session(app).await;
    for _ in 0..2 {
        assert_eq!(
            session.request(Method::GET, "cart", None).await.unwrap()["ok"],
            true
        );
    }
    assert_eq!(count.load(Ordering::SeqCst), 2);
    session.credentials.password.clear();
    *session.client.lock().await = None;
    assert!(matches!(
        session.request(Method::GET, "cart", None).await,
        Err(Error::Auth)
    ));
    assert_eq!(count.load(Ordering::SeqCst), 3);
    server.abort();
}

#[tokio::test]
async fn cleans_up_only_new_inactive_lines() {
    let milk = "000000000000117516";
    let fruit = "000000000000117517";
    let old = json!({"id":"000000000000117518","status":"inactive","title":"Bread","quantity":1});
    let cart = Arc::new(Mutex::new(vec![old.clone()]));
    let view = cart.clone();
    let add = cart.clone();
    let remove = cart.clone();
    let app = Router::new()
        .route(
            "/auth/login",
            post(|Json(body): Json<Value>| async move {
                assert_eq!(body["email"], "test@example.invalid");
                assert_eq!(body["password"], "fixture");
                [("set-cookie", ".BRBAUTH=fixture; Path=/; HttpOnly")]
            }),
        )
        .route(
            "/cart",
            get(move || async move {
                Json(json!({"items":*view.lock().await,"summary":{"prices":{"totalPrice":3}}}))
            }),
        )
        .route(
            "/cart/item",
            post(move |Json(mut line): Json<Value>| async move {
                line["title"] = json!("Product");
                line["status"] = json!(if line["id"] == milk {
                    "active"
                } else {
                    "inactive"
                });
                add.lock().await.push(line);
            }),
        )
        .route(
            "/cart/item/000000000000117517",
            axum::routing::delete(move || async move {
                remove.lock().await.retain(|line| line["id"] != fruit);
            }),
        );
    let (session, server) = mock_session(app).await;
    let result = session
        .apply(vec![
            Change {
                id: milk.into(),
                quantity: 2.0,
            },
            Change {
                id: fruit.into(),
                quantity: 1.0,
            },
        ])
        .await
        .unwrap();
    server.abort();
    assert_eq!(result["processed"], 2);
    assert_eq!(result["verified"], false);
    assert_eq!(result["outOfStock"], json!([fruit]));
    let lines = cart.lock().await;
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], old);
    assert_eq!(lines[1]["id"], milk);
    assert_eq!(lines[1]["quantity"], 2.0);
}

#[tokio::test]
async fn skips_unchanged_lines_and_reports_partial_failure() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    let app = Router::new().route(
        "/cart",
        get(move || async move {
            count.fetch_add(1, Ordering::Relaxed);
            Json(
                json!({"items":[{"id":"a","title":"Milk","quantity":1,"status":"active"}],
                    "summary":{"prices":{"totalPrice":1}}}),
            )
        }),
    );
    let (session, server) = mock_session(app).await;
    *session.client.lock().await = Some(Arc::new(Client::new()));
    let line = |id: &str| Change {
        id: id.into(),
        quantity: 1.0,
    };
    let unchanged = session.apply(vec![line("a")]).await.unwrap();
    assert_eq!(unchanged["verified"], true);
    assert_eq!(reads.load(Ordering::Relaxed), 1);
    // The mock has no POST route, so the first new item fails.
    let partial = session
        .apply(vec![line("a"), line("b"), line("c")])
        .await
        .unwrap();
    assert_eq!(partial["verified"], false);
    assert_eq!(partial["unconfirmed"], json!(["b", "c"]));
    assert_eq!(reads.load(Ordering::Relaxed), 3);
    server.abort();
}

#[tokio::test]
async fn reads_order_history_without_fees() {
    let app = Router::new()
        .route(
            "/order/list",
            post(|| async { Json(json!({"items":[{"id":42}]})) }),
        )
        .route(
            "/order/42/history-summary",
            get(|| async {
                Json(json!({"id":"42","items":[
                    {"id":"000000000000117516","name":"Milk","quantity":2},
                    {"id":"000000000000009170","name":"Fee","quantity":1}
                ]}))
            }),
        );
    let (session, server) = mock_session(app).await;
    *session.client.lock().await = Some(Arc::new(Client::new()));
    let orders = session.orders(5).await.unwrap();
    let detail = session.detail(&orders[0].id).await.unwrap();
    assert_eq!(detail.items.len(), 1);
    assert_eq!(detail.items[0].name, "Milk");
    server.abort();
}
