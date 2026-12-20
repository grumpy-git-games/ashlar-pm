use axum::{extract::State, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    demo::{is_demo_email, reset_demo_workspace, DEMO_ORG_SLUG, DEMO_USER_EMAIL},
    error::{AppError, AppResult},
    models::{OrganizationSummary, UserSummary},
    routes::auth::AuthResponse,
    AppState,
};

#[derive(Serialize)]
pub struct DemoResetResponse {
    pub status: &'static str,
    pub organization_id: Uuid,
    pub boards_seeded: usize,
}

#[derive(Deserialize)]
pub struct SwitchDemoUserRequest {
    pub user_id: Uuid,
}

#[derive(FromRow)]
struct DemoTargetUserRow {
    id: Uuid,
    email: String,
    display_name: String,
    color: Option<String>,
    created_at: DateTime<Utc>,
    role: String,
}

pub async fn reset_demo(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<DemoResetResponse>> {
    if !state.seed_demo_data
        || auth.email != DEMO_USER_EMAIL
        || auth.organization_slug != DEMO_ORG_SLUG
    {
        return Err(AppError::Forbidden(
            "demo reset is only permitted for ashlar@example.com when SEED_DEMO_DATA=true"
                .to_string(),
        ));
    }

    let boards_seeded = reset_demo_workspace(&state.db, auth.organization_id, auth.user_id).await?;
    state
        .attachment_storage
        .delete_org_prefix(auth.organization_id)
        .await?;

    Ok(Json(DemoResetResponse {
        status: "reset",
        organization_id: auth.organization_id,
        boards_seeded,
    }))
}

/// Switches the active demo session to another canonical demo persona strictly inside
/// `"Ashlar Demo Studio"` so evaluators can preview roles, permissions, and team-scoped boards.
/// Strictly forbidden unless `SEED_DEMO_DATA=true` AND both caller and target are demo accounts.
pub async fn switch_demo_user(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<SwitchDemoUserRequest>,
) -> AppResult<Json<AuthResponse>> {
    if !state.seed_demo_data
        || auth.organization_slug != DEMO_ORG_SLUG
        || !is_demo_email(&auth.email)
    {
        return Err(AppError::Forbidden(
            "demo perspective switching is only available inside Ashlar Demo Studio when SEED_DEMO_DATA=true"
                .to_string(),
        ));
    }

    let target = sqlx::query_as::<_, DemoTargetUserRow>(
        r#"
        SELECT u.id, u.email, u.display_name, u.color, u.created_at, om.role
        FROM users u
        INNER JOIN organization_members om
            ON om.user_id = u.id AND om.organization_id = $1
        WHERE u.id = $2
        "#,
    )
    .bind(auth.organization_id)
    .bind(payload.user_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("demo user not found".to_string()))?;

    if !is_demo_email(&target.email) {
        return Err(AppError::Forbidden(
            "can only switch between canonical demo studio personas".to_string(),
        ));
    }

    sqlx::query(
        r#"
        UPDATE sessions
        SET user_id = $1
        WHERE token_hash = $2 AND active_organization_id = $3
        "#,
    )
    .bind(target.id)
    .bind(&auth.token_hash)
    .bind(auth.organization_id)
    .execute(&state.db)
    .await?;

    Ok(Json(AuthResponse {
        user: UserSummary {
            id: target.id,
            email: target.email,
            display_name: target.display_name,
            color: target.color,
            created_at: target.created_at,
        },
        organization: OrganizationSummary {
            id: auth.organization_id,
            name: auth.organization_name,
            slug: auth.organization_slug,
            created_at: auth.organization_created_at,
        },
        role: target.role,
        demo_mode: true,
        default_board_id: None,
    }))
}
