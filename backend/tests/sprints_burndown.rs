use ashlar_pm::{build_router, connect_db, run_migrations, AppState};
use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    Router,
};
use chrono::{Duration, Utc};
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

#[tokio::test]
async fn sprint_lifecycle_completed_at_and_burndown_snapshots() {
    let app = setup_app().await;
    let (cookie, board_id) = register_tenant(&app, "sprint_owner").await;

    let today = Utc::now().date_naive();
    let start_date = (today - Duration::days(2)).to_string();
    let end_date = (today + Duration::days(2)).to_string();

    // 1. Create active sprint
    let (st, _, sprint1) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/sprints"),
        Some(&cookie),
        Some(json!({
            "name": "Sprint 1",
            "goal": "Ship core loop",
            "status": "active",
            "start_date": start_date,
            "end_date": end_date
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let sprint1_id = sprint1["id"].as_str().unwrap().to_string();

    // 2. Partial unique index prevents creating a second active sprint on the same board
    let (conflict_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/sprints"),
        Some(&cookie),
        Some(json!({
            "name": "Sprint 2 Conflict",
            "status": "active",
            "start_date": start_date,
            "end_date": end_date
        })),
    )
    .await;
    assert_eq!(conflict_st, StatusCode::CONFLICT);

    // Creating a planned sprint succeeds, but activating it while Sprint 1 is active returns 409
    let (planned_st, _, sprint2) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/sprints"),
        Some(&cookie),
        Some(json!({
            "name": "Sprint 2 Planned",
            "status": "planned",
            "start_date": end_date,
            "end_date": (today + Duration::days(10)).to_string()
        })),
    )
    .await;
    assert_eq!(planned_st, StatusCode::CREATED);
    let sprint2_id = sprint2["id"].as_str().unwrap().to_string();

    let (activate_conflict, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/sprints/{sprint2_id}"),
        Some(&cookie),
        Some(json!({ "status": "active" })),
    )
    .await;
    assert_eq!(activate_conflict, StatusCode::CONFLICT);

    // Fetch columns
    let (_, _, board_state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&cookie),
        None,
    )
    .await;
    let cols = board_state["columns"].as_array().unwrap();
    let backlog_id = cols[0]["id"].as_str().unwrap().to_string();
    let done_id = cols.iter().find(|c| c["is_done_column"] == true).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 3. Create items in Sprint 1 (5 pts + 3 pts = 8 total pts, plus a deal card with value/contact)
    let (st_a, _, item_a) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&cookie),
        Some(json!({
            "column_id": backlog_id,
            "sprint_id": sprint1_id,
            "item_type": "task",
            "title": "Build inventory UI",
            "story_points": 5
        })),
    )
    .await;
    assert_eq!(st_a, StatusCode::CREATED);
    assert!(item_a["completed_at"].is_null());
    let item_a_id = item_a["id"].as_str().unwrap().to_string();

    let (st_b, _, item_b) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&cookie),
        Some(json!({
            "column_id": backlog_id,
            "sprint_id": sprint1_id,
            "item_type": "deal",
            "title": "Indie Publisher Pitch",
            "story_points": 3,
            "deal_value_cents": 2500000,
            "deal_contact": "alex@publisher.example"
        })),
    )
    .await;
    assert_eq!(st_b, StatusCode::CREATED);
    assert_eq!(item_b["deal_value_cents"], 2500000);
    assert_eq!(item_b["deal_contact"], "alex@publisher.example");

    // Negative story_points rejected
    let (bad_pts, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&cookie),
        Some(json!({
            "title": "Invalid points",
            "story_points": -1
        })),
    )
    .await;
    assert_eq!(bad_pts, StatusCode::BAD_REQUEST);

    // 4. Move item A into Done -> sets completed_at and updates today's burndown snapshot (remaining: 3 pts, 1 item)
    let (move_done_st, _, moved_done) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{item_a_id}/move"),
        Some(&cookie),
        Some(json!({
            "target_column_id": done_id,
            "target_position": 0
        })),
    )
    .await;
    assert_eq!(move_done_st, StatusCode::OK);
    assert!(moved_done["completed_at"].is_string());

    let (bd_st, _, burndown) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/sprints/{sprint1_id}/burndown"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(bd_st, StatusCode::OK);
    assert_eq!(burndown["total_points"], 8);
    assert_eq!(burndown["remaining_points"], 3);
    assert_eq!(burndown["total_items"], 2);
    assert_eq!(burndown["remaining_items"], 1);

    let today_str = today.to_string();
    let days = burndown["days"].as_array().unwrap();
    assert_eq!(days.len(), 5);
    assert_eq!(days[0]["ideal_remaining_points"], 8.0);
    assert_eq!(days[4]["ideal_remaining_points"], 0.0);
    let today_entry = days
        .iter()
        .find(|d| d["date"].as_str() == Some(today_str.as_str()))
        .expect("today in burndown days");
    assert_eq!(today_entry["actual_remaining_points"], 3);
    assert_eq!(today_entry["actual_remaining_items"], 1);

    // 5. Move item A back to Backlog -> clears completed_at and recalculates snapshot back to 8 pts / 2 items
    let (move_back_st, _, moved_back) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{item_a_id}/move"),
        Some(&cookie),
        Some(json!({
            "target_column_id": backlog_id,
            "target_position": 0
        })),
    )
    .await;
    assert_eq!(move_back_st, StatusCode::OK);
    assert!(moved_back["completed_at"].is_null());

    let (_, _, burndown_after_reopen) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/sprints/{sprint1_id}/burndown"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(burndown_after_reopen["remaining_points"], 8);
    assert_eq!(burndown_after_reopen["remaining_items"], 2);
    let today_reopened = burndown_after_reopen["days"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["date"].as_str() == Some(today_str.as_str()))
        .unwrap();
    assert_eq!(today_reopened["actual_remaining_points"], 8);
    assert_eq!(today_reopened["actual_remaining_items"], 2);

    // 6. Completing Sprint 1 allows activating Sprint 2
    let (complete_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/sprints/{sprint1_id}"),
        Some(&cookie),
        Some(json!({ "status": "completed" })),
    )
    .await;
    assert_eq!(complete_st, StatusCode::OK);

    let (activate_ok, _, activated) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/sprints/{sprint2_id}"),
        Some(&cookie),
        Some(json!({ "status": "active" })),
    )
    .await;
    assert_eq!(activate_ok, StatusCode::OK);
    assert_eq!(activated["status"], "active");

    // 7. Cross-tenant isolation checks
    let (other_cookie, other_board_id) = register_tenant(&app, "sprint_intruder").await;

    let (cross_list, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/sprints"),
        Some(&other_cookie),
        None,
    )
    .await;
    assert_eq!(cross_list, StatusCode::NOT_FOUND);

    let (cross_patch, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/sprints/{sprint1_id}"),
        Some(&other_cookie),
        Some(json!({ "name": "Hijacked" })),
    )
    .await;
    assert_eq!(cross_patch, StatusCode::NOT_FOUND);

    let (cross_burndown, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/sprints/{sprint1_id}/burndown"),
        Some(&other_cookie),
        None,
    )
    .await;
    assert_eq!(cross_burndown, StatusCode::NOT_FOUND);

    let (cross_assign, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{other_board_id}/items"),
        Some(&other_cookie),
        Some(json!({
            "title": "Cross tenant sprint bind",
            "sprint_id": sprint1_id
        })),
    )
    .await;
    assert_eq!(cross_assign, StatusCode::BAD_REQUEST);

    // 8. Reject excessively long sprint date spans (> 365 days)
    let (too_long, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/sprints"),
        Some(&cookie),
        Some(json!({
            "name": "Multi-Year Sprint",
            "status": "planned",
            "start_date": "2026-01-01",
            "end_date": "2028-01-01"
        })),
    )
    .await;
    assert_eq!(too_long, StatusCode::BAD_REQUEST);
}
