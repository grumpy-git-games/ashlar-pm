use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, ensure_board_manage_access, AuthUser},
    error::{AppError, AppResult},
    events::VALID_ORG_EVENT_TYPES,
    models::{OutboundChannel, OutboundDelivery},
    outbound::{
        attempt_webhook_delivery, format_provider_payload, FormatPayloadInput, WebhookAttemptInput,
        DEFAULT_MAX_ATTEMPTS,
    },
    outbound_crypto::{
        encrypt_secret, generate_signing_secret, mask_webhook_url, validate_outbound_url,
    },
    AppState,
};

const VALID_PROVIDERS: &[&str] = &["discord", "slack", "generic"];
const VALID_DELIVERY_STATUSES: &[&str] = &["pending", "delivered", "failed", "dead_letter"];

#[derive(Deserialize)]
pub struct ListDeliveriesQuery {
    pub channel_id: Option<Uuid>,
    pub status: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Serialize)]
pub struct IntegrationsStatusResponse {
    pub smtp_configured: bool,
    pub public_base_url: String,
    pub allow_insecure_webhooks: bool,
}

#[derive(Deserialize)]
pub struct CreateOutboundChannelRequest {
    pub name: String,
    pub provider: String,
    pub target_url: String,
    pub event_types: Vec<String>,
    pub signing_secret: Option<String>,
    pub is_enabled: Option<bool>,
}

#[derive(Serialize)]
pub struct CreateOutboundChannelResponse {
    pub channel: OutboundChannel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plaintext_signing_secret: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateOutboundChannelRequest {
    pub name: Option<String>,
    pub target_url: Option<String>,
    pub event_types: Option<Vec<String>>,
    pub is_enabled: Option<bool>,
    pub signing_secret: Option<String>,
    #[serde(default)]
    pub rotate_signing_secret: bool,
}

#[derive(Serialize)]
pub struct UpdateOutboundChannelResponse {
    pub channel: OutboundChannel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plaintext_signing_secret: Option<String>,
}

#[derive(FromRow)]
struct ChannelLockRow {
    id: Uuid,
    board_id: Option<Uuid>,
    name: String,
    provider: String,
    target_url_encrypted: Vec<u8>,
    target_url_masked: String,
    signing_secret_encrypted: Option<Vec<u8>>,
    event_types: Vec<String>,
    is_enabled: bool,
}

fn validate_channel_name(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim().to_string();
    if trimmed.is_empty() || trimmed.chars().count() > 100 {
        return Err(AppError::BadRequest(
            "channel name must be 1..=100 characters".to_string(),
        ));
    }
    Ok(trimmed)
}

fn validate_event_types(raw: &[String], is_board_scoped: bool) -> AppResult<Vec<String>> {
    if raw.is_empty() {
        return Err(AppError::BadRequest(
            "event_types must contain at least one event type".to_string(),
        ));
    }
    let mut normalized = Vec::new();
    for ev in raw {
        let t = ev.trim();
        if !VALID_ORG_EVENT_TYPES.contains(&t) {
            return Err(AppError::BadRequest(format!(
                "invalid event_type '{t}'; allowed: {}",
                VALID_ORG_EVENT_TYPES.join(", ")
            )));
        }
        if is_board_scoped && t == "org.invite_created" {
            return Err(AppError::BadRequest(
                "org.invite_created is only supported on org-wide channels".to_string(),
            ));
        }
        if !normalized.iter().any(|existing| existing == t) {
            normalized.push(t.to_string());
        }
    }
    Ok(normalized)
}

fn validate_optional_signing_secret(raw: Option<String>) -> AppResult<Option<String>> {
    let Some(s) = raw.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if s.len() < 16 || s.len() > 256 {
        return Err(AppError::BadRequest(
            "signing_secret must be 16..=256 characters".to_string(),
        ));
    }
    Ok(Some(s))
}

async fn authorize_channel_management(
    db: &sqlx::PgPool,
    auth: &AuthUser,
    board_id: Option<Uuid>,
) -> AppResult<()> {
    match board_id {
        Some(bid) => {
            ensure_board_access(db, auth, bid)
                .await
                .map_err(|_| AppError::NotFound("outbound channel not found".to_string()))?;
            ensure_board_manage_access(db, auth, bid).await?;
            Ok(())
        }
        None => auth.require_org_admin(),
    }
}

pub async fn get_integrations_status(
    _auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<IntegrationsStatusResponse>> {
    Ok(Json(IntegrationsStatusResponse {
        smtp_configured: state.smtp_config.is_some() || state.email_transport.is_some(),
        public_base_url: state.public_base_url.clone(),
        allow_insecure_webhooks: state.allow_insecure_webhooks,
    }))
}

pub async fn list_org_channels(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<OutboundChannel>>> {
    auth.require_org_admin()?;

    let channels = sqlx::query_as::<_, OutboundChannel>(
        r#"
        SELECT
            id,
            organization_id,
            board_id,
            name,
            provider,
            target_url_masked,
            (signing_secret_encrypted IS NOT NULL) AS has_signing_secret,
            event_types,
            is_enabled,
            created_by,
            created_at,
            updated_at
        FROM outbound_channels
        WHERE organization_id = $1 AND board_id IS NULL
        ORDER BY created_at ASC
        "#,
    )
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(channels))
}

pub async fn create_org_channel(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<CreateOutboundChannelRequest>,
) -> AppResult<(StatusCode, Json<CreateOutboundChannelResponse>)> {
    auth.require_org_admin()?;
    create_channel_inner(&auth, &state, None, payload).await
}

pub async fn list_board_channels(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
) -> AppResult<Json<Vec<OutboundChannel>>> {
    ensure_board_access(&state.db, &auth, board_id).await?;
    ensure_board_manage_access(&state.db, &auth, board_id).await?;

    let channels = sqlx::query_as::<_, OutboundChannel>(
        r#"
        SELECT
            id,
            organization_id,
            board_id,
            name,
            provider,
            target_url_masked,
            (signing_secret_encrypted IS NOT NULL) AS has_signing_secret,
            event_types,
            is_enabled,
            created_by,
            created_at,
            updated_at
        FROM outbound_channels
        WHERE organization_id = $1 AND board_id = $2
        ORDER BY created_at ASC
        "#,
    )
    .bind(auth.organization_id)
    .bind(board_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(channels))
}

pub async fn create_board_channel(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Json(payload): Json<CreateOutboundChannelRequest>,
) -> AppResult<(StatusCode, Json<CreateOutboundChannelResponse>)> {
    ensure_board_access(&state.db, &auth, board_id).await?;
    ensure_board_manage_access(&state.db, &auth, board_id).await?;
    create_channel_inner(&auth, &state, Some(board_id), payload).await
}

async fn create_channel_inner(
    auth: &AuthUser,
    state: &AppState,
    board_id: Option<Uuid>,
    payload: CreateOutboundChannelRequest,
) -> AppResult<(StatusCode, Json<CreateOutboundChannelResponse>)> {
    let name = validate_channel_name(&payload.name)?;
    let provider = payload.provider.trim().to_ascii_lowercase();
    if !VALID_PROVIDERS.contains(&provider.as_str()) {
        return Err(AppError::BadRequest(format!(
            "provider must be one of {}",
            VALID_PROVIDERS.join(", ")
        )));
    }

    let validated_url = validate_outbound_url(
        &provider,
        &payload.target_url,
        state.allow_insecure_webhooks,
    )?;
    let normalized_url = validated_url.as_str();
    let target_url_masked = mask_webhook_url(normalized_url);
    let target_url_encrypted = encrypt_secret(&state.session_secret, normalized_url.as_bytes())?;

    let event_types = validate_event_types(&payload.event_types, board_id.is_some())?;
    let is_enabled = payload.is_enabled.unwrap_or(true);

    let (signing_secret_encrypted, plaintext_signing_secret) = if provider == "generic" {
        let secret = match validate_optional_signing_secret(payload.signing_secret)? {
            Some(s) => s,
            None => generate_signing_secret(),
        };
        let enc = encrypt_secret(&state.session_secret, secret.as_bytes())?;
        (Some(enc), Some(secret))
    } else {
        (None, None)
    };

    let channel_id = Uuid::new_v4();
    let channel = sqlx::query_as::<_, OutboundChannel>(
        r#"
        INSERT INTO outbound_channels (
            id, organization_id, board_id, name, provider,
            target_url_encrypted, target_url_masked, signing_secret_encrypted,
            event_types, is_enabled, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
        RETURNING
            id,
            organization_id,
            board_id,
            name,
            provider,
            target_url_masked,
            (signing_secret_encrypted IS NOT NULL) AS has_signing_secret,
            event_types,
            is_enabled,
            created_by,
            created_at,
            updated_at
        "#,
    )
    .bind(channel_id)
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(&name)
    .bind(&provider)
    .bind(&target_url_encrypted)
    .bind(&target_url_masked)
    .bind(&signing_secret_encrypted)
    .bind(&event_types)
    .bind(is_enabled)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(CreateOutboundChannelResponse {
            channel,
            plaintext_signing_secret,
        }),
    ))
}

pub async fn update_outbound_channel(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(channel_id): Path<Uuid>,
    Json(payload): Json<UpdateOutboundChannelRequest>,
) -> AppResult<Json<UpdateOutboundChannelResponse>> {
    let existing = sqlx::query_as::<_, ChannelLockRow>(
        r#"
        SELECT
            id, board_id, name, provider, target_url_encrypted,
            target_url_masked, signing_secret_encrypted, event_types, is_enabled
        FROM outbound_channels
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(channel_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("outbound channel not found".to_string()))?;

    authorize_channel_management(&state.db, &auth, existing.board_id).await?;

    let next_name = match payload.name {
        Some(n) => validate_channel_name(&n)?,
        None => existing.name,
    };

    let (next_url_enc, next_url_masked) = match payload.target_url {
        Some(raw) => {
            let validated =
                validate_outbound_url(&existing.provider, &raw, state.allow_insecure_webhooks)?;
            let norm = validated.as_str();
            (
                encrypt_secret(&state.session_secret, norm.as_bytes())?,
                mask_webhook_url(norm),
            )
        }
        None => (existing.target_url_encrypted, existing.target_url_masked),
    };

    let next_event_types = match payload.event_types {
        Some(evs) => validate_event_types(&evs, existing.board_id.is_some())?,
        None => existing.event_types,
    };

    let next_enabled = payload.is_enabled.unwrap_or(existing.is_enabled);

    let (next_signing_enc, plaintext_signing_secret) = if existing.provider == "generic" {
        if let Some(explicit) = validate_optional_signing_secret(payload.signing_secret)? {
            let enc = encrypt_secret(&state.session_secret, explicit.as_bytes())?;
            (Some(enc), Some(explicit))
        } else if payload.rotate_signing_secret {
            let rotated = generate_signing_secret();
            let enc = encrypt_secret(&state.session_secret, rotated.as_bytes())?;
            (Some(enc), Some(rotated))
        } else {
            (existing.signing_secret_encrypted, None)
        }
    } else {
        (existing.signing_secret_encrypted, None)
    };

    let updated = sqlx::query_as::<_, OutboundChannel>(
        r#"
        UPDATE outbound_channels
        SET name = $1,
            target_url_encrypted = $2,
            target_url_masked = $3,
            signing_secret_encrypted = $4,
            event_types = $5,
            is_enabled = $6,
            updated_at = now()
        WHERE id = $7 AND organization_id = $8
        RETURNING
            id,
            organization_id,
            board_id,
            name,
            provider,
            target_url_masked,
            (signing_secret_encrypted IS NOT NULL) AS has_signing_secret,
            event_types,
            is_enabled,
            created_by,
            created_at,
            updated_at
        "#,
    )
    .bind(&next_name)
    .bind(&next_url_enc)
    .bind(&next_url_masked)
    .bind(&next_signing_enc)
    .bind(&next_event_types)
    .bind(next_enabled)
    .bind(existing.id)
    .bind(auth.organization_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(UpdateOutboundChannelResponse {
        channel: updated,
        plaintext_signing_secret,
    }))
}

pub async fn delete_outbound_channel(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(channel_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let board_id_row: Option<(Option<Uuid>,)> = sqlx::query_as(
        "SELECT board_id FROM outbound_channels WHERE id = $1 AND organization_id = $2",
    )
    .bind(channel_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?;

    let (board_id,) =
        board_id_row.ok_or_else(|| AppError::NotFound("outbound channel not found".to_string()))?;

    authorize_channel_management(&state.db, &auth, board_id).await?;

    sqlx::query("DELETE FROM outbound_channels WHERE id = $1 AND organization_id = $2")
        .bind(channel_id)
        .bind(auth.organization_id)
        .execute(&state.db)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn test_outbound_channel(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(channel_id): Path<Uuid>,
) -> AppResult<Json<OutboundDelivery>> {
    let channel = sqlx::query_as::<_, ChannelLockRow>(
        r#"
        SELECT
            id, board_id, name, provider, target_url_encrypted,
            target_url_masked, signing_secret_encrypted, event_types, is_enabled
        FROM outbound_channels
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(channel_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("outbound channel not found".to_string()))?;

    authorize_channel_management(&state.db, &auth, channel.board_id).await?;

    if !channel.is_enabled {
        return Err(AppError::Conflict(
            "enable the channel before sending a test delivery".to_string(),
        ));
    }

    let delivery_id = Uuid::new_v4();
    let now = Utc::now();
    let test_event_payload = json!({
        "channel_id": channel.id,
        "channel_name": channel.name,
        "board_id": channel.board_id,
        "actor_display_name": auth.display_name,
        "action_path": match channel.board_id {
            Some(bid) => format!("/?board={bid}"),
            None => "/".to_string(),
        },
    });
    let rendered = format_provider_payload(FormatPayloadInput {
        provider: &channel.provider,
        delivery_id,
        organization_id: auth.organization_id,
        board_id: channel.board_id,
        event_type: "channel.test",
        payload: &test_event_payload,
        public_base_url: &state.public_base_url,
        timestamp: now,
    });
    let recipient_summary = format!("{} ({})", channel.name, channel.provider);

    // Lease `next_attempt_at` for 60s so the background outbox worker cannot
    // claim and double-send this test delivery while the inline request is in flight.
    sqlx::query(
        r#"
        INSERT INTO outbound_deliveries (
            id, organization_id, board_id, channel_id, delivery_kind,
            event_type, recipient_summary, payload, status, attempt_count, max_attempts,
            next_attempt_at
        )
        VALUES (
            $1, $2, $3, $4, 'webhook', 'channel.test', $5, $6, 'pending', 0, $7,
            now() + interval '60 seconds'
        )
        "#,
    )
    .bind(delivery_id)
    .bind(auth.organization_id)
    .bind(channel.board_id)
    .bind(channel.id)
    .bind(&recipient_summary)
    .bind(&rendered)
    .bind(DEFAULT_MAX_ATTEMPTS)
    .execute(&state.db)
    .await?;

    let delivery = attempt_webhook_delivery(
        &state.db,
        &state.session_secret,
        state.allow_insecure_webhooks,
        state.webhook_transport.as_ref(),
        WebhookAttemptInput {
            delivery_id,
            organization_id: auth.organization_id,
            channel_id: Some(channel.id),
            event_type: "channel.test",
            payload: Some(&rendered),
            current_attempt_count: 0,
            max_attempts: DEFAULT_MAX_ATTEMPTS,
        },
    )
    .await?;

    Ok(Json(delivery))
}

fn validate_optional_status(raw: Option<&str>) -> AppResult<Option<&str>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(st) if VALID_DELIVERY_STATUSES.contains(&st) => Ok(Some(st)),
        Some(_) => Err(AppError::BadRequest(format!(
            "invalid status; must be one of {}",
            VALID_DELIVERY_STATUSES.join(", ")
        ))),
        None => Ok(None),
    }
}

pub async fn list_org_deliveries(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(query): Query<ListDeliveriesQuery>,
) -> AppResult<Json<Vec<OutboundDelivery>>> {
    auth.require_org_admin()?;

    let status_filter = validate_optional_status(query.status.as_deref())?;
    let limit = query.limit.unwrap_or(50).clamp(1, 200);

    let deliveries = if auth.is_org_owner() {
        sqlx::query_as::<_, OutboundDelivery>(
            r#"
            SELECT
                d.id, d.organization_id, d.board_id, d.channel_id, d.delivery_kind,
                d.event_type, d.recipient_summary, d.status, d.attempt_count, d.max_attempts,
                d.next_attempt_at, d.last_http_status, d.last_error, d.delivered_at, d.created_at
            FROM outbound_deliveries d
            WHERE d.organization_id = $1
              AND ($2::UUID IS NULL OR d.channel_id = $2)
              AND ($3::TEXT IS NULL OR d.status = $3)
            ORDER BY d.created_at DESC
            LIMIT $4
            "#,
        )
        .bind(auth.organization_id)
        .bind(query.channel_id)
        .bind(status_filter)
        .bind(limit)
        .fetch_all(&state.db)
        .await?
    } else {
        // Non-owner admin: strictly exclude deliveries belonging to restricted boards
        // that this admin does not have access to.
        sqlx::query_as::<_, OutboundDelivery>(
            r#"
            SELECT
                d.id, d.organization_id, d.board_id, d.channel_id, d.delivery_kind,
                d.event_type, d.recipient_summary, d.status, d.attempt_count, d.max_attempts,
                d.next_attempt_at, d.last_http_status, d.last_error, d.delivered_at, d.created_at
            FROM outbound_deliveries d
            LEFT JOIN boards b
                ON b.id = d.board_id AND b.organization_id = d.organization_id
            WHERE d.organization_id = $1
              AND ($2::UUID IS NULL OR d.channel_id = $2)
              AND ($3::TEXT IS NULL OR d.status = $3)
              AND (
                  d.board_id IS NULL
                  OR b.visibility = 'org'
                  OR EXISTS (
                      SELECT 1
                      FROM board_teams bt
                      INNER JOIN team_members tm
                          ON tm.team_id = bt.team_id AND tm.organization_id = bt.organization_id
                      WHERE bt.board_id = b.id
                        AND bt.organization_id = b.organization_id
                        AND tm.user_id = $4
                  )
                  OR EXISTS (
                      SELECT 1
                      FROM board_members bm
                      WHERE bm.board_id = b.id
                        AND bm.organization_id = b.organization_id
                        AND bm.user_id = $4
                  )
              )
            ORDER BY d.created_at DESC
            LIMIT $5
            "#,
        )
        .bind(auth.organization_id)
        .bind(query.channel_id)
        .bind(status_filter)
        .bind(auth.user_id)
        .bind(limit)
        .fetch_all(&state.db)
        .await?
    };

    Ok(Json(deliveries))
}

pub async fn list_board_deliveries(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Query(query): Query<ListDeliveriesQuery>,
) -> AppResult<Json<Vec<OutboundDelivery>>> {
    ensure_board_access(&state.db, &auth, board_id).await?;
    ensure_board_manage_access(&state.db, &auth, board_id).await?;

    let status_filter = validate_optional_status(query.status.as_deref())?;
    let limit = query.limit.unwrap_or(50).clamp(1, 200);

    let deliveries = sqlx::query_as::<_, OutboundDelivery>(
        r#"
        SELECT
            id, organization_id, board_id, channel_id, delivery_kind,
            event_type, recipient_summary, status, attempt_count, max_attempts,
            next_attempt_at, last_http_status, last_error, delivered_at, created_at
        FROM outbound_deliveries
        WHERE organization_id = $1
          AND board_id = $2
          AND ($3::UUID IS NULL OR channel_id = $3)
          AND ($4::TEXT IS NULL OR status = $4)
        ORDER BY created_at DESC
        LIMIT $5
        "#,
    )
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(query.channel_id)
    .bind(status_filter)
    .bind(limit)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(deliveries))
}

#[derive(FromRow)]
struct RetryDeliveryLockRow {
    board_id: Option<Uuid>,
    delivery_kind: String,
    status: String,
}

pub async fn retry_outbound_delivery(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(delivery_id): Path<Uuid>,
) -> AppResult<Json<OutboundDelivery>> {
    let existing = sqlx::query_as::<_, RetryDeliveryLockRow>(
        r#"
        SELECT board_id, delivery_kind, status
        FROM outbound_deliveries
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(delivery_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("outbound delivery not found".to_string()))?;

    authorize_channel_management(&state.db, &auth, existing.board_id).await?;

    if existing.status != "dead_letter" {
        return Err(AppError::Conflict(
            "only dead_letter deliveries can be manually retried".to_string(),
        ));
    }

    if existing.delivery_kind == "smtp_email" {
        return Err(AppError::Conflict(
            "dead-lettered email deliveries cannot be replayed because encrypted content was redacted"
                .to_string(),
        ));
    }

    let updated = sqlx::query_as::<_, OutboundDelivery>(
        r#"
        UPDATE outbound_deliveries
        SET status = 'pending',
            attempt_count = 0,
            next_attempt_at = now(),
            last_error = NULL,
            last_http_status = NULL
        WHERE id = $1 AND organization_id = $2
        RETURNING
            id, organization_id, board_id, channel_id, delivery_kind,
            event_type, recipient_summary, status, attempt_count, max_attempts,
            next_attempt_at, last_http_status, last_error, delivered_at, created_at
        "#,
    )
    .bind(delivery_id)
    .bind(auth.organization_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(updated))
}
