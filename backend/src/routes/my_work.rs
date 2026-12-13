use axum::{
    extract::{Query, State},
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{auth::AuthUser, error::AppResult, AppState};

pub const DEFAULT_MY_WORK_DUE_DAYS: i64 = 14;
pub const MIN_MY_WORK_DUE_DAYS: i64 = 1;
pub const MAX_MY_WORK_DUE_DAYS: i64 = 90;
pub const MAX_MY_WORK_ITEMS_PER_LIST: i64 = 200;

#[derive(Debug, Deserialize)]
pub struct MyWorkQuery {
    pub include_done: Option<bool>,
    pub due_days: Option<i64>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct MyWorkItem {
    pub id: Uuid,
    pub board_id: Uuid,
    pub board_name: String,
    pub board_visibility: String,
    pub column_id: Uuid,
    pub column_name: String,
    pub is_done_column: bool,
    pub sprint_id: Option<Uuid>,
    pub sprint_name: Option<String>,
    pub item_type: String,
    pub title: String,
    pub priority: String,
    pub due_date: Option<NaiveDate>,
    pub assignee_team_id: Option<Uuid>,
    pub assignee_team_name: Option<String>,
    pub subtask_total: i64,
    pub subtask_done: i64,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MyWorkSummary {
    pub assigned_open: i64,
    pub overdue_count: i64,
    pub due_soon_count: i64,
    pub watching_open: i64,
    pub team_triage_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MyWorkResponse {
    pub assigned_to_me: Vec<MyWorkItem>,
    pub watching: Vec<MyWorkItem>,
    pub team_triage_count: i64,
    pub summary: MyWorkSummary,
}

#[derive(FromRow)]
struct AssignedSummaryRow {
    assigned_open: i64,
    overdue_count: i64,
    due_soon_count: i64,
}

pub async fn get_my_work(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(query): Query<MyWorkQuery>,
) -> AppResult<Json<MyWorkResponse>> {
    let include_done = query.include_done.unwrap_or(false);
    let due_days = query
        .due_days
        .unwrap_or(DEFAULT_MY_WORK_DUE_DAYS)
        .clamp(MIN_MY_WORK_DUE_DAYS, MAX_MY_WORK_DUE_DAYS) as i32;
    let is_owner = auth.is_org_owner();

    let assigned_to_me = sqlx::query_as::<_, MyWorkItem>(
        r#"
        SELECT
            i.id,
            i.board_id,
            b.name AS board_name,
            b.visibility AS board_visibility,
            i.column_id,
            c.name AS column_name,
            c.is_done_column,
            i.sprint_id,
            s.name AS sprint_name,
            i.item_type,
            i.title,
            i.priority,
            i.due_date,
            i.assignee_team_id,
            t.name AS assignee_team_name,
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
            i.updated_at
        FROM items i
        INNER JOIN boards b
            ON b.id = i.board_id AND b.organization_id = i.organization_id
        INNER JOIN columns c
            ON c.id = i.column_id AND c.organization_id = i.organization_id
        LEFT JOIN sprints s
            ON s.id = i.sprint_id AND s.organization_id = i.organization_id
        LEFT JOIN teams t
            ON t.id = i.assignee_team_id AND t.organization_id = i.organization_id
        WHERE i.organization_id = $1
          AND i.assignee_user_id = $2
          AND i.archived_at IS NULL
          AND ($3::BOOL = true OR c.is_done_column = false)
          AND (
              $4::BOOL = true
              OR b.visibility = 'org'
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
                  FROM board_members bmem
                  WHERE bmem.board_id = b.id
                    AND bmem.organization_id = b.organization_id
                    AND bmem.user_id = $2
              )
          )
        ORDER BY
            CASE WHEN i.due_date IS NULL THEN 1 ELSE 0 END ASC,
            i.due_date ASC,
            CASE i.priority
                WHEN 'critical' THEN 0
                WHEN 'high' THEN 1
                WHEN 'medium' THEN 2
                ELSE 3
            END ASC,
            i.updated_at DESC
        LIMIT $5
        "#,
    )
    .bind(auth.organization_id)
    .bind(auth.user_id)
    .bind(include_done)
    .bind(is_owner)
    .bind(MAX_MY_WORK_ITEMS_PER_LIST)
    .fetch_all(&state.db)
    .await?;

    let watching = sqlx::query_as::<_, MyWorkItem>(
        r#"
        SELECT
            i.id,
            i.board_id,
            b.name AS board_name,
            b.visibility AS board_visibility,
            i.column_id,
            c.name AS column_name,
            c.is_done_column,
            i.sprint_id,
            s.name AS sprint_name,
            i.item_type,
            i.title,
            i.priority,
            i.due_date,
            i.assignee_team_id,
            t.name AS assignee_team_name,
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
            i.updated_at
        FROM item_watchers iw
        INNER JOIN items i
            ON i.id = iw.item_id AND i.organization_id = iw.organization_id
        INNER JOIN boards b
            ON b.id = i.board_id AND b.organization_id = i.organization_id
        INNER JOIN columns c
            ON c.id = i.column_id AND c.organization_id = i.organization_id
        LEFT JOIN sprints s
            ON s.id = i.sprint_id AND s.organization_id = i.organization_id
        LEFT JOIN teams t
            ON t.id = i.assignee_team_id AND t.organization_id = i.organization_id
        WHERE iw.organization_id = $1
          AND iw.user_id = $2
          AND i.archived_at IS NULL
          AND (i.assignee_user_id IS NULL OR i.assignee_user_id <> $2)
          AND ($3::BOOL = true OR c.is_done_column = false)
          AND (
              $4::BOOL = true
              OR b.visibility = 'org'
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
                  FROM board_members bmem
                  WHERE bmem.board_id = b.id
                    AND bmem.organization_id = b.organization_id
                    AND bmem.user_id = $2
              )
          )
        ORDER BY
            CASE WHEN i.due_date IS NULL THEN 1 ELSE 0 END ASC,
            i.due_date ASC,
            CASE i.priority
                WHEN 'critical' THEN 0
                WHEN 'high' THEN 1
                WHEN 'medium' THEN 2
                ELSE 3
            END ASC,
            i.updated_at DESC
        LIMIT $5
        "#,
    )
    .bind(auth.organization_id)
    .bind(auth.user_id)
    .bind(include_done)
    .bind(is_owner)
    .bind(MAX_MY_WORK_ITEMS_PER_LIST)
    .fetch_all(&state.db)
    .await?;

    let assigned_summary = sqlx::query_as::<_, AssignedSummaryRow>(
        r#"
        SELECT
            COUNT(*)::BIGINT AS assigned_open,
            COUNT(*) FILTER (WHERE i.due_date < CURRENT_DATE)::BIGINT AS overdue_count,
            COUNT(*) FILTER (
                WHERE i.due_date >= CURRENT_DATE
                  AND i.due_date <= CURRENT_DATE + $4::INT
            )::BIGINT AS due_soon_count
        FROM items i
        INNER JOIN boards b
            ON b.id = i.board_id AND b.organization_id = i.organization_id
        INNER JOIN columns c
            ON c.id = i.column_id AND c.organization_id = i.organization_id
        WHERE i.organization_id = $1
          AND i.assignee_user_id = $2
          AND i.archived_at IS NULL
          AND c.is_done_column = false
          AND (
              $3::BOOL = true
              OR b.visibility = 'org'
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
                  FROM board_members bmem
                  WHERE bmem.board_id = b.id
                    AND bmem.organization_id = b.organization_id
                    AND bmem.user_id = $2
              )
          )
        "#,
    )
    .bind(auth.organization_id)
    .bind(auth.user_id)
    .bind(is_owner)
    .bind(due_days)
    .fetch_one(&state.db)
    .await?;

    let watching_open: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)::BIGINT
        FROM item_watchers iw
        INNER JOIN items i
            ON i.id = iw.item_id AND i.organization_id = iw.organization_id
        INNER JOIN boards b
            ON b.id = i.board_id AND b.organization_id = i.organization_id
        INNER JOIN columns c
            ON c.id = i.column_id AND c.organization_id = i.organization_id
        WHERE iw.organization_id = $1
          AND iw.user_id = $2
          AND i.archived_at IS NULL
          AND c.is_done_column = false
          AND (i.assignee_user_id IS NULL OR i.assignee_user_id <> $2)
          AND (
              $3::BOOL = true
              OR b.visibility = 'org'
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
                  FROM board_members bmem
                  WHERE bmem.board_id = b.id
                    AND bmem.organization_id = b.organization_id
                    AND bmem.user_id = $2
              )
          )
        "#,
    )
    .bind(auth.organization_id)
    .bind(auth.user_id)
    .bind(is_owner)
    .fetch_one(&state.db)
    .await?;

    let team_triage_count: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)::BIGINT
        FROM items i
        INNER JOIN boards b
            ON b.id = i.board_id AND b.organization_id = i.organization_id
        INNER JOIN columns c
            ON c.id = i.column_id AND c.organization_id = i.organization_id
        INNER JOIN teams t
            ON t.id = i.assignee_team_id AND t.organization_id = i.organization_id
        WHERE i.organization_id = $1
          AND i.assignee_user_id IS NULL
          AND i.archived_at IS NULL
          AND c.is_done_column = false
          AND (
              t.leader_user_id = $2
              OR EXISTS (
                  SELECT 1
                  FROM team_members tm_mgr
                  WHERE tm_mgr.team_id = t.id
                    AND tm_mgr.organization_id = t.organization_id
                    AND tm_mgr.user_id = $2
                    AND tm_mgr.can_manage_roster = true
              )
          )
          AND (
              $3::BOOL = true
              OR b.visibility = 'org'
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
                  FROM board_members bmem
                  WHERE bmem.board_id = b.id
                    AND bmem.organization_id = b.organization_id
                    AND bmem.user_id = $2
              )
          )
        "#,
    )
    .bind(auth.organization_id)
    .bind(auth.user_id)
    .bind(is_owner)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(MyWorkResponse {
        assigned_to_me,
        watching,
        team_triage_count,
        summary: MyWorkSummary {
            assigned_open: assigned_summary.assigned_open,
            overdue_count: assigned_summary.overdue_count,
            due_soon_count: assigned_summary.due_soon_count,
            watching_open,
            team_triage_count,
        },
    }))
}
