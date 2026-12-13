use std::{future::Future, pin::Pin, time::Duration};

use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use lettre::{
    message::Mailbox, transport::smtp::authentication::Credentials, AsyncSmtpTransport,
    AsyncTransport, Message, Tokio1Executor,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::Sha256;
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use url::Url;
use uuid::Uuid;

use crate::{
    config::{SmtpConfig, SmtpTlsMode},
    error::{AppError, AppResult},
    models::OutboundDelivery,
    outbound_crypto::{decrypt_secret, encrypt_secret, is_forbidden_ip, mask_email},
    AppState,
};

type HmacSha256 = Hmac<Sha256>;

pub const DISCORD_BRASS_COLOR: u32 = 13_938_487; // #D4AF37
pub const DISCORD_MAX_TITLE_CHARS: usize = 256;
pub const SLACK_MAX_HEADER_CHARS: usize = 150;
pub const MAX_ERROR_LEN: usize = 500;
pub const DEFAULT_MAX_ATTEMPTS: i32 = 5;

fn truncate_chars(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let prefix: String = value.chars().take(max_chars - 1).collect();
    format!("{prefix}…")
}

#[derive(Debug, Clone)]
pub struct WebhookRequest {
    pub url: String,
    pub body_bytes: Vec<u8>,
    pub event_type: String,
    pub delivery_id: Uuid,
    pub signature_256: Option<String>,
    pub allow_insecure_webhooks: bool,
}

#[derive(Debug, Clone)]
pub struct WebhookResponse {
    pub status_code: Option<u16>,
    pub error: Option<String>,
}

impl WebhookResponse {
    pub fn is_success(&self) -> bool {
        self.error.is_none()
            && self
                .status_code
                .map(|c| (200..300).contains(&c))
                .unwrap_or(false)
    }

    pub fn is_permanent_client_error(&self) -> bool {
        self.status_code
            .map(|c| (400..500).contains(&c) && c != 408 && c != 429)
            .unwrap_or(false)
    }
}

pub type WebhookFuture<'a> = Pin<Box<dyn Future<Output = WebhookResponse> + Send + 'a>>;

/// Thin transport boundary for outbound HTTP webhooks.
/// Live runtime uses `ReqwestWebhookTransport`; tests inject offline mocks.
pub trait WebhookTransport: Send + Sync {
    fn send<'a>(&'a self, req: WebhookRequest) -> WebhookFuture<'a>;
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EmailMessage {
    pub to: String,
    pub subject: String,
    pub text_body: String,
}

#[derive(Debug, Clone)]
pub struct EmailResponse {
    pub error: Option<String>,
}

impl EmailResponse {
    pub fn ok() -> Self {
        Self { error: None }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            error: Some(msg.into()),
        }
    }

    pub fn is_success(&self) -> bool {
        self.error.is_none()
    }
}

pub type EmailFuture<'a> = Pin<Box<dyn Future<Output = EmailResponse> + Send + 'a>>;

/// Thin transport boundary for optional SMTP email delivery.
/// Live runtime uses `LettreEmailTransport` (pure-Rust `tokio1-rustls-tls`); tests inject mocks.
pub trait EmailTransport: Send + Sync {
    fn send<'a>(&'a self, msg: EmailMessage) -> EmailFuture<'a>;
}

#[derive(Clone)]
pub struct LettreEmailTransport {
    mailer: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl LettreEmailTransport {
    pub fn new(cfg: &SmtpConfig) -> AppResult<Self> {
        let from = cfg
            .from
            .parse::<Mailbox>()
            .map_err(|e| AppError::Internal(format!("invalid SMTP_FROM mailbox: {e}")))?;

        let mut builder = match cfg.tls_mode {
            SmtpTlsMode::StartTls => {
                AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&cfg.host)
                    .map_err(|e| AppError::Internal(format!("SMTP STARTTLS init failed: {e}")))?
            }
            SmtpTlsMode::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&cfg.host)
                .map_err(|e| AppError::Internal(format!("SMTP TLS init failed: {e}")))?,
            SmtpTlsMode::None => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&cfg.host),
        }
        .port(cfg.port)
        .timeout(Some(Duration::from_secs(15)));

        if let Some(ref username) = cfg.username {
            let password = cfg.password.clone().unwrap_or_default();
            builder = builder.credentials(Credentials::new(username.clone(), password));
        }

        Ok(Self {
            mailer: builder.build(),
            from,
        })
    }
}

impl EmailTransport for LettreEmailTransport {
    fn send<'a>(&'a self, msg: EmailMessage) -> EmailFuture<'a> {
        Box::pin(async move {
            let to_mailbox = match msg.to.parse::<Mailbox>() {
                Ok(m) => m,
                Err(_) => return EmailResponse::err("invalid recipient email address"),
            };

            let email = match Message::builder()
                .from(self.from.clone())
                .to(to_mailbox)
                .subject(msg.subject)
                .body(msg.text_body)
            {
                Ok(e) => e,
                Err(_) => return EmailResponse::err("failed to build email message"),
            };

            match self.mailer.send(email).await {
                Ok(_) => EmailResponse::ok(),
                Err(err) => {
                    // Never leak credentials or sensitive details into last_error.
                    tracing::warn!(error = %err, "SMTP delivery failed");
                    EmailResponse::err("SMTP server rejected or failed to deliver message")
                }
            }
        })
    }
}

/// Enqueues an encrypted SMTP email delivery inside the caller's SQL transaction.
/// `payload_encrypted` stores AES-256-GCM encrypted JSON and is automatically wiped to `NULL`
/// once the job reaches `delivered` or `dead_letter`.
pub async fn enqueue_smtp_email_tx(
    tx: &mut Transaction<'_, Postgres>,
    session_secret: &str,
    organization_id: Uuid,
    board_id: Option<Uuid>,
    event_type: &str,
    email: &EmailMessage,
) -> AppResult<Uuid> {
    let serialized = serde_json::to_vec(email)
        .map_err(|e| AppError::Internal(format!("failed to serialize email job: {e}")))?;
    let encrypted = encrypt_secret(session_secret, &serialized)?;
    let recipient_summary = mask_email(&email.to);
    let delivery_id = Uuid::new_v4();

    sqlx::query(
        r#"
        INSERT INTO outbound_deliveries (
            id, organization_id, board_id, channel_id, delivery_kind,
            event_type, recipient_summary, payload, payload_encrypted,
            status, attempt_count, max_attempts
        )
        VALUES ($1, $2, $3, NULL, 'smtp_email', $4, $5, NULL, $6, 'pending', 0, $7)
        "#,
    )
    .bind(delivery_id)
    .bind(organization_id)
    .bind(board_id)
    .bind(event_type)
    .bind(&recipient_summary)
    .bind(&encrypted)
    .bind(DEFAULT_MAX_ATTEMPTS)
    .execute(&mut **tx)
    .await?;

    Ok(delivery_id)
}

#[derive(Debug, Clone)]
pub struct ReqwestWebhookTransport {
    client: reqwest::Client,
}

impl Default for ReqwestWebhookTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl ReqwestWebhookTransport {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .user_agent("Ashlar-PM/0.1")
            .build()
            .expect("build reqwest client");
        Self { client }
    }
}

impl WebhookTransport for ReqwestWebhookTransport {
    fn send<'a>(&'a self, req: WebhookRequest) -> WebhookFuture<'a> {
        Box::pin(async move {
            let parsed = match Url::parse(&req.url) {
                Ok(u) => u,
                Err(_) => {
                    return WebhookResponse {
                        status_code: None,
                        error: Some("invalid webhook destination URL".to_string()),
                    };
                }
            };

            if !req.allow_insecure_webhooks {
                let Some(host) = parsed.host_str() else {
                    return WebhookResponse {
                        status_code: None,
                        error: Some("webhook URL missing host".to_string()),
                    };
                };
                let port = parsed.port_or_known_default().unwrap_or(443);
                let addrs = match tokio::net::lookup_host((host, port)).await {
                    Ok(iter) => iter.collect::<Vec<_>>(),
                    Err(_) => {
                        return WebhookResponse {
                            status_code: None,
                            error: Some("DNS resolution failed for webhook host".to_string()),
                        };
                    }
                };
                if addrs.is_empty() {
                    return WebhookResponse {
                        status_code: None,
                        error: Some("DNS lookup returned no addresses".to_string()),
                    };
                }
                for addr in addrs {
                    if is_forbidden_ip(addr.ip()) {
                        return WebhookResponse {
                            status_code: None,
                            error: Some(
                                "blocked SSRF destination resolved to private/loopback/link-local IP"
                                    .to_string(),
                            ),
                        };
                    }
                }
            }

            let mut builder = self
                .client
                .post(&req.url)
                .header("Content-Type", "application/json")
                .header("X-Ashlar-Event", &req.event_type)
                .header("X-Ashlar-Delivery", req.delivery_id.to_string())
                .body(req.body_bytes);

            if let Some(sig) = req.signature_256 {
                builder = builder.header("X-Ashlar-Signature-256", sig);
            }

            match builder.send().await {
                Ok(resp) => {
                    let code = resp.status().as_u16();
                    if (200..300).contains(&code) {
                        WebhookResponse {
                            status_code: Some(code),
                            error: None,
                        }
                    } else {
                        WebhookResponse {
                            status_code: Some(code),
                            error: Some(format!("remote endpoint returned HTTP {code}")),
                        }
                    }
                }
                Err(err) => {
                    let msg = if err.is_timeout() {
                        "webhook delivery timed out after 10s".to_string()
                    } else if err.is_connect() {
                        "failed to connect to webhook endpoint".to_string()
                    } else {
                        "webhook HTTP delivery error".to_string()
                    };
                    WebhookResponse {
                        status_code: None,
                        error: Some(msg),
                    }
                }
            }
        })
    }
}

/// Computes `sha256=<lowercase_hex>` HMAC-SHA256 signature over exact UTF-8 JSON body bytes.
pub fn sign_generic_payload(signing_secret: &str, body_bytes: &[u8]) -> String {
    let mut mac =
        HmacSha256::new_from_slice(signing_secret.as_bytes()).expect("HMAC accepts any key length");
    mac.update(body_bytes);
    let result = mac.finalize().into_bytes();
    format!("sha256={}", hex::encode(result))
}

pub fn sanitize_error_message(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .take(MAX_ERROR_LEN)
        .collect();
    cleaned.trim().to_string()
}

pub fn build_action_url(public_base_url: &str, payload: &Value) -> String {
    let base = public_base_url.trim_end_matches('/');
    if let Some(path) = payload
        .get("action_path")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    {
        if path.starts_with('/') {
            return format!("{base}{path}");
        }
        return format!("{base}/{path}");
    }
    base.to_string()
}

/// Strips any sensitive keys (tokens, secrets, passwords) from event payloads before outbound serialization.
pub fn sanitize_outbound_data(payload: &Value) -> Value {
    match payload {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                let lower = k.to_ascii_lowercase();
                if lower.contains("token")
                    || lower.contains("secret")
                    || lower.contains("password")
                    || lower.contains("invite_path")
                {
                    continue;
                }
                out.insert(k.clone(), sanitize_outbound_data(v));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(sanitize_outbound_data).collect()),
        other => other.clone(),
    }
}

pub fn format_event_summary(event_type: &str, payload: &Value) -> (String, String) {
    let actor = payload
        .get("actor_display_name")
        .and_then(|v| v.as_str())
        .unwrap_or("A teammate");
    let item_title = payload
        .get("item_title")
        .and_then(|v| v.as_str())
        .unwrap_or("a card");
    let team_name = payload
        .get("team_name")
        .and_then(|v| v.as_str())
        .unwrap_or("a team");
    let board_name = payload
        .get("board_name")
        .and_then(|v| v.as_str())
        .unwrap_or("a board");

    match event_type {
        "org.invite_created" => {
            let role = payload
                .get("role")
                .and_then(|v| v.as_str())
                .unwrap_or("member");
            (
                "Organization Invite Created".to_string(),
                format!("{actor} invited a new {role} to the workspace."),
            )
        }
        "team.task_unassigned" => (
            format!("Unassigned Task in {team_name}"),
            format!("\"{item_title}\" needs an assignee in {team_name}."),
        ),
        "item.assigned" => (
            format!("Card Assigned: {item_title}"),
            format!("{actor} assigned \"{item_title}\"."),
        ),
        "team.leader_assigned" => (
            format!("Team Leader Updated: {team_name}"),
            format!("{actor} updated the leader for {team_name}."),
        ),
        "item.comment_added" => (
            format!("New Comment on {item_title}"),
            format!("{actor} commented on \"{item_title}\"."),
        ),
        "item.mentioned" => (
            format!("Mention from {actor}"),
            if payload.get("item_title").is_some() {
                format!("{actor} mentioned teammates on \"{item_title}\".")
            } else {
                format!("{actor} mentioned teammates in {board_name} discussion.")
            },
        ),
        "board.message_posted" => {
            let note_title = payload.get("title").and_then(|v| v.as_str());
            match note_title {
                Some(t) => (
                    format!("New Board Note: {t}"),
                    format!("{actor} posted a note on {board_name}."),
                ),
                None => (
                    format!("Board Discussion Update on {board_name}"),
                    format!("{actor} posted in {board_name} discussion."),
                ),
            }
        }
        "channel.test" => {
            let channel_name = payload
                .get("channel_name")
                .and_then(|v| v.as_str())
                .unwrap_or("Outbound Channel");
            (
                format!("Ashlar Test Ping — {channel_name}"),
                format!("{actor} verified webhook connectivity from Ashlar."),
            )
        }
        _ => (
            format!("Ashlar Event: {event_type}"),
            format!("{actor} triggered {event_type}."),
        ),
    }
}

pub struct FormatPayloadInput<'a> {
    pub provider: &'a str,
    pub delivery_id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Option<Uuid>,
    pub event_type: &'a str,
    pub payload: &'a Value,
    pub public_base_url: &'a str,
    pub timestamp: DateTime<Utc>,
}

pub fn format_provider_payload(input: FormatPayloadInput<'_>) -> Value {
    let FormatPayloadInput {
        provider,
        delivery_id,
        organization_id,
        board_id,
        event_type,
        payload,
        public_base_url,
        timestamp,
    } = input;
    let (title, description) = format_event_summary(event_type, payload);
    let url = build_action_url(public_base_url, payload);
    let sanitized_data = sanitize_outbound_data(payload);

    match provider {
        "discord" => {
            let discord_title = truncate_chars(&title, DISCORD_MAX_TITLE_CHARS);
            let mut fields = Vec::new();
            if let Some(team) = sanitized_data.get("team_name").and_then(|v| v.as_str()) {
                fields.push(json!({ "name": "Team", "value": team, "inline": true }));
            }
            if let Some(board) = sanitized_data.get("board_name").and_then(|v| v.as_str()) {
                fields.push(json!({ "name": "Board", "value": board, "inline": true }));
            }
            if let Some(actor) = sanitized_data
                .get("actor_display_name")
                .and_then(|v| v.as_str())
            {
                fields.push(json!({ "name": "Actor", "value": actor, "inline": true }));
            }

            json!({
                "username": "Ashlar",
                "embeds": [{
                    "title": discord_title,
                    "description": description,
                    "url": url,
                    "color": DISCORD_BRASS_COLOR,
                    "fields": fields,
                    "footer": { "text": format!("Ashlar • {event_type}") },
                    "timestamp": timestamp.to_rfc3339(),
                }]
            })
        }
        "slack" => {
            let slack_header = truncate_chars(&title, SLACK_MAX_HEADER_CHARS);
            let fallback = format!("{title}: {description}");
            json!({
                "text": fallback,
                "blocks": [
                    {
                        "type": "header",
                        "text": { "type": "plain_text", "text": slack_header }
                    },
                    {
                        "type": "section",
                        "text": { "type": "mrkdwn", "text": description }
                    },
                    {
                        "type": "context",
                        "elements": [{
                            "type": "mrkdwn",
                            "text": format!("Ashlar • `{event_type}` • <{url}|Open in Ashlar>")
                        }]
                    }
                ]
            })
        }
        _ => {
            json!({
                "id": delivery_id,
                "event_type": event_type,
                "organization_id": organization_id,
                "board_id": board_id,
                "timestamp": timestamp.to_rfc3339(),
                "summary": format!("{title}: {description}"),
                "url": url,
                "data": sanitized_data,
            })
        }
    }
}

#[derive(FromRow)]
struct MatchingChannelRow {
    id: Uuid,
    name: String,
    provider: String,
}

/// Enqueues webhook deliveries for matching `outbound_channels` inside the caller's SQL transaction,
/// strictly enforcing confidential board isolation:
/// - `visibility = 'restricted'` boards NEVER enqueue to org-wide (`board_id IS NULL`) channels.
/// - `visibility = 'org'` boards enqueue to board-scoped OR org-wide channels.
/// - Org-level events (no `board_id`) enqueue only to org-wide channels.
pub async fn enqueue_webhook_deliveries_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    event_type: &str,
    payload: &Value,
    public_base_url: &str,
) -> AppResult<()> {
    let board_id = payload
        .get("board_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok());

    let board_visibility: Option<String> = match board_id {
        Some(bid) => {
            sqlx::query_scalar(
                "SELECT visibility FROM boards WHERE id = $1 AND organization_id = $2",
            )
            .bind(bid)
            .bind(organization_id)
            .fetch_optional(&mut **tx)
            .await?
        }
        None => None,
    };

    let channels: Vec<MatchingChannelRow> = match (board_id, board_visibility.as_deref()) {
        // Confidential / restricted board: ONLY match channels explicitly scoped to this board!
        (Some(bid), Some("restricted")) => {
            sqlx::query_as(
                r#"
                SELECT id, name, provider
                FROM outbound_channels
                WHERE organization_id = $1
                  AND is_enabled = true
                  AND board_id = $2
                  AND $3 = ANY(event_types)
                "#,
            )
            .bind(organization_id)
            .bind(bid)
            .bind(event_type)
            .fetch_all(&mut **tx)
            .await?
        }
        // Standard org-visible board: match board-scoped channels OR org-wide channels.
        (Some(bid), Some("org")) => {
            sqlx::query_as(
                r#"
                SELECT id, name, provider
                FROM outbound_channels
                WHERE organization_id = $1
                  AND is_enabled = true
                  AND (board_id = $2 OR board_id IS NULL)
                  AND $3 = ANY(event_types)
                "#,
            )
            .bind(organization_id)
            .bind(bid)
            .bind(event_type)
            .fetch_all(&mut **tx)
            .await?
        }
        // Board referenced but missing: fail closed (do not enqueue).
        (Some(_), _) => Vec::new(),
        // Org-level event with no board_id: ONLY match org-wide channels.
        (None, _) => {
            sqlx::query_as(
                r#"
                SELECT id, name, provider
                FROM outbound_channels
                WHERE organization_id = $1
                  AND is_enabled = true
                  AND board_id IS NULL
                  AND $2 = ANY(event_types)
                "#,
            )
            .bind(organization_id)
            .bind(event_type)
            .fetch_all(&mut **tx)
            .await?
        }
    };

    let now = Utc::now();
    for ch in channels {
        let delivery_id = Uuid::new_v4();
        let rendered = format_provider_payload(FormatPayloadInput {
            provider: &ch.provider,
            delivery_id,
            organization_id,
            board_id,
            event_type,
            payload,
            public_base_url,
            timestamp: now,
        });
        let recipient_summary = format!("{} ({})", ch.name, ch.provider);

        sqlx::query(
            r#"
            INSERT INTO outbound_deliveries (
                id, organization_id, board_id, channel_id, delivery_kind,
                event_type, recipient_summary, payload, status, attempt_count, max_attempts
            )
            VALUES ($1, $2, $3, $4, 'webhook', $5, $6, $7, 'pending', 0, $8)
            "#,
        )
        .bind(delivery_id)
        .bind(organization_id)
        .bind(board_id)
        .bind(ch.id)
        .bind(event_type)
        .bind(&recipient_summary)
        .bind(&rendered)
        .bind(DEFAULT_MAX_ATTEMPTS)
        .execute(&mut **tx)
        .await?;
    }

    Ok(())
}

#[derive(FromRow)]
struct ChannelSecretRow {
    provider: String,
    target_url_encrypted: Vec<u8>,
    signing_secret_encrypted: Option<Vec<u8>>,
    is_enabled: bool,
}

/// Computes exponential retry backoff seconds: 10s -> 30s -> 120s -> 600s.
pub fn retry_backoff_seconds(next_attempt_count: i32) -> i64 {
    match next_attempt_count {
        1 => 10,
        2 => 30,
        3 => 120,
        _ => 600,
    }
}

pub struct WebhookAttemptInput<'a> {
    pub delivery_id: Uuid,
    pub organization_id: Uuid,
    pub channel_id: Option<Uuid>,
    pub event_type: &'a str,
    pub payload: Option<&'a Value>,
    pub current_attempt_count: i32,
    pub max_attempts: i32,
}

/// Executes a single webhook delivery attempt and persists its resulting state (`delivered`,
/// `failed` with backoff, or `dead_letter`). Used both by `POST /outbound-channels/:id/test`
/// and by the transactional outbox worker in Slice 3.
pub async fn attempt_webhook_delivery(
    db: &PgPool,
    session_secret: &str,
    allow_insecure_webhooks: bool,
    transport: &dyn WebhookTransport,
    input: WebhookAttemptInput<'_>,
) -> AppResult<OutboundDelivery> {
    let WebhookAttemptInput {
        delivery_id,
        organization_id,
        channel_id,
        event_type,
        payload,
        current_attempt_count,
        max_attempts,
    } = input;
    let channel_row: Option<ChannelSecretRow> = match channel_id {
        Some(cid) => {
            sqlx::query_as(
                r#"
                SELECT provider, target_url_encrypted, signing_secret_encrypted, is_enabled
                FROM outbound_channels
                WHERE id = $1 AND organization_id = $2
                "#,
            )
            .bind(cid)
            .bind(organization_id)
            .fetch_optional(db)
            .await?
        }
        None => None,
    };

    let Some(channel) = channel_row.filter(|c| c.is_enabled) else {
        let updated = sqlx::query_as::<_, OutboundDelivery>(
            r#"
            UPDATE outbound_deliveries
            SET status = 'dead_letter',
                last_error = 'channel deleted or disabled',
                payload_encrypted = NULL
            WHERE id = $1 AND organization_id = $2
            RETURNING
                id, organization_id, board_id, channel_id, delivery_kind,
                event_type, recipient_summary, status, attempt_count, max_attempts,
                next_attempt_at, last_http_status, last_error, delivered_at, created_at
            "#,
        )
        .bind(delivery_id)
        .bind(organization_id)
        .fetch_one(db)
        .await?;
        return Ok(updated);
    };

    let url_str =
        match decrypt_secret(session_secret, &channel.target_url_encrypted).and_then(|b| {
            String::from_utf8(b)
                .map_err(|_| AppError::Internal("invalid UTF-8 webhook URL".to_string()))
        }) {
            Ok(u) => u,
            Err(_) => {
                let updated = sqlx::query_as::<_, OutboundDelivery>(
                    r#"
                UPDATE outbound_deliveries
                SET status = 'dead_letter',
                    last_error = 'failed to decrypt webhook channel URL',
                    payload_encrypted = NULL
                WHERE id = $1 AND organization_id = $2
                RETURNING
                    id, organization_id, board_id, channel_id, delivery_kind,
                    event_type, recipient_summary, status, attempt_count, max_attempts,
                    next_attempt_at, last_http_status, last_error, delivered_at, created_at
                "#,
                )
                .bind(delivery_id)
                .bind(organization_id)
                .fetch_one(db)
                .await?;
                return Ok(updated);
            }
        };

    let body_bytes = serde_json::to_vec(payload.unwrap_or(&Value::Null))
        .map_err(|e| AppError::Internal(format!("failed to serialize webhook payload: {e}")))?;

    let signature_256 = if channel.provider == "generic" {
        match channel.signing_secret_encrypted {
            Some(ref blob) => match decrypt_secret(session_secret, blob).and_then(|b| {
                String::from_utf8(b)
                    .map_err(|_| AppError::Internal("invalid UTF-8 signing secret".to_string()))
            }) {
                Ok(secret_str) => Some(sign_generic_payload(&secret_str, &body_bytes)),
                Err(_) => {
                    let updated = sqlx::query_as::<_, OutboundDelivery>(
                        r#"
                        UPDATE outbound_deliveries
                        SET status = 'dead_letter',
                            last_error = 'failed to decrypt webhook signing secret',
                            payload_encrypted = NULL
                        WHERE id = $1 AND organization_id = $2
                        RETURNING
                            id, organization_id, board_id, channel_id, delivery_kind,
                            event_type, recipient_summary, status, attempt_count, max_attempts,
                            next_attempt_at, last_http_status, last_error, delivered_at, created_at
                        "#,
                    )
                    .bind(delivery_id)
                    .bind(organization_id)
                    .fetch_one(db)
                    .await?;
                    return Ok(updated);
                }
            },
            None => None,
        }
    } else {
        None
    };

    let response = transport
        .send(WebhookRequest {
            url: url_str,
            body_bytes,
            event_type: event_type.to_string(),
            delivery_id,
            signature_256,
            allow_insecure_webhooks,
        })
        .await;

    let next_attempts = current_attempt_count + 1;
    let status_code_i32 = response.status_code.map(i32::from);

    if response.is_success() {
        let updated = sqlx::query_as::<_, OutboundDelivery>(
            r#"
            UPDATE outbound_deliveries
            SET status = 'delivered',
                attempt_count = $1,
                last_http_status = $2,
                last_error = NULL,
                delivered_at = now(),
                payload_encrypted = NULL
            WHERE id = $3 AND organization_id = $4
            RETURNING
                id, organization_id, board_id, channel_id, delivery_kind,
                event_type, recipient_summary, status, attempt_count, max_attempts,
                next_attempt_at, last_http_status, last_error, delivered_at, created_at
            "#,
        )
        .bind(next_attempts)
        .bind(status_code_i32)
        .bind(delivery_id)
        .bind(organization_id)
        .fetch_one(db)
        .await?;
        return Ok(updated);
    }

    let err_msg = sanitize_error_message(
        response
            .error
            .as_deref()
            .unwrap_or("webhook delivery failed"),
    );
    let permanent = response.is_permanent_client_error() || next_attempts >= max_attempts;

    let updated = if permanent {
        sqlx::query_as::<_, OutboundDelivery>(
            r#"
            UPDATE outbound_deliveries
            SET status = 'dead_letter',
                attempt_count = $1,
                last_http_status = $2,
                last_error = $3,
                payload_encrypted = NULL
            WHERE id = $4 AND organization_id = $5
            RETURNING
                id, organization_id, board_id, channel_id, delivery_kind,
                event_type, recipient_summary, status, attempt_count, max_attempts,
                next_attempt_at, last_http_status, last_error, delivered_at, created_at
            "#,
        )
        .bind(next_attempts)
        .bind(status_code_i32)
        .bind(&err_msg)
        .bind(delivery_id)
        .bind(organization_id)
        .fetch_one(db)
        .await?
    } else {
        let backoff_secs = retry_backoff_seconds(next_attempts);
        sqlx::query_as::<_, OutboundDelivery>(
            r#"
            UPDATE outbound_deliveries
            SET status = 'failed',
                attempt_count = $1,
                last_http_status = $2,
                last_error = $3,
                next_attempt_at = now() + ($4 * interval '1 second')
            WHERE id = $5 AND organization_id = $6
            RETURNING
                id, organization_id, board_id, channel_id, delivery_kind,
                event_type, recipient_summary, status, attempt_count, max_attempts,
                next_attempt_at, last_http_status, last_error, delivered_at, created_at
            "#,
        )
        .bind(next_attempts)
        .bind(status_code_i32)
        .bind(&err_msg)
        .bind(backoff_secs)
        .bind(delivery_id)
        .bind(organization_id)
        .fetch_one(db)
        .await?
    };

    Ok(updated)
}

#[derive(FromRow)]
struct ClaimedDeliveryRow {
    id: Uuid,
    organization_id: Uuid,
    channel_id: Option<Uuid>,
    delivery_kind: String,
    event_type: String,
    payload: Option<Value>,
    payload_encrypted: Option<Vec<u8>>,
    attempt_count: i32,
    max_attempts: i32,
}

async fn attempt_smtp_delivery(
    db: &PgPool,
    session_secret: &str,
    email_transport: Option<&dyn EmailTransport>,
    row: &ClaimedDeliveryRow,
) -> AppResult<()> {
    let (Some(transport), Some(ref encrypted_blob)) = (email_transport, &row.payload_encrypted)
    else {
        sqlx::query(
            r#"
            UPDATE outbound_deliveries
            SET status = 'dead_letter',
                last_error = 'SMTP transport not configured or encrypted payload unavailable',
                payload_encrypted = NULL
            WHERE id = $1 AND organization_id = $2
            "#,
        )
        .bind(row.id)
        .bind(row.organization_id)
        .execute(db)
        .await?;
        return Ok(());
    };

    let decrypted = match decrypt_secret(session_secret, encrypted_blob) {
        Ok(b) => b,
        Err(_) => {
            sqlx::query(
                r#"
                UPDATE outbound_deliveries
                SET status = 'dead_letter',
                    last_error = 'failed to decrypt email payload',
                    payload_encrypted = NULL
                WHERE id = $1 AND organization_id = $2
                "#,
            )
            .bind(row.id)
            .bind(row.organization_id)
            .execute(db)
            .await?;
            return Ok(());
        }
    };

    let msg: EmailMessage = match serde_json::from_slice(&decrypted) {
        Ok(m) => m,
        Err(_) => {
            sqlx::query(
                r#"
                UPDATE outbound_deliveries
                SET status = 'dead_letter',
                    last_error = 'corrupted email job payload',
                    payload_encrypted = NULL
                WHERE id = $1 AND organization_id = $2
                "#,
            )
            .bind(row.id)
            .bind(row.organization_id)
            .execute(db)
            .await?;
            return Ok(());
        }
    };

    let resp = transport.send(msg).await;
    let next_attempts = row.attempt_count + 1;

    if resp.is_success() {
        sqlx::query(
            r#"
            UPDATE outbound_deliveries
            SET status = 'delivered',
                attempt_count = $1,
                last_error = NULL,
                delivered_at = now(),
                payload_encrypted = NULL
            WHERE id = $2 AND organization_id = $3
            "#,
        )
        .bind(next_attempts)
        .bind(row.id)
        .bind(row.organization_id)
        .execute(db)
        .await?;
    } else {
        let err_msg = sanitize_error_message(
            resp.error
                .as_deref()
                .unwrap_or("SMTP email delivery failed"),
        );
        if next_attempts >= row.max_attempts {
            sqlx::query(
                r#"
                UPDATE outbound_deliveries
                SET status = 'dead_letter',
                    attempt_count = $1,
                    last_error = $2,
                    payload_encrypted = NULL
                WHERE id = $3 AND organization_id = $4
                "#,
            )
            .bind(next_attempts)
            .bind(&err_msg)
            .bind(row.id)
            .bind(row.organization_id)
            .execute(db)
            .await?;
        } else {
            let backoff_secs = retry_backoff_seconds(next_attempts);
            sqlx::query(
                r#"
                UPDATE outbound_deliveries
                SET status = 'failed',
                    attempt_count = $1,
                    last_error = $2,
                    next_attempt_at = now() + ($3 * interval '1 second')
                WHERE id = $4 AND organization_id = $5
                "#,
            )
            .bind(next_attempts)
            .bind(&err_msg)
            .bind(backoff_secs)
            .bind(row.id)
            .bind(row.organization_id)
            .execute(db)
            .await?;
        }
    }

    Ok(())
}

/// Claims up to 20 due `outbound_deliveries` rows via `FOR UPDATE SKIP LOCKED`,
/// leases them briefly to avoid holding DB row locks across network I/O, and delivers them
/// through the configured `WebhookTransport` and `EmailTransport`.
/// Returns the number of claimed deliveries processed in this batch.
pub async fn process_due_deliveries(state: &AppState) -> AppResult<usize> {
    let mut tx = state.db.begin().await?;
    let claimed = sqlx::query_as::<_, ClaimedDeliveryRow>(
        r#"
        SELECT
            id, organization_id, channel_id, delivery_kind, event_type,
            payload, payload_encrypted, attempt_count, max_attempts
        FROM outbound_deliveries
        WHERE status IN ('pending', 'failed')
          AND next_attempt_at <= now()
        ORDER BY next_attempt_at ASC
        LIMIT 20
        FOR UPDATE SKIP LOCKED
        "#,
    )
    .fetch_all(&mut *tx)
    .await?;

    if claimed.is_empty() {
        tx.commit().await?;
        return Ok(0);
    }

    // Short visibility lease while network calls execute outside the SQL transaction.
    let ids: Vec<Uuid> = claimed.iter().map(|r| r.id).collect();
    sqlx::query(
        r#"
        UPDATE outbound_deliveries
        SET next_attempt_at = now() + interval '60 seconds'
        WHERE id = ANY($1)
        "#,
    )
    .bind(&ids)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let count = claimed.len();
    for row in claimed {
        match row.delivery_kind.as_str() {
            "webhook" => {
                if let Err(err) = attempt_webhook_delivery(
                    &state.db,
                    &state.session_secret,
                    state.allow_insecure_webhooks,
                    state.webhook_transport.as_ref(),
                    WebhookAttemptInput {
                        delivery_id: row.id,
                        organization_id: row.organization_id,
                        channel_id: row.channel_id,
                        event_type: &row.event_type,
                        payload: row.payload.as_ref(),
                        current_attempt_count: row.attempt_count,
                        max_attempts: row.max_attempts,
                    },
                )
                .await
                {
                    tracing::error!(delivery_id = %row.id, error = %err, "webhook delivery processing error");
                }
            }
            "smtp_email" => {
                if let Err(err) = attempt_smtp_delivery(
                    &state.db,
                    &state.session_secret,
                    state.email_transport.as_deref(),
                    &row,
                )
                .await
                {
                    tracing::error!(delivery_id = %row.id, error = %err, "SMTP delivery processing error");
                }
            }
            other => {
                tracing::warn!(delivery_id = %row.id, kind = %other, "unknown delivery_kind in outbox");
            }
        }
    }

    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_discord_slack_and_generic_payloads_and_hmac() {
        let delivery_id = Uuid::new_v4();
        let org_id = Uuid::new_v4();
        let board_id = Uuid::new_v4();
        let now = Utc::now();
        let payload = json!({
            "board_id": board_id,
            "item_title": "Fix Steam Deck leaf culling",
            "actor_display_name": "Maya Lin",
            "action_path": format!("/?board={board_id}&item=123"),
            "plaintext_token": "should-never-leak"
        });

        let discord = format_provider_payload(FormatPayloadInput {
            provider: "discord",
            delivery_id,
            organization_id: org_id,
            board_id: Some(board_id),
            event_type: "item.assigned",
            payload: &payload,
            public_base_url: "https://ashlar.example.com",
            timestamp: now,
        });
        assert_eq!(discord["username"], "Ashlar");
        assert_eq!(discord["embeds"][0]["color"], DISCORD_BRASS_COLOR);
        assert_eq!(
            discord["embeds"][0]["url"],
            format!("https://ashlar.example.com/?board={board_id}&item=123")
        );

        let slack = format_provider_payload(FormatPayloadInput {
            provider: "slack",
            delivery_id,
            organization_id: org_id,
            board_id: Some(board_id),
            event_type: "item.assigned",
            payload: &payload,
            public_base_url: "https://ashlar.example.com",
            timestamp: now,
        });
        assert!(slack["blocks"].as_array().unwrap().len() == 3);
        assert!(slack["text"]
            .as_str()
            .unwrap()
            .contains("Fix Steam Deck leaf culling"));

        let generic = format_provider_payload(FormatPayloadInput {
            provider: "generic",
            delivery_id,
            organization_id: org_id,
            board_id: Some(board_id),
            event_type: "item.assigned",
            payload: &payload,
            public_base_url: "https://ashlar.example.com",
            timestamp: now,
        });
        assert!(generic["data"].get("plaintext_token").is_none());
        let body = serde_json::to_vec(&generic).unwrap();
        let sig = sign_generic_payload("test-secret", &body);
        assert!(sig.starts_with("sha256="));
        assert_eq!(sig.len(), 7 + 64);
        assert_eq!(sig, sign_generic_payload("test-secret", &body));
    }

    #[test]
    fn truncates_long_titles_to_slack_and_discord_limits() {
        let long_title = "A".repeat(300);
        let payload = json!({
            "item_title": long_title,
            "actor_display_name": "Maya Lin",
            "action_path": "/"
        });
        let now = Utc::now();

        let slack = format_provider_payload(FormatPayloadInput {
            provider: "slack",
            delivery_id: Uuid::new_v4(),
            organization_id: Uuid::new_v4(),
            board_id: None,
            event_type: "item.assigned",
            payload: &payload,
            public_base_url: "https://ashlar.example.com",
            timestamp: now,
        });
        let slack_header = slack["blocks"][0]["text"]["text"].as_str().unwrap();
        assert!(slack_header.chars().count() <= SLACK_MAX_HEADER_CHARS);
        assert!(slack_header.ends_with('…'));

        let discord = format_provider_payload(FormatPayloadInput {
            provider: "discord",
            delivery_id: Uuid::new_v4(),
            organization_id: Uuid::new_v4(),
            board_id: None,
            event_type: "item.assigned",
            payload: &payload,
            public_base_url: "https://ashlar.example.com",
            timestamp: now,
        });
        let discord_title = discord["embeds"][0]["title"].as_str().unwrap();
        assert!(discord_title.chars().count() <= DISCORD_MAX_TITLE_CHARS);
        assert!(discord_title.ends_with('…'));
    }
}
