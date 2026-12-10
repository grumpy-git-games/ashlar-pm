use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, ensure_board_manage_access, AuthUser},
    error::{AppError, AppResult},
    models::Column,
    routes::sprints::recalculate_active_sprint_snapshot,
    AppState,
};

#[derive(Deserialize)]
pub struct CreateColumnRequest {
    pub name: String,
    pub is_done_column: Option<bool>,
}

#[derive(Deserialize)]
pub struct UpdateColumnRequest {
    pub name: Option<String>,
    pub is_done_column: Option<bool>,
}

#[derive(Deserialize)]
pub struct MoveColumnRequest {
    pub target_position: i32,
}

pub async fn create_column(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Json(payload): Json<CreateColumnRequest>,
) -> AppResult<(StatusCode, Json<Column>)> {
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("column name is required".to_string()));
    }

    let mut tx = state.db.begin().await?;

    ensure_board_access(&mut *tx, &auth, board_id).await?;
    ensure_board_manage_access(&mut *tx, &auth, board_id).await?;

    let next_pos: i32 = sqlx::query_scalar(
        r#"
        SELECT COALESCE(MAX(position), -1) + 1
        FROM columns
        WHERE board_id = $1 AND organization_id = $2
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    let col = sqlx::query_as::<_, Column>(
        r#"
        INSERT INTO columns (id, board_id, organization_id, name, position, is_done_column)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING id, board_id, organization_id, name, position, is_done_column
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(board_id)
    .bind(auth.organization_id)
    .bind(&name)
    .bind(next_pos)
    .bind(payload.is_done_column.unwrap_or(false))
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(col)))
}

pub async fn update_column(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(column_id): Path<Uuid>,
    Json(payload): Json<UpdateColumnRequest>,
) -> AppResult<Json<Column>> {
    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, Column>(
        r#"
        SELECT id, board_id, organization_id, name, position, is_done_column
        FROM columns
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(column_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("column not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, existing.board_id)
        .await
        .map_err(|_| AppError::NotFound("column not found".to_string()))?;
    ensure_board_manage_access(&mut *tx, &auth, existing.board_id).await?;

    let next_name = match payload.name {
        Some(n) => {
            let trimmed = n.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::BadRequest(
                    "column name cannot be empty".to_string(),
                ));
            }
            trimmed
        }
        None => existing.name.clone(),
    };

    let next_is_done = payload.is_done_column.unwrap_or(existing.is_done_column);

    let updated = sqlx::query_as::<_, Column>(
        r#"
        UPDATE columns
        SET name = $1, is_done_column = $2
        WHERE id = $3 AND organization_id = $4
        RETURNING id, board_id, organization_id, name, position, is_done_column
        "#,
    )
    .bind(&next_name)
    .bind(next_is_done)
    .bind(column_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    if existing.is_done_column != updated.is_done_column {
        if updated.is_done_column {
            sqlx::query(
                r#"
                UPDATE items
                SET completed_at = COALESCE(completed_at, now()), updated_at = now()
                WHERE column_id = $1 AND organization_id = $2
                "#,
            )
            .bind(column_id)
            .bind(auth.organization_id)
            .execute(&mut *tx)
            .await?;
        } else {
            sqlx::query(
                r#"
                UPDATE items
                SET completed_at = NULL, updated_at = now()
                WHERE column_id = $1 AND organization_id = $2
                "#,
            )
            .bind(column_id)
            .bind(auth.organization_id)
            .execute(&mut *tx)
            .await?;
        }

        let active_sprint_id: Option<Uuid> = sqlx::query_scalar(
            r#"
            SELECT id
            FROM sprints
            WHERE board_id = $1 AND organization_id = $2 AND status = 'active'
            "#,
        )
        .bind(updated.board_id)
        .bind(auth.organization_id)
        .fetch_optional(&mut *tx)
        .await?;

        if let Some(sprint_id) = active_sprint_id {
            recalculate_active_sprint_snapshot(&mut tx, auth.organization_id, sprint_id).await?;
        }
    }

    tx.commit().await?;

    Ok(Json(updated))
}

pub async fn move_column(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(column_id): Path<Uuid>,
    Json(payload): Json<MoveColumnRequest>,
) -> AppResult<Json<Column>> {
    if payload.target_position < 0 {
        return Err(AppError::BadRequest(
            "target_position must be non-negative".to_string(),
        ));
    }

    let mut tx = state.db.begin().await?;

    let col = sqlx::query_as::<_, Column>(
        r#"
        SELECT id, board_id, organization_id, name, position, is_done_column
        FROM columns
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(column_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("column not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, col.board_id)
        .await
        .map_err(|_| AppError::NotFound("column not found".to_string()))?;
    ensure_board_manage_access(&mut *tx, &auth, col.board_id).await?;

    let mut ids: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT id
        FROM columns
        WHERE board_id = $1 AND organization_id = $2
        ORDER BY position ASC, id ASC
        FOR UPDATE
        "#,
    )
    .bind(col.board_id)
    .bind(auth.organization_id)
    .fetch_all(&mut *tx)
    .await?;

    ids.retain(|id| *id != column_id);
    let insert_idx = (payload.target_position as usize).min(ids.len());
    ids.insert(insert_idx, column_id);

    for (idx, id) in ids.into_iter().enumerate() {
        sqlx::query("UPDATE columns SET position = $1 WHERE id = $2 AND organization_id = $3")
            .bind(idx as i32)
            .bind(id)
            .bind(auth.organization_id)
            .execute(&mut *tx)
            .await?;
    }

    let moved = sqlx::query_as::<_, Column>(
        r#"
        SELECT id, board_id, organization_id, name, position, is_done_column
        FROM columns
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(column_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(Json(moved))
}

pub async fn delete_column(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(column_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let mut tx = state.db.begin().await?;

    let col = sqlx::query_as::<_, Column>(
        r#"
        SELECT id, board_id, organization_id, name, position, is_done_column
        FROM columns
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(column_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("column not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, col.board_id)
        .await
        .map_err(|_| AppError::NotFound("column not found".to_string()))?;
    ensure_board_manage_access(&mut *tx, &auth, col.board_id).await?;

    let item_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM items WHERE column_id = $1 AND organization_id = $2",
    )
    .bind(column_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    if item_count > 0 {
        return Err(AppError::Conflict(
            "cannot delete column while items still exist in it".to_string(),
        ));
    }

    sqlx::query("DELETE FROM columns WHERE id = $1 AND organization_id = $2")
        .bind(column_id)
        .bind(auth.organization_id)
        .execute(&mut *tx)
        .await?;

    let remaining_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT id
        FROM columns
        WHERE board_id = $1 AND organization_id = $2
        ORDER BY position ASC, id ASC
        "#,
    )
    .bind(col.board_id)
    .bind(auth.organization_id)
    .fetch_all(&mut *tx)
    .await?;

    for (idx, id) in remaining_ids.into_iter().enumerate() {
        sqlx::query("UPDATE columns SET position = $1 WHERE id = $2 AND organization_id = $3")
            .bind(idx as i32)
            .bind(id)
            .bind(auth.organization_id)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}
