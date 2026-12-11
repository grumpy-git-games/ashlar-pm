use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use rand::RngCore;
use sha2::{Digest, Sha256};
use url::{Host, Url};

use crate::error::{AppError, AppResult};

const SECRET_KDF_DOMAIN: &[u8] = b"ashlar-m6-secret-v1:";
const NONCE_LEN: usize = 12;

const DISCORD_ALLOWED_HOSTS: &[&str] = &[
    "discord.com",
    "discordapp.com",
    "ptb.discord.com",
    "canary.discord.com",
];

fn derive_secret_key(session_secret: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(SECRET_KDF_DOMAIN);
    hasher.update(session_secret.as_bytes());
    let digest = hasher.finalize();
    let mut key = [0u8; 32];
    key.copy_from_slice(&digest);
    key
}

/// Encrypts arbitrary bytes with AES-256-GCM using a key derived from `SESSION_SECRET`.
/// Format: `nonce (12 bytes) || ciphertext_with_tag`.
pub fn encrypt_secret(session_secret: &str, plaintext: &[u8]) -> AppResult<Vec<u8>> {
    let key = derive_secret_key(session_secret);
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| AppError::Internal(format!("cipher init failed: {e}")))?;

    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|e| AppError::Internal(format!("secret encryption failed: {e}")))?;

    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypts and authenticates an AES-256-GCM blob produced by `encrypt_secret`.
pub fn decrypt_secret(session_secret: &str, blob: &[u8]) -> AppResult<Vec<u8>> {
    if blob.len() <= NONCE_LEN {
        return Err(AppError::Internal(
            "encrypted secret blob is malformed or truncated".to_string(),
        ));
    }
    let key = derive_secret_key(session_secret);
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| AppError::Internal(format!("cipher init failed: {e}")))?;

    let (nonce_bytes, ciphertext) = blob.split_at(NONCE_LEN);
    let nonce = Nonce::from_slice(nonce_bytes);

    cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| AppError::Internal("secret decryption failed or data tampered".to_string()))
}

/// Generates a cryptographically random 32-byte lowercase hex signing secret for generic webhooks.
pub fn generate_signing_secret() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Produces a safe masked display preview of a webhook URL without leaking secret tokens.
/// Example: `https://discord.com/api/webhooks/123456789/secret_token_abcd`
///       -> `https://discord.com/api/webhooks/1234…abcd`
pub fn mask_webhook_url(raw_url: &str) -> String {
    let Ok(url) = Url::parse(raw_url.trim()) else {
        return "https://…".to_string();
    };

    let scheme = url.scheme();
    let host = url.host_str().unwrap_or("unknown");
    let port_suffix = match url.port() {
        Some(p) => format!(":{p}"),
        None => String::new(),
    };
    let origin = format!("{scheme}://{host}{port_suffix}");
    let path = url.path();

    if let Some(rest) = path.strip_prefix("/api/webhooks/") {
        return format!("{origin}/api/webhooks/{}", mask_tail_segment(rest));
    }
    if let Some(rest) = path.strip_prefix("/services/") {
        return format!("{origin}/services/{}", mask_tail_segment(rest));
    }

    let trimmed_path = path.trim_start_matches('/');
    if trimmed_path.is_empty() {
        origin
    } else {
        format!("{origin}/{}", mask_tail_segment(trimmed_path))
    }
}

fn mask_tail_segment(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 8 {
        return "••••".to_string();
    }
    let prefix: String = chars.iter().take(4).collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}…{suffix}")
}

/// Masks an email address for safe audit logging (e.g. `alice@example.com` -> `a***@example.com`).
pub fn mask_email(email: &str) -> String {
    let trimmed = email.trim();
    let Some((local, domain)) = trimmed.split_once('@') else {
        return "***".to_string();
    };
    let first = local.chars().next().unwrap_or('*');
    format!("{first}***@{domain}")
}

/// Returns true if `ip` belongs to a loopback, private, link-local, metadata, CGNAT,
/// multicast, broadcast, or unspecified range that must be blocked for SSRF protection.
pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_forbidden_ipv4(v4),
        IpAddr::V6(v6) => is_forbidden_ipv6(v6),
    }
}

fn is_forbidden_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64; // 100.64.0.0/10
    let is_this_network = octets[0] == 0; // 0.0.0.0/8
    let is_reserved = octets[0] >= 240; // 240.0.0.0/4

    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || ip.is_documentation()
        || is_cgnat
        || is_this_network
        || is_reserved
}

fn is_forbidden_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(mapped_v4) = ip.to_ipv4_mapped() {
        return is_forbidden_ipv4(mapped_v4);
    }
    let segments = ip.segments();
    let is_unique_local = (segments[0] & 0xfe00) == 0xfc00; // fc00::/7
    let is_link_local = (segments[0] & 0xffc0) == 0xfe80; // fe80::/10

    ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || is_unique_local || is_link_local
}

/// Validates an outbound webhook URL against strict scheme, credential, SSRF, and provider rules.
pub fn validate_outbound_url(
    provider: &str,
    raw_url: &str,
    allow_insecure_webhooks: bool,
) -> AppResult<Url> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err(AppError::BadRequest(
            "target_url must be a non-empty URL (max 2048 chars)".to_string(),
        ));
    }

    let url = Url::parse(trimmed)
        .map_err(|_| AppError::BadRequest("target_url is not a valid URL".to_string()))?;

    if !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::BadRequest(
            "target_url must not contain embedded credentials".to_string(),
        ));
    }

    match url.scheme() {
        "https" => {}
        "http" if allow_insecure_webhooks => {}
        "http" => {
            return Err(AppError::BadRequest(
                "target_url must use https:// (set ALLOW_INSECURE_WEBHOOKS=true only for local testing)"
                    .to_string(),
            ));
        }
        _ => {
            return Err(AppError::BadRequest(
                "target_url scheme must be https".to_string(),
            ));
        }
    }

    let host = url
        .host()
        .ok_or_else(|| AppError::BadRequest("target_url must include a host".to_string()))?;

    if !allow_insecure_webhooks {
        match &host {
            Host::Ipv4(v4) => {
                if is_forbidden_ipv4(*v4) {
                    return Err(AppError::BadRequest(
                        "target_url host IP is not permitted (private/loopback/link-local blocked)"
                            .to_string(),
                    ));
                }
            }
            Host::Ipv6(v6) => {
                if is_forbidden_ipv6(*v6) {
                    return Err(AppError::BadRequest(
                        "target_url host IP is not permitted (private/loopback/link-local blocked)"
                            .to_string(),
                    ));
                }
            }
            Host::Domain(domain) => {
                let lower = domain.trim_end_matches('.').to_ascii_lowercase();
                if lower == "localhost"
                    || lower.ends_with(".localhost")
                    || lower.ends_with(".local")
                    || lower.ends_with(".internal")
                {
                    return Err(AppError::BadRequest(
                        "target_url cannot target localhost or internal hostnames".to_string(),
                    ));
                }
            }
        }

        let host_lower = url
            .host_str()
            .unwrap_or("")
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let path = url.path();

        match provider {
            "discord" => {
                if !DISCORD_ALLOWED_HOSTS.contains(&host_lower.as_str())
                    || !path.starts_with("/api/webhooks/")
                    || path.len() <= "/api/webhooks/".len()
                {
                    return Err(AppError::BadRequest(
                        "Discord webhooks must use https://discord.com/api/webhooks/<id>/<token>"
                            .to_string(),
                    ));
                }
            }
            "slack" => {
                if host_lower != "hooks.slack.com"
                    || !path.starts_with("/services/")
                    || path.len() <= "/services/".len()
                {
                    return Err(AppError::BadRequest(
                        "Slack webhooks must use https://hooks.slack.com/services/<T>/<B>/<token>"
                            .to_string(),
                    ));
                }
            }
            "generic" => {}
            _ => {
                return Err(AppError::BadRequest(
                    "provider must be one of discord, slack, generic".to_string(),
                ));
            }
        }
    } else if !matches!(provider, "discord" | "slack" | "generic") {
        return Err(AppError::BadRequest(
            "provider must be one of discord, slack, generic".to_string(),
        ));
    }

    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "0123456789abcdef0123456789abcdef-extra-entropy";

    #[test]
    fn secret_encrypt_decrypt_round_trip_and_rejects_tamper() {
        let plain = b"https://discord.com/api/webhooks/1234567890/super-secret-token";
        let enc1 = encrypt_secret(SECRET, plain).expect("encrypt 1");
        let enc2 = encrypt_secret(SECRET, plain).expect("encrypt 2");
        assert_ne!(enc1, enc2, "random nonce must make ciphertexts distinct");

        let dec = decrypt_secret(SECRET, &enc1).expect("decrypt");
        assert_eq!(dec, plain);

        // Tamper a ciphertext byte -> authentication tag must reject.
        let mut tampered = enc1.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xFF;
        assert!(decrypt_secret(SECRET, &tampered).is_err());

        // Wrong key -> rejected.
        assert!(decrypt_secret("different-secret-with-32-bytes-minimum!", &enc1).is_err());
    }

    #[test]
    fn masks_webhook_urls_and_emails_safely() {
        assert_eq!(
            mask_webhook_url("https://discord.com/api/webhooks/123456789/token_xyz_abcd"),
            "https://discord.com/api/webhooks/1234…abcd"
        );
        assert_eq!(
            mask_webhook_url("https://hooks.slack.com/services/T00001/B00002/Secret9999"),
            "https://hooks.slack.com/services/T000…9999"
        );
        assert_eq!(
            mask_webhook_url("https://api.example.com/webhooks/ashlar-prod-8821"),
            "https://api.example.com/webh…8821"
        );
        assert_eq!(mask_email("elena.vance@ashlar.demo"), "e***@ashlar.demo");
    }

    #[test]
    fn validates_ssrf_and_provider_prefixes() {
        // Valid official Discord, Slack, and public Generic URLs
        assert!(validate_outbound_url(
            "discord",
            "https://discord.com/api/webhooks/123456789/secret_token",
            false
        )
        .is_ok());
        assert!(validate_outbound_url(
            "slack",
            "https://hooks.slack.com/services/T123/B456/secret",
            false
        )
        .is_ok());
        assert!(validate_outbound_url(
            "generic",
            "https://events.studio-example.org/ashlar/hook",
            false
        )
        .is_ok());

        // Block HTTP when insecure webhooks disabled
        assert!(
            validate_outbound_url("generic", "http://events.studio-example.org/hook", false)
                .is_err()
        );

        // Block embedded credentials
        assert!(validate_outbound_url(
            "generic",
            "https://user:pass@events.studio-example.org/hook",
            false
        )
        .is_err());

        // Block wrong Discord / Slack hosts or paths
        assert!(
            validate_outbound_url("discord", "https://evil.com/api/webhooks/1/2", false).is_err()
        );
        assert!(
            validate_outbound_url("discord", "https://discord.com/channels/1/2", false).is_err()
        );
        assert!(validate_outbound_url("slack", "https://hooks.slack.com/other/1", false).is_err());

        // Block SSRF targets (localhost, internal domains, loopback, RFC1918, metadata, CGNAT, IPv6 ULA/loopback)
        for bad in [
            "https://localhost/hook",
            "https://api.localhost/hook",
            "https://service.local/hook",
            "https://metadata.google.internal/computeMetadata/v1/",
            "https://127.0.0.1/hook",
            "https://10.0.0.1/hook",
            "https://172.16.5.4/hook",
            "https://192.168.1.1/hook",
            "https://169.254.169.254/latest/meta-data/",
            "https://100.64.0.5/hook",
            "https://[::1]/hook",
            "https://[fc00::1]/hook",
            "https://[fe80::1]/hook",
            "https://[::ffff:127.0.0.1]/hook",
        ] {
            assert!(
                validate_outbound_url("generic", bad, false).is_err(),
                "expected SSRF URL to be rejected: {bad}"
            );
        }

        // Local insecure testing allowed only when ALLOW_INSECURE_WEBHOOKS=true
        assert!(validate_outbound_url("discord", "http://127.0.0.1:9999/mock", true).is_ok());
    }
}
