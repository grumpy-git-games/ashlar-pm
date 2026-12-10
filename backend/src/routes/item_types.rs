use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    models::{deserialize_double_option, OrganizationItemType},
    routes::board_categories::VALID_ACCENT_COLORS,
    AppState,
};

pub const VALID_ITEM_TYPE_ICONS: &[&str] = &[
    "check-square",
    "bug",
    "briefcase",
    "user-plus",
    "clipboard-check",
    "shield-check",
    "file-text",
    "megaphone",
    "wrench",
    "flag",
    "calendar",
    "sparkles",
];

pub const MAX_ITEM_TYPE_LABEL_CHARS: usize = 40;
pub const MAX_CONTACT_FIELD_LABEL_CHARS: usize = 60;

#[derive(Deserialize)]
pub struct CreateItemTypeRequest {
    pub slug: String,
    pub label: String,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub show_bug_fields: Option<bool>,
    pub show_story_points: Option<bool>,
    pub show_deal_fields: Option<bool>,
    pub show_due_date: Option<bool>,
    pub contact_field_label: Option<String>,
    pub position: Option<i32>,
}

#[derive(Deserialize)]
pub struct UpdateItemTypeRequest {
    pub label: Option<String>,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub show_bug_fields: Option<bool>,
    pub show_story_points: Option<bool>,
    pub show_deal_fields: Option<bool>,
    pub show_due_date: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub contact_field_label: Option<Option<String>>,
    pub position: Option<i32>,
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    match err {
        sqlx::Error::Database(db_err) => db_err.code().as_deref() == Some("23505"),
        _ => false,
    }
}

pub fn is_valid_item_type_slug(slug: &str) -> bool {
    let bytes = slug.as_bytes();
    if bytes.is_empty() || bytes.len() > 32 {
        return false;
    }
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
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

fn validate_icon(icon: &str) -> AppResult<&str> {
    if VALID_ITEM_TYPE_ICONS.contains(&icon) {
        Ok(icon)
    } else {
        Err(AppError::BadRequest(format!(
            "invalid icon: must be one of {}",
            VALID_ITEM_TYPE_ICONS.join(", ")
        )))
    }
}

/// Validates that `item_type_slug` exists for `organization_id` and—if the board defines an
/// explicit `board_item_types` allow-list—is permitted on `board_id`.
pub async fn validate_board_item_type_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    board_id: Uuid,
    item_type_slug: &str,
) -> AppResult<()> {
    let exists_in_org: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM organization_item_types WHERE organization_id = $1 AND slug = $2)",
    )
    .bind(organization_id)
    .bind(item_type_slug)
    .fetch_one(&mut **tx)
    .await?;

    if !exists_in_org {
        return Err(AppError::BadRequest(format!(
            "unknown item_type '{item_type_slug}' for this organization"
        )));
    }

    let has_board_restriction: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM board_item_types WHERE board_id = $1 AND organization_id = $2)",
    )
    .bind(board_id)
    .bind(organization_id)
    .fetch_one(&mut **tx)
    .await?;

    if has_board_restriction {
        let allowed_on_board: bool = sqlx::query_scalar(
            r#"
            SELECT EXISTS(
                SELECT 1
                FROM board_item_types
                WHERE board_id = $1 AND organization_id = $2 AND item_type_slug = $3
            )
            "#,
        )
        .bind(board_id)
        .bind(organization_id)
        .bind(item_type_slug)
        .fetch_one(&mut **tx)
        .await?;

        if !allowed_on_board {
            return Err(AppError::BadRequest(format!(
                "item_type '{item_type_slug}' is not enabled on this board"
            )));
        }
    }

    Ok(())
}

pub async fn list_item_types(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<OrganizationItemType>>> {
    let types = sqlx::query_as::<_, OrganizationItemType>(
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

    Ok(Json(types))
}

pub async fn create_item_type(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<CreateItemTypeRequest>,
) -> AppResult<(StatusCode, Json<OrganizationItemType>)> {
    auth.require_org_admin()?;

    let slug = payload.slug.trim().to_string();
    if !is_valid_item_type_slug(&slug) {
        return Err(AppError::BadRequest(
            "slug must be 1..=32 lowercase ASCII alphanumeric characters (plus _ or - after first char)"
                .to_string(),
        ));
    }

    let label = payload.label.trim().to_string();
    if label.is_empty() || label.chars().count() > MAX_ITEM_TYPE_LABEL_CHARS {
        return Err(AppError::BadRequest(format!(
            "label must be between 1 and {MAX_ITEM_TYPE_LABEL_CHARS} characters"
        )));
    }

    let color = validate_color(payload.color.as_deref().map(str::trim).unwrap_or("slate"))?;
    let icon = validate_icon(
        payload
            .icon
            .as_deref()
            .map(str::trim)
            .unwrap_or("check-square"),
    )?;

    let contact_field_label = payload
        .contact_field_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(ref cfl) = contact_field_label {
        if cfl.chars().count() > MAX_CONTACT_FIELD_LABEL_CHARS {
            return Err(AppError::BadRequest(format!(
                "contact_field_label must be at most {MAX_CONTACT_FIELD_LABEL_CHARS} characters"
            )));
        }
    }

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
                "SELECT COALESCE(MAX(position), -1) + 1 FROM organization_item_types WHERE organization_id = $1",
            )
            .bind(auth.organization_id)
            .fetch_one(&mut *tx)
            .await?;
            next_pos
        }
    };

    let created = sqlx::query_as::<_, OrganizationItemType>(
        r#"
        INSERT INTO organization_item_types (
            id, organization_id, slug, label, color, icon,
            show_bug_fields, show_story_points, show_deal_fields, show_due_date,
            contact_field_label, is_system, position
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, false, $12)
        RETURNING
            id, organization_id, slug, label, color, icon,
            show_bug_fields, show_story_points, show_deal_fields, show_due_date,
            contact_field_label, is_system, position, created_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(auth.organization_id)
    .bind(&slug)
    .bind(&label)
    .bind(color)
    .bind(icon)
    .bind(payload.show_bug_fields.unwrap_or(false))
    .bind(payload.show_story_points.unwrap_or(true))
    .bind(payload.show_deal_fields.unwrap_or(false))
    .bind(payload.show_due_date.unwrap_or(true))
    .bind(&contact_field_label)
    .bind(position)
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| {
        if is_unique_violation(&err) {
            AppError::Conflict("an item type with that slug already exists".to_string())
        } else {
            AppError::Database(err)
        }
    })?;

    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_item_type(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(type_id): Path<Uuid>,
    Json(payload): Json<UpdateItemTypeRequest>,
) -> AppResult<Json<OrganizationItemType>> {
    auth.require_org_admin()?;

    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, OrganizationItemType>(
        r#"
        SELECT
            id, organization_id, slug, label, color, icon,
            show_bug_fields, show_story_points, show_deal_fields, show_due_date,
            contact_field_label, is_system, position, created_at
        FROM organization_item_types
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(type_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("item type not found".to_string()))?;

    let next_label = match payload.label {
        Some(l) => {
            let trimmed = l.trim().to_string();
            if trimmed.is_empty() || trimmed.chars().count() > MAX_ITEM_TYPE_LABEL_CHARS {
                return Err(AppError::BadRequest(format!(
                    "label must be between 1 and {MAX_ITEM_TYPE_LABEL_CHARS} characters"
                )));
            }
            trimmed
        }
        None => existing.label,
    };

    let next_color = match payload.color {
        Some(c) => validate_color(c.trim())?.to_string(),
        None => existing.color,
    };

    let next_icon = match payload.icon {
        Some(i) => validate_icon(i.trim())?.to_string(),
        None => existing.icon,
    };

    let next_contact_label = match payload.contact_field_label {
        Some(opt) => {
            let trimmed = opt
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if let Some(ref s) = trimmed {
                if s.chars().count() > MAX_CONTACT_FIELD_LABEL_CHARS {
                    return Err(AppError::BadRequest(format!(
                        "contact_field_label must be at most {MAX_CONTACT_FIELD_LABEL_CHARS} characters"
                    )));
                }
            }
            trimmed
        }
        None => existing.contact_field_label,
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

    let updated = sqlx::query_as::<_, OrganizationItemType>(
        r#"
        UPDATE organization_item_types
        SET
            label = $1,
            color = $2,
            icon = $3,
            show_bug_fields = $4,
            show_story_points = $5,
            show_deal_fields = $6,
            show_due_date = $7,
            contact_field_label = $8,
            position = $9
        WHERE id = $10 AND organization_id = $11
        RETURNING
            id, organization_id, slug, label, color, icon,
            show_bug_fields, show_story_points, show_deal_fields, show_due_date,
            contact_field_label, is_system, position, created_at
        "#,
    )
    .bind(&next_label)
    .bind(&next_color)
    .bind(&next_icon)
    .bind(payload.show_bug_fields.unwrap_or(existing.show_bug_fields))
    .bind(
        payload
            .show_story_points
            .unwrap_or(existing.show_story_points),
    )
    .bind(
        payload
            .show_deal_fields
            .unwrap_or(existing.show_deal_fields),
    )
    .bind(payload.show_due_date.unwrap_or(existing.show_due_date))
    .bind(&next_contact_label)
    .bind(next_position)
    .bind(type_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(Json(updated))
}

pub async fn delete_item_type(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(type_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    auth.require_org_admin()?;

    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, OrganizationItemType>(
        r#"
        SELECT
            id, organization_id, slug, label, color, icon,
            show_bug_fields, show_story_points, show_deal_fields, show_due_date,
            contact_field_label, is_system, position, created_at
        FROM organization_item_types
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(type_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("item type not found".to_string()))?;

    if existing.is_system {
        return Err(AppError::Conflict(
            "system item types cannot be deleted".to_string(),
        ));
    }

    let in_use: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM items WHERE organization_id = $1 AND item_type = $2)",
    )
    .bind(auth.organization_id)
    .bind(&existing.slug)
    .fetch_one(&mut *tx)
    .await?;

    if in_use {
        return Err(AppError::Conflict(
            "cannot delete item type while items still use it".to_string(),
        ));
    }

    sqlx::query("DELETE FROM organization_item_types WHERE id = $1 AND organization_id = $2")
        .bind(type_id)
        .bind(auth.organization_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
