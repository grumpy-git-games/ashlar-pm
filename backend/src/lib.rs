pub mod auth;
pub mod communication;
pub mod config;
pub mod demo;
pub mod error;
pub mod events;
pub mod models;
pub mod notifications;
pub mod outbound;
pub mod outbound_crypto;
pub mod rate_limit;
pub mod routes;
pub mod storage;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use axum::{
    extract::DefaultBodyLimit,
    http::StatusCode,
    routing::{delete, get, patch, post},
    Json, Router,
};
use serde_json::json;
use sqlx::{postgres::PgPoolOptions, PgPool};
use tower_http::{
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

use crate::{
    config::{
        AppConfig, SmtpConfig, DEFAULT_MAX_UPLOAD_BYTES, DEFAULT_PUBLIC_BASE_URL,
        DEFAULT_UPLOAD_DIR,
    },
    events::{InviteDelivery, NoopInviteDelivery},
    notifications::{InAppDbSink, NotificationSink},
    outbound::{EmailTransport, LettreEmailTransport, ReqwestWebhookTransport, WebhookTransport},
    rate_limit::{AuthRateLimiters, IntakeRateLimiter},
    storage::{AttachmentStorage, LocalFsStorage},
};

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub session_secret: String,
    pub intake_rate_limiter: IntakeRateLimiter,
    pub auth_rate_limiters: AuthRateLimiters,
    pub seed_demo_data: bool,
    pub trust_proxy_headers: bool,
    pub cookie_secure: bool,
    pub invite_delivery: Arc<dyn InviteDelivery>,
    pub notification_sink: Arc<dyn NotificationSink>,
    pub attachment_storage: Arc<dyn AttachmentStorage>,
    pub max_upload_bytes: usize,
    pub public_base_url: String,
    pub allow_insecure_webhooks: bool,
    pub smtp_config: Option<SmtpConfig>,
    pub webhook_transport: Arc<dyn WebhookTransport>,
    pub email_transport: Option<Arc<dyn EmailTransport>>,
}

impl AppState {
    pub fn new(db: PgPool, session_secret: String) -> Self {
        Self {
            db,
            session_secret,
            intake_rate_limiter: IntakeRateLimiter::default(),
            auth_rate_limiters: AuthRateLimiters::default(),
            seed_demo_data: false,
            trust_proxy_headers: false,
            cookie_secure: false,
            invite_delivery: Arc::new(NoopInviteDelivery),
            notification_sink: Arc::new(InAppDbSink::default()),
            attachment_storage: Arc::new(LocalFsStorage::new(DEFAULT_UPLOAD_DIR)),
            max_upload_bytes: DEFAULT_MAX_UPLOAD_BYTES,
            public_base_url: DEFAULT_PUBLIC_BASE_URL.to_string(),
            allow_insecure_webhooks: false,
            smtp_config: None,
            webhook_transport: Arc::new(ReqwestWebhookTransport::new()),
            email_transport: None,
        }
    }

    fn sync_notification_sink(&mut self) {
        if self.smtp_config.is_some() || self.email_transport.is_some() {
            self.notification_sink = Arc::new(InAppDbSink::with_smtp_outbox(
                self.session_secret.clone(),
                self.public_base_url.clone(),
            ));
        } else {
            self.notification_sink = Arc::new(InAppDbSink::default());
        }
    }

    pub fn with_intake_rate_limiter(mut self, limiter: IntakeRateLimiter) -> Self {
        self.intake_rate_limiter = limiter;
        self
    }

    pub fn with_auth_rate_limiters(mut self, limiters: AuthRateLimiters) -> Self {
        self.auth_rate_limiters = limiters;
        self
    }

    pub fn with_cookie_secure(mut self, secure: bool) -> Self {
        self.cookie_secure = secure;
        self
    }

    pub fn with_seed_demo_data(mut self, enabled: bool) -> Self {
        self.seed_demo_data = enabled;
        self
    }

    pub fn with_trust_proxy_headers(mut self, trust: bool) -> Self {
        self.trust_proxy_headers = trust;
        self
    }

    pub fn with_attachment_storage(mut self, storage: Arc<dyn AttachmentStorage>) -> Self {
        self.attachment_storage = storage;
        self
    }

    pub fn with_max_upload_bytes(mut self, max_bytes: usize) -> Self {
        self.max_upload_bytes = max_bytes;
        self
    }

    pub fn with_public_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.public_base_url = base_url.into().trim_end_matches('/').to_string();
        self.sync_notification_sink();
        self
    }

    pub fn with_allow_insecure_webhooks(mut self, allow: bool) -> Self {
        self.allow_insecure_webhooks = allow;
        self
    }

    pub fn with_smtp_config(mut self, smtp: Option<SmtpConfig>) -> Self {
        self.smtp_config = smtp;
        self.sync_notification_sink();
        self
    }

    pub fn with_webhook_transport(mut self, transport: Arc<dyn WebhookTransport>) -> Self {
        self.webhook_transport = transport;
        self
    }

    pub fn with_email_transport(mut self, transport: Arc<dyn EmailTransport>) -> Self {
        self.email_transport = Some(transport);
        self.sync_notification_sink();
        self
    }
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
    let upload_body_limit = state.max_upload_bytes.saturating_add(1_048_576);
    let api_router = Router::new()
        .route("/health", get(routes::health::health_check))
        .route("/auth/register", post(routes::auth::register))
        .route("/auth/login", post(routes::auth::login))
        .route("/auth/logout", post(routes::auth::logout))
        .route("/auth/me", get(routes::auth::me))
        .route("/auth/profile", patch(routes::auth::update_profile))
        .route("/auth/change-password", post(routes::auth::change_password))
        .route("/auth/forgot-password", post(routes::auth::forgot_password))
        .route("/auth/reset-password", post(routes::auth::reset_password))
        .route("/auth/sessions", get(routes::auth::list_sessions))
        .route(
            "/auth/sessions/revoke-others",
            post(routes::auth::revoke_other_sessions),
        )
        .route("/auth/sessions/{id}", delete(routes::auth::revoke_session))
        .route("/auth/switch-org", post(routes::orgs::switch_org))
        .route("/auth/accept-invite", post(routes::orgs::accept_invite))
        .route("/orgs", get(routes::orgs::list_orgs))
        .route("/org/members", get(routes::orgs::list_members))
        .route(
            "/org/members/{user_id}",
            patch(routes::orgs::update_member_role).delete(routes::orgs::remove_member),
        )
        .route(
            "/org/members/{user_id}/password-reset-link",
            post(routes::orgs::create_member_password_reset_link),
        )
        .route(
            "/org/invites",
            get(routes::orgs::list_invites).post(routes::orgs::create_invite),
        )
        .route("/org/invites/{id}", delete(routes::orgs::revoke_invite))
        .route("/org/events", get(routes::orgs::list_org_events))
        .route(
            "/integrations/status",
            get(routes::outbound::get_integrations_status),
        )
        .route(
            "/outbound-channels",
            get(routes::outbound::list_org_channels).post(routes::outbound::create_org_channel),
        )
        .route(
            "/outbound-channels/{id}",
            patch(routes::outbound::update_outbound_channel)
                .delete(routes::outbound::delete_outbound_channel),
        )
        .route(
            "/outbound-channels/{id}/test",
            post(routes::outbound::test_outbound_channel),
        )
        .route(
            "/boards/{id}/outbound-channels",
            get(routes::outbound::list_board_channels).post(routes::outbound::create_board_channel),
        )
        .route(
            "/outbound-deliveries",
            get(routes::outbound::list_org_deliveries),
        )
        .route(
            "/boards/{id}/outbound-deliveries",
            get(routes::outbound::list_board_deliveries),
        )
        .route(
            "/outbound-deliveries/{id}/retry",
            post(routes::outbound::retry_outbound_delivery),
        )
        .route(
            "/teams",
            get(routes::teams::list_teams).post(routes::teams::create_team),
        )
        .route(
            "/teams/{id}",
            patch(routes::teams::update_team).delete(routes::teams::delete_team),
        )
        .route("/teams/{id}/members", post(routes::teams::add_team_member))
        .route(
            "/teams/{id}/members/{user_id}",
            patch(routes::teams::update_team_member).delete(routes::teams::remove_team_member),
        )
        .route("/teams/{id}/triage", get(routes::teams::list_team_triage))
        .route(
            "/notifications",
            get(routes::notifications::list_notifications),
        )
        .route(
            "/notifications/read-all",
            post(routes::notifications::mark_all_notifications_read),
        )
        .route(
            "/notifications/preferences",
            get(routes::notifications::get_preferences)
                .patch(routes::notifications::update_preferences),
        )
        .route(
            "/notifications/{id}/read",
            post(routes::notifications::mark_notification_read),
        )
        .route(
            "/board-categories",
            get(routes::board_categories::list_board_categories)
                .post(routes::board_categories::create_board_category),
        )
        .route(
            "/board-categories/{id}",
            patch(routes::board_categories::update_board_category)
                .delete(routes::board_categories::delete_board_category),
        )
        .route(
            "/item-types",
            get(routes::item_types::list_item_types).post(routes::item_types::create_item_type),
        )
        .route(
            "/item-types/{id}",
            patch(routes::item_types::update_item_type)
                .delete(routes::item_types::delete_item_type),
        )
        .route(
            "/boards",
            get(routes::boards::list_boards).post(routes::boards::create_board),
        )
        .route("/boards/{id}", patch(routes::boards::update_board))
        .route("/boards/{id}/state", get(routes::boards::get_board_state))
        .route(
            "/boards/{id}/release-notes",
            get(routes::boards::get_release_notes),
        )
        .route("/boards/{id}/export", get(routes::exports::export_board))
        .route(
            "/boards/{id}/communication-audit",
            get(routes::comments::get_board_communication_audit),
        )
        .route(
            "/boards/{id}/communication-audit/export",
            get(routes::exports::export_board_communication_audit),
        )
        .route(
            "/boards/{id}/messages",
            get(routes::board_messages::list_board_messages)
                .post(routes::board_messages::create_board_message),
        )
        .route(
            "/board-messages/{id}",
            patch(routes::board_messages::update_board_message)
                .delete(routes::board_messages::delete_board_message),
        )
        .route(
            "/board-messages/{id}/promote",
            post(routes::board_messages::promote_board_message),
        )
        .route(
            "/board-messages/{id}/attachments",
            get(routes::attachments::list_board_message_attachments)
                .post(routes::attachments::upload_board_message_attachment)
                .layer(DefaultBodyLimit::max(upload_body_limit)),
        )
        .route(
            "/boards/{id}/custom-fields",
            get(routes::custom_fields::list_board_custom_fields)
                .post(routes::custom_fields::create_board_custom_field),
        )
        .route(
            "/boards/{id}/card-templates",
            get(routes::card_templates::list_card_templates)
                .post(routes::card_templates::create_card_template),
        )
        .route(
            "/card-templates/{id}",
            patch(routes::card_templates::update_card_template)
                .delete(routes::card_templates::delete_card_template),
        )
        .route(
            "/card-templates/{id}/instantiate",
            post(routes::card_templates::instantiate_card_template),
        )
        .route(
            "/boards/{id}/recurring-rules",
            get(routes::recurring_rules::list_recurring_rules)
                .post(routes::recurring_rules::create_recurring_rule),
        )
        .route(
            "/recurring-rules/{id}",
            patch(routes::recurring_rules::update_recurring_rule)
                .delete(routes::recurring_rules::delete_recurring_rule),
        )
        .route(
            "/recurring-rules/{id}/run-now",
            post(routes::recurring_rules::run_recurring_rule_now),
        )
        .route(
            "/custom-fields/{id}",
            patch(routes::custom_fields::update_custom_field)
                .delete(routes::custom_fields::delete_custom_field),
        )
        .route("/boards/{id}/columns", post(routes::columns::create_column))
        .route(
            "/columns/{id}",
            patch(routes::columns::update_column).delete(routes::columns::delete_column),
        )
        .route("/columns/{id}/move", post(routes::columns::move_column))
        .route("/boards/{id}/items", post(routes::items::create_item))
        .route(
            "/items/{id}",
            patch(routes::items::update_item).delete(routes::items::delete_item),
        )
        .route("/items/{id}/move", post(routes::items::move_item))
        .route("/items/{id}/archive", post(routes::items::archive_item))
        .route("/items/{id}/restore", post(routes::items::restore_item))
        .route(
            "/items/{id}/feedback",
            get(routes::items::list_item_feedback),
        )
        .route(
            "/items/{id}/subtasks",
            get(routes::items::list_item_subtasks),
        )
        .route(
            "/items/{id}/dependencies",
            get(routes::dependencies::list_item_dependencies)
                .post(routes::dependencies::add_item_dependency),
        )
        .route(
            "/items/{id}/dependencies/{blocker_item_id}",
            delete(routes::dependencies::remove_item_dependency),
        )
        .route(
            "/items/{id}/watchers",
            get(routes::comments::list_item_watchers),
        )
        .route(
            "/items/{id}/watch",
            post(routes::comments::watch_item).delete(routes::comments::unwatch_item),
        )
        .route(
            "/items/{id}/attachments",
            get(routes::attachments::list_item_attachments)
                .post(routes::attachments::upload_item_attachment)
                .layer(DefaultBodyLimit::max(upload_body_limit)),
        )
        .route(
            "/attachments/{id}/download",
            get(routes::attachments::download_attachment),
        )
        .route(
            "/attachments/{id}",
            delete(routes::attachments::delete_attachment),
        )
        .route(
            "/items/{id}/comments",
            get(routes::comments::list_item_comments).post(routes::comments::create_item_comment),
        )
        .route(
            "/comments/{id}",
            patch(routes::comments::update_comment).delete(routes::comments::delete_comment),
        )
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
        .route(
            "/boards/{id}/intake-tokens",
            get(routes::intake::list_intake_tokens).post(routes::intake::create_intake_token),
        )
        .route(
            "/intake-tokens/{id}",
            delete(routes::intake::revoke_intake_token),
        )
        .route("/intake", post(routes::intake::external_intake))
        .route("/search", get(routes::search::global_search))
        .route("/my-work", get(routes::my_work::get_my_work))
        .route("/demo/reset", post(routes::demo::reset_demo))
        .route("/demo/switch-user", post(routes::demo::switch_demo_user))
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
    let (router, _state) = create_app_with_state(config).await?;
    Ok(router)
}

pub async fn create_app_with_state(
    config: &AppConfig,
) -> Result<(Router, AppState), Box<dyn std::error::Error>> {
    let db = connect_db(&config.database_url).await?;
    run_migrations(&db).await?;

    if config.seed_demo_data {
        demo::seed_demo_workspace_if_needed(&db).await?;
        tracing::warn!(
            "SEED_DEMO_DATA=true: local sandbox demo workspace (ashlar@example.com) is enabled"
        );
    } else {
        let stale_demo_exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE email = $1)")
                .bind(demo::DEMO_USER_EMAIL)
                .fetch_one(&db)
                .await?;
        if stale_demo_exists {
            tracing::warn!(
                email = demo::DEMO_USER_EMAIL,
                "SEED_DEMO_DATA=false, but a previously seeded demo account exists in the database; remove demo rows or use a fresh database for production"
            );
        }
    }

    let mut state = AppState::new(db, config.session_secret.clone())
        .with_seed_demo_data(config.seed_demo_data)
        .with_trust_proxy_headers(config.trust_proxy_headers)
        .with_cookie_secure(config.cookie_secure)
        .with_attachment_storage(Arc::new(LocalFsStorage::new(&config.upload_dir)))
        .with_max_upload_bytes(config.max_upload_bytes)
        .with_public_base_url(&config.public_base_url)
        .with_allow_insecure_webhooks(config.allow_insecure_webhooks)
        .with_smtp_config(config.smtp.clone());

    if let Some(ref smtp_cfg) = config.smtp {
        let mailer = LettreEmailTransport::new(smtp_cfg)?;
        state = state.with_email_transport(Arc::new(mailer));
        tracing::info!(
            host = %smtp_cfg.host,
            port = smtp_cfg.port,
            "optional SMTP email delivery enabled"
        );
    }

    let static_path = config.static_dir.as_deref().map(Path::new);
    if let Some(path) = static_path {
        if path.exists() {
            tracing::info!(dir = %path.display(), "serving frontend static assets");
        } else {
            tracing::warn!(dir = %path.display(), "STATIC_DIR does not exist; static assets unavailable");
        }
    }

    let router = build_router_with_static(state.clone(), static_path);
    Ok((router, state))
}
