use std::collections::{HashMap, HashSet};

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, ensure_board_manage_access, AuthUser},
    communication::{
        load_board_accessible_user_ids_tx, record_communication_revision_tx,
        resolve_authorized_mention_recipients_tx, truncate_preview, RevisionInsert,
    },
    error::{AppError, AppResult},
    events::emit_org_event_tx,
    models::{
        deserialize_double_option, AttachmentRecord, BoardMessageRow, BoardMessageThread,
        BoardMessageWithAttachments, Item,
    },
    notifications::{handle_assignment_transition_tx, AssignmentTransition, NotificationEvent},
    routes::item_types::validate_board_item_type_tx,
    AppState,
};

pub const MAX_BOARD_MESSAGE_BODY_CHARS: usize = 4000;
pub const MAX_BOARD_MESSAGE_TITLE_CHARS: usize = 200;
const MAX_REASON_CHARS: usize = 500;
const VALID_PRIORITIES: &[&str] = &["low", "medium", "high", "critical"];

#[derive(Deserialize)]
pub struct CreateBoardMessageRequest {
    pub parent_message_id: Option<Uuid>,
    pub title: Option<String>,
    pub body: String,
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default)]
    pub mentioned_user_ids: Vec<Uuid>,
    #[serde(default)]
    pub mentioned_team_ids: Vec<Uuid>,
}

#[derive(Deserialize)]
pub struct UpdateBoardMessageRequest {
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub title: Option<Option<String>>,
    pub body: Option<String>,
    pub is_pinned: Option<bool>,
}

#[derive(Deserialize, Default)]
pub struct DeleteBoardMessageRequest {
    pub reason: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct PromoteBoardMessageRequest {
    pub item_type: Option<String>,
    pub column_id: Option<Uuid>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub priority: Option<String>,
    pub assignee_user_id: Option<Uuid>,
    pub assignee_team_id: Option<Uuid>,
}

#[derive(Serialize)]
pub struct PromoteBoardMessageResponse {
    pub message: BoardMessageRow,
    pub item: Item,
}

#[derive(FromRow)]
struct MessageLockRow {
    id: Uuid,
    board_id: Uuid,
    parent_message_id: Option<Uuid>,
    author_id: Option<Uuid>,
    title: Option<String>,
    body: String,
    is_pinned: bool,
    promoted_item_id: Option<Uuid>,
    edited_at: Option<DateTime<Utc>>,
    deleted_at: Option<DateTime<Utc>>,
    deleted_by: Option<Uuid>,
    created_at: DateTime<Utc>,
}

fn clean_optional_title(raw: Option<String>) -> AppResult<Option<String>> {
    let cleaned = raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Some(ref t) = cleaned {
        if t.chars().count() > MAX_BOARD_MESSAGE_TITLE_CHARS {
            return Err(AppError::BadRequest(format!(
                "message title must be at most {MAX_BOARD_MESSAGE_TITLE_CHARS} characters"
            )));
        }
    }
    Ok(cleaned)
}

fn validate_message_body(raw: &str) -> AppResult<String> {
    let body = raw.trim().to_string();
    if body.is_empty() {
        return Err(AppError::BadRequest("message body is required".to_string()));
    }
    if body.chars().count() > MAX_BOARD_MESSAGE_BODY_CHARS {
        return Err(AppError::BadRequest(format!(
            "message body must be at most {MAX_BOARD_MESSAGE_BODY_CHARS} characters"
        )));
    }
    Ok(body)
}

pub async fn list_board_messages(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
) -> AppResult<Json<Vec<BoardMessageThread>>> {
    ensure_board_access(&state.db, &auth, board_id).await?;

    let rows = sqlx::query_as::<_, BoardMessageRow>(
        r#"
        SELECT
            m.id,
            m.organization_id,
            m.board_id,
            m.parent_message_id,
            m.author_id,
            u.display_name AS author_display_name,
            u.email AS author_email,
            CASE WHEN m.deleted_at IS NOT NULL THEN NULL ELSE m.title END AS title,
            CASE WHEN m.deleted_at IS NOT NULL THEN '' ELSE m.body END AS body,
            CASE WHEN m.deleted_at IS NOT NULL THEN false ELSE m.is_pinned END AS is_pinned,
            m.promoted_item_id,
            m.edited_at,
            m.deleted_at,
            m.deleted_by,
            (m.deleted_at IS NOT NULL) AS is_deleted,
            m.created_at
        FROM board_messages m
        LEFT JOIN users u ON u.id = m.author_id
        WHERE m.board_id = $1 AND m.organization_id = $2
        ORDER BY m.is_pinned DESC, m.created_at DESC
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    let attachments = sqlx::query_as::<_, AttachmentRecord>(
        r#"
        SELECT
            a.id,
            a.organization_id,
            a.board_id,
            a.item_id,
            a.board_message_id,
            a.uploaded_by,
            u.display_name AS uploaded_by_display_name,
            a.original_filename,
            a.content_type,
            a.size_bytes,
            a.sha256,
            a.deleted_at,
            a.deleted_by,
            a.created_at
        FROM attachments a
        LEFT JOIN users u ON u.id = a.uploaded_by
        WHERE a.board_id = $1
          AND a.organization_id = $2
          AND a.board_message_id IS NOT NULL
          AND a.deleted_at IS NULL
        ORDER BY a.created_at ASC
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    let mut attachments_by_msg: HashMap<Uuid, Vec<AttachmentRecord>> = HashMap::new();
    for att in attachments {
        if let Some(mid) = att.board_message_id {
            attachments_by_msg.entry(mid).or_default().push(att);
        }
    }

    let mut top_level: Vec<BoardMessageRow> = Vec::new();
    let mut replies_by_parent: HashMap<Uuid, Vec<BoardMessageRow>> = HashMap::new();

    for row in rows {
        if let Some(parent_id) = row.parent_message_id {
            replies_by_parent.entry(parent_id).or_default().push(row);
        } else {
            top_level.push(row);
        }
    }

    // Top-level messages: pinned first, then newest.
    top_level.sort_by(|a, b| {
        b.is_pinned
            .cmp(&a.is_pinned)
            .then_with(|| b.created_at.cmp(&a.created_at))
    });

    let threads = top_level
        .into_iter()
        .map(|msg| {
            let msg_attachments = if msg.is_deleted {
                Vec::new()
            } else {
                attachments_by_msg.remove(&msg.id).unwrap_or_default()
            };
            let mut reply_rows = replies_by_parent.remove(&msg.id).unwrap_or_default();
            // Replies ordered chronologically (oldest first).
            reply_rows.sort_by_key(|a| a.created_at);
            let replies = reply_rows
                .into_iter()
                .map(|r| {
                    let r_att = if r.is_deleted {
                        Vec::new()
                    } else {
                        attachments_by_msg.remove(&r.id).unwrap_or_default()
                    };
                    BoardMessageWithAttachments {
                        message: r,
                        attachments: r_att,
                    }
                })
                .collect();

            BoardMessageThread {
                message: msg,
                attachments: msg_attachments,
                replies,
            }
        })
        .collect();

    Ok(Json(threads))
}

pub async fn create_board_message(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Json(payload): Json<CreateBoardMessageRequest>,
) -> AppResult<(StatusCode, Json<BoardMessageRow>)> {
    let body = validate_message_body(&payload.body)?;
    let title = clean_optional_title(payload.title)?;

    let mut tx = state.db.begin().await?;
    ensure_board_access(&mut *tx, &auth, board_id).await?;

    let board_name: String =
        sqlx::query_scalar("SELECT name FROM boards WHERE id = $1 AND organization_id = $2")
            .bind(board_id)
            .bind(auth.organization_id)
            .fetch_one(&mut *tx)
            .await?;

    let mut parent_author_id: Option<Uuid> = None;

    if let Some(parent_id) = payload.parent_message_id {
        if payload.is_pinned {
            return Err(AppError::BadRequest("replies cannot be pinned".to_string()));
        }

        #[derive(FromRow)]
        struct ParentMessageCheckRow {
            parent_message_id: Option<Uuid>,
            author_id: Option<Uuid>,
            deleted_at: Option<DateTime<Utc>>,
        }

        let parent_row = sqlx::query_as::<_, ParentMessageCheckRow>(
            r#"
            SELECT parent_message_id, author_id, deleted_at
            FROM board_messages
            WHERE id = $1 AND board_id = $2 AND organization_id = $3
            "#,
        )
        .bind(parent_id)
        .bind(board_id)
        .bind(auth.organization_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| {
            AppError::BadRequest("parent_message_id does not belong to this board".to_string())
        })?;

        if parent_row.parent_message_id.is_some() {
            return Err(AppError::BadRequest(
                "only single-level replies are supported; reply to the top-level message"
                    .to_string(),
            ));
        }
        if parent_row.deleted_at.is_some() {
            return Err(AppError::Conflict(
                "cannot reply to a deleted message".to_string(),
            ));
        }
        parent_author_id = parent_row.author_id;
    }

    if payload.is_pinned {
        ensure_board_manage_access(&mut *tx, &auth, board_id).await?;
    }

    let message_id = Uuid::new_v4();
    let created_at = sqlx::query_scalar::<_, DateTime<Utc>>(
        r#"
        INSERT INTO board_messages (
            id, organization_id, board_id, parent_message_id, author_id,
            title, body, is_pinned
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING created_at
        "#,
    )
    .bind(message_id)
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(payload.parent_message_id)
    .bind(auth.user_id)
    .bind(&title)
    .bind(&body)
    .bind(payload.is_pinned)
    .fetch_one(&mut *tx)
    .await?;

    let create_reason = title.as_ref().map(|t| format!("title: {t}"));
    record_communication_revision_tx(
        &mut tx,
        RevisionInsert {
            organization_id: auth.organization_id,
            board_id,
            entity_type: "board_message",
            entity_id: message_id,
            item_id: None,
            action: "created",
            actor_user_id: Some(auth.user_id),
            previous_body: None,
            new_body: Some(&body),
            reason: create_reason.as_deref(),
        },
    )
    .await?;

    let event_payload = json!({
        "board_id": board_id,
        "board_name": board_name,
        "board_message_id": message_id,
        "parent_message_id": payload.parent_message_id,
        "title": title,
        "actor_display_name": auth.display_name,
        "action_path": format!("/?board={board_id}&discussion={message_id}"),
    });

    emit_org_event_tx(
        &mut tx,
        auth.organization_id,
        "board.message_posted",
        Some(auth.user_id),
        None,
        None,
        event_payload.clone(),
        Some(&state.public_base_url),
    )
    .await?;

    let preview = truncate_preview(&body, 140);
    let mut notified_users = HashSet::new();
    notified_users.insert(auth.user_id);

    // 1. Notify authorized @mentioned users / team members.
    let mentioned_recipients = resolve_authorized_mention_recipients_tx(
        &mut tx,
        auth.organization_id,
        board_id,
        &payload.mentioned_user_ids,
        &payload.mentioned_team_ids,
    )
    .await?;

    let mut actual_mentioned = Vec::new();
    for recipient in mentioned_recipients {
        if !notified_users.insert(recipient) {
            continue;
        }
        actual_mentioned.push(recipient);
        let notif = NotificationEvent {
            organization_id: auth.organization_id,
            recipient_user_id: recipient,
            event_type: "item.mentioned".to_string(),
            item_id: None,
            team_id: None,
            title: format!("{} mentioned you in {}", auth.display_name, board_name),
            body: Some(format!("{}: {}", auth.display_name, preview)),
            payload: event_payload.clone(),
            dedupe_unread_by_item_team: false,
        };
        state
            .notification_sink
            .dispatch_in_tx(&mut tx, &notif)
            .await?;
    }

    if !actual_mentioned.is_empty() {
        emit_org_event_tx(
            &mut tx,
            auth.organization_id,
            "item.mentioned",
            Some(auth.user_id),
            None,
            None,
            json!({
                "board_id": board_id,
                "board_name": board_name,
                "board_message_id": message_id,
                "actor_display_name": auth.display_name,
                "mentioned_user_ids": actual_mentioned,
                "action_path": format!("/?board={board_id}&discussion={message_id}"),
            }),
            Some(&state.public_base_url),
        )
        .await?;
    }

    // 2. Emit calm `board.message_posted` notifications strictly to board-authorized users.
    let accessible_users =
        load_board_accessible_user_ids_tx(&mut tx, auth.organization_id, board_id).await?;

    let recipients: Vec<Uuid> = if payload.parent_message_id.is_some() {
        parent_author_id.into_iter().collect()
    } else {
        accessible_users.iter().copied().collect()
    };

    let notif_title = match &title {
        Some(t) => format!("New note on {}: {}", board_name, t),
        None if payload.parent_message_id.is_some() => {
            format!("New reply in {} discussion", board_name)
        }
        None => format!("New note on {}", board_name),
    };

    for recipient in recipients {
        if !accessible_users.contains(&recipient) || !notified_users.insert(recipient) {
            continue;
        }
        let notif = NotificationEvent {
            organization_id: auth.organization_id,
            recipient_user_id: recipient,
            event_type: "board.message_posted".to_string(),
            item_id: None,
            team_id: None,
            title: notif_title.clone(),
            body: Some(format!("{}: {}", auth.display_name, preview)),
            payload: event_payload.clone(),
            dedupe_unread_by_item_team: false,
        };
        state
            .notification_sink
            .dispatch_in_tx(&mut tx, &notif)
            .await?;
    }

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(BoardMessageRow {
            id: message_id,
            organization_id: auth.organization_id,
            board_id,
            parent_message_id: payload.parent_message_id,
            author_id: Some(auth.user_id),
            author_display_name: Some(auth.display_name),
            author_email: Some(auth.email),
            title,
            body,
            is_pinned: payload.is_pinned,
            promoted_item_id: None,
            edited_at: None,
            deleted_at: None,
            deleted_by: None,
            is_deleted: false,
            created_at,
        }),
    ))
}

pub async fn update_board_message(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(message_id): Path<Uuid>,
    Json(payload): Json<UpdateBoardMessageRequest>,
) -> AppResult<Json<BoardMessageRow>> {
    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, MessageLockRow>(
        r#"
        SELECT
            id, board_id, parent_message_id, author_id, title, body,
            is_pinned, promoted_item_id, edited_at, deleted_at, deleted_by, created_at
        FROM board_messages
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(message_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("board message not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, existing.board_id)
        .await
        .map_err(|_| AppError::NotFound("board message not found".to_string()))?;

    if existing.deleted_at.is_some() {
        return Err(AppError::Conflict(
            "cannot modify a deleted board message".to_string(),
        ));
    }

    let editing_content = payload.body.is_some() || payload.title.is_some();
    if editing_content && existing.author_id != Some(auth.user_id) {
        return Err(AppError::Forbidden(
            "only the original author can edit this message".to_string(),
        ));
    }

    let next_body = match payload.body {
        Some(raw) => validate_message_body(&raw)?,
        None => existing.body.clone(),
    };

    let next_title = match payload.title {
        Some(opt) => clean_optional_title(opt)?,
        None => existing.title.clone(),
    };

    let next_pinned = match payload.is_pinned {
        Some(pin) => {
            if existing.parent_message_id.is_some() && pin {
                return Err(AppError::BadRequest("replies cannot be pinned".to_string()));
            }
            ensure_board_manage_access(&mut *tx, &auth, existing.board_id).await?;
            pin
        }
        None => existing.is_pinned,
    };

    let body_changed =
        editing_content && (next_body != existing.body || next_title != existing.title);

    let next_edited_at = if body_changed {
        sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
            r#"
            UPDATE board_messages
            SET title = $1, body = $2, is_pinned = $3, edited_at = now()
            WHERE id = $4 AND organization_id = $5
            RETURNING edited_at
            "#,
        )
        .bind(&next_title)
        .bind(&next_body)
        .bind(next_pinned)
        .bind(message_id)
        .bind(auth.organization_id)
        .fetch_one(&mut *tx)
        .await?
    } else {
        sqlx::query(
            r#"
            UPDATE board_messages
            SET is_pinned = $1
            WHERE id = $2 AND organization_id = $3
            "#,
        )
        .bind(next_pinned)
        .bind(message_id)
        .bind(auth.organization_id)
        .execute(&mut *tx)
        .await?;
        existing.edited_at
    };

    if body_changed {
        let title_change_reason = if next_title != existing.title {
            match (&existing.title, &next_title) {
                (Some(old_t), Some(new_t)) => {
                    Some(format!("title changed: \"{old_t}\" -> \"{new_t}\""))
                }
                (Some(old_t), None) => Some(format!("title cleared: \"{old_t}\"")),
                (None, Some(new_t)) => Some(format!("title set: \"{new_t}\"")),
                (None, None) => None,
            }
        } else {
            None
        };
        record_communication_revision_tx(
            &mut tx,
            RevisionInsert {
                organization_id: auth.organization_id,
                board_id: existing.board_id,
                entity_type: "board_message",
                entity_id: existing.id,
                item_id: None,
                action: "edited",
                actor_user_id: Some(auth.user_id),
                previous_body: Some(&existing.body),
                new_body: Some(&next_body),
                reason: title_change_reason.as_deref(),
            },
        )
        .await?;
    }

    let author_info: Option<(String, String)> = match existing.author_id {
        Some(aid) => {
            sqlx::query_as("SELECT display_name, email FROM users WHERE id = $1")
                .bind(aid)
                .fetch_optional(&mut *tx)
                .await?
        }
        None => None,
    };

    tx.commit().await?;

    Ok(Json(BoardMessageRow {
        id: existing.id,
        organization_id: auth.organization_id,
        board_id: existing.board_id,
        parent_message_id: existing.parent_message_id,
        author_id: existing.author_id,
        author_display_name: author_info.as_ref().map(|(n, _)| n.clone()),
        author_email: author_info.map(|(_, e)| e),
        title: next_title,
        body: next_body,
        is_pinned: next_pinned,
        promoted_item_id: existing.promoted_item_id,
        edited_at: next_edited_at,
        deleted_at: existing.deleted_at,
        deleted_by: existing.deleted_by,
        is_deleted: false,
        created_at: existing.created_at,
    }))
}

pub async fn delete_board_message(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(message_id): Path<Uuid>,
    payload: Option<Json<DeleteBoardMessageRequest>>,
) -> AppResult<StatusCode> {
    let reason = payload
        .and_then(|Json(p)| p.reason)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if let Some(ref r) = reason {
        if r.chars().count() > MAX_REASON_CHARS {
            return Err(AppError::BadRequest(format!(
                "reason must be at most {MAX_REASON_CHARS} characters"
            )));
        }
    }

    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, MessageLockRow>(
        r#"
        SELECT
            id, board_id, parent_message_id, author_id, title, body,
            is_pinned, promoted_item_id, edited_at, deleted_at, deleted_by, created_at
        FROM board_messages
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(message_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("board message not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, existing.board_id)
        .await
        .map_err(|_| AppError::NotFound("board message not found".to_string()))?;

    let is_author = existing.author_id == Some(auth.user_id);
    if !is_author {
        ensure_board_manage_access(&mut *tx, &auth, existing.board_id)
            .await
            .map_err(|_| {
                AppError::Forbidden(
                    "only the message author or a board manager/admin can delete this message"
                        .to_string(),
                )
            })?;
    }

    if existing.deleted_at.is_some() {
        tx.commit().await?;
        return Ok(StatusCode::NO_CONTENT);
    }

    sqlx::query(
        r#"
        UPDATE board_messages
        SET deleted_at = now(), deleted_by = $1, is_pinned = false
        WHERE id = $2 AND organization_id = $3
        "#,
    )
    .bind(auth.user_id)
    .bind(message_id)
    .bind(auth.organization_id)
    .execute(&mut *tx)
    .await?;

    // Audit-safe soft-delete any active attachments on this message.
    sqlx::query(
        r#"
        UPDATE attachments
        SET deleted_at = now(), deleted_by = $1
        WHERE board_message_id = $2 AND organization_id = $3 AND deleted_at IS NULL
        "#,
    )
    .bind(auth.user_id)
    .bind(message_id)
    .bind(auth.organization_id)
    .execute(&mut *tx)
    .await?;

    let delete_reason = match (&reason, &existing.title) {
        (Some(r), Some(t)) => Some(format!("{r} (title: {t})")),
        (Some(r), None) => Some(r.clone()),
        (None, Some(t)) => Some(format!("title: {t}")),
        (None, None) => None,
    };

    record_communication_revision_tx(
        &mut tx,
        RevisionInsert {
            organization_id: auth.organization_id,
            board_id: existing.board_id,
            entity_type: "board_message",
            entity_id: existing.id,
            item_id: None,
            action: "deleted",
            actor_user_id: Some(auth.user_id),
            previous_body: Some(&existing.body),
            new_body: None,
            reason: delete_reason.as_deref(),
        },
    )
    .await?;

    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn promote_board_message(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(message_id): Path<Uuid>,
    payload: Option<Json<PromoteBoardMessageRequest>>,
) -> AppResult<(StatusCode, Json<PromoteBoardMessageResponse>)> {
    let payload = payload.map(|Json(p)| p).unwrap_or_default();

    let priority = payload.priority.as_deref().unwrap_or("medium");
    if !VALID_PRIORITIES.contains(&priority) {
        return Err(AppError::BadRequest(format!(
            "invalid priority: must be one of {}",
            VALID_PRIORITIES.join(", ")
        )));
    }

    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, MessageLockRow>(
        r#"
        SELECT
            id, board_id, parent_message_id, author_id, title, body,
            is_pinned, promoted_item_id, edited_at, deleted_at, deleted_by, created_at
        FROM board_messages
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(message_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("board message not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, existing.board_id)
        .await
        .map_err(|_| AppError::NotFound("board message not found".to_string()))?;

    if existing.deleted_at.is_some() {
        return Err(AppError::Conflict(
            "cannot promote a deleted board message".to_string(),
        ));
    }
    if existing.promoted_item_id.is_some() {
        return Err(AppError::Conflict(
            "board message has already been promoted to a card".to_string(),
        ));
    }

    let item_type = match payload
        .item_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(explicit) => {
            validate_board_item_type_tx(&mut tx, auth.organization_id, existing.board_id, explicit)
                .await?;
            explicit.to_string()
        }
        None => {
            let board_default: Option<String> = sqlx::query_scalar(
                "SELECT default_item_type FROM boards WHERE id = $1 AND organization_id = $2",
            )
            .bind(existing.board_id)
            .bind(auth.organization_id)
            .fetch_one(&mut *tx)
            .await?;

            let valid_default = match board_default {
                Some(def)
                    if validate_board_item_type_tx(
                        &mut tx,
                        auth.organization_id,
                        existing.board_id,
                        &def,
                    )
                    .await
                    .is_ok() =>
                {
                    Some(def)
                }
                _ => None,
            };

            if let Some(def) = valid_default {
                def
            } else {
                let first_allowed: Option<String> = sqlx::query_scalar(
                    r#"
                    SELECT oit.slug
                    FROM board_item_types bit
                    INNER JOIN organization_item_types oit
                        ON oit.organization_id = bit.organization_id
                       AND oit.slug = bit.item_type_slug
                    WHERE bit.board_id = $1 AND bit.organization_id = $2
                    ORDER BY oit.position ASC, oit.slug ASC
                    LIMIT 1
                    "#,
                )
                .bind(existing.board_id)
                .bind(auth.organization_id)
                .fetch_optional(&mut *tx)
                .await?;
                first_allowed.unwrap_or_else(|| "task".to_string())
            }
        }
    };

    let (column_id, col_is_done): (Uuid, bool) = match payload.column_id {
        Some(col_id) => sqlx::query_as(
            r#"
            SELECT id, is_done_column
            FROM columns
            WHERE id = $1 AND board_id = $2 AND organization_id = $3
            "#,
        )
        .bind(col_id)
        .bind(existing.board_id)
        .bind(auth.organization_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::BadRequest("column does not belong to this board".to_string()))?,
        None => sqlx::query_as(
            r#"
            SELECT id, is_done_column
            FROM columns
            WHERE board_id = $1 AND organization_id = $2
            ORDER BY position ASC
            LIMIT 1
            "#,
        )
        .bind(existing.board_id)
        .bind(auth.organization_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::BadRequest("board has no columns".to_string()))?,
    };

    if let Some(assignee_user_id) = payload.assignee_user_id {
        let user_ok: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM organization_members WHERE organization_id = $1 AND user_id = $2)",
        )
        .bind(auth.organization_id)
        .bind(assignee_user_id)
        .fetch_one(&mut *tx)
        .await?;
        if !user_ok {
            return Err(AppError::BadRequest(
                "assignee_user_id does not belong to this organization".to_string(),
            ));
        }

        let accessible_users =
            load_board_accessible_user_ids_tx(&mut tx, auth.organization_id, existing.board_id)
                .await?;
        if !accessible_users.contains(&assignee_user_id) {
            return Err(AppError::BadRequest(
                "assignee_user_id does not have access to this board".to_string(),
            ));
        }
    }

    if let Some(assignee_team_id) = payload.assignee_team_id {
        let team_ok: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM teams WHERE id = $1 AND organization_id = $2)",
        )
        .bind(assignee_team_id)
        .bind(auth.organization_id)
        .fetch_one(&mut *tx)
        .await?;
        if !team_ok {
            return Err(AppError::BadRequest(
                "assignee_team_id does not belong to this organization".to_string(),
            ));
        }
    }

    let derived_title = payload
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| existing.title.clone())
        .unwrap_or_else(|| {
            let first_line = existing
                .body
                .lines()
                .next()
                .unwrap_or(&existing.body)
                .trim();
            truncate_preview(first_line, 120)
        });

    let derived_description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| existing.body.clone());

    let next_position: i32 = sqlx::query_scalar(
        r#"
        SELECT COALESCE(MAX(position), -1) + 1
        FROM items
        WHERE column_id = $1 AND organization_id = $2
        "#,
    )
    .bind(column_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    let item = sqlx::query_as::<_, Item>(
        r#"
        INSERT INTO items (
            id, organization_id, board_id, column_id, assignee_user_id, assignee_team_id,
            item_type, title, description, priority, custom_fields, position, created_by, completed_at
        )
        VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13,
            CASE WHEN $14 THEN now() ELSE NULL END
        )
        RETURNING
            id, organization_id, board_id, column_id, sprint_id, parent_item_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, story_points,
            deal_value_cents, deal_contact, due_date, color, custom_fields, position, feedback_count,
            created_by, completed_at, archived_at, created_at, updated_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(auth.organization_id)
    .bind(existing.board_id)
    .bind(column_id)
    .bind(payload.assignee_user_id)
    .bind(payload.assignee_team_id)
    .bind(&item_type)
    .bind(&derived_title)
    .bind(&derived_description)
    .bind(priority)
    .bind(Value::Object(serde_json::Map::new()))
    .bind(next_position)
    .bind(auth.user_id)
    .bind(col_is_done)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        r#"
        UPDATE board_messages
        SET promoted_item_id = $1
        WHERE id = $2 AND organization_id = $3
        "#,
    )
    .bind(item.id)
    .bind(existing.id)
    .bind(auth.organization_id)
    .execute(&mut *tx)
    .await?;

    handle_assignment_transition_tx(
        &mut tx,
        state.notification_sink.as_ref(),
        AssignmentTransition {
            organization_id: auth.organization_id,
            board_id: item.board_id,
            item_id: item.id,
            item_title: &item.title,
            actor_user_id: auth.user_id,
            actor_display_name: &auth.display_name,
            prev_team_id: None,
            prev_user_id: None,
            next_team_id: item.assignee_team_id,
            next_user_id: item.assignee_user_id,
            outbound_public_base_url: Some(&state.public_base_url),
        },
    )
    .await?;

    let author_info: Option<(String, String)> = match existing.author_id {
        Some(aid) => {
            sqlx::query_as("SELECT display_name, email FROM users WHERE id = $1")
                .bind(aid)
                .fetch_optional(&mut *tx)
                .await?
        }
        None => None,
    };

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(PromoteBoardMessageResponse {
            message: BoardMessageRow {
                id: existing.id,
                organization_id: auth.organization_id,
                board_id: existing.board_id,
                parent_message_id: existing.parent_message_id,
                author_id: existing.author_id,
                author_display_name: author_info.as_ref().map(|(n, _)| n.clone()),
                author_email: author_info.map(|(_, e)| e),
                title: existing.title,
                body: existing.body,
                is_pinned: existing.is_pinned,
                promoted_item_id: Some(item.id),
                edited_at: existing.edited_at,
                deleted_at: existing.deleted_at,
                deleted_by: existing.deleted_by,
                is_deleted: false,
                created_at: existing.created_at,
            },
            item,
        }),
    ))
}
