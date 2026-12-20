use std::collections::{HashMap, HashSet};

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
    models::{deserialize_double_option, validate_accent_color, Team},
    notifications::NotificationEvent,
    AppState,
};

pub const MAX_TEAM_TYPE_CHARS: usize = 40;
pub const MAX_TEAM_ROLE_CHARS: usize = 50;

#[derive(Deserialize)]
pub struct CreateTeamRequest {
    pub name: String,
    pub description: Option<String>,
    pub team_type: Option<String>,
    pub parent_team_id: Option<Uuid>,
    pub leader_user_id: Option<Uuid>,
    pub color: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateTeamRequest {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub description: Option<Option<String>>,
    pub team_type: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub parent_team_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub leader_user_id: Option<Option<Uuid>>,
    pub color: Option<String>,
}

#[derive(Deserialize)]
pub struct AddTeamMemberRequest {
    pub user_id: Uuid,
    pub team_role: Option<String>,
    pub can_manage_roster: Option<bool>,
}

#[derive(Deserialize)]
pub struct UpdateTeamMemberRequest {
    pub team_role: Option<String>,
    pub can_manage_roster: Option<bool>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct TeamMemberSummary {
    pub user_id: Uuid,
    pub email: String,
    pub display_name: String,
    pub color: Option<String>,
    pub org_role: String,
    pub team_role: String,
    pub can_manage_roster: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TeamWithMembers {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub team_type: String,
    pub parent_team_id: Option<Uuid>,
    pub leader_user_id: Option<Uuid>,
    pub color: String,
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
    color: Option<String>,
    org_role: String,
    team_role: String,
    can_manage_roster: bool,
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

fn normalize_team_type(raw: Option<&str>) -> AppResult<String> {
    let val = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("team");
    if val.chars().count() > MAX_TEAM_TYPE_CHARS {
        return Err(AppError::BadRequest(format!(
            "team_type must be at most {MAX_TEAM_TYPE_CHARS} characters"
        )));
    }
    Ok(val.to_string())
}

fn normalize_team_role(raw: Option<&str>) -> AppResult<String> {
    let val = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("member");
    if val.chars().count() > MAX_TEAM_ROLE_CHARS {
        return Err(AppError::BadRequest(format!(
            "team_role must be at most {MAX_TEAM_ROLE_CHARS} characters"
        )));
    }
    Ok(val.to_string())
}

async fn validate_parent_team_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    current_team_id: Option<Uuid>,
    parent_team_id: Uuid,
) -> AppResult<()> {
    if current_team_id == Some(parent_team_id) {
        return Err(AppError::BadRequest(
            "a team cannot be its own parent".to_string(),
        ));
    }

    let first: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT parent_team_id FROM teams WHERE id = $1 AND organization_id = $2",
    )
    .bind(parent_team_id)
    .bind(organization_id)
    .fetch_optional(&mut **tx)
    .await?;

    let Some(mut cursor) = first else {
        return Err(AppError::BadRequest(
            "parent_team_id does not belong to this organization".to_string(),
        ));
    };

    let mut visited = HashSet::new();
    visited.insert(parent_team_id);

    while let Some(anc_id) = cursor {
        if current_team_id == Some(anc_id) {
            return Err(AppError::BadRequest(
                "circular parent_team_id hierarchy is not allowed".to_string(),
            ));
        }
        if !visited.insert(anc_id) {
            return Err(AppError::BadRequest(
                "circular parent_team_id hierarchy detected".to_string(),
            ));
        }
        let next: Option<Option<Uuid>> = sqlx::query_scalar(
            "SELECT parent_team_id FROM teams WHERE id = $1 AND organization_id = $2",
        )
        .bind(anc_id)
        .bind(organization_id)
        .fetch_optional(&mut **tx)
        .await?;
        cursor = next.flatten();
    }

    Ok(())
}

async fn is_team_co_manager_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    team_id: Uuid,
    user_id: Uuid,
) -> AppResult<bool> {
    let can_manage: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM team_members
            WHERE team_id = $1
              AND organization_id = $2
              AND user_id = $3
              AND can_manage_roster = true
        )
        "#,
    )
    .bind(team_id)
    .bind(organization_id)
    .bind(user_id)
    .fetch_one(&mut **tx)
    .await?;
    Ok(can_manage)
}

/// Prevents indirect privilege escalation into confidential boards:
/// if `team_id` grants access to any `visibility = 'restricted'` board, non-owner callers
/// must already have access to every restricted board linked to that team before modifying
/// its leadership, membership, or deleting it.
async fn ensure_team_restricted_board_clearance_tx(
    tx: &mut Transaction<'_, Postgres>,
    auth: &AuthUser,
    team_id: Uuid,
) -> AppResult<()> {
    if auth.is_org_owner() {
        return Ok(());
    }

    let lacks_restricted_board_access: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM board_teams bt
            INNER JOIN boards b
                ON b.id = bt.board_id AND b.organization_id = bt.organization_id
            WHERE bt.team_id = $1
              AND bt.organization_id = $2
              AND b.visibility = 'restricted'
              AND NOT EXISTS (
                  SELECT 1
                  FROM board_teams bt2
                  INNER JOIN team_members tm
                      ON tm.team_id = bt2.team_id AND tm.organization_id = bt2.organization_id
                  WHERE bt2.board_id = b.id
                    AND bt2.organization_id = b.organization_id
                    AND tm.user_id = $3
              )
              AND NOT EXISTS (
                  SELECT 1
                  FROM board_members bm
                  WHERE bm.board_id = b.id
                    AND bm.organization_id = b.organization_id
                    AND bm.user_id = $3
              )
        )
        "#,
    )
    .bind(team_id)
    .bind(auth.organization_id)
    .bind(auth.user_id)
    .fetch_one(&mut **tx)
    .await?;

    if lacks_restricted_board_access {
        return Err(AppError::Forbidden(
            "cannot modify a team linked to restricted boards you do not have access to"
                .to_string(),
        ));
    }

    Ok(())
}

async fn load_team_with_members_tx(
    tx: &mut Transaction<'_, Postgres>,
    auth: &AuthUser,
    team: Team,
) -> AppResult<TeamWithMembers> {
    let members = sqlx::query_as::<_, TeamMemberSummary>(
        r#"
        SELECT
            u.id AS user_id,
            u.email,
            u.display_name,
            u.color,
            om.role AS org_role,
            tm.team_role,
            tm.can_manage_roster
        FROM team_members tm
        INNER JOIN users u ON u.id = tm.user_id
        INNER JOIN organization_members om
            ON om.organization_id = tm.organization_id AND om.user_id = tm.user_id
        WHERE tm.team_id = $1 AND tm.organization_id = $2
        ORDER BY lower(u.display_name) ASC
        "#,
    )
    .bind(team.id)
    .bind(auth.organization_id)
    .fetch_all(&mut **tx)
    .await?;

    let unassigned_triage_count: i64 = if auth.is_org_owner() {
        sqlx::query_scalar(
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
        .bind(auth.organization_id)
        .bind(team.id)
        .fetch_one(&mut **tx)
        .await?
    } else {
        sqlx::query_scalar(
            r#"
            SELECT COUNT(*)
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
                      SELECT 1
                      FROM board_teams bt
                      INNER JOIN team_members tm
                          ON tm.team_id = bt.team_id AND tm.organization_id = bt.organization_id
                      WHERE bt.board_id = b.id
                        AND bt.organization_id = b.organization_id
                        AND tm.user_id = $3
                  )
                  OR EXISTS (
                      SELECT 1
                      FROM board_members bm
                      WHERE bm.board_id = b.id
                        AND bm.organization_id = b.organization_id
                        AND bm.user_id = $3
                  )
              )
            "#,
        )
        .bind(auth.organization_id)
        .bind(team.id)
        .bind(auth.user_id)
        .fetch_one(&mut **tx)
        .await?
    };

    Ok(TeamWithMembers {
        id: team.id,
        organization_id: team.organization_id,
        name: team.name,
        description: team.description,
        team_type: team.team_type,
        parent_team_id: team.parent_team_id,
        leader_user_id: team.leader_user_id,
        color: team.color,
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
        SELECT id, organization_id, name, description, team_type, parent_team_id, leader_user_id, color, created_at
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
            u.color,
            om.role AS org_role,
            tm.team_role,
            tm.can_manage_roster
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
                color: row.color,
                org_role: row.org_role,
                team_role: row.team_role,
                can_manage_roster: row.can_manage_roster,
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
                team_type: team.team_type,
                parent_team_id: team.parent_team_id,
                leader_user_id: team.leader_user_id,
                color: team.color,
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
    let team_type = normalize_team_type(payload.team_type.as_deref())?;
    let color = validate_accent_color(payload.color.as_deref().map(str::trim).unwrap_or("slate"))?
        .to_string();

    let mut tx = state.db.begin().await?;

    if let Some(parent_id) = payload.parent_team_id {
        validate_parent_team_tx(&mut tx, auth.organization_id, None, parent_id).await?;
    }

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
        INSERT INTO teams (id, organization_id, name, description, team_type, parent_team_id, leader_user_id, color)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING id, organization_id, name, description, team_type, parent_team_id, leader_user_id, color, created_at
        "#,
    )
    .bind(team_id)
    .bind(auth.organization_id)
    .bind(&name)
    .bind(&description)
    .bind(&team_type)
    .bind(payload.parent_team_id)
    .bind(payload.leader_user_id)
    .bind(&color)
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
            Some(&state.public_base_url),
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

    let full = load_team_with_members_tx(&mut tx, &auth, team).await?;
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
        SELECT id, organization_id, name, description, team_type, parent_team_id, leader_user_id, color, created_at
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

    ensure_team_restricted_board_clearance_tx(&mut tx, &auth, team_id).await?;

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

    let next_team_type = match payload.team_type {
        Some(t) => normalize_team_type(Some(&t))?,
        None => existing.team_type.clone(),
    };

    let next_parent_team_id = match payload.parent_team_id {
        Some(Some(parent_id)) => {
            validate_parent_team_tx(&mut tx, auth.organization_id, Some(team_id), parent_id)
                .await?;
            Some(parent_id)
        }
        Some(None) => None,
        None => existing.parent_team_id,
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

    let next_color = match payload.color {
        Some(c) => validate_accent_color(c.trim())?.to_string(),
        None => existing.color.clone(),
    };

    let updated = sqlx::query_as::<_, Team>(
        r#"
        UPDATE teams
        SET name = $1, description = $2, team_type = $3, parent_team_id = $4, leader_user_id = $5, color = $6
        WHERE id = $7 AND organization_id = $8
        RETURNING id, organization_id, name, description, team_type, parent_team_id, leader_user_id, color, created_at
        "#,
    )
    .bind(&next_name)
    .bind(&next_description)
    .bind(&next_team_type)
    .bind(next_parent_team_id)
    .bind(next_leader_id)
    .bind(&next_color)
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
                Some(&state.public_base_url),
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

    let full = load_team_with_members_tx(&mut tx, &auth, updated).await?;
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

    ensure_team_restricted_board_clearance_tx(&mut tx, &auth, team_id).await?;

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
        SELECT id, organization_id, name, description, team_type, parent_team_id, leader_user_id, color, created_at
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
    let is_co_manager =
        is_team_co_manager_tx(&mut tx, auth.organization_id, team_id, auth.user_id).await?;
    if !auth.is_org_admin() && !is_team_leader && !is_co_manager {
        return Err(AppError::Forbidden(
            "only an organization admin/owner, this team's leader, or a roster co-manager can manage team members"
                .to_string(),
        ));
    }

    ensure_team_restricted_board_clearance_tx(&mut tx, &auth, team_id).await?;

    let can_manage_roster = payload.can_manage_roster.unwrap_or(false);
    if can_manage_roster && !auth.is_org_admin() && !is_team_leader {
        return Err(AppError::Forbidden(
            "only an organization admin/owner or this team's leader can grant roster co-manager permission"
                .to_string(),
        ));
    }

    let team_role = normalize_team_role(payload.team_role.as_deref())?;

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
        INSERT INTO team_members (team_id, organization_id, user_id, team_role, can_manage_roster)
        VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (team_id, user_id) DO NOTHING
        "#,
    )
    .bind(team_id)
    .bind(auth.organization_id)
    .bind(payload.user_id)
    .bind(&team_role)
    .bind(can_manage_roster)
    .execute(&mut *tx)
    .await?;

    let full = load_team_with_members_tx(&mut tx, &auth, team).await?;
    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(full)))
}

pub async fn update_team_member(
    auth: AuthUser,
    State(state): State<AppState>,
    Path((team_id, user_id)): Path<(Uuid, Uuid)>,
    Json(payload): Json<UpdateTeamMemberRequest>,
) -> AppResult<Json<TeamWithMembers>> {
    let mut tx = state.db.begin().await?;

    let team = sqlx::query_as::<_, Team>(
        r#"
        SELECT id, organization_id, name, description, team_type, parent_team_id, leader_user_id, color, created_at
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
            "only an organization admin/owner or this team's leader can update member roles and permissions"
                .to_string(),
        ));
    }

    ensure_team_restricted_board_clearance_tx(&mut tx, &auth, team_id).await?;

    let existing_member: Option<(String, bool)> = sqlx::query_as(
        r#"
        SELECT team_role, can_manage_roster
        FROM team_members
        WHERE team_id = $1 AND organization_id = $2 AND user_id = $3
        FOR UPDATE
        "#,
    )
    .bind(team_id)
    .bind(auth.organization_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((cur_role, cur_can_manage)) = existing_member else {
        return Err(AppError::NotFound("team member not found".to_string()));
    };

    let next_role = match payload.team_role {
        Some(r) => {
            let trimmed = r.trim().to_string();
            if trimmed.is_empty() || trimmed.chars().count() > MAX_TEAM_ROLE_CHARS {
                return Err(AppError::BadRequest(format!(
                    "team_role must be between 1 and {MAX_TEAM_ROLE_CHARS} characters"
                )));
            }
            trimmed
        }
        None => cur_role,
    };

    let next_can_manage = payload.can_manage_roster.unwrap_or(cur_can_manage);

    sqlx::query(
        r#"
        UPDATE team_members
        SET team_role = $1, can_manage_roster = $2
        WHERE team_id = $3 AND organization_id = $4 AND user_id = $5
        "#,
    )
    .bind(&next_role)
    .bind(next_can_manage)
    .bind(team_id)
    .bind(auth.organization_id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;

    let full = load_team_with_members_tx(&mut tx, &auth, team).await?;
    tx.commit().await?;
    Ok(Json(full))
}

pub async fn remove_team_member(
    auth: AuthUser,
    State(state): State<AppState>,
    Path((team_id, user_id)): Path<(Uuid, Uuid)>,
) -> AppResult<StatusCode> {
    let mut tx = state.db.begin().await?;

    let team = sqlx::query_as::<_, Team>(
        r#"
        SELECT id, organization_id, name, description, team_type, parent_team_id, leader_user_id, color, created_at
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
    let is_co_manager =
        is_team_co_manager_tx(&mut tx, auth.organization_id, team_id, auth.user_id).await?;
    if !auth.is_org_admin() && !is_team_leader && !is_co_manager {
        return Err(AppError::Forbidden(
            "only an organization admin/owner, this team's leader, or a roster co-manager can manage team members"
                .to_string(),
        ));
    }

    ensure_team_restricted_board_clearance_tx(&mut tx, &auth, team_id).await?;

    if team.leader_user_id == Some(user_id) && !auth.is_org_admin() && !is_team_leader {
        return Err(AppError::Forbidden(
            "a roster co-manager cannot remove the designated team leader".to_string(),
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
