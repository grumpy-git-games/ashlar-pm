use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use ashlar_pm::{
    auth::hash_password_reset_token,
    build_router, connect_db,
    demo::{seed_demo_workspace_if_needed, DEMO_USER_EMAIL, DEMO_USER_PASSWORD},
    outbound::{process_due_deliveries, EmailFuture, EmailMessage, EmailResponse, EmailTransport},
    rate_limit::{AuthRateLimiters, IntakeRateLimiter},
    run_migrations, AppState,
};
use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

struct MockEmailTransport {
    sent: Mutex<Vec<EmailMessage>>,
}

impl MockEmailTransport {
    fn new() -> Self {
        Self {
            sent: Mutex::new(Vec::new()),
        }
    }

    fn captured(&self) -> Vec<EmailMessage> {
        self.sent.lock().unwrap().clone()
    }
}

impl EmailTransport for MockEmailTransport {
    fn send<'a>(&'a self, msg: EmailMessage) -> EmailFuture<'a> {
        self.sent.lock().unwrap().push(msg);
        Box::pin(async { EmailResponse::ok() })
    }
}

async fn setup_db() -> sqlx::PgPool {
    let database_url = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    });
    let pool = connect_db(&database_url)
        .await
        .expect("connect to test postgres");
    run_migrations(&pool).await.expect("run migrations");
    pool
}

fn build_state(pool: sqlx::PgPool) -> AppState {
    AppState::new(
        pool,
        "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
    )
}

fn extract_cookie_pair(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|raw| raw.split(';').next().map(str::to_string))
}

async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Option<String>, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    let req = if let Some(json_body) = body {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json_body.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };

    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let set_cookie = extract_cookie_pair(resp.headers());
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, set_cookie, parsed)
}

#[tokio::test]
async fn change_password_validates_revokes_other_sessions_and_blocks_demo() {
    let pool = setup_db().await;
    let unique = Uuid::new_v4().simple().to_string();
    let email = format!("pw-change+{unique}@example.com");

    let app = build_router(build_state(pool.clone()));

    // Register (session 1)
    let (s1, c1, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": email,
            "password": "initial-password-1",
            "display_name": "Pw User"
        })),
    )
    .await;
    assert_eq!(s1, StatusCode::CREATED);
    let c1 = c1.unwrap();

    // Login (session 2)
    let (s2, c2, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({
            "email": email,
            "password": "initial-password-1"
        })),
    )
    .await;
    assert_eq!(s2, StatusCode::OK);
    let c2 = c2.unwrap();

    // Wrong current password -> 401
    let (bad_cur, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/change-password",
        Some(&c1),
        Some(json!({
            "current_password": "wrong-password",
            "new_password": "brand-new-password-2"
        })),
    )
    .await;
    assert_eq!(bad_cur, StatusCode::UNAUTHORIZED);

    // Same password -> 400
    let (same_pw, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/change-password",
        Some(&c1),
        Some(json!({
            "current_password": "initial-password-1",
            "new_password": "initial-password-1"
        })),
    )
    .await;
    assert_eq!(same_pw, StatusCode::BAD_REQUEST);

    // Valid change revoking other sessions (default true)
    let (ok_pw, _, body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/change-password",
        Some(&c1),
        Some(json!({
            "current_password": "initial-password-1",
            "new_password": "brand-new-password-2"
        })),
    )
    .await;
    assert_eq!(ok_pw, StatusCode::OK);
    assert_eq!(body["status"], "password_changed");
    assert_eq!(body["revoked_sessions"], 1);

    // Session 1 stays valid, session 2 is revoked
    let (c1_me, _, _) = send_json(&app, Method::GET, "/api/v1/auth/me", Some(&c1), None).await;
    assert_eq!(c1_me, StatusCode::OK);
    let (c2_me, _, _) = send_json(&app, Method::GET, "/api/v1/auth/me", Some(&c2), None).await;
    assert_eq!(c2_me, StatusCode::UNAUTHORIZED);

    // Old password fails, new password succeeds
    let (old_login, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "email": email, "password": "initial-password-1" })),
    )
    .await;
    assert_eq!(old_login, StatusCode::UNAUTHORIZED);

    let (new_login, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({ "email": email, "password": "brand-new-password-2" })),
    )
    .await;
    assert_eq!(new_login, StatusCode::OK);

    // Demo account cannot change password when SEED_DEMO_DATA=true
    seed_demo_workspace_if_needed(&pool).await.unwrap();
    let demo_app = build_router(build_state(pool).with_seed_demo_data(true));
    let (demo_login, demo_cookie, _) = send_json(
        &demo_app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({
            "email": DEMO_USER_EMAIL,
            "password": DEMO_USER_PASSWORD
        })),
    )
    .await;
    assert_eq!(demo_login, StatusCode::OK);
    let demo_cookie = demo_cookie.unwrap();

    let (demo_change, _, _) = send_json(
        &demo_app,
        Method::POST,
        "/api/v1/auth/change-password",
        Some(&demo_cookie),
        Some(json!({
            "current_password": DEMO_USER_PASSWORD,
            "new_password": "cannot-change-demo-pw"
        })),
    )
    .await;
    assert_eq!(demo_change, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn smtp_forgot_and_reset_password_flow_wipes_payload_and_invalidates_sessions() {
    let pool = setup_db().await;
    let unique = Uuid::new_v4().simple().to_string();
    let email = format!("smtp-reset+{unique}@example.com");

    let mailer = Arc::new(MockEmailTransport::new());
    let limiters = AuthRateLimiters {
        forgot_password_ip: IntakeRateLimiter::new(3, Duration::from_secs(900)),
        forgot_password_email: IntakeRateLimiter::new(3, Duration::from_secs(900)),
        reset_password_ip: IntakeRateLimiter::new(3, Duration::from_secs(900)),
        ..Default::default()
    };
    let state = build_state(pool.clone())
        .with_public_base_url("https://ashlar.studio.example")
        .with_email_transport(mailer.clone())
        .with_auth_rate_limiters(limiters);
    let app = build_router(state.clone());

    // Register user (active session)
    let (reg_st, session_cookie, reg_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": email,
            "password": "original-password-1",
            "display_name": "Reset Target"
        })),
    )
    .await;
    assert_eq!(reg_st, StatusCode::CREATED);
    let session_cookie = session_cookie.unwrap();
    let user_id: Uuid = reg_body["user"]["id"].as_str().unwrap().parse().unwrap();

    // Non-existent email returns identical 200 accepted (zero enumeration)
    let (unknown_st, _, unknown_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/forgot-password",
        None,
        Some(json!({ "email": format!("missing+{unique}@example.com") })),
    )
    .await;
    assert_eq!(unknown_st, StatusCode::OK);
    assert_eq!(unknown_body["status"], "accepted");
    assert_eq!(unknown_body["smtp_configured"], true);

    // Existing email returns 200 accepted and enqueues encrypted SMTP reset email
    let (known_st, _, known_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/forgot-password",
        None,
        Some(json!({ "email": email })),
    )
    .await;
    assert_eq!(known_st, StatusCode::OK);
    assert_eq!(known_body["status"], "accepted");
    assert_eq!(known_body["smtp_configured"], true);

    // Process due outbox deliveries
    process_due_deliveries(&state).await.unwrap();

    let sent = mailer.captured();
    let reset_email = sent
        .iter()
        .find(|m| m.to == email)
        .expect("password reset email must be sent");
    assert!(
        reset_email
            .text_body
            .contains("https://ashlar.studio.example/?reset="),
        "expected reset URL in email body: {}",
        reset_email.text_body
    );

    // Extract plaintext token from email
    let marker = "https://ashlar.studio.example/?reset=";
    let start = reset_email.text_body.find(marker).unwrap() + marker.len();
    let token: String = reset_email.text_body[start..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    assert_eq!(token.len(), 64);

    // Verify encrypted payload was wiped to NULL in outbound_deliveries
    let remaining_encrypted: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM outbound_deliveries
        WHERE event_type = 'auth.password_reset'
          AND status = 'delivered'
          AND payload_encrypted IS NOT NULL
        "#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(remaining_encrypted, 0);

    // Verify plaintext token is NOT stored in password_reset_tokens
    let stored_hash: String = sqlx::query_scalar(
        "SELECT token_hash FROM password_reset_tokens WHERE user_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_ne!(stored_hash, token);
    assert_eq!(stored_hash, hash_password_reset_token(&token));

    // Complete reset with token
    let (reset_st, _, reset_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/reset-password",
        None,
        Some(json!({
            "token": token,
            "new_password": "reset-password-2026"
        })),
    )
    .await;
    assert_eq!(reset_st, StatusCode::OK);
    assert_eq!(reset_body["status"], "password_reset");

    // Prior session is invalidated
    let (me_after, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&session_cookie),
        None,
    )
    .await;
    assert_eq!(me_after, StatusCode::UNAUTHORIZED);

    // Reusing the same token fails with 400
    let (reuse_st, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/reset-password",
        None,
        Some(json!({
            "token": token,
            "new_password": "another-password-2026"
        })),
    )
    .await;
    assert_eq!(reuse_st, StatusCode::BAD_REQUEST);

    // New password works for login
    let (login_st, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({
            "email": email,
            "password": "reset-password-2026"
        })),
    )
    .await;
    assert_eq!(login_st, StatusCode::OK);

    // Rate limit enforcement on forgot-password (3rd allowed, 4th -> 429)
    let (fp3, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/forgot-password",
        None,
        Some(json!({ "email": format!("rl3+{unique}@example.com") })),
    )
    .await;
    assert_eq!(fp3, StatusCode::OK);
    let (fp4, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/forgot-password",
        None,
        Some(json!({ "email": format!("rl4+{unique}@example.com") })),
    )
    .await;
    assert_eq!(fp4, StatusCode::TOO_MANY_REQUESTS);

    // Rate limit enforcement on reset-password (already did 2 attempts above; 3rd -> 400, 4th -> 429)
    let (rp3, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/reset-password",
        None,
        Some(json!({ "token": "bad-token-3", "new_password": "valid-password-123" })),
    )
    .await;
    assert_eq!(rp3, StatusCode::BAD_REQUEST);
    let (rp4, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/reset-password",
        None,
        Some(json!({ "token": "bad-token-4", "new_password": "valid-password-123" })),
    )
    .await;
    assert_eq!(rp4, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn owner_assisted_reset_link_enforces_rbac_hierarchy_and_single_active_token() {
    let pool = setup_db().await;
    let unique = Uuid::new_v4().simple().to_string();
    let app = build_router(build_state(pool.clone()));

    let owner_email = format!("owner-rst+{unique}@example.com");
    let admin_email = format!("admin-rst+{unique}@example.com");
    let member_email = format!("member-rst+{unique}@example.com");

    // 1. Register Owner
    let (st_owner, owner_cookie, owner_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": owner_email,
            "password": "owner-password-1",
            "display_name": "Studio Owner"
        })),
    )
    .await;
    assert_eq!(st_owner, StatusCode::CREATED);
    let owner_cookie = owner_cookie.unwrap();
    let owner_id = owner_body["user"]["id"].as_str().unwrap().to_string();

    // 2. Invite & accept Admin
    let (inv_a_st, _, inv_a_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({ "email": admin_email, "role": "admin" })),
    )
    .await;
    assert_eq!(inv_a_st, StatusCode::CREATED);
    let admin_inv_token = inv_a_body["plaintext_token"].as_str().unwrap();

    let (acc_a_st, admin_cookie, acc_a_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": admin_inv_token,
            "display_name": "Studio Admin",
            "password": "admin-password-1"
        })),
    )
    .await;
    assert_eq!(acc_a_st, StatusCode::CREATED);
    let admin_cookie = admin_cookie.unwrap();
    let admin_id = acc_a_body["user"]["id"].as_str().unwrap().to_string();

    // 3. Invite & accept Member
    let (inv_m_st, _, inv_m_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({ "email": member_email, "role": "member" })),
    )
    .await;
    assert_eq!(inv_m_st, StatusCode::CREATED);
    let member_inv_token = inv_m_body["plaintext_token"].as_str().unwrap();

    let (acc_m_st, member_cookie, acc_m_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": member_inv_token,
            "display_name": "Studio Member",
            "password": "member-password-1"
        })),
    )
    .await;
    assert_eq!(acc_m_st, StatusCode::CREATED);
    let member_cookie = member_cookie.unwrap();
    let member_id = acc_m_body["user"]["id"].as_str().unwrap().to_string();

    // Member cannot generate reset links -> 403
    let (m_forbid, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/org/members/{admin_id}/password-reset-link"),
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(m_forbid, StatusCode::FORBIDDEN);

    // Admin cannot generate reset link for Owner -> 403
    let (a_forbid_owner, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/org/members/{owner_id}/password-reset-link"),
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(a_forbid_owner, StatusCode::FORBIDDEN);

    // Owner cannot generate reset link for self -> 400
    let (self_bad, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/org/members/{owner_id}/password-reset-link"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(self_bad, StatusCode::BAD_REQUEST);

    // Admin CAN generate reset link for Member -> 201
    let (link1_st, _, link1_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/org/members/{member_id}/password-reset-link"),
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(link1_st, StatusCode::CREATED);
    let path1 = link1_body["reset_path"].as_str().unwrap();
    let token1 = path1.strip_prefix("/?reset=").unwrap().to_string();

    // Owner generating a second reset link for Member revokes the first unused token
    let (link2_st, _, link2_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/org/members/{member_id}/password-reset-link"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(link2_st, StatusCode::CREATED);
    let path2 = link2_body["reset_path"].as_str().unwrap();
    let token2 = path2.strip_prefix("/?reset=").unwrap().to_string();
    assert_ne!(token1, token2);

    // Token 1 is now invalid -> 400
    let (t1_fail, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/reset-password",
        None,
        Some(json!({ "token": token1, "new_password": "new-member-pass-1" })),
    )
    .await;
    assert_eq!(t1_fail, StatusCode::BAD_REQUEST);

    // Token 2 succeeds and invalidates Member's existing session
    let (t2_ok, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/reset-password",
        None,
        Some(json!({ "token": token2, "new_password": "new-member-pass-2" })),
    )
    .await;
    assert_eq!(t2_ok, StatusCode::OK);

    let (m_me, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(m_me, StatusCode::UNAUTHORIZED);

    // Owner CAN generate reset link for Admin -> 201
    let (owner_for_admin, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/org/members/{admin_id}/password-reset-link"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(owner_for_admin, StatusCode::CREATED);

    // Verify no plaintext reset token leaked into organization_events
    let org_id: Uuid = owner_body["organization"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let leaked_events: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM organization_events WHERE organization_id = $1 AND payload::text LIKE $2",
    )
    .bind(org_id)
    .bind(format!("%{token2}%"))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(leaked_events, 0);
}

#[tokio::test]
async fn multi_org_reset_link_is_blocked_and_change_password_revokes_pending_reset_tokens() {
    let pool = setup_db().await;
    let app = build_router(build_state(pool));
    let u = Uuid::new_v4().simple().to_string();

    // 1. Cross-tenant account takeover guard: Alice owns Org A and accepts an invite into Org B.
    let alice_email = format!("multi-org-alice+{u}@example.com");
    let (s_a, c_a, b_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": alice_email,
            "password": "alice-password-123",
            "display_name": "Alice Owner",
            "organization_name": format!("Org A {u}")
        })),
    )
    .await;
    assert_eq!(s_a, StatusCode::CREATED);
    let alice_cookie = c_a.unwrap();
    let alice_id = b_a["user"]["id"].as_str().unwrap().to_string();

    let (s_b, c_b, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("multi-org-b-owner+{u}@example.com"),
            "password": "orgb-password-123",
            "display_name": "Org B Owner",
            "organization_name": format!("Org B {u}")
        })),
    )
    .await;
    assert_eq!(s_b, StatusCode::CREATED);
    let org_b_owner_cookie = c_b.unwrap();

    // Org B invites Alice (who already has an account)
    let (inv_st, _, inv_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&org_b_owner_cookie),
        Some(json!({ "email": alice_email, "role": "member" })),
    )
    .await;
    assert_eq!(inv_st, StatusCode::CREATED);
    let invite_token = inv_body["plaintext_token"].as_str().unwrap();

    let (acc_st, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        Some(&alice_cookie),
        Some(json!({ "token": invite_token })),
    )
    .await;
    assert_eq!(acc_st, StatusCode::OK);

    // Org B owner MUST be blocked (403 Forbidden) from generating a password reset link for multi-org Alice.
    let (takeover_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/org/members/{alice_id}/password-reset-link"),
        Some(&org_b_owner_cookie),
        None,
    )
    .await;
    assert_eq!(takeover_st, StatusCode::FORBIDDEN);

    // 2. Changing password invalidates any outstanding unused password_reset_tokens for that user.
    let (s_own, c_own, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("chg-revoke-owner+{u}@example.com"),
            "password": "owner-password-123",
            "display_name": "Revoke Owner",
            "organization_name": format!("Revoke Org {u}")
        })),
    )
    .await;
    assert_eq!(s_own, StatusCode::CREATED);
    let owner_cookie = c_own.unwrap();

    let (m_inv_st, _, m_inv) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({
            "email": format!("chg-revoke-member+{u}@example.com"),
            "role": "member"
        })),
    )
    .await;
    assert_eq!(m_inv_st, StatusCode::CREATED);
    let m_inv_token = m_inv["plaintext_token"].as_str().unwrap();

    let (m_acc_st, m_cookie_opt, m_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": m_inv_token,
            "display_name": "Revoke Member",
            "password": "member-password-123"
        })),
    )
    .await;
    assert_eq!(m_acc_st, StatusCode::CREATED);
    let member_cookie = m_cookie_opt.unwrap();
    let member_id = m_body["user"]["id"].as_str().unwrap().to_string();

    let (link_st, _, link_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/org/members/{member_id}/password-reset-link"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(link_st, StatusCode::CREATED);
    let pending_reset_token = link_body["reset_path"]
        .as_str()
        .unwrap()
        .strip_prefix("/?reset=")
        .unwrap()
        .to_string();

    // Member changes password via Account & Security -> revokes pending reset token.
    let (chg_st, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/change-password",
        Some(&member_cookie),
        Some(json!({
            "current_password": "member-password-123",
            "new_password": "member-new-password-456"
        })),
    )
    .await;
    assert_eq!(chg_st, StatusCode::OK);

    // Attempting to redeem the previously issued reset token must fail (400 Bad Request).
    let (redeem_st, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/reset-password",
        None,
        Some(json!({
            "token": pending_reset_token,
            "new_password": "attacker-override-pass"
        })),
    )
    .await;
    assert_eq!(redeem_st, StatusCode::BAD_REQUEST);
}
