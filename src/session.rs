use crate::barbora::{Error, SITE};
use reqwest::{
    Client, Method,
    header::{COOKIE, HeaderValue},
};
use serde_json::Value;
use tokio::sync::Mutex;

pub struct Session {
    client: Client,
    base: String,
    cookie: HeaderValue,
    pub writes: Mutex<()>,
}

impl Session {
    pub fn from_env() -> Result<Option<Self>, Box<dyn std::error::Error>> {
        let Some(token) = std::env::var_os("BARBORA_SESSION") else {
            return Ok(None);
        };
        let token = token.to_str().ok_or("Invalid BARBORA_SESSION")?;
        if token.is_empty()
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        {
            return Err("BARBORA_SESSION must contain only the Barbora session value".into());
        }
        let mut cookie = HeaderValue::from_str(&format!(".BRBAUTH={token}"))?;
        cookie.set_sensitive(true);
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(20))
            .build()?;
        Ok(Some(Self {
            client,
            base: format!("{SITE}/proxy/api/v1"),
            cookie,
            writes: Mutex::new(()),
        }))
    }

    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, Error> {
        let mut req = self
            .client
            .request(method, format!("{}/{path}", self.base))
            .header(COOKIE, self.cookie.clone())
            .header("x-target", "")
            .header("Origin", SITE)
            .header("Referer", format!("{SITE}/cart"));
        if let Some(data) = body {
            req = req.json(&data);
        }
        let res = req.send().await.map_err(|_| {
            Error::Store("Barbora connection failed. Check cart before retrying a change.".into())
        })?;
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
        let session = Session {
            client: Client::builder().no_proxy().build().unwrap(),
            base: format!("http://{}", listener.local_addr().unwrap()),
            cookie: HeaderValue::from_static("test=fixture"),
            writes: Mutex::new(()),
        };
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
