use crate::barbora::Credentials;
use std::{collections::HashMap, env, error::Error, io, path::Path};

#[derive(Default)]
pub struct Config {
    file: HashMap<String, String>,
}

impl Config {
    pub fn load(path: Option<&Path>) -> Result<Self, Box<dyn Error>> {
        let file_path = path.unwrap_or(Path::new(".env"));
        let entries = match dotenvy::from_path_iter(file_path) {
            Ok(entries) => entries,
            Err(dotenvy::Error::Io(error))
                if path.is_none() && error.kind() == io::ErrorKind::NotFound =>
            {
                return Ok(Self::default());
            }
            Err(dotenvy::Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                return Err(format!(
                    "Env file {} is missing. Copy .env.example to that path and fill in BARBORA_EMAIL and BARBORA_PASSWORD.",
                    file_path.display()
                )
                .into());
            }
            Err(_) => return Err(format!("Cannot read env file {}", file_path.display()).into()),
        };

        let mut file = HashMap::new();
        for entry in entries {
            // dotenvy can include the original line in errors. It may contain a password.
            let (key, value) =
                entry.map_err(|_| format!("Invalid env file {}", file_path.display()))?;
            if key.starts_with("BARBORA_") {
                file.entry(key).or_insert(value);
            }
        }
        Ok(Self { file })
    }

    fn value(&self, name: &str) -> Result<Option<String>, Box<dyn Error>> {
        match env::var(name) {
            Ok(value) => Ok(Some(value)),
            Err(env::VarError::NotPresent) => Ok(self.file.get(name).cloned()),
            Err(env::VarError::NotUnicode(_)) => Err(format!("{name} must be valid UTF-8").into()),
        }
    }

    pub fn site(&self) -> Result<&'static str, Box<dyn Error>> {
        let region = self.value("BARBORA_REGION")?.unwrap_or_else(|| "lv".into());
        match region.trim().to_ascii_lowercase().as_str() {
            "lv" => Ok("https://barbora.lv"),
            "ee" => Ok("https://barbora.ee"),
            "lt" => Ok("https://barbora.lt"),
            _ => Err("BARBORA_REGION must be lv, ee or lt".into()),
        }
    }

    pub fn credentials(&self) -> Result<Option<Credentials>, Box<dyn Error>> {
        let email = self
            .value("BARBORA_EMAIL")?
            .filter(|s| !s.trim().is_empty());
        let password = self.value("BARBORA_PASSWORD")?.filter(|s| !s.is_empty());
        match (email, password) {
            (Some(email), Some(password)) => Ok(Some(Credentials {
                email: email.trim().into(),
                password,
            })),
            (None, None) => Ok(None),
            _ => Err("Set both BARBORA_EMAIL and BARBORA_PASSWORD in .env".into()),
        }
    }

    pub fn http(&self, credentials: Option<&Credentials>) -> Result<HttpConfig, Box<dyn Error>> {
        let access_key = self.value("BARBORA_ACCESS_KEY")?.filter(|s| !s.is_empty());
        if let Some(key) = &access_key {
            if key.len() < 32
                || !key.bytes().all(|byte| byte.is_ascii_graphic())
                || key == "replace-with-a-random-64-character-hex-key"
                || credentials.is_some_and(|account| key == &account.password)
            {
                return Err(
                    "Set a separate random BARBORA_ACCESS_KEY (32+ printable ASCII characters)"
                        .into(),
                );
            }
        } else if credentials.is_some() {
            return Err("Account access over HTTP requires BARBORA_ACCESS_KEY".into());
        }

        Ok(HttpConfig {
            bind: self
                .value("BARBORA_BIND")?
                .unwrap_or_else(|| "127.0.0.1:8080".into()),
            public_host: self.value("BARBORA_PUBLIC_HOST")?.filter(|s| !s.is_empty()),
            access_key,
        })
    }
}

pub struct HttpConfig {
    pub bind: String,
    pub public_host: Option<String>,
    pub access_key: Option<String>,
}
