use std::collections::HashSet;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, ensure_board_manage_access, AuthUser},
    communication::{
        ensure_item_watcher_tx, load_board_accessible_user_ids_tx,
        record_communication_revision_tx, resolve_authorized_mention_recipients_tx,
        truncate_preview, RevisionInsert,
    },
    error::{AppError, AppResult},
    events::emit_org_event_tx,
    models::{AttachmentRecord, CommunicationRevision, ItemComment, ItemWatcher},
    notifications::NotificationEvent,
    AppState,
};

pub const MAX_COMMENT_BODY_CHARS: usize = 4000;
const MAX_REASON_CHARS: usize = 500;

#[derive(Deserialize)]
pub struct CreateCommentRequest {
    pub body: String,
    #[serde(default)]
    pub mentioned_user_ids: Vec<Uuid>,
    #[serde(default)]
    pub mentioned_team_ids: Vec<Uuid>,
}

#[derive(Deserialize)]
pub struct UpdateCommentRequest {
    pub body: String,
}

#[derive(Deserialize, Default)]
pub struct DeleteCommentRequest {
    pub reason: Option<String>,
}

#[derive(Serialize)]
pub struct ItemWatchersResponse {
    pub item_id: Uuid,
    pub is_watching: bool,
    pub watchers: Vec<ItemWatcher>,
}

#[derive(Deserialize)]
pub struct CommunicationAuditQuery {
    pub entity_type: Option<String>,
    pub entity_id: Option<Uuid>,
    pub actor_user_id: Option<Uuid>,
    pub after_seq: Option<i64>,
    pub before_seq: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Serialize)]
pub struct CommunicationAuditResponse {
    pub board_id: Uuid,
    pub revisions: Vec<CommunicationRevision>,
    pub deleted_attachments: Vec<AttachmentRecord>,
    pub next_after_seq: i64,
}

#[derive(FromRow)]
struct ItemForCommentRow {
    id: Uuid,
    board_id: Uuid,
    title: String,
    assignee_user_id: Option<Uuid>,
    assignee_team_id: Option<Uuid>,
}

#[derive(FromRow)]
struct CommentLockRow {
    id: Uuid,
    item_id: Uuid,
    board_id: Uuid,
    author_id: Option<Uuid>,
    body: String,
    deleted_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

pub async fn list_item_comments(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
) -> AppResult<Json<Vec<ItemComment>>> {
    let board_id: Option<Uuid> =
        sqlx::query_scalar("SELECT board_id FROM items WHERE id = $1 AND organization_id = $2")
            .bind(item_id)
            .bind(auth.organization_id)
            .fetch_optional(&state.db)
            .await?;

    let board_id = board_id.ok_or_else(|| AppError::NotFound("item not found".to_string()))?;
    ensure_board_access(&state.db, &auth, board_id)
        .await
        .map_err(|_| AppError::NotFound("item not found".to_string()))?;

    let comments = sqlx::query_as::<_, ItemComment>(
        r#"
        SELECT
            c.id,
            c.organization_id,
            c.item_id,
            c.author_id,
            u.display_name AS author_display_name,
            u.email AS author_email,
            CASE WHEN c.deleted_at IS NOT NULL THEN '' ELSE c.body END AS body,
            c.edited_at,
            c.deleted_at,
            c.deleted_by,
            (c.deleted_at IS NOT NULL) AS is_deleted,
            c.created_at
        FROM item_comments c
        LEFT JOIN users u ON u.id = c.author_id
        WHERE c.item_id = $1 AND c.organization_id = $2
        ORDER BY c.created_at ASC
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(comments))
}

pub async fn create_item_comment(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
    Json(payload): Json<CreateCommentRequest>,
) -> AppResult<(StatusCode, Json<ItemComment>)> {
    let body = payload.body.trim().to_string();
    if body.is_empty() {
        return Err(AppError::BadRequest("comment body is required".to_string()));
    }
    if body.chars().count() > MAX_COMMENT_BODY_CHARS {
        return Err(AppError::BadRequest(format!(
            "comment body must be at most {MAX_COMMENT_BODY_CHARS} characters"
        )));
    }

    let mut tx = state.db.begin().await?;

    let item = sqlx::query_as::<_, ItemForCommentRow>(
        r#"
        SELECT id, board_id, title, assignee_user_id, assignee_team_id
        FROM items
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("item not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, item.board_id)
        .await
        .map_err(|_| AppError::NotFound("item not found".to_string()))?;

    let comment_id = Uuid::new_v4();
    let created_at = sqlx::query_scalar::<_, DateTime<Utc>>(
        r#"
        INSERT INTO item_comments (id, organization_id, item_id, author_id, body)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING created_at
        "#,
    )
    .bind(comment_id)
    .bind(auth.organization_id)
    .bind(item.id)
    .bind(auth.user_id)
    .bind(&body)
    .fetch_one(&mut *tx)
    .await?;

    // Record immutable 'created' revision in the same transaction.
    record_communication_revision_tx(
        &mut tx,
        RevisionInsert {
            organization_id: auth.organization_id,
            board_id: item.board_id,
            entity_type: "item_comment",
            entity_id: comment_id,
            item_id: Some(item.id),
            action: "created",
            actor_user_id: Some(auth.user_id),
            previous_body: None,
            new_body: Some(&body),
            reason: None,
        },
    )
    .await?;

    // Auto-subscribe commenter as a watcher of this card.
    ensure_item_watcher_tx(&mut tx, auth.organization_id, item.id, auth.user_id).await?;

    let team_info: Option<(String, Option<Uuid>)> = match item.assignee_team_id {
        Some(tid) => {
            sqlx::query_as(
                "SELECT name, leader_user_id FROM teams WHERE id = $1 AND organization_id = $2",
            )
            .bind(tid)
            .bind(auth.organization_id)
            .fetch_optional(&mut *tx)
            .await?
        }
        None => None,
    };

    let team_name = team_info.as_ref().map(|(n, _)| n.clone());
    let team_leader_id = team_info.and_then(|(_, l)| l);

    let event_payload = json!({
        "board_id": item.board_id,
        "team_name": team_name,
        "item_title": item.title,
        "comment_id": comment_id,
        "actor_display_name": auth.display_name,
        "action_path": format!("/?board={}&item={}", item.board_id, item.id),
    });

    emit_org_event_tx(
        &mut tx,
        auth.organization_id,
        "item.comment_added",
        Some(auth.user_id),
        Some(item.id),
        item.assignee_team_id,
        event_payload.clone(),
        Some(&state.public_base_url),
    )
    .await?;

    let preview = truncate_preview(&body, 140);
    let mut notified_users = HashSet::new();
    notified_users.insert(auth.user_id);

    // 1. Notify explicitly @mentioned users (and members of @mentioned teams) verified against board access.
    let mentioned_recipients = resolve_authorized_mention_recipients_tx(
        &mut tx,
        auth.organization_id,
        item.board_id,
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
            item_id: Some(item.id),
            team_id: item.assignee_team_id,
            title: format!("{} mentioned you on {}", auth.display_name, item.title),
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
            Some(item.id),
            item.assignee_team_id,
            json!({
                "board_id": item.board_id,
                "item_title": item.title,
                "comment_id": comment_id,
                "actor_display_name": auth.display_name,
                "mentioned_user_ids": actual_mentioned,
                "action_path": format!("/?board={}&item={}", item.board_id, item.id),
            }),
            Some(&state.public_base_url),
        )
        .await?;
    }

    // 2. Notify remaining item_watchers + assignee / team leader, strictly filtered by board access.
    let accessible_users =
        load_board_accessible_user_ids_tx(&mut tx, auth.organization_id, item.board_id).await?;
    let watcher_ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM item_watchers WHERE item_id = $1 AND organization_id = $2",
    )
    .bind(item.id)
    .bind(auth.organization_id)
    .fetch_all(&mut *tx)
    .await?;

    let mut comment_recipients = watcher_ids;
    if let Some(assignee_or_leader) = item.assignee_user_id.or(team_leader_id) {
        comment_recipients.push(assignee_or_leader);
    }

    for recipient in comment_recipients {
        if !accessible_users.contains(&recipient) || !notified_users.insert(recipient) {
            continue;
        }
        let notif = NotificationEvent {
            organization_id: auth.organization_id,
            recipient_user_id: recipient,
            event_type: "item.comment_added".to_string(),
            item_id: Some(item.id),
            team_id: item.assignee_team_id,
            title: format!("New comment on {}", item.title),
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
        Json(ItemComment {
            id: comment_id,
            organization_id: auth.organization_id,
            item_id: item.id,
            author_id: Some(auth.user_id),
            author_display_name: Some(auth.display_name),
            author_email: Some(auth.email),
            body,
            edited_at: None,
            deleted_at: None,
            deleted_by: None,
            is_deleted: false,
            created_at,
        }),
    ))
}

pub async fn update_comment(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(comment_id): Path<Uuid>,
    Json(payload): Json<UpdateCommentRequest>,
) -> AppResult<Json<ItemComment>> {
    let next_body = payload.body.trim().to_string();
    if next_body.is_empty() {
        return Err(AppError::BadRequest("comment body is required".to_string()));
    }
    if next_body.chars().count() > MAX_COMMENT_BODY_CHARS {
        return Err(AppError::BadRequest(format!(
            "comment body must be at most {MAX_COMMENT_BODY_CHARS} characters"
        )));
    }

    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, CommentLockRow>(
        r#"
        SELECT
            c.id,
            c.item_id,
            i.board_id,
            c.author_id,
            c.body,
            c.deleted_at,
            c.created_at
        FROM item_comments c
        INNER JOIN items i
            ON i.id = c.item_id AND i.organization_id = c.organization_id
        WHERE c.id = $1 AND c.organization_id = $2
        FOR UPDATE OF c
        "#,
    )
    .bind(comment_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("comment not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, existing.board_id)
        .await
        .map_err(|_| AppError::NotFound("comment not found".to_string()))?;

    if existing.author_id != Some(auth.user_id) {
        return Err(AppError::Forbidden(
            "only the original comment author can edit this comment".to_string(),
        ));
    }

    if existing.deleted_at.is_some() {
        return Err(AppError::Conflict(
            "cannot edit a deleted comment".to_string(),
        ));
    }

    let edited_at = sqlx::query_scalar::<_, DateTime<Utc>>(
        r#"
        UPDATE item_comments
        SET body = $1, edited_at = now()
        WHERE id = $2 AND organization_id = $3
        RETURNING edited_at
        "#,
    )
    .bind(&next_body)
    .bind(comment_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    record_communication_revision_tx(
        &mut tx,
        RevisionInsert {
            organization_id: auth.organization_id,
            board_id: existing.board_id,
            entity_type: "item_comment",
            entity_id: existing.id,
            item_id: Some(existing.item_id),
            action: "edited",
            actor_user_id: Some(auth.user_id),
            previous_body: Some(&existing.body),
            new_body: Some(&next_body),
            reason: None,
        },
    )
    .await?;

    tx.commit().await?;

    Ok(Json(ItemComment {
        id: existing.id,
        organization_id: auth.organization_id,
        item_id: existing.item_id,
        author_id: existing.author_id,
        author_display_name: Some(auth.display_name),
        author_email: Some(auth.email),
        body: next_body,
        edited_at: Some(edited_at),
        deleted_at: None,
        deleted_by: None,
        is_deleted: false,
        created_at: existing.created_at,
    }))
}

pub async fn delete_comment(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(comment_id): Path<Uuid>,
    payload: Option<Json<DeleteCommentRequest>>,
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

    let existing = sqlx::query_as::<_, CommentLockRow>(
        r#"
        SELECT
            c.id,
            c.item_id,
            i.board_id,
            c.author_id,
            c.body,
            c.deleted_at,
            c.created_at
        FROM item_comments c
        INNER JOIN items i
            ON i.id = c.item_id AND i.organization_id = c.organization_id
        WHERE c.id = $1 AND c.organization_id = $2
        FOR UPDATE OF c
        "#,
    )
    .bind(comment_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("comment not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, existing.board_id)
        .await
        .map_err(|_| AppError::NotFound("comment not found".to_string()))?;

    let is_author = existing.author_id == Some(auth.user_id);
    if !is_author {
        ensure_board_manage_access(&mut *tx, &auth, existing.board_id)
            .await
            .map_err(|_| {
                AppError::Forbidden(
                    "only the comment author or a board manager/admin can delete this comment"
                        .to_string(),
                )
            })?;
    }

    // Idempotent if already soft-deleted.
    if existing.deleted_at.is_some() {
        tx.commit().await?;
        return Ok(StatusCode::NO_CONTENT);
    }

    sqlx::query(
        r#"
        UPDATE item_comments
        SET deleted_at = now(), deleted_by = $1
        WHERE id = $2 AND organization_id = $3
        "#,
    )
    .bind(auth.user_id)
    .bind(comment_id)
    .bind(auth.organization_id)
    .execute(&mut *tx)
    .await?;

    record_communication_revision_tx(
        &mut tx,
        RevisionInsert {
            organization_id: auth.organization_id,
            board_id: existing.board_id,
            entity_type: "item_comment",
            entity_id: existing.id,
            item_id: Some(existing.item_id),
            action: "deleted",
            actor_user_id: Some(auth.user_id),
            previous_body: Some(&existing.body),
            new_body: None,
            reason: reason.as_deref(),
        },
    )
    .await?;

    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

async fn load_item_watchers_response(
    pool: &sqlx::PgPool,
    organization_id: Uuid,
    item_id: Uuid,
    current_user_id: Uuid,
) -> AppResult<ItemWatchersResponse> {
    let watchers = sqlx::query_as::<_, ItemWatcher>(
        r#"
        SELECT
            w.user_id,
            u.display_name,
            u.email,
            w.created_at
        FROM item_watchers w
        INNER JOIN users u ON u.id = w.user_id
        WHERE w.item_id = $1 AND w.organization_id = $2
        ORDER BY w.created_at ASC
        "#,
    )
    .bind(item_id)
    .bind(organization_id)
    .fetch_all(pool)
    .await?;

    let is_watching = watchers.iter().any(|w| w.user_id == current_user_id);

    Ok(ItemWatchersResponse {
        item_id,
        is_watching,
        watchers,
    })
}

pub async fn list_item_watchers(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
) -> AppResult<Json<ItemWatchersResponse>> {
    let board_id: Option<Uuid> =
        sqlx::query_scalar("SELECT board_id FROM items WHERE id = $1 AND organization_id = $2")
            .bind(item_id)
            .bind(auth.organization_id)
            .fetch_optional(&state.db)
            .await?;

    let board_id = board_id.ok_or_else(|| AppError::NotFound("item not found".to_string()))?;
    ensure_board_access(&state.db, &auth, board_id)
        .await
        .map_err(|_| AppError::NotFound("item not found".to_string()))?;

    let resp =
        load_item_watchers_response(&state.db, auth.organization_id, item_id, auth.user_id).await?;
    Ok(Json(resp))
}

pub async fn watch_item(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
) -> AppResult<Json<ItemWatchersResponse>> {
    let mut tx = state.db.begin().await?;

    let board_id: Option<Uuid> =
        sqlx::query_scalar("SELECT board_id FROM items WHERE id = $1 AND organization_id = $2")
            .bind(item_id)
            .bind(auth.organization_id)
            .fetch_optional(&mut *tx)
            .await?;

    let board_id = board_id.ok_or_else(|| AppError::NotFound("item not found".to_string()))?;
    ensure_board_access(&mut *tx, &auth, board_id)
        .await
        .map_err(|_| AppError::NotFound("item not found".to_string()))?;

    ensure_item_watcher_tx(&mut tx, auth.organization_id, item_id, auth.user_id).await?;
    tx.commit().await?;

    let resp =
        load_item_watchers_response(&state.db, auth.organization_id, item_id, auth.user_id).await?;
    Ok(Json(resp))
}

pub async fn unwatch_item(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let board_id: Option<Uuid> =
        sqlx::query_scalar("SELECT board_id FROM items WHERE id = $1 AND organization_id = $2")
            .bind(item_id)
            .bind(auth.organization_id)
            .fetch_optional(&state.db)
            .await?;

    let board_id = board_id.ok_or_else(|| AppError::NotFound("item not found".to_string()))?;
    ensure_board_access(&state.db, &auth, board_id)
        .await
        .map_err(|_| AppError::NotFound("item not found".to_string()))?;

    sqlx::query(
        "DELETE FROM item_watchers WHERE item_id = $1 AND organization_id = $2 AND user_id = $3",
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .bind(auth.user_id)
    .execute(&state.db)
    .await?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn get_board_communication_audit(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Query(query): Query<CommunicationAuditQuery>,
) -> AppResult<Json<CommunicationAuditResponse>> {
    ensure_board_access(&state.db, &auth, board_id).await?;
    ensure_board_manage_access(&state.db, &auth, board_id).await?;

    let entity_type = match query
        .entity_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some("item_comment") => Some("item_comment"),
        Some("board_message") => Some("board_message"),
        Some(_) => {
            return Err(AppError::BadRequest(
                "entity_type must be one of item_comment, board_message".to_string(),
            ));
        }
        None => None,
    };

    let after_seq = query.after_seq.unwrap_or(0).max(0);
    let before_seq = query.before_seq.unwrap_or(0).max(0);
    let limit = query.limit.unwrap_or(50).clamp(1, 200);

    let revisions = if after_seq > 0 {
        sqlx::query_as::<_, CommunicationRevision>(
            r#"
            SELECT
                r.seq,
                r.id,
                r.organization_id,
                r.board_id,
                r.entity_type,
                r.entity_id,
                r.item_id,
                r.action,
                r.actor_user_id,
                u.display_name AS actor_display_name,
                u.email AS actor_email,
                r.previous_body,
                r.new_body,
                r.reason,
                r.created_at
            FROM communication_revisions r
            LEFT JOIN users u ON u.id = r.actor_user_id
            WHERE r.organization_id = $1
              AND r.board_id = $2
              AND r.seq > $3
              AND ($4::TEXT IS NULL OR r.entity_type = $4)
              AND ($5::UUID IS NULL OR r.entity_id = $5)
              AND ($6::UUID IS NULL OR r.actor_user_id = $6)
            ORDER BY r.seq ASC
            LIMIT $7
            "#,
        )
        .bind(auth.organization_id)
        .bind(board_id)
        .bind(after_seq)
        .bind(entity_type)
        .bind(query.entity_id)
        .bind(query.actor_user_id)
        .bind(limit)
        .fetch_all(&state.db)
        .await?
    } else if before_seq > 0 {
        sqlx::query_as::<_, CommunicationRevision>(
            r#"
            SELECT
                r.seq,
                r.id,
                r.organization_id,
                r.board_id,
                r.entity_type,
                r.entity_id,
                r.item_id,
                r.action,
                r.actor_user_id,
                u.display_name AS actor_display_name,
                u.email AS actor_email,
                r.previous_body,
                r.new_body,
                r.reason,
                r.created_at
            FROM communication_revisions r
            LEFT JOIN users u ON u.id = r.actor_user_id
            WHERE r.organization_id = $1
              AND r.board_id = $2
              AND r.seq < $3
              AND ($4::TEXT IS NULL OR r.entity_type = $4)
              AND ($5::UUID IS NULL OR r.entity_id = $5)
              AND ($6::UUID IS NULL OR r.actor_user_id = $6)
            ORDER BY r.seq DESC
            LIMIT $7
            "#,
        )
        .bind(auth.organization_id)
        .bind(board_id)
        .bind(before_seq)
        .bind(entity_type)
        .bind(query.entity_id)
        .bind(query.actor_user_id)
        .bind(limit)
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query_as::<_, CommunicationRevision>(
            r#"
            SELECT
                r.seq,
                r.id,
                r.organization_id,
                r.board_id,
                r.entity_type,
                r.entity_id,
                r.item_id,
                r.action,
                r.actor_user_id,
                u.display_name AS actor_display_name,
                u.email AS actor_email,
                r.previous_body,
                r.new_body,
                r.reason,
                r.created_at
            FROM communication_revisions r
            LEFT JOIN users u ON u.id = r.actor_user_id
            WHERE r.organization_id = $1
              AND r.board_id = $2
              AND ($3::TEXT IS NULL OR r.entity_type = $3)
              AND ($4::UUID IS NULL OR r.entity_id = $4)
              AND ($5::UUID IS NULL OR r.actor_user_id = $5)
            ORDER BY r.seq DESC
            LIMIT $6
            "#,
        )
        .bind(auth.organization_id)
        .bind(board_id)
        .bind(entity_type)
        .bind(query.entity_id)
        .bind(query.actor_user_id)
        .bind(limit)
        .fetch_all(&state.db)
        .await?
    };

    let deleted_attachments = sqlx::query_as::<_, AttachmentRecord>(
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
        WHERE a.organization_id = $1
          AND a.board_id = $2
          AND a.deleted_at IS NOT NULL
        ORDER BY a.deleted_at DESC
        LIMIT 100
        "#,
    )
    .bind(auth.organization_id)
    .bind(board_id)
    .fetch_all(&state.db)
    .await?;

    let next_after_seq = revisions.iter().map(|r| r.seq).max().unwrap_or(after_seq);

    Ok(Json(CommunicationAuditResponse {
        board_id,
        revisions,
        deleted_attachments,
        next_after_seq,
    }))
}
