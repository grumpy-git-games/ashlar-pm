use std::collections::{HashMap, HashSet};

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, ensure_board_manage_access, AuthUser},
    error::{AppError, AppResult},
    models::{
        deserialize_double_option, Board, BoardCustomField, Column, Item, OrganizationItemType,
    },
    routes::custom_fields::{
        validate_create_custom_field_input, CreateCustomFieldRequest, MAX_CUSTOM_FIELDS_PER_BOARD,
    },
    AppState,
};

const VALID_BOARD_VISIBILITIES: &[&str] = &["org", "restricted"];
const MAX_INITIAL_COLUMNS: usize = 12;

#[derive(Deserialize)]
pub struct InitialColumnInput {
    pub name: String,
    pub is_done_column: Option<bool>,
}

#[derive(Deserialize)]
pub struct CreateBoardRequest {
    pub name: String,
    pub description: Option<String>,
    pub gamification_enabled: Option<bool>,
    pub category_id: Option<Uuid>,
    pub visibility: Option<String>,
    pub allowed_team_ids: Option<Vec<Uuid>>,
    pub allowed_user_ids: Option<Vec<Uuid>>,
    pub allowed_item_types: Option<Vec<String>>,
    pub default_item_type: Option<String>,
    pub initial_columns: Option<Vec<InitialColumnInput>>,
    pub initial_custom_fields: Option<Vec<CreateCustomFieldRequest>>,
}

#[derive(Deserialize)]
pub struct UpdateBoardRequest {
    pub name: Option<String>,
    pub description: Option<String>,
    pub gamification_enabled: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub category_id: Option<Option<Uuid>>,
    pub visibility: Option<String>,
    pub allowed_team_ids: Option<Vec<Uuid>>,
    pub allowed_user_ids: Option<Vec<Uuid>>,
    pub allowed_item_types: Option<Vec<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub default_item_type: Option<Option<String>>,
}

#[derive(Deserialize)]
pub struct BoardStateQuery {
    pub include_archived: Option<bool>,
}

#[derive(Deserialize)]
pub struct ReleaseNotesQuery {
    pub build_version: Option<String>,
    pub sprint_id: Option<Uuid>,
}

#[derive(Serialize)]
pub struct ReleaseNotesTypeGroup {
    pub item_type: String,
    pub label: String,
    pub items: Vec<Item>,
}

#[derive(Serialize)]
pub struct ReleaseNotesResponse {
    pub board_id: Uuid,
    pub board_name: String,
    pub build_version: Option<String>,
    pub sprint_id: Option<Uuid>,
    pub sprint_name: Option<String>,
    pub bugs: Vec<Item>,
    pub tasks: Vec<Item>,
    pub deals: Vec<Item>,
    pub by_type: Vec<ReleaseNotesTypeGroup>,
    pub markdown: String,
}

#[derive(Serialize)]
pub struct BoardStateResponse {
    pub board: Board,
    pub columns: Vec<Column>,
    pub items: Vec<Item>,
    pub custom_fields: Vec<BoardCustomField>,
    pub item_types: Vec<OrganizationItemType>,
    pub untriaged_feedback_count: i64,
    pub total_feedback_count: i64,
}

pub async fn list_boards(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<Board>>> {
    let boards = if auth.is_org_owner() {
        sqlx::query_as::<_, Board>(
            r#"
            SELECT
                b.id,
                b.organization_id,
                b.name,
                b.description,
                b.gamification_enabled,
                b.category_id,
                b.visibility,
                b.default_item_type,
                COALESCE(
                    ARRAY(
                        SELECT bt.team_id
                        FROM board_teams bt
                        WHERE bt.board_id = b.id AND bt.organization_id = b.organization_id
                        ORDER BY bt.team_id
                    ),
                    ARRAY[]::UUID[]
                ) AS allowed_team_ids,
                COALESCE(
                    ARRAY(
                        SELECT bm.user_id
                        FROM board_members bm
                        WHERE bm.board_id = b.id AND bm.organization_id = b.organization_id
                        ORDER BY bm.user_id
                    ),
                    ARRAY[]::UUID[]
                ) AS allowed_user_ids,
                COALESCE(
                    ARRAY(
                        SELECT bit.item_type_slug
                        FROM board_item_types bit
                        WHERE bit.board_id = b.id AND bit.organization_id = b.organization_id
                        ORDER BY bit.item_type_slug
                    ),
                    ARRAY[]::TEXT[]
                ) AS allowed_item_types,
                b.created_at
            FROM boards b
            WHERE b.organization_id = $1
            ORDER BY b.created_at ASC
            "#,
        )
        .bind(auth.organization_id)
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query_as::<_, Board>(
            r#"
            SELECT
                b.id,
                b.organization_id,
                b.name,
                b.description,
                b.gamification_enabled,
                b.category_id,
                b.visibility,
                b.default_item_type,
                COALESCE(
                    ARRAY(
                        SELECT bt.team_id
                        FROM board_teams bt
                        WHERE bt.board_id = b.id AND bt.organization_id = b.organization_id
                        ORDER BY bt.team_id
                    ),
                    ARRAY[]::UUID[]
                ) AS allowed_team_ids,
                COALESCE(
                    ARRAY(
                        SELECT bm.user_id
                        FROM board_members bm
                        WHERE bm.board_id = b.id AND bm.organization_id = b.organization_id
                        ORDER BY bm.user_id
                    ),
                    ARRAY[]::UUID[]
                ) AS allowed_user_ids,
                COALESCE(
                    ARRAY(
                        SELECT bit.item_type_slug
                        FROM board_item_types bit
                        WHERE bit.board_id = b.id AND bit.organization_id = b.organization_id
                        ORDER BY bit.item_type_slug
                    ),
                    ARRAY[]::TEXT[]
                ) AS allowed_item_types,
                b.created_at
            FROM boards b
            WHERE b.organization_id = $1
              AND (
                  b.visibility = 'org'
                  OR EXISTS (
                      SELECT 1
                      FROM board_teams bt
                      INNER JOIN team_members tm
                          ON tm.team_id = bt.team_id AND tm.organization_id = bt.organization_id
                      WHERE bt.board_id = b.id
                        AND bt.organization_id = b.organization_id
                        AND tm.user_id = $2
                  )
                  OR EXISTS (
                      SELECT 1
                      FROM board_members bm
                      WHERE bm.board_id = b.id
                        AND bm.organization_id = b.organization_id
                        AND bm.user_id = $2
                  )
              )
            ORDER BY b.created_at ASC
            "#,
        )
        .bind(auth.organization_id)
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await?
    };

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

    let has_team_restrictions = payload
        .allowed_team_ids
        .as_ref()
        .is_some_and(|ids| !ids.is_empty());
    let has_user_restrictions = payload
        .allowed_user_ids
        .as_ref()
        .is_some_and(|ids| !ids.is_empty());

    let visibility = match payload.visibility.as_deref().map(str::trim) {
        Some(v) => {
            if !VALID_BOARD_VISIBILITIES.contains(&v) {
                return Err(AppError::BadRequest(format!(
                    "invalid visibility: must be one of {}",
                    VALID_BOARD_VISIBILITIES.join(", ")
                )));
            }
            v.to_string()
        }
        None => {
            if has_team_restrictions || has_user_restrictions {
                "restricted".to_string()
            } else {
                "org".to_string()
            }
        }
    };

    if visibility == "org" && (has_team_restrictions || has_user_restrictions) {
        return Err(AppError::BadRequest(
            "org-visible boards cannot specify allowed_team_ids or allowed_user_ids; set visibility to 'restricted'"
                .to_string(),
        ));
    }

    if visibility == "restricted" {
        auth.require_org_admin()?;
    }

    let mut tx = state.db.begin().await?;

    if let Some(cat_id) = payload.category_id {
        let valid_cat: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM board_categories WHERE id = $1 AND organization_id = $2)",
        )
        .bind(cat_id)
        .bind(auth.organization_id)
        .fetch_one(&mut *tx)
        .await?;
        if !valid_cat {
            return Err(AppError::BadRequest(
                "category_id does not belong to this organization".to_string(),
            ));
        }
    }

    let mut allowed_item_types: Vec<String> = payload
        .allowed_item_types
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    allowed_item_types.sort();
    allowed_item_types.dedup();

    for slug in &allowed_item_types {
        let valid_type: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM organization_item_types WHERE organization_id = $1 AND slug = $2)",
        )
        .bind(auth.organization_id)
        .bind(slug)
        .fetch_one(&mut *tx)
        .await?;
        if !valid_type {
            return Err(AppError::BadRequest(format!(
                "item type '{slug}' in allowed_item_types does not belong to this organization"
            )));
        }
    }

    let default_item_type = payload
        .default_item_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if let Some(ref default_slug) = default_item_type {
        let valid_default: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM organization_item_types WHERE organization_id = $1 AND slug = $2)",
        )
        .bind(auth.organization_id)
        .bind(default_slug)
        .fetch_one(&mut *tx)
        .await?;
        if !valid_default {
            return Err(AppError::BadRequest(format!(
                "default_item_type '{default_slug}' does not belong to this organization"
            )));
        }
        if !allowed_item_types.is_empty() && !allowed_item_types.contains(default_slug) {
            return Err(AppError::BadRequest(format!(
                "default_item_type '{default_slug}' must be included in allowed_item_types"
            )));
        }
    }

    let prepared_columns: Vec<(String, i32, bool)> = match payload.initial_columns {
        Some(cols) => {
            if cols.is_empty() || cols.len() > MAX_INITIAL_COLUMNS {
                return Err(AppError::BadRequest(format!(
                    "initial_columns must contain between 1 and {MAX_INITIAL_COLUMNS} columns"
                )));
            }
            let mut parsed = Vec::with_capacity(cols.len());
            for (idx, col) in cols.into_iter().enumerate() {
                let col_name = col.name.trim().to_string();
                if col_name.is_empty() {
                    return Err(AppError::BadRequest(
                        "initial_columns entries must have non-empty names".to_string(),
                    ));
                }
                parsed.push((col_name, idx as i32, col.is_done_column.unwrap_or(false)));
            }
            parsed
        }
        None => vec![
            ("Backlog".to_string(), 0, false),
            ("In Progress".to_string(), 1, false),
            ("Review".to_string(), 2, false),
            ("Done".to_string(), 3, true),
        ],
    };

    struct PreparedCustomField {
        field_key: String,
        label: String,
        field_type: String,
        options: Vec<String>,
        required: bool,
        show_on_card: bool,
        position: i32,
    }

    let prepared_custom_fields: Vec<PreparedCustomField> = match payload.initial_custom_fields {
        Some(fields) => {
            if fields.len() > MAX_CUSTOM_FIELDS_PER_BOARD {
                return Err(AppError::BadRequest(format!(
                    "initial_custom_fields cannot exceed {MAX_CUSTOM_FIELDS_PER_BOARD} fields"
                )));
            }
            let mut seen_keys = HashSet::new();
            let mut parsed = Vec::with_capacity(fields.len());
            for (idx, field) in fields.into_iter().enumerate() {
                let (field_key, label, field_type, options) =
                    validate_create_custom_field_input(&field)?;
                if !seen_keys.insert(field_key.clone()) {
                    return Err(AppError::BadRequest(format!(
                        "duplicate custom field_key '{field_key}' in initial_custom_fields"
                    )));
                }
                let pos = field.position.unwrap_or(idx as i32);
                if pos < 0 {
                    return Err(AppError::BadRequest(
                        "custom field position must be non-negative".to_string(),
                    ));
                }
                parsed.push(PreparedCustomField {
                    field_key,
                    label,
                    field_type,
                    options,
                    required: field.required.unwrap_or(false),
                    show_on_card: field.show_on_card.unwrap_or(false),
                    position: pos,
                });
            }
            parsed
        }
        None => Vec::new(),
    };

    let board_id = Uuid::new_v4();

    let mut board = sqlx::query_as::<_, Board>(
        r#"
        INSERT INTO boards (
            id, organization_id, name, description, gamification_enabled,
            category_id, visibility, default_item_type
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING
            id, organization_id, name, description, gamification_enabled,
            category_id, visibility, default_item_type,
            ARRAY[]::UUID[] AS allowed_team_ids,
            ARRAY[]::UUID[] AS allowed_user_ids,
            ARRAY[]::TEXT[] AS allowed_item_types,
            created_at
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .bind(&name)
    .bind(payload.description.as_deref().map(str::trim))
    .bind(payload.gamification_enabled.unwrap_or(false))
    .bind(payload.category_id)
    .bind(&visibility)
    .bind(&default_item_type)
    .fetch_one(&mut *tx)
    .await?;

    if let Some(mut team_ids) = payload.allowed_team_ids {
        team_ids.sort();
        team_ids.dedup();
        for &team_id in &team_ids {
            let valid_team: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM teams WHERE id = $1 AND organization_id = $2)",
            )
            .bind(team_id)
            .bind(auth.organization_id)
            .fetch_one(&mut *tx)
            .await?;
            if !valid_team {
                return Err(AppError::BadRequest(
                    "team in allowed_team_ids does not belong to this organization".to_string(),
                ));
            }
            sqlx::query(
                "INSERT INTO board_teams (board_id, organization_id, team_id) VALUES ($1, $2, $3)",
            )
            .bind(board.id)
            .bind(auth.organization_id)
            .bind(team_id)
            .execute(&mut *tx)
            .await?;
        }
        board.allowed_team_ids = team_ids;
    }

    if let Some(mut user_ids) = payload.allowed_user_ids {
        user_ids.sort();
        user_ids.dedup();
        for &user_id in &user_ids {
            let valid_user: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM organization_members WHERE organization_id = $1 AND user_id = $2)",
            )
            .bind(auth.organization_id)
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;
            if !valid_user {
                return Err(AppError::BadRequest(
                    "user in allowed_user_ids does not belong to this organization".to_string(),
                ));
            }
            sqlx::query(
                "INSERT INTO board_members (board_id, organization_id, user_id) VALUES ($1, $2, $3)",
            )
            .bind(board.id)
            .bind(auth.organization_id)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        }
        board.allowed_user_ids = user_ids;
    }

    for slug in &allowed_item_types {
        sqlx::query(
            "INSERT INTO board_item_types (board_id, organization_id, item_type_slug) VALUES ($1, $2, $3)",
        )
        .bind(board.id)
        .bind(auth.organization_id)
        .bind(slug)
        .execute(&mut *tx)
        .await?;
    }
    board.allowed_item_types = allowed_item_types;

    for (col_name, pos, is_done) in prepared_columns {
        sqlx::query(
            r#"
            INSERT INTO columns (id, board_id, organization_id, name, position, is_done_column)
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(board.id)
        .bind(auth.organization_id)
        .bind(&col_name)
        .bind(pos)
        .bind(is_done)
        .execute(&mut *tx)
        .await?;
    }

    for field in prepared_custom_fields {
        sqlx::query(
            r#"
            INSERT INTO board_custom_fields (
                id, organization_id, board_id, field_key, label, field_type,
                options, required, show_on_card, position
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(auth.organization_id)
        .bind(board.id)
        .bind(&field.field_key)
        .bind(&field.label)
        .bind(&field.field_type)
        .bind(&field.options)
        .bind(field.required)
        .bind(field.show_on_card)
        .bind(field.position)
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
    if payload.visibility.is_some()
        || payload.allowed_team_ids.is_some()
        || payload.allowed_user_ids.is_some()
    {
        auth.require_org_admin()?;
    }

    let mut tx = state.db.begin().await?;
    ensure_board_access(&mut *tx, &auth, board_id).await?;
    ensure_board_manage_access(&mut *tx, &auth, board_id).await?;

    let existing = sqlx::query_as::<_, Board>(
        r#"
        SELECT
            b.id, b.organization_id, b.name, b.description, b.gamification_enabled,
            b.category_id, b.visibility, b.default_item_type,
            COALESCE(
                ARRAY(
                    SELECT bt.team_id
                    FROM board_teams bt
                    WHERE bt.board_id = b.id AND bt.organization_id = b.organization_id
                    ORDER BY bt.team_id
                ),
                ARRAY[]::UUID[]
            ) AS allowed_team_ids,
            COALESCE(
                ARRAY(
                    SELECT bm.user_id
                    FROM board_members bm
                    WHERE bm.board_id = b.id AND bm.organization_id = b.organization_id
                    ORDER BY bm.user_id
                ),
                ARRAY[]::UUID[]
            ) AS allowed_user_ids,
            COALESCE(
                ARRAY(
                    SELECT bit.item_type_slug
                    FROM board_item_types bit
                    WHERE bit.board_id = b.id AND bit.organization_id = b.organization_id
                    ORDER BY bit.item_type_slug
                ),
                ARRAY[]::TEXT[]
            ) AS allowed_item_types,
            b.created_at
        FROM boards b
        WHERE b.id = $1 AND b.organization_id = $2
        FOR UPDATE OF b
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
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

    let next_category_id = match payload.category_id {
        Some(Some(cat_id)) => {
            let valid_cat: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM board_categories WHERE id = $1 AND organization_id = $2)",
            )
            .bind(cat_id)
            .bind(auth.organization_id)
            .fetch_one(&mut *tx)
            .await?;
            if !valid_cat {
                return Err(AppError::BadRequest(
                    "category_id does not belong to this organization".to_string(),
                ));
            }
            Some(cat_id)
        }
        Some(None) => None,
        None => existing.category_id,
    };

    let payload_has_teams = payload
        .allowed_team_ids
        .as_ref()
        .is_some_and(|ids| !ids.is_empty());
    let payload_has_users = payload
        .allowed_user_ids
        .as_ref()
        .is_some_and(|ids| !ids.is_empty());

    let next_visibility = match payload.visibility.as_deref().map(str::trim) {
        Some(v) => {
            if !VALID_BOARD_VISIBILITIES.contains(&v) {
                return Err(AppError::BadRequest(format!(
                    "invalid visibility: must be one of {}",
                    VALID_BOARD_VISIBILITIES.join(", ")
                )));
            }
            v.to_string()
        }
        None => {
            if existing.visibility == "org" && (payload_has_teams || payload_has_users) {
                "restricted".to_string()
            } else {
                existing.visibility.clone()
            }
        }
    };

    if next_visibility == "org" && (payload_has_teams || payload_has_users) {
        return Err(AppError::BadRequest(
            "org-visible boards cannot specify allowed_team_ids or allowed_user_ids; set visibility to 'restricted'"
                .to_string(),
        ));
    }

    let next_allowed_teams = if next_visibility == "org" {
        sqlx::query("DELETE FROM board_teams WHERE board_id = $1 AND organization_id = $2")
            .bind(board_id)
            .bind(auth.organization_id)
            .execute(&mut *tx)
            .await?;
        Vec::new()
    } else {
        match payload.allowed_team_ids {
            Some(mut team_ids) => {
                team_ids.sort();
                team_ids.dedup();
                sqlx::query("DELETE FROM board_teams WHERE board_id = $1 AND organization_id = $2")
                    .bind(board_id)
                    .bind(auth.organization_id)
                    .execute(&mut *tx)
                    .await?;
                for &team_id in &team_ids {
                    let valid_team: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM teams WHERE id = $1 AND organization_id = $2)",
                    )
                    .bind(team_id)
                    .bind(auth.organization_id)
                    .fetch_one(&mut *tx)
                    .await?;
                    if !valid_team {
                        return Err(AppError::BadRequest(
                            "team in allowed_team_ids does not belong to this organization"
                                .to_string(),
                        ));
                    }
                    sqlx::query(
                        "INSERT INTO board_teams (board_id, organization_id, team_id) VALUES ($1, $2, $3)",
                    )
                    .bind(board_id)
                    .bind(auth.organization_id)
                    .bind(team_id)
                    .execute(&mut *tx)
                    .await?;
                }
                team_ids
            }
            None => existing.allowed_team_ids,
        }
    };

    let next_allowed_users = if next_visibility == "org" {
        sqlx::query("DELETE FROM board_members WHERE board_id = $1 AND organization_id = $2")
            .bind(board_id)
            .bind(auth.organization_id)
            .execute(&mut *tx)
            .await?;
        Vec::new()
    } else {
        match payload.allowed_user_ids {
            Some(mut user_ids) => {
                user_ids.sort();
                user_ids.dedup();
                sqlx::query(
                    "DELETE FROM board_members WHERE board_id = $1 AND organization_id = $2",
                )
                .bind(board_id)
                .bind(auth.organization_id)
                .execute(&mut *tx)
                .await?;
                for &user_id in &user_ids {
                    let valid_user: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM organization_members WHERE organization_id = $1 AND user_id = $2)",
                    )
                    .bind(auth.organization_id)
                    .bind(user_id)
                    .fetch_one(&mut *tx)
                    .await?;
                    if !valid_user {
                        return Err(AppError::BadRequest(
                            "user in allowed_user_ids does not belong to this organization"
                                .to_string(),
                        ));
                    }
                    sqlx::query(
                        "INSERT INTO board_members (board_id, organization_id, user_id) VALUES ($1, $2, $3)",
                    )
                    .bind(board_id)
                    .bind(auth.organization_id)
                    .bind(user_id)
                    .execute(&mut *tx)
                    .await?;
                }
                user_ids
            }
            None => existing.allowed_user_ids,
        }
    };

    let next_allowed_item_types = match payload.allowed_item_types {
        Some(raw_slugs) => {
            let mut slugs: Vec<String> = raw_slugs
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            slugs.sort();
            slugs.dedup();

            sqlx::query(
                "DELETE FROM board_item_types WHERE board_id = $1 AND organization_id = $2",
            )
            .bind(board_id)
            .bind(auth.organization_id)
            .execute(&mut *tx)
            .await?;

            for slug in &slugs {
                let valid_type: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM organization_item_types WHERE organization_id = $1 AND slug = $2)",
                )
                .bind(auth.organization_id)
                .bind(slug)
                .fetch_one(&mut *tx)
                .await?;
                if !valid_type {
                    return Err(AppError::BadRequest(format!(
                        "item type '{slug}' in allowed_item_types does not belong to this organization"
                    )));
                }
                sqlx::query(
                    "INSERT INTO board_item_types (board_id, organization_id, item_type_slug) VALUES ($1, $2, $3)",
                )
                .bind(board_id)
                .bind(auth.organization_id)
                .bind(slug)
                .execute(&mut *tx)
                .await?;
            }
            slugs
        }
        None => existing.allowed_item_types,
    };

    let next_default_item_type = match payload.default_item_type {
        Some(Some(raw_slug)) => {
            let trimmed = raw_slug.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                let valid_default: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM organization_item_types WHERE organization_id = $1 AND slug = $2)",
                )
                .bind(auth.organization_id)
                .bind(&trimmed)
                .fetch_one(&mut *tx)
                .await?;
                if !valid_default {
                    return Err(AppError::BadRequest(format!(
                        "default_item_type '{trimmed}' does not belong to this organization"
                    )));
                }
                if !next_allowed_item_types.is_empty()
                    && !next_allowed_item_types.contains(&trimmed)
                {
                    return Err(AppError::BadRequest(format!(
                        "default_item_type '{trimmed}' must be included in allowed_item_types"
                    )));
                }
                Some(trimmed)
            }
        }
        Some(None) => None,
        None => match existing.default_item_type {
            Some(ref cur)
                if !next_allowed_item_types.is_empty()
                    && !next_allowed_item_types.contains(cur) =>
            {
                None
            }
            other => other,
        },
    };

    let mut updated = sqlx::query_as::<_, Board>(
        r#"
        UPDATE boards
        SET name = $1, description = $2, gamification_enabled = $3,
            category_id = $4, visibility = $5, default_item_type = $6
        WHERE id = $7 AND organization_id = $8
        RETURNING
            id, organization_id, name, description, gamification_enabled,
            category_id, visibility, default_item_type,
            ARRAY[]::UUID[] AS allowed_team_ids,
            ARRAY[]::UUID[] AS allowed_user_ids,
            ARRAY[]::TEXT[] AS allowed_item_types,
            created_at
        "#,
    )
    .bind(&next_name)
    .bind(&next_description)
    .bind(next_gamification)
    .bind(next_category_id)
    .bind(&next_visibility)
    .bind(&next_default_item_type)
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    updated.allowed_team_ids = next_allowed_teams;
    updated.allowed_user_ids = next_allowed_users;
    updated.allowed_item_types = next_allowed_item_types;

    tx.commit().await?;

    Ok(Json(updated))
}

pub async fn get_board_state(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Query(query): Query<BoardStateQuery>,
) -> AppResult<Json<BoardStateResponse>> {
    let include_archived = query.include_archived.unwrap_or(false);
    ensure_board_access(&state.db, &auth, board_id).await?;

    let board = sqlx::query_as::<_, Board>(
        r#"
        SELECT
            b.id, b.organization_id, b.name, b.description, b.gamification_enabled,
            b.category_id, b.visibility, b.default_item_type,
            COALESCE(
                ARRAY(
                    SELECT bt.team_id
                    FROM board_teams bt
                    WHERE bt.board_id = b.id AND bt.organization_id = b.organization_id
                    ORDER BY bt.team_id
                ),
                ARRAY[]::UUID[]
            ) AS allowed_team_ids,
            COALESCE(
                ARRAY(
                    SELECT bm.user_id
                    FROM board_members bm
                    WHERE bm.board_id = b.id AND bm.organization_id = b.organization_id
                    ORDER BY bm.user_id
                ),
                ARRAY[]::UUID[]
            ) AS allowed_user_ids,
            COALESCE(
                ARRAY(
                    SELECT bit.item_type_slug
                    FROM board_item_types bit
                    WHERE bit.board_id = b.id AND bit.organization_id = b.organization_id
                    ORDER BY bit.item_type_slug
                ),
                ARRAY[]::TEXT[]
            ) AS allowed_item_types,
            b.created_at
        FROM boards b
        WHERE b.id = $1 AND b.organization_id = $2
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

    let items = if include_archived {
        sqlx::query_as::<_, Item>(
            r#"
            SELECT
                i.id, i.organization_id, i.board_id, i.column_id, i.sprint_id, i.parent_item_id,
                i.assignee_user_id, i.assignee_team_id, i.item_type, i.title,
                i.description, i.priority, i.severity, i.build_version, i.story_points,
                i.deal_value_cents, i.deal_contact, i.due_date, i.color, i.custom_fields, i.position, i.feedback_count,
                i.created_by, i.completed_at, i.archived_at, i.created_at, i.updated_at,
                COALESCE((
                    SELECT COUNT(*)
                    FROM items sub
                    WHERE sub.parent_item_id = i.id
                      AND sub.organization_id = i.organization_id
                      AND sub.archived_at IS NULL
                ), 0) AS subtask_total,
                COALESCE((
                    SELECT COUNT(*)
                    FROM items sub
                    INNER JOIN columns sc
                        ON sc.id = sub.column_id AND sc.organization_id = sub.organization_id
                    WHERE sub.parent_item_id = i.id
                      AND sub.organization_id = i.organization_id
                      AND sub.archived_at IS NULL
                      AND sc.is_done_column = true
                ), 0) AS subtask_done,
                COALESCE((
                    SELECT COUNT(*)
                    FROM item_dependencies dep
                    INNER JOIN items bi
                        ON bi.id = dep.blocker_item_id AND bi.organization_id = dep.organization_id
                    INNER JOIN columns bc
                        ON bc.id = bi.column_id AND bc.organization_id = bi.organization_id
                    WHERE dep.blocked_item_id = i.id
                      AND dep.organization_id = i.organization_id
                      AND bi.archived_at IS NULL
                      AND bc.is_done_column = false
                ), 0) AS open_blocker_count,
                COALESCE((
                    SELECT COUNT(*)
                    FROM item_dependencies dep
                    INNER JOIN items bd
                        ON bd.id = dep.blocked_item_id AND bd.organization_id = dep.organization_id
                    WHERE dep.blocker_item_id = i.id
                      AND dep.organization_id = i.organization_id
                      AND bd.archived_at IS NULL
                ), 0) AS blocking_count
            FROM items i
            WHERE i.board_id = $1 AND i.organization_id = $2
            ORDER BY i.column_id ASC, i.position ASC
            "#,
        )
        .bind(board_id)
        .bind(auth.organization_id)
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query_as::<_, Item>(
            r#"
            SELECT
                i.id, i.organization_id, i.board_id, i.column_id, i.sprint_id, i.parent_item_id,
                i.assignee_user_id, i.assignee_team_id, i.item_type, i.title,
                i.description, i.priority, i.severity, i.build_version, i.story_points,
                i.deal_value_cents, i.deal_contact, i.due_date, i.color, i.custom_fields, i.position, i.feedback_count,
                i.created_by, i.completed_at, i.archived_at, i.created_at, i.updated_at,
                COALESCE((
                    SELECT COUNT(*)
                    FROM items sub
                    WHERE sub.parent_item_id = i.id
                      AND sub.organization_id = i.organization_id
                      AND sub.archived_at IS NULL
                ), 0) AS subtask_total,
                COALESCE((
                    SELECT COUNT(*)
                    FROM items sub
                    INNER JOIN columns sc
                        ON sc.id = sub.column_id AND sc.organization_id = sub.organization_id
                    WHERE sub.parent_item_id = i.id
                      AND sub.organization_id = i.organization_id
                      AND sub.archived_at IS NULL
                      AND sc.is_done_column = true
                ), 0) AS subtask_done,
                COALESCE((
                    SELECT COUNT(*)
                    FROM item_dependencies dep
                    INNER JOIN items bi
                        ON bi.id = dep.blocker_item_id AND bi.organization_id = dep.organization_id
                    INNER JOIN columns bc
                        ON bc.id = bi.column_id AND bc.organization_id = bi.organization_id
                    WHERE dep.blocked_item_id = i.id
                      AND dep.organization_id = i.organization_id
                      AND bi.archived_at IS NULL
                      AND bc.is_done_column = false
                ), 0) AS open_blocker_count,
                COALESCE((
                    SELECT COUNT(*)
                    FROM item_dependencies dep
                    INNER JOIN items bd
                        ON bd.id = dep.blocked_item_id AND bd.organization_id = dep.organization_id
                    WHERE dep.blocker_item_id = i.id
                      AND dep.organization_id = i.organization_id
                      AND bd.archived_at IS NULL
                ), 0) AS blocking_count
            FROM items i
            WHERE i.board_id = $1 AND i.organization_id = $2 AND i.archived_at IS NULL
            ORDER BY i.column_id ASC, i.position ASC
            "#,
        )
        .bind(board_id)
        .bind(auth.organization_id)
        .fetch_all(&state.db)
        .await?
    };

    let custom_fields = sqlx::query_as::<_, BoardCustomField>(
        r#"
        SELECT
            id, organization_id, board_id, field_key, label, field_type,
            options, required, show_on_card, position, created_at
        FROM board_custom_fields
        WHERE board_id = $1 AND organization_id = $2
        ORDER BY position ASC, created_at ASC
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    let item_types = if board.allowed_item_types.is_empty() {
        sqlx::query_as::<_, OrganizationItemType>(
            r#"
            SELECT
                id, organization_id, slug, label, color, icon,
                show_bug_fields, show_story_points, show_deal_fields, show_due_date,
                contact_field_label, is_system, position, created_at
            FROM organization_item_types
            WHERE organization_id = $1
            ORDER BY position ASC, created_at ASC
            "#,
        )
        .bind(auth.organization_id)
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query_as::<_, OrganizationItemType>(
            r#"
            SELECT
                id, organization_id, slug, label, color, icon,
                show_bug_fields, show_story_points, show_deal_fields, show_due_date,
                contact_field_label, is_system, position, created_at
            FROM organization_item_types
            WHERE organization_id = $1 AND slug = ANY($2)
            ORDER BY position ASC, created_at ASC
            "#,
        )
        .bind(auth.organization_id)
        .bind(&board.allowed_item_types)
        .fetch_all(&state.db)
        .await?
    };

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
        custom_fields,
        item_types,
        untriaged_feedback_count,
        total_feedback_count,
    }))
}

pub fn format_release_notes_markdown_with_groups(
    board_name: &str,
    build_version: Option<&str>,
    sprint_name: Option<&str>,
    bugs: &[Item],
    tasks: &[Item],
    deals: &[Item],
    custom_groups: &[&ReleaseNotesTypeGroup],
) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Release Notes — {board_name}\n"));
    if let Some(bv) = build_version {
        out.push_str(&format!("- **Build:** `{bv}`\n"));
    }
    if let Some(sn) = sprint_name {
        out.push_str(&format!("- **Sprint:** {sn}\n"));
    }
    out.push('\n');

    let has_custom = custom_groups.iter().any(|g| !g.items.is_empty());
    if bugs.is_empty() && tasks.is_empty() && deals.is_empty() && !has_custom {
        out.push_str("_No completed items matched the selected filters._\n");
        return out;
    }

    if !bugs.is_empty() {
        out.push_str("## Bug Fixes\n");
        for bug in bugs {
            let sev = bug
                .severity
                .as_deref()
                .map(|s| format!(" [{s}]"))
                .unwrap_or_default();
            let reports = if bug.feedback_count > 0 {
                format!(
                    " ({} player {})",
                    bug.feedback_count,
                    if bug.feedback_count == 1 {
                        "report"
                    } else {
                        "reports"
                    }
                )
            } else {
                String::new()
            };
            out.push_str(&format!("- {}{sev}{reports}\n", bug.title));
        }
        out.push('\n');
    }

    if !tasks.is_empty() {
        out.push_str("## Features & Tasks\n");
        for task in tasks {
            let pts = task
                .story_points
                .map(|p| format!(" ({p} pts)"))
                .unwrap_or_default();
            out.push_str(&format!("- {}{pts}\n", task.title));
        }
        out.push('\n');
    }

    if !deals.is_empty() {
        out.push_str("## Deals & Milestones\n");
        for deal in deals {
            let contact = deal
                .deal_contact
                .as_deref()
                .map(|c| format!(" — {c}"))
                .unwrap_or_default();
            out.push_str(&format!("- {}{contact}\n", deal.title));
        }
        out.push('\n');
    }

    for group in custom_groups {
        if group.items.is_empty() {
            continue;
        }
        out.push_str(&format!("## {}\n", group.label));
        for item in &group.items {
            let contact = item
                .deal_contact
                .as_deref()
                .map(|c| format!(" — {c}"))
                .unwrap_or_default();
            out.push_str(&format!("- {}{contact}\n", item.title));
        }
        out.push('\n');
    }

    out.trim_end().to_string() + "\n"
}

pub fn format_release_notes_markdown(
    board_name: &str,
    build_version: Option<&str>,
    sprint_name: Option<&str>,
    bugs: &[Item],
    tasks: &[Item],
    deals: &[Item],
) -> String {
    format_release_notes_markdown_with_groups(
        board_name,
        build_version,
        sprint_name,
        bugs,
        tasks,
        deals,
        &[],
    )
}

pub async fn get_release_notes(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Query(query): Query<ReleaseNotesQuery>,
) -> AppResult<Json<ReleaseNotesResponse>> {
    ensure_board_access(&state.db, &auth, board_id).await?;

    let board = sqlx::query_as::<_, Board>(
        r#"
        SELECT
            b.id, b.organization_id, b.name, b.description, b.gamification_enabled,
            b.category_id, b.visibility, b.default_item_type,
            COALESCE(
                ARRAY(
                    SELECT bt.team_id
                    FROM board_teams bt
                    WHERE bt.board_id = b.id AND bt.organization_id = b.organization_id
                    ORDER BY bt.team_id
                ),
                ARRAY[]::UUID[]
            ) AS allowed_team_ids,
            COALESCE(
                ARRAY(
                    SELECT bm.user_id
                    FROM board_members bm
                    WHERE bm.board_id = b.id AND bm.organization_id = b.organization_id
                    ORDER BY bm.user_id
                ),
                ARRAY[]::UUID[]
            ) AS allowed_user_ids,
            COALESCE(
                ARRAY(
                    SELECT bit.item_type_slug
                    FROM board_item_types bit
                    WHERE bit.board_id = b.id AND bit.organization_id = b.organization_id
                    ORDER BY bit.item_type_slug
                ),
                ARRAY[]::TEXT[]
            ) AS allowed_item_types,
            b.created_at
        FROM boards b
        WHERE b.id = $1 AND b.organization_id = $2
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("board not found".to_string()))?;

    let build_version = query
        .build_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let sprint_name = match query.sprint_id {
        Some(sid) => {
            let name: Option<String> = sqlx::query_scalar(
                "SELECT name FROM sprints WHERE id = $1 AND board_id = $2 AND organization_id = $3",
            )
            .bind(sid)
            .bind(board_id)
            .bind(auth.organization_id)
            .fetch_optional(&state.db)
            .await?;
            if name.is_none() {
                return Err(AppError::NotFound("sprint not found".to_string()));
            }
            name
        }
        None => None,
    };

    let done_items = sqlx::query_as::<_, Item>(
        r#"
        SELECT
            i.id, i.organization_id, i.board_id, i.column_id, i.sprint_id, i.parent_item_id,
            i.assignee_user_id, i.assignee_team_id, i.item_type, i.title,
            i.description, i.priority, i.severity, i.build_version, i.story_points,
            i.deal_value_cents, i.deal_contact, i.due_date, i.color, i.custom_fields, i.position, i.feedback_count,
            i.created_by, i.completed_at, i.archived_at, i.created_at, i.updated_at
        FROM items i
        INNER JOIN columns c ON c.id = i.column_id AND c.organization_id = i.organization_id
        WHERE i.board_id = $1
          AND i.organization_id = $2
          AND i.archived_at IS NULL
          AND c.is_done_column = true
          AND ($3::TEXT IS NULL OR i.build_version = $3)
          AND ($4::UUID IS NULL OR i.sprint_id = $4)
        ORDER BY i.completed_at DESC NULLS LAST, i.updated_at DESC
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .bind(&build_version)
    .bind(query.sprint_id)
    .fetch_all(&state.db)
    .await?;

    let org_types = sqlx::query_as::<_, OrganizationItemType>(
        r#"
        SELECT
            id, organization_id, slug, label, color, icon,
            show_bug_fields, show_story_points, show_deal_fields, show_due_date,
            contact_field_label, is_system, position, created_at
        FROM organization_item_types
        WHERE organization_id = $1
        ORDER BY position ASC, created_at ASC
        "#,
    )
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    let mut bugs = Vec::new();
    let mut tasks = Vec::new();
    let mut deals = Vec::new();
    let mut grouped_map: HashMap<String, Vec<Item>> = HashMap::new();

    for item in done_items {
        grouped_map
            .entry(item.item_type.clone())
            .or_default()
            .push(item.clone());
        match item.item_type.as_str() {
            "bug" => bugs.push(item),
            "task" => tasks.push(item),
            "deal" => deals.push(item),
            _ => {}
        }
    }

    let mut by_type: Vec<ReleaseNotesTypeGroup> = Vec::new();
    for t in &org_types {
        if let Some(items) = grouped_map.remove(&t.slug) {
            if !items.is_empty() {
                by_type.push(ReleaseNotesTypeGroup {
                    item_type: t.slug.clone(),
                    label: t.label.clone(),
                    items,
                });
            }
        }
    }
    for (slug, items) in grouped_map {
        if !items.is_empty() {
            by_type.push(ReleaseNotesTypeGroup {
                label: slug.clone(),
                item_type: slug,
                items,
            });
        }
    }

    let custom_groups: Vec<&ReleaseNotesTypeGroup> = by_type
        .iter()
        .filter(|g| !matches!(g.item_type.as_str(), "bug" | "task" | "deal"))
        .collect();

    let markdown = format_release_notes_markdown_with_groups(
        &board.name,
        build_version.as_deref(),
        sprint_name.as_deref(),
        &bugs,
        &tasks,
        &deals,
        &custom_groups,
    );

    Ok(Json(ReleaseNotesResponse {
        board_id: board.id,
        board_name: board.name,
        build_version,
        sprint_id: query.sprint_id,
        sprint_name,
        bugs,
        tasks,
        deals,
        by_type,
        markdown,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn sample_item(item_type: &str, title: &str) -> Item {
        let now = Utc::now();
        Item {
            id: Uuid::new_v4(),
            organization_id: Uuid::new_v4(),
            board_id: Uuid::new_v4(),
            column_id: Uuid::new_v4(),
            sprint_id: None,
            parent_item_id: None,
            assignee_user_id: None,
            assignee_team_id: None,
            item_type: item_type.to_string(),
            title: title.to_string(),
            description: None,
            priority: "medium".to_string(),
            severity: if item_type == "bug" {
                Some("blocker".to_string())
            } else {
                None
            },
            build_version: Some("v0.4.2-alpha".to_string()),
            story_points: Some(3),
            deal_value_cents: None,
            deal_contact: if item_type == "deal" {
                Some("partner@example.com".to_string())
            } else {
                None
            },
            due_date: None,
            color: None,
            custom_fields: serde_json::json!({}),
            position: 0,
            feedback_count: if item_type == "bug" { 2 } else { 0 },
            created_by: None,
            completed_at: Some(now),
            archived_at: None,
            created_at: now,
            updated_at: now,
            subtask_total: 0,
            subtask_done: 0,
            open_blocker_count: 0,
            blocking_count: 0,
        }
    }

    #[test]
    fn release_notes_markdown_groups_by_type() {
        let bugs = vec![sample_item("bug", "Fix save corruption")];
        let tasks = vec![sample_item("task", "Add controller presets")];
        let deals = vec![sample_item("deal", "Prototype grant")];

        let md = format_release_notes_markdown(
            "Clockwork Orchard",
            Some("v0.4.2-alpha"),
            Some("Sprint 4"),
            &bugs,
            &tasks,
            &deals,
        );

        assert!(md.contains("# Release Notes — Clockwork Orchard"));
        assert!(md.contains("- **Build:** `v0.4.2-alpha`"));
        assert!(md.contains("- **Sprint:** Sprint 4"));
        assert!(md.contains("## Bug Fixes\n- Fix save corruption [blocker] (2 player reports)"));
        assert!(md.contains("## Features & Tasks\n- Add controller presets (3 pts)"));
        assert!(md.contains("## Deals & Milestones\n- Prototype grant — partner@example.com"));
    }

    #[test]
    fn release_notes_markdown_renders_custom_item_type_groups() {
        let mut candidate = sample_item("candidate", "Senior Graphics Engineer — Taylor");
        candidate.deal_contact = Some("taylor@example.org".to_string());
        let custom_group = ReleaseNotesTypeGroup {
            item_type: "candidate".to_string(),
            label: "Candidate".to_string(),
            items: vec![candidate],
        };

        let md = format_release_notes_markdown_with_groups(
            "HR — Hiring",
            None,
            None,
            &[],
            &[],
            &[],
            &[&custom_group],
        );

        assert!(md.contains("# Release Notes — HR — Hiring"));
        assert!(
            md.contains("## Candidate\n- Senior Graphics Engineer — Taylor — taylor@example.org")
        );
    }
}
