use std::collections::HashMap;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{FromRow, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    events::emit_org_event_tx,
    models::Team,
    notifications::NotificationEvent,
    AppState,
};

#[derive(Deserialize)]
pub struct CreateTeamRequest {
    pub name: String,
    pub description: Option<String>,
    pub leader_user_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub struct UpdateTeamRequest {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub leader_user_id: Option<Option<Uuid>>,
}

#[derive(Deserialize)]
pub struct AddTeamMemberRequest {
    pub user_id: Uuid,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct TeamMemberSummary {
    pub user_id: Uuid,
    pub email: String,
    pub display_name: String,
    pub org_role: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TeamWithMembers {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub leader_user_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub members: Vec<TeamMemberSummary>,
    pub unassigned_triage_count: i64,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct TeamTriageItem {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub board_name: String,
    pub column_id: Uuid,
    pub column_name: String,
    pub sprint_id: Option<Uuid>,
    pub assignee_user_id: Option<Uuid>,
    pub assignee_team_id: Option<Uuid>,
    pub item_type: String,
    pub title: String,
    pub description: Option<String>,
    pub priority: String,
    pub severity: Option<String>,
    pub build_version: Option<String>,
    pub story_points: Option<i32>,
    pub deal_value_cents: Option<i64>,
    pub deal_contact: Option<String>,
    pub position: i32,
    pub feedback_count: i32,
    pub created_by: Option<Uuid>,
    pub completed_at: Option<DateTime<Utc>>,
    pub archived_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct TeamMemberJoinRow {
    team_id: Uuid,
    user_id: Uuid,
    email: String,
    display_name: String,
    org_role: String,
}

#[derive(FromRow)]
struct TeamTriageCountRow {
    team_id: Uuid,
    count: i64,
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    match err {
        sqlx::Error::Database(db_err) => db_err.code().as_deref() == Some("23505"),
        _ => false,
    }
}

async fn load_team_with_members_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    team: Team,
) -> AppResult<TeamWithMembers> {
    let members = sqlx::query_as::<_, TeamMemberSummary>(
        r#"
        SELECT
            u.id AS user_id,
            u.email,
            u.display_name,
            om.role AS org_role
        FROM team_members tm
        INNER JOIN users u ON u.id = tm.user_id
        INNER JOIN organization_members om
            ON om.organization_id = tm.organization_id AND om.user_id = tm.user_id
        WHERE tm.team_id = $1 AND tm.organization_id = $2
        ORDER BY lower(u.display_name) ASC
        "#,
    )
    .bind(team.id)
    .bind(organization_id)
    .fetch_all(&mut **tx)
    .await?;

    let unassigned_triage_count: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM items i
        INNER JOIN columns c ON c.id = i.column_id AND c.organization_id = i.organization_id
        WHERE i.organization_id = $1
          AND i.assignee_team_id = $2
          AND i.assignee_user_id IS NULL
          AND i.archived_at IS NULL
          AND c.is_done_column = false
        "#,
    )
    .bind(organization_id)
    .bind(team.id)
    .fetch_one(&mut **tx)
    .await?;

    Ok(TeamWithMembers {
        id: team.id,
        organization_id: team.organization_id,
        name: team.name,
        description: team.description,
        leader_user_id: team.leader_user_id,
        created_at: team.created_at,
        members,
        unassigned_triage_count,
    })
}

pub async fn list_teams(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<TeamWithMembers>>> {
    let teams = sqlx::query_as::<_, Team>(
        r#"
        SELECT id, organization_id, name, description, team_type, parent_team_id, leader_user_id, created_at
        FROM teams
        WHERE organization_id = $1
        ORDER BY lower(name) ASC
        "#,
    )
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    let member_rows = sqlx::query_as::<_, TeamMemberJoinRow>(
        r#"
        SELECT
            tm.team_id,
            u.id AS user_id,
            u.email,
            u.display_name,
            om.role AS org_role
        FROM team_members tm
        INNER JOIN users u ON u.id = tm.user_id
        INNER JOIN organization_members om
            ON om.organization_id = tm.organization_id AND om.user_id = tm.user_id
        WHERE tm.organization_id = $1
        ORDER BY lower(u.display_name) ASC
        "#,
    )
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    let mut members_by_team: HashMap<Uuid, Vec<TeamMemberSummary>> = HashMap::new();
    for row in member_rows {
        members_by_team
            .entry(row.team_id)
            .or_default()
            .push(TeamMemberSummary {
                user_id: row.user_id,
                email: row.email,
                display_name: row.display_name,
                org_role: row.org_role,
            });
    }

    let triage_counts = if auth.is_org_owner() {
        sqlx::query_as::<_, TeamTriageCountRow>(
            r#"
            SELECT i.assignee_team_id AS team_id, COUNT(*) AS count
            FROM items i
            INNER JOIN columns c ON c.id = i.column_id AND c.organization_id = i.organization_id
            WHERE i.organization_id = $1
              AND i.assignee_team_id IS NOT NULL
              AND i.assignee_user_id IS NULL
              AND i.archived_at IS NULL
              AND c.is_done_column = false
            GROUP BY i.assignee_team_id
            "#,
        )
        .bind(auth.organization_id)
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query_as::<_, TeamTriageCountRow>(
            r#"
            SELECT i.assignee_team_id AS team_id, COUNT(*) AS count
            FROM items i
            INNER JOIN columns c ON c.id = i.column_id AND c.organization_id = i.organization_id
            INNER JOIN boards b ON b.id = i.board_id AND b.organization_id = i.organization_id
            WHERE i.organization_id = $1
              AND i.assignee_team_id IS NOT NULL
              AND i.assignee_user_id IS NULL
              AND i.archived_at IS NULL
              AND c.is_done_column = false
              AND (
                  b.visibility = 'org'
                  OR EXISTS (
                      SELECT 1 FROM board_teams bt
                      INNER JOIN team_members tm
                          ON tm.team_id = bt.team_id AND tm.organization_id = bt.organization_id
                      WHERE bt.board_id = b.id
                        AND bt.organization_id = b.organization_id
                        AND tm.user_id = $2
                  )
                  OR EXISTS (
                      SELECT 1 FROM board_members bm
                      WHERE bm.board_id = b.id
                        AND bm.organization_id = b.organization_id
                        AND bm.user_id = $2
                  )
              )
            GROUP BY i.assignee_team_id
            "#,
        )
        .bind(auth.organization_id)
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await?
    };

    let counts_map: HashMap<Uuid, i64> = triage_counts
        .into_iter()
        .map(|r| (r.team_id, r.count))
        .collect();

    let result = teams
        .into_iter()
        .map(|team| {
            let members = members_by_team.remove(&team.id).unwrap_or_default();
            let unassigned_triage_count = counts_map.get(&team.id).copied().unwrap_or(0);
            TeamWithMembers {
                id: team.id,
                organization_id: team.organization_id,
                name: team.name,
                description: team.description,
                leader_user_id: team.leader_user_id,
                created_at: team.created_at,
                members,
                unassigned_triage_count,
            }
        })
        .collect();

    Ok(Json(result))
}

pub async fn create_team(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<CreateTeamRequest>,
) -> AppResult<(StatusCode, Json<TeamWithMembers>)> {
    auth.require_org_admin()?;

    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("team name is required".to_string()));
    }
    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut tx = state.db.begin().await?;

    if let Some(leader_id) = payload.leader_user_id {
        let is_member: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM organization_members WHERE organization_id = $1 AND user_id = $2)",
        )
        .bind(auth.organization_id)
        .bind(leader_id)
        .fetch_one(&mut *tx)
        .await?;

        if !is_member {
            return Err(AppError::BadRequest(
                "leader_user_id must belong to this organization".to_string(),
            ));
        }
    }

    let team_id = Uuid::new_v4();
    let team = sqlx::query_as::<_, Team>(
        r#"
        INSERT INTO teams (id, organization_id, name, description, leader_user_id)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id, organization_id, name, description, team_type, parent_team_id, leader_user_id, created_at
        "#,
    )
    .bind(team_id)
    .bind(auth.organization_id)
    .bind(&name)
    .bind(&description)
    .bind(payload.leader_user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| {
        if is_unique_violation(&err) {
            AppError::Conflict("a team with that name already exists".to_string())
        } else {
            AppError::Database(err)
        }
    })?;

    if let Some(leader_id) = team.leader_user_id {
        sqlx::query(
            r#"
            INSERT INTO team_members (team_id, organization_id, user_id)
            VALUES ($1, $2, $3)
            ON CONFLICT (team_id, user_id) DO NOTHING
            "#,
        )
        .bind(team.id)
        .bind(auth.organization_id)
        .bind(leader_id)
        .execute(&mut *tx)
        .await?;

        let event_payload = json!({
            "team_name": team.name,
            "leader_user_id": leader_id,
            "actor_display_name": auth.display_name,
            "action_path": format!("/?team={}", team.id),
        });

        emit_org_event_tx(
            &mut tx,
            auth.organization_id,
            "team.leader_assigned",
            Some(auth.user_id),
            None,
            Some(team.id),
            event_payload.clone(),
        )
        .await?;

        if leader_id != auth.user_id {
            let notif = NotificationEvent {
                organization_id: auth.organization_id,
                recipient_user_id: leader_id,
                event_type: "team.leader_assigned".to_string(),
                item_id: None,
                team_id: Some(team.id),
                title: format!("Designated leader of {}", team.name),
                body: Some(format!(
                    "{} designated you as Team Leader for {}.",
                    auth.display_name, team.name
                )),
                payload: event_payload,
                dedupe_unread_by_item_team: false,
            };
            state
                .notification_sink
                .dispatch_in_tx(&mut tx, &notif)
                .await?;
        }
    }

    let full = load_team_with_members_tx(&mut tx, auth.organization_id, team).await?;
    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(full)))
}

pub async fn update_team(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(team_id): Path<Uuid>,
    Json(payload): Json<UpdateTeamRequest>,
) -> AppResult<Json<TeamWithMembers>> {
    auth.require_org_admin()?;

    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, Team>(
        r#"
        SELECT id, organization_id, name, description, team_type, parent_team_id, leader_user_id, created_at
        FROM teams
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(team_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("team not found".to_string()))?;

    let next_name = match payload.name {
        Some(n) => {
            let trimmed = n.trim().to_string();
            if trimmed.is_empty() {
                return Err(AppError::BadRequest(
                    "team name cannot be empty".to_string(),
                ));
            }
            trimmed
        }
        None => existing.name.clone(),
    };

    let next_description = match payload.description {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.description.clone(),
    };

    let next_leader_id = match payload.leader_user_id {
        Some(Some(uid)) => {
            let is_member: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM organization_members WHERE organization_id = $1 AND user_id = $2)",
            )
            .bind(auth.organization_id)
            .bind(uid)
            .fetch_one(&mut *tx)
            .await?;

            if !is_member {
                return Err(AppError::BadRequest(
                    "leader_user_id must belong to this organization".to_string(),
                ));
            }
            Some(uid)
        }
        Some(None) => None,
        None => existing.leader_user_id,
    };

    let updated = sqlx::query_as::<_, Team>(
        r#"
        UPDATE teams
        SET name = $1, description = $2, leader_user_id = $3
        WHERE id = $4 AND organization_id = $5
        RETURNING id, organization_id, name, description, team_type, parent_team_id, leader_user_id, created_at
        "#,
    )
    .bind(&next_name)
    .bind(&next_description)
    .bind(next_leader_id)
    .bind(team_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| {
        if is_unique_violation(&err) {
            AppError::Conflict("a team with that name already exists".to_string())
        } else {
            AppError::Database(err)
        }
    })?;

    if let Some(leader_id) = updated.leader_user_id {
        // Atomically ensure designated leader is a member of the team.
        sqlx::query(
            r#"
            INSERT INTO team_members (team_id, organization_id, user_id)
            VALUES ($1, $2, $3)
            ON CONFLICT (team_id, user_id) DO NOTHING
            "#,
        )
        .bind(updated.id)
        .bind(auth.organization_id)
        .bind(leader_id)
        .execute(&mut *tx)
        .await?;

        if existing.leader_user_id != Some(leader_id) {
            let event_payload = json!({
                "team_name": updated.name,
                "leader_user_id": leader_id,
                "actor_display_name": auth.display_name,
                "action_path": format!("/?team={}", updated.id),
            });

            emit_org_event_tx(
                &mut tx,
                auth.organization_id,
                "team.leader_assigned",
                Some(auth.user_id),
                None,
                Some(updated.id),
                event_payload.clone(),
            )
            .await?;

            if leader_id != auth.user_id {
                let notif = NotificationEvent {
                    organization_id: auth.organization_id,
                    recipient_user_id: leader_id,
                    event_type: "team.leader_assigned".to_string(),
                    item_id: None,
                    team_id: Some(updated.id),
                    title: format!("Designated leader of {}", updated.name),
                    body: Some(format!(
                        "{} designated you as Team Leader for {}.",
                        auth.display_name, updated.name
                    )),
                    payload: event_payload,
                    dedupe_unread_by_item_team: false,
                };
                state
                    .notification_sink
                    .dispatch_in_tx(&mut tx, &notif)
                    .await?;
            }
        }
    }

    let full = load_team_with_members_tx(&mut tx, auth.organization_id, updated).await?;
    tx.commit().await?;

    Ok(Json(full))
}

pub async fn delete_team(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(team_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    auth.require_org_admin()?;

    let mut tx = state.db.begin().await?;

    let team_exists: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM teams WHERE id = $1 AND organization_id = $2 FOR UPDATE",
    )
    .bind(team_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?;

    if team_exists.is_none() {
        return Err(AppError::NotFound("team not found".to_string()));
    }

    // Prevent accidental lockout: deleting the sole remaining team on a restricted board
    // with no named board_members returns 409 Conflict.
    let is_sole_board_team: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM board_teams bt
            INNER JOIN boards b ON b.id = bt.board_id AND b.organization_id = bt.organization_id
            WHERE bt.team_id = $1
              AND bt.organization_id = $2
              AND b.visibility = 'restricted'
              AND NOT EXISTS (
                  SELECT 1
                  FROM board_teams other
                  WHERE other.board_id = bt.board_id
                    AND other.organization_id = bt.organization_id
                    AND other.team_id <> $1
              )
              AND NOT EXISTS (
                  SELECT 1
                  FROM board_members bm
                  WHERE bm.board_id = bt.board_id
                    AND bm.organization_id = bt.organization_id
              )
        )
        "#,
    )
    .bind(team_id)
    .bind(auth.organization_id)
    .fetch_one(&mut *tx)
    .await?;

    if is_sole_board_team {
        return Err(AppError::Conflict(
            "cannot delete team because it is the only team granting access to a restricted board; update board access settings first"
                .to_string(),
        ));
    }

    sqlx::query("DELETE FROM teams WHERE id = $1 AND organization_id = $2")
        .bind(team_id)
        .bind(auth.organization_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn add_team_member(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(team_id): Path<Uuid>,
    Json(payload): Json<AddTeamMemberRequest>,
) -> AppResult<(StatusCode, Json<TeamWithMembers>)> {
    let mut tx = state.db.begin().await?;

    let team = sqlx::query_as::<_, Team>(
        r#"
        SELECT id, organization_id, name, description, team_type, parent_team_id, leader_user_id, created_at
        FROM teams
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(team_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("team not found".to_string()))?;

    let is_team_leader = team.leader_user_id == Some(auth.user_id);
    if !auth.is_org_admin() && !is_team_leader {
        return Err(AppError::Forbidden(
            "only an organization admin/owner or this team's leader can manage team members"
                .to_string(),
        ));
    }

    let target_in_org: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM organization_members WHERE organization_id = $1 AND user_id = $2)",
    )
    .bind(auth.organization_id)
    .bind(payload.user_id)
    .fetch_one(&mut *tx)
    .await?;

    if !target_in_org {
        return Err(AppError::BadRequest(
            "user does not belong to this organization".to_string(),
        ));
    }

    sqlx::query(
        r#"
        INSERT INTO team_members (team_id, organization_id, user_id)
        VALUES ($1, $2, $3)
        ON CONFLICT (team_id, user_id) DO NOTHING
        "#,
    )
    .bind(team_id)
    .bind(auth.organization_id)
    .bind(payload.user_id)
    .execute(&mut *tx)
    .await?;

    let full = load_team_with_members_tx(&mut tx, auth.organization_id, team).await?;
    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(full)))
}

pub async fn remove_team_member(
    auth: AuthUser,
    State(state): State<AppState>,
    Path((team_id, user_id)): Path<(Uuid, Uuid)>,
) -> AppResult<StatusCode> {
    let mut tx = state.db.begin().await?;

    let team = sqlx::query_as::<_, Team>(
        r#"
        SELECT id, organization_id, name, description, team_type, parent_team_id, leader_user_id, created_at
        FROM teams
        WHERE id = $1 AND organization_id = $2
        FOR UPDATE
        "#,
    )
    .bind(team_id)
    .bind(auth.organization_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("team not found".to_string()))?;

    let is_team_leader = team.leader_user_id == Some(auth.user_id);
    if !auth.is_org_admin() && !is_team_leader {
        return Err(AppError::Forbidden(
            "only an organization admin/owner or this team's leader can manage team members"
                .to_string(),
        ));
    }

    let res = sqlx::query(
        r#"
        DELETE FROM team_members
        WHERE team_id = $1 AND organization_id = $2 AND user_id = $3
        "#,
    )
    .bind(team_id)
    .bind(auth.organization_id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("team member not found".to_string()));
    }

    if team.leader_user_id == Some(user_id) {
        sqlx::query(
            "UPDATE teams SET leader_user_id = NULL WHERE id = $1 AND organization_id = $2",
        )
        .bind(team_id)
        .bind(auth.organization_id)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_team_triage(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(team_id): Path<Uuid>,
) -> AppResult<Json<Vec<TeamTriageItem>>> {
    let team_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM teams WHERE id = $1 AND organization_id = $2)",
    )
    .bind(team_id)
    .bind(auth.organization_id)
    .fetch_one(&state.db)
    .await?;

    if !team_exists {
        return Err(AppError::NotFound("team not found".to_string()));
    }

    let items = if auth.is_org_owner() {
        sqlx::query_as::<_, TeamTriageItem>(
            r#"
            SELECT
                i.id, i.organization_id, i.board_id, b.name AS board_name,
                i.column_id, c.name AS column_name, i.sprint_id,
                i.assignee_user_id, i.assignee_team_id, i.item_type, i.title,
                i.description, i.priority, i.severity, i.build_version,
                i.story_points, i.deal_value_cents, i.deal_contact,
                i.position, i.feedback_count, i.created_by,
                i.completed_at, i.archived_at, i.created_at, i.updated_at
            FROM items i
            INNER JOIN columns c ON c.id = i.column_id AND c.organization_id = i.organization_id
            INNER JOIN boards b ON b.id = i.board_id AND b.organization_id = i.organization_id
            WHERE i.organization_id = $1
              AND i.assignee_team_id = $2
              AND i.assignee_user_id IS NULL
              AND i.archived_at IS NULL
              AND c.is_done_column = false
            ORDER BY
                CASE i.priority WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END,
                i.created_at ASC
            "#,
        )
        .bind(auth.organization_id)
        .bind(team_id)
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query_as::<_, TeamTriageItem>(
            r#"
            SELECT
                i.id, i.organization_id, i.board_id, b.name AS board_name,
                i.column_id, c.name AS column_name, i.sprint_id,
                i.assignee_user_id, i.assignee_team_id, i.item_type, i.title,
                i.description, i.priority, i.severity, i.build_version,
                i.story_points, i.deal_value_cents, i.deal_contact,
                i.position, i.feedback_count, i.created_by,
                i.completed_at, i.archived_at, i.created_at, i.updated_at
            FROM items i
            INNER JOIN columns c ON c.id = i.column_id AND c.organization_id = i.organization_id
            INNER JOIN boards b ON b.id = i.board_id AND b.organization_id = i.organization_id
            WHERE i.organization_id = $1
              AND i.assignee_team_id = $2
              AND i.assignee_user_id IS NULL
              AND i.archived_at IS NULL
              AND c.is_done_column = false
              AND (
                  b.visibility = 'org'
                  OR EXISTS (
                      SELECT 1 FROM board_teams bt
                      INNER JOIN team_members tm
                          ON tm.team_id = bt.team_id AND tm.organization_id = bt.organization_id
                      WHERE bt.board_id = b.id
                        AND bt.organization_id = b.organization_id
                        AND tm.user_id = $3
                  )
                  OR EXISTS (
                      SELECT 1 FROM board_members bm
                      WHERE bm.board_id = b.id
                        AND bm.organization_id = b.organization_id
                        AND bm.user_id = $3
                  )
              )
            ORDER BY
                CASE i.priority WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END,
                i.created_at ASC
            "#,
        )
        .bind(auth.organization_id)
        .bind(team_id)
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await?
    };

    Ok(Json(items))
}
