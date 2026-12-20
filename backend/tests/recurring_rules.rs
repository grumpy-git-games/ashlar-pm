use ashlar_pm::{
    build_router, connect_db, routes::recurring_rules::process_due_recurring_rules, run_migrations,
    AppState,
};
use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    Router,
};
use chrono::{Duration, NaiveDate, Utc};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

async fn setup_app() -> (Router, AppState) {
    let database_url = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    });
    let pool = connect_db(&database_url)
        .await
        .expect("connect to test postgres");
    run_migrations(&pool).await.expect("run migrations");

    let state = AppState::new(
        pool,
        "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
    );
    (build_router(state.clone()), state)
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

async fn invite_and_accept(
    app: &Router,
    owner_cookie: &str,
    label: &str,
    role: &str,
) -> (String, String) {
    let unique = Uuid::new_v4().simple().to_string();
    let email = format!("{label}+{unique}@example.com");
    let (status, _, inv) = send_json(
        app,
        Method::POST,
        "/api/v1/org/invites",
        Some(owner_cookie),
        Some(json!({ "email": email, "role": role })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let token = inv["plaintext_token"].as_str().unwrap();

    let (status, cookie, body) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": token,
            "display_name": label,
            "password": "secure-test-password"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    (
        cookie.unwrap(),
        body["user"]["id"].as_str().unwrap().to_string(),
    )
}

#[tokio::test]
async fn recurring_rules_idempotent_worker_run_now_disabled_and_cascade() {
    let (app, state) = setup_app().await;
    let (owner_cookie, board_id) = register_tenant(&app, "rec-owner").await;
    let (member_cookie, member_id) =
        invite_and_accept(&app, &owner_cookie, "rec-member", "member").await;
    let (other_cookie, _) = register_tenant(&app, "rec-other").await;

    // Create a template with a subtask assigned to member
    let (status, _, tpl) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/card-templates"),
        Some(&owner_cookie),
        Some(json!({
            "name": "Weekly Standup Notes",
            "item_type": "task",
            "title_template": "Weekly Sync Notes",
            "assignee_user_id": member_id,
            "color": "indigo",
            "preset_subtasks": [
                { "title": "Gather updates" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let tpl_id = tpl["id"].as_str().unwrap();

    // Non-manager member cannot list or create recurring rules (403)
    let (status, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/recurring-rules"),
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Cross-tenant cannot access (404)
    let (status, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/recurring-rules"),
        Some(&other_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Create a past-due rule (10 days ago) — worker should advance strictly past today in ONE card
    let past_date = (Utc::now().date_naive() - Duration::days(10))
        .format("%Y-%m-%d")
        .to_string();
    let (status, _, rule) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/recurring-rules"),
        Some(&owner_cookie),
        Some(json!({
            "card_template_id": tpl_id,
            "name": "Weekly Sync",
            "cadence": "daily",
            "interval_count": 3,
            "next_run_date": past_date,
            "is_enabled": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "rule: {rule}");
    let rule_id = rule["id"].as_str().unwrap();

    // Create a disabled past-due rule — worker must skip it
    let (status, _, disabled_rule) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/recurring-rules"),
        Some(&owner_cookie),
        Some(json!({
            "card_template_id": tpl_id,
            "name": "Disabled Sync",
            "cadence": "daily",
            "interval_count": 1,
            "next_run_date": past_date,
            "is_enabled": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let disabled_rule_id = disabled_rule["id"].as_str().unwrap();

    // First worker pass processes the enabled rule
    let processed_1 = process_due_recurring_rules(&state).await.unwrap();
    assert!(processed_1 >= 1);

    // Check next_run_date is strictly > db_today
    let db_today: NaiveDate = sqlx::query_scalar("SELECT CURRENT_DATE")
        .fetch_one(&state.db)
        .await
        .unwrap();
    let (_, _, rules_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/recurring-rules"),
        Some(&owner_cookie),
        None,
    )
    .await;
    let enabled_after = rules_after
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == rule_id)
        .unwrap();
    let disabled_after = rules_after
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == disabled_rule_id)
        .unwrap();
    let next_run =
        NaiveDate::parse_from_str(enabled_after["next_run_date"].as_str().unwrap(), "%Y-%m-%d")
            .unwrap();
    assert!(
        next_run > db_today,
        "expected next_run {next_run} > db_today {db_today}"
    );
    assert!(enabled_after["last_created_item_id"].is_string());
    assert!(disabled_after["last_created_item_id"].is_null());

    // Board should have exactly 1 parent card + 1 subtask = 2 items
    let (_, _, board_state_1) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(board_state_1["items"].as_array().unwrap().len(), 2);

    // Second worker pass is idempotent -> creates 0 more cards on this board
    let _ = process_due_recurring_rules(&state).await.unwrap();
    let (_, _, board_state_2) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(board_state_2["items"].as_array().unwrap().len(), 2);

    // Remove assignee from org, then run-now -> should succeed with assignee cleared to null
    let (status, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/org/members/{member_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _, run_now) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/recurring-rules/{rule_id}/run-now"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "run_now: {run_now}");
    assert!(run_now["item"]["assignee_user_id"].is_null());
    assert_eq!(run_now["item"]["color"], "indigo");
    assert_eq!(run_now["subtasks_created"], 1);

    // Deleting the linked template cascades and deletes both recurring rules
    let (status, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/card-templates/{tpl_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (_, _, rules_empty) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/recurring-rules"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(rules_empty.as_array().unwrap().len(), 0);
}
