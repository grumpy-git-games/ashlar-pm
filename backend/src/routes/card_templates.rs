use std::collections::HashSet;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, ensure_board_manage_access, AuthUser},
    communication::{ensure_item_watcher_tx, load_board_accessible_user_ids_tx},
    error::{AppError, AppResult},
    models::{deserialize_double_option, validate_optional_accent_color, Item},
    notifications::{handle_assignment_transition_tx, AssignmentTransition, NotificationSink},
    routes::{
        item_types::validate_board_item_type_tx, sprints::recalculate_active_sprint_snapshot,
    },
    AppState,
};

const VALID_PRIORITIES: &[&str] = &["low", "medium", "high", "critical"];
pub const MAX_TEMPLATE_NAME_CHARS: usize = 100;
pub const MAX_TEMPLATE_TITLE_CHARS: usize = 200;
pub const MAX_PRESET_SUBTASKS: usize = 25;
pub const MAX_STORY_POINTS: i32 = 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetSubtask {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee_user_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee_team_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct CardTemplate {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub name: String,
    pub item_type: String,
    pub title_template: String,
    pub description: Option<String>,
    pub priority: String,
    pub default_column_id: Option<Uuid>,
    pub assignee_user_id: Option<Uuid>,
    pub assignee_team_id: Option<Uuid>,
    pub color: Option<String>,
    pub story_points: Option<i32>,
    pub custom_fields: Value,
    pub preset_subtasks: Value,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateCardTemplateRequest {
    pub name: String,
    pub item_type: String,
    pub title_template: String,
    pub description: Option<String>,
    pub priority: Option<String>,
    pub default_column_id: Option<Uuid>,
    pub assignee_user_id: Option<Uuid>,
    pub assignee_team_id: Option<Uuid>,
    pub color: Option<String>,
    pub story_points: Option<i32>,
    pub custom_fields: Option<Value>,
    pub preset_subtasks: Option<Vec<PresetSubtask>>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateCardTemplateRequest {
    pub name: Option<String>,
    pub item_type: Option<String>,
    pub title_template: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub description: Option<Option<String>>,
    pub priority: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub default_column_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub assignee_user_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub assignee_team_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub color: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub story_points: Option<Option<i32>>,
    pub custom_fields: Option<Value>,
    pub preset_subtasks: Option<Vec<PresetSubtask>>,
}

#[derive(Debug, Default, Deserialize)]
pub struct InstantiateCardTemplateRequest {
    pub column_id: Option<Uuid>,
    pub sprint_id: Option<Uuid>,
    pub due_date: Option<NaiveDate>,
    pub title_override: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct InstantiateCardTemplateResponse {
    pub item: Item,
    pub subtasks_created: usize,
}

fn validate_priority(priority: &str) -> AppResult<&str> {
    if VALID_PRIORITIES.contains(&priority) {
        Ok(priority)
    } else {
        Err(AppError::BadRequest(format!(
            "invalid priority: must be one of {}",
            VALID_PRIORITIES.join(", ")
        )))
    }
}

fn validate_name(raw: &str, max: usize, field: &str) -> AppResult<String> {
    let trimmed = raw.trim().to_string();
    let len = trimmed.chars().count();
    if len == 0 || len > max {
        return Err(AppError::BadRequest(format!(
            "{field} must be between 1 and {max} characters"
        )));
    }
    Ok(trimmed)
}

fn validate_story_points(points: Option<i32>) -> AppResult<Option<i32>> {
    if let Some(p) = points {
        if !(0..=MAX_STORY_POINTS).contains(&p) {
            return Err(AppError::BadRequest(format!(
                "story_points must be between 0 and {MAX_STORY_POINTS}"
            )));
        }
    }
    Ok(points)
}

async fn validate_column_on_board_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    board_id: Uuid,
    column_id: Uuid,
) -> AppResult<bool> {
    let is_done: Option<bool> = sqlx::query_scalar(
        "SELECT is_done_column FROM columns WHERE id = $1 AND board_id = $2 AND organization_id = $3",
    )
    .bind(column_id)
    .bind(board_id)
    .bind(organization_id)
    .fetch_optional(&mut **tx)
    .await?;

    is_done.ok_or_else(|| {
        AppError::BadRequest("default_column_id does not belong to this board".to_string())
    })
}

async fn validate_assignee_user_on_board_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    accessible: &HashSet<Uuid>,
    user_id: Uuid,
) -> AppResult<()> {
    let in_org: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM organization_members WHERE organization_id = $1 AND user_id = $2)",
    )
    .bind(organization_id)
    .bind(user_id)
    .fetch_one(&mut **tx)
    .await?;

    if !in_org {
        return Err(AppError::BadRequest(
            "assignee_user_id must belong to this organization".to_string(),
        ));
    }
    if !accessible.contains(&user_id) {
        return Err(AppError::BadRequest(
            "assignee_user_id does not have access to this board".to_string(),
        ));
    }
    Ok(())
}

async fn validate_team_in_org_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    team_id: Uuid,
) -> AppResult<()> {
    let in_org: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM teams WHERE id = $1 AND organization_id = $2)",
    )
    .bind(team_id)
    .bind(organization_id)
    .fetch_one(&mut **tx)
    .await?;

    if !in_org {
        return Err(AppError::BadRequest(
            "assignee_team_id must belong to this organization".to_string(),
        ));
    }
    Ok(())
}

async fn validate_preset_subtasks_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    board_id: Uuid,
    accessible: &HashSet<Uuid>,
    subtasks: Vec<PresetSubtask>,
) -> AppResult<Vec<PresetSubtask>> {
    if subtasks.len() > MAX_PRESET_SUBTASKS {
        return Err(AppError::BadRequest(format!(
            "preset_subtasks cannot exceed {MAX_PRESET_SUBTASKS} items"
        )));
    }

    let mut normalized = Vec::with_capacity(subtasks.len());
    for sub in subtasks {
        let title = validate_name(&sub.title, MAX_TEMPLATE_TITLE_CHARS, "subtask title")?;
        let item_type = match sub
            .item_type
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(slug) => {
                validate_board_item_type_tx(tx, organization_id, board_id, slug).await?;
                Some(slug.to_string())
            }
            None => None,
        };
        let priority = match sub
            .priority
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(p) => Some(validate_priority(p)?.to_string()),
            None => None,
        };
        if let Some(uid) = sub.assignee_user_id {
            validate_assignee_user_on_board_tx(tx, organization_id, accessible, uid).await?;
        }
        if let Some(tid) = sub.assignee_team_id {
            validate_team_in_org_tx(tx, organization_id, tid).await?;
        }
        normalized.push(PresetSubtask {
            title,
            item_type,
            priority,
            assignee_user_id: sub.assignee_user_id,
            assignee_team_id: sub.assignee_team_id,
        });
    }
    Ok(normalized)
}

pub async fn list_card_templates(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
) -> AppResult<Json<Vec<CardTemplate>>> {
    ensure_board_access(&state.db, &auth, board_id).await?;

    let templates = sqlx::query_as::<_, CardTemplate>(
        r#"
        SELECT
            id, organization_id, board_id, name, item_type, title_template,
            description, priority, default_column_id, assignee_user_id, assignee_team_id,
            color, story_points, custom_fields, preset_subtasks, created_by,
            created_at, updated_at
        FROM card_templates
        WHERE organization_id = $1 AND board_id = $2
        ORDER BY lower(name) ASC, created_at ASC
        "#,
    )
    .bind(auth.organization_id)
    .bind(board_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(templates))
}

pub async fn create_card_template(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Json(payload): Json<CreateCardTemplateRequest>,
) -> AppResult<(StatusCode, Json<CardTemplate>)> {
    let mut tx = state.db.begin().await?;
    ensure_board_access(&mut *tx, &auth, board_id).await?;
    ensure_board_manage_access(&mut *tx, &auth, board_id).await?;

    let name = validate_name(&payload.name, MAX_TEMPLATE_NAME_CHARS, "name")?;
    let title_template = validate_name(
        &payload.title_template,
        MAX_TEMPLATE_TITLE_CHARS,
        "title_template",
    )?;
    let item_type = payload.item_type.trim().to_string();
    validate_board_item_type_tx(&mut tx, auth.organization_id, board_id, &item_type).await?;

    let priority = validate_priority(
        payload
            .priority
            .as_deref()
            .map(str::trim)
            .unwrap_or("medium"),
    )?;
    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let color = validate_optional_accent_color(payload.color.as_deref())?;
    let story_points = validate_story_points(payload.story_points)?;

    if let Some(col_id) = payload.default_column_id {
        validate_column_on_board_tx(&mut tx, auth.organization_id, board_id, col_id).await?;
    }

    let accessible =
        load_board_accessible_user_ids_tx(&mut tx, auth.organization_id, board_id).await?;
    if let Some(uid) = payload.assignee_user_id {
        validate_assignee_user_on_board_tx(&mut tx, auth.organization_id, &accessible, uid).await?;
    }
    if let Some(tid) = payload.assignee_team_id {
        validate_team_in_org_tx(&mut tx, auth.organization_id, tid).await?;
    }

    let custom_fields = match payload.custom_fields {
        Some(v) if v.is_object() => v,
        Some(_) => {
            return Err(AppError::BadRequest(
                "custom_fields must be a JSON object".to_string(),
            ));
        }
        None => serde_json::json!({}),
    };

    let subtasks = validate_preset_subtasks_tx(
        &mut tx,
        auth.organization_id,
        board_id,
        &accessible,
        payload.preset_subtasks.unwrap_or_default(),
    )
    .await?;
    let subtasks_json = serde_json::to_value(&subtasks)
        .map_err(|e| AppError::Internal(format!("failed to serialize preset_subtasks: {e}")))?;

    let template = sqlx::query_as::<_, CardTemplate>(
        r#"
        INSERT INTO card_templates (
            id, organization_id, board_id, name, item_type, title_template,
            description, priority, default_column_id, assignee_user_id, assignee_team_id,
            color, story_points, custom_fields, preset_subtasks, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
        RETURNING
            id, organization_id, board_id, name, item_type, title_template,
            description, priority, default_column_id, assignee_user_id, assignee_team_id,
            color, story_points, custom_fields, preset_subtasks, created_by,
            created_at, updated_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(&name)
    .bind(&item_type)
    .bind(&title_template)
    .bind(&description)
    .bind(priority)
    .bind(payload.default_column_id)
    .bind(payload.assignee_user_id)
    .bind(payload.assignee_team_id)
    .bind(&color)
    .bind(story_points)
    .bind(&custom_fields)
    .bind(&subtasks_json)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(template)))
}

pub async fn update_card_template(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(template_id): Path<Uuid>,
    Json(payload): Json<UpdateCardTemplateRequest>,
) -> AppResult<Json<CardTemplate>> {
    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, CardTemplate>(
        r#"
        SELECT
            id, organization_id, board_id, name, item_type, title_template,
            description, priority, default_column_id, assignee_user_id, assignee_team_id,
            color, story_points, custom_fields, preset_subtasks, created_by,
            created_at, updated_at
        FROM card_templates
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(template_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("card template not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, existing.board_id).await?;
    ensure_board_manage_access(&mut *tx, &auth, existing.board_id).await?;

    let next_name = match payload.name {
        Some(n) => validate_name(&n, MAX_TEMPLATE_NAME_CHARS, "name")?,
        None => existing.name.clone(),
    };
    let next_title = match payload.title_template {
        Some(t) => validate_name(&t, MAX_TEMPLATE_TITLE_CHARS, "title_template")?,
        None => existing.title_template.clone(),
    };
    let next_item_type = match payload.item_type {
        Some(slug) => {
            let trimmed = slug.trim().to_string();
            validate_board_item_type_tx(&mut tx, auth.organization_id, existing.board_id, &trimmed)
                .await?;
            trimmed
        }
        None => existing.item_type.clone(),
    };
    let next_description = match payload.description {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.description.clone(),
    };
    let next_priority = match payload.priority {
        Some(p) => validate_priority(p.trim())?.to_string(),
        None => existing.priority.clone(),
    };
    let next_column_id = match payload.default_column_id {
        Some(Some(col_id)) => {
            validate_column_on_board_tx(&mut tx, auth.organization_id, existing.board_id, col_id)
                .await?;
            Some(col_id)
        }
        Some(None) => None,
        None => existing.default_column_id,
    };

    let accessible =
        load_board_accessible_user_ids_tx(&mut tx, auth.organization_id, existing.board_id).await?;
    let next_assignee_user_id = match payload.assignee_user_id {
        Some(Some(uid)) => {
            validate_assignee_user_on_board_tx(&mut tx, auth.organization_id, &accessible, uid)
                .await?;
            Some(uid)
        }
        Some(None) => None,
        None => existing.assignee_user_id,
    };
    let next_assignee_team_id = match payload.assignee_team_id {
        Some(Some(tid)) => {
            validate_team_in_org_tx(&mut tx, auth.organization_id, tid).await?;
            Some(tid)
        }
        Some(None) => None,
        None => existing.assignee_team_id,
    };
    let next_color = match payload.color {
        Some(opt) => validate_optional_accent_color(opt.as_deref())?,
        None => existing.color.clone(),
    };
    let next_story_points = match payload.story_points {
        Some(pts) => validate_story_points(pts)?,
        None => existing.story_points,
    };
    let next_custom_fields = match payload.custom_fields {
        Some(v) if v.is_object() => v,
        Some(_) => {
            return Err(AppError::BadRequest(
                "custom_fields must be a JSON object".to_string(),
            ));
        }
        None => existing.custom_fields.clone(),
    };
    let next_subtasks_json = match payload.preset_subtasks {
        Some(list) => {
            let normalized = validate_preset_subtasks_tx(
                &mut tx,
                auth.organization_id,
                existing.board_id,
                &accessible,
                list,
            )
            .await?;
            serde_json::to_value(&normalized).map_err(|e| {
                AppError::Internal(format!("failed to serialize preset_subtasks: {e}"))
            })?
        }
        None => existing.preset_subtasks.clone(),
    };

    let updated = sqlx::query_as::<_, CardTemplate>(
        r#"
        UPDATE card_templates
        SET
            name = $1,
            item_type = $2,
            title_template = $3,
            description = $4,
            priority = $5,
            default_column_id = $6,
            assignee_user_id = $7,
            assignee_team_id = $8,
            color = $9,
            story_points = $10,
            custom_fields = $11,
            preset_subtasks = $12,
            updated_at = now()
        WHERE id = $13 AND organization_id = $14
        RETURNING
            id, organization_id, board_id, name, item_type, title_template,
            description, priority, default_column_id, assignee_user_id, assignee_team_id,
            color, story_points, custom_fields, preset_subtasks, created_by,
            created_at, updated_at
        "#,
    )
    .bind(&next_name)
    .bind(&next_item_type)
    .bind(&next_title)
    .bind(&next_description)
    .bind(&next_priority)
    .bind(next_column_id)
    .bind(next_assignee_user_id)
    .bind(next_assignee_team_id)
    .bind(&next_color)
    .bind(next_story_points)
    .bind(&next_custom_fields)
    .bind(&next_subtasks_json)
    .bind(template_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(Json(updated))
}

pub async fn delete_card_template(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(template_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let mut tx = state.db.begin().await?;

    let board_id: Uuid = sqlx::query_scalar(
        "SELECT board_id FROM card_templates WHERE id = $1 AND organization_id = $2",
    )
    .bind(template_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("card template not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, board_id).await?;
    ensure_board_manage_access(&mut *tx, &auth, board_id).await?;

    sqlx::query("DELETE FROM card_templates WHERE id = $1 AND organization_id = $2")
        .bind(template_id)
        .bind(auth.organization_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub struct InstantiateActor<'a> {
    pub user_id: Option<Uuid>,
    pub display_name: &'a str,
}

/// Shared transactional helper used by both `POST /api/v1/card-templates/:id/instantiate`
/// and the recurring-tasks background worker.
/// Gracefully clears any assignee who has since left the org or lost access to a restricted board.
pub async fn instantiate_card_template_tx(
    tx: &mut Transaction<'_, Postgres>,
    sink: &dyn NotificationSink,
    public_base_url: Option<&str>,
    template: &CardTemplate,
    overrides: &InstantiateCardTemplateRequest,
    actor: InstantiateActor<'_>,
) -> AppResult<(Item, usize)> {
    let org_id = template.organization_id;
    let board_id = template.board_id;

    let (column_id, col_is_done): (Uuid, bool) = if let Some(override_col) = overrides.column_id {
        let row: Option<(Uuid, bool)> = sqlx::query_as(
            "SELECT id, is_done_column FROM columns WHERE id = $1 AND board_id = $2 AND organization_id = $3",
        )
        .bind(override_col)
        .bind(board_id)
        .bind(org_id)
        .fetch_optional(&mut **tx)
        .await?;
        row.ok_or_else(|| {
            AppError::BadRequest("column_id does not belong to this board".to_string())
        })?
    } else if let Some(default_col) = template.default_column_id {
        let row: Option<(Uuid, bool)> = sqlx::query_as(
            "SELECT id, is_done_column FROM columns WHERE id = $1 AND board_id = $2 AND organization_id = $3",
        )
        .bind(default_col)
        .bind(board_id)
        .bind(org_id)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some(found) = row {
            found
        } else {
            sqlx::query_as(
                "SELECT id, is_done_column FROM columns WHERE board_id = $1 AND organization_id = $2 ORDER BY position ASC LIMIT 1",
            )
            .bind(board_id)
            .bind(org_id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(|| AppError::BadRequest("board has no columns".to_string()))?
        }
    } else {
        sqlx::query_as(
            "SELECT id, is_done_column FROM columns WHERE board_id = $1 AND organization_id = $2 ORDER BY position ASC LIMIT 1",
        )
        .bind(board_id)
        .bind(org_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| AppError::BadRequest("board has no columns".to_string()))?
    };

    if let Some(sprint_id) = overrides.sprint_id {
        let valid_sprint: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sprints WHERE id = $1 AND board_id = $2 AND organization_id = $3)",
        )
        .bind(sprint_id)
        .bind(board_id)
        .bind(org_id)
        .fetch_one(&mut **tx)
        .await?;
        if !valid_sprint {
            return Err(AppError::BadRequest(
                "sprint_id does not belong to this board".to_string(),
            ));
        }
    }

    let title = match overrides
        .title_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(t) => validate_name(t, MAX_TEMPLATE_TITLE_CHARS, "title_override")?,
        None => template.title_template.clone(),
    };

    let accessible = load_board_accessible_user_ids_tx(tx, org_id, board_id).await?;
    let org_team_ids: HashSet<Uuid> =
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM teams WHERE organization_id = $1")
            .bind(org_id)
            .fetch_all(&mut **tx)
            .await?
            .into_iter()
            .collect();

    // Gracefully clear any assignee who is no longer in the org or no longer has access to this board.
    let parent_assignee_user_id = template
        .assignee_user_id
        .filter(|uid| accessible.contains(uid));
    let parent_assignee_team_id = template
        .assignee_team_id
        .filter(|tid| org_team_ids.contains(tid));

    let next_position: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM items WHERE column_id = $1 AND organization_id = $2",
    )
    .bind(column_id)
    .bind(org_id)
    .fetch_one(&mut **tx)
    .await?;

    let parent_item = sqlx::query_as::<_, Item>(
        r#"
        INSERT INTO items (
            id, organization_id, board_id, column_id, sprint_id, parent_item_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, story_points, due_date, color, custom_fields,
            position, created_by, completed_at
        )
        VALUES (
            $1, $2, $3, $4, $5, NULL,
            $6, $7, $8, $9,
            $10, $11, $12, $13, $14, $15,
            $16, $17,
            CASE WHEN $18 THEN now() ELSE NULL END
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
    .bind(org_id)
    .bind(board_id)
    .bind(column_id)
    .bind(overrides.sprint_id)
    .bind(parent_assignee_user_id)
    .bind(parent_assignee_team_id)
    .bind(&template.item_type)
    .bind(&title)
    .bind(&template.description)
    .bind(&template.priority)
    .bind(template.story_points)
    .bind(overrides.due_date)
    .bind(&template.color)
    .bind(&template.custom_fields)
    .bind(next_position)
    .bind(actor.user_id)
    .bind(col_is_done)
    .fetch_one(&mut **tx)
    .await?;

    if parent_assignee_user_id.is_some() || parent_assignee_team_id.is_some() {
        if let Some(actor_id) = actor.user_id {
            handle_assignment_transition_tx(
                tx,
                sink,
                AssignmentTransition {
                    organization_id: org_id,
                    board_id,
                    item_id: parent_item.id,
                    item_title: &parent_item.title,
                    actor_user_id: actor_id,
                    actor_display_name: actor.display_name,
                    prev_team_id: None,
                    prev_user_id: None,
                    next_team_id: parent_assignee_team_id,
                    next_user_id: parent_assignee_user_id,
                    outbound_public_base_url: public_base_url,
                },
            )
            .await?;
        } else if let Some(uid) = parent_assignee_user_id {
            ensure_item_watcher_tx(tx, org_id, parent_item.id, uid).await?;
        }
    }

    let preset_subtasks: Vec<PresetSubtask> =
        serde_json::from_value(template.preset_subtasks.clone()).unwrap_or_default();

    let mut subtasks_created = 0usize;
    let mut sub_pos = next_position + 1;
    for sub in preset_subtasks.into_iter().take(MAX_PRESET_SUBTASKS) {
        let sub_title = sub.title.trim();
        if sub_title.is_empty() {
            continue;
        }
        let sub_item_type = match sub.item_type.as_deref().map(str::trim) {
            Some(slug) if !slug.is_empty() => {
                if validate_board_item_type_tx(tx, org_id, board_id, slug)
                    .await
                    .is_ok()
                {
                    slug.to_string()
                } else {
                    template.item_type.clone()
                }
            }
            _ => template.item_type.clone(),
        };
        let sub_priority = sub
            .priority
            .as_deref()
            .filter(|p| VALID_PRIORITIES.contains(p))
            .unwrap_or(&template.priority);
        let sub_user_id = sub.assignee_user_id.filter(|uid| accessible.contains(uid));
        let sub_team_id = sub
            .assignee_team_id
            .filter(|tid| org_team_ids.contains(tid));

        let sub_id = Uuid::new_v4();
        sqlx::query(
            r#"
            INSERT INTO items (
                id, organization_id, board_id, column_id, sprint_id, parent_item_id,
                assignee_user_id, assignee_team_id, item_type, title,
                priority, due_date, color, custom_fields, position, created_by, completed_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9, $10,
                $11, $12, $13, '{}'::jsonb, $14, $15,
                CASE WHEN $16 THEN now() ELSE NULL END
            )
            "#,
        )
        .bind(sub_id)
        .bind(org_id)
        .bind(board_id)
        .bind(column_id)
        .bind(overrides.sprint_id)
        .bind(parent_item.id)
        .bind(sub_user_id)
        .bind(sub_team_id)
        .bind(&sub_item_type)
        .bind(sub_title)
        .bind(sub_priority)
        .bind(overrides.due_date)
        .bind(&template.color)
        .bind(sub_pos)
        .bind(actor.user_id)
        .bind(col_is_done)
        .execute(&mut **tx)
        .await?;

        if sub_user_id.is_some() || sub_team_id.is_some() {
            if let Some(actor_id) = actor.user_id {
                handle_assignment_transition_tx(
                    tx,
                    sink,
                    AssignmentTransition {
                        organization_id: org_id,
                        board_id,
                        item_id: sub_id,
                        item_title: sub_title,
                        actor_user_id: actor_id,
                        actor_display_name: actor.display_name,
                        prev_team_id: None,
                        prev_user_id: None,
                        next_team_id: sub_team_id,
                        next_user_id: sub_user_id,
                        outbound_public_base_url: public_base_url,
                    },
                )
                .await?;
            } else if let Some(uid) = sub_user_id {
                ensure_item_watcher_tx(tx, org_id, sub_id, uid).await?;
            }
        }

        sub_pos += 1;
        subtasks_created += 1;
    }

    if let Some(sprint_id) = overrides.sprint_id {
        recalculate_active_sprint_snapshot(tx, org_id, sprint_id).await?;
    }

    let mut result_item = parent_item;
    result_item.subtask_total = subtasks_created as i64;
    result_item.subtask_done = if col_is_done {
        subtasks_created as i64
    } else {
        0
    };

    Ok((result_item, subtasks_created))
}

pub async fn instantiate_card_template(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(template_id): Path<Uuid>,
    payload: Option<Json<InstantiateCardTemplateRequest>>,
) -> AppResult<(StatusCode, Json<InstantiateCardTemplateResponse>)> {
    let mut tx = state.db.begin().await?;

    let template = sqlx::query_as::<_, CardTemplate>(
        r#"
        SELECT
            id, organization_id, board_id, name, item_type, title_template,
            description, priority, default_column_id, assignee_user_id, assignee_team_id,
            color, story_points, custom_fields, preset_subtasks, created_by,
            created_at, updated_at
        FROM card_templates
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(template_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("card template not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, template.board_id).await?;

    let overrides = payload.map(|Json(p)| p).unwrap_or_default();
    let (item, subtasks_created) = instantiate_card_template_tx(
        &mut tx,
        state.notification_sink.as_ref(),
        Some(state.public_base_url.as_str()),
        &template,
        &overrides,
        InstantiateActor {
            user_id: Some(auth.user_id),
            display_name: &auth.display_name,
        },
    )
    .await?;

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(InstantiateCardTemplateResponse {
            item,
            subtasks_created,
        }),
    ))
}
