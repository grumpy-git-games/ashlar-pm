use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, ensure_board_manage_access, AuthUser},
    error::{AppError, AppResult},
    routes::card_templates::{
        instantiate_card_template_tx, CardTemplate, InstantiateActor,
        InstantiateCardTemplateRequest, InstantiateCardTemplateResponse,
    },
    AppState,
};

const VALID_CADENCES: &[&str] = &["daily", "weekly", "monthly"];
pub const MAX_RULE_NAME_CHARS: usize = 100;
pub const MAX_INTERVAL_COUNT: i32 = 365;
pub const RECURRING_WORKER_BATCH_LIMIT: i64 = 20;

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct RecurringRule {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub card_template_id: Uuid,
    pub name: String,
    pub cadence: String,
    pub interval_count: i32,
    pub next_run_date: NaiveDate,
    pub is_enabled: bool,
    pub last_run_at: Option<DateTime<Utc>>,
    pub last_created_item_id: Option<Uuid>,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateRecurringRuleRequest {
    pub card_template_id: Uuid,
    pub name: String,
    pub cadence: String,
    pub interval_count: Option<i32>,
    pub next_run_date: NaiveDate,
    pub is_enabled: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateRecurringRuleRequest {
    pub name: Option<String>,
    pub cadence: Option<String>,
    pub interval_count: Option<i32>,
    pub next_run_date: Option<NaiveDate>,
    pub is_enabled: Option<bool>,
}

fn validate_rule_name(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim().to_string();
    let len = trimmed.chars().count();
    if len == 0 || len > MAX_RULE_NAME_CHARS {
        return Err(AppError::BadRequest(format!(
            "name must be between 1 and {MAX_RULE_NAME_CHARS} characters"
        )));
    }
    Ok(trimmed)
}

fn validate_cadence(raw: &str) -> AppResult<&'static str> {
    let trimmed = raw.trim();
    match VALID_CADENCES.iter().copied().find(|&c| c == trimmed) {
        Some(c) => Ok(c),
        None => Err(AppError::BadRequest(format!(
            "invalid cadence: must be one of {}",
            VALID_CADENCES.join(", ")
        ))),
    }
}

fn validate_interval(count: i32) -> AppResult<i32> {
    if !(1..=MAX_INTERVAL_COUNT).contains(&count) {
        return Err(AppError::BadRequest(format!(
            "interval_count must be between 1 and {MAX_INTERVAL_COUNT}"
        )));
    }
    Ok(count)
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Pure cadence date advancement helper:
/// - `daily`: `date + interval_count days`
/// - `weekly`: `date + (interval_count * 7) days`
/// - `monthly`: calendar month step clamped to the target month's last day
pub fn advance_next_run_date(date: NaiveDate, cadence: &str, interval_count: i32) -> NaiveDate {
    let step = interval_count.max(1);
    match cadence {
        "daily" => date + Duration::days(i64::from(step)),
        "weekly" => date + Duration::days(i64::from(step) * 7),
        "monthly" => {
            let total_months = (date.year() * 12) + (date.month0() as i32) + step;
            let target_year = total_months.div_euclid(12);
            let target_month = (total_months.rem_euclid(12) as u32) + 1;
            let max_day = days_in_month(target_year, target_month);
            let target_day = date.day().min(max_day);
            NaiveDate::from_ymd_opt(target_year, target_month, target_day).unwrap_or(date)
        }
        _ => date + Duration::days(i64::from(step)),
    }
}

pub async fn list_recurring_rules(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
) -> AppResult<Json<Vec<RecurringRule>>> {
    ensure_board_access(&state.db, &auth, board_id).await?;
    ensure_board_manage_access(&state.db, &auth, board_id).await?;

    let rules = sqlx::query_as::<_, RecurringRule>(
        r#"
        SELECT
            id, organization_id, board_id, card_template_id, name, cadence,
            interval_count, next_run_date, is_enabled, last_run_at,
            last_created_item_id, created_by, created_at, updated_at
        FROM recurring_rules
        WHERE organization_id = $1 AND board_id = $2
        ORDER BY is_enabled DESC, next_run_date ASC, lower(name) ASC
        "#,
    )
    .bind(auth.organization_id)
    .bind(board_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rules))
}

pub async fn create_recurring_rule(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(board_id): Path<Uuid>,
    Json(payload): Json<CreateRecurringRuleRequest>,
) -> AppResult<(StatusCode, Json<RecurringRule>)> {
    let mut tx = state.db.begin().await?;
    ensure_board_access(&mut *tx, &auth, board_id).await?;
    ensure_board_manage_access(&mut *tx, &auth, board_id).await?;

    let name = validate_rule_name(&payload.name)?;
    let cadence = validate_cadence(&payload.cadence)?;
    let interval_count = validate_interval(payload.interval_count.unwrap_or(1))?;
    let is_enabled = payload.is_enabled.unwrap_or(true);

    let tpl_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM card_templates WHERE id = $1 AND board_id = $2 AND organization_id = $3)",
    )
    .bind(payload.card_template_id)
    .bind(board_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    if !tpl_exists {
        return Err(AppError::BadRequest(
            "card_template_id does not belong to this board".to_string(),
        ));
    }

    let rule = sqlx::query_as::<_, RecurringRule>(
        r#"
        INSERT INTO recurring_rules (
            id, organization_id, board_id, card_template_id, name, cadence,
            interval_count, next_run_date, is_enabled, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        RETURNING
            id, organization_id, board_id, card_template_id, name, cadence,
            interval_count, next_run_date, is_enabled, last_run_at,
            last_created_item_id, created_by, created_at, updated_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(auth.organization_id)
    .bind(board_id)
    .bind(payload.card_template_id)
    .bind(&name)
    .bind(cadence)
    .bind(interval_count)
    .bind(payload.next_run_date)
    .bind(is_enabled)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(rule)))
}

pub async fn update_recurring_rule(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(rule_id): Path<Uuid>,
    Json(payload): Json<UpdateRecurringRuleRequest>,
) -> AppResult<Json<RecurringRule>> {
    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, RecurringRule>(
        r#"
        SELECT
            id, organization_id, board_id, card_template_id, name, cadence,
            interval_count, next_run_date, is_enabled, last_run_at,
            last_created_item_id, created_by, created_at, updated_at
        FROM recurring_rules
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(rule_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("recurring rule not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, existing.board_id).await?;
    ensure_board_manage_access(&mut *tx, &auth, existing.board_id).await?;

    let next_name = match payload.name {
        Some(n) => validate_rule_name(&n)?,
        None => existing.name.clone(),
    };
    let next_cadence = match payload.cadence {
        Some(c) => validate_cadence(&c)?.to_string(),
        None => existing.cadence.clone(),
    };
    let next_interval = match payload.interval_count {
        Some(i) => validate_interval(i)?,
        None => existing.interval_count,
    };
    let next_run_date = payload.next_run_date.unwrap_or(existing.next_run_date);
    let next_enabled = payload.is_enabled.unwrap_or(existing.is_enabled);

    let updated = sqlx::query_as::<_, RecurringRule>(
        r#"
        UPDATE recurring_rules
        SET
            name = $1,
            cadence = $2,
            interval_count = $3,
            next_run_date = $4,
            is_enabled = $5,
            updated_at = now()
        WHERE id = $6 AND organization_id = $7
        RETURNING
            id, organization_id, board_id, card_template_id, name, cadence,
            interval_count, next_run_date, is_enabled, last_run_at,
            last_created_item_id, created_by, created_at, updated_at
        "#,
    )
    .bind(&next_name)
    .bind(&next_cadence)
    .bind(next_interval)
    .bind(next_run_date)
    .bind(next_enabled)
    .bind(rule_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(Json(updated))
}

pub async fn delete_recurring_rule(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(rule_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let mut tx = state.db.begin().await?;

    let board_id: Uuid = sqlx::query_scalar(
        "SELECT board_id FROM recurring_rules WHERE id = $1 AND organization_id = $2",
    )
    .bind(rule_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("recurring rule not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, board_id).await?;
    ensure_board_manage_access(&mut *tx, &auth, board_id).await?;

    sqlx::query("DELETE FROM recurring_rules WHERE id = $1 AND organization_id = $2")
        .bind(rule_id)
        .bind(auth.organization_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn run_recurring_rule_now(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(rule_id): Path<Uuid>,
) -> AppResult<(StatusCode, Json<InstantiateCardTemplateResponse>)> {
    let mut tx = state.db.begin().await?;

    let rule = sqlx::query_as::<_, RecurringRule>(
        r#"
        SELECT
            id, organization_id, board_id, card_template_id, name, cadence,
            interval_count, next_run_date, is_enabled, last_run_at,
            last_created_item_id, created_by, created_at, updated_at
        FROM recurring_rules
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(rule_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("recurring rule not found".to_string()))?;

    ensure_board_access(&mut *tx, &auth, rule.board_id).await?;
    ensure_board_manage_access(&mut *tx, &auth, rule.board_id).await?;

    let template = sqlx::query_as::<_, CardTemplate>(
        r#"
        SELECT
            id, organization_id, board_id, name, item_type, title_template,
            description, priority, default_column_id, assignee_user_id, assignee_team_id,
            color, story_points, custom_fields, preset_subtasks, created_by,
            created_at, updated_at
        FROM card_templates
        WHERE id = $1 AND organization_id = $2 AND board_id = $3
        "#,
    )
    .bind(rule.card_template_id)
    .bind(rule.organization_id)
    .bind(rule.board_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("linked card template not found".to_string()))?;

    let (item, subtasks_created) = instantiate_card_template_tx(
        &mut tx,
        state.notification_sink.as_ref(),
        Some(state.public_base_url.as_str()),
        &template,
        &InstantiateCardTemplateRequest::default(),
        InstantiateActor {
            user_id: Some(auth.user_id),
            display_name: &auth.display_name,
        },
    )
    .await?;

    sqlx::query(
        r#"
        UPDATE recurring_rules
        SET last_run_at = now(),
            last_created_item_id = $1,
            updated_at = now()
        WHERE id = $2 AND organization_id = $3
        "#,
    )
    .bind(item.id)
    .bind(rule.id)
    .bind(rule.organization_id)
    .execute(&mut *tx)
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

/// Idempotently processes up to 20 due recurring rules using `FOR UPDATE SKIP LOCKED`.
/// Advances `next_run_date` strictly past `CURRENT_DATE` to avoid catch-up bursts after downtime.
/// Returns the number of rules processed.
pub async fn process_due_recurring_rules(state: &AppState) -> AppResult<usize> {
    let candidate_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT id
        FROM recurring_rules
        WHERE is_enabled = true AND next_run_date <= CURRENT_DATE
        ORDER BY next_run_date ASC, created_at ASC
        LIMIT $1
        "#,
    )
    .bind(RECURRING_WORKER_BATCH_LIMIT)
    .fetch_all(&state.db)
    .await?;

    let mut processed = 0usize;
    for rule_id in candidate_ids {
        let mut tx = state.db.begin().await?;

        let maybe_rule = sqlx::query_as::<_, RecurringRule>(
            r#"
            SELECT
                id, organization_id, board_id, card_template_id, name, cadence,
                interval_count, next_run_date, is_enabled, last_run_at,
                last_created_item_id, created_by, created_at, updated_at
            FROM recurring_rules
            WHERE id = $1
              AND is_enabled = true
              AND next_run_date <= CURRENT_DATE
            FOR UPDATE SKIP LOCKED
            "#,
        )
        .bind(rule_id)
        .fetch_optional(&mut *tx)
        .await?;

        let Some(rule) = maybe_rule else {
            tx.rollback().await?;
            continue;
        };

        let db_today: NaiveDate = sqlx::query_scalar("SELECT CURRENT_DATE")
            .fetch_one(&mut *tx)
            .await?;

        let maybe_template = sqlx::query_as::<_, CardTemplate>(
            r#"
            SELECT
                id, organization_id, board_id, name, item_type, title_template,
                description, priority, default_column_id, assignee_user_id, assignee_team_id,
                color, story_points, custom_fields, preset_subtasks, created_by,
                created_at, updated_at
            FROM card_templates
            WHERE id = $1 AND organization_id = $2 AND board_id = $3
            "#,
        )
        .bind(rule.card_template_id)
        .bind(rule.organization_id)
        .bind(rule.board_id)
        .fetch_optional(&mut *tx)
        .await?;

        let Some(template) = maybe_template else {
            tx.rollback().await?;
            continue;
        };

        let actor_user_id = if let Some(uid) = rule.created_by {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id = $1)")
                    .bind(uid)
                    .fetch_one(&mut *tx)
                    .await?;
            if exists {
                Some(uid)
            } else {
                None
            }
        } else {
            None
        };

        let (item, _subtasks_created) = instantiate_card_template_tx(
            &mut tx,
            state.notification_sink.as_ref(),
            Some(state.public_base_url.as_str()),
            &template,
            &InstantiateCardTemplateRequest::default(),
            InstantiateActor {
                user_id: actor_user_id,
                display_name: "Recurring Schedule",
            },
        )
        .await?;

        let mut next_date =
            advance_next_run_date(rule.next_run_date, &rule.cadence, rule.interval_count);
        while next_date <= db_today {
            next_date = advance_next_run_date(next_date, &rule.cadence, rule.interval_count);
        }

        sqlx::query(
            r#"
            UPDATE recurring_rules
            SET next_run_date = $1,
                last_run_at = now(),
                last_created_item_id = $2,
                updated_at = now()
            WHERE id = $3 AND organization_id = $4
            "#,
        )
        .bind(next_date)
        .bind(item.id)
        .bind(rule.id)
        .bind(rule.organization_id)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        processed += 1;
    }

    Ok(processed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advance_next_run_date_handles_daily_weekly_and_monthly_clamping() {
        let jan_31 = NaiveDate::from_ymd_opt(2025, 1, 31).unwrap();
        assert_eq!(
            advance_next_run_date(jan_31, "daily", 1),
            NaiveDate::from_ymd_opt(2025, 2, 1).unwrap()
        );
        assert_eq!(
            advance_next_run_date(jan_31, "weekly", 2),
            NaiveDate::from_ymd_opt(2025, 2, 14).unwrap()
        );
        // Non-leap year Feb clamping
        assert_eq!(
            advance_next_run_date(jan_31, "monthly", 1),
            NaiveDate::from_ymd_opt(2025, 2, 28).unwrap()
        );
        // Leap year Feb clamping
        let jan_31_leap = NaiveDate::from_ymd_opt(2024, 1, 31).unwrap();
        assert_eq!(
            advance_next_run_date(jan_31_leap, "monthly", 1),
            NaiveDate::from_ymd_opt(2024, 2, 29).unwrap()
        );
        // Year rollover
        let nov_15 = NaiveDate::from_ymd_opt(2025, 11, 15).unwrap();
        assert_eq!(
            advance_next_run_date(nov_15, "monthly", 3),
            NaiveDate::from_ymd_opt(2026, 2, 15).unwrap()
        );
    }
}
