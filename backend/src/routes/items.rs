use std::collections::{HashSet, VecDeque};

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, AuthUser},
    communication::{record_communication_revision_tx, RevisionInsert},
    error::{AppError, AppResult},
    models::{
        deserialize_double_option, validate_optional_accent_color, BoardCustomField, FeedbackEntry,
        Item,
    },
    notifications::{
        handle_assignment_transition_tx, mark_team_unassigned_notifications_read_tx,
        AssignmentTransition,
    },
    routes::{
        custom_fields::validate_custom_fields, item_types::validate_board_item_type_tx,
        sprints::recalculate_active_sprint_snapshot,
    },
    AppState,
};

const VALID_PRIORITIES: &[&str] = &["low", "medium", "high", "critical"];
const VALID_SEVERITIES: &[&str] = &["cosmetic", "minor", "major", "blocker"];
pub const MAX_SUBTASK_DEPTH: usize = 3;

#[derive(Deserialize)]
pub struct CreateItemRequest {
    pub column_id: Option<Uuid>,
    pub sprint_id: Option<Uuid>,
    pub parent_item_id: Option<Uuid>,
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
    pub due_date: Option<NaiveDate>,
    pub color: Option<String>,
    pub custom_fields: Option<Value>,
}

#[derive(Deserialize)]
pub struct UpdateItemRequest {
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub sprint_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub parent_item_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub assignee_user_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub assignee_team_id: Option<Option<Uuid>>,
    pub item_type: Option<String>,
    pub title: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub description: Option<Option<String>>,
    pub priority: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub severity: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub build_version: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub story_points: Option<Option<i32>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub deal_value_cents: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub deal_contact: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub due_date: Option<Option<NaiveDate>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub color: Option<Option<String>>,
    pub custom_fields: Option<Value>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct SubtaskItem {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub column_id: Uuid,
    pub column_name: String,
    pub is_done_column: bool,
    pub parent_item_id: Option<Uuid>,
    pub assignee_user_id: Option<Uuid>,
    pub assignee_display_name: Option<String>,
    pub assignee_team_id: Option<Uuid>,
    pub assignee_team_name: Option<String>,
    pub item_type: String,
    pub title: String,
    pub priority: String,
    pub due_date: Option<NaiveDate>,
    pub position: i32,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubtasksResponse {
    pub parent_item_id: Uuid,
    pub subtask_total: i64,
    pub subtask_done: i64,
    pub subtasks: Vec<SubtaskItem>,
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

async fn load_board_custom_fields_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    board_id: Uuid,
) -> AppResult<Vec<BoardCustomField>> {
    let defs = sqlx::query_as::<_, BoardCustomField>(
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
    .bind(organization_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(defs)
}

/// Validates `parent_item_id` for linked subtasks:
/// - Parent must belong to the same `organization_id` and `board_id`.
/// - Rejects self-parenting and cycles (ancestor walk).
/// - Enforces max nesting depth of 3 levels (root=1, child=2, grandchild=3),
///   accounting for any existing descendants beneath `current_item_id` when reparenting.
async fn validate_parent_item_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    board_id: Uuid,
    current_item_id: Option<Uuid>,
    parent_item_id: Uuid,
) -> AppResult<()> {
    if current_item_id == Some(parent_item_id) {
        return Err(AppError::BadRequest(
            "an item cannot be its own parent".to_string(),
        ));
    }

    // Verify immediate parent belongs to the same org and board.
    let parent_row: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT board_id, parent_item_id FROM items WHERE id = $1 AND organization_id = $2",
    )
    .bind(parent_item_id)
    .bind(organization_id)
    .fetch_optional(&mut **tx)
    .await?;

    let Some((parent_board_id, mut cursor)) = parent_row else {
        return Err(AppError::BadRequest(
            "parent_item_id does not belong to this board".to_string(),
        ));
    };

    if parent_board_id != board_id {
        return Err(AppError::BadRequest(
            "parent_item_id must belong to the same board".to_string(),
        ));
    }

    // Walk ancestors of parent_item_id.
    // parent_depth = 1 if parent has no parent (root), 2 if parent has a parent, etc.
    let mut visited = HashSet::new();
    visited.insert(parent_item_id);
    let mut parent_depth: usize = 1;

    while let Some(anc_id) = cursor {
        if current_item_id == Some(anc_id) {
            return Err(AppError::BadRequest(
                "circular parent_item_id relationship is not allowed".to_string(),
            ));
        }
        if !visited.insert(anc_id) {
            return Err(AppError::BadRequest(
                "circular parent_item_id relationship detected".to_string(),
            ));
        }
        parent_depth += 1;
        if parent_depth >= MAX_SUBTASK_DEPTH {
            return Err(AppError::BadRequest(format!(
                "subtask nesting depth cannot exceed {MAX_SUBTASK_DEPTH} levels"
            )));
        }

        let next_parent: Option<Option<Uuid>> = sqlx::query_scalar(
            "SELECT parent_item_id FROM items WHERE id = $1 AND organization_id = $2",
        )
        .bind(anc_id)
        .bind(organization_id)
        .fetch_optional(&mut **tx)
        .await?;

        cursor = next_parent.flatten();
    }

    // If reparenting an existing item that already has descendants, compute subtree height below it.
    let mut descendant_height: usize = 0;
    if let Some(cur_id) = current_item_id {
        let mut queue: VecDeque<(Uuid, usize)> = VecDeque::new();
        queue.push_back((cur_id, 0));
        let mut seen_desc = HashSet::new();
        seen_desc.insert(cur_id);

        while let Some((node_id, rel_depth)) = queue.pop_front() {
            let children: Vec<Uuid> = sqlx::query_scalar(
                "SELECT id FROM items WHERE parent_item_id = $1 AND organization_id = $2 AND board_id = $3",
            )
            .bind(node_id)
            .bind(organization_id)
            .bind(board_id)
            .fetch_all(&mut **tx)
            .await?;

            for child_id in children {
                if child_id == parent_item_id {
                    return Err(AppError::BadRequest(
                        "circular parent_item_id relationship is not allowed".to_string(),
                    ));
                }
                if seen_desc.insert(child_id) {
                    let next_depth = rel_depth + 1;
                    descendant_height = descendant_height.max(next_depth);
                    if parent_depth + 1 + descendant_height > MAX_SUBTASK_DEPTH {
                        return Err(AppError::BadRequest(format!(
                            "subtask nesting depth cannot exceed {MAX_SUBTASK_DEPTH} levels"
                        )));
                    }
                    queue.push_back((child_id, next_depth));
                }
            }
        }
    }

    if parent_depth + 1 + descendant_height > MAX_SUBTASK_DEPTH {
        return Err(AppError::BadRequest(format!(
            "subtask nesting depth cannot exceed {MAX_SUBTASK_DEPTH} levels"
        )));
    }

    Ok(())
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

    let color = validate_optional_accent_color(payload.color.as_deref())?;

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

    let item_type = match payload
        .item_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(t) => t.to_string(),
        None => {
            let board_default: Option<String> = sqlx::query_scalar(
                "SELECT default_item_type FROM boards WHERE id = $1 AND organization_id = $2",
            )
            .bind(board_id)
            .bind(auth.organization_id)
            .fetch_one(&mut *tx)
            .await?;
            board_default.unwrap_or_else(|| "task".to_string())
        }
    };
    validate_board_item_type_tx(&mut tx, auth.organization_id, board_id, &item_type).await?;

    if let Some(parent_id) = payload.parent_item_id {
        validate_parent_item_tx(&mut tx, auth.organization_id, board_id, None, parent_id).await?;
    }

    let field_defs = load_board_custom_fields_tx(&mut tx, auth.organization_id, board_id).await?;
    let incoming_cf = payload.custom_fields.unwrap_or_else(|| json!({}));
    let validated_custom_fields = validate_custom_fields(&field_defs, None, &incoming_cf)?;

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
            id, organization_id, board_id, column_id, sprint_id, parent_item_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, story_points,
            deal_value_cents, deal_contact, due_date, color, custom_fields,
            position, created_by, completed_at
        )
        VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
            $11, $12, $13, $14, $15,
            $16, $17, $18, $19, $20,
            $21, $22,
            CASE WHEN $23 THEN now() ELSE NULL END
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
    .bind(board_id)
    .bind(column_id)
    .bind(payload.sprint_id)
    .bind(payload.parent_item_id)
    .bind(payload.assignee_user_id)
    .bind(payload.assignee_team_id)
    .bind(&item_type)
    .bind(&title)
    .bind(&description)
    .bind(priority)
    .bind(&severity)
    .bind(&build_version)
    .bind(payload.story_points)
    .bind(payload.deal_value_cents)
    .bind(&deal_contact)
    .bind(payload.due_date)
    .bind(&color)
    .bind(&validated_custom_fields)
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
            outbound_public_base_url: Some(&state.public_base_url),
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
            deal_value_cents, deal_contact, due_date, color, custom_fields, position, feedback_count,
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
        Some(t) => {
            let trimmed = t.trim().to_string();
            validate_board_item_type_tx(&mut tx, auth.organization_id, existing.board_id, &trimmed)
                .await?;
            trimmed
        }
        None => existing.item_type,
    };

    let next_parent_item_id = match payload.parent_item_id {
        Some(Some(parent_id)) => {
            validate_parent_item_tx(
                &mut tx,
                auth.organization_id,
                existing.board_id,
                Some(existing.id),
                parent_id,
            )
            .await?;
            Some(parent_id)
        }
        Some(None) => None,
        None => existing.parent_item_id,
    };

    let next_due_date = match payload.due_date {
        Some(opt) => opt,
        None => existing.due_date,
    };

    let next_custom_fields = match payload.custom_fields {
        Some(incoming_cf) => {
            let field_defs =
                load_board_custom_fields_tx(&mut tx, auth.organization_id, existing.board_id)
                    .await?;
            validate_custom_fields(&field_defs, Some(&existing.custom_fields), &incoming_cf)?
        }
        None => existing.custom_fields,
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

    let next_color = match payload.color {
        Some(opt) => validate_optional_accent_color(opt.as_deref())?,
        None => existing.color.clone(),
    };

    let updated = sqlx::query_as::<_, Item>(
        r#"
        UPDATE items
        SET
            sprint_id = $1,
            parent_item_id = $2,
            assignee_user_id = $3,
            assignee_team_id = $4,
            item_type = $5,
            title = $6,
            description = $7,
            priority = $8,
            severity = $9,
            build_version = $10,
            story_points = $11,
            deal_value_cents = $12,
            deal_contact = $13,
            due_date = $14,
            color = $15,
            custom_fields = $16,
            updated_at = now()
        WHERE id = $17 AND organization_id = $18
        RETURNING
            id, organization_id, board_id, column_id, sprint_id, parent_item_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, story_points,
            deal_value_cents, deal_contact, due_date, color, custom_fields, position, feedback_count,
            created_by, completed_at, archived_at, created_at, updated_at
        "#,
    )
    .bind(next_sprint_id)
    .bind(next_parent_item_id)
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
    .bind(next_due_date)
    .bind(&next_color)
    .bind(&next_custom_fields)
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
            outbound_public_base_url: Some(&state.public_base_url),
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
            deal_value_cents, deal_contact, due_date, color, custom_fields, position, feedback_count,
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
            deal_value_cents, deal_contact, due_date, color, custom_fields, position, feedback_count,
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

pub async fn list_item_subtasks(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
) -> AppResult<Json<SubtasksResponse>> {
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

    let subtasks = sqlx::query_as::<_, SubtaskItem>(
        r#"
        SELECT
            i.id,
            i.organization_id,
            i.board_id,
            i.column_id,
            c.name AS column_name,
            c.is_done_column,
            i.parent_item_id,
            i.assignee_user_id,
            u.display_name AS assignee_display_name,
            i.assignee_team_id,
            t.name AS assignee_team_name,
            i.item_type,
            i.title,
            i.priority,
            i.due_date,
            i.position,
            i.completed_at,
            i.created_at,
            i.updated_at
        FROM items i
        INNER JOIN columns c ON c.id = i.column_id AND c.organization_id = i.organization_id
        LEFT JOIN users u ON u.id = i.assignee_user_id
        LEFT JOIN teams t ON t.id = i.assignee_team_id AND t.organization_id = i.organization_id
        WHERE i.parent_item_id = $1
          AND i.organization_id = $2
          AND i.board_id = $3
          AND i.archived_at IS NULL
        ORDER BY c.is_done_column ASC, c.position ASC, i.position ASC, i.created_at ASC
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .bind(board_id)
    .fetch_all(&state.db)
    .await?;

    let subtask_total = subtasks.len() as i64;
    let subtask_done = subtasks.iter().filter(|s| s.is_done_column).count() as i64;

    Ok(Json(SubtasksResponse {
        parent_item_id: item_id,
        subtask_total,
        subtask_done,
        subtasks,
    }))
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
            deal_value_cents, deal_contact, due_date, color, custom_fields, position, feedback_count,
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
            deal_value_cents, deal_contact, due_date, color, custom_fields, position, feedback_count,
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

    let existing: Option<(Uuid, Uuid, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        r#"
        SELECT board_id, column_id, sprint_id, assignee_team_id
        FROM items
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?;

    let (board_id, column_id, sprint_id, assignee_team_id) =
        existing.ok_or_else(|| AppError::NotFound("item not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, board_id)
        .await
        .map_err(|_| AppError::NotFound("item not found".to_string()))?;

    // Deterministic delete authorization:
    // Allowed for org owner, org admin (with board access), or the designated leader
    // of the team currently assigned to this card.
    if !auth.is_org_admin() {
        let is_assigned_team_leader: bool = if let Some(team_id) = assignee_team_id {
            sqlx::query_scalar(
                r#"
                SELECT EXISTS(
                    SELECT 1
                    FROM teams
                    WHERE id = $1
                      AND organization_id = $2
                      AND leader_user_id = $3
                )
                "#,
            )
            .bind(team_id)
            .bind(auth.organization_id)
            .bind(auth.user_id)
            .fetch_one(&mut *tx)
            .await?
        } else {
            false
        };

        if !is_assigned_team_leader {
            return Err(AppError::Forbidden(
                "only organization owners, admins, or the assigned team leader can delete this card"
                    .to_string(),
            ));
        }
    }

    // Preserve audit evidence for any non-deleted comments before the item (and its comments) are deleted.
    let active_comments: Vec<(Uuid, String)> = sqlx::query_as(
        r#"
        SELECT id, body
        FROM item_comments
        WHERE item_id = $1 AND organization_id = $2 AND deleted_at IS NULL
        ORDER BY created_at ASC
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_all(&mut *tx)
    .await?;

    for (comment_id, comment_body) in active_comments {
        record_communication_revision_tx(
            &mut tx,
            RevisionInsert {
                organization_id: auth.organization_id,
                board_id,
                entity_type: "item_comment",
                entity_id: comment_id,
                item_id: Some(item_id),
                action: "deleted",
                actor_user_id: Some(auth.user_id),
                previous_body: Some(&comment_body),
                new_body: None,
                reason: Some("parent_item_deleted"),
            },
        )
        .await?;
    }

    // Audit-safe soft-delete any active attachments on this item before ON DELETE SET NULL clears item_id.
    sqlx::query(
        r#"
        UPDATE attachments
        SET deleted_at = now(), deleted_by = $1
        WHERE item_id = $2 AND organization_id = $3 AND deleted_at IS NULL
        "#,
    )
    .bind(auth.user_id)
    .bind(item_id)
    .bind(auth.organization_id)
    .execute(&mut *tx)
    .await?;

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
