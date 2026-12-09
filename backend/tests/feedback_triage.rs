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
            "organization_name": format!("{label} Studio {unique}")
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
async fn feedback_promote_link_dismiss_and_count_invariants() {
    let app = setup_app().await;
    let (cookie, board_id) = register_tenant(&app, "triage").await;

    // 1. Log 4 raw feedback reports
    let mut fb_ids = Vec::new();
    for idx in 1..=4 {
        let (st, _, created) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/boards/{board_id}/feedback"),
            Some(&cookie),
            Some(json!({
                "source": "playtest",
                "reporter_label": format!("player_{idx}"),
                "summary": format!("Audio stutter in lobby report #{idx}"),
                "details": "Occurs after alt-tabbing back into the game."
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(created["status"], "untriaged");
        fb_ids.push(created["id"].as_str().unwrap().to_string());
    }

    // Untriaged list & board state count should be 4
    let (list_st, _, untriaged) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/feedback?status=untriaged"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(list_st, StatusCode::OK);
    assert_eq!(untriaged.as_array().unwrap().len(), 4);

    let (_, _, state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(state["untriaged_feedback_count"], 4);

    // 2. Promote feedback #1 -> creates Bug with feedback_count = 1
    let (prom_st, _, promoted) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/feedback/{}/promote", fb_ids[0]),
        Some(&cookie),
        Some(json!({ "severity": "major", "priority": "high" })),
    )
    .await;
    assert_eq!(prom_st, StatusCode::CREATED);
    assert_eq!(promoted["feedback"]["status"], "linked");
    assert_eq!(promoted["item"]["item_type"], "bug");
    assert_eq!(promoted["item"]["feedback_count"], 1);
    let bug_id = promoted["item"]["id"].as_str().unwrap().to_string();

    // Promoting an already linked entry returns 409 Conflict
    let (double_prom, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/feedback/{}/promote", fb_ids[0]),
        Some(&cookie),
        Some(json!({})),
    )
    .await;
    assert_eq!(double_prom, StatusCode::CONFLICT);

    // 3. Link feedback #2 and #3 to the promoted bug -> feedback_count becomes 3
    let (link2_st, _, link2) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/feedback/{}/link", fb_ids[1]),
        Some(&cookie),
        Some(json!({ "item_id": bug_id })),
    )
    .await;
    assert_eq!(link2_st, StatusCode::OK);
    assert_eq!(link2["item"]["feedback_count"], 2);

    let (link3_st, _, link3) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/feedback/{}/link", fb_ids[2]),
        Some(&cookie),
        Some(json!({ "item_id": bug_id })),
    )
    .await;
    assert_eq!(link3_st, StatusCode::OK);
    assert_eq!(link3["item"]["feedback_count"], 3);

    // Idempotent re-link does NOT double-count
    let (relink_st, _, relink) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/feedback/{}/link", fb_ids[2]),
        Some(&cookie),
        Some(json!({ "item_id": bug_id })),
    )
    .await;
    assert_eq!(relink_st, StatusCode::OK);
    assert_eq!(relink["item"]["feedback_count"], 3);

    // 4. Dismiss linked feedback #3 -> decrements feedback_count to 2
    let (unlinked_st, _, unlinked) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/feedback/{}/dismiss", fb_ids[2]),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(unlinked_st, StatusCode::OK);
    assert_eq!(unlinked["feedback"]["status"], "dismissed");
    assert!(unlinked["feedback"]["linked_item_id"].is_null());
    assert_eq!(unlinked["item"]["feedback_count"], 2);

    // 5. Dismiss untriaged feedback #4 -> untriaged count reaches 0
    let (dismiss_st, _, dismissed) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/feedback/{}/dismiss", fb_ids[3]),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(dismiss_st, StatusCode::OK);
    assert_eq!(dismissed["feedback"]["status"], "dismissed");

    let (_, _, final_state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(final_state["untriaged_feedback_count"], 0);
    assert_eq!(final_state["items"][0]["feedback_count"], 2);

    // 6. Cross-tenant isolation on feedback entries
    let (other_cookie, other_board_id) = register_tenant(&app, "other-org").await;

    let (other_list, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/feedback?status=untriaged"),
        Some(&other_cookie),
        None,
    )
    .await;
    assert_eq!(other_list, StatusCode::NOT_FOUND);

    let (other_create, _, other_fb) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{other_board_id}/feedback"),
        Some(&other_cookie),
        Some(json!({ "summary": "Other org feedback" })),
    )
    .await;
    assert_eq!(other_create, StatusCode::CREATED);
    let other_fb_id = other_fb["id"].as_str().unwrap();

    // Org B cannot link its feedback onto Org A's bug
    let (cross_link, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/feedback/{other_fb_id}/link"),
        Some(&other_cookie),
        Some(json!({ "item_id": bug_id })),
    )
    .await;
    assert_eq!(cross_link, StatusCode::NOT_FOUND);

    // Org B cannot dismiss Org A's feedback
    let (cross_dismiss, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/feedback/{}/dismiss", fb_ids[0]),
        Some(&other_cookie),
        None,
    )
    .await;
    assert_eq!(cross_dismiss, StatusCode::NOT_FOUND);
}
