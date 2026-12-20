use std::net::{IpAddr, SocketAddr};

use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Algorithm, Argon2, Params, Version,
};
use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::{
        header::{COOKIE, SET_COOKIE, USER_AGENT},
        request::Parts,
        Extensions, HeaderMap, HeaderValue,
    },
};
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    error::{AppError, AppResult},
    AppState,
};

pub const SESSION_COOKIE_NAME: &str = "ashlar_session";
pub const SESSION_TTL_DAYS: i64 = 7;
pub const PASSWORD_RESET_TTL_HOURS: i64 = 1;
pub const MIN_PASSWORD_CHARS: usize = 8;
pub const MAX_PASSWORD_CHARS: usize = 128;
pub const MAX_CLIENT_IP_CHARS: usize = 64;
pub const MAX_USER_AGENT_CHARS: usize = 200;

pub fn validate_password(password: &str) -> AppResult<()> {
    let len = password.chars().count();
    if !(MIN_PASSWORD_CHARS..=MAX_PASSWORD_CHARS).contains(&len) {
        return Err(AppError::BadRequest(format!(
            "password must be between {MIN_PASSWORD_CHARS} and {MAX_PASSWORD_CHARS} characters"
        )));
    }
    Ok(())
}

pub fn generate_password_reset_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn hash_password_reset_token(raw_token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw_token.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn password_reset_expiry() -> DateTime<Utc> {
    Utc::now() + Duration::hours(PASSWORD_RESET_TTL_HOURS)
}

pub fn extract_client_ip(
    headers: &HeaderMap,
    extensions: &Extensions,
    trust_proxy_headers: bool,
) -> String {
    let raw = if trust_proxy_headers {
        headers
            .get("x-real-ip")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<IpAddr>().ok())
            .or_else(|| {
                // Standard reverse proxies append the real peer IP to the right of X-Forwarded-For.
                // Selecting the rightmost valid IpAddr from the last header prevents leftmost spoofing.
                headers
                    .get_all("x-forwarded-for")
                    .iter()
                    .rev()
                    .find_map(|header_val| {
                        header_val.to_str().ok().and_then(|xff| {
                            xff.split(',')
                                .rev()
                                .find_map(|part| part.trim().parse::<IpAddr>().ok())
                        })
                    })
            })
            .map(|ip| ip.to_string())
    } else {
        None
    };

    raw.or_else(|| {
        extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(addr)| addr.ip().to_string())
    })
    .unwrap_or_else(|| "local".to_string())
}

pub fn extract_sanitized_user_agent(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(USER_AGENT)?.to_str().ok()?;
    let sanitized: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_USER_AGENT_CHARS)
        .collect();
    if sanitized.is_empty() {
        None
    } else {
        Some(sanitized)
    }
}

/// Prunes expired sessions and expired/used password reset tokens older than 24 hours.
pub async fn prune_expired_auth_records(db: &PgPool) -> Result<(u64, u64), sqlx::Error> {
    let sessions_deleted = sqlx::query("DELETE FROM sessions WHERE expires_at <= now()")
        .execute(db)
        .await?
        .rows_affected();

    let reset_tokens_deleted = sqlx::query(
        r#"
        DELETE FROM password_reset_tokens
        WHERE expires_at <= now() - interval '24 hours'
           OR (used_at IS NOT NULL AND used_at <= now() - interval '24 hours')
        "#,
    )
    .execute(db)
    .await?
    .rows_affected();

    Ok((sessions_deleted, reset_tokens_deleted))
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub user_id: Uuid,
    pub organization_id: Uuid,
    pub role: String,
    pub email: String,
    pub display_name: String,
    pub user_color: Option<String>,
    pub user_created_at: DateTime<Utc>,
    pub organization_name: String,
    pub organization_slug: String,
    pub organization_created_at: DateTime<Utc>,
    pub token_hash: String,
}

impl AuthUser {
    pub fn is_org_owner(&self) -> bool {
        self.role == "owner"
    }

    pub fn is_org_admin(&self) -> bool {
        matches!(self.role.as_str(), "owner" | "admin")
    }

    pub fn require_org_admin(&self) -> AppResult<()> {
        if self.is_org_admin() {
            Ok(())
        } else {
            Err(AppError::Forbidden(
                "organization owner or admin role is required".to_string(),
            ))
        }
    }
}

/// Deterministic board-level access check (HR-safe confidential privacy):
/// - Must belong to `auth.organization_id`.
/// - Org `owner` retains break-glass/recovery visibility to every board in their org.
/// - Any other user (both `admin` and `member`) has access if:
///   - `boards.visibility = 'org'`, OR
///   - they belong to at least one team in `board_teams(board_id)`, OR
///   - they are explicitly listed in `board_members(board_id)`.
pub async fn ensure_board_access<'e, E>(
    executor: E,
    auth: &AuthUser,
    board_id: Uuid,
) -> AppResult<()>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let allowed: bool = if auth.is_org_owner() {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM boards WHERE id = $1 AND organization_id = $2)",
        )
        .bind(board_id)
        .bind(auth.organization_id)
        .fetch_one(executor)
        .await?
    } else {
        sqlx::query_scalar(
            r#"
            SELECT EXISTS(
                SELECT 1
                FROM boards b
                WHERE b.id = $1
                  AND b.organization_id = $2
                  AND (
                      b.visibility = 'org'
                      OR EXISTS (
                          SELECT 1
                          FROM board_teams bt
                          INNER JOIN team_members tm
                              ON tm.team_id = bt.team_id AND tm.organization_id = bt.organization_id
                          WHERE bt.board_id = b.id
                            AND bt.organization_id = b.organization_id
                            AND tm.user_id = $3
                      )
                      OR EXISTS (
                          SELECT 1
                          FROM board_members bm
                          WHERE bm.board_id = b.id
                            AND bm.organization_id = b.organization_id
                            AND bm.user_id = $3
                      )
                  )
            )
            "#,
        )
        .bind(board_id)
        .bind(auth.organization_id)
        .bind(auth.user_id)
        .fetch_one(executor)
        .await?
    };

    if !allowed {
        return Err(AppError::NotFound("board not found".to_string()));
    }
    Ok(())
}

/// Deterministic board management check (department / restricted-board autonomy):
/// Caller must already have board access (or this fails with 404).
/// Authorized for:
/// (a) org `owner`
/// (b) org `admin` who has access to that board
/// (c) a `leader_user_id` or `team_members.can_manage_roster = true` co-manager of one of
///     that restricted board's assigned `board_teams`.
pub async fn ensure_board_manage_access<'e, E>(
    executor: E,
    auth: &AuthUser,
    board_id: Uuid,
) -> AppResult<()>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    if auth.is_org_admin() {
        return Ok(());
    }

    let can_manage: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM boards b
            INNER JOIN board_teams bt
                ON bt.board_id = b.id AND bt.organization_id = b.organization_id
            INNER JOIN teams t
                ON t.id = bt.team_id AND t.organization_id = bt.organization_id
            LEFT JOIN team_members tm
                ON tm.team_id = t.id
               AND tm.organization_id = t.organization_id
               AND tm.user_id = $3
            WHERE b.id = $1
              AND b.organization_id = $2
              AND b.visibility = 'restricted'
              AND (
                  t.leader_user_id = $3
                  OR COALESCE(tm.can_manage_roster, false) = true
              )
        )
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .bind(auth.user_id)
    .fetch_one(executor)
    .await?;

    if !can_manage {
        return Err(AppError::Forbidden(
            "board customization requires an organization admin or a leader/co-manager of a team assigned to this restricted board"
                .to_string(),
        ));
    }
    Ok(())
}

#[derive(FromRow)]
struct SessionRow {
    user_id: Uuid,
    organization_id: Uuid,
    role: String,
    email: String,
    display_name: String,
    user_color: Option<String>,
    user_created_at: DateTime<Utc>,
    organization_name: String,
    organization_slug: String,
    organization_created_at: DateTime<Utc>,
}

pub async fn hash_password(password: String) -> AppResult<String> {
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::default());
        argon2
            .hash_password(password.as_bytes(), &salt)
            .map(|h| h.to_string())
            .map_err(|e| AppError::Internal(format!("password hashing failed: {e}")))
    })
    .await
    .map_err(|e| AppError::Internal(format!("password hash task failed: {e}")))?
}

pub async fn verify_password(password: String, password_hash: String) -> AppResult<bool> {
    tokio::task::spawn_blocking(move || {
        let parsed = PasswordHash::new(&password_hash)
            .map_err(|e| AppError::Internal(format!("stored password hash invalid: {e}")))?;
        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::default());
        Ok(argon2.verify_password(password.as_bytes(), &parsed).is_ok())
    })
    .await
    .map_err(|e| AppError::Internal(format!("password verify task failed: {e}")))?
}

pub fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn hash_session_token(raw_token: &str, session_secret: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(session_secret.as_bytes());
    hasher.update(b":");
    hasher.update(raw_token.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn session_expiry() -> DateTime<Utc> {
    Utc::now() + Duration::days(SESSION_TTL_DAYS)
}

pub fn build_session_cookie(raw_token: &str, secure: bool) -> AppResult<HeaderValue> {
    let max_age = SESSION_TTL_DAYS * 24 * 60 * 60;
    let secure_attr = if secure { "; Secure" } else { "" };
    let value = format!(
        "{SESSION_COOKIE_NAME}={raw_token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure_attr}"
    );
    HeaderValue::from_str(&value)
        .map_err(|e| AppError::Internal(format!("failed to build session cookie: {e}")))
}

pub fn build_clear_session_cookie(secure: bool) -> HeaderValue {
    if secure {
        HeaderValue::from_static(
            "ashlar_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure",
        )
    } else {
        HeaderValue::from_static("ashlar_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0")
    }
}

pub fn attach_cookie(headers: &mut HeaderMap, cookie: HeaderValue) {
    headers.append(SET_COOKIE, cookie);
}

pub fn extract_session_token(headers: &HeaderMap) -> Option<String> {
    for header_val in headers.get_all(COOKIE) {
        let Ok(cookie_str) = header_val.to_str() else {
            continue;
        };
        for pair in cookie_str.split(';') {
            let trimmed = pair.trim();
            if let Some((name, val)) = trimmed.split_once('=') {
                if name.trim() == SESSION_COOKIE_NAME && !val.trim().is_empty() {
                    return Some(val.trim().to_string());
                }
            }
        }
    }
    None
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let raw_token = extract_session_token(&parts.headers)
            .ok_or_else(|| AppError::Unauthorized("authentication required".to_string()))?;

        let token_hash = hash_session_token(&raw_token, &state.session_secret);

        let row = sqlx::query_as::<_, SessionRow>(
            r#"
            SELECT
                u.id AS user_id,
                o.id AS organization_id,
                om.role AS role,
                u.email AS email,
                u.display_name AS display_name,
                u.color AS user_color,
                u.created_at AS user_created_at,
                o.name AS organization_name,
                o.slug AS organization_slug,
                o.created_at AS organization_created_at
            FROM sessions s
            INNER JOIN users u ON u.id = s.user_id
            INNER JOIN organizations o ON o.id = s.active_organization_id
            INNER JOIN organization_members om
                ON om.organization_id = o.id AND om.user_id = u.id
            WHERE s.token_hash = $1
              AND s.expires_at > now()
            "#,
        )
        .bind(&token_hash)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::Unauthorized("invalid or expired session".to_string()))?;

        // Throttled activity heartbeat (at most once every 5 minutes per session)
        sqlx::query(
            r#"
            UPDATE sessions
            SET last_seen_at = now()
            WHERE token_hash = $1
              AND last_seen_at < now() - interval '5 minutes'
            "#,
        )
        .bind(&token_hash)
        .execute(&state.db)
        .await?;

        Ok(AuthUser {
            user_id: row.user_id,
            organization_id: row.organization_id,
            role: row.role,
            email: row.email,
            display_name: row.display_name,
            user_color: row.user_color,
            user_created_at: row.user_created_at,
            organization_name: row.organization_name,
            organization_slug: row.organization_slug,
            organization_created_at: row.organization_created_at,
            token_hash,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn extract_client_ip_prefers_real_ip_and_rightmost_valid_xff() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("spoofed-garbage, 198.51.100.1, 203.0.113.42"),
        );
        let mut exts = Extensions::new();
        exts.insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 12345))));

        // Untrusted proxy mode ignores headers and uses ConnectInfo peer IP.
        assert_eq!(extract_client_ip(&headers, &exts, false), "127.0.0.1");

        // Trusted proxy mode picks rightmost valid IP (appended by reverse proxy).
        assert_eq!(extract_client_ip(&headers, &exts, true), "203.0.113.42");

        // X-Real-IP takes precedence when valid.
        headers.insert("x-real-ip", HeaderValue::from_static("198.51.100.77"));
        assert_eq!(extract_client_ip(&headers, &exts, true), "198.51.100.77");

        // Non-IP junk falls back to ConnectInfo.
        let mut bad_headers = HeaderMap::new();
        bad_headers.insert("x-forwarded-for", HeaderValue::from_static("not-an-ip"));
        bad_headers.insert("x-real-ip", HeaderValue::from_static("also-not-an-ip"));
        assert_eq!(extract_client_ip(&bad_headers, &exts, true), "127.0.0.1");
    }
}
