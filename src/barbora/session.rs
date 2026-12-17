//! Signing in and keeping the session cookies.

use super::{Barbora, Error, fail};
use serde_json::json;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

pub struct Credentials {
    pub email: String,
    pub password: String,
}

/// Session cookies. `generation` changes on every sign-in, so when several
/// requests find the session expired, only the first signs in again.
#[derive(Default)]
struct Jar {
    generation: u64,
    cookies: Vec<Cookie>,
}

struct Cookie {
    name: String,
    value: String,
    path: String,
    expires: Option<SystemTime>,
}

impl Cookie {
    fn matches(&self, path: &str) -> bool {
        path.strip_prefix(&self.path).is_some_and(|tail| {
            tail.is_empty() || self.path.ends_with('/') || tail.starts_with('/')
        })
    }
}

impl Jar {
    fn header(&mut self, path: &str) -> Option<String> {
        let now = SystemTime::now();
        self.cookies.retain(|c| c.expires.is_none_or(|t| t > now));
        let mut matched: Vec<_> = self.cookies.iter().filter(|c| c.matches(path)).collect();
        if !matched.iter().any(|c| c.name == ".BRBAUTH") {
            return None;
        }
        matched.sort_by_key(|c| std::cmp::Reverse(c.path.len()));
        Some(
            matched
                .iter()
                .map(|c| format!("{}={}", c.name, c.value))
                .collect::<Vec<_>>()
                .join("; "),
        )
    }

    fn store(&mut self, path: &str, set_cookies: &[String]) {
        let default_path = path
            .rsplit_once('/')
            .map(|(dir, _)| dir)
            .filter(|dir| !dir.is_empty())
            .unwrap_or("/");
        let now = SystemTime::now();
        for line in set_cookies {
            let mut parts = line.split(';');
            let Some((name, value)) = parts.next().and_then(|pair| pair.split_once('=')) else {
                continue;
            };
            let (name, value) = (name.trim(), value.trim());
            let mut scope = default_path;
            let mut expires = None;
            let mut age = None;
            for attr in parts {
                let Some((key, raw)) = attr.split_once('=') else {
                    continue;
                };
                let raw = raw.trim();
                match key.trim().to_ascii_lowercase().as_str() {
                    "path" if raw.starts_with('/') => scope = raw,
                    "max-age" => age = raw.parse::<i64>().ok(),
                    "expires" => expires = httpdate::parse_http_date(raw).ok(),
                    _ => {}
                }
            }
            if let Some(seconds) = age {
                expires = now.checked_add(Duration::from_secs(seconds.max(0) as u64));
            }
            self.cookies.retain(|c| c.name != name || c.path != scope);
            if !value.is_empty() && expires.is_none_or(|t| t > now) {
                self.cookies.push(Cookie {
                    name: name.into(),
                    value: value.into(),
                    path: scope.into(),
                    expires,
                });
            }
        }
    }
}

pub struct Account {
    credentials: Credentials,
    jar: Mutex<Jar>,
    writes: Mutex<()>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Account {
    pub(super) fn new(credentials: Credentials) -> Self {
        Self {
            credentials,
            jar: Mutex::default(),
            writes: Mutex::default(),
        }
    }

    /// Serializes cart changes so each one sees the result of the last.
    pub(super) fn write_lock(&self) -> MutexGuard<'_, ()> {
        lock(&self.writes)
    }

    /// Keeps cookies a reply set, unless the session was renewed meanwhile.
    pub(super) fn keep_cookies(&self, generation: u64, path: &str, set_cookies: &[String]) {
        let mut jar = lock(&self.jar);
        if jar.generation == generation {
            jar.store(path, set_cookies);
        }
    }

    #[cfg(test)]
    pub(super) fn sign_in_as(&self, cookie: &str) {
        let mut jar = lock(&self.jar);
        jar.store("/", &[format!(".BRBAUTH={cookie}; Path=/")]);
        jar.generation += 1;
    }
}

impl Barbora {
    /// Returns the session generation and cookie header, signing in when
    /// there is no session or the caller's `expired` generation is current.
    pub(super) fn signed_in(
        &self,
        account: &Account,
        expired: Option<u64>,
        path: &str,
    ) -> Result<(u64, String), Error> {
        let mut jar = lock(&account.jar);
        if expired != Some(jar.generation)
            && let Some(header) = jar.header(path)
        {
            return Ok((jar.generation, header));
        }
        jar.cookies.clear();
        let payload = json!({
            "email": account.credentials.email,
            "password": account.credentials.password,
            "rememberMe": false
        });
        let reply = self
            .send("POST", "auth/login", "login", None, Some(&payload))
            .map_err(|_| fail("Cannot reach Barbora login"))?;
        let mut fresh = Jar::default();
        fresh.store(&format!("{}/auth/login", super::API), &reply.cookies);
        match reply.status {
            429 => return Err(fail("Login rate limited. Try later.")),
            500..=599 => return Err(fail("Barbora login unavailable")),
            200..=299 => {}
            _ => return Err(Error::Auth),
        }
        let header = fresh.header(path).ok_or(Error::Auth)?;
        jar.cookies = fresh.cookies;
        jar.generation += 1;
        Ok((jar.generation, header))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/session.rs"]
mod tests;
