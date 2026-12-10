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
    models::BoardCategory,
    AppState,
};

pub const VALID_ACCENT_COLORS: &[&str] = &[
    "slate", "rose", "sky", "emerald", "amber", "indigo", "violet", "orange", "brass",
];

pub const MAX_CATEGORY_NAME_CHARS: usize = 60;

#[derive(Deserialize)]
pub struct CreateBoardCategoryRequest {
    pub name: String,
    pub color: Option<String>,
    pub position: Option<i32>,
}

#[derive(Deserialize)]
pub struct UpdateBoardCategoryRequest {
    pub name: Option<String>,
    pub color: Option<String>,
    pub position: Option<i32>,
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    match err {
        sqlx::Error::Database(db_err) => db_err.code().as_deref() == Some("23505"),
        _ => false,
    }
}

fn validate_color(color: &str) -> AppResult<&str> {
    if VALID_ACCENT_COLORS.contains(&color) {
        Ok(color)
    } else {
        Err(AppError::BadRequest(format!(
            "invalid color: must be one of {}",
            VALID_ACCENT_COLORS.join(", ")
        )))
    }
}

pub async fn list_board_categories(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<BoardCategory>>> {
    let categories = sqlx::query_as::<_, BoardCategory>(
        r#"
        SELECT id, organization_id, name, color, position, created_at
        FROM board_categories
        WHERE organization_id = $1
        ORDER BY position ASC, created_at ASC
        "#,
    )
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(categories))
}

pub async fn create_board_category(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<CreateBoardCategoryRequest>,
) -> AppResult<(StatusCode, Json<BoardCategory>)> {
    auth.require_org_admin()?;

    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest(
            "category name is required".to_string(),
        ));
    }
    if name.chars().count() > MAX_CATEGORY_NAME_CHARS {
        return Err(AppError::BadRequest(format!(
            "category name must be at most {MAX_CATEGORY_NAME_CHARS} characters"
        )));
    }

    let color = validate_color(payload.color.as_deref().map(str::trim).unwrap_or("slate"))?;

    let mut tx = state.db.begin().await?;

    let position = match payload.position {
        Some(pos) => {
            if pos < 0 {
                return Err(AppError::BadRequest(
                    "position must be non-negative".to_string(),
                ));
            }
            pos
        }
        None => {
            let next_pos: i32 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(position), -1) + 1 FROM board_categories WHERE organization_id = $1",
            )
            .bind(auth.organization_id)
            .fetch_one(&mut *tx)
            .await?;
            next_pos
        }
    };

    let category = sqlx::query_as::<_, BoardCategory>(
        r#"
        INSERT INTO board_categories (id, organization_id, name, color, position)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id, organization_id, name, color, position, created_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(auth.organization_id)
    .bind(&name)
    .bind(color)
    .bind(position)
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| {
        if is_unique_violation(&err) {
            AppError::Conflict("a board category with that name already exists".to_string())
        } else {
            AppError::Database(err)
        }
    })?;

    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(category)))
}

pub async fn update_board_category(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(category_id): Path<Uuid>,
    Json(payload): Json<UpdateBoardCategoryRequest>,
) -> AppResult<Json<BoardCategory>> {
    auth.require_org_admin()?;

    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, BoardCategory>(
        r#"
        SELECT id, organization_id, name, color, position, created_at
        FROM board_categories
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(category_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("board category not found".to_string()))?;

    let next_name = match payload.name {
        Some(n) => {
            let trimmed = n.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::BadRequest(
                    "category name cannot be empty".to_string(),
                ));
            }
            if trimmed.chars().count() > MAX_CATEGORY_NAME_CHARS {
                return Err(AppError::BadRequest(format!(
                    "category name must be at most {MAX_CATEGORY_NAME_CHARS} characters"
                )));
            }
            trimmed
        }
        None => existing.name,
    };

    let next_color = match payload.color {
        Some(c) => validate_color(c.trim())?.to_string(),
        None => existing.color,
    };

    let next_position = match payload.position {
        Some(p) => {
            if p < 0 {
                return Err(AppError::BadRequest(
                    "position must be non-negative".to_string(),
                ));
            }
            p
        }
        None => existing.position,
    };

    let updated = sqlx::query_as::<_, BoardCategory>(
        r#"
        UPDATE board_categories
        SET name = $1, color = $2, position = $3
        WHERE id = $4 AND organization_id = $5
        RETURNING id, organization_id, name, color, position, created_at
        "#,
    )
    .bind(&next_name)
    .bind(&next_color)
    .bind(next_position)
    .bind(category_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| {
        if is_unique_violation(&err) {
            AppError::Conflict("a board category with that name already exists".to_string())
        } else {
            AppError::Database(err)
        }
    })?;

    tx.commit().await?;
    Ok(Json(updated))
}

pub async fn delete_board_category(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(category_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    auth.require_org_admin()?;

    let res = sqlx::query("DELETE FROM board_categories WHERE id = $1 AND organization_id = $2")
        .bind(category_id)
        .bind(auth.organization_id)
        .execute(&state.db)
        .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("board category not found".to_string()));
    }

    Ok(StatusCode::NO_CONTENT)
}
