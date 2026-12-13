use ashlar_pm::{
    build_router,
    config::AppConfig,
    connect_db, create_app,
    demo::{DEMO_ORG_SLUG, DEMO_TEAMMATES, DEMO_USER_EMAIL, DEMO_USER_PASSWORD},
    run_migrations, AppState,
};
use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

fn test_db_url() -> String {
    std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    })
}

async fn setup_app() -> Router {
    let pool = connect_db(&test_db_url())
        .await
        .expect("connect to Postgres test database");
    run_migrations(&pool)
        .await
        .expect("run sqlx migrations on test database");
    let state = AppState::new(
        pool,
        "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
    );
    build_router(state)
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

async fn register_org(app: &Router, prefix: &str) -> (String, Value) {
    let unique = Uuid::new_v4().simple().to_string();
    let (status, cookie, body) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("{prefix}+{unique}@example.com"),
            "password": "secure-password-123",
            "display_name": format!("{prefix} Owner"),
            "organization_name": format!("{prefix} Org {unique}")
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    (cookie.expect("session cookie"), body)
}

async fn invite_and_accept(
    app: &Router,
    owner_cookie: &str,
    email: &str,
    display_name: &str,
    role: &str,
) -> (String, String) {
    let (inv_st, _, inv_body) = send_json(
        app,
        Method::POST,
        "/api/v1/org/invites",
        Some(owner_cookie),
        Some(json!({ "email": email, "role": role })),
    )
    .await;
    assert_eq!(inv_st, StatusCode::CREATED);
    let token = inv_body["plaintext_token"].as_str().unwrap().to_string();

    let (acc_st, cookie, acc_body) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": token,
            "password": "secure-password-123",
            "display_name": display_name
        })),
    )
    .await;
    assert_eq!(acc_st, StatusCode::CREATED);
    (
        cookie.expect("invited user cookie"),
        acc_body["user"]["id"].as_str().unwrap().to_string(),
    )
}

#[tokio::test]
async fn department_hierarchy_cycles_co_managers_and_restricted_board_autonomy() {
    let app = setup_app().await;
    let (owner_cookie, _) = register_org(&app, "dept-autonomy").await;
    let unique = Uuid::new_v4().simple().to_string();

    let (hr_lead_cookie, hr_lead_id) = invite_and_accept(
        &app,
        &owner_cookie,
        &format!("hrlead+{unique}@example.com"),
        "HR Lead",
        "member",
    )
    .await;
    let (co_mgr_cookie, co_mgr_id) = invite_and_accept(
        &app,
        &owner_cookie,
        &format!("recruiter+{unique}@example.com"),
        "Lead Recruiter",
        "member",
    )
    .await;
    let (regular_cookie, regular_id) = invite_and_accept(
        &app,
        &owner_cookie,
        &format!("coordinator+{unique}@example.com"),
        "HR Coordinator",
        "member",
    )
    .await;

    // 1. Create parent Department & child Squad
    let (dept_st, _, dept) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "People Operations",
            "team_type": "Department",
            "leader_user_id": hr_lead_id
        })),
    )
    .await;
    assert_eq!(dept_st, StatusCode::CREATED);
    let dept_id = dept["id"].as_str().unwrap().to_string();
    assert_eq!(dept["team_type"], "Department");

    let (squad_st, _, squad) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "Talent Acquisition",
            "team_type": "Squad",
            "parent_team_id": dept_id
        })),
    )
    .await;
    assert_eq!(squad_st, StatusCode::CREATED);
    let squad_id = squad["id"].as_str().unwrap().to_string();
    assert_eq!(squad["parent_team_id"], dept_id);

    // 2. Hierarchy cycle detection: setting dept's parent to its own child squad -> 400 Bad Request
    let (cycle_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/teams/{dept_id}"),
        Some(&owner_cookie),
        Some(json!({ "parent_team_id": squad_id })),
    )
    .await;
    assert_eq!(cycle_st, StatusCode::BAD_REQUEST);

    // Self-parenting -> 400 Bad Request
    let (self_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/teams/{dept_id}"),
        Some(&owner_cookie),
        Some(json!({ "parent_team_id": dept_id })),
    )
    .await;
    assert_eq!(self_st, StatusCode::BAD_REQUEST);

    // 3. HR Lead (org 'member', team leader) adds Lead Recruiter with team_role + promotes to co-manager
    let (add_st, _, after_add) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/teams/{dept_id}/members"),
        Some(&hr_lead_cookie),
        Some(json!({
            "user_id": co_mgr_id,
            "team_role": "Lead Recruiter",
            "can_manage_roster": false
        })),
    )
    .await;
    assert_eq!(add_st, StatusCode::CREATED);
    assert!(after_add["members"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["user_id"] == co_mgr_id && m["team_role"] == "Lead Recruiter"));

    // Promote Lead Recruiter to roster co-manager via PATCH /teams/:id/members/:user_id
    let (patch_mem_st, _, patched_team) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/teams/{dept_id}/members/{co_mgr_id}"),
        Some(&hr_lead_cookie),
        Some(json!({
            "team_role": "Recruiting Manager",
            "can_manage_roster": true
        })),
    )
    .await;
    assert_eq!(patch_mem_st, StatusCode::OK);
    assert!(patched_team["members"].as_array().unwrap().iter().any(|m| {
        m["user_id"] == co_mgr_id
            && m["team_role"] == "Recruiting Manager"
            && m["can_manage_roster"] == true
    }));

    // Co-manager can now add regular member (with custom team_role), but cannot grant can_manage_roster=true
    let (esc_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/teams/{dept_id}/members"),
        Some(&co_mgr_cookie),
        Some(json!({
            "user_id": regular_id,
            "team_role": "Coordinator",
            "can_manage_roster": true
        })),
    )
    .await;
    assert_eq!(esc_st, StatusCode::FORBIDDEN);

    let (co_add_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/teams/{dept_id}/members"),
        Some(&co_mgr_cookie),
        Some(json!({
            "user_id": regular_id,
            "team_role": "HR Coordinator"
        })),
    )
    .await;
    assert_eq!(co_add_st, StatusCode::CREATED);

    // 4. Restricted HR Board Management Autonomy:
    // Owner creates a restricted board scoped to People Operations
    let (board_st, _, hr_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_cookie),
        Some(json!({
            "name": "People Ops — Restricted",
            "visibility": "restricted",
            "allowed_team_ids": [dept_id]
        })),
    )
    .await;
    assert_eq!(board_st, StatusCode::CREATED);
    let hr_board_id = hr_board["id"].as_str().unwrap().to_string();

    // HR Lead (org 'member'!) CAN create columns and custom fields on their restricted board
    let (lead_col_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/columns"),
        Some(&hr_lead_cookie),
        Some(json!({ "name": "Background Check" })),
    )
    .await;
    assert_eq!(lead_col_st, StatusCode::CREATED);

    // Co-manager (org 'member' with can_manage_roster=true!) CAN also create custom fields on that restricted board
    let (co_cf_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/custom-fields"),
        Some(&co_mgr_cookie),
        Some(json!({
            "field_key": "location_band",
            "label": "Location Band",
            "field_type": "select",
            "options": ["US", "EU", "APAC"],
            "show_on_card": true
        })),
    )
    .await;
    assert_eq!(co_cf_st, StatusCode::CREATED);

    // Regular team member (neither leader nor co-manager) CANNOT create columns or custom fields -> 403 Forbidden
    let (reg_col_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/columns"),
        Some(&regular_cookie),
        Some(json!({ "name": "Unauthorized Column" })),
    )
    .await;
    assert_eq!(reg_col_st, StatusCode::FORBIDDEN);

    let (reg_cf_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/custom-fields"),
        Some(&regular_cookie),
        Some(json!({
            "field_key": "unauth_field",
            "label": "Unauthorized",
            "field_type": "text"
        })),
    )
    .await;
    assert_eq!(reg_cf_st, StatusCode::FORBIDDEN);

    // Co-manager CAN remove regular member from team
    let (co_rm_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/teams/{dept_id}/members/{regular_id}"),
        Some(&co_mgr_cookie),
        None,
    )
    .await;
    assert_eq!(co_rm_st, StatusCode::NO_CONTENT);
}

async fn purge_demo_records(pool: &PgPool) {
    sqlx::query("DELETE FROM organizations WHERE slug = $1")
        .bind(DEMO_ORG_SLUG)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE email = $1")
        .bind(DEMO_USER_EMAIL)
        .execute(pool)
        .await
        .unwrap();
    for &(email, _, _) in DEMO_TEAMMATES {
        sqlx::query("DELETE FROM users WHERE email = $1")
            .bind(email)
            .execute(pool)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn demo_hr_board_privacy_across_personas_and_onboarding_subtasks() {
    // Runs on a dedicated test function; purge & seed cleanly via create_app
    let pool = connect_db(&test_db_url()).await.unwrap();
    run_migrations(&pool).await.unwrap();
    purge_demo_records(&pool).await;

    let app = create_app(&AppConfig {
        host: "127.0.0.1".to_string(),
        port: 8080,
        database_url: test_db_url(),
        session_secret: "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
        static_dir: None,
        seed_demo_data: true,
        trust_proxy_headers: false,
        upload_dir: std::env::temp_dir()
            .join(format!("ashlar-hr-demo-uploads-{}", Uuid::new_v4()))
            .to_string_lossy()
            .to_string(),
        max_upload_bytes: 10_485_760,
        public_base_url: "http://localhost:8080".to_string(),
        cookie_secure: false,
        allow_insecure_webhooks: false,
        smtp: None,
    })
    .await
    .unwrap();

    // Login as Owner
    let (st, demo_cookie, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({
            "email": DEMO_USER_EMAIL,
            "password": DEMO_USER_PASSWORD
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let demo_cookie = demo_cookie.unwrap();

    // Verify 3 board categories seeded
    let (_, _, cats) = send_json(
        &app,
        Method::GET,
        "/api/v1/board-categories",
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(cats.as_array().unwrap().len(), 3);

    // Verify 6 item types seeded (3 system + candidate, onboarding, policy)
    let (_, _, types) = send_json(
        &app,
        Method::GET,
        "/api/v1/item-types",
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(types.as_array().unwrap().len(), 6);

    // Owner sees all 3 boards including HR — Hiring & Onboarding
    let (_, _, owner_boards) = send_json(
        &app,
        Method::GET,
        "/api/v1/boards",
        Some(&demo_cookie),
        None,
    )
    .await;
    let hr_board_id = owner_boards
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "HR — Hiring & Onboarding")
        .expect("HR board seeded")["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Look up Maya Lin (Engineering Admin), Sam Rivera (Gameplay QA), and Elena Vance (HR Lead)
    let (_, _, members) = send_json(
        &app,
        Method::GET,
        "/api/v1/org/members",
        Some(&demo_cookie),
        None,
    )
    .await;
    let find_uid = |email: &str| {
        members
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["email"] == email)
            .unwrap()["user_id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let maya_id = find_uid("maya.lin@demo.ashlar.local");
    let sam_id = find_uid("sam.rivera@demo.ashlar.local");
    let hr_lead_id = find_uid("hr.lead@ashlar.demo");

    // Switch to Maya Lin (admin, NOT in People & HR) -> sees Game Dev & BizDev (2 boards), NOT HR!
    let (sw_maya, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/demo/switch-user",
        Some(&demo_cookie),
        Some(json!({ "user_id": maya_id })),
    )
    .await;
    assert_eq!(sw_maya, StatusCode::OK);

    let (_, _, maya_boards) = send_json(
        &app,
        Method::GET,
        "/api/v1/boards",
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(maya_boards.as_array().unwrap().len(), 2);
    assert!(!maya_boards
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["id"] == hr_board_id));

    let (maya_hr_blocked, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/state"),
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(maya_hr_blocked, StatusCode::NOT_FOUND);

    // Switch to Sam Rivera (Gameplay QA) -> also blocked from HR (404)
    let (sw_sam, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/demo/switch-user",
        Some(&demo_cookie),
        Some(json!({ "user_id": sam_id })),
    )
    .await;
    assert_eq!(sw_sam, StatusCode::OK);

    let (sam_hr_blocked, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/state"),
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(sam_hr_blocked, StatusCode::NOT_FOUND);

    // Switch to Elena Vance (HR Lead, org 'member') -> sees Game Dev & HR (2 boards), NOT BizDev,
    // sees onboarding parent card with 1/3 subtasks done, and CAN customize HR columns!
    let (sw_hr, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/demo/switch-user",
        Some(&demo_cookie),
        Some(json!({ "user_id": hr_lead_id })),
    )
    .await;
    assert_eq!(sw_hr, StatusCode::OK);

    let (_, _, hr_boards) = send_json(
        &app,
        Method::GET,
        "/api/v1/boards",
        Some(&demo_cookie),
        None,
    )
    .await;
    let hr_boards_arr = hr_boards.as_array().unwrap();
    assert_eq!(hr_boards_arr.len(), 2);
    assert!(hr_boards_arr.iter().any(|b| b["id"] == hr_board_id));
    assert!(!hr_boards_arr
        .iter()
        .any(|b| b["name"] == "Publisher & B2B Outreach"));

    let (hr_state_st, _, hr_state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/state"),
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(hr_state_st, StatusCode::OK);
    assert_eq!(hr_state["custom_fields"].as_array().unwrap().len(), 3);
    let onboarding_parent = hr_state["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["title"] == "Onboard Alex Kim — Senior Environment Artist")
        .expect("onboarding parent card");
    assert_eq!(onboarding_parent["subtask_total"], 3);
    assert_eq!(onboarding_parent["subtask_done"], 1);

    // Elena (org 'member', People & HR team leader) can add a column to her restricted HR board!
    let (hr_col_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/columns"),
        Some(&demo_cookie),
        Some(json!({ "name": "Reference Check" })),
    )
    .await;
    assert_eq!(hr_col_st, StatusCode::CREATED);
}
