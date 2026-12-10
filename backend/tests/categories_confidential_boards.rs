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
        Some(json!({
            "email": email,
            "role": role
        })),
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
async fn board_categories_crud_assignment_cleanup_and_tenant_isolation() {
    let app = setup_app().await;
    let (owner_a, body_a) = register_org(&app, "cat-a").await;
    let (owner_b, _) = register_org(&app, "cat-b").await;
    let default_board_a = body_a["default_board_id"].as_str().unwrap().to_string();

    // Create category
    let (st, _, cat_hr) = send_json(
        &app,
        Method::POST,
        "/api/v1/board-categories",
        Some(&owner_a),
        Some(json!({ "name": "Human Resources", "color": "emerald" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let cat_hr_id = cat_hr["id"].as_str().unwrap().to_string();
    assert_eq!(cat_hr["name"], "Human Resources");
    assert_eq!(cat_hr["color"], "emerald");
    assert_eq!(cat_hr["position"], 0);

    // Duplicate case-insensitive name -> 409 Conflict
    let (dup_st, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/board-categories",
        Some(&owner_a),
        Some(json!({ "name": "human resources", "color": "sky" })),
    )
    .await;
    assert_eq!(dup_st, StatusCode::CONFLICT);

    // Invalid color -> 400 Bad Request
    let (bad_color, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/board-categories",
        Some(&owner_a),
        Some(json!({ "name": "Ops", "color": "neon-magenta" })),
    )
    .await;
    assert_eq!(bad_color, StatusCode::BAD_REQUEST);

    // Assign category to board via PATCH
    let (patch_st, _, patched_board) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/boards/{default_board_a}"),
        Some(&owner_a),
        Some(json!({ "category_id": cat_hr_id })),
    )
    .await;
    assert_eq!(patch_st, StatusCode::OK);
    assert_eq!(patched_board["category_id"], cat_hr_id);

    // Clear category via explicit null
    let (clear_st, _, cleared_board) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/boards/{default_board_a}"),
        Some(&owner_a),
        Some(json!({ "category_id": null })),
    )
    .await;
    assert_eq!(clear_st, StatusCode::OK);
    assert!(cleared_board["category_id"].is_null());

    // Re-assign category, then rename/recolor category
    let (reassign_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/boards/{default_board_a}"),
        Some(&owner_a),
        Some(json!({ "category_id": cat_hr_id })),
    )
    .await;
    assert_eq!(reassign_st, StatusCode::OK);

    let (upd_st, _, updated_cat) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/board-categories/{cat_hr_id}"),
        Some(&owner_a),
        Some(json!({ "name": "People & HR", "color": "violet", "position": 2 })),
    )
    .await;
    assert_eq!(upd_st, StatusCode::OK);
    assert_eq!(updated_cat["name"], "People & HR");
    assert_eq!(updated_cat["color"], "violet");
    assert_eq!(updated_cat["position"], 2);

    // Cross-tenant isolation: Org B cannot see, update, assign, or delete Org A's category
    let (list_b_st, _, list_b) = send_json(
        &app,
        Method::GET,
        "/api/v1/board-categories",
        Some(&owner_b),
        None,
    )
    .await;
    assert_eq!(list_b_st, StatusCode::OK);
    assert!(list_b.as_array().unwrap().is_empty());

    let (cross_patch, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/board-categories/{cat_hr_id}"),
        Some(&owner_b),
        Some(json!({ "name": "Hijacked" })),
    )
    .await;
    assert_eq!(cross_patch, StatusCode::NOT_FOUND);

    let (cross_assign, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_b),
        Some(json!({ "name": "Cross Board", "category_id": cat_hr_id })),
    )
    .await;
    assert_eq!(cross_assign, StatusCode::BAD_REQUEST);

    // Delete category -> sets board.category_id to NULL cleanly
    let (del_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/board-categories/{cat_hr_id}"),
        Some(&owner_a),
        None,
    )
    .await;
    assert_eq!(del_st, StatusCode::NO_CONTENT);

    let (state_st, _, board_state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{default_board_a}/state"),
        Some(&owner_a),
        None,
    )
    .await;
    assert_eq!(state_st, StatusCode::OK);
    assert!(board_state["board"]["category_id"].is_null());
}

#[tokio::test]
async fn confidential_restricted_board_blocks_non_member_admin_and_supports_named_members() {
    let app = setup_app().await;
    let (owner_cookie, _) = register_org(&app, "conf-hr").await;
    let unique = Uuid::new_v4().simple().to_string();

    // Invite Engineering Admin (org role: admin), HR Lead (org role: member), and Legal Counsel (org role: member)
    let (eng_admin_cookie, _) = invite_and_accept(
        &app,
        &owner_cookie,
        &format!("eng-admin+{unique}@example.com"),
        "Engineering Admin",
        "admin",
    )
    .await;
    let (hr_member_cookie, hr_member_id) = invite_and_accept(
        &app,
        &owner_cookie,
        &format!("hr-lead+{unique}@example.com"),
        "HR Lead",
        "member",
    )
    .await;
    let (named_guest_cookie, named_guest_id) = invite_and_accept(
        &app,
        &owner_cookie,
        &format!("legal+{unique}@example.com"),
        "Legal Counsel",
        "member",
    )
    .await;

    // Create HR Team with only HR Lead
    let (team_st, _, hr_team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "People & HR",
            "leader_user_id": hr_member_id
        })),
    )
    .await;
    assert_eq!(team_st, StatusCode::CREATED);
    let hr_team_id = hr_team["id"].as_str().unwrap().to_string();

    // Owner creates confidential/restricted HR board with HR team + Legal Counsel as named member
    let (board_st, _, hr_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_cookie),
        Some(json!({
            "name": "HR — Confidential Compensation & Hiring",
            "visibility": "restricted",
            "allowed_team_ids": [hr_team_id],
            "allowed_user_ids": [named_guest_id]
        })),
    )
    .await;
    assert_eq!(board_st, StatusCode::CREATED);
    let hr_board_id = hr_board["id"].as_str().unwrap().to_string();
    assert_eq!(hr_board["visibility"], "restricted");
    assert_eq!(hr_board["allowed_team_ids"].as_array().unwrap().len(), 1);
    assert_eq!(hr_board["allowed_user_ids"].as_array().unwrap().len(), 1);

    // Create an unassigned HR team item on the confidential board
    let (item_st, _, hr_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&hr_member_cookie),
        Some(json!({
            "title": "Senior Engine Architect Offer Review",
            "assignee_team_id": hr_team_id
        })),
    )
    .await;
    assert_eq!(item_st, StatusCode::CREATED);
    let hr_item_id = hr_item["id"].as_str().unwrap().to_string();

    // 1. Org OWNER sees the confidential board (break-glass recovery access)
    let (_, _, owner_boards) = send_json(
        &app,
        Method::GET,
        "/api/v1/boards",
        Some(&owner_cookie),
        None,
    )
    .await;
    assert!(owner_boards
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["id"] == hr_board_id));

    // 2. Non-member ADMIN does NOT see the confidential board in list, board state, item update, column creation, or team triage!
    let (_, _, admin_boards) = send_json(
        &app,
        Method::GET,
        "/api/v1/boards",
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert!(
        !admin_boards
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["id"] == hr_board_id),
        "non-member admin must NOT see restricted HR board"
    );

    let (admin_state_st, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/state"),
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert_eq!(admin_state_st, StatusCode::NOT_FOUND);

    let (admin_item_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/items/{hr_item_id}"),
        Some(&eng_admin_cookie),
        Some(json!({ "title": "Snooped" })),
    )
    .await;
    assert_eq!(admin_item_st, StatusCode::NOT_FOUND);

    let (admin_col_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/columns"),
        Some(&eng_admin_cookie),
        Some(json!({ "name": "Injected" })),
    )
    .await;
    assert_eq!(admin_col_st, StatusCode::NOT_FOUND);

    let (admin_triage_st, _, admin_triage) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/teams/{hr_team_id}/triage"),
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert_eq!(admin_triage_st, StatusCode::OK);
    assert!(
        admin_triage.as_array().unwrap().is_empty(),
        "non-member admin must NOT see restricted board items in team triage"
    );

    // 3. HR Lead (via board_teams) and Legal Counsel (via board_members) BOTH see and access the board
    for (label, cookie) in [
        ("HR Lead", &hr_member_cookie),
        ("Legal Counsel", &named_guest_cookie),
    ] {
        let (st, _, state) = send_json(
            &app,
            Method::GET,
            &format!("/api/v1/boards/{hr_board_id}/state"),
            Some(cookie),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{label} should access restricted board");
        assert_eq!(state["items"].as_array().unwrap().len(), 1);
    }

    // 4. Removing Legal Counsel from board_members revokes their access without failing open to 'org'
    let (revoke_st, _, updated_hr) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/boards/{hr_board_id}"),
        Some(&owner_cookie),
        Some(json!({ "allowed_user_ids": [] })),
    )
    .await;
    assert_eq!(revoke_st, StatusCode::OK);
    assert_eq!(updated_hr["visibility"], "restricted");
    assert!(updated_hr["allowed_user_ids"]
        .as_array()
        .unwrap()
        .is_empty());

    let (legal_blocked, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/state"),
        Some(&named_guest_cookie),
        None,
    )
    .await;
    assert_eq!(legal_blocked, StatusCode::NOT_FOUND);

    // 5. Deleting the sole remaining team on a restricted board with zero board_members -> 409 Conflict
    let (del_sole_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/teams/{hr_team_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(del_sole_st, StatusCode::CONFLICT);

    // 6. Re-adding Legal Counsel to board_members allows deleting the team safely (no lockout),
    // and removing Legal Counsel from the org also cleans up board_members.
    let (readd_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/boards/{hr_board_id}"),
        Some(&owner_cookie),
        Some(json!({ "allowed_user_ids": [named_guest_id] })),
    )
    .await;
    assert_eq!(readd_st, StatusCode::OK);

    let (del_team_ok, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/teams/{hr_team_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(del_team_ok, StatusCode::NO_CONTENT);

    // Board remains restricted; Legal Counsel still sees it, non-member admin still blocked
    let (legal_ok, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/state"),
        Some(&named_guest_cookie),
        None,
    )
    .await;
    assert_eq!(legal_ok, StatusCode::OK);

    // Removing Legal Counsel from the org deletes their board_members row cleanly
    let (rm_member_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/org/members/{named_guest_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(rm_member_st, StatusCode::NO_CONTENT);

    let (_, _, owner_state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/state"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert!(owner_state["board"]["allowed_user_ids"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(owner_state["board"]["visibility"], "restricted");
}

#[tokio::test]
async fn non_member_admin_cannot_self_add_to_hr_team_or_read_hr_events() {
    let app = setup_app().await;
    let unique = Uuid::new_v4().simple().to_string();
    let (owner_cookie, _) = register_org(&app, "hr_sec_owner").await;
    let (eng_admin_cookie, eng_admin_id) = invite_and_accept(
        &app,
        &owner_cookie,
        &format!("eng_admin_sec+{unique}@example.com"),
        "Eng Admin",
        "admin",
    )
    .await;
    let (hr_lead_cookie, hr_lead_id) = invite_and_accept(
        &app,
        &owner_cookie,
        &format!("hr_lead_sec+{unique}@example.com"),
        "HR Lead",
        "member",
    )
    .await;

    // Create People & HR team led by hr_lead
    let (team_st, _, hr_team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "People & HR Confidential",
            "team_type": "Department",
            "leader_user_id": hr_lead_id
        })),
    )
    .await;
    assert_eq!(team_st, StatusCode::CREATED);
    let hr_team_id = hr_team["id"].as_str().unwrap().to_string();

    // Create restricted HR board linked to hr_team
    let (board_st, _, hr_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_cookie),
        Some(json!({
            "name": "HR — Compensation & Offers",
            "visibility": "restricted",
            "allowed_team_ids": [hr_team_id]
        })),
    )
    .await;
    assert_eq!(board_st, StatusCode::CREATED);
    let hr_board_id = hr_board["id"].as_str().unwrap().to_string();

    // 1. Engineering Admin CANNOT add themselves to People & HR to gain access to the HR board
    let (self_add_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/teams/{hr_team_id}/members"),
        Some(&eng_admin_cookie),
        Some(json!({ "user_id": eng_admin_id })),
    )
    .await;
    assert_eq!(self_add_st, StatusCode::FORBIDDEN);

    // 2. Engineering Admin CANNOT hijack leadership of People & HR
    let (hijack_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/teams/{hr_team_id}"),
        Some(&eng_admin_cookie),
        Some(json!({ "leader_user_id": eng_admin_id })),
    )
    .await;
    assert_eq!(hijack_st, StatusCode::FORBIDDEN);

    // 3. Engineering Admin CANNOT delete People & HR either
    let (del_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/teams/{hr_team_id}"),
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert_eq!(del_st, StatusCode::FORBIDDEN);

    // 4. Create an HR card assigned to hr_team (emitting team.task_unassigned with confidential title)
    let (item_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&hr_lead_cookie),
        Some(json!({
            "title": "Confidential Executive Offer — Jane Doe",
            "assignee_team_id": hr_team_id
        })),
    )
    .await;
    assert_eq!(item_st, StatusCode::CREATED);

    // Engineering Admin calling /api/v1/org/events MUST NOT see the confidential HR event
    let (admin_ev_st, _, admin_events) = send_json(
        &app,
        Method::GET,
        "/api/v1/org/events?after_seq=0&limit=50",
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert_eq!(admin_ev_st, StatusCode::OK);
    let admin_sees_hr = admin_events["events"].as_array().unwrap().iter().any(|e| {
        e["payload"]["item_title"].as_str() == Some("Confidential Executive Offer — Jane Doe")
    });
    assert!(
        !admin_sees_hr,
        "non-member admin must not see events from restricted HR boards"
    );

    // Org owner still sees the full org event feed
    let (owner_ev_st, _, owner_events) = send_json(
        &app,
        Method::GET,
        "/api/v1/org/events?after_seq=0&limit=50",
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(owner_ev_st, StatusCode::OK);
    let owner_sees_hr = owner_events["events"].as_array().unwrap().iter().any(|e| {
        e["payload"]["item_title"].as_str() == Some("Confidential Executive Offer — Jane Doe")
    });
    assert!(owner_sees_hr, "org owner retains full event visibility");
}
