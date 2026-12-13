use ashlar_pm::{build_router, connect_db, run_migrations, AppState};
use axum::{
    body::Body,
    http::{header, HeaderMap, Method, Request, StatusCode},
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
async fn global_search_full_text_prefix_soft_delete_hr_and_tenant_isolation() {
    let app = setup_app().await;
    let unique = Uuid::new_v4().simple().to_string();

    // 1. Register Tenant A Owner
    let (st, owner_cookie, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("search-owner+{unique}@example.com"),
            "password": "owner-password-1",
            "display_name": "Search Owner",
            "organization_name": format!("Search Studio {unique}")
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let owner_cookie = owner_cookie.unwrap();

    // Invite & accept Non-HR Admin and HR Member
    let (_, _, inv_admin) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({ "email": format!("search-admin+{unique}@example.com"), "role": "admin" })),
    )
    .await;
    let (st_admin, non_hr_admin_cookie, _) = send_json(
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
    assert_eq!(st_admin, StatusCode::CREATED);
    let non_hr_admin_cookie = non_hr_admin_cookie.unwrap();

    let (_, _, inv_hr) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({ "email": format!("search-hr+{unique}@example.com"), "role": "member" })),
    )
    .await;
    let (st_hr, hr_member_cookie, hr_member_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": inv_hr["plaintext_token"].as_str().unwrap(),
            "password": "hr-password-1",
            "display_name": "HR Specialist"
        })),
    )
    .await;
    assert_eq!(st_hr, StatusCode::CREATED);
    let hr_member_cookie = hr_member_cookie.unwrap();
    let hr_member_id = hr_member_body["user"]["id"].as_str().unwrap().to_string();

    // 2. Register Tenant B Owner
    let (st_b, tenant_b_cookie, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("search-tenantb+{unique}@example.com"),
            "password": "tenantb-password-1",
            "display_name": "Tenant B Owner",
            "organization_name": format!("Other Studio {unique}")
        })),
    )
    .await;
    assert_eq!(st_b, StatusCode::CREATED);
    let tenant_b_cookie = tenant_b_cookie.unwrap();

    // 3. Create Org-wide Public Board & Restricted HR Board (via HR Team)
    let (st_pb, _, pub_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_cookie),
        Some(json!({ "name": "Gameplay Engine", "visibility": "org" })),
    )
    .await;
    assert_eq!(st_pb, StatusCode::CREATED);
    let pub_board_id = pub_board["id"].as_str().unwrap();

    let (st_team, _, hr_team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({ "name": "People Ops HR", "team_type": "department" })),
    )
    .await;
    assert_eq!(st_team, StatusCode::CREATED);
    let hr_team_id = hr_team["id"].as_str().unwrap();

    let (st_add_hr, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/teams/{hr_team_id}/members"),
        Some(&owner_cookie),
        Some(json!({ "user_id": hr_member_id })),
    )
    .await;
    assert_eq!(st_add_hr, StatusCode::CREATED);

    let (st_hrb, _, hr_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_cookie),
        Some(json!({
            "name": "HR Confidential",
            "visibility": "restricted",
            "allowed_team_ids": [hr_team_id]
        })),
    )
    .await;
    assert_eq!(st_hrb, StatusCode::CREATED);
    let hr_board_id = hr_board["id"].as_str().unwrap();

    let (_, _, pub_state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{pub_board_id}/state"),
        Some(&owner_cookie),
        None,
    )
    .await;
    let pub_col_id = pub_state["columns"][0]["id"].as_str().unwrap();

    let (_, _, hr_state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/state"),
        Some(&owner_cookie),
        None,
    )
    .await;
    let hr_col_id = hr_state["columns"][0]["id"].as_str().unwrap();

    // 4. Create public items (active + archived + literal percent/underscore), comment, and board note
    let (st_i1, _, pub_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": pub_col_id,
            "item_type": "bug",
            "title": format!("Shader culling regression {unique}"),
            "description": "Foliage shaders drop frames on Steam Deck when running build v0.9.1-rc2.",
            "build_version": "v0.9.1-rc2",
            "priority": "high"
        })),
    )
    .await;
    assert_eq!(st_i1, StatusCode::CREATED);
    let pub_item_id = pub_item["id"].as_str().unwrap();

    let (st_i_arch, _, archived_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": pub_col_id,
            "item_type": "task",
            "title": format!("Archived zeppelin shader {unique}"),
            "priority": "low"
        })),
    )
    .await;
    assert_eq!(st_i_arch, StatusCode::CREATED);
    let archived_item_id = archived_item["id"].as_str().unwrap();
    let (st_arch_c, _, arch_comment) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{archived_item_id}/comments"),
        Some(&owner_cookie),
        Some(json!({ "body": format!("Archived comment note zeppelin {unique}") })),
    )
    .await;
    assert_eq!(st_arch_c, StatusCode::CREATED);
    let arch_comment_id = arch_comment["id"].as_str().unwrap();
    let (st_arch, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{archived_item_id}/archive"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(st_arch, StatusCode::OK);

    let (st_wild, _, wild_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": pub_col_id,
            "item_type": "task",
            "title": "CPU budget target 100%_locked",
            "priority": "medium"
        })),
    )
    .await;
    assert_eq!(st_wild, StatusCode::CREATED);
    let wild_item_id = wild_item["id"].as_str().unwrap();

    // Active and soft-deleted comments on public item
    let (st_c1, _, pub_comment) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{pub_item_id}/comments"),
        Some(&owner_cookie),
        Some(json!({ "body": format!("Confirmed shader spike on Linux Mesa {unique}") })),
    )
    .await;
    assert_eq!(st_c1, StatusCode::CREATED);
    let pub_comment_id = pub_comment["id"].as_str().unwrap();

    let (st_c2, _, del_comment) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{pub_item_id}/comments"),
        Some(&owner_cookie),
        Some(json!({ "body": format!("Redacted ghosttoken comment {unique}") })),
    )
    .await;
    assert_eq!(st_c2, StatusCode::CREATED);
    let del_comment_id = del_comment["id"].as_str().unwrap();
    let (st_del_c, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/comments/{del_comment_id}"),
        Some(&owner_cookie),
        Some(json!({ "reason": "redacted for compliance" })),
    )
    .await;
    assert_eq!(st_del_c, StatusCode::NO_CONTENT);

    // Active and soft-deleted board notes on public board
    let (st_m1, _, pub_msg) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/messages"),
        Some(&owner_cookie),
        Some(json!({
            "title": "Shader release freeze",
            "body": format!("Freeze shader pipeline before Steam Deck certification {unique}"),
            "is_pinned": true
        })),
    )
    .await;
    assert_eq!(st_m1, StatusCode::CREATED);
    let pub_msg_id = pub_msg["id"].as_str().unwrap();

    let (st_m2, _, del_msg) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{pub_board_id}/messages"),
        Some(&owner_cookie),
        Some(json!({
            "title": "Removed announcement",
            "body": format!("Redacted ghostnote discussion {unique}")
        })),
    )
    .await;
    assert_eq!(st_m2, StatusCode::CREATED);
    let del_msg_id = del_msg["id"].as_str().unwrap();
    let (st_del_m, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/board-messages/{del_msg_id}"),
        Some(&owner_cookie),
        Some(json!({ "reason": "withdrawn" })),
    )
    .await;
    assert_eq!(st_del_m, StatusCode::NO_CONTENT);

    // 5. Create confidential HR item, comment, and board note with unique secret token
    let hr_secret = format!("hrcompsecret{unique}");
    let (st_hri, _, hr_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&hr_member_cookie),
        Some(json!({
            "column_id": hr_col_id,
            "item_type": "task",
            "title": format!("Executive compensation review {hr_secret}"),
            "description": format!("Confidential payroll band {hr_secret}"),
            "priority": "high"
        })),
    )
    .await;
    assert_eq!(st_hri, StatusCode::CREATED);
    let hr_item_id = hr_item["id"].as_str().unwrap();

    let (st_hrc, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{hr_item_id}/comments"),
        Some(&hr_member_cookie),
        Some(json!({ "body": format!("Private HR interview notes {hr_secret}") })),
    )
    .await;
    assert_eq!(st_hrc, StatusCode::CREATED);

    let (st_hrm, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/messages"),
        Some(&hr_member_cookie),
        Some(json!({
            "title": format!("HR Board Policy {hr_secret}"),
            "body": format!("Confidential severance ledger {hr_secret}")
        })),
    )
    .await;
    assert_eq!(st_hrm, StatusCode::CREATED);

    // --- Validation Checks ---
    let (st_short, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/search?q=a",
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(st_short, StatusCode::BAD_REQUEST);

    let (st_missing, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/search",
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(st_missing, StatusCode::BAD_REQUEST);

    let (st_bad_scope, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/search?q=shader&scope=invalid",
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(st_bad_scope, StatusCode::BAD_REQUEST);

    // --- Full-text + prefix search across all categories ---
    let (st_search, _, body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q=shader+{unique}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(st_search, StatusCode::OK);
    assert_eq!(body["items"].as_array().unwrap().len(), 1);
    assert_eq!(body["items"][0]["id"].as_str().unwrap(), pub_item_id);
    assert_eq!(body["comments"].as_array().unwrap().len(), 1);
    assert_eq!(body["comments"][0]["id"].as_str().unwrap(), pub_comment_id);
    assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    assert_eq!(body["messages"][0]["id"].as_str().unwrap(), pub_msg_id);
    assert_eq!(body["total_hits"].as_u64().unwrap(), 3);

    // Prefix / build version search (v0.9.1) via escaped ILIKE fallback
    let (st_prefix, _, prefix_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q=v0.9.1&board_id={pub_board_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(st_prefix, StatusCode::OK);
    assert_eq!(prefix_body["items"].as_array().unwrap().len(), 1);
    assert_eq!(prefix_body["items"][0]["id"].as_str().unwrap(), pub_item_id);

    // Include archived toggle (items + comments on archived items)
    let (_, _, arch_hidden_comments) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q=zeppelin+{unique}&scope=comments&include_archived=false"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(
        arch_hidden_comments["comments"].as_array().unwrap().len(),
        0
    );

    let (_, _, arch_shown_comments) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q=zeppelin+{unique}&scope=comments&include_archived=true"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(arch_shown_comments["comments"].as_array().unwrap().len(), 1);
    assert_eq!(
        arch_shown_comments["comments"][0]["id"].as_str().unwrap(),
        arch_comment_id
    );

    let (_, _, arch_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q=zeppelin+{unique}&scope=items&include_archived=true"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(arch_body["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        arch_body["items"][0]["id"].as_str().unwrap(),
        archived_item_id
    );
    assert!(arch_body["comments"].as_array().unwrap().is_empty());
    assert!(arch_body["messages"].as_array().unwrap().is_empty());

    // Escaped wildcard safety: "100%_" must only match the literal item, not all items!
    let (st_esc, _, esc_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q=100%25_&board_id={pub_board_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(st_esc, StatusCode::OK);
    assert_eq!(esc_body["items"].as_array().unwrap().len(), 1);
    assert_eq!(esc_body["items"][0]["id"].as_str().unwrap(), wild_item_id);

    // --- Soft-deleted redaction ---
    let (_, _, ghost_c) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q=ghosttoken+{unique}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(ghost_c["total_hits"].as_u64().unwrap(), 0);

    let (_, _, ghost_m) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q=ghostnote+{unique}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(ghost_m["total_hits"].as_u64().unwrap(), 0);

    // --- Confidential HR Board Isolation ---
    // HR member sees all 3 HR hits (item + comment + message)
    let (st_hr_s, _, hr_s_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q={hr_secret}"),
        Some(&hr_member_cookie),
        None,
    )
    .await;
    assert_eq!(st_hr_s, StatusCode::OK);
    assert_eq!(hr_s_body["items"].as_array().unwrap().len(), 1);
    assert_eq!(hr_s_body["comments"].as_array().unwrap().len(), 1);
    assert_eq!(hr_s_body["messages"].as_array().unwrap().len(), 1);
    assert_eq!(hr_s_body["total_hits"].as_u64().unwrap(), 3);

    // Org Owner retains break-glass visibility
    let (st_own_hr, _, own_hr_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q={hr_secret}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(st_own_hr, StatusCode::OK);
    assert_eq!(own_hr_body["total_hits"].as_u64().unwrap(), 3);

    // Non-HR Org Admin MUST see ZERO HR hits, ZERO comments, ZERO messages!
    let (st_adm_hr, _, adm_hr_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q={hr_secret}"),
        Some(&non_hr_admin_cookie),
        None,
    )
    .await;
    assert_eq!(st_adm_hr, StatusCode::OK);
    assert_eq!(adm_hr_body["total_hits"].as_u64().unwrap(), 0);
    assert!(adm_hr_body["items"].as_array().unwrap().is_empty());
    assert!(adm_hr_body["comments"].as_array().unwrap().is_empty());
    assert!(adm_hr_body["messages"].as_array().unwrap().is_empty());

    // Non-HR Admin passing HR board_id explicitly MUST receive 404 Not Found
    let (st_adm_board, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q={hr_secret}&board_id={hr_board_id}"),
        Some(&non_hr_admin_cookie),
        None,
    )
    .await;
    assert_eq!(st_adm_board, StatusCode::NOT_FOUND);

    // --- Cross-Tenant Isolation ---
    let (st_tb_s, _, tb_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q={unique}"),
        Some(&tenant_b_cookie),
        None,
    )
    .await;
    assert_eq!(st_tb_s, StatusCode::OK);
    assert_eq!(tb_body["total_hits"].as_u64().unwrap(), 0);

    let (st_tb_board, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/search?q=shader&board_id={pub_board_id}"),
        Some(&tenant_b_cookie),
        None,
    )
    .await;
    assert_eq!(st_tb_board, StatusCode::NOT_FOUND);
}
