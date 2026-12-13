use axum::{
    extract::{Path, Query, State},
    http::{
        header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS},
        HeaderMap, HeaderValue, StatusCode,
    },
    response::IntoResponse,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, ensure_board_manage_access, AuthUser},
    error::{AppError, AppResult},
    models::{BoardCustomField, Column, CommunicationRevision, Sprint},
    AppState,
};

pub const MAX_AUDIT_EXPORT_ROWS: i64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportFormat {
    Csv,
    Json,
}

fn parse_export_format(raw: Option<&str>) -> AppResult<ExportFormat> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(ExportFormat::Json),
        Some(v) if v.eq_ignore_ascii_case("json") => Ok(ExportFormat::Json),
        Some(v) if v.eq_ignore_ascii_case("csv") => Ok(ExportFormat::Csv),
        Some(_) => Err(AppError::BadRequest(
            "format must be either 'csv' or 'json'".to_string(),
        )),
    }
}

/// Neutralizes CSV formula injection (DDE / spreadsheet formula execution) by prefixing a
/// single quote (`'`) whenever the raw or left-trimmed value starts with `=`, `+`, `-`, `@`,
/// `\t`, or `\r`.
pub fn sanitize_csv_cell(raw: &str) -> String {
    let starts_dangerous = |s: &str| {
        s.chars()
            .next()
            .is_some_and(|ch| matches!(ch, '=' | '+' | '-' | '@' | '\t' | '\r'))
    };

    if starts_dangerous(raw) || starts_dangerous(raw.trim_start()) {
        format!("'{raw}")
    } else {
        raw.to_string()
    }
}

fn escape_csv_cell(raw: &str) -> String {
    let safe = sanitize_csv_cell(raw);
    if safe.contains([',', '"', '\n', '\r']) {
        let doubled = safe.replace('"', "\"\"");
        format!("\"{doubled}\"")
    } else {
        safe
    }
}

pub fn format_csv_row(cells: &[String]) -> String {
    let escaped: Vec<String> = cells.iter().map(|c| escape_csv_cell(c)).collect();
    let mut line = escaped.join(",");
    line.push_str("\r\n");
    line
}

pub fn sanitize_export_filename(board_name: &str, suffix: &str, ext: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in board_name.trim().to_ascii_lowercase().chars() {
        if slug.len() >= 48 {
            break;
        }
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let clean = slug.trim_matches('-');
    let base = if clean.is_empty() { "board" } else { clean };
    format!("{base}-{suffix}.{ext}")
}

fn build_download_response(
    content_type: &'static str,
    filename: &str,
    body: Vec<u8>,
) -> AppResult<impl IntoResponse> {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let disposition = format!("attachment; filename=\"{filename}\"");
    let disp_val = HeaderValue::from_str(&disposition)
        .map_err(|e| AppError::Internal(format!("invalid Content-Disposition header: {e}")))?;
    headers.insert(CONTENT_DISPOSITION, disp_val);
    Ok((StatusCode::OK, headers, body))
}

#[derive(Deserialize)]
pub struct BoardExportQuery {
    pub format: Option<String>,
    pub include_archived: Option<bool>,
}

#[derive(Deserialize)]
pub struct AuditExportQuery {
    pub format: Option<String>,
    pub entity_type: Option<String>,
    pub actor_user_id: Option<Uuid>,
}

#[derive(Serialize, FromRow)]
struct ExportBoardMeta {
    id: Uuid,
    organization_id: Uuid,
    name: String,
    description: Option<String>,
    visibility: String,
    category_name: Option<String>,
    gamification_enabled: bool,
    default_item_type: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(Serialize, FromRow)]
struct ExportBoardItemRow {
    id: Uuid,
    title: String,
    item_type: String,
    column_id: Uuid,
    column_name: String,
    sprint_id: Option<Uuid>,
    sprint_name: Option<String>,
    priority: String,
    severity: Option<String>,
    build_version: Option<String>,
    story_points: Option<i32>,
    assignee_user_id: Option<Uuid>,
    assignee_display_name: Option<String>,
    assignee_email: Option<String>,
    assignee_team_id: Option<Uuid>,
    assignee_team_name: Option<String>,
    parent_item_id: Option<Uuid>,
    parent_title: Option<String>,
    deal_value_cents: Option<i64>,
    deal_contact: Option<String>,
    due_date: Option<NaiveDate>,
    feedback_count: i32,
    description: Option<String>,
    custom_fields: Value,
    completed_at: Option<DateTime<Utc>>,
    archived_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Serialize)]
struct BoardExportJson {
    exported_at: DateTime<Utc>,
    include_archived: bool,
    board: ExportBoardMeta,
    columns: Vec<Column>,
    sprints: Vec<Sprint>,
    custom_fields: Vec<BoardCustomField>,
    items: Vec<ExportBoardItemRow>,
}

#[derive(Serialize, FromRow)]
struct AuditBoardHeader {
    id: Uuid,
    name: String,
    visibility: String,
}

#[derive(Serialize, FromRow)]
struct DeletedAttachmentAuditRow {
    id: Uuid,
    organization_id: Uuid,
    board_id: Uuid,
    item_id: Option<Uuid>,
    board_message_id: Option<Uuid>,
    uploaded_by: Option<Uuid>,
    uploaded_by_display_name: Option<String>,
    original_filename: String,
    content_type: String,
    size_bytes: i64,
    sha256: String,
    deleted_at: Option<DateTime<Utc>>,
    deleted_by: Option<Uuid>,
    deleted_by_display_name: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(Serialize)]
struct AuditExportFilters {
    entity_type: Option<String>,
    actor_user_id: Option<Uuid>,
}

#[derive(Serialize)]
struct CommunicationAuditExportJson {
    exported_at: DateTime<Utc>,
    board_id: Uuid,
    board_name: String,
    visibility: String,
    filters: AuditExportFilters,
    revisions: Vec<CommunicationRevision>,
    deleted_attachments: Vec<DeletedAttachmentAuditRow>,
}

pub async fn export_board(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Query(query): Query<BoardExportQuery>,
) -> AppResult<impl IntoResponse> {
    let format = parse_export_format(query.format.as_deref())?;
    let include_archived = query.include_archived.unwrap_or(false);

    ensure_board_access(&state.db, &auth, board_id).await?;

    let board = sqlx::query_as::<_, ExportBoardMeta>(
        r#"
        SELECT
            b.id,
            b.organization_id,
            b.name,
            b.description,
            b.visibility,
            bc.name AS category_name,
            b.gamification_enabled,
            b.default_item_type,
            b.created_at
        FROM boards b
        LEFT JOIN board_categories bc
            ON bc.id = b.category_id AND bc.organization_id = b.organization_id
        WHERE b.id = $1 AND b.organization_id = $2
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("board not found".to_string()))?;

    let items = sqlx::query_as::<_, ExportBoardItemRow>(
        r#"
        SELECT
            i.id,
            i.title,
            i.item_type,
            i.column_id,
            c.name AS column_name,
            i.sprint_id,
            s.name AS sprint_name,
            i.priority,
            i.severity,
            i.build_version,
            i.story_points,
            i.assignee_user_id,
            u.display_name AS assignee_display_name,
            u.email AS assignee_email,
            i.assignee_team_id,
            t.name AS assignee_team_name,
            i.parent_item_id,
            p.title AS parent_title,
            i.deal_value_cents,
            i.deal_contact,
            i.due_date,
            i.feedback_count,
            i.description,
            i.custom_fields,
            i.completed_at,
            i.archived_at,
            i.created_at,
            i.updated_at
        FROM items i
        INNER JOIN columns c
            ON c.id = i.column_id AND c.organization_id = i.organization_id
        LEFT JOIN sprints s
            ON s.id = i.sprint_id AND s.organization_id = i.organization_id
        LEFT JOIN users u
            ON u.id = i.assignee_user_id
        LEFT JOIN teams t
            ON t.id = i.assignee_team_id AND t.organization_id = i.organization_id
        LEFT JOIN items p
            ON p.id = i.parent_item_id AND p.organization_id = i.organization_id
        WHERE i.organization_id = $1
          AND i.board_id = $2
          AND ($3::BOOL OR i.archived_at IS NULL)
        ORDER BY c.position ASC, i.position ASC, i.created_at ASC
        "#,
    )
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(include_archived)
    .fetch_all(&state.db)
    .await?;

    match format {
        ExportFormat::Json => {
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

            let sprints = sqlx::query_as::<_, Sprint>(
                r#"
                SELECT id, organization_id, board_id, name, goal, status, start_date, end_date, created_at
                FROM sprints
                WHERE board_id = $1 AND organization_id = $2
                ORDER BY start_date DESC, created_at DESC
                "#,
            )
            .bind(board_id)
            .bind(auth.organization_id)
            .fetch_all(&state.db)
            .await?;

            let custom_fields = sqlx::query_as::<_, BoardCustomField>(
                r#"
                SELECT id, organization_id, board_id, field_key, label, field_type, options, required, show_on_card, position, created_at
                FROM board_custom_fields
                WHERE board_id = $1 AND organization_id = $2
                ORDER BY position ASC
                "#,
            )
            .bind(board_id)
            .bind(auth.organization_id)
            .fetch_all(&state.db)
            .await?;

            let filename = sanitize_export_filename(&board.name, "export", "json");
            let payload = BoardExportJson {
                exported_at: Utc::now(),
                include_archived,
                board,
                columns,
                sprints,
                custom_fields,
                items,
            };
            let body = serde_json::to_vec_pretty(&payload).map_err(|e| {
                AppError::Internal(format!("failed to serialize board export: {e}"))
            })?;
            build_download_response("application/json; charset=utf-8", &filename, body)
        }
        ExportFormat::Csv => {
            let filename = sanitize_export_filename(&board.name, "export", "csv");
            let mut csv = String::new();
            let header: Vec<String> = [
                "id",
                "title",
                "item_type",
                "column",
                "sprint",
                "priority",
                "severity",
                "build_version",
                "story_points",
                "assignee_name",
                "assignee_email",
                "team_name",
                "parent_title",
                "deal_value_cents",
                "deal_contact",
                "due_date",
                "feedback_count",
                "completed_at",
                "archived_at",
                "created_at",
                "updated_at",
                "description",
                "custom_fields",
            ]
            .into_iter()
            .map(str::to_string)
            .collect();
            csv.push_str(&format_csv_row(&header));

            for item in &items {
                let custom_fields_str = if item.custom_fields.is_null()
                    || item.custom_fields.as_object().is_some_and(|m| m.is_empty())
                {
                    String::new()
                } else {
                    item.custom_fields.to_string()
                };

                let row = vec![
                    item.id.to_string(),
                    item.title.clone(),
                    item.item_type.clone(),
                    item.column_name.clone(),
                    item.sprint_name.clone().unwrap_or_default(),
                    item.priority.clone(),
                    item.severity.clone().unwrap_or_default(),
                    item.build_version.clone().unwrap_or_default(),
                    item.story_points.map(|v| v.to_string()).unwrap_or_default(),
                    item.assignee_display_name.clone().unwrap_or_default(),
                    item.assignee_email.clone().unwrap_or_default(),
                    item.assignee_team_name.clone().unwrap_or_default(),
                    item.parent_title.clone().unwrap_or_default(),
                    item.deal_value_cents
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    item.deal_contact.clone().unwrap_or_default(),
                    item.due_date.map(|d| d.to_string()).unwrap_or_default(),
                    item.feedback_count.to_string(),
                    item.completed_at
                        .map(|t| t.to_rfc3339())
                        .unwrap_or_default(),
                    item.archived_at.map(|t| t.to_rfc3339()).unwrap_or_default(),
                    item.created_at.to_rfc3339(),
                    item.updated_at.to_rfc3339(),
                    item.description.clone().unwrap_or_default(),
                    custom_fields_str,
                ];
                csv.push_str(&format_csv_row(&row));
            }

            build_download_response("text/csv; charset=utf-8", &filename, csv.into_bytes())
        }
    }
}

pub async fn export_board_communication_audit(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Query(query): Query<AuditExportQuery>,
) -> AppResult<impl IntoResponse> {
    let format = parse_export_format(query.format.as_deref())?;

    ensure_board_access(&state.db, &auth, board_id).await?;
    ensure_board_manage_access(&state.db, &auth, board_id).await?;

    let entity_type = match query
        .entity_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some("item_comment") => Some("item_comment"),
        Some("board_message") => Some("board_message"),
        Some(_) => {
            return Err(AppError::BadRequest(
                "entity_type must be one of item_comment, board_message".to_string(),
            ));
        }
        None => None,
    };

    let board = sqlx::query_as::<_, AuditBoardHeader>(
        "SELECT id, name, visibility FROM boards WHERE id = $1 AND organization_id = $2",
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("board not found".to_string()))?;

    let revisions = sqlx::query_as::<_, CommunicationRevision>(
        r#"
        SELECT
            r.seq,
            r.id,
            r.organization_id,
            r.board_id,
            r.entity_type,
            r.entity_id,
            r.item_id,
            r.action,
            r.actor_user_id,
            u.display_name AS actor_display_name,
            u.email AS actor_email,
            r.previous_body,
            r.new_body,
            r.reason,
            r.created_at
        FROM communication_revisions r
        LEFT JOIN users u ON u.id = r.actor_user_id
        WHERE r.organization_id = $1
          AND r.board_id = $2
          AND ($3::TEXT IS NULL OR r.entity_type = $3)
          AND ($4::UUID IS NULL OR r.actor_user_id = $4)
        ORDER BY r.seq DESC
        LIMIT $5
        "#,
    )
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(entity_type)
    .bind(query.actor_user_id)
    .bind(MAX_AUDIT_EXPORT_ROWS)
    .fetch_all(&state.db)
    .await?;

    let deleted_attachments = sqlx::query_as::<_, DeletedAttachmentAuditRow>(
        r#"
        SELECT
            a.id,
            a.organization_id,
            a.board_id,
            a.item_id,
            a.board_message_id,
            a.uploaded_by,
            up.display_name AS uploaded_by_display_name,
            a.original_filename,
            a.content_type,
            a.size_bytes,
            a.sha256,
            a.deleted_at,
            a.deleted_by,
            del.display_name AS deleted_by_display_name,
            a.created_at
        FROM attachments a
        LEFT JOIN users up ON up.id = a.uploaded_by
        LEFT JOIN users del ON del.id = a.deleted_by
        WHERE a.organization_id = $1
          AND a.board_id = $2
          AND a.deleted_at IS NOT NULL
        ORDER BY a.deleted_at DESC
        LIMIT $3
        "#,
    )
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(MAX_AUDIT_EXPORT_ROWS)
    .fetch_all(&state.db)
    .await?;

    match format {
        ExportFormat::Json => {
            let filename = sanitize_export_filename(&board.name, "communication-audit", "json");
            let payload = CommunicationAuditExportJson {
                exported_at: Utc::now(),
                board_id: board.id,
                board_name: board.name,
                visibility: board.visibility,
                filters: AuditExportFilters {
                    entity_type: entity_type.map(str::to_string),
                    actor_user_id: query.actor_user_id,
                },
                revisions,
                deleted_attachments,
            };
            let body = serde_json::to_vec_pretty(&payload).map_err(|e| {
                AppError::Internal(format!("failed to serialize audit export: {e}"))
            })?;
            build_download_response("application/json; charset=utf-8", &filename, body)
        }
        ExportFormat::Csv => {
            let filename = sanitize_export_filename(&board.name, "communication-audit", "csv");
            let mut csv = String::new();
            let header: Vec<String> = [
                "record_kind",
                "seq",
                "id",
                "entity_type",
                "entity_id",
                "item_id",
                "action",
                "actor_user_id",
                "actor_display_name",
                "actor_email",
                "previous_body",
                "new_body",
                "reason",
                "original_filename",
                "content_type",
                "size_bytes",
                "sha256",
                "deleted_by",
                "timestamp",
            ]
            .into_iter()
            .map(str::to_string)
            .collect();
            csv.push_str(&format_csv_row(&header));

            for rev in &revisions {
                let row = vec![
                    "communication_revision".to_string(),
                    rev.seq.to_string(),
                    rev.id.to_string(),
                    rev.entity_type.clone(),
                    rev.entity_id.to_string(),
                    rev.item_id.map(|v| v.to_string()).unwrap_or_default(),
                    rev.action.clone(),
                    rev.actor_user_id.map(|v| v.to_string()).unwrap_or_default(),
                    rev.actor_display_name.clone().unwrap_or_default(),
                    rev.actor_email.clone().unwrap_or_default(),
                    rev.previous_body.clone().unwrap_or_default(),
                    rev.new_body.clone().unwrap_or_default(),
                    rev.reason.clone().unwrap_or_default(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    rev.created_at.to_rfc3339(),
                ];
                csv.push_str(&format_csv_row(&row));
            }

            for att in &deleted_attachments {
                let entity_type_label = if att.item_id.is_some() {
                    "item_attachment"
                } else {
                    "board_message_attachment"
                };
                let entity_id = att
                    .item_id
                    .or(att.board_message_id)
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                let row = vec![
                    "deleted_attachment".to_string(),
                    String::new(),
                    att.id.to_string(),
                    entity_type_label.to_string(),
                    entity_id,
                    att.item_id.map(|v| v.to_string()).unwrap_or_default(),
                    "deleted".to_string(),
                    att.deleted_by.map(|v| v.to_string()).unwrap_or_default(),
                    att.deleted_by_display_name.clone().unwrap_or_default(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    att.original_filename.clone(),
                    att.content_type.clone(),
                    att.size_bytes.to_string(),
                    att.sha256.clone(),
                    att.deleted_by.map(|v| v.to_string()).unwrap_or_default(),
                    att.deleted_at.unwrap_or(att.created_at).to_rfc3339(),
                ];
                csv.push_str(&format_csv_row(&row));
            }

            build_download_response("text/csv; charset=utf-8", &filename, csv.into_bytes())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutralizes_csv_formula_prefixes_and_leading_whitespace() {
        assert_eq!(
            sanitize_csv_cell("=CMD|' /C calc'!A0"),
            "'=CMD|' /C calc'!A0"
        );
        assert_eq!(sanitize_csv_cell("+1+1"), "'+1+1");
        assert_eq!(sanitize_csv_cell("-2+3"), "'-2+3");
        assert_eq!(sanitize_csv_cell("@SUM(A1:A2)"), "'@SUM(A1:A2)");
        assert_eq!(sanitize_csv_cell("\t=1+1"), "'\t=1+1");
        assert_eq!(sanitize_csv_cell("\r=1+1"), "'\r=1+1");
        assert_eq!(
            sanitize_csv_cell("   =HYPERLINK(\"http://evil\")"),
            "'   =HYPERLINK(\"http://evil\")"
        );
        assert_eq!(sanitize_csv_cell("Normal card title"), "Normal card title");
        assert_eq!(sanitize_csv_cell(""), "");
    }

    #[test]
    fn formats_rfc4180_rows_with_quotes_and_newlines() {
        let row = format_csv_row(&[
            "plain".to_string(),
            "hello, \"world\"".to_string(),
            "=1+1,2".to_string(),
            "line1\nline2".to_string(),
        ]);
        assert_eq!(
            row,
            "plain,\"hello, \"\"world\"\"\",\"'=1+1,2\",\"line1\nline2\"\r\n"
        );
    }

    #[test]
    fn sanitizes_export_filenames() {
        assert_eq!(
            sanitize_export_filename("HR / Safety & Cases!!", "communication-audit", "csv"),
            "hr-safety-cases-communication-audit.csv"
        );
        assert_eq!(
            sanitize_export_filename("   !!!   ", "export", "json"),
            "board-export.json"
        );
    }
}
