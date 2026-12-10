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

async fn register_tenant(app: &Router, label: &str) -> (String, String, String) {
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
        body["user"]["id"].as_str().unwrap().to_string(),
        body["default_board_id"].as_str().unwrap().to_string(),
    )
}

async fn invite_member(app: &Router, owner_cookie: &str, label: &str) -> (String, String) {
    let unique = Uuid::new_v4().simple().to_string();
    let (_, _, inv) = send_json(
        app,
        Method::POST,
        "/api/v1/org/invites",
        Some(owner_cookie),
        Some(json!({
            "email": format!("{label}+{unique}@example.com"),
            "role": "member"
        })),
    )
    .await;
    let token = inv["plaintext_token"].as_str().unwrap();
    let (st, cookie, body) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": token,
            "display_name": label,
            "password": "member-secure-password"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    (
        cookie.unwrap(),
        body["user"]["id"].as_str().unwrap().to_string(),
    )
}

#[tokio::test]
async fn comments_linked_feedback_archive_delete_columns_and_release_notes() {
    let app = setup_app().await;
    let (owner_cookie, _owner_id, board_id) = register_tenant(&app, "m3_owner").await;
    let (member_a_cookie, member_a_id) = invite_member(&app, &owner_cookie, "member_a").await;
    let (member_b_cookie, _member_b_id) = invite_member(&app, &owner_cookie, "member_b").await;
    let (other_org_cookie, _, _) = register_tenant(&app, "m3_intruder").await;

    // Fetch columns
    let (_, _, state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&owner_cookie),
        None,
    )
    .await;
    let cols = state["columns"].as_array().unwrap();
    let backlog_id = cols[0]["id"].as_str().unwrap().to_string();
    let done_id = cols.iter().find(|c| c["is_done_column"] == true).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Create active sprint
    let today = Utc::now().date_naive();
    let (_, _, sprint) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/sprints"),
        Some(&owner_cookie),
        Some(json!({
            "name": "Sprint M3",
            "status": "active",
            "start_date": (today - Duration::days(2)).to_string(),
            "end_date": (today + Duration::days(5)).to_string()
        })),
    )
    .await;
    let sprint_id = sprint["id"].as_str().unwrap().to_string();

    // 1. Create bug assigned to member_a in Backlog (5 pts) + linked feedback
    let (_, _, bug) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": backlog_id,
            "sprint_id": sprint_id,
            "assignee_user_id": member_a_id,
            "item_type": "bug",
            "title": "Fix orchard gate softlock",
            "severity": "blocker",
            "build_version": "v0.5.0",
            "story_points": 5
        })),
    )
    .await;
    let bug_id = bug["id"].as_str().unwrap().to_string();

    // Link a feedback entry to bug
    let (_, _, fb) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/feedback"),
        Some(&owner_cookie),
        Some(json!({
            "summary": "Gate never opens after boss defeat",
            "source": "playtest"
        })),
    )
    .await;
    let fb_id = fb["id"].as_str().unwrap().to_string();

    let (link_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/feedback/{fb_id}/link"),
        Some(&owner_cookie),
        Some(json!({ "item_id": bug_id })),
    )
    .await;
    assert_eq!(link_st, StatusCode::OK);

    // GET /api/v1/items/:id/feedback lists the linked feedback entry
    let (item_fb_st, _, item_fb) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/items/{bug_id}/feedback"),
        Some(&member_a_cookie),
        None,
    )
    .await;
    assert_eq!(item_fb_st, StatusCode::OK);
    assert_eq!(item_fb.as_array().unwrap().len(), 1);
    assert_eq!(item_fb[0]["id"], fb_id);

    // 2. Comments CRUD + notification to assignee + RBAC on delete
    let (too_long_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{bug_id}/comments"),
        Some(&owner_cookie),
        Some(json!({ "body": "x".repeat(4001) })),
    )
    .await;
    assert_eq!(too_long_st, StatusCode::BAD_REQUEST);

    let (cmt_st, _, comment) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{bug_id}/comments"),
        Some(&owner_cookie),
        Some(json!({ "body": "Reproduced on Steam Deck build v0.5.0." })),
    )
    .await;
    assert_eq!(cmt_st, StatusCode::CREATED);
    let comment_id = comment["id"].as_str().unwrap().to_string();

    // member_a (assignee) received item.comment_added notification
    let (_, _, member_a_notifs) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications?unread_only=true",
        Some(&member_a_cookie),
        None,
    )
    .await;
    assert!(member_a_notifs["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["event_type"] == "item.comment_added" && n["item_id"] == bug_id));

    // member_b (neither author nor org admin) cannot delete owner's comment
    let (forbid_del_cmt, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/comments/{comment_id}"),
        Some(&member_b_cookie),
        None,
    )
    .await;
    assert_eq!(forbid_del_cmt, StatusCode::FORBIDDEN);

    // Owner deletes their comment -> 204
    let (ok_del_cmt, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/comments/{comment_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(ok_del_cmt, StatusCode::NO_CONTENT);

    // 3. Archive & restore item
    let (arch_st, _, archived) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{bug_id}/archive"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(arch_st, StatusCode::OK);
    assert!(archived["archived_at"].is_string());

    // Excluded from default board state, included with ?include_archived=true
    let (_, _, state_no_arch) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(state_no_arch["items"].as_array().unwrap().len(), 0);

    let (_, _, state_with_arch) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state?include_archived=true"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(state_with_arch["items"].as_array().unwrap().len(), 1);

    let (rest_st, _, restored) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{bug_id}/restore"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(rest_st, StatusCode::OK);
    assert!(restored["archived_at"].is_null());

    // 4. Custom Columns CRUD, RBAC, reorder, done toggle + burndown recalc, and 409 on non-empty delete
    let (member_col_forbid, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/columns"),
        Some(&member_a_cookie),
        Some(json!({ "name": "QA" })),
    )
    .await;
    assert_eq!(member_col_forbid, StatusCode::FORBIDDEN);

    let (col_st, _, qa_col) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/columns"),
        Some(&owner_cookie),
        Some(json!({ "name": "QA Verification", "is_done_column": false })),
    )
    .await;
    assert_eq!(col_st, StatusCode::CREATED);
    let qa_col_id = qa_col["id"].as_str().unwrap().to_string();

    // Move QA column to position 2
    let (move_col_st, _, moved_col) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/columns/{qa_col_id}/move"),
        Some(&owner_cookie),
        Some(json!({ "target_position": 2 })),
    )
    .await;
    assert_eq!(move_col_st, StatusCode::OK);
    assert_eq!(moved_col["position"], 2);

    // Deleting Backlog (which contains bug) -> 409 Conflict
    let (non_empty_del, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/columns/{backlog_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(non_empty_del, StatusCode::CONFLICT);

    // Deleting empty QA column -> 204 No Content
    let (empty_del, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/columns/{qa_col_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(empty_del, StatusCode::NO_CONTENT);

    // 5. Release Notes: add a done task (v0.5.0) and a done bug (v0.4.0); filter by build_version=v0.5.0
    let (_, _, done_task) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": done_id,
            "sprint_id": sprint_id,
            "item_type": "task",
            "title": "Add Steam Cloud saves",
            "build_version": "v0.5.0",
            "story_points": 3
        })),
    )
    .await;
    assert!(done_task["completed_at"].is_string());

    let (_, _, old_done_bug) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": done_id,
            "item_type": "bug",
            "title": "Old release fix",
            "build_version": "v0.4.0"
        })),
    )
    .await;
    assert!(old_done_bug["completed_at"].is_string());

    let (rn_st, _, rn) = send_json(
        &app,
        Method::GET,
        &format!(
            "/api/v1/boards/{board_id}/release-notes?build_version=v0.5.0&sprint_id={sprint_id}"
        ),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(rn_st, StatusCode::OK);
    assert_eq!(rn["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(rn["bugs"].as_array().unwrap().len(), 0); // bug is still in Backlog
    assert!(rn["markdown"]
        .as_str()
        .unwrap()
        .contains("Add Steam Cloud saves"));

    // 6. Deleting bug returns linked feedback to untriaged AND recalculates active sprint snapshot
    let (del_item_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/items/{bug_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(del_item_st, StatusCode::NO_CONTENT);

    let (_, _, untriaged_list) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/feedback?status=untriaged"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(untriaged_list.as_array().unwrap().len(), 1);
    assert_eq!(untriaged_list[0]["id"], fb_id);
    assert!(untriaged_list[0]["linked_item_id"].is_null());

    // Sprint burndown now has only the 3-pt done task (total_points = 3, remaining_points = 0)
    let (_, _, burndown) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/sprints/{sprint_id}/burndown"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(burndown["total_points"], 3);
    assert_eq!(burndown["remaining_points"], 0);

    // 7. Cross-tenant isolation on release notes & columns
    let (cross_rn, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/release-notes"),
        Some(&other_org_cookie),
        None,
    )
    .await;
    assert_eq!(cross_rn, StatusCode::NOT_FOUND);

    let (cross_col, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/columns/{done_id}"),
        Some(&other_org_cookie),
        Some(json!({ "name": "Hijacked" })),
    )
    .await;
    assert_eq!(cross_col, StatusCode::NOT_FOUND);
}
