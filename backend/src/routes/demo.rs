use axum::{extract::State, Json};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    demo::{reset_demo_workspace, DEMO_ORG_SLUG, DEMO_USER_EMAIL},
    error::{AppError, AppResult},
    AppState,
};

#[derive(Serialize)]
pub struct DemoResetResponse {
    pub status: &'static str,
    pub organization_id: Uuid,
    pub boards_seeded: usize,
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

    Ok(Json(DemoResetResponse {
        status: "reset",
        organization_id: auth.organization_id,
        boards_seeded,
    }))
}
