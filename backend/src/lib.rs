pub mod auth;
pub mod config;
pub mod error;
pub mod models;
pub mod routes;

use std::path::{Path, PathBuf};

use axum::{
    http::StatusCode,
    routing::{get, patch, post},
    Json, Router,
};
use serde_json::json;
use sqlx::{postgres::PgPoolOptions, PgPool};
use tower_http::{
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

use crate::config::AppConfig;

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub session_secret: String,
}

pub async fn connect_db(database_url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(10)
        .connect(database_url)
        .await
}

pub async fn run_migrations(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("./migrations").run(pool).await
}

async fn api_not_found() -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "error": "endpoint not found" })),
    )
}

pub fn build_router(state: AppState) -> Router {
    build_router_with_static(state, None)
}

pub fn build_router_with_static(state: AppState, static_dir: Option<&Path>) -> Router {
    let api_router = Router::new()
        .route("/health", get(routes::health::health_check))
        .route("/auth/register", post(routes::auth::register))
        .route("/auth/login", post(routes::auth::login))
        .route("/auth/logout", post(routes::auth::logout))
        .route("/auth/me", get(routes::auth::me))
        .route(
            "/boards",
            get(routes::boards::list_boards).post(routes::boards::create_board),
        )
        .route("/boards/{id}", patch(routes::boards::update_board))
        .route("/boards/{id}/state", get(routes::boards::get_board_state))
        .route("/boards/{id}/items", post(routes::items::create_item))
        .route("/items/{id}", patch(routes::items::update_item))
        .route("/items/{id}/move", post(routes::items::move_item))
        .route(
            "/boards/{id}/feedback",
            get(routes::feedback::list_feedback).post(routes::feedback::create_feedback),
        )
        .route(
            "/feedback/{id}/promote",
            post(routes::feedback::promote_feedback),
        )
        .route("/feedback/{id}/link", post(routes::feedback::link_feedback))
        .route(
            "/feedback/{id}/dismiss",
            post(routes::feedback::dismiss_feedback),
        )
        .route(
            "/boards/{id}/sprints",
            get(routes::sprints::list_sprints).post(routes::sprints::create_sprint),
        )
        .route("/sprints/{id}", patch(routes::sprints::update_sprint))
        .route(
            "/sprints/{id}/burndown",
            get(routes::sprints::get_sprint_burndown),
        )
        .fallback(api_not_found);

    let mut router = Router::new().nest("/api/v1", api_router);

    if let Some(dir) = static_dir {
        let index_path: PathBuf = dir.join("index.html");
        let serve_dir = ServeDir::new(dir).fallback(ServeFile::new(index_path));
        router = router.fallback_service(serve_dir);
    }

    router.layer(TraceLayer::new_for_http()).with_state(state)
}

pub async fn create_app(config: &AppConfig) -> Result<Router, Box<dyn std::error::Error>> {
    let db = connect_db(&config.database_url).await?;
    run_migrations(&db).await?;

    let state = AppState {
        db,
        session_secret: config.session_secret.clone(),
    };

    let static_path = config.static_dir.as_deref().map(Path::new);
    if let Some(path) = static_path {
        if path.exists() {
            tracing::info!(dir = %path.display(), "serving frontend static assets");
        } else {
            tracing::warn!(dir = %path.display(), "STATIC_DIR does not exist; static assets unavailable");
        }
    }

    Ok(build_router_with_static(state, static_path))
}
