use axum::{
    extract::{Path, Query, State},
    http::{Extensions, HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::{
        attach_cookie, build_session_cookie, extract_client_ip, extract_sanitized_user_agent,
        extract_session_token, generate_password_reset_token, generate_session_token,
        hash_password, hash_password_reset_token, hash_session_token, password_reset_expiry,
        session_expiry, AuthUser,
    },
    demo::{is_demo_email, DEMO_ORG_SLUG},
    error::{AppError, AppResult},
    events::{emit_org_event_tx, InviteDeliveryPayload, VALID_ORG_EVENT_TYPES},
    models::{
        OrgMember, OrganizationEvent, OrganizationInvite, OrganizationMembership,
        OrganizationSummary, UserSummary,
    },
    notifications::{handle_assignment_transition_tx, AssignmentTransition},
    outbound::{enqueue_smtp_email_tx, EmailMessage},
    routes::auth::AuthResponse,
    AppState,
};

const VALID_INVITE_ROLES: &[&str] = &["admin", "member"];
const VALID_MEMBER_ROLES: &[&str] = &["owner", "admin", "member"];
const DEFAULT_INVITE_EXPIRY_DAYS: i64 = 7;
const MAX_INVITE_EXPIRY_DAYS: i64 = 30;

#[derive(Deserialize)]
pub struct SwitchOrgRequest {
    pub organization_id: Uuid,
}

#[derive(Deserialize)]
pub struct UpdateMemberRoleRequest {
    pub role: String,
}

#[derive(Deserialize)]
pub struct CreateInviteRequest {
    pub email: String,
    pub role: Option<String>,
    pub expires_in_days: Option<i64>,
}

#[derive(Serialize)]
pub struct CreateInviteResponse {
    pub invite: OrganizationInvite,
    pub plaintext_token: String,
    pub invite_path: String,
}

#[derive(Deserialize)]
pub struct AcceptInviteRequest {
    pub token: String,
    pub password: Option<String>,
    pub display_name: Option<String>,
}

#[derive(Deserialize)]
pub struct ListOrgEventsQuery {
    pub after_seq: Option<i64>,
    pub limit: Option<i64>,
    pub event_type: Option<String>,
}

#[derive(Serialize)]
pub struct ListOrgEventsResponse {
    pub events: Vec<OrganizationEvent>,
    pub next_after_seq: i64,
}

#[derive(Serialize)]
pub struct PasswordResetLinkResponse {
    pub reset_path: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct ResetLinkTargetRow {
    email: String,
    role: String,
}

#[derive(FromRow)]
struct InviteWithOrgRow {
    id: Uuid,
    organization_id: Uuid,
    email: String,
    role: String,
    expires_at: DateTime<Utc>,
    accepted_at: Option<DateTime<Utc>>,
    organization_name: String,
    organization_slug: String,
    organization_created_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct ActiveSessionUserRow {
    id: Uuid,
    email: String,
    display_name: String,
    color: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct UnassignedTeamItemRow {
    id: Uuid,
    board_id: Uuid,
    title: String,
    assignee_team_id: Option<Uuid>,
    archived_at: Option<DateTime<Utc>>,
    is_done_column: bool,
}

pub fn generate_invite_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    format!("ash_inv_{}", hex::encode(bytes))
}

pub fn hash_invite_token(raw_token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw_token.as_bytes());
    hex::encode(hasher.finalize())
}

pub async fn list_orgs(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<OrganizationMembership>>> {
    let orgs = sqlx::query_as::<_, OrganizationMembership>(
        r#"
        SELECT o.id, o.name, o.slug, om.role, o.created_at
        FROM organization_members om
        INNER JOIN organizations o ON o.id = om.organization_id
        WHERE om.user_id = $1
        ORDER BY o.created_at ASC
        "#,
    )
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(orgs))
}

pub async fn switch_org(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<SwitchOrgRequest>,
) -> AppResult<Json<AuthResponse>> {
    let target = sqlx::query_as::<_, OrganizationMembership>(
        r#"
        SELECT o.id, o.name, o.slug, om.role, o.created_at
        FROM organization_members om
        INNER JOIN organizations o ON o.id = om.organization_id
        WHERE om.organization_id = $1 AND om.user_id = $2
        "#,
    )
    .bind(payload.organization_id)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Forbidden("not a member of the target organization".to_string()))?;

    if is_demo_email(&auth.email) && target.slug != DEMO_ORG_SLUG {
        return Err(AppError::Forbidden(
            "demo user cannot switch outside Ashlar Demo Studio".to_string(),
        ));
    }

    sqlx::query(
        r#"
        UPDATE sessions
        SET active_organization_id = $1
        WHERE token_hash = $2
        "#,
    )
    .bind(target.id)
    .bind(&auth.token_hash)
    .execute(&state.db)
    .await?;

    let demo_mode =
        state.seed_demo_data && is_demo_email(&auth.email) && target.slug == DEMO_ORG_SLUG;

    Ok(Json(AuthResponse {
        user: UserSummary {
            id: auth.user_id,
            email: auth.email,
            display_name: auth.display_name,
            color: auth.user_color,
            created_at: auth.user_created_at,
        },
        organization: OrganizationSummary {
            id: target.id,
            name: target.name,
            slug: target.slug,
            created_at: target.created_at,
        },
        role: target.role,
        demo_mode,
        default_board_id: None,
    }))
}

pub async fn list_members(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<OrgMember>>> {
    let members = sqlx::query_as::<_, OrgMember>(
        r#"
        SELECT u.id AS user_id, u.email, u.display_name, om.role, u.color
        FROM organization_members om
        INNER JOIN users u ON u.id = om.user_id
        WHERE om.organization_id = $1
        ORDER BY
            CASE om.role WHEN 'owner' THEN 0 WHEN 'admin' THEN 1 ELSE 2 END,
            lower(u.display_name) ASC
        "#,
    )
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(members))
}

pub async fn update_member_role(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(target_user_id): Path<Uuid>,
    Json(payload): Json<UpdateMemberRoleRequest>,
) -> AppResult<Json<OrgMember>> {
    auth.require_org_admin()?;

    let next_role = payload.role.trim();
    if !VALID_MEMBER_ROLES.contains(&next_role) {
        return Err(AppError::BadRequest(format!(
            "invalid role: must be one of {}",
            VALID_MEMBER_ROLES.join(", ")
        )));
    }

    let mut tx = state.db.begin().await?;

    let existing = sqlx::query_as::<_, OrgMember>(
        r#"
        SELECT u.id AS user_id, u.email, u.display_name, om.role, u.color
        FROM organization_members om
        INNER JOIN users u ON u.id = om.user_id
        WHERE om.organization_id = $1 AND om.user_id = $2
        FOR UPDATE OF om
        "#,
    )
    .bind(auth.organization_id)
    .bind(target_user_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("organization member not found".to_string()))?;

    // Only an owner can promote to owner or modify an existing owner's role.
    if (existing.role == "owner" || next_role == "owner") && auth.role != "owner" {
        return Err(AppError::Forbidden(
            "only an organization owner can assign or change the owner role".to_string(),
        ));
    }

    // Cannot demote the last owner of the organization.
    if existing.role == "owner" && next_role != "owner" {
        let owner_count: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*)
            FROM organization_members
            WHERE organization_id = $1 AND role = 'owner'
            "#,
        )
        .bind(auth.organization_id)
        .fetch_one(&mut *tx)
        .await?;

        if owner_count <= 1 {
            return Err(AppError::Conflict(
                "cannot demote the last owner of the organization".to_string(),
            ));
        }
    }

    sqlx::query(
        r#"
        UPDATE organization_members
        SET role = $1
        WHERE organization_id = $2 AND user_id = $3
        "#,
    )
    .bind(next_role)
    .bind(auth.organization_id)
    .bind(target_user_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(Json(OrgMember {
        user_id: existing.user_id,
        email: existing.email,
        display_name: existing.display_name,
        role: next_role.to_string(),
        color: existing.color,
    }))
}

pub async fn remove_member(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(target_user_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    auth.require_org_admin()?;

    let mut tx = state.db.begin().await?;

    let existing_role: Option<String> = sqlx::query_scalar(
        r#"
        SELECT role
        FROM organization_members
        WHERE organization_id = $1 AND user_id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id)
    .bind(target_user_id)
    .fetch_optional(&mut *tx)
    .await?;

    let existing_role = existing_role
        .ok_or_else(|| AppError::NotFound("organization member not found".to_string()))?;

    if existing_role == "owner" {
        if auth.role != "owner" {
            return Err(AppError::Forbidden(
                "only an organization owner can remove another owner".to_string(),
            ));
        }

        let owner_count: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*)
            FROM organization_members
            WHERE organization_id = $1 AND role = 'owner'
            "#,
        )
        .bind(auth.organization_id)
        .fetch_one(&mut *tx)
        .await?;

        if owner_count <= 1 {
            return Err(AppError::Conflict(
                "cannot remove the last owner of the organization".to_string(),
            ));
        }
    }

    // Transactional cleanup of team memberships, explicit board_members access, team leadership,
    // item assignees, and org sessions.
    sqlx::query("DELETE FROM board_members WHERE organization_id = $1 AND user_id = $2")
        .bind(auth.organization_id)
        .bind(target_user_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM team_members WHERE organization_id = $1 AND user_id = $2")
        .bind(auth.organization_id)
        .bind(target_user_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query(
        "UPDATE teams SET leader_user_id = NULL WHERE organization_id = $1 AND leader_user_id = $2",
    )
    .bind(auth.organization_id)
    .bind(target_user_id)
    .execute(&mut *tx)
    .await?;

    let unassigned_items = sqlx::query_as::<_, UnassignedTeamItemRow>(
        r#"
        UPDATE items i
        SET assignee_user_id = NULL, updated_at = now()
        FROM columns c
        WHERE i.organization_id = $1
          AND i.assignee_user_id = $2
          AND c.id = i.column_id
          AND c.organization_id = i.organization_id
        RETURNING
            i.id,
            i.board_id,
            i.title,
            i.assignee_team_id,
            i.archived_at,
            c.is_done_column
        "#,
    )
    .bind(auth.organization_id)
    .bind(target_user_id)
    .fetch_all(&mut *tx)
    .await?;

    for item in unassigned_items {
        if let Some(team_id) = item.assignee_team_id {
            if item.archived_at.is_none() && !item.is_done_column {
                handle_assignment_transition_tx(
                    &mut tx,
                    state.notification_sink.as_ref(),
                    AssignmentTransition {
                        organization_id: auth.organization_id,
                        board_id: item.board_id,
                        item_id: item.id,
                        item_title: &item.title,
                        actor_user_id: auth.user_id,
                        actor_display_name: &auth.display_name,
                        prev_team_id: Some(team_id),
                        prev_user_id: Some(target_user_id),
                        next_team_id: Some(team_id),
                        next_user_id: None,
                        outbound_public_base_url: Some(&state.public_base_url),
                    },
                )
                .await?;
            }
        }
    }

    sqlx::query("DELETE FROM item_watchers WHERE organization_id = $1 AND user_id = $2")
        .bind(auth.organization_id)
        .bind(target_user_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND active_organization_id = $2")
        .bind(target_user_id)
        .bind(auth.organization_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM organization_members WHERE organization_id = $1 AND user_id = $2")
        .bind(auth.organization_id)
        .bind(target_user_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn create_member_password_reset_link(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(target_user_id): Path<Uuid>,
) -> AppResult<(StatusCode, Json<PasswordResetLinkResponse>)> {
    auth.require_org_admin()?;

    if target_user_id == auth.user_id {
        return Err(AppError::BadRequest(
            "use Change Password in Account & Security to update your own password".to_string(),
        ));
    }

    let mut tx = state.db.begin().await?;

    let target = sqlx::query_as::<_, ResetLinkTargetRow>(
        r#"
        SELECT u.email, om.role
        FROM organization_members om
        INNER JOIN users u ON u.id = om.user_id
        WHERE om.organization_id = $1
          AND om.user_id = $2
        FOR UPDATE OF om
        "#,
    )
    .bind(auth.organization_id)
    .bind(target_user_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("organization member not found".to_string()))?;

    if state.seed_demo_data && is_demo_email(&target.email) {
        return Err(AppError::Forbidden(
            "cannot generate password reset links for demo accounts".to_string(),
        ));
    }

    if !auth.is_org_owner() && target.role != "member" {
        return Err(AppError::Forbidden(
            "only an organization owner can generate password reset links for owners or admins"
                .to_string(),
        ));
    }

    // Security invariant: user passwords are global across organizations. Never issue a
    // plaintext password reset link to a single-org manager if the target belongs to >1 org
    // (prevents cross-tenant account takeover via another workspace).
    let membership_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM organization_members WHERE user_id = $1")
            .bind(target_user_id)
            .fetch_one(&mut *tx)
            .await?;
    if membership_count > 1 {
        return Err(AppError::Forbidden(
            "cannot generate a reset link for a user who belongs to multiple organizations; they must use self-service password reset"
                .to_string(),
        ));
    }

    sqlx::query(
        "UPDATE password_reset_tokens SET used_at = now() WHERE user_id = $1 AND used_at IS NULL",
    )
    .bind(target_user_id)
    .execute(&mut *tx)
    .await?;

    let raw_token = generate_password_reset_token();
    let token_hash = hash_password_reset_token(&raw_token);
    let expires_at = password_reset_expiry();

    sqlx::query(
        r#"
        INSERT INTO password_reset_tokens (id, user_id, token_hash, created_by_user_id, expires_at)
        VALUES ($1, $2, $3, $4, $5)
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(target_user_id)
    .bind(&token_hash)
    .bind(auth.user_id)
    .bind(expires_at)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(PasswordResetLinkResponse {
            reset_path: format!("/?reset={raw_token}"),
            expires_at,
        }),
    ))
}

pub async fn list_invites(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<OrganizationInvite>>> {
    auth.require_org_admin()?;

    let invites = sqlx::query_as::<_, OrganizationInvite>(
        r#"
        SELECT id, organization_id, email, role, invited_by, expires_at, accepted_at, created_at
        FROM organization_invites
        WHERE organization_id = $1
        ORDER BY created_at DESC
        "#,
    )
    .bind(auth.organization_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(invites))
}

pub async fn create_invite(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<CreateInviteRequest>,
) -> AppResult<(StatusCode, Json<CreateInviteResponse>)> {
    auth.require_org_admin()?;

    let email = payload.email.trim().to_lowercase();
    if email.is_empty() || !email.contains('@') || !email.contains('.') {
        return Err(AppError::BadRequest("valid email is required".to_string()));
    }

    if is_demo_email(&email) && auth.organization_slug != DEMO_ORG_SLUG {
        return Err(AppError::Forbidden(
            "demo account cannot be invited to other organizations".to_string(),
        ));
    }

    let role = payload
        .role
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("member");
    if !VALID_INVITE_ROLES.contains(&role) {
        return Err(AppError::BadRequest(format!(
            "invalid invite role: must be one of {}",
            VALID_INVITE_ROLES.join(", ")
        )));
    }

    let expiry_days = payload
        .expires_in_days
        .unwrap_or(DEFAULT_INVITE_EXPIRY_DAYS)
        .clamp(1, MAX_INVITE_EXPIRY_DAYS);
    let expires_at = Utc::now() + Duration::days(expiry_days);

    let mut tx = state.db.begin().await?;

    let already_member: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM organization_members om
            INNER JOIN users u ON u.id = om.user_id
            WHERE om.organization_id = $1 AND lower(u.email) = $2
        )
        "#,
    )
    .bind(auth.organization_id)
    .bind(&email)
    .fetch_one(&mut *tx)
    .await?;

    if already_member {
        return Err(AppError::Conflict(
            "user is already a member of this organization".to_string(),
        ));
    }

    let plaintext_token = generate_invite_token();
    let token_hash = hash_invite_token(&plaintext_token);
    let invite_id = Uuid::new_v4();

    let invite = sqlx::query_as::<_, OrganizationInvite>(
        r#"
        INSERT INTO organization_invites (
            id, organization_id, email, role, token_hash, invited_by, expires_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        RETURNING id, organization_id, email, role, invited_by, expires_at, accepted_at, created_at
        "#,
    )
    .bind(invite_id)
    .bind(auth.organization_id)
    .bind(&email)
    .bind(role)
    .bind(&token_hash)
    .bind(auth.user_id)
    .bind(expires_at)
    .fetch_one(&mut *tx)
    .await?;

    // Secret-free event payload (NEVER includes plaintext_token or token_hash)
    let event_payload = json!({
        "invite_id": invite.id,
        "email": invite.email,
        "role": invite.role,
        "expires_at": invite.expires_at,
        "invited_by_name": auth.display_name,
    });

    emit_org_event_tx(
        &mut tx,
        auth.organization_id,
        "org.invite_created",
        Some(auth.user_id),
        None,
        None,
        event_payload,
        Some(&state.public_base_url),
    )
    .await?;

    let invite_path = format!("/?invite={plaintext_token}");

    if state.smtp_config.is_some() || state.email_transport.is_some() {
        let base = state.public_base_url.trim_end_matches('/');
        let invite_url = format!("{base}{invite_path}");
        let email_msg = EmailMessage {
            to: invite.email.clone(),
            subject: format!(
                "You're invited to join {} on Ashlar",
                auth.organization_name
            ),
            text_body: format!(
                "{} invited you to join {} as a {}.\n\nAccept your invitation:\n{}\n\nThis link expires on {}.\n",
                auth.display_name,
                auth.organization_name,
                invite.role,
                invite_url,
                invite.expires_at.format("%Y-%m-%d %H:%M UTC"),
            ),
        };
        enqueue_smtp_email_tx(
            &mut tx,
            &state.session_secret,
            auth.organization_id,
            None,
            "org.invite_created",
            &email_msg,
        )
        .await?;
    }

    tx.commit().await?;

    state.invite_delivery.deliver(&InviteDeliveryPayload {
        invite_id: invite.id,
        organization_id: auth.organization_id,
        organization_name: auth.organization_name,
        recipient_email: invite.email.clone(),
        role: invite.role.clone(),
        invite_path: invite_path.clone(),
        expires_at: invite.expires_at,
        invited_by_name: auth.display_name,
    });

    Ok((
        StatusCode::CREATED,
        Json(CreateInviteResponse {
            invite,
            plaintext_token,
            invite_path,
        }),
    ))
}

pub async fn revoke_invite(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(invite_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    auth.require_org_admin()?;

    let res = sqlx::query(
        r#"
        DELETE FROM organization_invites
        WHERE id = $1 AND organization_id = $2
        "#,
    )
    .bind(invite_id)
    .bind(auth.organization_id)
    .execute(&state.db)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("invite not found".to_string()));
    }

    Ok(StatusCode::NO_CONTENT)
}

pub async fn accept_invite(
    State(state): State<AppState>,
    extensions: Extensions,
    req_headers: HeaderMap,
    Json(payload): Json<AcceptInviteRequest>,
) -> AppResult<(StatusCode, HeaderMap, Json<AuthResponse>)> {
    let client_ip = extract_client_ip(&req_headers, &extensions, state.trust_proxy_headers);
    let user_agent = extract_sanitized_user_agent(&req_headers);
    let raw_token = payload.token.trim();
    if raw_token.is_empty() {
        return Err(AppError::BadRequest("invite token is required".to_string()));
    }
    let token_hash = hash_invite_token(raw_token);

    // Inspect optional logged-in session before starting transaction so password hashing
    // happens outside DB locks when registering a new user.
    let active_session = match extract_session_token(&req_headers) {
        Some(raw_session) => {
            let session_hash = hash_session_token(&raw_session, &state.session_secret);
            let user = sqlx::query_as::<_, ActiveSessionUserRow>(
                r#"
                SELECT u.id, u.email, u.display_name, u.color, u.created_at
                FROM sessions s
                INNER JOIN users u ON u.id = s.user_id
                WHERE s.token_hash = $1 AND s.expires_at > now()
                "#,
            )
            .bind(&session_hash)
            .fetch_optional(&state.db)
            .await?;
            user.map(|u| (session_hash, u))
        }
        None => None,
    };

    // Pre-hash password if an unauthenticated user supplied one for new account registration.
    let prepared_new_user = if active_session.is_none() {
        let password = payload.password.as_deref().unwrap_or("");
        let display_name = payload.display_name.as_deref().map(str::trim).unwrap_or("");
        if password.len() >= 8 && !display_name.is_empty() {
            let hashed = hash_password(password.to_string()).await?;
            Some((display_name.to_string(), hashed))
        } else {
            None
        }
    } else {
        None
    };

    let mut tx = state.db.begin().await?;

    let invite = sqlx::query_as::<_, InviteWithOrgRow>(
        r#"
        SELECT
            i.id,
            i.organization_id,
            i.email,
            i.role,
            i.expires_at,
            i.accepted_at,
            o.name AS organization_name,
            o.slug AS organization_slug,
            o.created_at AS organization_created_at
        FROM organization_invites i
        INNER JOIN organizations o ON o.id = i.organization_id
        WHERE i.token_hash = $1
        FOR UPDATE OF i
        "#,
    )
    .bind(&token_hash)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("invalid invite token".to_string()))?;

    if invite.accepted_at.is_some() {
        return Err(AppError::Conflict(
            "invite has already been accepted".to_string(),
        ));
    }
    if invite.expires_at <= Utc::now() {
        return Err(AppError::BadRequest("invite has expired".to_string()));
    }

    let (status, headers, user_summary) = if let Some((session_hash, session_user)) = active_session
    {
        if is_demo_email(&session_user.email) && invite.organization_slug != DEMO_ORG_SLUG {
            return Err(AppError::Forbidden(
                "demo user cannot accept invites to other organizations".to_string(),
            ));
        }

        if !session_user.email.eq_ignore_ascii_case(&invite.email) {
            return Err(AppError::Forbidden(
                "signed-in account email does not match invite email".to_string(),
            ));
        }

        sqlx::query(
            r#"
            INSERT INTO organization_members (organization_id, user_id, role)
            VALUES ($1, $2, $3)
            ON CONFLICT (organization_id, user_id) DO NOTHING
            "#,
        )
        .bind(invite.organization_id)
        .bind(session_user.id)
        .bind(&invite.role)
        .execute(&mut *tx)
        .await?;

        sqlx::query("UPDATE organization_invites SET accepted_at = now() WHERE id = $1")
            .bind(invite.id)
            .execute(&mut *tx)
            .await?;

        sqlx::query("UPDATE sessions SET active_organization_id = $1 WHERE token_hash = $2")
            .bind(invite.organization_id)
            .bind(&session_hash)
            .execute(&mut *tx)
            .await?;

        (
            StatusCode::OK,
            HeaderMap::new(),
            UserSummary {
                id: session_user.id,
                email: session_user.email,
                display_name: session_user.display_name,
                color: session_user.color,
                created_at: session_user.created_at,
            },
        )
    } else {
        if is_demo_email(&invite.email) {
            return Err(AppError::Forbidden(
                "demo account cannot accept external invitations".to_string(),
            ));
        }

        let existing_user: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE lower(email) = $1)")
                .bind(invite.email.to_lowercase())
                .fetch_one(&mut *tx)
                .await?;

        if existing_user {
            return Err(AppError::Conflict(
                "an account already exists for this email; please sign in to accept the invite"
                    .to_string(),
            ));
        }

        let (display_name, password_hash) = prepared_new_user.ok_or_else(|| {
            AppError::BadRequest(
                "display_name and password (at least 8 characters) are required to accept invite"
                    .to_string(),
            )
        })?;

        let user_id = Uuid::new_v4();
        let created_user = sqlx::query_as::<_, UserSummary>(
            r#"
            INSERT INTO users (id, email, password_hash, display_name)
            VALUES ($1, $2, $3, $4)
            RETURNING id, email, display_name, color, created_at
            "#,
        )
        .bind(user_id)
        .bind(invite.email.to_lowercase())
        .bind(&password_hash)
        .bind(&display_name)
        .fetch_one(&mut *tx)
        .await?;

        sqlx::query(
            r#"
            INSERT INTO organization_members (organization_id, user_id, role)
            VALUES ($1, $2, $3)
            "#,
        )
        .bind(invite.organization_id)
        .bind(created_user.id)
        .bind(&invite.role)
        .execute(&mut *tx)
        .await?;

        sqlx::query("UPDATE organization_invites SET accepted_at = now() WHERE id = $1")
            .bind(invite.id)
            .execute(&mut *tx)
            .await?;

        let raw_session = generate_session_token();
        let new_session_hash = hash_session_token(&raw_session, &state.session_secret);
        sqlx::query(
            r#"
            INSERT INTO sessions (token_hash, user_id, active_organization_id, expires_at, user_agent, ip_address)
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
        )
        .bind(&new_session_hash)
        .bind(created_user.id)
        .bind(invite.organization_id)
        .bind(session_expiry())
        .bind(&user_agent)
        .bind(&client_ip)
        .execute(&mut *tx)
        .await?;

        let mut resp_headers = HeaderMap::new();
        attach_cookie(
            &mut resp_headers,
            build_session_cookie(&raw_session, state.cookie_secure)?,
        );

        (StatusCode::CREATED, resp_headers, created_user)
    };

    tx.commit().await?;

    let demo_mode = state.seed_demo_data
        && is_demo_email(&user_summary.email)
        && invite.organization_slug == DEMO_ORG_SLUG;

    Ok((
        status,
        headers,
        Json(AuthResponse {
            user: user_summary,
            organization: OrganizationSummary {
                id: invite.organization_id,
                name: invite.organization_name,
                slug: invite.organization_slug,
                created_at: invite.organization_created_at,
            },
            role: invite.role,
            demo_mode,
            default_board_id: None,
        }),
    ))
}

pub async fn list_org_events(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(query): Query<ListOrgEventsQuery>,
) -> AppResult<Json<ListOrgEventsResponse>> {
    auth.require_org_admin()?;

    let after_seq = query.after_seq.unwrap_or(0).max(0);
    let limit = query.limit.unwrap_or(50).clamp(1, 200);

    let event_type_filter = query
        .event_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(ev_type) = event_type_filter {
        if !VALID_ORG_EVENT_TYPES.contains(&ev_type) {
            return Err(AppError::BadRequest(format!(
                "invalid event_type: must be one of {}",
                VALID_ORG_EVENT_TYPES.join(", ")
            )));
        }
    }

    let events = if auth.is_org_owner() {
        sqlx::query_as::<_, OrganizationEvent>(
            r#"
            SELECT
                seq, id, organization_id, event_type,
                actor_user_id, item_id, team_id, payload, created_at
            FROM organization_events
            WHERE organization_id = $1
              AND seq > $2
              AND ($3::TEXT IS NULL OR event_type = $3)
            ORDER BY seq ASC
            LIMIT $4
            "#,
        )
        .bind(auth.organization_id)
        .bind(after_seq)
        .bind(event_type_filter)
        .bind(limit)
        .fetch_all(&state.db)
        .await?
    } else {
        // Non-owner admins may not read events emitted from restricted boards they cannot access.
        sqlx::query_as::<_, OrganizationEvent>(
            r#"
            SELECT
                e.seq, e.id, e.organization_id, e.event_type,
                e.actor_user_id, e.item_id, e.team_id, e.payload, e.created_at
            FROM organization_events e
            LEFT JOIN items i
                ON i.id = e.item_id AND i.organization_id = e.organization_id
            LEFT JOIN boards b
                ON b.organization_id = e.organization_id
               AND b.id = COALESCE(
                   i.board_id,
                   CASE
                       WHEN e.payload ? 'board_id'
                        AND (e.payload->>'board_id') ~* '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
                       THEN (e.payload->>'board_id')::UUID
                       ELSE NULL
                   END
               )
            WHERE e.organization_id = $1
              AND e.seq > $2
              AND ($3::TEXT IS NULL OR e.event_type = $3)
              AND (
                  b.id IS NULL
                  OR b.visibility = 'org'
                  OR EXISTS (
                      SELECT 1
                      FROM board_teams bt
                      INNER JOIN team_members tm
                          ON tm.team_id = bt.team_id AND tm.organization_id = bt.organization_id
                      WHERE bt.board_id = b.id
                        AND bt.organization_id = b.organization_id
                        AND tm.user_id = $4
                  )
                  OR EXISTS (
                      SELECT 1
                      FROM board_members bm
                      WHERE bm.board_id = b.id
                        AND bm.organization_id = b.organization_id
                        AND bm.user_id = $4
                  )
              )
            ORDER BY e.seq ASC
            LIMIT $5
            "#,
        )
        .bind(auth.organization_id)
        .bind(after_seq)
        .bind(event_type_filter)
        .bind(auth.user_id)
        .bind(limit)
        .fetch_all(&state.db)
        .await?
    };

    let next_after_seq = events.last().map(|e| e.seq).unwrap_or(after_seq);

    Ok(Json(ListOrgEventsResponse {
        events,
        next_after_seq,
    }))
}
