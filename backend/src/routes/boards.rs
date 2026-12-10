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
    models::{Board, Column, Item},
    AppState,
};

#[derive(Deserialize)]
pub struct CreateBoardRequest {
    pub name: String,
    pub description: Option<String>,
    pub gamification_enabled: Option<bool>,
    pub allowed_team_ids: Option<Vec<Uuid>>,
}

#[derive(Deserialize)]
pub struct UpdateBoardRequest {
    pub name: Option<String>,
    pub description: Option<String>,
    pub gamification_enabled: Option<bool>,
    pub allowed_team_ids: Option<Vec<Uuid>>,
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
pub struct ReleaseNotesResponse {
    pub board_id: Uuid,
    pub board_name: String,
    pub build_version: Option<String>,
    pub sprint_id: Option<Uuid>,
    pub sprint_name: Option<String>,
    pub bugs: Vec<Item>,
    pub tasks: Vec<Item>,
    pub deals: Vec<Item>,
    pub markdown: String,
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
    let boards = if auth.is_org_admin() {
        sqlx::query_as::<_, Board>(
            r#"
            SELECT
                b.id,
                b.organization_id,
                b.name,
                b.description,
                b.gamification_enabled,
                COALESCE(
                    ARRAY(
                        SELECT bt.team_id
                        FROM board_teams bt
                        WHERE bt.board_id = b.id AND bt.organization_id = b.organization_id
                        ORDER BY bt.team_id
                    ),
                    ARRAY[]::UUID[]
                ) AS allowed_team_ids,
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
                COALESCE(
                    ARRAY(
                        SELECT bt.team_id
                        FROM board_teams bt
                        WHERE bt.board_id = b.id AND bt.organization_id = b.organization_id
                        ORDER BY bt.team_id
                    ),
                    ARRAY[]::UUID[]
                ) AS allowed_team_ids,
                b.created_at
            FROM boards b
            WHERE b.organization_id = $1
              AND (
                  NOT EXISTS (
                      SELECT 1 FROM board_teams bt
                      WHERE bt.board_id = b.id AND bt.organization_id = b.organization_id
                  )
                  OR EXISTS (
                      SELECT 1
                      FROM board_teams bt
                      INNER JOIN team_members tm
                          ON tm.team_id = bt.team_id AND tm.organization_id = bt.organization_id
                      WHERE bt.board_id = b.id
                        AND bt.organization_id = b.organization_id
                        AND tm.user_id = $2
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

    if payload
        .allowed_team_ids
        .as_ref()
        .is_some_and(|ids| !ids.is_empty())
    {
        auth.require_org_admin()?;
    }

    let mut tx = state.db.begin().await?;
    let board_id = Uuid::new_v4();

    let mut board = sqlx::query_as::<_, Board>(
        r#"
        INSERT INTO boards (id, organization_id, name, description, gamification_enabled)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING
            id, organization_id, name, description, gamification_enabled,
            ARRAY[]::UUID[] AS allowed_team_ids,
            created_at
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .bind(&name)
    .bind(payload.description.as_deref().map(str::trim))
    .bind(payload.gamification_enabled.unwrap_or(false))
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
    if payload.allowed_team_ids.is_some() {
        auth.require_org_admin()?;
    }

    let mut tx = state.db.begin().await?;
    ensure_board_access(&mut *tx, &auth, board_id).await?;

    let existing = sqlx::query_as::<_, Board>(
        r#"
        SELECT
            b.id, b.organization_id, b.name, b.description, b.gamification_enabled,
            COALESCE(
                ARRAY(
                    SELECT bt.team_id
                    FROM board_teams bt
                    WHERE bt.board_id = b.id AND bt.organization_id = b.organization_id
                    ORDER BY bt.team_id
                ),
                ARRAY[]::UUID[]
            ) AS allowed_team_ids,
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

    let next_allowed_teams = match payload.allowed_team_ids {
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
                        "team in allowed_team_ids does not belong to this organization".to_string(),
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
    };

    let mut updated = sqlx::query_as::<_, Board>(
        r#"
        UPDATE boards
        SET name = $1, description = $2, gamification_enabled = $3
        WHERE id = $4 AND organization_id = $5
        RETURNING
            id, organization_id, name, description, gamification_enabled,
            ARRAY[]::UUID[] AS allowed_team_ids,
            created_at
        "#,
    )
    .bind(&next_name)
    .bind(&next_description)
    .bind(next_gamification)
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    updated.allowed_team_ids = next_allowed_teams;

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
            COALESCE(
                ARRAY(
                    SELECT bt.team_id
                    FROM board_teams bt
                    WHERE bt.board_id = b.id AND bt.organization_id = b.organization_id
                    ORDER BY bt.team_id
                ),
                ARRAY[]::UUID[]
            ) AS allowed_team_ids,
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
        .await?
    } else {
        sqlx::query_as::<_, Item>(
            r#"
            SELECT
                id, organization_id, board_id, column_id, sprint_id,
                assignee_user_id, assignee_team_id, item_type, title,
                description, priority, severity, build_version, story_points,
                deal_value_cents, deal_contact, position, feedback_count,
                created_by, completed_at, archived_at, created_at, updated_at
            FROM items
            WHERE board_id = $1 AND organization_id = $2 AND archived_at IS NULL
            ORDER BY column_id ASC, position ASC
            "#,
        )
        .bind(board_id)
        .bind(auth.organization_id)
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
        untriaged_feedback_count,
        total_feedback_count,
    }))
}

pub fn format_release_notes_markdown(
    board_name: &str,
    build_version: Option<&str>,
    sprint_name: Option<&str>,
    bugs: &[Item],
    tasks: &[Item],
    deals: &[Item],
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

    if bugs.is_empty() && tasks.is_empty() && deals.is_empty() {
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

    out.trim_end().to_string() + "\n"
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
            COALESCE(
                ARRAY(
                    SELECT bt.team_id
                    FROM board_teams bt
                    WHERE bt.board_id = b.id AND bt.organization_id = b.organization_id
                    ORDER BY bt.team_id
                ),
                ARRAY[]::UUID[]
            ) AS allowed_team_ids,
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
            i.id, i.organization_id, i.board_id, i.column_id, i.sprint_id,
            i.assignee_user_id, i.assignee_team_id, i.item_type, i.title,
            i.description, i.priority, i.severity, i.build_version, i.story_points,
            i.deal_value_cents, i.deal_contact, i.position, i.feedback_count,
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

    let mut bugs = Vec::new();
    let mut tasks = Vec::new();
    let mut deals = Vec::new();

    for item in done_items {
        match item.item_type.as_str() {
            "bug" => bugs.push(item),
            "deal" => deals.push(item),
            _ => tasks.push(item),
        }
    }

    let markdown = format_release_notes_markdown(
        &board.name,
        build_version.as_deref(),
        sprint_name.as_deref(),
        &bugs,
        &tasks,
        &deals,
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
            position: 0,
            feedback_count: if item_type == "bug" { 2 } else { 0 },
            created_by: None,
            completed_at: Some(now),
            archived_at: None,
            created_at: now,
            updated_at: now,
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
}
