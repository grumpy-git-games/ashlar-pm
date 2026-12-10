use std::{net::SocketAddr, time::Duration};

use ashlar_pm::{
    build_router, connect_db, rate_limit::IntakeRateLimiter, routes::intake::hash_intake_token,
    run_migrations, AppState,
};
use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Method, Request, StatusCode},
    Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

async fn setup_app_with_limiter(
    limiter: IntakeRateLimiter,
    trust_proxy_headers: bool,
) -> (Router, sqlx::PgPool) {
    let database_url = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    });
    let pool = connect_db(&database_url)
        .await
        .expect("connect to test postgres");
    run_migrations(&pool).await.expect("run migrations");

    let app = build_router(
        AppState::new(
            pool.clone(),
            "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
        )
        .with_intake_rate_limiter(limiter)
        .with_trust_proxy_headers(trust_proxy_headers),
    );
    (app, pool)
}

fn extract_cookie(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|raw| raw.split(';').next().map(str::to_string))
}

async fn send_req(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    bearer: Option<&str>,
    extra_headers: &[(&str, &str)],
    body: Option<Value>,
) -> (StatusCode, Option<String>, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    if let Some(tok) = bearer {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {tok}"));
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
    let set_cookie = extract_cookie(resp.headers());
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, set_cookie, parsed)
}

async fn register_tenant(app: &Router, label: &str) -> (String, String) {
    let unique = Uuid::new_v4().simple().to_string();
    let (status, cookie, body) = send_req(
        app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        None,
        &[],
        Some(json!({
            "email": format!("{label}+{unique}@example.com"),
            "password": "secure-test-password",
            "display_name": label,
            "organization_name": format!("{label} Org {unique}")
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    (
        cookie.unwrap(),
        body["default_board_id"].as_str().unwrap().to_string(),
    )
}

#[tokio::test]
async fn intake_tokens_validation_revocation_and_tenant_isolation() {
    let (app, pool) = setup_app_with_limiter(IntakeRateLimiter::default(), false).await;
    let (cookie_a, board_a) = register_tenant(&app, "intake_a").await;
    let (cookie_b, board_b) = register_tenant(&app, "intake_b").await;

    // 1. Create intake token on Org A's board
    let (create_st, _, created) = send_req(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_a}/intake-tokens"),
        Some(&cookie_a),
        None,
        &[],
        Some(json!({ "label": "In-Game Bug Reporter" })),
    )
    .await;
    assert_eq!(create_st, StatusCode::CREATED);
    let token_id = created["token"]["id"].as_str().unwrap().to_string();
    let plaintext = created["plaintext_token"].as_str().unwrap().to_string();
    assert!(plaintext.starts_with("ash_intake_"));
    assert_eq!(created["token"]["is_active"], true);

    // Verify DB stores SHA-256 hash, never plaintext
    let stored_hash: String =
        sqlx::query_scalar("SELECT token_hash FROM board_intake_tokens WHERE id = $1")
            .bind(Uuid::parse_str(&token_id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_ne!(stored_hash, plaintext);
    assert_eq!(stored_hash, hash_intake_token(&plaintext));

    // Listing tokens never leaks plaintext_token or token_hash
    let (list_st, _, listed) = send_req(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_a}/intake-tokens"),
        Some(&cookie_a),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(list_st, StatusCode::OK);
    let arr = listed.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert!(arr[0].get("plaintext_token").is_none());
    assert!(arr[0].get("token_hash").is_none());

    // 2. Missing or invalid bearer token returns 401
    let (no_auth, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v1/intake",
        None,
        None,
        &[],
        Some(json!({ "summary": "Missing token" })),
    )
    .await;
    assert_eq!(no_auth, StatusCode::UNAUTHORIZED);

    let (bad_auth, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v1/intake",
        None,
        Some("ash_intake_invalid"),
        &[],
        Some(json!({ "summary": "Wrong token" })),
    )
    .await;
    assert_eq!(bad_auth, StatusCode::UNAUTHORIZED);

    // 3. Payload length bounds enforced
    let (too_long_summary, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v1/intake",
        None,
        Some(&plaintext),
        &[],
        Some(json!({ "summary": "a".repeat(201) })),
    )
    .await;
    assert_eq!(too_long_summary, StatusCode::BAD_REQUEST);

    let (too_long_details, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v1/intake",
        None,
        Some(&plaintext),
        &[],
        Some(json!({ "summary": "Valid", "details": "d".repeat(4001) })),
    )
    .await;
    assert_eq!(too_long_details, StatusCode::BAD_REQUEST);

    let (too_long_source, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v1/intake",
        None,
        Some(&plaintext),
        &[],
        Some(json!({ "summary": "Valid", "source": "s".repeat(51) })),
    )
    .await;
    assert_eq!(too_long_source, StatusCode::BAD_REQUEST);

    // 4. Valid external intake inserts untriaged feedback into Org A's board ONLY
    let (ok_st, _, intake_resp) = send_req(
        &app,
        Method::POST,
        "/api/v1/intake",
        None,
        Some(&plaintext),
        &[],
        Some(json!({
            "summary": "Softlock after defeating orchard boss",
            "details": "Door stayed locked after cutscene",
            "source": "playtest",
            "reporter_label": "player_42"
        })),
    )
    .await;
    assert_eq!(ok_st, StatusCode::CREATED);
    assert_eq!(intake_resp["status"], "untriaged");

    let (_, _, org_a_feedback) = send_req(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_a}/feedback?status=untriaged"),
        Some(&cookie_a),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(org_a_feedback.as_array().unwrap().len(), 1);
    assert_eq!(
        org_a_feedback[0]["summary"],
        "Softlock after defeating orchard boss"
    );

    let (_, _, org_b_feedback) = send_req(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_b}/feedback?status=untriaged"),
        Some(&cookie_b),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(org_b_feedback.as_array().unwrap().len(), 0);

    // 5. Cross-tenant token management blocked
    let (cross_list, _, _) = send_req(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_a}/intake-tokens"),
        Some(&cookie_b),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(cross_list, StatusCode::NOT_FOUND);

    let (cross_revoke, _, _) = send_req(
        &app,
        Method::DELETE,
        &format!("/api/v1/intake-tokens/{token_id}"),
        Some(&cookie_b),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(cross_revoke, StatusCode::NOT_FOUND);

    // 6. Revoking token disables further intake calls
    let (revoke_st, _, _) = send_req(
        &app,
        Method::DELETE,
        &format!("/api/v1/intake-tokens/{token_id}"),
        Some(&cookie_a),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(revoke_st, StatusCode::NO_CONTENT);

    let (after_revoke, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v1/intake",
        None,
        Some(&plaintext),
        &[],
        Some(json!({ "summary": "Should be rejected" })),
    )
    .await;
    assert_eq!(after_revoke, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn intake_enforces_per_ip_and_token_rate_limit() {
    let (app, _) =
        setup_app_with_limiter(IntakeRateLimiter::new(2, Duration::from_secs(60)), true).await;
    let (cookie, board_id) = register_tenant(&app, "ratelimit").await;

    let (_, _, created) = send_req(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/intake-tokens"),
        Some(&cookie),
        None,
        &[],
        Some(json!({ "label": "Rate Limit Token" })),
    )
    .await;
    let plaintext = created["plaintext_token"].as_str().unwrap().to_string();

    for i in 0..2 {
        let (st, _, _) = send_req(
            &app,
            Method::POST,
            "/api/v1/intake",
            None,
            Some(&plaintext),
            &[("x-forwarded-for", "203.0.113.10")],
            Some(json!({ "summary": format!("Report #{i}") })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }

    // 3rd request from same IP -> 429
    let (limited_ip, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v1/intake",
        None,
        Some(&plaintext),
        &[("x-forwarded-for", "203.0.113.10")],
        Some(json!({ "summary": "Too many from IP" })),
    )
    .await;
    assert_eq!(limited_ip, StatusCode::TOO_MANY_REQUESTS);

    // 3rd request from different IP but SAME token -> also 429 (per-token bucket exceeded)
    let (limited_token, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v1/intake",
        None,
        Some(&plaintext),
        &[("x-forwarded-for", "198.51.100.42")],
        Some(json!({ "summary": "Too many for token" })),
    )
    .await;
    assert_eq!(limited_token, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn intake_ignores_spoofed_forwarded_headers_when_proxy_untrusted() {
    let (app, _) =
        setup_app_with_limiter(IntakeRateLimiter::new(2, Duration::from_secs(60)), false).await;
    let (cookie, board_id) = register_tenant(&app, "spoofguard").await;

    let (_, _, created) = send_req(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/intake-tokens"),
        Some(&cookie),
        None,
        &[],
        Some(json!({ "label": "Spoof Guard Token" })),
    )
    .await;
    let plaintext = created["plaintext_token"].as_str().unwrap().to_string();
    let peer: SocketAddr = "198.51.100.77:54321".parse().unwrap();

    for spoofed_ip in ["203.0.113.1", "203.0.113.2"] {
        let mut req = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/intake")
            .header(header::AUTHORIZATION, format!("Bearer {plaintext}"))
            .header("x-forwarded-for", spoofed_ip)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "summary": format!("Report from {spoofed_ip}") }).to_string(),
            ))
            .unwrap();
        req.extensions_mut().insert(ConnectInfo(peer));
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
    }

    // 3rd request from the SAME peer socket with a DIFFERENT spoofed X-Forwarded-For
    // and an invalid token must still hit 429 on the real peer IP bucket.
    let mut spoofed_req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/intake")
        .header(header::AUTHORIZATION, "Bearer ash_intake_probe_different")
        .header("x-forwarded-for", "203.0.113.99")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "summary": "Spoof attempt" }).to_string(),
        ))
        .unwrap();
    spoofed_req.extensions_mut().insert(ConnectInfo(peer));
    let spoofed_resp = app.clone().oneshot(spoofed_req).await.unwrap();
    assert_eq!(spoofed_resp.status(), StatusCode::TOO_MANY_REQUESTS);
}
