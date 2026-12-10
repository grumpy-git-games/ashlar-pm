use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    models::{Board, Column, Item},
    AppState,
};

#[derive(Deserialize)]
pub struct CreateBoardRequest {
    pub name: String,
    pub description: Option<String>,
    pub gamification_enabled: Option<bool>,
}

#[derive(Deserialize)]
pub struct UpdateBoardRequest {
    pub name: Option<String>,
    pub description: Option<String>,
    pub gamification_enabled: Option<bool>,
}

#[derive(Serialize)]
pub struct BoardStateResponse {
    pub board: Board,
    pub columns: Vec<Column>,
    pub items: Vec<Item>,
    pub untriaged_feedback_count: i64,
    pub total_feedback_count: i64,
}

pub async fn list_boards(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<Board>>> {
    let boards = sqlx::query_as::<_, Board>(
        r#"
        SELECT id, organization_id, name, description, gamification_enabled, created_at
        FROM boards
        WHERE organization_id = $1
        ORDER BY created_at ASC
        "#,
    )
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(boards))
}

pub async fn create_board(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<CreateBoardRequest>,
) -> AppResult<(StatusCode, Json<Board>)> {
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("board name is required".to_string()));
    }

    let mut tx = state.db.begin().await?;
    let board_id = Uuid::new_v4();

    let board = sqlx::query_as::<_, Board>(
        r#"
        INSERT INTO boards (id, organization_id, name, description, gamification_enabled)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id, organization_id, name, description, gamification_enabled, created_at
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .bind(&name)
    .bind(payload.description.as_deref().map(str::trim))
    .bind(payload.gamification_enabled.unwrap_or(false))
    .fetch_one(&mut *tx)
    .await?;

    let default_columns = [
        ("Backlog", 0, false),
        ("In Progress", 1, false),
        ("Review", 2, false),
        ("Done", 3, true),
    ];

    for (col_name, pos, is_done) in default_columns {
        sqlx::query(
            r#"
            INSERT INTO columns (id, board_id, organization_id, name, position, is_done_column)
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(board.id)
        .bind(auth.organization_id)
        .bind(col_name)
        .bind(pos)
        .bind(is_done)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(board)))
}

pub async fn update_board(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Json(payload): Json<UpdateBoardRequest>,
) -> AppResult<Json<Board>> {
    let existing = sqlx::query_as::<_, Board>(
        r#"
        SELECT id, organization_id, name, description, gamification_enabled, created_at
        FROM boards
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("board not found".to_string()))?;

    let next_name = match payload.name {
        Some(n) => {
            let trimmed = n.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::BadRequest(
                    "board name cannot be empty".to_string(),
                ));
            }
            trimmed
        }
        None => existing.name,
    };

    let next_description = match payload.description {
        Some(desc) => Some(desc.trim().to_string()),
        None => existing.description,
    };

    let next_gamification = payload
        .gamification_enabled
        .unwrap_or(existing.gamification_enabled);

    let updated = sqlx::query_as::<_, Board>(
        r#"
        UPDATE boards
        SET name = $1, description = $2, gamification_enabled = $3
        WHERE id = $4 AND organization_id = $5
        RETURNING id, organization_id, name, description, gamification_enabled, created_at
        "#,
    )
    .bind(&next_name)
    .bind(&next_description)
    .bind(next_gamification)
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(updated))
}

pub async fn get_board_state(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
) -> AppResult<Json<BoardStateResponse>> {
    let board = sqlx::query_as::<_, Board>(
        r#"
        SELECT id, organization_id, name, description, gamification_enabled, created_at
        FROM boards
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("board not found".to_string()))?;

    let columns = sqlx::query_as::<_, Column>(
        r#"
        SELECT id, board_id, organization_id, name, position, is_done_column
        FROM columns
        WHERE board_id = $1 AND organization_id = $2
        ORDER BY position ASC
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    let items = sqlx::query_as::<_, Item>(
        r#"
        SELECT
            id, organization_id, board_id, column_id, sprint_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, story_points,
            deal_value_cents, deal_contact, position, feedback_count,
            created_by, completed_at, archived_at, created_at, updated_at
        FROM items
        WHERE board_id = $1 AND organization_id = $2
        ORDER BY column_id ASC, position ASC
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    let untriaged_feedback_count: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM feedback_entries
        WHERE board_id = $1 AND organization_id = $2 AND status = 'untriaged'
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_one(&state.db)
    .await?;

    let total_feedback_count: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM feedback_entries
        WHERE board_id = $1 AND organization_id = $2
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(BoardStateResponse {
        board,
        columns,
        items,
        untriaged_feedback_count,
        total_feedback_count,
    }))
}
