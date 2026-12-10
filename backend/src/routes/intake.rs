use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, Path, State},
    http::{header::AUTHORIZATION, Extensions, HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    models::BoardIntakeToken,
    AppState,
};

pub const MAX_INTAKE_SUMMARY_CHARS: usize = 200;
pub const MAX_INTAKE_DETAILS_CHARS: usize = 4000;
pub const MAX_INTAKE_SOURCE_CHARS: usize = 50;
pub const MAX_INTAKE_REPORTER_CHARS: usize = 100;
pub const MAX_TOKEN_LABEL_CHARS: usize = 100;

#[derive(Deserialize)]
pub struct CreateIntakeTokenRequest {
    pub label: String,
}

#[derive(Serialize)]
pub struct CreateIntakeTokenResponse {
    pub token: BoardIntakeToken,
    pub plaintext_token: String,
}

#[derive(Deserialize)]
pub struct ExternalIntakeRequest {
    pub summary: String,
    pub details: Option<String>,
    pub source: Option<String>,
    pub reporter_label: Option<String>,
}

#[derive(Serialize)]
pub struct ExternalIntakeResponse {
    pub id: Uuid,
    pub status: String,
    pub source: String,
    pub summary: String,
    pub created_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct ActiveTokenRow {
    organization_id: Uuid,
    board_id: Uuid,
}

#[derive(FromRow)]
struct CreatedIntakeFeedbackRow {
    id: Uuid,
    status: String,
    source: String,
    summary: String,
    created_at: DateTime<Utc>,
}

pub fn generate_intake_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    format!("ash_intake_{}", hex::encode(bytes))
}

pub fn hash_intake_token(raw_token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw_token.as_bytes());
    hex::encode(hasher.finalize())
}

fn extract_bearer_token(headers: &HeaderMap) -> Option<String> {
    let header_val = headers.get(AUTHORIZATION)?.to_str().ok()?.trim();
    let (scheme, token) = header_val.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

fn extract_client_ip(
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
    trust_proxy_headers: bool,
) -> String {
    if trust_proxy_headers {
        if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            if let Some(first) = xff
                .split(',')
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return first.to_string();
            }
        }
        if let Some(real_ip) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
            let trimmed = real_ip.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    if let Some(addr) = peer {
        return addr.ip().to_string();
    }
    "local".to_string()
}

pub async fn list_intake_tokens(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
) -> AppResult<Json<Vec<BoardIntakeToken>>> {
    auth.require_org_admin()?;
    let board_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM boards WHERE id = $1 AND organization_id = $2)",
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_one(&state.db)
    .await?;

    if !board_exists {
        return Err(AppError::NotFound("board not found".to_string()));
    }

    let tokens = sqlx::query_as::<_, BoardIntakeToken>(
        r#"
        SELECT id, organization_id, board_id, label, is_active, created_at
        FROM board_intake_tokens
        WHERE board_id = $1 AND organization_id = $2
        ORDER BY created_at DESC
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(tokens))
}

pub async fn create_intake_token(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Json(payload): Json<CreateIntakeTokenRequest>,
) -> AppResult<(StatusCode, Json<CreateIntakeTokenResponse>)> {
    auth.require_org_admin()?;
    let label = payload.label.trim().to_string();
    if label.is_empty() {
        return Err(AppError::BadRequest("token label is required".to_string()));
    }
    if label.chars().count() > MAX_TOKEN_LABEL_CHARS {
        return Err(AppError::BadRequest(format!(
            "token label must be at most {MAX_TOKEN_LABEL_CHARS} characters"
        )));
    }

    let board_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM boards WHERE id = $1 AND organization_id = $2)",
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_one(&state.db)
    .await?;

    if !board_exists {
        return Err(AppError::NotFound("board not found".to_string()));
    }

    let plaintext_token = generate_intake_token();
    let token_hash = hash_intake_token(&plaintext_token);

    let token = sqlx::query_as::<_, BoardIntakeToken>(
        r#"
        INSERT INTO board_intake_tokens (id, organization_id, board_id, token_hash, label, is_active)
        VALUES ($1, $2, $3, $4, $5, true)
        RETURNING id, organization_id, board_id, label, is_active, created_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(&token_hash)
    .bind(&label)
    .fetch_one(&state.db)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(CreateIntakeTokenResponse {
            token,
            plaintext_token,
        }),
    ))
}

pub async fn revoke_intake_token(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(token_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    auth.require_org_admin()?;
    let result = sqlx::query(
        r#"
        UPDATE board_intake_tokens
        SET is_active = false
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(token_id)
    .bind(auth.organization_id)
    .execute(&state.db)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("intake token not found".to_string()));
    }

    Ok(StatusCode::NO_CONTENT)
}

pub async fn external_intake(
    State(state): State<AppState>,
    extensions: Extensions,
    headers: HeaderMap,
    Json(payload): Json<ExternalIntakeRequest>,
) -> AppResult<(StatusCode, Json<ExternalIntakeResponse>)> {
    let peer = extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| *addr);
    let client_ip = extract_client_ip(&headers, peer, state.trust_proxy_headers);
    if !state
        .intake_rate_limiter
        .check_and_record(&format!("ip:{client_ip}"))
    {
        return Err(AppError::TooManyRequests(
            "intake rate limit exceeded; please retry later".to_string(),
        ));
    }

    let raw_token = extract_bearer_token(&headers)
        .ok_or_else(|| AppError::Unauthorized("bearer intake token required".to_string()))?;
    let token_hash = hash_intake_token(&raw_token);

    if !state
        .intake_rate_limiter
        .check_and_record(&format!("token:{token_hash}"))
    {
        return Err(AppError::TooManyRequests(
            "intake rate limit exceeded for token; please retry later".to_string(),
        ));
    }

    let token_row = sqlx::query_as::<_, ActiveTokenRow>(
        r#"
        SELECT organization_id, board_id
        FROM board_intake_tokens
        WHERE token_hash = $1 AND is_active = true
        "#,
    )
    .bind(&token_hash)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Unauthorized("invalid or revoked intake token".to_string()))?;

    let summary = payload.summary.trim().to_string();
    if summary.is_empty() {
        return Err(AppError::BadRequest(
            "feedback summary is required".to_string(),
        ));
    }
    if summary.chars().count() > MAX_INTAKE_SUMMARY_CHARS {
        return Err(AppError::BadRequest(format!(
            "summary must be at most {MAX_INTAKE_SUMMARY_CHARS} characters"
        )));
    }

    let details = payload
        .details
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(ref d) = details {
        if d.chars().count() > MAX_INTAKE_DETAILS_CHARS {
            return Err(AppError::BadRequest(format!(
                "details must be at most {MAX_INTAKE_DETAILS_CHARS} characters"
            )));
        }
    }

    let source = payload
        .source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("external")
        .to_string();
    if source.chars().count() > MAX_INTAKE_SOURCE_CHARS {
        return Err(AppError::BadRequest(format!(
            "source must be at most {MAX_INTAKE_SOURCE_CHARS} characters"
        )));
    }

    let reporter_label = payload
        .reporter_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(ref r) = reporter_label {
        if r.chars().count() > MAX_INTAKE_REPORTER_CHARS {
            return Err(AppError::BadRequest(format!(
                "reporter_label must be at most {MAX_INTAKE_REPORTER_CHARS} characters"
            )));
        }
    }

    let created = sqlx::query_as::<_, CreatedIntakeFeedbackRow>(
        r#"
        INSERT INTO feedback_entries (
            id, organization_id, board_id, status, source, reporter_label, summary, details
        )
        VALUES ($1, $2, $3, 'untriaged', $4, $5, $6, $7)
        RETURNING id, status, source, summary, created_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(token_row.organization_id)
    .bind(token_row.board_id)
    .bind(&source)
    .bind(&reporter_label)
    .bind(&summary)
    .bind(&details)
    .fetch_one(&state.db)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(ExternalIntakeResponse {
            id: created.id,
            status: created.status,
            source: created.source,
            summary: created.summary,
            created_at: created.created_at,
        }),
    ))
}
