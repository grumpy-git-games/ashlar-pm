use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, AuthUser},
    error::{AppError, AppResult},
    AppState,
};

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct DependencyItem {
    pub id: Uuid,
    pub board_id: Uuid,
    pub column_id: Uuid,
    pub column_name: String,
    pub is_done_column: bool,
    pub item_type: String,
    pub title: String,
    pub priority: String,
    pub color: Option<String>,
    pub archived_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ItemDependenciesResponse {
    pub item_id: Uuid,
    pub blockers: Vec<DependencyItem>,
    pub blocking: Vec<DependencyItem>,
    pub open_blocker_count: i64,
}

#[derive(Debug, Deserialize)]
pub struct AddDependencyRequest {
    pub blocker_item_id: Uuid,
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    match err {
        sqlx::Error::Database(db_err) => db_err.code().as_deref() == Some("23505"),
        _ => false,
    }
}

pub async fn list_item_dependencies(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
) -> AppResult<Json<ItemDependenciesResponse>> {
    let board_id: Uuid =
        sqlx::query_scalar("SELECT board_id FROM items WHERE id = $1 AND organization_id = $2")
            .bind(item_id)
            .bind(auth.organization_id)
            .fetch_optional(&state.db)
            .await?
            .ok_or_else(|| AppError::NotFound("item not found".to_string()))?;

    ensure_board_access(&state.db, &auth, board_id).await?;

    let blockers = sqlx::query_as::<_, DependencyItem>(
        r#"
        SELECT
            bi.id,
            bi.board_id,
            bi.column_id,
            bc.name AS column_name,
            bc.is_done_column,
            bi.item_type,
            bi.title,
            bi.priority,
            bi.color,
            bi.archived_at,
            dep.created_at
        FROM item_dependencies dep
        INNER JOIN items bi
            ON bi.id = dep.blocker_item_id AND bi.organization_id = dep.organization_id
        INNER JOIN columns bc
            ON bc.id = bi.column_id AND bc.organization_id = bi.organization_id
        WHERE dep.blocked_item_id = $1
          AND dep.organization_id = $2
          AND dep.board_id = $3
        ORDER BY bi.archived_at IS NOT NULL ASC, bc.is_done_column ASC, dep.created_at ASC
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .bind(board_id)
    .fetch_all(&state.db)
    .await?;

    let blocking = sqlx::query_as::<_, DependencyItem>(
        r#"
        SELECT
            bd.id,
            bd.board_id,
            bd.column_id,
            bc.name AS column_name,
            bc.is_done_column,
            bd.item_type,
            bd.title,
            bd.priority,
            bd.color,
            bd.archived_at,
            dep.created_at
        FROM item_dependencies dep
        INNER JOIN items bd
            ON bd.id = dep.blocked_item_id AND bd.organization_id = dep.organization_id
        INNER JOIN columns bc
            ON bc.id = bd.column_id AND bc.organization_id = bd.organization_id
        WHERE dep.blocker_item_id = $1
          AND dep.organization_id = $2
          AND dep.board_id = $3
        ORDER BY bd.archived_at IS NOT NULL ASC, bc.is_done_column ASC, dep.created_at ASC
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .bind(board_id)
    .fetch_all(&state.db)
    .await?;

    let open_blocker_count = blockers
        .iter()
        .filter(|b| b.archived_at.is_none() && !b.is_done_column)
        .count() as i64;

    Ok(Json(ItemDependenciesResponse {
        item_id,
        blockers,
        blocking,
        open_blocker_count,
    }))
}

pub async fn add_item_dependency(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(blocked_item_id): Path<Uuid>,
    Json(payload): Json<AddDependencyRequest>,
) -> AppResult<(StatusCode, Json<ItemDependenciesResponse>)> {
    let blocker_item_id = payload.blocker_item_id;
    if blocker_item_id == blocked_item_id {
        return Err(AppError::BadRequest(
            "an item cannot block itself".to_string(),
        ));
    }

    let mut tx = state.db.begin().await?;

    let blocked_board_id: Uuid =
        sqlx::query_scalar("SELECT board_id FROM items WHERE id = $1 AND organization_id = $2")
            .bind(blocked_item_id)
            .bind(auth.organization_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| AppError::NotFound("item not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, blocked_board_id).await?;

    let blocker_board_id: Uuid =
        sqlx::query_scalar("SELECT board_id FROM items WHERE id = $1 AND organization_id = $2")
            .bind(blocker_item_id)
            .bind(auth.organization_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| AppError::NotFound("blocker item not found".to_string()))?;

    if blocker_board_id != blocked_board_id {
        return Err(AppError::BadRequest(
            "blocker item must belong to the same board".to_string(),
        ));
    }

    // Lock both items deterministically to prevent concurrent cycle creation.
    let (first_id, second_id) = if blocker_item_id < blocked_item_id {
        (blocker_item_id, blocked_item_id)
    } else {
        (blocked_item_id, blocker_item_id)
    };
    sqlx::query(
        "SELECT id FROM items WHERE id IN ($1, $2) AND organization_id = $3 ORDER BY id FOR UPDATE",
    )
    .bind(first_id)
    .bind(second_id)
    .bind(auth.organization_id)
    .fetch_all(&mut *tx)
    .await?;

    // Recursive CTE: starting from blocked_item_id, follow downstream blocked edges.
    // If blocker_item_id is reachable, adding (blocker -> blocked) would create a cycle.
    let would_cycle: bool = sqlx::query_scalar(
        r#"
        WITH RECURSIVE downstream AS (
            SELECT d.blocked_item_id
            FROM item_dependencies d
            WHERE d.blocker_item_id = $1
              AND d.organization_id = $3
              AND d.board_id = $4
            UNION
            SELECT d2.blocked_item_id
            FROM item_dependencies d2
            INNER JOIN downstream ds ON ds.blocked_item_id = d2.blocker_item_id
            WHERE d2.organization_id = $3
              AND d2.board_id = $4
        )
        SELECT EXISTS(SELECT 1 FROM downstream WHERE blocked_item_id = $2)
        "#,
    )
    .bind(blocked_item_id)
    .bind(blocker_item_id)
    .bind(auth.organization_id)
    .bind(blocked_board_id)
    .fetch_one(&mut *tx)
    .await?;

    if would_cycle {
        return Err(AppError::Conflict(
            "dependency would create a cycle".to_string(),
        ));
    }

    sqlx::query(
        r#"
        INSERT INTO item_dependencies (
            organization_id, board_id, blocker_item_id, blocked_item_id, created_by
        )
        VALUES ($1, $2, $3, $4, $5)
        "#,
    )
    .bind(auth.organization_id)
    .bind(blocked_board_id)
    .bind(blocker_item_id)
    .bind(blocked_item_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|err| {
        if is_unique_violation(&err) {
            AppError::Conflict("dependency already exists".to_string())
        } else {
            AppError::Database(err)
        }
    })?;

    tx.commit().await?;

    let Json(resp) = list_item_dependencies(auth, State(state), Path(blocked_item_id)).await?;
    Ok((StatusCode::CREATED, Json(resp)))
}

pub async fn remove_item_dependency(
    auth: AuthUser,
    State(state): State<AppState>,
    Path((blocked_item_id, blocker_item_id)): Path<(Uuid, Uuid)>,
) -> AppResult<StatusCode> {
    let board_id: Uuid =
        sqlx::query_scalar("SELECT board_id FROM items WHERE id = $1 AND organization_id = $2")
            .bind(blocked_item_id)
            .bind(auth.organization_id)
            .fetch_optional(&state.db)
            .await?
            .ok_or_else(|| AppError::NotFound("item not found".to_string()))?;

    ensure_board_access(&state.db, &auth, board_id).await?;

    let result = sqlx::query(
        r#"
        DELETE FROM item_dependencies
        WHERE organization_id = $1
          AND board_id = $2
          AND blocked_item_id = $3
          AND blocker_item_id = $4
        "#,
    )
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(blocked_item_id)
    .bind(blocker_item_id)
    .execute(&state.db)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("dependency not found".to_string()));
    }

    Ok(StatusCode::NO_CONTENT)
}
