use std::{env, fmt};
use thiserror::Error;

pub const MIN_SESSION_SECRET_LEN: usize = 32;
pub const DEFAULT_UPLOAD_DIR: &str = "./uploads";
pub const DEFAULT_MAX_UPLOAD_BYTES: usize = 10_485_760; // 10 MiB
pub const HARD_MAX_UPLOAD_BYTES: usize = 52_428_800; // 50 MiB
pub const DEFAULT_PUBLIC_BASE_URL: &str = "http://localhost:8080";
pub const DEFAULT_SMTP_PORT: u16 = 587;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpTlsMode {
    StartTls,
    Tls,
    None,
}

#[derive(Clone, PartialEq, Eq)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub from: String,
    pub tls_mode: SmtpTlsMode,
}

impl fmt::Debug for SmtpConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SmtpConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .field("from", &self.from)
            .field("tls_mode", &self.tls_mode)
            .finish()
    }
}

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
    pub public_base_url: String,
    pub cookie_secure: bool,
    pub allow_insecure_webhooks: bool,
    pub smtp: Option<SmtpConfig>,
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
    #[error("invalid PUBLIC_BASE_URL value (must start with http:// or https://): {0}")]
    InvalidPublicBaseUrl(String),
    #[error("invalid COOKIE_SECURE value (must be true or false): {0}")]
    InvalidCookieSecure(String),
    #[error("invalid SMTP_PORT value: {0}")]
    InvalidSmtpPort(String),
    #[error("invalid SMTP_FROM mailbox value: {0}")]
    InvalidSmtpFrom(String),
    #[error("invalid SMTP_TLS_MODE value (must be starttls, tls, or none): {0}")]
    InvalidSmtpTlsMode(String),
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

        let public_base_url = match lookup("PUBLIC_BASE_URL")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        {
            Some(raw) => {
                let normalized = raw.trim_end_matches('/').to_string();
                let parsed = url::Url::parse(&normalized)
                    .map_err(|_| ConfigError::InvalidPublicBaseUrl(raw.clone()))?;
                if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
                    return Err(ConfigError::InvalidPublicBaseUrl(raw));
                }
                normalized
            }
            None => DEFAULT_PUBLIC_BASE_URL.to_string(),
        };

        let cookie_secure = match lookup("COOKIE_SECURE")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        {
            Some(raw) => match raw.to_ascii_lowercase().as_str() {
                "true" => true,
                "false" => false,
                _ => return Err(ConfigError::InvalidCookieSecure(raw)),
            },
            None => public_base_url.starts_with("https://"),
        };

        let allow_insecure_webhooks = lookup("ALLOW_INSECURE_WEBHOOKS")
            .map(|v| v.trim() == "true")
            .unwrap_or(false);

        let smtp = match lookup("SMTP_HOST")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        {
            Some(smtp_host) => {
                let smtp_port = match lookup("SMTP_PORT")
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
                {
                    Some(raw) => raw
                        .parse::<u16>()
                        .map_err(|_| ConfigError::InvalidSmtpPort(raw))?,
                    None => DEFAULT_SMTP_PORT,
                };

                let smtp_from = lookup("SMTP_FROM")
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty())
                    .ok_or(ConfigError::MissingEnv("SMTP_FROM"))?;

                smtp_from
                    .parse::<lettre::message::Mailbox>()
                    .map_err(|_| ConfigError::InvalidSmtpFrom(smtp_from.clone()))?;

                let tls_mode = match lookup("SMTP_TLS_MODE")
                    .map(|v| v.trim().to_ascii_lowercase())
                    .filter(|v| !v.is_empty())
                {
                    Some(raw) => match raw.as_str() {
                        "starttls" => SmtpTlsMode::StartTls,
                        "tls" => SmtpTlsMode::Tls,
                        "none" => SmtpTlsMode::None,
                        _ => return Err(ConfigError::InvalidSmtpTlsMode(raw)),
                    },
                    None => SmtpTlsMode::StartTls,
                };

                let username = lookup("SMTP_USERNAME")
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty());

                let password = lookup("SMTP_PASSWORD").filter(|v| !v.is_empty());

                Some(SmtpConfig {
                    host: smtp_host,
                    port: smtp_port,
                    username,
                    password,
                    from: smtp_from,
                    tls_mode,
                })
            }
            None => None,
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
            public_base_url,
            cookie_secure,
            allow_insecure_webhooks,
            smtp,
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
        assert_eq!(cfg.public_base_url, DEFAULT_PUBLIC_BASE_URL);
        assert!(!cfg.cookie_secure);
        assert!(!cfg.allow_insecure_webhooks);
        assert!(cfg.smtp.is_none());
    }

    #[test]
    fn validates_public_base_url_and_smtp_config() {
        let bad_url = AppConfig::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
            ("SESSION_SECRET", "0123456789abcdef0123456789abcdef"),
            ("PUBLIC_BASE_URL", "ftp://example.com"),
        ]))
        .unwrap_err();
        assert!(matches!(bad_url, ConfigError::InvalidPublicBaseUrl(_)));

        let missing_from = AppConfig::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
            ("SESSION_SECRET", "0123456789abcdef0123456789abcdef"),
            ("SMTP_HOST", "smtp.example.com"),
        ]))
        .unwrap_err();
        assert!(matches!(missing_from, ConfigError::MissingEnv("SMTP_FROM")));

        let bad_tls = AppConfig::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
            ("SESSION_SECRET", "0123456789abcdef0123456789abcdef"),
            ("SMTP_HOST", "smtp.example.com"),
            ("SMTP_FROM", "Ashlar <noreply@example.com>"),
            ("SMTP_TLS_MODE", "sslv2"),
        ]))
        .unwrap_err();
        assert!(matches!(bad_tls, ConfigError::InvalidSmtpTlsMode(_)));

        let ok = AppConfig::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
            ("SESSION_SECRET", "0123456789abcdef0123456789abcdef"),
            ("PUBLIC_BASE_URL", "https://ashlar.example.com///"),
            ("ALLOW_INSECURE_WEBHOOKS", "true"),
            ("SMTP_HOST", "smtp.example.com"),
            ("SMTP_PORT", "465"),
            ("SMTP_FROM", "Ashlar <noreply@example.com>"),
            ("SMTP_USERNAME", "mailer"),
            ("SMTP_PASSWORD", "super-secret-pass"),
            ("SMTP_TLS_MODE", "tls"),
        ]))
        .expect("valid smtp config");
        assert_eq!(ok.public_base_url, "https://ashlar.example.com");
        assert!(ok.cookie_secure);
        assert!(ok.allow_insecure_webhooks);
        let smtp = ok.smtp.expect("smtp configured");
        assert_eq!(smtp.port, 465);
        assert_eq!(smtp.tls_mode, SmtpTlsMode::Tls);
        assert!(!format!("{smtp:?}").contains("super-secret-pass"));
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

    #[test]
    fn resolves_and_validates_cookie_secure() {
        let https_default = AppConfig::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
            ("SESSION_SECRET", "0123456789abcdef0123456789abcdef"),
            ("PUBLIC_BASE_URL", "https://pm.studio.example"),
        ]))
        .expect("https config");
        assert!(https_default.cookie_secure);

        let explicit_false_on_https = AppConfig::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
            ("SESSION_SECRET", "0123456789abcdef0123456789abcdef"),
            ("PUBLIC_BASE_URL", "https://pm.studio.example"),
            ("COOKIE_SECURE", "false"),
        ]))
        .expect("explicit false");
        assert!(!explicit_false_on_https.cookie_secure);

        let explicit_true_on_http = AppConfig::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
            ("SESSION_SECRET", "0123456789abcdef0123456789abcdef"),
            ("PUBLIC_BASE_URL", "http://localhost:8080"),
            ("COOKIE_SECURE", "true"),
        ]))
        .expect("explicit true");
        assert!(explicit_true_on_http.cookie_secure);

        let invalid = AppConfig::from_lookup(lookup_from(&[
            ("DATABASE_URL", "postgres://user:pass@localhost:5432/db"),
            ("SESSION_SECRET", "0123456789abcdef0123456789abcdef"),
            ("COOKIE_SECURE", "yes"),
        ]))
        .unwrap_err();
        assert!(matches!(invalid, ConfigError::InvalidCookieSecure(_)));
    }
}
