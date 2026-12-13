use ashlar_pm::{build_router, connect_db, run_migrations, AppState};
use axum::{
    body::Body,
    http::{header, HeaderMap, Method, Request, StatusCode},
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

    let state = AppState::new(
        pool,
        "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
    );
    build_router(state)
}

fn extract_cookie_pair(headers: &HeaderMap) -> Option<String> {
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
async fn my_work_dashboard_dedupe_dates_triage_hr_revocation_and_tenant_isolation() {
    let app = setup_app().await;
    let unique = Uuid::new_v4().simple().to_string();

    // 1. Register Tenant A Owner
    let (st, owner_cookie, owner_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("mw-owner+{unique}@example.com"),
            "password": "owner-password-1",
            "display_name": "MW Owner",
            "organization_name": format!("MW Studio {unique}")
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let owner_cookie = owner_cookie.unwrap();
    let owner_id = owner_body["user"]["id"].as_str().unwrap().to_string();

    // Invite Worker (will be HR member + Co-Manager of Gameplay team)
    let (_, _, inv_worker) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({ "email": format!("mw-worker+{unique}@example.com"), "role": "member" })),
    )
    .await;
    let (st_w, worker_cookie, worker_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": inv_worker["plaintext_token"].as_str().unwrap(),
            "password": "worker-password-1",
            "display_name": "Maya Worker"
        })),
    )
    .await;
    assert_eq!(st_w, StatusCode::CREATED);
    let worker_cookie = worker_cookie.unwrap();
    let worker_id = worker_body["user"]["id"].as_str().unwrap().to_string();

    // Invite Non-HR Admin
    let (_, _, inv_admin) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({ "email": format!("mw-admin+{unique}@example.com"), "role": "admin" })),
    )
    .await;
    let (st_a, non_hr_admin_cookie, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": inv_admin["plaintext_token"].as_str().unwrap(),
            "password": "admin-password-1",
            "display_name": "Non-HR Admin"
        })),
    )
    .await;
    assert_eq!(st_a, StatusCode::CREATED);
    let non_hr_admin_cookie = non_hr_admin_cookie.unwrap();

    // Register Tenant B Owner
    let (st_b, tenant_b_cookie, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("mw-tenantb+{unique}@example.com"),
            "password": "tenantb-password-1",
            "display_name": "Tenant B Owner",
            "organization_name": format!("MW Other {unique}")
        })),
    )
    .await;
    assert_eq!(st_b, StatusCode::CREATED);
    let tenant_b_cookie = tenant_b_cookie.unwrap();

    // 2. Create Org Board + Sprint + Teams (Gameplay & HR) + Restricted HR Board
    let (_, _, pub_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_cookie),
        Some(json!({ "name": "Core Platform", "visibility": "org" })),
    )
    .await;
    let pub_board_id = pub_board["id"].as_str().unwrap();

    let (_, _, pub_state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{pub_board_id}/state"),
        Some(&owner_cookie),
        None,
    )
    .await;
    let cols = pub_state["columns"].as_array().unwrap();
    let open_col_id = cols
        .iter()
        .find(|c| !c["is_done_column"].as_bool().unwrap())
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let done_col_id = cols
        .iter()
        .find(|c| c["is_done_column"].as_bool().unwrap())
        .unwrap()["id"]
        .as_str()
        .unwrap();

    let today = Utc::now().date_naive();
    let yesterday = (today - Duration::days(2)).format("%Y-%m-%d").to_string();
    let in_5_days = (today + Duration::days(5)).format("%Y-%m-%d").to_string();
    let in_20_days = (today + Duration::days(20)).format("%Y-%m-%d").to_string();

    let (st_sp, _, sprint) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/sprints"),
        Some(&owner_cookie),
        Some(json!({
            "name": "Sprint 42",
            "start_date": yesterday,
            "end_date": in_20_days
        })),
    )
    .await;
    assert_eq!(st_sp, StatusCode::CREATED);
    let sprint_id = sprint["id"].as_str().unwrap();

    // Gameplay team: owner is leader, worker is co-manager (can_manage_roster = true)
    let (_, _, gp_team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({ "name": "Gameplay Eng", "leader_user_id": owner_id })),
    )
    .await;
    let gp_team_id = gp_team["id"].as_str().unwrap();
    let (st_gp_m, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/teams/{gp_team_id}/members"),
        Some(&owner_cookie),
        Some(json!({ "user_id": worker_id, "can_manage_roster": true })),
    )
    .await;
    assert_eq!(st_gp_m, StatusCode::CREATED);

    // HR team + Restricted HR board (worker is initially a member)
    let (_, _, hr_team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({ "name": "People HR", "team_type": "department" })),
    )
    .await;
    let hr_team_id = hr_team["id"].as_str().unwrap();
    let (st_hr_m, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/teams/{hr_team_id}/members"),
        Some(&owner_cookie),
        Some(json!({ "user_id": worker_id })),
    )
    .await;
    assert_eq!(st_hr_m, StatusCode::CREATED);

    let (_, _, hr_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_cookie),
        Some(json!({
            "name": "HR Private",
            "visibility": "restricted",
            "allowed_team_ids": [hr_team_id]
        })),
    )
    .await;
    let hr_board_id = hr_board["id"].as_str().unwrap();
    let (_, _, hr_state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/state"),
        Some(&owner_cookie),
        None,
    )
    .await;
    let hr_open_col_id = hr_state["columns"][0]["id"].as_str().unwrap();

    // 3. Create items for Maya Worker:
    // (a) Overdue open item on Core Platform (with 2 subtasks, 1 done) + Maya ALSO watches it (must NOT duplicate into watching!)
    let (_, _, item_overdue) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": open_col_id,
            "sprint_id": sprint_id,
            "assignee_user_id": worker_id,
            "assignee_team_id": gp_team_id,
            "item_type": "bug",
            "title": "Overdue crash fix",
            "priority": "high",
            "due_date": yesterday
        })),
    )
    .await;
    let item_overdue_id = item_overdue["id"].as_str().unwrap();

    // Subtasks (1 open, 1 done)
    let _ = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": open_col_id,
            "parent_item_id": item_overdue_id,
            "item_type": "task",
            "title": "Subtask open"
        })),
    )
    .await;
    let _ = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": done_col_id,
            "parent_item_id": item_overdue_id,
            "item_type": "task",
            "title": "Subtask done"
        })),
    )
    .await;

    // Maya explicitly watches her own assigned card -> must stay deduped out of `watching`
    let (st_w_own, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{item_overdue_id}/watch"),
        Some(&worker_cookie),
        None,
    )
    .await;
    assert_eq!(st_w_own, StatusCode::OK);

    // (b) Due in 5 days open item assigned to Maya
    let (_, _, item_soon) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": open_col_id,
            "assignee_user_id": worker_id,
            "item_type": "task",
            "title": "Due in 5 days task",
            "priority": "medium",
            "due_date": in_5_days
        })),
    )
    .await;
    let item_soon_id = item_soon["id"].as_str().unwrap();

    // (c) Due in 20 days open item assigned to Maya (outside default 14d window, inside 30d window)
    let (_, _, item_later) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": open_col_id,
            "assignee_user_id": worker_id,
            "item_type": "task",
            "title": "Due in 20 days task",
            "priority": "critical",
            "due_date": in_20_days
        })),
    )
    .await;
    let item_later_id = item_later["id"].as_str().unwrap();

    // (d) Done item assigned to Maya (hidden unless include_done=true)
    let (_, _, item_done) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": done_col_id,
            "assignee_user_id": worker_id,
            "item_type": "task",
            "title": "Completed task",
            "priority": "low",
            "due_date": yesterday
        })),
    )
    .await;
    let item_done_id = item_done["id"].as_str().unwrap();

    // (e) Unassigned card watched by Maya (must appear in `watching` even though assignee_user_id IS NULL)
    let (_, _, item_watched) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": open_col_id,
            "item_type": "task",
            "title": "Watched unassigned card",
            "priority": "high"
        })),
    )
    .await;
    let item_watched_id = item_watched["id"].as_str().unwrap();
    let (st_w_other, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{item_watched_id}/watch"),
        Some(&worker_cookie),
        None,
    )
    .await;
    assert_eq!(st_w_other, StatusCode::OK);

    // (f) Unassigned team triage card for Gameplay Eng (owner = leader, worker = co-manager)
    let _ = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": open_col_id,
            "assignee_team_id": gp_team_id,
            "item_type": "bug",
            "title": "Unassigned team triage bug",
            "priority": "high"
        })),
    )
    .await;

    // (g) Confidential HR card assigned to Maya
    let (_, _, hr_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&worker_cookie),
        Some(json!({
            "column_id": hr_open_col_id,
            "assignee_user_id": worker_id,
            "item_type": "task",
            "title": "Confidential HR Onboarding",
            "priority": "high"
        })),
    )
    .await;
    let hr_item_id = hr_item["id"].as_str().unwrap();

    // --- Verify Worker My Work (default: include_done=false, due_days=14) ---
    let (st_mw, _, mw) = send_json(
        &app,
        Method::GET,
        "/api/v1/my-work",
        Some(&worker_cookie),
        None,
    )
    .await;
    assert_eq!(st_mw, StatusCode::OK);
    let assigned = mw["assigned_to_me"].as_array().unwrap();
    let watching = mw["watching"].as_array().unwrap();
    assert_eq!(assigned.len(), 4); // overdue, soon, later, hr_item (no done item!)
                                   // Deterministic ordering: due dates ascending, null due date last
    assert_eq!(assigned[0]["id"].as_str().unwrap(), item_overdue_id);
    assert_eq!(assigned[0]["sprint_name"].as_str().unwrap(), "Sprint 42");
    assert_eq!(
        assigned[0]["assignee_team_name"].as_str().unwrap(),
        "Gameplay Eng"
    );
    assert_eq!(assigned[0]["subtask_total"].as_i64().unwrap(), 2);
    assert_eq!(assigned[0]["subtask_done"].as_i64().unwrap(), 1);
    assert_eq!(assigned[1]["id"].as_str().unwrap(), item_soon_id);
    assert_eq!(assigned[2]["id"].as_str().unwrap(), item_later_id);
    assert_eq!(assigned[3]["id"].as_str().unwrap(), hr_item_id);
    assert_eq!(
        assigned[3]["board_visibility"].as_str().unwrap(),
        "restricted"
    );

    // Deduplicated watching: only item_watched_id, NOT item_overdue_id
    assert_eq!(watching.len(), 1);
    assert_eq!(watching[0]["id"].as_str().unwrap(), item_watched_id);

    // Summary counts (default 14d window) + co-manager triage count
    assert_eq!(mw["team_triage_count"].as_i64().unwrap(), 1);
    assert_eq!(mw["summary"]["assigned_open"].as_i64().unwrap(), 4);
    assert_eq!(mw["summary"]["overdue_count"].as_i64().unwrap(), 1);
    assert_eq!(mw["summary"]["due_soon_count"].as_i64().unwrap(), 1);
    assert_eq!(mw["summary"]["watching_open"].as_i64().unwrap(), 1);
    assert_eq!(mw["summary"]["team_triage_count"].as_i64().unwrap(), 1);

    // --- Verify include_done=true and due_days=30 ---
    let (st_mw_done, _, mw_done) = send_json(
        &app,
        Method::GET,
        "/api/v1/my-work?include_done=true&due_days=30",
        Some(&worker_cookie),
        None,
    )
    .await;
    assert_eq!(st_mw_done, StatusCode::OK);
    let assigned_with_done = mw_done["assigned_to_me"].as_array().unwrap();
    assert_eq!(assigned_with_done.len(), 5);
    assert!(assigned_with_done
        .iter()
        .any(|i| i["id"].as_str().unwrap() == item_done_id));
    // Summary open counts stay 4 (done card excluded), due_soon_count becomes 2 with 30d window
    assert_eq!(mw_done["summary"]["assigned_open"].as_i64().unwrap(), 4);
    assert_eq!(mw_done["summary"]["due_soon_count"].as_i64().unwrap(), 2);

    // --- Verify Team Leader triage count vs Non-HR Admin (not leader/co-manager) ---
    let (_, _, owner_mw) = send_json(
        &app,
        Method::GET,
        "/api/v1/my-work",
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(owner_mw["team_triage_count"].as_i64().unwrap(), 1);

    let (_, _, admin_mw) = send_json(
        &app,
        Method::GET,
        "/api/v1/my-work",
        Some(&non_hr_admin_cookie),
        None,
    )
    .await;
    assert_eq!(admin_mw["team_triage_count"].as_i64().unwrap(), 0);
    assert!(admin_mw["assigned_to_me"].as_array().unwrap().is_empty());

    // --- Verify HR Access Revocation immediately hides HR cards from My Work ---
    let (st_rem, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/teams/{hr_team_id}/members/{worker_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(st_rem, StatusCode::NO_CONTENT);

    let (st_after_rev, _, mw_after_rev) = send_json(
        &app,
        Method::GET,
        "/api/v1/my-work",
        Some(&worker_cookie),
        None,
    )
    .await;
    assert_eq!(st_after_rev, StatusCode::OK);
    let assigned_after = mw_after_rev["assigned_to_me"].as_array().unwrap();
    assert_eq!(assigned_after.len(), 3);
    assert!(!assigned_after
        .iter()
        .any(|i| i["id"].as_str().unwrap() == hr_item_id));
    assert_eq!(
        mw_after_rev["summary"]["assigned_open"].as_i64().unwrap(),
        3
    );

    // --- Cross-Tenant Isolation ---
    let (st_tb, _, tb_mw) = send_json(
        &app,
        Method::GET,
        "/api/v1/my-work",
        Some(&tenant_b_cookie),
        None,
    )
    .await;
    assert_eq!(st_tb, StatusCode::OK);
    assert!(tb_mw["assigned_to_me"].as_array().unwrap().is_empty());
    assert!(tb_mw["watching"].as_array().unwrap().is_empty());
    assert_eq!(tb_mw["team_triage_count"].as_i64().unwrap(), 0);
}
