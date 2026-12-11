use crate::{
    barbora::{Error, SITE},
    login::Credentials,
};
use reqwest::{Client, Method, Response};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Mutex;

pub struct Session {
    credentials: Credentials,
    client: Mutex<Option<Arc<Client>>>,
    base: String,
    pub writes: Mutex<()>,
}

impl Session {
    pub fn new(credentials: Credentials) -> Self {
        Self {
            credentials,
            client: Mutex::new(None),
            base: format!("{SITE}/proxy/api/v1"),
            writes: Mutex::new(()),
        }
    }

    // Only the caller whose client expired performs the refresh.
    async fn authenticated(&self, expired: Option<&Arc<Client>>) -> Result<Arc<Client>, Error> {
        let mut cached = self.client.lock().await;
        if let Some(client) = cached.as_ref()
            && expired.is_none_or(|old| !Arc::ptr_eq(old, client))
        {
            return Ok(client.clone());
        }
        *cached = None;
        let client = Client::builder()
            .cookie_store(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .map_err(|_| Error::Store("Cannot initialize login client".into()))?;
        let payload = json!({
            "email": self.credentials.email,
            "password": self.credentials.password,
            "rememberMe": false
        });
        let response = client
            .post(format!("{}/auth/login", self.base))
            .header("Origin", SITE)
            .header("Referer", format!("{SITE}/login"))
            .header("x-target", "")
            .json(&payload)
            .send()
            .await
            .map_err(|_| Error::Store("Cannot reach Barbora login".into()))?;
        match response.status().as_u16() {
            429 => return Err(Error::Store("Login rate limited. Try later.".into())),
            500..=599 => return Err(Error::Store("Barbora login unavailable".into())),
            200..=299
                if response
                    .cookies()
                    .any(|c| c.name() == ".BRBAUTH" && !c.value().is_empty()) => {}
            _ => return Err(Error::Auth),
        }
        let client = Arc::new(client);
        *cached = Some(client.clone());
        Ok(client)
    }

    async fn send(
        &self,
        client: &Client,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Response, Error> {
        let mut req = client
            .request(method, format!("{}/{path}", self.base))
            .header("x-target", "")
            .header("Origin", SITE)
            .header("Referer", format!("{SITE}/cart"));
        if let Some(data) = body {
            req = req.json(data);
        }
        req.send().await.map_err(|_| {
            Error::Store("Barbora connection failed. Check cart before retrying a change.".into())
        })
    }

    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, Error> {
        let client = self.authenticated(None).await?;
        let mut res = self
            .send(&client, method.clone(), path, body.as_ref())
            .await?;
        if matches!(res.status().as_u16(), 401 | 403) {
            let refreshed = self.authenticated(Some(&client)).await?;
            res = self.send(&refreshed, method, path, body.as_ref()).await?;
        }
        match res.status().as_u16() {
            204 => Ok(Value::Null),
            200..=299 => {
                let bytes = res
                    .bytes()
                    .await
                    .map_err(|_| Error::Store("Incomplete Barbora response".into()))?;
                if bytes.is_empty() {
                    return Ok(Value::Null);
                }
                serde_json::from_slice(&bytes)
                    .map_err(|_| Error::Store("Expected JSON from Barbora".into()))
            }
            401 | 403 => Err(Error::Auth),
            429 => Err(Error::Store(
                "Barbora rate limit reached. Try again later.".into(),
            )),
            status => Err(Error::Store(format!("Barbora returned HTTP {status}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        routing::{get, post},
    };
    use serde_json::json;
    use std::sync::Arc;

    #[tokio::test]
    async fn renews_once_and_rejects_bad_credentials() {
        use axum::http::{HeaderMap, StatusCode};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let count = Arc::new(AtomicUsize::new(0));
        let attempts = count.clone();
        let app = Router::new()
            .route(
                "/auth/login",
                post(move |Json(body): Json<Value>| async move {
                    let attempt = attempts.fetch_add(1, Ordering::SeqCst) + 1;
                    if body["password"] != "fixture" {
                        return Err(StatusCode::UNAUTHORIZED);
                    }
                    Ok([(
                        "set-cookie",
                        format!(".BRBAUTH={attempt}; Path=/; HttpOnly"),
                    )])
                }),
            )
            .route(
                "/cart",
                get(|headers: HeaderMap| async move {
                    if headers.get("cookie").is_some_and(|v| v == ".BRBAUTH=2") {
                        Ok(Json(json!({"ok":true})))
                    } else {
                        Err(StatusCode::UNAUTHORIZED)
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut session = Session::new(Credentials {
            email: "test@example.invalid".into(),
            password: "fixture".into(),
        });
        session.base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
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
    async fn rebuilds_basket_and_cleans_up_only_new_inactive_lines() {
        let milk = "000000000000117516";
        let fruit = "000000000000117517";
        let old =
            json!({"id":"000000000000117518","status":"inactive","title":"Bread","quantity":1});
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
                "/order/list",
                post(|| async { Json(json!({"items":[{"id":42}]})) }),
            )
            .route(
                "/order/42/history-summary",
                get(move || async move {
                    Json(json!({"id":"42","items":[
                        {"id":milk,"name":"Milk","quantity":2},
                        {"id":fruit,"name":"Fruit","quantity":1},
                        {"id":"000000000000009170","name":"Fee","quantity":1}
                    ]}))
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
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut session = Session::new(Credentials {
            email: "test@example.invalid".into(),
            password: "fixture".into(),
        });
        session.base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let response = session.repeating(5, 0.8).await.unwrap();
        server.abort();
        let result = &response["result"];
        assert_eq!(result["processed"], 2);
        assert_eq!(result["verified"], false);
        assert_eq!(result["outOfStock"], json!([fruit]));
        let lines = cart.lock().await;
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], old);
        assert_eq!(lines[1]["id"], milk);
        assert_eq!(lines[1]["quantity"], 2.0);
    }
}
