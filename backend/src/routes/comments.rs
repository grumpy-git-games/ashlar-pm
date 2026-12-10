use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, AuthUser},
    error::{AppError, AppResult},
    events::emit_org_event_tx,
    models::ItemComment,
    notifications::NotificationEvent,
    AppState,
};

pub const MAX_COMMENT_BODY_CHARS: usize = 4000;

#[derive(Deserialize)]
pub struct CreateCommentRequest {
    pub body: String,
}

#[derive(FromRow)]
struct ItemForCommentRow {
    id: Uuid,
    board_id: Uuid,
    title: String,
    assignee_user_id: Option<Uuid>,
    assignee_team_id: Option<Uuid>,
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
            c.body,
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
    let created_at = sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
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
    )
    .await?;

    // Notify individual assignee, or team leader if unassigned, when commenter is another user.
    let recipient_id = item.assignee_user_id.or(team_leader_id);
    if let Some(recipient) = recipient_id {
        if recipient != auth.user_id {
            let preview = if body.chars().count() > 140 {
                let truncated: String = body.chars().take(137).collect();
                format!("{truncated}...")
            } else {
                body.clone()
            };

            let notif = NotificationEvent {
                organization_id: auth.organization_id,
                recipient_user_id: recipient,
                event_type: "item.comment_added".to_string(),
                item_id: Some(item.id),
                team_id: item.assignee_team_id,
                title: format!("New comment on {}", item.title),
                body: Some(format!("{}: {}", auth.display_name, preview)),
                payload: event_payload,
                dedupe_unread_by_item_team: false,
            };
            state
                .notification_sink
                .dispatch_in_tx(&mut tx, &notif)
                .await?;
        }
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
            created_at,
        }),
    ))
}

pub async fn delete_comment(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(comment_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let row: Option<(Option<Uuid>, Uuid)> = sqlx::query_as(
        r#"
        SELECT c.author_id, i.board_id
        FROM item_comments c
        INNER JOIN items i ON i.id = c.item_id AND i.organization_id = c.organization_id
        WHERE c.id = $1 AND c.organization_id = $2
        "#,
    )
    .bind(comment_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?;

    let (author_id, board_id) =
        row.ok_or_else(|| AppError::NotFound("comment not found".to_string()))?;

    ensure_board_access(&state.db, &auth, board_id)
        .await
        .map_err(|_| AppError::NotFound("comment not found".to_string()))?;

    let is_author = author_id == Some(auth.user_id);
    if !is_author && !auth.is_org_admin() {
        return Err(AppError::Forbidden(
            "only the comment author or an organization admin/owner can delete this comment"
                .to_string(),
        ));
    }

    sqlx::query("DELETE FROM item_comments WHERE id = $1 AND organization_id = $2")
        .bind(comment_id)
        .bind(auth.organization_id)
        .execute(&state.db)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}
