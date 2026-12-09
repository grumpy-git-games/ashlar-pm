use ashlar_pm::{build_router_with_static, connect_db, run_migrations, AppState};
use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

#[tokio::test]
async fn static_assets_spa_fallback_and_gamification_toggle() {
    let database_url = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    });
    let pool = connect_db(&database_url)
        .await
        .expect("connect to test postgres");
    run_migrations(&pool).await.expect("run migrations");

    let temp_dir = std::env::temp_dir().join(format!("ashlar-static-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(temp_dir.join("assets")).unwrap();
    std::fs::write(
        temp_dir.join("index.html"),
        "<!doctype html><html><body>ashlar-spa</body></html>",
    )
    .unwrap();
    std::fs::write(temp_dir.join("assets/app.js"), "console.log('ashlar');").unwrap();

    let app = build_router_with_static(
        AppState {
            db: pool,
            session_secret: "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
        },
        Some(&temp_dir),
    );

    // 1. Root serves index.html
    let root_resp = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(root_resp.status(), StatusCode::OK);
    let root_body = root_resp.into_body().collect().await.unwrap().to_bytes();
    assert!(std::str::from_utf8(&root_body)
        .unwrap()
        .contains("ashlar-spa"));

    // 2. Static asset serves directly
    let asset_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/app.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(asset_resp.status(), StatusCode::OK);
    let asset_body = asset_resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(
        std::str::from_utf8(&asset_body).unwrap(),
        "console.log('ashlar');"
    );

    // 3. Unknown client route falls back to index.html
    let spa_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/boards/overview")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(spa_resp.status(), StatusCode::OK);
    let spa_body = spa_resp.into_body().collect().await.unwrap().to_bytes();
    assert!(std::str::from_utf8(&spa_body)
        .unwrap()
        .contains("ashlar-spa"));

    // 4. Unknown API route returns JSON 404 (never index.html)
    let api_404 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/does-not-exist")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(api_404.status(), StatusCode::NOT_FOUND);
    let api_404_body = api_404.into_body().collect().await.unwrap().to_bytes();
    let api_404_json: Value = serde_json::from_slice(&api_404_body).unwrap();
    assert_eq!(api_404_json["error"], "endpoint not found");

    // 5. Register user & toggle board gamification_enabled
    let unique = Uuid::new_v4().simple().to_string();
    let reg_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/register")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "email": format!("gamify+{unique}@example.com"),
                        "password": "secure-test-password",
                        "display_name": "Gamify Tester"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reg_resp.status(), StatusCode::CREATED);
    let cookie = reg_resp
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let reg_json: Value =
        serde_json::from_slice(&reg_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let board_id = reg_json["default_board_id"].as_str().unwrap();

    // Default gamification_enabled is false
    let state_before = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/boards/{board_id}/state"))
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(state_before.status(), StatusCode::OK);
    let state_before_json: Value =
        serde_json::from_slice(&state_before.into_body().collect().await.unwrap().to_bytes())
            .unwrap();
    assert_eq!(state_before_json["board"]["gamification_enabled"], false);
    assert_eq!(state_before_json["total_feedback_count"], 0);

    // Toggle gamification_enabled = true
    let toggle_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PATCH)
                .uri(format!("/api/v1/boards/{board_id}"))
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "gamification_enabled": true }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(toggle_resp.status(), StatusCode::OK);
    let toggle_json: Value =
        serde_json::from_slice(&toggle_resp.into_body().collect().await.unwrap().to_bytes())
            .unwrap();
    assert_eq!(toggle_json["gamification_enabled"], true);

    let _ = std::fs::remove_dir_all(&temp_dir);
}
