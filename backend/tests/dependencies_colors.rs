use ashlar_pm::{build_router, connect_db, run_migrations, AppState};
use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

async fn setup_app() -> Router {
    let database_url = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    });
    let pool = connect_db(&database_url)
        .await
        .expect("connect to test postgres");
    run_migrations(&pool).await.expect("run migrations");

    build_router(AppState::new(
        pool,
        "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
    ))
}

fn extract_cookie(headers: &axum::http::HeaderMap) -> Option<String> {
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
    let (status, cookie, body) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/register",
        None,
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

async fn create_item(app: &Router, cookie: &str, board_id: &str, title: &str) -> Value {
    let (status, _, body) = send_json(
        app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(cookie),
        Some(json!({ "title": title })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "body: {body}");
    body
}

#[tokio::test]
async fn dependencies_cycles_rollups_isolation_and_cascade() {
    let app = setup_app().await;
    let (cookie_a, board_a) = register_tenant(&app, "dep-owner-a").await;
    let (cookie_b, board_b) = register_tenant(&app, "dep-owner-b").await;

    // Fetch Done column on board_a
    let (status, _, state_a) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_a}/state"),
        Some(&cookie_a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cols = state_a["columns"].as_array().unwrap();
    let todo_col_id = cols[0]["id"].as_str().unwrap().to_string();
    let done_col_id = cols.iter().find(|c| c["is_done_column"] == true).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Create 3 items on board_a and 1 on board_a2 and 1 on board_b
    let a = create_item(&app, &cookie_a, &board_a, "Item A").await;
    let b = create_item(&app, &cookie_a, &board_a, "Item B").await;
    let c = create_item(&app, &cookie_a, &board_a, "Item C").await;
    let a_id = a["id"].as_str().unwrap();
    let b_id = b["id"].as_str().unwrap();
    let c_id = c["id"].as_str().unwrap();

    let (status, _, board_a2_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&cookie_a),
        Some(json!({ "name": "Second Board" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let board_a2 = board_a2_body["id"].as_str().unwrap().to_string();
    let other_board_item = create_item(&app, &cookie_a, &board_a2, "Other Board Item").await;
    let other_tenant_item = create_item(&app, &cookie_b, &board_b, "Other Tenant Item").await;

    // Self-dependency rejected (400)
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{a_id}/dependencies"),
        Some(&cookie_a),
        Some(json!({ "blocker_item_id": a_id })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Cross-board rejected (400)
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{a_id}/dependencies"),
        Some(&cookie_a),
        Some(json!({ "blocker_item_id": other_board_item["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Cross-tenant rejected (404)
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{a_id}/dependencies"),
        Some(&cookie_a),
        Some(json!({ "blocker_item_id": other_tenant_item["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/items/{a_id}/dependencies"),
        Some(&cookie_b),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A blocks B
    let (status, _, deps_b) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{b_id}/dependencies"),
        Some(&cookie_a),
        Some(json!({ "blocker_item_id": a_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "deps_b: {deps_b}");
    assert_eq!(deps_b["open_blocker_count"], 1);
    assert_eq!(deps_b["blockers"].as_array().unwrap().len(), 1);

    // Duplicate edge rejected (409)
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{b_id}/dependencies"),
        Some(&cookie_a),
        Some(json!({ "blocker_item_id": a_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Direct cycle B blocks A rejected (409)
    let (status, _, body) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{a_id}/dependencies"),
        Some(&cookie_a),
        Some(json!({ "blocker_item_id": b_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body["error"].as_str().unwrap().contains("cycle"));

    // B blocks C
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{c_id}/dependencies"),
        Some(&cookie_a),
        Some(json!({ "blocker_item_id": b_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Transitive cycle C blocks A rejected (409)
    let (status, _, body) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{a_id}/dependencies"),
        Some(&cookie_a),
        Some(json!({ "blocker_item_id": c_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body["error"].as_str().unwrap().contains("cycle"));

    // Verify rollups on board state
    let (_, _, state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_a}/state"),
        Some(&cookie_a),
        None,
    )
    .await;
    let items = state["items"].as_array().unwrap();
    let item_a = items.iter().find(|i| i["id"] == a_id).unwrap();
    let item_b = items.iter().find(|i| i["id"] == b_id).unwrap();
    assert_eq!(item_a["open_blocker_count"], 0);
    assert_eq!(item_a["blocking_count"], 1);
    assert_eq!(item_b["open_blocker_count"], 1);
    assert_eq!(item_b["blocking_count"], 1);

    // Moving blocker A to Done drops B's open_blocker_count to 0
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{a_id}/move"),
        Some(&cookie_a),
        Some(json!({ "target_column_id": done_col_id, "target_position": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, _, state_after_done) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_a}/state"),
        Some(&cookie_a),
        None,
    )
    .await;
    let item_b_after_done = state_after_done["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == b_id)
        .unwrap();
    assert_eq!(item_b_after_done["open_blocker_count"], 0);

    // Move A back to todo, then archive A -> open_blocker_count drops back to 0
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{a_id}/move"),
        Some(&cookie_a),
        Some(json!({ "target_column_id": todo_col_id, "target_position": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{a_id}/archive"),
        Some(&cookie_a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, deps_b_archived) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/items/{b_id}/dependencies"),
        Some(&cookie_a),
        None,
    )
    .await;
    assert_eq!(deps_b_archived["open_blocker_count"], 0);

    // Delete C -> removes B -> C edge via cascade
    let (status, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/items/{c_id}"),
        Some(&cookie_a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, _, deps_b_after_del) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/items/{b_id}/dependencies"),
        Some(&cookie_a),
        None,
    )
    .await;
    assert_eq!(deps_b_after_del["blocking"].as_array().unwrap().len(), 0);

    // Remove A -> B dependency explicitly
    let (status, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/items/{b_id}/dependencies/{a_id}"),
        Some(&cookie_a),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn colour_coding_validation_on_users_teams_and_items() {
    let app = setup_app().await;
    let (cookie, board_id) = register_tenant(&app, "color-user").await;

    // Invalid user colour -> 400
    let (status, _, _) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/auth/profile",
        Some(&cookie),
        Some(json!({ "color": "neon-pink" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Valid user colour -> persisted on /auth/me and /org/members
    let (status, _, profile) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/auth/profile",
        Some(&cookie),
        Some(json!({ "color": "brass" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(profile["color"], "brass");

    let (_, _, members) = send_json(
        &app,
        Method::GET,
        "/api/v1/org/members",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(members[0]["color"], "brass");

    // Clear user colour with null
    let (status, _, profile_cleared) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/auth/profile",
        Some(&cookie),
        Some(json!({ "color": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(profile_cleared["color"].is_null());

    // Invalid team colour -> 400
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&cookie),
        Some(json!({ "name": "Bad Team", "color": "chartreuse" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Valid team colour -> default slate, then update to emerald
    let (status, _, team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&cookie),
        Some(json!({ "name": "Core Ops" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(team["color"], "slate");
    let team_id = team["id"].as_str().unwrap();

    let (status, _, updated_team) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/teams/{team_id}"),
        Some(&cookie),
        Some(json!({ "color": "emerald" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated_team["color"], "emerald");

    // Invalid item colour -> 400
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&cookie),
        Some(json!({ "title": "Bad Color Card", "color": "magenta" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Valid item colour -> create with sky, update to violet, clear to null
    let (status, _, item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&cookie),
        Some(json!({ "title": "Colored Card", "color": "sky" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(item["color"], "sky");
    let item_id = item["id"].as_str().unwrap();

    let (status, _, item_v) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/items/{item_id}"),
        Some(&cookie),
        Some(json!({ "color": "violet" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item_v["color"], "violet");

    let (status, _, item_cleared) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/items/{item_id}"),
        Some(&cookie),
        Some(json!({ "color": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(item_cleared["color"].is_null());
}
