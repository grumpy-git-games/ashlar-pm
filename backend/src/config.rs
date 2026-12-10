use std::env;
use thiserror::Error;

pub const MIN_SESSION_SECRET_LEN: usize = 32;
pub const DEFAULT_UPLOAD_DIR: &str = "./uploads";
pub const DEFAULT_MAX_UPLOAD_BYTES: usize = 10_485_760; // 10 MiB
pub const HARD_MAX_UPLOAD_BYTES: usize = 52_428_800; // 50 MiB

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub session_secret: String,
    pub static_dir: Option<String>,
    pub seed_demo_data: bool,
    pub trust_proxy_headers: bool,
    pub upload_dir: String,
    pub max_upload_bytes: usize,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("required environment variable {0} is not set or empty")]
    MissingEnv(&'static str),
    #[error("SESSION_SECRET must be at least {MIN_SESSION_SECRET_LEN} bytes long")]
    SessionSecretTooShort,
    #[error("invalid APP_PORT value: {0}")]
    InvalidPort(String),
    #[error("invalid MAX_UPLOAD_BYTES value (must be 1..={HARD_MAX_UPLOAD_BYTES}): {0}")]
    InvalidMaxUploadBytes(String),
}

impl AppConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|key| env::var(key).ok())
    }

    pub fn from_lookup<F>(lookup: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let database_url = lookup("DATABASE_URL")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .ok_or(ConfigError::MissingEnv("DATABASE_URL"))?;

        let session_secret = lookup("SESSION_SECRET")
            .filter(|v| !v.is_empty())
            .ok_or(ConfigError::MissingEnv("SESSION_SECRET"))?;

        if session_secret.len() < MIN_SESSION_SECRET_LEN {
            return Err(ConfigError::SessionSecretTooShort);
        }

        let host = lookup("APP_HOST")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "0.0.0.0".to_string());

        let port = match lookup("APP_PORT")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        {
            Some(raw) => raw
                .parse::<u16>()
                .map_err(|_| ConfigError::InvalidPort(raw))?,
            None => 8080,
        };

        let static_dir = lookup("STATIC_DIR")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());

        let seed_demo_data = lookup("SEED_DEMO_DATA")
            .map(|v| v.trim() == "true")
            .unwrap_or(false);

        let trust_proxy_headers = lookup("TRUST_PROXY_HEADERS")
            .map(|v| v.trim() == "true")
            .unwrap_or(false);

        let upload_dir = lookup("UPLOAD_DIR")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| DEFAULT_UPLOAD_DIR.to_string());

        let max_upload_bytes = match lookup("MAX_UPLOAD_BYTES")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        {
            Some(raw) => {
                let parsed = raw
                    .parse::<usize>()
                    .map_err(|_| ConfigError::InvalidMaxUploadBytes(raw.clone()))?;
                if parsed == 0 || parsed > HARD_MAX_UPLOAD_BYTES {
                    return Err(ConfigError::InvalidMaxUploadBytes(raw));
                }
                parsed
            }
            None => DEFAULT_MAX_UPLOAD_BYTES,
        };

        Ok(Self {
            host,
            port,
            database_url,
            session_secret,
            static_dir,
            seed_demo_data,
            trust_proxy_headers,
            upload_dir,
            max_upload_bytes,
        })
    }

    pub fn bind_addr(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup_from(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn fails_when_database_url_missing() {
        let err = AppConfig::from_lookup(lookup_from(&[(
            "SESSION_SECRET",
            "0123456789abcdef0123456789abcdef",
        )]))
        .unwrap_err();
        assert!(matches!(err, ConfigError::MissingEnv("DATABASE_URL")));
    }

    #[test]
    fn fails_when_session_secret_missing_or_short() {
        let err = AppConfig::from_lookup(lookup_from(&[(
            "DATABASE_URL",
            "postgres://user:pass@localhost:5432/db",
        )]))
        .unwrap_err();
        assert!(matches!(err, ConfigError::MissingEnv("SESSION_SECRET")));

        let err = AppConfig::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
            ("SESSION_SECRET", "too-short"),
        ]))
        .unwrap_err();
        assert!(matches!(err, ConfigError::SessionSecretTooShort));
    }

    #[test]
    fn loads_valid_config_with_defaults() {
        let cfg = AppConfig::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
            ("SESSION_SECRET", "0123456789abcdef0123456789abcdef"),
        ]))
        .expect("valid config");
        assert_eq!(cfg.host, "0.0.0.0");
        assert_eq!(cfg.port, 8080);
        assert_eq!(cfg.bind_addr(), "0.0.0.0:8080");
        assert!(!cfg.seed_demo_data);
        assert!(!cfg.trust_proxy_headers);
        assert_eq!(cfg.upload_dir, DEFAULT_UPLOAD_DIR);
        assert_eq!(cfg.max_upload_bytes, DEFAULT_MAX_UPLOAD_BYTES);
    }

    #[test]
    fn validates_upload_limits() {
        let too_big = AppConfig::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
            ("SESSION_SECRET", "0123456789abcdef0123456789abcdef"),
            ("MAX_UPLOAD_BYTES", "999999999"),
        ]))
        .unwrap_err();
        assert!(matches!(too_big, ConfigError::InvalidMaxUploadBytes(_)));

        let zero = AppConfig::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
            ("SESSION_SECRET", "0123456789abcdef0123456789abcdef"),
            ("MAX_UPLOAD_BYTES", "0"),
        ]))
        .unwrap_err();
        assert!(matches!(zero, ConfigError::InvalidMaxUploadBytes(_)));
    }

    #[test]
    fn seed_demo_data_defaults_false_unless_explicitly_true() {
        for raw in ["false", "FALSE", "1", "yes", "TRUE", ""] {
            let cfg = AppConfig::from_lookup(lookup_from(&[
                ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
                ("SESSION_SECRET", "0123456789abcdef0123456789abcdef"),
                ("SEED_DEMO_DATA", raw),
            ]))
            .expect("valid config");
            assert!(
                !cfg.seed_demo_data,
                "expected SEED_DEMO_DATA={raw:?} to resolve to false"
            );
        }

        let enabled = AppConfig::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
            ("SESSION_SECRET", "0123456789abcdef0123456789abcdef"),
            ("SEED_DEMO_DATA", "true"),
        ]))
        .expect("valid config");
        assert!(enabled.seed_demo_data);
    }
}
