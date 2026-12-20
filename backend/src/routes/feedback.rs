use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, AuthUser},
    error::{AppError, AppResult},
    models::{FeedbackEntry, Item},
    notifications::{handle_assignment_transition_tx, AssignmentTransition},
    routes::item_types::validate_board_item_type_tx,
    AppState,
};

const VALID_FEEDBACK_STATUSES: &[&str] = &["untriaged", "linked", "dismissed"];
const VALID_PRIORITIES: &[&str] = &["low", "medium", "high", "critical"];
const VALID_SEVERITIES: &[&str] = &["cosmetic", "minor", "major", "blocker"];

#[derive(Deserialize)]
pub struct ListFeedbackQuery {
    pub status: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateFeedbackRequest {
    pub source: Option<String>,
    pub reporter_label: Option<String>,
    pub summary: String,
    pub details: Option<String>,
}

#[derive(Deserialize)]
pub struct PromoteFeedbackRequest {
    pub item_type: Option<String>,
    pub column_id: Option<Uuid>,
    pub assignee_user_id: Option<Uuid>,
    pub assignee_team_id: Option<Uuid>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub priority: Option<String>,
    pub severity: Option<String>,
    pub build_version: Option<String>,
}

#[derive(Deserialize)]
pub struct LinkFeedbackRequest {
    pub item_id: Uuid,
}

#[derive(Serialize)]
pub struct FeedbackMutationResponse {
    pub feedback: FeedbackEntry,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<Item>,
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

pub async fn list_feedback(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Query(query): Query<ListFeedbackQuery>,
) -> AppResult<Json<Vec<FeedbackEntry>>> {
    ensure_board_access(&state.db, &auth, board_id).await?;

    let entries = match query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
    {
        Some(status) => {
            validate_enum(status, VALID_FEEDBACK_STATUSES, "status")?;
            sqlx::query_as::<_, FeedbackEntry>(
                r#"
                SELECT
                    id, organization_id, board_id, linked_item_id, status,
                    source, reporter_label, summary, details, created_at
                FROM feedback_entries
                WHERE board_id = $1 AND organization_id = $2 AND status = $3
                ORDER BY created_at DESC
                "#,
            )
            .bind(board_id)
            .bind(auth.organization_id)
            .bind(status)
            .fetch_all(&state.db)
            .await?
        }
        None => {
            sqlx::query_as::<_, FeedbackEntry>(
                r#"
                SELECT
                    id, organization_id, board_id, linked_item_id, status,
                    source, reporter_label, summary, details, created_at
                FROM feedback_entries
                WHERE board_id = $1 AND organization_id = $2
                ORDER BY created_at DESC
                "#,
            )
            .bind(board_id)
            .bind(auth.organization_id)
            .fetch_all(&state.db)
            .await?
        }
    };

    Ok(Json(entries))
}

pub async fn create_feedback(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Json(payload): Json<CreateFeedbackRequest>,
) -> AppResult<(StatusCode, Json<FeedbackEntry>)> {
    let summary = payload.summary.trim().to_string();
    if summary.is_empty() {
        return Err(AppError::BadRequest(
            "feedback summary is required".to_string(),
        ));
    }

    let source = payload
        .source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("internal")
        .to_string();

    let reporter_label = payload
        .reporter_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let details = payload
        .details
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    ensure_board_access(&state.db, &auth, board_id).await?;

    let entry = sqlx::query_as::<_, FeedbackEntry>(
        r#"
        INSERT INTO feedback_entries (
            id, organization_id, board_id, status, source, reporter_label, summary, details
        )
        VALUES ($1, $2, $3, 'untriaged', $4, $5, $6, $7)
        RETURNING
            id, organization_id, board_id, linked_item_id, status,
            source, reporter_label, summary, details, created_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(&source)
    .bind(&reporter_label)
    .bind(&summary)
    .bind(&details)
    .fetch_one(&state.db)
    .await?;

    Ok((StatusCode::CREATED, Json(entry)))
}

pub async fn promote_feedback(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(feedback_id): Path<Uuid>,
    payload: Option<Json<PromoteFeedbackRequest>>,
) -> AppResult<(StatusCode, Json<FeedbackMutationResponse>)> {
    let payload = payload.map(|Json(p)| p).unwrap_or(PromoteFeedbackRequest {
        item_type: None,
        column_id: None,
        assignee_user_id: None,
        assignee_team_id: None,
        title: None,
        description: None,
        priority: None,
        severity: None,
        build_version: None,
    });

    let requested_item_type = payload
        .item_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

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

    let build_version = payload
        .build_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut tx = state.db.begin().await?;

    let entry = sqlx::query_as::<_, FeedbackEntry>(
        r#"
        SELECT
            id, organization_id, board_id, linked_item_id, status,
            source, reporter_label, summary, details, created_at
        FROM feedback_entries
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(feedback_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("feedback entry not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, entry.board_id)
        .await
        .map_err(|_| AppError::NotFound("feedback entry not found".to_string()))?;

    let item_type = match requested_item_type {
        Some(t) => t,
        None => {
            // Preserve default "bug" when enabled on the board; otherwise fall back to
            // board.default_item_type or the first enabled board item type.
            let board_types: Vec<String> = sqlx::query_scalar(
                r#"
                SELECT bit.item_type_slug
                FROM board_item_types bit
                INNER JOIN organization_item_types oit
                    ON oit.organization_id = bit.organization_id AND oit.slug = bit.item_type_slug
                WHERE bit.board_id = $1 AND bit.organization_id = $2
                ORDER BY oit.position ASC, oit.created_at ASC
                "#,
            )
            .bind(entry.board_id)
            .bind(auth.organization_id)
            .fetch_all(&mut *tx)
            .await?;

            if board_types.is_empty() || board_types.iter().any(|slug| slug == "bug") {
                "bug".to_string()
            } else {
                let board_default: Option<String> = sqlx::query_scalar(
                    "SELECT default_item_type FROM boards WHERE id = $1 AND organization_id = $2",
                )
                .bind(entry.board_id)
                .bind(auth.organization_id)
                .fetch_one(&mut *tx)
                .await?;

                match board_default {
                    Some(def) if board_types.iter().any(|slug| slug == &def) => def,
                    _ => board_types
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| "bug".to_string()),
                }
            }
        }
    };

    validate_board_item_type_tx(&mut tx, auth.organization_id, entry.board_id, &item_type).await?;

    if entry.status == "linked" && entry.linked_item_id.is_some() {
        return Err(AppError::Conflict(
            "feedback entry is already linked to an item".to_string(),
        ));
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
        .bind(entry.board_id)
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
        .bind(entry.board_id)
        .bind(auth.organization_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::BadRequest("board has no columns".to_string()))?,
    };

    let title = payload
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| entry.summary.clone());

    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| entry.details.clone());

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

    let item = sqlx::query_as::<_, Item>(
        r#"
        INSERT INTO items (
            id, organization_id, board_id, column_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, position,
            feedback_count, created_by, completed_at
        )
        VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, 1, $14,
            CASE WHEN $15 THEN now() ELSE NULL END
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
    .bind(entry.board_id)
    .bind(column_id)
    .bind(payload.assignee_user_id)
    .bind(payload.assignee_team_id)
    .bind(&item_type)
    .bind(&title)
    .bind(&description)
    .bind(priority)
    .bind(&severity)
    .bind(&build_version)
    .bind(next_position)
    .bind(auth.user_id)
    .bind(col_is_done)
    .fetch_one(&mut *tx)
    .await?;

    let updated_feedback = sqlx::query_as::<_, FeedbackEntry>(
        r#"
        UPDATE feedback_entries
        SET linked_item_id = $1, status = 'linked'
        WHERE id = $2 AND organization_id = $3
        RETURNING
            id, organization_id, board_id, linked_item_id, status,
            source, reporter_label, summary, details, created_at
        "#,
    )
    .bind(item.id)
    .bind(feedback_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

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

    Ok((
        StatusCode::CREATED,
        Json(FeedbackMutationResponse {
            feedback: updated_feedback,
            item: Some(item),
        }),
    ))
}

pub async fn link_feedback(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(feedback_id): Path<Uuid>,
    Json(payload): Json<LinkFeedbackRequest>,
) -> AppResult<Json<FeedbackMutationResponse>> {
    let mut tx = state.db.begin().await?;

    let entry = sqlx::query_as::<_, FeedbackEntry>(
        r#"
        SELECT
            id, organization_id, board_id, linked_item_id, status,
            source, reporter_label, summary, details, created_at
        FROM feedback_entries
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(feedback_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("feedback entry not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, entry.board_id)
        .await
        .map_err(|_| AppError::NotFound("feedback entry not found".to_string()))?;

    let target_item = sqlx::query_as::<_, Item>(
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
    .bind(payload.item_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("target item not found".to_string()))?;

    if target_item.board_id != entry.board_id {
        return Err(AppError::BadRequest(
            "target item belongs to a different board".to_string(),
        ));
    }

    if entry.status == "linked" && entry.linked_item_id == Some(target_item.id) {
        tx.commit().await?;
        return Ok(Json(FeedbackMutationResponse {
            feedback: entry,
            item: Some(target_item),
        }));
    }

    if entry.status == "linked" {
        if let Some(prev_item_id) = entry.linked_item_id {
            sqlx::query(
                r#"
                UPDATE items
                SET feedback_count = GREATEST(feedback_count - 1, 0),
                    updated_at = now()
                WHERE id = $1 AND organization_id = $2
                "#,
            )
            .bind(prev_item_id)
            .bind(auth.organization_id)
            .execute(&mut *tx)
            .await?;
        }
    }

    let updated_item = sqlx::query_as::<_, Item>(
        r#"
        UPDATE items
        SET feedback_count = feedback_count + 1,
            updated_at = now()
        WHERE id = $1 AND organization_id = $2
        RETURNING
            id, organization_id, board_id, column_id, sprint_id, parent_item_id,
            assignee_user_id, assignee_team_id, item_type, title,
            description, priority, severity, build_version, story_points,
            deal_value_cents, deal_contact, due_date, color, custom_fields, position, feedback_count,
            created_by, completed_at, archived_at, created_at, updated_at
        "#,
    )
    .bind(target_item.id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    let updated_feedback = sqlx::query_as::<_, FeedbackEntry>(
        r#"
        UPDATE feedback_entries
        SET linked_item_id = $1, status = 'linked'
        WHERE id = $2 AND organization_id = $3
        RETURNING
            id, organization_id, board_id, linked_item_id, status,
            source, reporter_label, summary, details, created_at
        "#,
    )
    .bind(target_item.id)
    .bind(feedback_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(Json(FeedbackMutationResponse {
        feedback: updated_feedback,
        item: Some(updated_item),
    }))
}

pub async fn dismiss_feedback(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(feedback_id): Path<Uuid>,
) -> AppResult<Json<FeedbackMutationResponse>> {
    let mut tx = state.db.begin().await?;

    let entry = sqlx::query_as::<_, FeedbackEntry>(
        r#"
        SELECT
            id, organization_id, board_id, linked_item_id, status,
            source, reporter_label, summary, details, created_at
        FROM feedback_entries
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(feedback_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("feedback entry not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, entry.board_id)
        .await
        .map_err(|_| AppError::NotFound("feedback entry not found".to_string()))?;

    let mut updated_item = None;
    if entry.status == "linked" {
        if let Some(prev_item_id) = entry.linked_item_id {
            updated_item = sqlx::query_as::<_, Item>(
                r#"
                UPDATE items
                SET feedback_count = GREATEST(feedback_count - 1, 0),
                    updated_at = now()
                WHERE id = $1 AND organization_id = $2
                RETURNING
                    id, organization_id, board_id, column_id, sprint_id, parent_item_id,
                    assignee_user_id, assignee_team_id, item_type, title,
                    description, priority, severity, build_version, story_points,
                    deal_value_cents, deal_contact, due_date, color, custom_fields, position, feedback_count,
                    created_by, completed_at, archived_at, created_at, updated_at
                "#,
            )
            .bind(prev_item_id)
            .bind(auth.organization_id)
            .fetch_optional(&mut *tx)
            .await?;
        }
    }

    let updated_feedback = sqlx::query_as::<_, FeedbackEntry>(
        r#"
        UPDATE feedback_entries
        SET status = 'dismissed', linked_item_id = NULL
        WHERE id = $1 AND organization_id = $2
        RETURNING
            id, organization_id, board_id, linked_item_id, status,
            source, reporter_label, summary, details, created_at
        "#,
    )
    .bind(feedback_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(Json(FeedbackMutationResponse {
        feedback: updated_feedback,
        item: updated_item,
    }))
}
