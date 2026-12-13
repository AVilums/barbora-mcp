use super::Error;
use reqwest::{Client, Method, Response};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Mutex;

pub struct Credentials {
    pub email: String,
    pub password: String,
}

pub struct Session {
    credentials: Credentials,
    client: Mutex<Option<Arc<Client>>>,
    site: &'static str,
    base: String,
    pub writes: Mutex<()>,
}

impl Session {
    pub fn new(site: &'static str, credentials: Credentials) -> Self {
        Self {
            credentials,
            client: Mutex::new(None),
            site,
            base: format!("{site}/proxy/api/v1"),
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
            .header("Origin", self.site)
            .header("Referer", format!("{}/login", self.site))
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

    pub(super) async fn fetch(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Response, Error> {
        let send = |client: &Client| {
            let mut req = client
                .request(method.clone(), format!("{}/{path}", self.base))
                .query(query)
                .header("x-target", "")
                .header("Origin", self.site)
                .header("Referer", format!("{}/cart", self.site));
            if let Some(data) = body {
                req = req.json(data);
            }
            req.send()
        };
        let failed = |_| {
            Error::Store("Barbora connection failed. Check cart before retrying a change.".into())
        };
        let client = self.authenticated(None).await?;
        let mut res = send(&client).await.map_err(failed)?;
        if matches!(res.status().as_u16(), 401 | 403) {
            let refreshed = self.authenticated(Some(&client)).await?;
            res = send(&refreshed).await.map_err(failed)?;
        }
        match res.status().as_u16() {
            401 | 403 => Err(Error::Auth),
            429 => Err(Error::Store(
                "Barbora rate limit reached. Try again later.".into(),
            )),
            _ => Ok(res),
        }
    }

    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, Error> {
        let res = self.fetch(method, path, &[], body.as_ref()).await?;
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
            status => Err(Error::Store(format!("Barbora returned HTTP {status}"))),
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/session.rs"]
mod tests;
