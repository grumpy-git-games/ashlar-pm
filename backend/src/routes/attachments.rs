use axum::{
    extract::{Multipart, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::IntoResponse,
    Json,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, ensure_board_manage_access, AuthUser},
    error::{AppError, AppResult},
    models::AttachmentRecord,
    AppState,
};

const INLINE_IMAGE_MIMES: &[&str] = &["image/png", "image/jpeg", "image/webp", "image/gif"];
const ATTACHMENT_ONLY_MIMES: &[&str] = &[
    "application/pdf",
    "text/plain",
    "text/csv",
    "application/json",
    "application/zip",
];

#[derive(Deserialize)]
pub struct DownloadAttachmentQuery {
    pub include_deleted: Option<bool>,
}

#[derive(FromRow)]
struct AttachmentDownloadRow {
    board_id: Uuid,
    original_filename: String,
    content_type: String,
    storage_key: String,
    deleted_at: Option<DateTime<Utc>>,
}

#[derive(FromRow)]
struct AttachmentDeleteRow {
    board_id: Uuid,
    uploaded_by: Option<Uuid>,
    deleted_at: Option<DateTime<Utc>>,
}

struct ParsedUpload {
    original_filename: String,
    content_type: String,
    bytes: Vec<u8>,
    sha256: String,
}

fn normalize_and_validate_mime(raw: Option<&str>) -> AppResult<String> {
    let normalized = raw
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    if INLINE_IMAGE_MIMES.contains(&normalized.as_str())
        || ATTACHMENT_ONLY_MIMES.contains(&normalized.as_str())
    {
        Ok(normalized)
    } else {
        Err(AppError::BadRequest(format!(
            "unsupported or disallowed file content type: {normalized}"
        )))
    }
}

pub fn sanitize_original_filename(raw: Option<&str>) -> String {
    let base = raw.unwrap_or("").rsplit(['/', '\\']).next().unwrap_or("");

    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '"' | '\'' | ';' | '/' | '\\'))
        .collect::<String>()
        .replace("..", "")
        .trim()
        .to_string();

    let truncated: String = cleaned.chars().take(255).collect();
    if truncated.is_empty() {
        "attachment".to_string()
    } else {
        truncated
    }
}

fn safe_header_filename(name: &str) -> String {
    let ascii: String = name
        .chars()
        .filter(|c| c.is_ascii() && !c.is_control() && !matches!(c, '"' | '\\' | ';'))
        .take(200)
        .collect();
    if ascii.is_empty() {
        "attachment".to_string()
    } else {
        ascii
    }
}

async fn read_validated_multipart(
    mut multipart: Multipart,
    max_upload_bytes: usize,
) -> AppResult<ParsedUpload> {
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("invalid multipart upload: {e}")))?
    {
        let field_name = field.name().unwrap_or("");
        let has_filename = field.file_name().is_some();
        if field_name != "file" && !has_filename {
            continue;
        }

        let original_filename = sanitize_original_filename(field.file_name());
        let content_type = normalize_and_validate_mime(field.content_type())?;

        let mut bytes: Vec<u8> = Vec::new();
        while let Some(chunk) = field
            .chunk()
            .await
            .map_err(|e| AppError::BadRequest(format!("failed reading upload stream: {e}")))?
        {
            if bytes.len().saturating_add(chunk.len()) > max_upload_bytes {
                return Err(AppError::PayloadTooLarge(format!(
                    "file exceeds maximum allowed size of {max_upload_bytes} bytes"
                )));
            }
            bytes.extend_from_slice(&chunk);
        }

        if bytes.is_empty() {
            return Err(AppError::BadRequest(
                "uploaded file cannot be empty".to_string(),
            ));
        }

        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        let sha256 = hex::encode(hasher.finalize());

        return Ok(ParsedUpload {
            original_filename,
            content_type,
            bytes,
            sha256,
        });
    }

    Err(AppError::BadRequest(
        "multipart upload must include a 'file' field".to_string(),
    ))
}

pub async fn list_item_attachments(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
) -> AppResult<Json<Vec<AttachmentRecord>>> {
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

    let rows = sqlx::query_as::<_, AttachmentRecord>(
        r#"
        SELECT
            a.id,
            a.organization_id,
            a.board_id,
            a.item_id,
            a.board_message_id,
            a.uploaded_by,
            u.display_name AS uploaded_by_display_name,
            a.original_filename,
            a.content_type,
            a.size_bytes,
            a.sha256,
            a.deleted_at,
            a.deleted_by,
            a.created_at
        FROM attachments a
        LEFT JOIN users u ON u.id = a.uploaded_by
        WHERE a.item_id = $1
          AND a.organization_id = $2
          AND a.deleted_at IS NULL
        ORDER BY a.created_at ASC
        "#,
    )
    .bind(item_id)
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

pub async fn upload_item_attachment(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(item_id): Path<Uuid>,
    multipart: Multipart,
) -> AppResult<(StatusCode, Json<AttachmentRecord>)> {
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

    let parsed = read_validated_multipart(multipart, state.max_upload_bytes).await?;

    let attachment_id = Uuid::new_v4();
    let storage_key = format!("{}/{}", auth.organization_id, attachment_id);
    state
        .attachment_storage
        .put(&storage_key, &parsed.bytes)
        .await?;

    let created_at = match sqlx::query_scalar::<_, DateTime<Utc>>(
        r#"
        INSERT INTO attachments (
            id, organization_id, board_id, item_id, board_message_id,
            uploaded_by, original_filename, content_type, size_bytes, sha256, storage_key
        )
        VALUES ($1, $2, $3, $4, NULL, $5, $6, $7, $8, $9, $10)
        RETURNING created_at
        "#,
    )
    .bind(attachment_id)
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(item_id)
    .bind(auth.user_id)
    .bind(&parsed.original_filename)
    .bind(&parsed.content_type)
    .bind(parsed.bytes.len() as i64)
    .bind(&parsed.sha256)
    .bind(&storage_key)
    .fetch_one(&state.db)
    .await
    {
        Ok(ts) => ts,
        Err(err) => {
            let _ = state.attachment_storage.delete(&storage_key).await;
            return Err(err.into());
        }
    };

    Ok((
        StatusCode::CREATED,
        Json(AttachmentRecord {
            id: attachment_id,
            organization_id: auth.organization_id,
            board_id,
            item_id: Some(item_id),
            board_message_id: None,
            uploaded_by: Some(auth.user_id),
            uploaded_by_display_name: Some(auth.display_name),
            original_filename: parsed.original_filename,
            content_type: parsed.content_type,
            size_bytes: parsed.bytes.len() as i64,
            sha256: parsed.sha256,
            deleted_at: None,
            deleted_by: None,
            created_at,
        }),
    ))
}

pub async fn list_board_message_attachments(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(message_id): Path<Uuid>,
) -> AppResult<Json<Vec<AttachmentRecord>>> {
    let row: Option<(Uuid, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT board_id, deleted_at FROM board_messages WHERE id = $1 AND organization_id = $2",
    )
    .bind(message_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?;

    let (board_id, deleted_at) =
        row.ok_or_else(|| AppError::NotFound("board message not found".to_string()))?;
    ensure_board_access(&state.db, &auth, board_id)
        .await
        .map_err(|_| AppError::NotFound("board message not found".to_string()))?;

    if deleted_at.is_some() {
        return Ok(Json(Vec::new()));
    }

    let rows = sqlx::query_as::<_, AttachmentRecord>(
        r#"
        SELECT
            a.id,
            a.organization_id,
            a.board_id,
            a.item_id,
            a.board_message_id,
            a.uploaded_by,
            u.display_name AS uploaded_by_display_name,
            a.original_filename,
            a.content_type,
            a.size_bytes,
            a.sha256,
            a.deleted_at,
            a.deleted_by,
            a.created_at
        FROM attachments a
        LEFT JOIN users u ON u.id = a.uploaded_by
        WHERE a.board_message_id = $1
          AND a.organization_id = $2
          AND a.deleted_at IS NULL
        ORDER BY a.created_at ASC
        "#,
    )
    .bind(message_id)
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

pub async fn upload_board_message_attachment(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(message_id): Path<Uuid>,
    multipart: Multipart,
) -> AppResult<(StatusCode, Json<AttachmentRecord>)> {
    let row: Option<(Uuid, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT board_id, deleted_at FROM board_messages WHERE id = $1 AND organization_id = $2",
    )
    .bind(message_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?;

    let (board_id, deleted_at) =
        row.ok_or_else(|| AppError::NotFound("board message not found".to_string()))?;
    ensure_board_access(&state.db, &auth, board_id)
        .await
        .map_err(|_| AppError::NotFound("board message not found".to_string()))?;

    if deleted_at.is_some() {
        return Err(AppError::Conflict(
            "cannot upload attachments to a deleted message".to_string(),
        ));
    }

    let parsed = read_validated_multipart(multipart, state.max_upload_bytes).await?;

    let attachment_id = Uuid::new_v4();
    let storage_key = format!("{}/{}", auth.organization_id, attachment_id);
    state
        .attachment_storage
        .put(&storage_key, &parsed.bytes)
        .await?;

    let created_at = match sqlx::query_scalar::<_, DateTime<Utc>>(
        r#"
        INSERT INTO attachments (
            id, organization_id, board_id, item_id, board_message_id,
            uploaded_by, original_filename, content_type, size_bytes, sha256, storage_key
        )
        VALUES ($1, $2, $3, NULL, $4, $5, $6, $7, $8, $9, $10)
        RETURNING created_at
        "#,
    )
    .bind(attachment_id)
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(message_id)
    .bind(auth.user_id)
    .bind(&parsed.original_filename)
    .bind(&parsed.content_type)
    .bind(parsed.bytes.len() as i64)
    .bind(&parsed.sha256)
    .bind(&storage_key)
    .fetch_one(&state.db)
    .await
    {
        Ok(ts) => ts,
        Err(err) => {
            let _ = state.attachment_storage.delete(&storage_key).await;
            return Err(err.into());
        }
    };

    Ok((
        StatusCode::CREATED,
        Json(AttachmentRecord {
            id: attachment_id,
            organization_id: auth.organization_id,
            board_id,
            item_id: None,
            board_message_id: Some(message_id),
            uploaded_by: Some(auth.user_id),
            uploaded_by_display_name: Some(auth.display_name),
            original_filename: parsed.original_filename,
            content_type: parsed.content_type,
            size_bytes: parsed.bytes.len() as i64,
            sha256: parsed.sha256,
            deleted_at: None,
            deleted_by: None,
            created_at,
        }),
    ))
}

pub async fn download_attachment(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(attachment_id): Path<Uuid>,
    Query(query): Query<DownloadAttachmentQuery>,
) -> AppResult<impl IntoResponse> {
    let row = sqlx::query_as::<_, AttachmentDownloadRow>(
        r#"
        SELECT board_id, original_filename, content_type, storage_key, deleted_at
        FROM attachments
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(attachment_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("attachment not found".to_string()))?;

    ensure_board_access(&state.db, &auth, row.board_id)
        .await
        .map_err(|_| AppError::NotFound("attachment not found".to_string()))?;

    if row.deleted_at.is_some() {
        let include_deleted = query.include_deleted.unwrap_or(false);
        if !include_deleted {
            return Err(AppError::NotFound("attachment not found".to_string()));
        }
        ensure_board_manage_access(&state.db, &auth, row.board_id)
            .await
            .map_err(|_| AppError::NotFound("attachment not found".to_string()))?;
    }

    let bytes = state.attachment_storage.get(&row.storage_key).await?;

    let mut headers = HeaderMap::new();
    let content_type_val = HeaderValue::from_str(&row.content_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    headers.insert(header::CONTENT_TYPE, content_type_val);
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );

    let disposition_kind = if INLINE_IMAGE_MIMES.contains(&row.content_type.as_str()) {
        "inline"
    } else {
        "attachment"
    };
    let safe_name = safe_header_filename(&row.original_filename);
    let disposition_val =
        HeaderValue::from_str(&format!("{disposition_kind}; filename=\"{safe_name}\""))
            .unwrap_or_else(|_| HeaderValue::from_static("attachment; filename=\"attachment\""));
    headers.insert(header::CONTENT_DISPOSITION, disposition_val);

    Ok((StatusCode::OK, headers, bytes))
}

pub async fn delete_attachment(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(attachment_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let row = sqlx::query_as::<_, AttachmentDeleteRow>(
        r#"
        SELECT board_id, uploaded_by, deleted_at
        FROM attachments
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(attachment_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("attachment not found".to_string()))?;

    ensure_board_access(&state.db, &auth, row.board_id)
        .await
        .map_err(|_| AppError::NotFound("attachment not found".to_string()))?;

    let is_uploader = row.uploaded_by == Some(auth.user_id);
    if !is_uploader {
        ensure_board_manage_access(&state.db, &auth, row.board_id)
            .await
            .map_err(|_| {
                AppError::Forbidden(
                    "only the uploader or a board manager/admin can delete this attachment"
                        .to_string(),
                )
            })?;
    }

    if row.deleted_at.is_none() {
        sqlx::query(
            r#"
            UPDATE attachments
            SET deleted_at = now(), deleted_by = $1
            WHERE id = $2 AND organization_id = $3 AND deleted_at IS NULL
            "#,
        )
        .bind(auth.user_id)
        .bind(attachment_id)
        .bind(auth.organization_id)
        .execute(&state.db)
        .await?;
    }

    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_traversal_filenames() {
        assert_eq!(
            sanitize_original_filename(Some("../../etc/passwd")),
            "passwd"
        );
        assert_eq!(
            sanitize_original_filename(Some("C:\\Users\\test\\shot;1.png")),
            "shot1.png"
        );
        assert_eq!(sanitize_original_filename(Some("...")), ".");
        assert_eq!(sanitize_original_filename(None), "attachment");
    }

    #[test]
    fn validates_allowed_and_blocked_mimes() {
        assert_eq!(
            normalize_and_validate_mime(Some("image/png")).unwrap(),
            "image/png"
        );
        assert_eq!(
            normalize_and_validate_mime(Some("text/plain; charset=utf-8")).unwrap(),
            "text/plain"
        );
        assert!(normalize_and_validate_mime(Some("text/html")).is_err());
        assert!(normalize_and_validate_mime(Some("image/svg+xml")).is_err());
        assert!(normalize_and_validate_mime(Some("application/javascript")).is_err());
    }
}
