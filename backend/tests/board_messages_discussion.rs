use ashlar_pm::{
    build_router, connect_db,
    demo::{seed_demo_workspace_if_needed, DEMO_USER_EMAIL, DEMO_USER_PASSWORD},
    run_migrations, AppState,
};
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

    build_router(
        AppState::new(
            pool,
            "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
        )
        .with_seed_demo_data(true),
    )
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

async fn invite_user(
    app: &Router,
    owner_cookie: &str,
    label: &str,
    role: &str,
) -> (String, String) {
    let unique = Uuid::new_v4().simple().to_string();
    let (st_inv, _, inv) = send_json(
        app,
        Method::POST,
        "/api/v1/org/invites",
        Some(owner_cookie),
        Some(json!({
            "email": format!("{label}+{unique}@example.com"),
            "role": role
        })),
    )
    .await;
    assert_eq!(st_inv, StatusCode::CREATED);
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
async fn board_messages_pinning_replies_edit_delete_promote_and_hr_isolation() {
    let app = setup_app().await;
    let (owner_cookie, _owner_id, org_board_id) = register_tenant(&app, "m5_disc_owner").await;
    let (eng_admin_cookie, _eng_admin_id) =
        invite_user(&app, &owner_cookie, "disc_admin", "admin").await;
    let (member_cookie, member_id) =
        invite_user(&app, &owner_cookie, "disc_member", "member").await;
    let (hr_lead_cookie, hr_lead_id) =
        invite_user(&app, &owner_cookie, "disc_hr_lead", "member").await;

    // Member cannot create a pinned note on org board (403 Forbidden).
    let (pin_forbid, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{org_board_id}/messages"),
        Some(&member_cookie),
        Some(json!({
            "title": "Unauthorized pin",
            "body": "Trying to pin without manager access",
            "is_pinned": true
        })),
    )
    .await;
    assert_eq!(pin_forbid, StatusCode::FORBIDDEN);

    // Member posts a normal top-level note mentioning eng_admin? Actually let's post a note.
    let (m1_st, _, msg1) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{org_board_id}/messages"),
        Some(&member_cookie),
        Some(json!({
            "title": "Shader pipeline idea",
            "body": "Initial draft of async shader warm-up plan."
        })),
    )
    .await;
    assert_eq!(m1_st, StatusCode::CREATED);
    let msg1_id = msg1["id"].as_str().unwrap().to_string();

    // Owner posts a second top-level note and pins it (should sort ahead of msg1).
    let (m2_st, _, msg2) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{org_board_id}/messages"),
        Some(&owner_cookie),
        Some(json!({
            "title": "Release freeze schedule",
            "body": "Freeze is Friday 16:00 UTC.",
            "is_pinned": true,
            "mentioned_user_ids": [member_id]
        })),
    )
    .await;
    assert_eq!(m2_st, StatusCode::CREATED);
    let msg2_id = msg2["id"].as_str().unwrap().to_string();

    // Member replies to msg2 (single-level reply -> 201).
    let (r1_st, _, reply1) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{org_board_id}/messages"),
        Some(&member_cookie),
        Some(json!({
            "parent_message_id": msg2_id,
            "body": "Acknowledged, QA pass starts Thursday."
        })),
    )
    .await;
    assert_eq!(r1_st, StatusCode::CREATED);
    let reply1_id = reply1["id"].as_str().unwrap().to_string();

    // Replying to a reply is rejected (400 Bad Request).
    let (r2_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{org_board_id}/messages"),
        Some(&owner_cookie),
        Some(json!({
            "parent_message_id": reply1_id,
            "body": "Nested reply should fail"
        })),
    )
    .await;
    assert_eq!(r2_st, StatusCode::BAD_REQUEST);

    // Member edits msg1 -> records immutable 'edited' revision.
    let (e1_st, _, edited1) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/board-messages/{msg1_id}"),
        Some(&member_cookie),
        Some(json!({
            "body": "Refined async shader warm-up plan ready to promote."
        })),
    )
    .await;
    assert_eq!(e1_st, StatusCode::OK);
    assert!(edited1["edited_at"].is_string());

    // Promote msg1 into a board card -> 201 Created.
    let (p1_st, _, promoted) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/board-messages/{msg1_id}/promote"),
        Some(&owner_cookie),
        Some(json!({
            "priority": "high",
            "assignee_user_id": member_id
        })),
    )
    .await;
    assert_eq!(p1_st, StatusCode::CREATED);
    let promoted_item_id = promoted["item"]["id"].as_str().unwrap().to_string();
    assert_eq!(promoted["message"]["promoted_item_id"], promoted_item_id);
    assert_eq!(promoted["item"]["title"], "Shader pipeline idea");

    // Re-promoting the same message returns 409 Conflict.
    let (p2_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/board-messages/{msg1_id}/promote"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(p2_st, StatusCode::CONFLICT);

    // Soft-delete reply1 with moderation reason.
    let (d1_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/board-messages/{reply1_id}"),
        Some(&owner_cookie),
        Some(json!({ "reason": "off_topic" })),
    )
    .await;
    assert_eq!(d1_st, StatusCode::NO_CONTENT);

    // Promoting a deleted message returns 409 Conflict.
    let (p_del_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/board-messages/{reply1_id}/promote"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(p_del_st, StatusCode::CONFLICT);

    // GET /api/v1/boards/:id/messages returns pinned msg2 first, nested redacted reply1, then msg1.
    let (list_st, _, threads) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{org_board_id}/messages"),
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(list_st, StatusCode::OK);
    let arr = threads.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["id"], msg2_id);
    assert_eq!(arr[0]["is_pinned"], true);
    assert_eq!(arr[0]["replies"].as_array().unwrap().len(), 1);
    assert_eq!(arr[0]["replies"][0]["is_deleted"], true);
    assert_eq!(arr[0]["replies"][0]["body"], "");
    assert_eq!(arr[1]["id"], msg1_id);
    assert_eq!(arr[1]["promoted_item_id"], promoted_item_id);

    // Audit log captured created/edited/deleted board_message revisions.
    let (audit_st, _, audit) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{org_board_id}/communication-audit?entity_type=board_message"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(audit_st, StatusCode::OK);
    let revs = audit["revisions"].as_array().unwrap();
    assert!(revs.iter().any(|r| r["entity_id"] == msg1_id
        && r["action"] == "edited"
        && r["previous_body"] == "Initial draft of async shader warm-up plan."));
    assert!(revs.iter().any(|r| r["entity_id"] == reply1_id
        && r["action"] == "deleted"
        && r["previous_body"] == "Acknowledged, QA pass starts Thursday."
        && r["reason"] == "off_topic"));

    // Confidential HR board discussion isolation against non-HR org admin.
    let (_, _, hr_team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "People & HR",
            "leader_user_id": hr_lead_id
        })),
    )
    .await;
    let hr_team_id = hr_team["id"].as_str().unwrap().to_string();

    let (_, _, hr_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_cookie),
        Some(json!({
            "name": "HR Private Notes",
            "visibility": "restricted",
            "allowed_team_ids": [hr_team_id]
        })),
    )
    .await;
    let hr_board_id = hr_board["id"].as_str().unwrap().to_string();

    // HR Lead posts & pins a confidential HR note (allowed via restricted-board leader autonomy).
    let (hr_msg_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/messages"),
        Some(&hr_lead_cookie),
        Some(json!({
            "title": "Compensation review policy",
            "body": "Confidential comp band adjustments.",
            "is_pinned": true
        })),
    )
    .await;
    assert_eq!(hr_msg_st, StatusCode::CREATED);

    // Non-HR admin gets 404 on HR messages and zero board.message_posted notifications for HR board.
    let (admin_hr_st, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/messages"),
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert_eq!(admin_hr_st, StatusCode::NOT_FOUND);

    let (_, _, admin_notifs) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications",
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert!(!admin_notifs["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["payload"]["board_id"] == hr_board_id));
}

#[tokio::test]
async fn demo_workspace_seeds_board_notes_replies_and_edited_audit_trail() {
    let database_url = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    });
    let pool = connect_db(&database_url)
        .await
        .expect("connect to test postgres");
    run_migrations(&pool).await.expect("run migrations");
    seed_demo_workspace_if_needed(&pool)
        .await
        .expect("seed demo workspace");

    let app = build_router(
        AppState::new(
            pool,
            "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
        )
        .with_seed_demo_data(true),
    );

    let (login_st, cookie_opt, _) = send_json(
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
    assert_eq!(login_st, StatusCode::OK);
    let owner_cookie = cookie_opt.unwrap();

    // Reset demo data to ensure fresh Milestone 5 seeded notes and revisions.
    let (reset_st, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/demo/reset",
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(reset_st, StatusCode::OK);

    let (_, _, boards) = send_json(
        &app,
        Method::GET,
        "/api/v1/boards",
        Some(&owner_cookie),
        None,
    )
    .await;
    let board_arr = boards.as_array().unwrap();
    let game_board_id = board_arr
        .iter()
        .find(|b| b["name"].as_str().unwrap().contains("Clockwork Orchard"))
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let hr_board_id = board_arr
        .iter()
        .find(|b| b["name"].as_str().unwrap().contains("HR"))
        .unwrap()["id"]
        .as_str()
        .unwrap();

    // Game Dev board has pinned note + reply + unpromoted note, plus edited comment revision trail.
    let (gm_st, _, game_msgs) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{game_board_id}/messages"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(gm_st, StatusCode::OK);
    let gm_arr = game_msgs.as_array().unwrap();
    assert!(gm_arr.len() >= 2);
    assert_eq!(gm_arr[0]["is_pinned"], true);
    assert!(!gm_arr[0]["replies"].as_array().unwrap().is_empty());

    let (_, _, game_audit) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{game_board_id}/communication-audit"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert!(game_audit["revisions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["entity_type"] == "item_comment" && r["action"] == "edited"));

    // HR board has confidential pinned note + reply + edited HR comment revision trail.
    let (hm_st, _, hr_msgs) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/messages"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(hm_st, StatusCode::OK);
    let hm_arr = hr_msgs.as_array().unwrap();
    assert_eq!(hm_arr.len(), 1);
    assert_eq!(hm_arr[0]["is_pinned"], true);
    assert_eq!(hm_arr[0]["replies"].as_array().unwrap().len(), 1);

    let (_, _, hr_audit) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/communication-audit"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert!(hr_audit["revisions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["entity_type"] == "item_comment" && r["action"] == "edited"));
}

#[tokio::test]
async fn board_message_title_audit_and_restricted_promote_assignee_guard() {
    let app = setup_app().await;
    let (owner_cookie, _owner_id, org_board_id) = register_tenant(&app, "m5_hardening_owner").await;
    let (eng_admin_cookie, eng_admin_id) =
        invite_user(&app, &owner_cookie, "hardening_eng_admin", "admin").await;
    let (hr_lead_cookie, hr_lead_id) =
        invite_user(&app, &owner_cookie, "hardening_hr_lead", "member").await;

    // 1. Title audit trail: create titled note -> edit title only -> delete with reason.
    let (create_st, _, created_msg) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{org_board_id}/messages"),
        Some(&owner_cookie),
        Some(json!({
            "title": "Abusive initial title",
            "body": "Innocent body text"
        })),
    )
    .await;
    assert_eq!(create_st, StatusCode::CREATED);
    let msg_id = created_msg["id"].as_str().unwrap().to_string();

    let (edit_st, _, edited_msg) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/board-messages/{msg_id}"),
        Some(&owner_cookie),
        Some(json!({
            "title": "Sanitized title"
        })),
    )
    .await;
    assert_eq!(edit_st, StatusCode::OK);
    assert_eq!(edited_msg["title"], "Sanitized title");

    let (del_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/board-messages/{msg_id}"),
        Some(&owner_cookie),
        Some(json!({ "reason": "hr_review" })),
    )
    .await;
    assert_eq!(del_st, StatusCode::NO_CONTENT);

    let (audit_st, _, audit) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{org_board_id}/communication-audit?entity_id={msg_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(audit_st, StatusCode::OK);
    let revs = audit["revisions"].as_array().unwrap();
    assert!(revs.iter().any(|r| r["action"] == "created"
        && r["reason"]
            .as_str()
            .unwrap_or("")
            .contains("Abusive initial title")));
    assert!(revs.iter().any(|r| r["action"] == "edited"
        && r["reason"]
            .as_str()
            .unwrap_or("")
            .contains("Abusive initial title")
        && r["reason"]
            .as_str()
            .unwrap_or("")
            .contains("Sanitized title")));
    assert!(revs.iter().any(|r| r["action"] == "deleted"
        && r["reason"].as_str().unwrap_or("").contains("hr_review")
        && r["reason"]
            .as_str()
            .unwrap_or("")
            .contains("Sanitized title")));

    // 2. Restricted HR board promotion rejects assigning a non-HR admin and leaks zero notifications.
    let (_, _, hr_team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "HR Confidential",
            "leader_user_id": hr_lead_id
        })),
    )
    .await;
    let hr_team_id = hr_team["id"].as_str().unwrap().to_string();

    let (_, _, hr_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_cookie),
        Some(json!({
            "name": "HR Cases",
            "visibility": "restricted",
            "allowed_team_ids": [hr_team_id]
        })),
    )
    .await;
    let hr_board_id = hr_board["id"].as_str().unwrap().to_string();

    let (hr_note_st, _, hr_note) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/messages"),
        Some(&hr_lead_cookie),
        Some(json!({
            "title": "Confidential investigation #42",
            "body": "Follow up with legal."
        })),
    )
    .await;
    assert_eq!(hr_note_st, StatusCode::CREATED);
    let hr_note_id = hr_note["id"].as_str().unwrap().to_string();

    // Attempting to assign unauthorized non-HR admin on promote is rejected (400 Bad Request).
    let (bad_promote_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/board-messages/{hr_note_id}/promote"),
        Some(&hr_lead_cookie),
        Some(json!({
            "assignee_user_id": eng_admin_id
        })),
    )
    .await;
    assert_eq!(bad_promote_st, StatusCode::BAD_REQUEST);

    let (_, _, admin_notifs) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications",
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert!(!admin_notifs["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["payload"]["board_id"] == hr_board_id));

    // Promoting with authorized HR Lead assignee succeeds (201 Created).
    let (ok_promote_st, _, promoted) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/board-messages/{hr_note_id}/promote"),
        Some(&hr_lead_cookie),
        Some(json!({
            "assignee_user_id": hr_lead_id
        })),
    )
    .await;
    assert_eq!(ok_promote_st, StatusCode::CREATED);
    assert_eq!(promoted["item"]["assignee_user_id"], hr_lead_id);
}
