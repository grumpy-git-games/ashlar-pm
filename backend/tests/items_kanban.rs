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

    build_router(AppState {
        db: pool,
        session_secret: "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
    })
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

#[tokio::test]
async fn item_crud_and_transactional_column_reordering() {
    let app = setup_app().await;
    let (cookie, board_id) = register_tenant(&app, "kanban").await;

    // Fetch board state to get Backlog and In Progress column IDs
    let (status, _, state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cols = state["columns"].as_array().unwrap();
    let backlog_id = cols[0]["id"].as_str().unwrap().to_string();
    let in_progress_id = cols[1]["id"].as_str().unwrap().to_string();

    // Create 3 items in Backlog (positions 0, 1, 2)
    let mut item_ids = Vec::new();
    for title in ["Card A", "Card B", "Card C"] {
        let (st, _, created) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/boards/{board_id}/items"),
            Some(&cookie),
            Some(json!({
                "column_id": backlog_id,
                "item_type": "bug",
                "title": title,
                "priority": "high",
                "severity": "major",
                "build_version": "0.1.0"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        item_ids.push(created["id"].as_str().unwrap().to_string());
    }

    // Patch Card B
    let (patch_status, _, patched) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/items/{}", item_ids[1]),
        Some(&cookie),
        Some(json!({
            "title": "Card B Updated",
            "priority": "critical"
        })),
    )
    .await;
    assert_eq!(patch_status, StatusCode::OK);
    assert_eq!(patched["title"], "Card B Updated");
    assert_eq!(patched["priority"], "critical");

    // Reorder within Backlog: move Card C (pos 2) -> pos 0 => [C, A, B]
    let (move_same, _, moved_c) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{}/move", item_ids[2]),
        Some(&cookie),
        Some(json!({
            "target_column_id": backlog_id,
            "target_position": 0
        })),
    )
    .await;
    assert_eq!(move_same, StatusCode::OK);
    assert_eq!(moved_c["position"], 0);

    let (_, _, state_after_same) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&cookie),
        None,
    )
    .await;
    let backlog_order: Vec<&str> = state_after_same["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["column_id"].as_str().unwrap() == backlog_id)
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        backlog_order,
        vec![
            item_ids[2].as_str(),
            item_ids[0].as_str(),
            item_ids[1].as_str()
        ]
    );

    // Move Card A across columns: Backlog -> In Progress pos 0
    let (move_cross, _, moved_a) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{}/move", item_ids[0]),
        Some(&cookie),
        Some(json!({
            "target_column_id": in_progress_id,
            "target_position": 0
        })),
    )
    .await;
    assert_eq!(move_cross, StatusCode::OK);
    assert_eq!(moved_a["column_id"], in_progress_id);
    assert_eq!(moved_a["position"], 0);

    let (_, _, state_after_cross) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&cookie),
        None,
    )
    .await;
    let backlog_items: Vec<(String, i64)> = state_after_cross["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["column_id"].as_str().unwrap() == backlog_id)
        .map(|i| {
            (
                i["id"].as_str().unwrap().to_string(),
                i["position"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        backlog_items,
        vec![(item_ids[2].clone(), 0), (item_ids[1].clone(), 1)]
    );

    // Another tenant cannot patch or move Org A's item
    let (other_cookie, _) = register_tenant(&app, "intruder").await;
    let (cross_patch, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/items/{}", item_ids[0]),
        Some(&other_cookie),
        Some(json!({ "title": "Stolen" })),
    )
    .await;
    assert_eq!(cross_patch, StatusCode::NOT_FOUND);

    let (cross_move, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{}/move", item_ids[0]),
        Some(&other_cookie),
        Some(json!({
            "target_column_id": backlog_id,
            "target_position": 0
        })),
    )
    .await;
    assert_eq!(cross_move, StatusCode::NOT_FOUND);
}
