use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, AuthUser},
    error::{AppError, AppResult},
    models::{FeedbackEntry, Item},
    notifications::{
        handle_assignment_transition_tx, mark_team_unassigned_notifications_read_tx,
        AssignmentTransition,
    },
    routes::sprints::recalculate_active_sprint_snapshot,
    AppState,
};

const VALID_ITEM_TYPES: &[&str] = &["task", "bug", "deal"];
const VALID_PRIORITIES: &[&str] = &["low", "medium", "high", "critical"];
const VALID_SEVERITIES: &[&str] = &["cosmetic", "minor", "major", "blocker"];

#[derive(Deserialize)]
pub struct CreateItemRequest {
    pub column_id: Option<Uuid>,
    pub sprint_id: Option<Uuid>,
    pub assignee_user_id: Option<Uuid>,
    pub assignee_team_id: Option<Uuid>,
    pub item_type: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub priority: Option<String>,
    pub severity: Option<String>,
    pub build_version: Option<String>,
    pub story_points: Option<i32>,
    pub deal_value_cents: Option<i64>,
    pub deal_contact: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateItemRequest {
    pub sprint_id: Option<Option<Uuid>>,
    pub assignee_user_id: Option<Option<Uuid>>,
    pub assignee_team_id: Option<Option<Uuid>>,
    pub item_type: Option<String>,
    pub title: Option<String>,
    pub description: Option<Option<String>>,
    pub priority: Option<String>,
    pub severity: Option<Option<String>>,
    pub build_version: Option<Option<String>>,
    pub story_points: Option<Option<i32>>,
    pub deal_value_cents: Option<Option<i64>>,
    pub deal_contact: Option<Option<String>>,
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

    if let Some(points) = payload.story_points {
        if points < 0 {
            return Err(AppError::BadRequest(
                "story_points must be non-negative".to_string(),
            ));
        }
    }

    if let Some(cents) = payload.deal_value_cents {
        if cents < 0 {
            return Err(AppError::BadRequest(
                "deal_value_cents must be non-negative".to_string(),
            ));
        }
    }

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

    let deal_contact = payload
        .deal_contact
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut tx = state.db.begin().await?;

    ensure_board_access(&mut *tx, &auth, board_id).await?;

    if let Some(sprint_id) = payload.sprint_id {
        let sprint_ok: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sprints WHERE id = $1 AND board_id = $2 AND organization_id = $3)",
        )
        .bind(sprint_id)
        .bind(board_id)
        .bind(auth.organization_id)
        .fetch_one(&mut *tx)
        .await?;
        if !sprint_ok {
            return Err(AppError::BadRequest(
                "sprint does not belong to this board".to_string(),
            ));
        }
    }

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

    let (column_id, col_is_done): (Uuid, bool) = match payload.column_id {
        Some(col_id) => sqlx::query_as::<_, (Uuid, bool)>(
            r#"
            SELECT id, is_done_column
            FROM columns
            WHERE id = $1 AND board_id = $2 AND organization_id = $3
            "#,
        )
        .bind(col_id)
        .bind(board_id)
        .bind(auth.organization_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::BadRequest("column does not belong to this board".to_string()))?,
        None => sqlx::query_as::<_, (Uuid, bool)>(
            r#"
            SELECT id, is_done_column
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
            id, organization_id, board_id, column_id, sprint_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, story_points,
            deal_value_cents, deal_contact, position, created_by, completed_at
        )
        VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9,
            $10, $11, $12, $13, $14,
            $15, $16, $17, $18,
            CASE WHEN $19 THEN now() ELSE NULL END
        )
        RETURNING
            id, organization_id, board_id, column_id, sprint_id, parent_item_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, story_points,
            deal_value_cents, deal_contact, due_date, custom_fields, position, feedback_count,
            created_by, completed_at, archived_at, created_at, updated_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(column_id)
    .bind(payload.sprint_id)
    .bind(payload.assignee_user_id)
    .bind(payload.assignee_team_id)
    .bind(item_type)
    .bind(&title)
    .bind(&description)
    .bind(priority)
    .bind(&severity)
    .bind(&build_version)
    .bind(payload.story_points)
    .bind(payload.deal_value_cents)
    .bind(&deal_contact)
    .bind(next_position)
    .bind(auth.user_id)
    .bind(col_is_done)
    .fetch_one(&mut *tx)
    .await?;

    if let Some(sprint_id) = item.sprint_id {
        recalculate_active_sprint_snapshot(&mut tx, auth.organization_id, sprint_id).await?;
    }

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
        },
    )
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
    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, Item>(
        r#"
        SELECT
            id, organization_id, board_id, column_id, sprint_id, parent_item_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, story_points,
            deal_value_cents, deal_contact, due_date, custom_fields, position, feedback_count,
            created_by, completed_at, archived_at, created_at, updated_at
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

    ensure_board_access(&mut *tx, &auth, existing.board_id)
        .await
        .map_err(|_| AppError::NotFound("item not found".to_string()))?;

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

    let next_sprint_id = match payload.sprint_id {
        Some(Some(sprint_id)) => {
            let sprint_ok: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM sprints WHERE id = $1 AND board_id = $2 AND organization_id = $3)",
            )
            .bind(sprint_id)
            .bind(existing.board_id)
            .bind(auth.organization_id)
            .fetch_one(&mut *tx)
            .await?;
            if !sprint_ok {
                return Err(AppError::BadRequest(
                    "sprint does not belong to this board".to_string(),
                ));
            }
            Some(sprint_id)
        }
        Some(None) => None,
        None => existing.sprint_id,
    };

    let next_assignee_user_id = match payload.assignee_user_id {
        Some(Some(uid)) => {
            let user_ok: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM organization_members WHERE organization_id = $1 AND user_id = $2)",
            )
            .bind(auth.organization_id)
            .bind(uid)
            .fetch_one(&mut *tx)
            .await?;
            if !user_ok {
                return Err(AppError::BadRequest(
                    "assignee_user_id does not belong to this organization".to_string(),
                ));
            }
            Some(uid)
        }
        Some(None) => None,
        None => existing.assignee_user_id,
    };

    let next_assignee_team_id = match payload.assignee_team_id {
        Some(Some(tid)) => {
            let team_ok: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM teams WHERE id = $1 AND organization_id = $2)",
            )
            .bind(tid)
            .bind(auth.organization_id)
            .fetch_one(&mut *tx)
            .await?;
            if !team_ok {
                return Err(AppError::BadRequest(
                    "assignee_team_id does not belong to this organization".to_string(),
                ));
            }
            Some(tid)
        }
        Some(None) => None,
        None => existing.assignee_team_id,
    };

    let next_story_points = match payload.story_points {
        Some(Some(pts)) => {
            if pts < 0 {
                return Err(AppError::BadRequest(
                    "story_points must be non-negative".to_string(),
                ));
            }
            Some(pts)
        }
        Some(None) => None,
        None => existing.story_points,
    };

    let next_deal_value_cents = match payload.deal_value_cents {
        Some(Some(cents)) => {
            if cents < 0 {
                return Err(AppError::BadRequest(
                    "deal_value_cents must be non-negative".to_string(),
                ));
            }
            Some(cents)
        }
        Some(None) => None,
        None => existing.deal_value_cents,
    };

    let next_deal_contact = match payload.deal_contact {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.deal_contact,
    };

    let updated = sqlx::query_as::<_, Item>(
        r#"
        UPDATE items
        SET
            sprint_id = $1,
            assignee_user_id = $2,
            assignee_team_id = $3,
            item_type = $4,
            title = $5,
            description = $6,
            priority = $7,
            severity = $8,
            build_version = $9,
            story_points = $10,
            deal_value_cents = $11,
            deal_contact = $12,
            updated_at = now()
        WHERE id = $13 AND organization_id = $14
        RETURNING
            id, organization_id, board_id, column_id, sprint_id, parent_item_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, story_points,
            deal_value_cents, deal_contact, due_date, custom_fields, position, feedback_count,
            created_by, completed_at, archived_at, created_at, updated_at
        "#,
    )
    .bind(next_sprint_id)
    .bind(next_assignee_user_id)
    .bind(next_assignee_team_id)
    .bind(&next_item_type)
    .bind(&next_title)
    .bind(&next_description)
    .bind(&next_priority)
    .bind(&next_severity)
    .bind(&next_build_version)
    .bind(next_story_points)
    .bind(next_deal_value_cents)
    .bind(&next_deal_contact)
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    if existing.sprint_id != updated.sprint_id || existing.story_points != updated.story_points {
        if let Some(prev_sprint) = existing.sprint_id {
            recalculate_active_sprint_snapshot(&mut tx, auth.organization_id, prev_sprint).await?;
        }
        if let Some(new_sprint) = updated.sprint_id {
            if Some(new_sprint) != existing.sprint_id {
                recalculate_active_sprint_snapshot(&mut tx, auth.organization_id, new_sprint)
                    .await?;
            }
        }
    }

    handle_assignment_transition_tx(
        &mut tx,
        state.notification_sink.as_ref(),
        AssignmentTransition {
            organization_id: auth.organization_id,
            board_id: updated.board_id,
            item_id: updated.id,
            item_title: &updated.title,
            actor_user_id: auth.user_id,
            actor_display_name: &auth.display_name,
            prev_team_id: existing.assignee_team_id,
            prev_user_id: existing.assignee_user_id,
            next_team_id: updated.assignee_team_id,
            next_user_id: updated.assignee_user_id,
        },
    )
    .await?;

    tx.commit().await?;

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
            id, organization_id, board_id, column_id, sprint_id, parent_item_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, story_points,
            deal_value_cents, deal_contact, due_date, custom_fields, position, feedback_count,
            created_by, completed_at, archived_at, created_at, updated_at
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

    ensure_board_access(&mut *tx, &auth, item.board_id)
        .await
        .map_err(|_| AppError::NotFound("item not found".to_string()))?;

    let target_is_done: bool = sqlx::query_scalar(
        r#"
        SELECT is_done_column
        FROM columns
        WHERE id = $1 AND board_id = $2 AND organization_id = $3
        "#,
    )
    .bind(payload.target_column_id)
    .bind(item.board_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| {
        AppError::BadRequest("target_column_id does not belong to this board".to_string())
    })?;

    let source_is_done: bool = sqlx::query_scalar(
        r#"
        SELECT is_done_column
        FROM columns
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(item.column_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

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
                if target_is_done && !source_is_done {
                    sqlx::query(
                        r#"
                        UPDATE items
                        SET column_id = $1, position = $2, completed_at = now(), updated_at = now()
                        WHERE id = $3 AND organization_id = $4
                        "#,
                    )
                    .bind(target_column_id)
                    .bind(idx as i32)
                    .bind(id)
                    .bind(auth.organization_id)
                    .execute(&mut *tx)
                    .await?;
                } else if target_is_done && source_is_done {
                    sqlx::query(
                        r#"
                        UPDATE items
                        SET column_id = $1, position = $2, completed_at = COALESCE(completed_at, now()), updated_at = now()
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
                        r#"
                        UPDATE items
                        SET column_id = $1, position = $2, completed_at = NULL, updated_at = now()
                        WHERE id = $3 AND organization_id = $4
                        "#,
                    )
                    .bind(target_column_id)
                    .bind(idx as i32)
                    .bind(id)
                    .bind(auth.organization_id)
                    .execute(&mut *tx)
                    .await?;
                }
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

    if let Some(sprint_id) = item.sprint_id {
        if target_is_done != source_is_done {
            recalculate_active_sprint_snapshot(&mut tx, auth.organization_id, sprint_id).await?;
        }
    }

    if target_is_done && !source_is_done {
        if let Some(team_id) = item.assignee_team_id {
            mark_team_unassigned_notifications_read_tx(
                &mut tx,
                auth.organization_id,
                item_id,
                team_id,
            )
            .await?;
        }
    }

    let moved = sqlx::query_as::<_, Item>(
        r#"
        SELECT
            id, organization_id, board_id, column_id, sprint_id, parent_item_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, story_points,
            deal_value_cents, deal_contact, due_date, custom_fields, position, feedback_count,
            created_by, completed_at, archived_at, created_at, updated_at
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

pub async fn list_item_feedback(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
) -> AppResult<Json<Vec<FeedbackEntry>>> {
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

    let entries = sqlx::query_as::<_, FeedbackEntry>(
        r#"
        SELECT
            id, organization_id, board_id, linked_item_id, status,
            source, reporter_label, summary, details, created_at
        FROM feedback_entries
        WHERE linked_item_id = $1 AND organization_id = $2
        ORDER BY created_at DESC
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(entries))
}

pub async fn archive_item(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
) -> AppResult<Json<Item>> {
    let mut tx = state.db.begin().await?;

    let board_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT board_id FROM items WHERE id = $1 AND organization_id = $2 FOR UPDATE",
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?;
    let board_id = board_id.ok_or_else(|| AppError::NotFound("item not found".to_string()))?;
    ensure_board_access(&mut *tx, &auth, board_id)
        .await
        .map_err(|_| AppError::NotFound("item not found".to_string()))?;

    let item = sqlx::query_as::<_, Item>(
        r#"
        UPDATE items
        SET archived_at = COALESCE(archived_at, now()), updated_at = now()
        WHERE id = $1 AND organization_id = $2
        RETURNING
            id, organization_id, board_id, column_id, sprint_id, parent_item_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, story_points,
            deal_value_cents, deal_contact, due_date, custom_fields, position, feedback_count,
            created_by, completed_at, archived_at, created_at, updated_at
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("item not found".to_string()))?;

    if let Some(team_id) = item.assignee_team_id {
        mark_team_unassigned_notifications_read_tx(&mut tx, auth.organization_id, item.id, team_id)
            .await?;
    }

    if let Some(sprint_id) = item.sprint_id {
        recalculate_active_sprint_snapshot(&mut tx, auth.organization_id, sprint_id).await?;
    }

    tx.commit().await?;
    Ok(Json(item))
}

pub async fn restore_item(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
) -> AppResult<Json<Item>> {
    let mut tx = state.db.begin().await?;

    let board_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT board_id FROM items WHERE id = $1 AND organization_id = $2 FOR UPDATE",
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?;
    let board_id = board_id.ok_or_else(|| AppError::NotFound("item not found".to_string()))?;
    ensure_board_access(&mut *tx, &auth, board_id)
        .await
        .map_err(|_| AppError::NotFound("item not found".to_string()))?;

    let item = sqlx::query_as::<_, Item>(
        r#"
        UPDATE items
        SET archived_at = NULL, updated_at = now()
        WHERE id = $1 AND organization_id = $2
        RETURNING
            id, organization_id, board_id, column_id, sprint_id, parent_item_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, story_points,
            deal_value_cents, deal_contact, due_date, custom_fields, position, feedback_count,
            created_by, completed_at, archived_at, created_at, updated_at
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("item not found".to_string()))?;

    if let Some(sprint_id) = item.sprint_id {
        recalculate_active_sprint_snapshot(&mut tx, auth.organization_id, sprint_id).await?;
    }

    tx.commit().await?;
    Ok(Json(item))
}

pub async fn delete_item(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let mut tx = state.db.begin().await?;

    let existing: Option<(Uuid, Uuid, Option<Uuid>)> = sqlx::query_as(
        r#"
        SELECT board_id, column_id, sprint_id
        FROM items
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?;

    let (board_id, column_id, sprint_id) =
        existing.ok_or_else(|| AppError::NotFound("item not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, board_id)
        .await
        .map_err(|_| AppError::NotFound("item not found".to_string()))?;

    // Return any linked feedback entries back to untriaged triage queue.
    sqlx::query(
        r#"
        UPDATE feedback_entries
        SET status = 'untriaged', linked_item_id = NULL
        WHERE linked_item_id = $1 AND organization_id = $2
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query("DELETE FROM items WHERE id = $1 AND organization_id = $2")
        .bind(item_id)
        .bind(auth.organization_id)
        .execute(&mut *tx)
        .await?;

    // Compact remaining positions in the column.
    let remaining_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT id
        FROM items
        WHERE column_id = $1 AND organization_id = $2
        ORDER BY position ASC, created_at ASC
        FOR UPDATE
        "#,
    )
    .bind(column_id)
    .bind(auth.organization_id)
    .fetch_all(&mut *tx)
    .await?;

    for (idx, id) in remaining_ids.into_iter().enumerate() {
        sqlx::query("UPDATE items SET position = $1 WHERE id = $2 AND organization_id = $3")
            .bind(idx as i32)
            .bind(id)
            .bind(auth.organization_id)
            .execute(&mut *tx)
            .await?;
    }

    if let Some(sid) = sprint_id {
        recalculate_active_sprint_snapshot(&mut tx, auth.organization_id, sid).await?;
    }

    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
