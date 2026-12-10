use std::collections::HashMap;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    models::{Sprint, SprintDailySnapshot},
    AppState,
};

const VALID_SPRINT_STATUSES: &[&str] = &["planned", "active", "completed"];
pub const MAX_SPRINT_DURATION_DAYS: i64 = 365;

#[derive(Deserialize)]
pub struct CreateSprintRequest {
    pub name: String,
    pub goal: Option<String>,
    pub status: Option<String>,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
}

#[derive(Deserialize)]
pub struct UpdateSprintRequest {
    pub name: Option<String>,
    pub goal: Option<Option<String>>,
    pub status: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
}

#[derive(Debug, Clone, Copy, Default, FromRow)]
pub struct SprintScopeTotals {
    pub total_points: i32,
    pub remaining_points: i32,
    pub total_items: i32,
    pub remaining_items: i32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BurndownDay {
    pub date: NaiveDate,
    pub ideal_remaining_points: f64,
    pub actual_remaining_points: Option<i32>,
    pub ideal_remaining_items: f64,
    pub actual_remaining_items: Option<i32>,
    pub total_points: Option<i32>,
    pub total_items: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BurndownResponse {
    pub sprint: Sprint,
    pub total_points: i32,
    pub remaining_points: i32,
    pub total_items: i32,
    pub remaining_items: i32,
    pub days: Vec<BurndownDay>,
}

fn validate_sprint_status(val: &str) -> AppResult<&str> {
    if VALID_SPRINT_STATUSES.contains(&val) {
        Ok(val)
    } else {
        Err(AppError::BadRequest(format!(
            "invalid status: must be one of {}",
            VALID_SPRINT_STATUSES.join(", ")
        )))
    }
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    match err {
        sqlx::Error::Database(db_err) => db_err.code().as_deref() == Some("23505"),
        _ => false,
    }
}

fn round2(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

pub fn compute_burndown_days(
    start_date: NaiveDate,
    end_date: NaiveDate,
    baseline_points: i32,
    baseline_items: i32,
    snapshots: &[SprintDailySnapshot],
) -> Vec<BurndownDay> {
    if end_date < start_date {
        return Vec::new();
    }

    let snapshot_map: HashMap<NaiveDate, &SprintDailySnapshot> = snapshots
        .iter()
        .map(|snap| (snap.snapshot_date, snap))
        .collect();

    let total_days = (end_date - start_date).num_days();
    let mut days = Vec::with_capacity((total_days + 1) as usize);

    for offset in 0..=total_days {
        let date = start_date + Duration::days(offset);
        let fraction = if total_days == 0 {
            0.0
        } else {
            (total_days - offset) as f64 / total_days as f64
        };
        let ideal_remaining_points = round2(baseline_points as f64 * fraction);
        let ideal_remaining_items = round2(baseline_items as f64 * fraction);

        let snap = snapshot_map.get(&date).copied();
        days.push(BurndownDay {
            date,
            ideal_remaining_points,
            actual_remaining_points: snap.map(|s| s.remaining_points),
            ideal_remaining_items,
            actual_remaining_items: snap.map(|s| s.remaining_items),
            total_points: snap.map(|s| s.total_points),
            total_items: snap.map(|s| s.total_items),
        });
    }

    days
}

pub async fn query_sprint_totals_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    sprint_id: Uuid,
) -> AppResult<SprintScopeTotals> {
    let totals = sqlx::query_as::<_, SprintScopeTotals>(
        r#"
        SELECT
            COALESCE(SUM(COALESCE(i.story_points, 0)), 0)::INTEGER AS total_points,
            COALESCE(
                SUM(CASE WHEN c.is_done_column THEN 0 ELSE COALESCE(i.story_points, 0) END),
                0
            )::INTEGER AS remaining_points,
            COUNT(i.id)::INTEGER AS total_items,
            COUNT(i.id) FILTER (WHERE NOT c.is_done_column)::INTEGER AS remaining_items
        FROM items i
        INNER JOIN columns c ON c.id = i.column_id AND c.organization_id = i.organization_id
        WHERE i.sprint_id = $1 AND i.organization_id = $2 AND i.archived_at IS NULL
        "#,
    )
    .bind(sprint_id)
    .bind(organization_id)
    .fetch_one(&mut **tx)
    .await?;

    Ok(totals)
}

/// Atomically recalculates today's `sprint_daily_snapshots` row for `sprint_id`
/// if and only if that sprint belongs to `organization_id` and has `status = 'active'`.
pub async fn recalculate_active_sprint_snapshot(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    sprint_id: Uuid,
) -> AppResult<Option<SprintDailySnapshot>> {
    let is_active: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM sprints
            WHERE id = $1 AND organization_id = $2 AND status = 'active'
        )
        "#,
    )
    .bind(sprint_id)
    .bind(organization_id)
    .fetch_one(&mut **tx)
    .await?;

    if !is_active {
        return Ok(None);
    }

    let totals = query_sprint_totals_tx(tx, organization_id, sprint_id).await?;
    let today = Utc::now().date_naive();

    let snapshot = sqlx::query_as::<_, SprintDailySnapshot>(
        r#"
        INSERT INTO sprint_daily_snapshots (
            sprint_id, organization_id, snapshot_date,
            total_points, remaining_points, total_items, remaining_items
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        ON CONFLICT (sprint_id, snapshot_date)
        DO UPDATE SET
            total_points = EXCLUDED.total_points,
            remaining_points = EXCLUDED.remaining_points,
            total_items = EXCLUDED.total_items,
            remaining_items = EXCLUDED.remaining_items
        RETURNING
            sprint_id, organization_id, snapshot_date,
            total_points, remaining_points, total_items, remaining_items
        "#,
    )
    .bind(sprint_id)
    .bind(organization_id)
    .bind(today)
    .bind(totals.total_points)
    .bind(totals.remaining_points)
    .bind(totals.total_items)
    .bind(totals.remaining_items)
    .fetch_one(&mut **tx)
    .await?;

    Ok(Some(snapshot))
}

pub async fn list_sprints(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
) -> AppResult<Json<Vec<Sprint>>> {
    let board_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM boards WHERE id = $1 AND organization_id = $2)",
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_one(&state.db)
    .await?;

    if !board_exists {
        return Err(AppError::NotFound("board not found".to_string()));
    }

    let sprints = sqlx::query_as::<_, Sprint>(
        r#"
        SELECT id, organization_id, board_id, name, goal, status, start_date, end_date, created_at
        FROM sprints
        WHERE board_id = $1 AND organization_id = $2
        ORDER BY
            CASE status WHEN 'active' THEN 0 WHEN 'planned' THEN 1 ELSE 2 END,
            start_date DESC,
            created_at DESC
        "#,
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(sprints))
}

pub async fn create_sprint(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Json(payload): Json<CreateSprintRequest>,
) -> AppResult<(StatusCode, Json<Sprint>)> {
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("sprint name is required".to_string()));
    }

    if payload.end_date < payload.start_date {
        return Err(AppError::BadRequest(
            "end_date must be on or after start_date".to_string(),
        ));
    }
    if (payload.end_date - payload.start_date).num_days() > MAX_SPRINT_DURATION_DAYS {
        return Err(AppError::BadRequest(format!(
            "sprint duration cannot exceed {MAX_SPRINT_DURATION_DAYS} days"
        )));
    }

    let status = validate_sprint_status(payload.status.as_deref().unwrap_or("planned"))?;
    let goal = payload
        .goal
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut tx = state.db.begin().await?;

    let board_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM boards WHERE id = $1 AND organization_id = $2)",
    )
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    if !board_exists {
        return Err(AppError::NotFound("board not found".to_string()));
    }

    let sprint = sqlx::query_as::<_, Sprint>(
        r#"
        INSERT INTO sprints (
            id, organization_id, board_id, name, goal, status, start_date, end_date
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING id, organization_id, board_id, name, goal, status, start_date, end_date, created_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(&name)
    .bind(&goal)
    .bind(status)
    .bind(payload.start_date)
    .bind(payload.end_date)
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| {
        if is_unique_violation(&err) {
            AppError::Conflict("board already has an active sprint".to_string())
        } else {
            AppError::Database(err)
        }
    })?;

    if sprint.status == "active" {
        recalculate_active_sprint_snapshot(&mut tx, auth.organization_id, sprint.id).await?;
    }

    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(sprint)))
}

pub async fn update_sprint(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(sprint_id): Path<Uuid>,
    Json(payload): Json<UpdateSprintRequest>,
) -> AppResult<Json<Sprint>> {
    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, Sprint>(
        r#"
        SELECT id, organization_id, board_id, name, goal, status, start_date, end_date, created_at
        FROM sprints
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(sprint_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("sprint not found".to_string()))?;

    let next_name = match payload.name {
        Some(n) => {
            let trimmed = n.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::BadRequest(
                    "sprint name cannot be empty".to_string(),
                ));
            }
            trimmed
        }
        None => existing.name,
    };

    let next_goal = match payload.goal {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.goal,
    };

    let next_status = match payload.status {
        Some(s) => validate_sprint_status(s.trim())?.to_string(),
        None => existing.status,
    };

    let next_start = payload.start_date.unwrap_or(existing.start_date);
    let next_end = payload.end_date.unwrap_or(existing.end_date);
    if next_end < next_start {
        return Err(AppError::BadRequest(
            "end_date must be on or after start_date".to_string(),
        ));
    }
    if (next_end - next_start).num_days() > MAX_SPRINT_DURATION_DAYS {
        return Err(AppError::BadRequest(format!(
            "sprint duration cannot exceed {MAX_SPRINT_DURATION_DAYS} days"
        )));
    }

    let updated = sqlx::query_as::<_, Sprint>(
        r#"
        UPDATE sprints
        SET name = $1, goal = $2, status = $3, start_date = $4, end_date = $5
        WHERE id = $6 AND organization_id = $7
        RETURNING id, organization_id, board_id, name, goal, status, start_date, end_date, created_at
        "#,
    )
    .bind(&next_name)
    .bind(&next_goal)
    .bind(&next_status)
    .bind(next_start)
    .bind(next_end)
    .bind(sprint_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| {
        if is_unique_violation(&err) {
            AppError::Conflict("board already has an active sprint".to_string())
        } else {
            AppError::Database(err)
        }
    })?;

    if updated.status == "active" {
        recalculate_active_sprint_snapshot(&mut tx, auth.organization_id, updated.id).await?;
    }

    tx.commit().await?;

    Ok(Json(updated))
}

pub async fn get_sprint_burndown(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(sprint_id): Path<Uuid>,
) -> AppResult<Json<BurndownResponse>> {
    let sprint = sqlx::query_as::<_, Sprint>(
        r#"
        SELECT id, organization_id, board_id, name, goal, status, start_date, end_date, created_at
        FROM sprints
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(sprint_id)
    .bind(auth.organization_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("sprint not found".to_string()))?;

    let snapshots = sqlx::query_as::<_, SprintDailySnapshot>(
        r#"
        SELECT
            sprint_id, organization_id, snapshot_date,
            total_points, remaining_points, total_items, remaining_items
        FROM sprint_daily_snapshots
        WHERE sprint_id = $1 AND organization_id = $2
        ORDER BY snapshot_date ASC
        "#,
    )
    .bind(sprint.id)
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    let live_totals = sqlx::query_as::<_, SprintScopeTotals>(
        r#"
        SELECT
            COALESCE(SUM(COALESCE(i.story_points, 0)), 0)::INTEGER AS total_points,
            COALESCE(
                SUM(CASE WHEN c.is_done_column THEN 0 ELSE COALESCE(i.story_points, 0) END),
                0
            )::INTEGER AS remaining_points,
            COUNT(i.id)::INTEGER AS total_items,
            COUNT(i.id) FILTER (WHERE NOT c.is_done_column)::INTEGER AS remaining_items
        FROM items i
        INNER JOIN columns c ON c.id = i.column_id AND c.organization_id = i.organization_id
        WHERE i.sprint_id = $1 AND i.organization_id = $2 AND i.archived_at IS NULL
        "#,
    )
    .bind(sprint.id)
    .bind(auth.organization_id)
    .fetch_one(&state.db)
    .await?;

    let baseline_points = if live_totals.total_points > 0 {
        live_totals.total_points
    } else {
        snapshots.last().map(|s| s.total_points).unwrap_or(0)
    };
    let baseline_items = if live_totals.total_items > 0 {
        live_totals.total_items
    } else {
        snapshots.last().map(|s| s.total_items).unwrap_or(0)
    };

    let days = compute_burndown_days(
        sprint.start_date,
        sprint.end_date,
        baseline_points,
        baseline_items,
        &snapshots,
    );

    Ok(Json(BurndownResponse {
        sprint,
        total_points: live_totals.total_points,
        remaining_points: live_totals.remaining_points,
        total_items: live_totals.total_items,
        remaining_items: live_totals.remaining_items,
        days,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn burndown_computes_linear_ideal_and_merges_snapshots() {
        let sprint_id = Uuid::new_v4();
        let org_id = Uuid::new_v4();
        let snapshots = vec![
            SprintDailySnapshot {
                sprint_id,
                organization_id: org_id,
                snapshot_date: d(2026, 5, 1),
                total_points: 20,
                remaining_points: 20,
                total_items: 4,
                remaining_items: 4,
            },
            SprintDailySnapshot {
                sprint_id,
                organization_id: org_id,
                snapshot_date: d(2026, 5, 3),
                total_points: 20,
                remaining_points: 12,
                total_items: 4,
                remaining_items: 2,
            },
        ];

        let days = compute_burndown_days(d(2026, 5, 1), d(2026, 5, 5), 20, 4, &snapshots);
        assert_eq!(days.len(), 5);

        assert_eq!(days[0].date, d(2026, 5, 1));
        assert_eq!(days[0].ideal_remaining_points, 20.0);
        assert_eq!(days[0].actual_remaining_points, Some(20));
        assert_eq!(days[0].ideal_remaining_items, 4.0);
        assert_eq!(days[0].actual_remaining_items, Some(4));

        assert_eq!(days[1].date, d(2026, 5, 2));
        assert_eq!(days[1].ideal_remaining_points, 15.0);
        assert_eq!(days[1].actual_remaining_points, None);

        assert_eq!(days[2].date, d(2026, 5, 3));
        assert_eq!(days[2].ideal_remaining_points, 10.0);
        assert_eq!(days[2].actual_remaining_points, Some(12));
        assert_eq!(days[2].actual_remaining_items, Some(2));

        assert_eq!(days[4].date, d(2026, 5, 5));
        assert_eq!(days[4].ideal_remaining_points, 0.0);
        assert_eq!(days[4].ideal_remaining_items, 0.0);
        assert_eq!(days[4].actual_remaining_points, None);
    }

    #[test]
    fn burndown_handles_single_day_sprint() {
        let days = compute_burndown_days(d(2026, 5, 1), d(2026, 5, 1), 10, 2, &[]);
        assert_eq!(days.len(), 1);
        assert_eq!(days[0].ideal_remaining_points, 0.0);
        assert_eq!(days[0].ideal_remaining_items, 0.0);
    }
}
