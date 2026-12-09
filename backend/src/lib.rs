pub mod auth;
pub mod config;
pub mod error;
pub mod models;
pub mod routes;

use axum::{
    routing::{get, patch, post},
    Router,
};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tower_http::trace::TraceLayer;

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

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/v1/health", get(routes::health::health_check))
        .route("/api/v1/auth/register", post(routes::auth::register))
        .route("/api/v1/auth/login", post(routes::auth::login))
        .route("/api/v1/auth/logout", post(routes::auth::logout))
        .route("/api/v1/auth/me", get(routes::auth::me))
        .route(
            "/api/v1/boards",
            get(routes::boards::list_boards).post(routes::boards::create_board),
        )
        .route("/api/v1/boards/{id}", patch(routes::boards::update_board))
        .route(
            "/api/v1/boards/{id}/state",
            get(routes::boards::get_board_state),
        )
        .route(
            "/api/v1/boards/{id}/items",
            post(routes::items::create_item),
        )
        .route("/api/v1/items/{id}", patch(routes::items::update_item))
        .route("/api/v1/items/{id}/move", post(routes::items::move_item))
        .route(
            "/api/v1/boards/{id}/feedback",
            get(routes::feedback::list_feedback).post(routes::feedback::create_feedback),
        )
        .route(
            "/api/v1/feedback/{id}/promote",
            post(routes::feedback::promote_feedback),
        )
        .route(
            "/api/v1/feedback/{id}/link",
            post(routes::feedback::link_feedback),
        )
        .route(
            "/api/v1/feedback/{id}/dismiss",
            post(routes::feedback::dismiss_feedback),
        )
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

pub async fn create_app(config: &AppConfig) -> Result<Router, Box<dyn std::error::Error>> {
    let db = connect_db(&config.database_url).await?;
    run_migrations(&db).await?;

    let state = AppState {
        db,
        session_secret: config.session_secret.clone(),
    };

    Ok(build_router(state))
}
