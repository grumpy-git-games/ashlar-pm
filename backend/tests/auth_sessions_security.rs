use std::time::Duration;

use ashlar_pm::{
    auth::prune_expired_auth_records,
    build_router, connect_db,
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

fn extract_raw_set_cookie(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .next()
        .map(str::to_string)
}

fn cookie_pair(raw_set_cookie: &str) -> String {
    raw_set_cookie
        .split(';')
        .next()
        .unwrap_or_default()
        .to_string()
}

async fn send_req(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    extra_headers: &[(&str, &str)],
    body: Option<Value>,
) -> (StatusCode, Option<String>, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    for (k, v) in extra_headers {
        builder = builder.header(*k, *v);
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
    let set_cookie = extract_raw_set_cookie(resp.headers());
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, set_cookie, parsed)
}

#[tokio::test]
async fn secure_cookie_flag_tracks_cookie_secure_setting() {
    let pool = setup_db().await;
    let unique = Uuid::new_v4().simple().to_string();
    let email = format!("secure+{unique}@example.com");

    // Secure=true router
    let secure_app = build_router(build_state(pool.clone()).with_cookie_secure(true));
    let (status, raw_cookie, _) = send_req(
        &secure_app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        &[],
        Some(json!({
            "email": email,
            "password": "strong-password-123",
            "display_name": "Secure User"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let raw_cookie = raw_cookie.expect("register must set cookie");
    assert!(
        raw_cookie.contains("HttpOnly")
            && raw_cookie.contains("SameSite=Lax")
            && raw_cookie.contains("; Secure"),
        "expected Secure flag on cookie: {raw_cookie}"
    );
    let pair = cookie_pair(&raw_cookie);

    let (logout_status, clear_cookie, _) = send_req(
        &secure_app,
        Method::POST,
        "/api/v1/auth/logout",
        Some(&pair),
        &[],
        None,
    )
    .await;
    assert_eq!(logout_status, StatusCode::NO_CONTENT);
    let clear_cookie = clear_cookie.expect("logout must clear cookie");
    assert!(
        clear_cookie.contains("; Secure") && clear_cookie.contains("Max-Age=0"),
        "expected Secure flag on clear cookie: {clear_cookie}"
    );

    // Secure=false router (local HTTP dev)
    let insecure_app = build_router(build_state(pool).with_cookie_secure(false));
    let (login_status, login_cookie, _) = send_req(
        &insecure_app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        &[],
        Some(json!({
            "email": email,
            "password": "strong-password-123"
        })),
    )
    .await;
    assert_eq!(login_status, StatusCode::OK);
    let login_cookie = login_cookie.expect("login must set cookie");
    assert!(
        login_cookie.contains("HttpOnly") && !login_cookie.contains("; Secure"),
        "expected no Secure flag when cookie_secure=false: {login_cookie}"
    );
}

#[tokio::test]
async fn login_and_register_rate_limiting_with_trusted_proxy_controls() {
    let pool = setup_db().await;
    let unique = Uuid::new_v4().simple().to_string();

    // 1. Register IP rate limit with trust_proxy_headers=false (ignores spoofed X-Forwarded-For)
    let limiters = AuthRateLimiters {
        register_ip: IntakeRateLimiter::new(2, Duration::from_secs(300)),
        login_ip: IntakeRateLimiter::new(3, Duration::from_secs(300)),
        login_email: IntakeRateLimiter::new(2, Duration::from_secs(300)),
        ..Default::default()
    };

    let untrusted_app = build_router(
        build_state(pool.clone())
            .with_auth_rate_limiters(limiters)
            .with_trust_proxy_headers(false),
    );

    let email_a = format!("rl-a+{unique}@example.com");
    let email_b = format!("rl-b+{unique}@example.com");
    let email_c = format!("rl-c+{unique}@example.com");

    let (s1, _, _) = send_req(
        &untrusted_app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        &[("x-forwarded-for", "203.0.113.10")],
        Some(json!({
            "email": email_a,
            "password": "password-1234",
            "display_name": "User A"
        })),
    )
    .await;
    assert_eq!(s1, StatusCode::CREATED);

    let (s2, _, _) = send_req(
        &untrusted_app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        &[("x-forwarded-for", "203.0.113.11")],
        Some(json!({
            "email": email_b,
            "password": "password-1234",
            "display_name": "User B"
        })),
    )
    .await;
    assert_eq!(s2, StatusCode::CREATED);

    // Third attempt from a spoofed XFF still hits "local" IP bucket -> 429
    let (s3, _, _) = send_req(
        &untrusted_app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        &[("x-forwarded-for", "203.0.113.12")],
        Some(json!({
            "email": email_c,
            "password": "password-1234",
            "display_name": "User C"
        })),
    )
    .await;
    assert_eq!(s3, StatusCode::TOO_MANY_REQUESTS);

    // 2. Login per-email rate limit with trust_proxy_headers=true across distinct IPs
    let proxy_limiters = AuthRateLimiters {
        login_ip: IntakeRateLimiter::new(10, Duration::from_secs(300)),
        login_email: IntakeRateLimiter::new(2, Duration::from_secs(300)),
        ..Default::default()
    };
    let proxy_app = build_router(
        build_state(pool)
            .with_auth_rate_limiters(proxy_limiters)
            .with_trust_proxy_headers(true),
    );

    for (idx, ip) in ["198.51.100.1", "198.51.100.2"].iter().enumerate() {
        let (st, _, _) = send_req(
            &proxy_app,
            Method::POST,
            "/api/v1/auth/login",
            None,
            &[("x-forwarded-for", ip)],
            Some(json!({
                "email": email_a,
                "password": "wrong-password"
            })),
        )
        .await;
        assert_eq!(
            st,
            StatusCode::UNAUTHORIZED,
            "attempt {idx} should fail with 401"
        );
    }

    // Third attempt for same email from a third IP -> 429 (email bucket exhausted)
    let (st_blocked, _, _) = send_req(
        &proxy_app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        &[("x-forwarded-for", "198.51.100.3")],
        Some(json!({
            "email": email_a.to_uppercase(),
            "password": "password-1234"
        })),
    )
    .await;
    assert_eq!(st_blocked, StatusCode::TOO_MANY_REQUESTS);

    // Different email from same IP still succeeds
    let (st_other, _, _) = send_req(
        &proxy_app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        &[("x-forwarded-for", "198.51.100.3")],
        Some(json!({
            "email": email_b,
            "password": "password-1234"
        })),
    )
    .await;
    assert_eq!(st_other, StatusCode::OK);
}

#[tokio::test]
async fn profile_edit_and_active_session_management_isolation() {
    let pool = setup_db().await;
    let app = build_router(build_state(pool.clone()).with_trust_proxy_headers(true));
    let unique = Uuid::new_v4().simple().to_string();

    let alice_email = format!("alice-sess+{unique}@example.com");
    let bob_email = format!("bob-sess+{unique}@example.com");

    // Register Alice (session 1)
    let (s1, raw_c1, _) = send_req(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        &[
            ("user-agent", "AshlarDesktop/1.0 (Linux)"),
            ("x-forwarded-for", "198.51.100.10"),
        ],
        Some(json!({
            "email": alice_email,
            "password": "alice-password-123",
            "display_name": "Alice Original"
        })),
    )
    .await;
    assert_eq!(s1, StatusCode::CREATED);
    let c1 = cookie_pair(&raw_c1.unwrap());

    // Edit Alice profile
    let (bad_prof, _, _) = send_req(
        &app,
        Method::PATCH,
        "/api/v1/auth/profile",
        Some(&c1),
        &[],
        Some(json!({ "display_name": "   " })),
    )
    .await;
    assert_eq!(bad_prof, StatusCode::BAD_REQUEST);

    let (ok_prof, _, prof_body) = send_req(
        &app,
        Method::PATCH,
        "/api/v1/auth/profile",
        Some(&c1),
        &[],
        Some(json!({ "display_name": "  Alice Updated  " })),
    )
    .await;
    assert_eq!(ok_prof, StatusCode::OK);
    assert_eq!(prof_body["display_name"], "Alice Updated");

    let (me_status, _, me_body) =
        send_req(&app, Method::GET, "/api/v1/auth/me", Some(&c1), &[], None).await;
    assert_eq!(me_status, StatusCode::OK);
    assert_eq!(me_body["user"]["display_name"], "Alice Updated");

    // Login Alice on 2 more devices (sessions 2 & 3)
    let (s2, raw_c2, _) = send_req(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        &[
            ("user-agent", "Mozilla/5.0 Phone"),
            ("x-forwarded-for", "198.51.100.20"),
        ],
        Some(json!({
            "email": alice_email,
            "password": "alice-password-123"
        })),
    )
    .await;
    assert_eq!(s2, StatusCode::OK);
    let c2 = cookie_pair(&raw_c2.unwrap());

    let (s3, raw_c3, _) = send_req(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        &[
            ("user-agent", "Mozilla/5.0 Tablet"),
            ("x-forwarded-for", "198.51.100.30"),
        ],
        Some(json!({
            "email": alice_email,
            "password": "alice-password-123"
        })),
    )
    .await;
    assert_eq!(s3, StatusCode::OK);
    let c3 = cookie_pair(&raw_c3.unwrap());

    // Register Bob to verify cross-user session revocation isolation
    let (sb, raw_cb, _) = send_req(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        &[],
        Some(json!({
            "email": bob_email,
            "password": "bob-password-123",
            "display_name": "Bob"
        })),
    )
    .await;
    assert_eq!(sb, StatusCode::CREATED);
    let cb = cookie_pair(&raw_cb.unwrap());

    // List Alice sessions from session 1
    let (list_status, _, sessions) = send_req(
        &app,
        Method::GET,
        "/api/v1/auth/sessions",
        Some(&c1),
        &[],
        None,
    )
    .await;
    assert_eq!(list_status, StatusCode::OK);
    let list = sessions.as_array().expect("sessions array");
    assert_eq!(list.len(), 3);
    assert_eq!(
        list.iter()
            .filter(|s| s["is_current"].as_bool() == Some(true))
            .count(),
        1
    );
    for s in list {
        assert!(
            s.get("token_hash").is_none(),
            "token_hash must NEVER be exposed"
        );
        assert!(s["id"].as_str().is_some());
    }

    let phone_session_id = list
        .iter()
        .find(|s| s["user_agent"].as_str() == Some("Mozilla/5.0 Phone"))
        .expect("phone session listed")["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Bob cannot delete Alice's session -> 404
    let (bob_del, _, _) = send_req(
        &app,
        Method::DELETE,
        &format!("/api/v1/auth/sessions/{phone_session_id}"),
        Some(&cb),
        &[],
        None,
    )
    .await;
    assert_eq!(bob_del, StatusCode::NOT_FOUND);

    // Alice deletes her phone session (c2) -> 204
    let (del_status, _, _) = send_req(
        &app,
        Method::DELETE,
        &format!("/api/v1/auth/sessions/{phone_session_id}"),
        Some(&c1),
        &[],
        None,
    )
    .await;
    assert_eq!(del_status, StatusCode::NO_CONTENT);

    // c2 is now unauthorized
    let (c2_me, _, _) = send_req(&app, Method::GET, "/api/v1/auth/me", Some(&c2), &[], None).await;
    assert_eq!(c2_me, StatusCode::UNAUTHORIZED);

    // Alice revokes all other sessions (should revoke c3, keeping c1)
    let (rev_status, _, rev_body) = send_req(
        &app,
        Method::POST,
        "/api/v1/auth/sessions/revoke-others",
        Some(&c1),
        &[],
        None,
    )
    .await;
    assert_eq!(rev_status, StatusCode::OK);
    assert_eq!(rev_body["revoked_count"], 1);

    // c3 is now unauthorized, c1 still works
    let (c3_me, _, _) = send_req(&app, Method::GET, "/api/v1/auth/me", Some(&c3), &[], None).await;
    assert_eq!(c3_me, StatusCode::UNAUTHORIZED);
    let (c1_me, _, _) = send_req(&app, Method::GET, "/api/v1/auth/me", Some(&c1), &[], None).await;
    assert_eq!(c1_me, StatusCode::OK);

    // Verify expired session pruning works
    let alice_user_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(&alice_email)
        .fetch_one(&pool)
        .await
        .unwrap();
    let alice_org_id: Uuid =
        sqlx::query_scalar("SELECT organization_id FROM organization_members WHERE user_id = $1")
            .bind(alice_user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let expired_hash = format!("expired-test-{}", Uuid::new_v4().simple());
    sqlx::query(
        r#"
        INSERT INTO sessions (token_hash, user_id, active_organization_id, expires_at)
        VALUES ($1, $2, $3, now() - interval '1 hour')
        "#,
    )
    .bind(&expired_hash)
    .bind(alice_user_id)
    .bind(alice_org_id)
    .execute(&pool)
    .await
    .unwrap();

    let (sessions_pruned, _) = prune_expired_auth_records(&pool).await.unwrap();
    assert!(sessions_pruned >= 1);
    let still_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sessions WHERE token_hash = $1)")
            .bind(&expired_hash)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!still_exists);
}
