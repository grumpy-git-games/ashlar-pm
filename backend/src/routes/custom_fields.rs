use std::collections::{HashMap, HashSet};

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, ensure_board_manage_access, AuthUser},
    error::{AppError, AppResult},
    models::BoardCustomField,
    AppState,
};

pub const MAX_CUSTOM_FIELDS_PER_BOARD: usize = 20;
pub const VALID_FIELD_TYPES: &[&str] = &["text", "number", "date", "select", "checkbox"];
pub const MAX_FIELD_LABEL_CHARS: usize = 60;
pub const MAX_TEXT_FIELD_VALUE_CHARS: usize = 500;
pub const MAX_SELECT_OPTIONS: usize = 50;

#[derive(Debug, Clone, Deserialize)]
pub struct CreateCustomFieldRequest {
    pub field_key: String,
    pub label: String,
    pub field_type: String,
    pub options: Option<Vec<String>>,
    pub required: Option<bool>,
    pub show_on_card: Option<bool>,
    pub position: Option<i32>,
}

#[derive(Deserialize)]
pub struct UpdateCustomFieldRequest {
    pub label: Option<String>,
    pub options: Option<Vec<String>>,
    pub required: Option<bool>,
    pub show_on_card: Option<bool>,
    pub position: Option<i32>,
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    match err {
        sqlx::Error::Database(db_err) => db_err.code().as_deref() == Some("23505"),
        _ => false,
    }
}

pub fn is_valid_field_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    if bytes.is_empty() || bytes.len() > 40 {
        return false;
    }
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub fn normalize_select_options(
    field_type: &str,
    options: Option<Vec<String>>,
) -> AppResult<Vec<String>> {
    if field_type != "select" {
        return Ok(Vec::new());
    }
    let raw = options.unwrap_or_default();
    let mut seen = HashSet::new();
    let mut cleaned = Vec::new();
    for opt in raw {
        let trimmed = opt.trim().to_string();
        if !trimmed.is_empty() && seen.insert(trimmed.clone()) {
            if trimmed.chars().count() > 80 {
                return Err(AppError::BadRequest(
                    "select option must be at most 80 characters".to_string(),
                ));
            }
            cleaned.push(trimmed);
        }
    }
    if cleaned.is_empty() {
        return Err(AppError::BadRequest(
            "select custom fields must provide at least one non-empty option".to_string(),
        ));
    }
    if cleaned.len() > MAX_SELECT_OPTIONS {
        return Err(AppError::BadRequest(format!(
            "select custom fields may have at most {MAX_SELECT_OPTIONS} options"
        )));
    }
    Ok(cleaned)
}

pub fn validate_create_custom_field_input(
    input: &CreateCustomFieldRequest,
) -> AppResult<(String, String, String, Vec<String>)> {
    let field_key = input.field_key.trim().to_string();
    if !is_valid_field_key(&field_key) {
        return Err(AppError::BadRequest(
            "field_key must match ^[a-z][a-z0-9_]{0,39}$".to_string(),
        ));
    }

    let label = input.label.trim().to_string();
    if label.is_empty() || label.chars().count() > MAX_FIELD_LABEL_CHARS {
        return Err(AppError::BadRequest(format!(
            "label must be between 1 and {MAX_FIELD_LABEL_CHARS} characters"
        )));
    }

    let field_type = input.field_type.trim().to_string();
    if !VALID_FIELD_TYPES.contains(&field_type.as_str()) {
        return Err(AppError::BadRequest(format!(
            "invalid field_type: must be one of {}",
            VALID_FIELD_TYPES.join(", ")
        )));
    }

    let options = normalize_select_options(&field_type, input.options.clone())?;
    Ok((field_key, label, field_type, options))
}

/// Deterministically validates `custom_fields` against a board's `board_custom_fields`.
///
/// - On create (`existing = None`): validates all supplied keys, rejects unknown keys,
///   enforces types and checks that every `required = true` field is present and non-empty.
/// - On update (`existing = Some(prev)`): merges incoming patch keys into `prev`
///   (`null` clears optional fields, rejects clearing `required = true` fields),
///   rejects unknown keys, and validates every value in the merged object.
pub fn validate_custom_fields(
    defs: &[BoardCustomField],
    existing: Option<&Value>,
    incoming: &Value,
) -> AppResult<Value> {
    let incoming_obj = incoming
        .as_object()
        .ok_or_else(|| AppError::BadRequest("custom_fields must be a JSON object".to_string()))?;

    let def_map: HashMap<&str, &BoardCustomField> =
        defs.iter().map(|d| (d.field_key.as_str(), d)).collect();

    // Start with existing valid keys when updating, or empty map when creating.
    let mut merged: Map<String, Value> = match existing.and_then(Value::as_object) {
        Some(prev) => prev
            .iter()
            .filter(|(k, _)| def_map.contains_key(k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        None => Map::new(),
    };

    for (key, val) in incoming_obj {
        let Some(def) = def_map.get(key.as_str()) else {
            return Err(AppError::BadRequest(format!(
                "unknown custom field '{key}'"
            )));
        };

        if val.is_null() {
            if def.required {
                return Err(AppError::BadRequest(format!(
                    "required custom field '{}' cannot be null",
                    def.field_key
                )));
            }
            merged.remove(key);
            continue;
        }

        validate_single_field_value(def, val)?;
        merged.insert(key.clone(), val.clone());
    }

    // Re-validate merged entries and enforce all required definitions.
    for def in defs {
        match merged.get(&def.field_key) {
            Some(val) => {
                validate_single_field_value(def, val)?;
            }
            None if def.required => {
                return Err(AppError::BadRequest(format!(
                    "required custom field '{}' is missing",
                    def.field_key
                )));
            }
            None => {}
        }
    }

    Ok(Value::Object(merged))
}

fn validate_single_field_value(def: &BoardCustomField, val: &Value) -> AppResult<()> {
    match def.field_type.as_str() {
        "text" => {
            let s = val.as_str().ok_or_else(|| {
                AppError::BadRequest(format!("custom field '{}' must be a string", def.field_key))
            })?;
            if s.chars().count() > MAX_TEXT_FIELD_VALUE_CHARS {
                return Err(AppError::BadRequest(format!(
                    "custom field '{}' must be at most {MAX_TEXT_FIELD_VALUE_CHARS} characters",
                    def.field_key
                )));
            }
            if def.required && s.trim().is_empty() {
                return Err(AppError::BadRequest(format!(
                    "required custom field '{}' cannot be empty",
                    def.field_key
                )));
            }
        }
        "number" => {
            let valid = val.as_f64().is_some_and(|n| n.is_finite());
            if !valid || !val.is_number() {
                return Err(AppError::BadRequest(format!(
                    "custom field '{}' must be a finite number",
                    def.field_key
                )));
            }
        }
        "date" => {
            let s = val.as_str().ok_or_else(|| {
                AppError::BadRequest(format!(
                    "custom field '{}' must be an ISO YYYY-MM-DD date string",
                    def.field_key
                ))
            })?;
            if s.len() != 10 || NaiveDate::parse_from_str(s, "%Y-%m-%d").is_err() {
                return Err(AppError::BadRequest(format!(
                    "custom field '{}' must be a valid ISO YYYY-MM-DD date",
                    def.field_key
                )));
            }
        }
        "select" => {
            let s = val.as_str().ok_or_else(|| {
                AppError::BadRequest(format!(
                    "custom field '{}' must be a string option",
                    def.field_key
                ))
            })?;
            if !def.options.iter().any(|opt| opt == s) {
                return Err(AppError::BadRequest(format!(
                    "custom field '{}' value '{}' is not one of the allowed options",
                    def.field_key, s
                )));
            }
        }
        "checkbox" => {
            if !val.is_boolean() {
                return Err(AppError::BadRequest(format!(
                    "custom field '{}' must be a boolean",
                    def.field_key
                )));
            }
        }
        other => {
            return Err(AppError::Internal(format!(
                "unsupported custom field_type '{other}'"
            )));
        }
    }
    Ok(())
}

pub async fn list_board_custom_fields(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
) -> AppResult<Json<Vec<BoardCustomField>>> {
    ensure_board_access(&state.db, &auth, board_id).await?;

    let fields = sqlx::query_as::<_, BoardCustomField>(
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

    Ok(Json(fields))
}

pub async fn create_board_custom_field(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Json(payload): Json<CreateCustomFieldRequest>,
) -> AppResult<(StatusCode, Json<BoardCustomField>)> {
    let (field_key, label, field_type, options) = validate_create_custom_field_input(&payload)?;

    let mut tx = state.db.begin().await?;
    ensure_board_access(&mut *tx, &auth, board_id).await?;
    ensure_board_manage_access(&mut *tx, &auth, board_id).await?;

    let current_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM board_custom_fields WHERE board_id = $1 AND organization_id = $2",
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    if current_count as usize >= MAX_CUSTOM_FIELDS_PER_BOARD {
        return Err(AppError::BadRequest(format!(
            "a board may define at most {MAX_CUSTOM_FIELDS_PER_BOARD} custom fields"
        )));
    }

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
                "SELECT COALESCE(MAX(position), -1) + 1 FROM board_custom_fields WHERE board_id = $1 AND organization_id = $2",
            )
            .bind(board_id)
            .bind(auth.organization_id)
            .fetch_one(&mut *tx)
            .await?;
            next_pos
        }
    };

    let created = sqlx::query_as::<_, BoardCustomField>(
        r#"
        INSERT INTO board_custom_fields (
            id, organization_id, board_id, field_key, label, field_type,
            options, required, show_on_card, position
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        RETURNING
            id, organization_id, board_id, field_key, label, field_type,
            options, required, show_on_card, position, created_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(&field_key)
    .bind(&label)
    .bind(&field_type)
    .bind(&options)
    .bind(payload.required.unwrap_or(false))
    .bind(payload.show_on_card.unwrap_or(false))
    .bind(position)
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| {
        if is_unique_violation(&err) {
            AppError::Conflict(
                "a custom field with that field_key already exists on this board".to_string(),
            )
        } else {
            AppError::Database(err)
        }
    })?;

    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_custom_field(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(field_id): Path<Uuid>,
    Json(payload): Json<UpdateCustomFieldRequest>,
) -> AppResult<Json<BoardCustomField>> {
    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, BoardCustomField>(
        r#"
        SELECT
            id, organization_id, board_id, field_key, label, field_type,
            options, required, show_on_card, position, created_at
        FROM board_custom_fields
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(field_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("custom field not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, existing.board_id)
        .await
        .map_err(|_| AppError::NotFound("custom field not found".to_string()))?;
    ensure_board_manage_access(&mut *tx, &auth, existing.board_id).await?;

    let next_label = match payload.label {
        Some(l) => {
            let trimmed = l.trim().to_string();
            if trimmed.is_empty() || trimmed.chars().count() > MAX_FIELD_LABEL_CHARS {
                return Err(AppError::BadRequest(format!(
                    "label must be between 1 and {MAX_FIELD_LABEL_CHARS} characters"
                )));
            }
            trimmed
        }
        None => existing.label,
    };

    let next_options = match payload.options {
        Some(opts) => normalize_select_options(&existing.field_type, Some(opts))?,
        None => existing.options,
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

    let updated = sqlx::query_as::<_, BoardCustomField>(
        r#"
        UPDATE board_custom_fields
        SET label = $1, options = $2, required = $3, show_on_card = $4, position = $5
        WHERE id = $6 AND organization_id = $7
        RETURNING
            id, organization_id, board_id, field_key, label, field_type,
            options, required, show_on_card, position, created_at
        "#,
    )
    .bind(&next_label)
    .bind(&next_options)
    .bind(payload.required.unwrap_or(existing.required))
    .bind(payload.show_on_card.unwrap_or(existing.show_on_card))
    .bind(next_position)
    .bind(field_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(Json(updated))
}

pub async fn delete_custom_field(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(field_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, BoardCustomField>(
        r#"
        SELECT
            id, organization_id, board_id, field_key, label, field_type,
            options, required, show_on_card, position, created_at
        FROM board_custom_fields
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(field_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("custom field not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, existing.board_id)
        .await
        .map_err(|_| AppError::NotFound("custom field not found".to_string()))?;
    ensure_board_manage_access(&mut *tx, &auth, existing.board_id).await?;

    sqlx::query("DELETE FROM board_custom_fields WHERE id = $1 AND organization_id = $2")
        .bind(field_id)
        .bind(auth.organization_id)
        .execute(&mut *tx)
        .await?;

    // Cleanly strip the deleted field_key from existing items on this board so subsequent
    // item updates never fail unknown-key validation.
    sqlx::query(
        r#"
        UPDATE items
        SET custom_fields = custom_fields - $1, updated_at = now()
        WHERE board_id = $2 AND organization_id = $3 AND custom_fields ? $1
        "#,
    )
    .bind(&existing.field_key)
    .bind(existing.board_id)
    .bind(auth.organization_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use serde_json::json;

    fn sample_def(
        key: &str,
        field_type: &str,
        options: &[&str],
        required: bool,
    ) -> BoardCustomField {
        BoardCustomField {
            id: Uuid::new_v4(),
            organization_id: Uuid::new_v4(),
            board_id: Uuid::new_v4(),
            field_key: key.to_string(),
            label: key.to_string(),
            field_type: field_type.to_string(),
            options: options.iter().map(|s| s.to_string()).collect(),
            required,
            show_on_card: false,
            position: 0,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn validates_all_supported_types_and_rejects_invalid_values() {
        let defs = vec![
            sample_def("notes", "text", &[], true),
            sample_def("budget", "number", &[], false),
            sample_def("start_date", "date", &[], false),
            sample_def("level", "select", &["Junior", "Mid", "Senior"], true),
            sample_def("remote_ok", "checkbox", &[], false),
        ];

        // Valid full payload
        let ok = validate_custom_fields(
            &defs,
            None,
            &json!({
                "notes": "Strong portfolio",
                "budget": 120000,
                "start_date": "2026-06-01",
                "level": "Senior",
                "remote_ok": true
            }),
        )
        .expect("valid custom fields should pass");
        assert_eq!(ok["level"], "Senior");
        assert_eq!(ok["remote_ok"], true);

        // Unknown key rejected
        assert!(validate_custom_fields(
            &defs,
            None,
            &json!({ "notes": "ok", "level": "Mid", "rogue": 123 })
        )
        .is_err());

        // Missing required field rejected
        assert!(validate_custom_fields(&defs, None, &json!({ "notes": "ok" })).is_err());

        // Blank required text rejected
        assert!(
            validate_custom_fields(&defs, None, &json!({ "notes": "   ", "level": "Mid" }))
                .is_err()
        );

        // Text > 500 chars rejected
        let long_text = "a".repeat(501);
        assert!(validate_custom_fields(
            &defs,
            None,
            &json!({ "notes": long_text, "level": "Mid" })
        )
        .is_err());

        // Invalid date format rejected
        assert!(validate_custom_fields(
            &defs,
            None,
            &json!({ "notes": "ok", "level": "Mid", "start_date": "06/01/2026" })
        )
        .is_err());

        // Invalid select option rejected
        assert!(validate_custom_fields(
            &defs,
            None,
            &json!({ "notes": "ok", "level": "Principal" })
        )
        .is_err());

        // Non-boolean checkbox rejected
        assert!(validate_custom_fields(
            &defs,
            None,
            &json!({ "notes": "ok", "level": "Mid", "remote_ok": "yes" })
        )
        .is_err());

        // Update merges existing values, allows clearing optional, rejects clearing required
        let merged = validate_custom_fields(&defs, Some(&ok), &json!({ "budget": null }))
            .expect("clearing optional field should succeed");
        assert!(merged.get("budget").is_none());
        assert_eq!(merged["notes"], "Strong portfolio");

        assert!(validate_custom_fields(&defs, Some(&ok), &json!({ "level": null })).is_err());
    }
}
