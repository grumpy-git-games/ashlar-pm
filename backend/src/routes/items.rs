use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    models::Item,
    AppState,
};

const VALID_ITEM_TYPES: &[&str] = &["task", "bug", "deal"];
const VALID_PRIORITIES: &[&str] = &["low", "medium", "high", "critical"];
const VALID_SEVERITIES: &[&str] = &["cosmetic", "minor", "major", "blocker"];

#[derive(Deserialize)]
pub struct CreateItemRequest {
    pub column_id: Option<Uuid>,
    pub item_type: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub priority: Option<String>,
    pub severity: Option<String>,
    pub build_version: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateItemRequest {
    pub item_type: Option<String>,
    pub title: Option<String>,
    pub description: Option<Option<String>>,
    pub priority: Option<String>,
    pub severity: Option<Option<String>>,
    pub build_version: Option<Option<String>>,
}

#[derive(Deserialize)]
pub struct MoveItemRequest {
    pub target_column_id: Uuid,
    pub target_position: i32,
}

fn validate_enum<'a>(val: &'a str, allowed: &[&str], field: &str) -> AppResult<&'a str> {
    if allowed.contains(&val) {
        Ok(val)
    } else {
        Err(AppError::BadRequest(format!(
            "invalid {field}: must be one of {}",
            allowed.join(", ")
        )))
    }
}

pub async fn create_item(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Json(payload): Json<CreateItemRequest>,
) -> AppResult<(StatusCode, Json<Item>)> {
    let title = payload.title.trim().to_string();
    if title.is_empty() {
        return Err(AppError::BadRequest("item title is required".to_string()));
    }

    let item_type = payload.item_type.as_deref().unwrap_or("task");
    validate_enum(item_type, VALID_ITEM_TYPES, "item_type")?;

    let priority = payload.priority.as_deref().unwrap_or("medium");
    validate_enum(priority, VALID_PRIORITIES, "priority")?;

    let severity = match payload
        .severity
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(sev) => Some(validate_enum(sev, VALID_SEVERITIES, "severity")?.to_string()),
        None => None,
    };

    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let build_version = payload
        .build_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut tx = state.db.begin().await?;

    let board_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM boards WHERE id = $1 AND organization_id = $2)",
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    if !board_exists {
        return Err(AppError::NotFound("board not found".to_string()));
    }

    let column_id = match payload.column_id {
        Some(col_id) => {
            let col_ok: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM columns WHERE id = $1 AND board_id = $2 AND organization_id = $3)",
            )
            .bind(col_id)
            .bind(board_id)
            .bind(auth.organization_id)
            .fetch_one(&mut *tx)
            .await?;
            if !col_ok {
                return Err(AppError::BadRequest(
                    "column does not belong to this board".to_string(),
                ));
            }
            col_id
        }
        None => sqlx::query_scalar::<_, Uuid>(
            r#"
            SELECT id
            FROM columns
            WHERE board_id = $1 AND organization_id = $2
            ORDER BY position ASC
            LIMIT 1
            "#,
        )
        .bind(board_id)
        .bind(auth.organization_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::BadRequest("board has no columns".to_string()))?,
    };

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
            id, organization_id, board_id, column_id, item_type, title,
            description, priority, severity, build_version, position, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        RETURNING
            id, organization_id, board_id, column_id, item_type, title,
            description, priority, severity, build_version, position,
            feedback_count, created_by, created_at, updated_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(column_id)
    .bind(item_type)
    .bind(&title)
    .bind(&description)
    .bind(priority)
    .bind(&severity)
    .bind(&build_version)
    .bind(next_position)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(item)))
}

pub async fn update_item(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
    Json(payload): Json<UpdateItemRequest>,
) -> AppResult<Json<Item>> {
    let existing = sqlx::query_as::<_, Item>(
        r#"
        SELECT
            id, organization_id, board_id, column_id, item_type, title,
            description, priority, severity, build_version, position,
            feedback_count, created_by, created_at, updated_at
        FROM items
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("item not found".to_string()))?;

    let next_title = match payload.title {
        Some(t) => {
            let trimmed = t.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::BadRequest(
                    "item title cannot be empty".to_string(),
                ));
            }
            trimmed
        }
        None => existing.title,
    };

    let next_item_type = match payload.item_type {
        Some(t) => validate_enum(t.trim(), VALID_ITEM_TYPES, "item_type")?.to_string(),
        None => existing.item_type,
    };

    let next_priority = match payload.priority {
        Some(p) => validate_enum(p.trim(), VALID_PRIORITIES, "priority")?.to_string(),
        None => existing.priority,
    };

    let next_description = match payload.description {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.description,
    };

    let next_severity = match payload.severity {
        Some(opt) => match opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(sev) => Some(validate_enum(sev, VALID_SEVERITIES, "severity")?.to_string()),
            None => None,
        },
        None => existing.severity,
    };

    let next_build_version = match payload.build_version {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.build_version,
    };

    let updated = sqlx::query_as::<_, Item>(
        r#"
        UPDATE items
        SET
            item_type = $1,
            title = $2,
            description = $3,
            priority = $4,
            severity = $5,
            build_version = $6,
            updated_at = now()
        WHERE id = $7 AND organization_id = $8
        RETURNING
            id, organization_id, board_id, column_id, item_type, title,
            description, priority, severity, build_version, position,
            feedback_count, created_by, created_at, updated_at
        "#,
    )
    .bind(&next_item_type)
    .bind(&next_title)
    .bind(&next_description)
    .bind(&next_priority)
    .bind(&next_severity)
    .bind(&next_build_version)
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(updated))
}

pub async fn move_item(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
    Json(payload): Json<MoveItemRequest>,
) -> AppResult<Json<Item>> {
    if payload.target_position < 0 {
        return Err(AppError::BadRequest(
            "target_position must be non-negative".to_string(),
        ));
    }

    let mut tx = state.db.begin().await?;

    let item = sqlx::query_as::<_, Item>(
        r#"
        SELECT
            id, organization_id, board_id, column_id, item_type, title,
            description, priority, severity, build_version, position,
            feedback_count, created_by, created_at, updated_at
        FROM items
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("item not found".to_string()))?;

    let target_col_ok: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM columns
            WHERE id = $1 AND board_id = $2 AND organization_id = $3
        )
        "#,
    )
    .bind(payload.target_column_id)
    .bind(item.board_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    if !target_col_ok {
        return Err(AppError::BadRequest(
            "target_column_id does not belong to this board".to_string(),
        ));
    }

    let source_column_id = item.column_id;
    let target_column_id = payload.target_column_id;

    if source_column_id == target_column_id {
        let mut ids: Vec<Uuid> = sqlx::query_scalar(
            r#"
            SELECT id
            FROM items
            WHERE column_id = $1 AND organization_id = $2
            ORDER BY position ASC, created_at ASC
            FOR UPDATE
            "#,
        )
        .bind(source_column_id)
        .bind(auth.organization_id)
        .fetch_all(&mut *tx)
        .await?;

        ids.retain(|id| *id != item_id);
        let insert_idx = (payload.target_position as usize).min(ids.len());
        ids.insert(insert_idx, item_id);

        for (idx, id) in ids.into_iter().enumerate() {
            sqlx::query(
                r#"
                UPDATE items
                SET position = $1,
                    updated_at = CASE WHEN id = $2 THEN now() ELSE updated_at END
                WHERE id = $3 AND organization_id = $4
                "#,
            )
            .bind(idx as i32)
            .bind(item_id)
            .bind(id)
            .bind(auth.organization_id)
            .execute(&mut *tx)
            .await?;
        }
    } else {
        // Lock columns in deterministic UUID order to prevent concurrent deadlocks.
        let (first_col, second_col) = if source_column_id < target_column_id {
            (source_column_id, target_column_id)
        } else {
            (target_column_id, source_column_id)
        };

        let _ = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM items WHERE column_id = $1 AND organization_id = $2 FOR UPDATE",
        )
        .bind(first_col)
        .bind(auth.organization_id)
        .fetch_all(&mut *tx)
        .await?;

        let _ = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM items WHERE column_id = $1 AND organization_id = $2 FOR UPDATE",
        )
        .bind(second_col)
        .bind(auth.organization_id)
        .fetch_all(&mut *tx)
        .await?;

        let mut source_ids: Vec<Uuid> = sqlx::query_scalar(
            r#"
            SELECT id
            FROM items
            WHERE column_id = $1 AND organization_id = $2
            ORDER BY position ASC, created_at ASC
            "#,
        )
        .bind(source_column_id)
        .bind(auth.organization_id)
        .fetch_all(&mut *tx)
        .await?;

        source_ids.retain(|id| *id != item_id);
        for (idx, id) in source_ids.into_iter().enumerate() {
            sqlx::query("UPDATE items SET position = $1 WHERE id = $2 AND organization_id = $3")
                .bind(idx as i32)
                .bind(id)
                .bind(auth.organization_id)
                .execute(&mut *tx)
                .await?;
        }

        let mut target_ids: Vec<Uuid> = sqlx::query_scalar(
            r#"
            SELECT id
            FROM items
            WHERE column_id = $1 AND organization_id = $2
            ORDER BY position ASC, created_at ASC
            "#,
        )
        .bind(target_column_id)
        .bind(auth.organization_id)
        .fetch_all(&mut *tx)
        .await?;

        let insert_idx = (payload.target_position as usize).min(target_ids.len());
        target_ids.insert(insert_idx, item_id);

        for (idx, id) in target_ids.into_iter().enumerate() {
            if id == item_id {
                sqlx::query(
                    r#"
                    UPDATE items
                    SET column_id = $1, position = $2, updated_at = now()
                    WHERE id = $3 AND organization_id = $4
                    "#,
                )
                .bind(target_column_id)
                .bind(idx as i32)
                .bind(id)
                .bind(auth.organization_id)
                .execute(&mut *tx)
                .await?;
            } else {
                sqlx::query(
                    "UPDATE items SET position = $1 WHERE id = $2 AND organization_id = $3",
                )
                .bind(idx as i32)
                .bind(id)
                .bind(auth.organization_id)
                .execute(&mut *tx)
                .await?;
            }
        }
    }

    let moved = sqlx::query_as::<_, Item>(
        r#"
        SELECT
            id, organization_id, board_id, column_id, item_type, title,
            description, priority, severity, build_version, position,
            feedback_count, created_by, created_at, updated_at
        FROM items
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(Json(moved))
}
