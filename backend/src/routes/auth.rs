use axum::{
    extract::{Path, State},
    http::{Extensions, HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    auth::{
        attach_cookie, build_clear_session_cookie, build_session_cookie, extract_client_ip,
        extract_sanitized_user_agent, extract_session_token, generate_password_reset_token,
        generate_session_token, hash_password, hash_password_reset_token, hash_session_token,
        password_reset_expiry, session_expiry, validate_password, verify_password, AuthUser,
    },
    demo::{is_demo_email, DEMO_ORG_SLUG},
    error::{AppError, AppResult},
    models::{
        deserialize_double_option, validate_optional_accent_color, OrganizationSummary, UserSummary,
    },
    outbound::{enqueue_smtp_email_tx, EmailMessage},
    AppState,
};

pub const MAX_DISPLAY_NAME_CHARS: usize = 100;

#[derive(Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
    pub display_name: String,
    pub organization_name: Option<String>,
}

#[derive(Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct UpdateProfileRequest {
    pub display_name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub color: Option<Option<String>>,
}

#[derive(Serialize, FromRow)]
pub struct ActiveSessionSummary {
    pub id: Uuid,
    pub user_agent: Option<String>,
    pub ip_address: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub is_current: bool,
}

#[derive(Serialize)]
pub struct RevokeOtherSessionsResponse {
    pub revoked_count: u64,
}

#[derive(Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
    pub revoke_other_sessions: Option<bool>,
}

#[derive(Serialize)]
pub struct ChangePasswordResponse {
    pub status: &'static str,
    pub revoked_sessions: u64,
}

#[derive(Deserialize)]
pub struct ForgotPasswordRequest {
    pub email: String,
}

#[derive(Serialize)]
pub struct ForgotPasswordResponse {
    pub status: &'static str,
    pub smtp_configured: bool,
}

#[derive(Deserialize)]
pub struct ResetPasswordRequest {
    pub token: String,
    pub new_password: String,
}

#[derive(Serialize)]
pub struct ResetPasswordResponse {
    pub status: &'static str,
}

#[derive(FromRow)]
struct ForgotPasswordUserRow {
    id: Uuid,
    email: String,
    display_name: String,
    organization_id: Uuid,
}

#[derive(FromRow)]
struct ResetTokenClaimRow {
    id: Uuid,
    user_id: Uuid,
}

#[derive(Serialize)]
pub struct AuthResponse {
    pub user: UserSummary,
    pub organization: OrganizationSummary,
    pub role: String,
    pub demo_mode: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_board_id: Option<Uuid>,
}

#[derive(FromRow)]
struct LoginUserRow {
    id: Uuid,
    email: String,
    password_hash: String,
    display_name: String,
    color: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct OrgMembershipRow {
    organization_id: Uuid,
    organization_name: String,
    organization_slug: String,
    organization_created_at: DateTime<Utc>,
    role: String,
}

fn slugify(input: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in input.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "workspace".to_string()
    } else {
        trimmed
    }
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    match err {
        sqlx::Error::Database(db_err) => db_err.code().as_deref() == Some("23505"),
        _ => false,
    }
}

struct DefaultItemTypeSeed {
    slug: &'static str,
    label: &'static str,
    color: &'static str,
    icon: &'static str,
    show_bug_fields: bool,
    show_story_points: bool,
    show_deal_fields: bool,
    show_due_date: bool,
    contact_field_label: Option<&'static str>,
    position: i32,
}

/// Idempotently seeds the 3 system item types (`task`, `bug`, `deal`) for an organization.
pub async fn seed_default_item_types_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
) -> AppResult<()> {
    const DEFAULTS: &[DefaultItemTypeSeed] = &[
        DefaultItemTypeSeed {
            slug: "task",
            label: "Task",
            color: "sky",
            icon: "check-square",
            show_bug_fields: false,
            show_story_points: true,
            show_deal_fields: false,
            show_due_date: true,
            contact_field_label: None,
            position: 0,
        },
        DefaultItemTypeSeed {
            slug: "bug",
            label: "Bug",
            color: "rose",
            icon: "bug",
            show_bug_fields: true,
            show_story_points: true,
            show_deal_fields: false,
            show_due_date: true,
            contact_field_label: None,
            position: 1,
        },
        DefaultItemTypeSeed {
            slug: "deal",
            label: "Deal",
            color: "brass",
            icon: "briefcase",
            show_bug_fields: false,
            show_story_points: false,
            show_deal_fields: true,
            show_due_date: true,
            contact_field_label: Some("Partner Contact"),
            position: 2,
        },
    ];

    for def in DEFAULTS {
        sqlx::query(
            r#"
            INSERT INTO organization_item_types (
                id, organization_id, slug, label, color, icon,
                show_bug_fields, show_story_points, show_deal_fields, show_due_date,
                contact_field_label, is_system, position
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, true, $12)
            ON CONFLICT (organization_id, slug) DO NOTHING
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(organization_id)
        .bind(def.slug)
        .bind(def.label)
        .bind(def.color)
        .bind(def.icon)
        .bind(def.show_bug_fields)
        .bind(def.show_story_points)
        .bind(def.show_deal_fields)
        .bind(def.show_due_date)
        .bind(def.contact_field_label)
        .bind(def.position)
        .execute(&mut **tx)
        .await?;
    }

    Ok(())
}

pub async fn register(
    State(state): State<AppState>,
    extensions: Extensions,
    req_headers: HeaderMap,
    Json(payload): Json<RegisterRequest>,
) -> AppResult<(StatusCode, HeaderMap, Json<AuthResponse>)> {
    let client_ip = extract_client_ip(&req_headers, &extensions, state.trust_proxy_headers);
    if !state
        .auth_rate_limiters
        .register_ip
        .check_and_record(&format!("ip:{client_ip}"))
    {
        return Err(AppError::TooManyRequests(
            "too many registration attempts; please retry later".to_string(),
        ));
    }
    let user_agent = extract_sanitized_user_agent(&req_headers);
    // Demo user session is strictly confined to "Ashlar Demo Studio" and may never create other orgs.
    if let Some(raw_token) = extract_session_token(&req_headers) {
        let token_hash = hash_session_token(&raw_token, &state.session_secret);
        let session_email: Option<String> = sqlx::query_scalar(
            r#"
            SELECT u.email
            FROM sessions s
            INNER JOIN users u ON u.id = s.user_id
            WHERE s.token_hash = $1 AND s.expires_at > now()
            "#,
        )
        .bind(&token_hash)
        .fetch_optional(&state.db)
        .await?;

        if session_email.as_deref().is_some_and(is_demo_email) {
            return Err(AppError::Forbidden(
                "demo user cannot create other organizations".to_string(),
            ));
        }
    }

    let email = payload.email.trim().to_lowercase();
    let display_name = payload.display_name.trim().to_string();

    if state.seed_demo_data && is_demo_email(&email) {
        return Err(AppError::Forbidden(
            "demo account email is reserved while SEED_DEMO_DATA=true".to_string(),
        ));
    }

    if email.is_empty() || !email.contains('@') || !email.contains('.') {
        return Err(AppError::BadRequest("valid email is required".to_string()));
    }
    if payload.password.len() < 8 {
        return Err(AppError::BadRequest(
            "password must be at least 8 characters".to_string(),
        ));
    }
    if display_name.is_empty() {
        return Err(AppError::BadRequest("display_name is required".to_string()));
    }

    let org_name = payload
        .organization_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{display_name}'s Workspace"));

    let password_hash = hash_password(payload.password).await?;

    let mut tx = state.db.begin().await?;

    let user_id = Uuid::new_v4();
    let user = sqlx::query_as::<_, UserSummary>(
        r#"
        INSERT INTO users (id, email, password_hash, display_name)
        VALUES ($1, $2, $3, $4)
        RETURNING id, email, display_name, color, created_at
        "#,
    )
    .bind(user_id)
    .bind(&email)
    .bind(&password_hash)
    .bind(&display_name)
    .fetch_one(&mut *tx)
    .await
    .map_err(|err| {
        if is_unique_violation(&err) {
            AppError::Conflict("email is already registered".to_string())
        } else {
            AppError::Database(err)
        }
    })?;

    let base_slug = slugify(&org_name);
    let org_id = Uuid::new_v4();
    let slug_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM organizations WHERE slug = $1)")
            .bind(&base_slug)
            .fetch_one(&mut *tx)
            .await?;
    let final_slug = if slug_exists {
        let short = &org_id.simple().to_string()[..8];
        format!("{base_slug}-{short}")
    } else {
        base_slug
    };

    let org = sqlx::query_as::<_, OrganizationSummary>(
        r#"
        INSERT INTO organizations (id, name, slug)
        VALUES ($1, $2, $3)
        RETURNING id, name, slug, created_at
        "#,
    )
    .bind(org_id)
    .bind(&org_name)
    .bind(&final_slug)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO organization_members (organization_id, user_id, role)
        VALUES ($1, $2, 'owner')
        "#,
    )
    .bind(org.id)
    .bind(user.id)
    .execute(&mut *tx)
    .await?;

    seed_default_item_types_tx(&mut tx, org.id).await?;

    let board_id = Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO boards (id, organization_id, name, description, gamification_enabled)
        VALUES ($1, $2, $3, $4, false)
        "#,
    )
    .bind(board_id)
    .bind(org.id)
    .bind("Main Board")
    .bind("Default project board")
    .execute(&mut *tx)
    .await?;

    let default_columns = [
        ("Backlog", 0, false),
        ("In Progress", 1, false),
        ("Review", 2, false),
        ("Done", 3, true),
    ];

    for (col_name, pos, is_done) in default_columns {
        sqlx::query(
            r#"
            INSERT INTO columns (id, board_id, organization_id, name, position, is_done_column)
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(board_id)
        .bind(org.id)
        .bind(col_name)
        .bind(pos)
        .bind(is_done)
        .execute(&mut *tx)
        .await?;
    }

    let raw_token = generate_session_token();
    let token_hash = hash_session_token(&raw_token, &state.session_secret);
    let expires_at = session_expiry();

    sqlx::query(
        r#"
        INSERT INTO sessions (token_hash, user_id, active_organization_id, expires_at, user_agent, ip_address)
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(&token_hash)
    .bind(user.id)
    .bind(org.id)
    .bind(expires_at)
    .bind(&user_agent)
    .bind(&client_ip)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let mut headers = HeaderMap::new();
    attach_cookie(
        &mut headers,
        build_session_cookie(&raw_token, state.cookie_secure)?,
    );

    Ok((
        StatusCode::CREATED,
        headers,
        Json(AuthResponse {
            user,
            organization: org,
            role: "owner".to_string(),
            demo_mode: false,
            default_board_id: Some(board_id),
        }),
    ))
}

pub async fn login(
    State(state): State<AppState>,
    extensions: Extensions,
    req_headers: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> AppResult<(StatusCode, HeaderMap, Json<AuthResponse>)> {
    let client_ip = extract_client_ip(&req_headers, &extensions, state.trust_proxy_headers);
    let email = payload.email.trim().to_lowercase();

    if !state
        .auth_rate_limiters
        .login_ip
        .check_and_record(&format!("ip:{client_ip}"))
    {
        return Err(AppError::TooManyRequests(
            "too many login attempts; please retry later".to_string(),
        ));
    }
    if !email.is_empty()
        && !state
            .auth_rate_limiters
            .login_email
            .check_and_record(&format!("email:{email}"))
    {
        return Err(AppError::TooManyRequests(
            "too many login attempts; please retry later".to_string(),
        ));
    }

    let user_agent = extract_sanitized_user_agent(&req_headers);

    if email.is_empty() || payload.password.is_empty() {
        return Err(AppError::Unauthorized(
            "invalid email or password".to_string(),
        ));
    }

    let user_row = sqlx::query_as::<_, LoginUserRow>(
        r#"
        SELECT id, email, password_hash, display_name, color, created_at
        FROM users
        WHERE email = $1
        "#,
    )
    .bind(&email)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Unauthorized("invalid email or password".to_string()))?;

    let valid = verify_password(payload.password, user_row.password_hash).await?;
    if !valid {
        return Err(AppError::Unauthorized(
            "invalid email or password".to_string(),
        ));
    }

    let membership = sqlx::query_as::<_, OrgMembershipRow>(
        r#"
        SELECT
            o.id AS organization_id,
            o.name AS organization_name,
            o.slug AS organization_slug,
            o.created_at AS organization_created_at,
            om.role AS role
        FROM organization_members om
        INNER JOIN organizations o ON o.id = om.organization_id
        WHERE om.user_id = $1
        ORDER BY o.created_at ASC
        LIMIT 1
        "#,
    )
    .bind(user_row.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Forbidden("user has no organization membership".to_string()))?;

    let raw_token = generate_session_token();
    let token_hash = hash_session_token(&raw_token, &state.session_secret);
    let expires_at = session_expiry();

    sqlx::query(
        r#"
        INSERT INTO sessions (token_hash, user_id, active_organization_id, expires_at, user_agent, ip_address)
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(&token_hash)
    .bind(user_row.id)
    .bind(membership.organization_id)
    .bind(expires_at)
    .bind(&user_agent)
    .bind(&client_ip)
    .execute(&state.db)
    .await?;

    let mut headers = HeaderMap::new();
    attach_cookie(
        &mut headers,
        build_session_cookie(&raw_token, state.cookie_secure)?,
    );

    let demo_mode = state.seed_demo_data
        && is_demo_email(&user_row.email)
        && membership.organization_slug == DEMO_ORG_SLUG;

    Ok((
        StatusCode::OK,
        headers,
        Json(AuthResponse {
            user: UserSummary {
                id: user_row.id,
                email: user_row.email,
                display_name: user_row.display_name,
                color: user_row.color,
                created_at: user_row.created_at,
            },
            organization: OrganizationSummary {
                id: membership.organization_id,
                name: membership.organization_name,
                slug: membership.organization_slug,
                created_at: membership.organization_created_at,
            },
            role: membership.role,
            demo_mode,
            default_board_id: None,
        }),
    ))
}

pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> AppResult<(StatusCode, HeaderMap)> {
    if let Some(raw_token) = extract_session_token(&headers) {
        let token_hash = hash_session_token(&raw_token, &state.session_secret);
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
            .bind(&token_hash)
            .execute(&state.db)
            .await?;
    }

    let mut resp_headers = HeaderMap::new();
    attach_cookie(
        &mut resp_headers,
        build_clear_session_cookie(state.cookie_secure),
    );
    Ok((StatusCode::NO_CONTENT, resp_headers))
}

pub async fn update_profile(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<UpdateProfileRequest>,
) -> AppResult<Json<UserSummary>> {
    let display_name = match payload.display_name {
        Some(raw) => {
            let trimmed = raw.trim().to_string();
            let char_len = trimmed.chars().count();
            if char_len == 0 || char_len > MAX_DISPLAY_NAME_CHARS {
                return Err(AppError::BadRequest(format!(
                    "display_name must be between 1 and {MAX_DISPLAY_NAME_CHARS} characters"
                )));
            }
            trimmed
        }
        None => auth.display_name.clone(),
    };

    let next_color = match payload.color {
        Some(opt) => validate_optional_accent_color(opt.as_deref())?,
        None => auth.user_color.clone(),
    };

    let updated = sqlx::query_as::<_, UserSummary>(
        r#"
        UPDATE users
        SET display_name = $1,
            color = $2
        WHERE id = $3
        RETURNING id, email, display_name, color, created_at
        "#,
    )
    .bind(&display_name)
    .bind(&next_color)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(updated))
}

pub async fn list_sessions(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<ActiveSessionSummary>>> {
    let sessions = sqlx::query_as::<_, ActiveSessionSummary>(
        r#"
        SELECT
            id,
            user_agent,
            ip_address,
            created_at,
            last_seen_at,
            expires_at,
            (token_hash = $2) AS is_current
        FROM sessions
        WHERE user_id = $1
          AND expires_at > now()
        ORDER BY last_seen_at DESC, created_at DESC
        "#,
    )
    .bind(auth.user_id)
    .bind(&auth.token_hash)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(sessions))
}

pub async fn revoke_session(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(session_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let result = sqlx::query("DELETE FROM sessions WHERE id = $1 AND user_id = $2")
        .bind(session_id)
        .bind(auth.user_id)
        .execute(&state.db)
        .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("session not found".to_string()));
    }

    Ok(StatusCode::NO_CONTENT)
}

pub async fn revoke_other_sessions(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<RevokeOtherSessionsResponse>> {
    let result = sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND token_hash <> $2")
        .bind(auth.user_id)
        .bind(&auth.token_hash)
        .execute(&state.db)
        .await?;

    Ok(Json(RevokeOtherSessionsResponse {
        revoked_count: result.rows_affected(),
    }))
}

pub async fn change_password(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<ChangePasswordRequest>,
) -> AppResult<Json<ChangePasswordResponse>> {
    if state.seed_demo_data && is_demo_email(&auth.email) {
        return Err(AppError::Forbidden(
            "demo account password cannot be changed while SEED_DEMO_DATA=true".to_string(),
        ));
    }

    validate_password(&payload.new_password)?;
    if payload.new_password == payload.current_password {
        return Err(AppError::BadRequest(
            "new password must be different from current password".to_string(),
        ));
    }

    let current_hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(auth.user_id)
        .fetch_one(&state.db)
        .await?;

    let valid = verify_password(payload.current_password, current_hash).await?;
    if !valid {
        return Err(AppError::Unauthorized(
            "current password is incorrect".to_string(),
        ));
    }

    let new_hash = hash_password(payload.new_password).await?;
    let revoke_others = payload.revoke_other_sessions.unwrap_or(true);

    let mut tx = state.db.begin().await?;
    sqlx::query("UPDATE users SET password_hash = $1 WHERE id = $2")
        .bind(&new_hash)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await?;

    // Invalidate any outstanding unused password reset tokens for this user.
    sqlx::query(
        "UPDATE password_reset_tokens SET used_at = now() WHERE user_id = $1 AND used_at IS NULL",
    )
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await?;

    let revoked_sessions = if revoke_others {
        sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND token_hash <> $2")
            .bind(auth.user_id)
            .bind(&auth.token_hash)
            .execute(&mut *tx)
            .await?
            .rows_affected()
    } else {
        0
    };

    tx.commit().await?;

    Ok(Json(ChangePasswordResponse {
        status: "password_changed",
        revoked_sessions,
    }))
}

pub async fn forgot_password(
    State(state): State<AppState>,
    extensions: Extensions,
    req_headers: HeaderMap,
    Json(payload): Json<ForgotPasswordRequest>,
) -> AppResult<Json<ForgotPasswordResponse>> {
    let client_ip = extract_client_ip(&req_headers, &extensions, state.trust_proxy_headers);
    let email = payload.email.trim().to_lowercase();

    if !state
        .auth_rate_limiters
        .forgot_password_ip
        .check_and_record(&format!("ip:{client_ip}"))
    {
        return Err(AppError::TooManyRequests(
            "too many password reset requests; please retry later".to_string(),
        ));
    }
    if !email.is_empty()
        && !state
            .auth_rate_limiters
            .forgot_password_email
            .check_and_record(&format!("email:{email}"))
    {
        return Err(AppError::TooManyRequests(
            "too many password reset requests; please retry later".to_string(),
        ));
    }

    let smtp_configured = state.smtp_config.is_some() || state.email_transport.is_some();

    if smtp_configured && !email.is_empty() && !(state.seed_demo_data && is_demo_email(&email)) {
        let user_row = sqlx::query_as::<_, ForgotPasswordUserRow>(
            r#"
            SELECT
                u.id,
                u.email,
                u.display_name,
                om.organization_id
            FROM users u
            INNER JOIN organization_members om ON om.user_id = u.id
            INNER JOIN organizations o ON o.id = om.organization_id
            WHERE u.email = $1
            ORDER BY o.created_at ASC
            LIMIT 1
            "#,
        )
        .bind(&email)
        .fetch_optional(&state.db)
        .await?;

        if let Some(target) = user_row {
            let raw_token = generate_password_reset_token();
            let token_hash = hash_password_reset_token(&raw_token);
            let expires_at = password_reset_expiry();
            let reset_url = format!("{}/?reset={raw_token}", state.public_base_url);

            let mut tx = state.db.begin().await?;

            sqlx::query(
                "UPDATE password_reset_tokens SET used_at = now() WHERE user_id = $1 AND used_at IS NULL",
            )
            .bind(target.id)
            .execute(&mut *tx)
            .await?;

            sqlx::query(
                r#"
                INSERT INTO password_reset_tokens (id, user_id, token_hash, created_by_user_id, expires_at)
                VALUES ($1, $2, $3, NULL, $4)
                "#,
            )
            .bind(Uuid::new_v4())
            .bind(target.id)
            .bind(&token_hash)
            .bind(expires_at)
            .execute(&mut *tx)
            .await?;

            let email_msg = EmailMessage {
                to: target.email,
                subject: "Reset your Ashlar password".to_string(),
                text_body: format!(
                    "Hi {},\n\nWe received a request to reset your Ashlar password. Use this one-time link within 1 hour:\n\n{}\n\nIf you did not request a password reset, you can safely ignore this email.\n",
                    target.display_name, reset_url
                ),
            };

            enqueue_smtp_email_tx(
                &mut tx,
                &state.session_secret,
                target.organization_id,
                None,
                "auth.password_reset",
                &email_msg,
            )
            .await?;

            tx.commit().await?;
        }
    }

    Ok(Json(ForgotPasswordResponse {
        status: "accepted",
        smtp_configured,
    }))
}

pub async fn reset_password(
    State(state): State<AppState>,
    extensions: Extensions,
    req_headers: HeaderMap,
    Json(payload): Json<ResetPasswordRequest>,
) -> AppResult<Json<ResetPasswordResponse>> {
    let client_ip = extract_client_ip(&req_headers, &extensions, state.trust_proxy_headers);
    if !state
        .auth_rate_limiters
        .reset_password_ip
        .check_and_record(&format!("ip:{client_ip}"))
    {
        return Err(AppError::TooManyRequests(
            "too many password reset attempts; please retry later".to_string(),
        ));
    }

    let raw_token = payload.token.trim();
    if raw_token.is_empty() {
        return Err(AppError::BadRequest(
            "invalid or expired password reset token".to_string(),
        ));
    }

    validate_password(&payload.new_password)?;

    let token_hash = hash_password_reset_token(raw_token);

    let token_candidate_exists: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM password_reset_tokens
            WHERE token_hash = $1
              AND used_at IS NULL
              AND expires_at > now()
        )
        "#,
    )
    .bind(&token_hash)
    .fetch_one(&state.db)
    .await?;

    if !token_candidate_exists {
        return Err(AppError::BadRequest(
            "invalid or expired password reset token".to_string(),
        ));
    }

    let new_hash = hash_password(payload.new_password).await?;

    let mut tx = state.db.begin().await?;

    let claimed = sqlx::query_as::<_, ResetTokenClaimRow>(
        r#"
        SELECT id, user_id
        FROM password_reset_tokens
        WHERE token_hash = $1
          AND used_at IS NULL
          AND expires_at > now()
        FOR UPDATE
        "#,
    )
    .bind(&token_hash)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::BadRequest("invalid or expired password reset token".to_string()))?;

    sqlx::query("UPDATE password_reset_tokens SET used_at = now() WHERE id = $1")
        .bind(claimed.id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("UPDATE users SET password_hash = $1 WHERE id = $2")
        .bind(&new_hash)
        .bind(claimed.user_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(claimed.user_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(Json(ResetPasswordResponse {
        status: "password_reset",
    }))
}

pub async fn me(auth: AuthUser, State(state): State<AppState>) -> Json<AuthResponse> {
    let demo_mode = state.seed_demo_data
        && is_demo_email(&auth.email)
        && auth.organization_slug == DEMO_ORG_SLUG;
    Json(AuthResponse {
        user: UserSummary {
            id: auth.user_id,
            email: auth.email,
            display_name: auth.display_name,
            color: auth.user_color,
            created_at: auth.user_created_at,
        },
        organization: OrganizationSummary {
            id: auth.organization_id,
            name: auth.organization_name,
            slug: auth.organization_slug,
            created_at: auth.organization_created_at,
        },
        role: auth.role,
        demo_mode,
        default_board_id: None,
    })
}
