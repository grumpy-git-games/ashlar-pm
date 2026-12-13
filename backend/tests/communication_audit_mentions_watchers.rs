use ashlar_pm::{build_router, connect_db, run_migrations, AppState};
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

async fn setup_app() -> (Router, PgPool) {
    let database_url = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    });
    let pool = connect_db(&database_url)
        .await
        .expect("connect to test postgres");
    run_migrations(&pool).await.expect("run migrations");

    let app = build_router(AppState::new(
        pool.clone(),
        "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
    ));
    (app, pool)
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
async fn comment_edit_soft_delete_card_delete_and_immutability_trigger() {
    let (app, pool) = setup_app().await;
    let (owner_cookie, owner_id, board_id) = register_tenant(&app, "m5_owner").await;
    let (member_cookie, member_id) = invite_user(&app, &owner_cookie, "m5_member", "member").await;

    // Create item assigned to member (auto-subscribes member to item_watchers).
    let (st, _, item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "title": "Investigate memory leak",
            "assignee_user_id": member_id
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let item_id = item["id"].as_str().unwrap().to_string();

    // Verify member was auto-subscribed as watcher on assignment.
    let (w_st, _, watchers) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/items/{item_id}/watchers"),
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(w_st, StatusCode::OK);
    assert_eq!(watchers["is_watching"], true);
    assert_eq!(watchers["watchers"].as_array().unwrap().len(), 1);

    // Member posts a comment.
    let (c_st, _, comment) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{item_id}/comments"),
        Some(&member_cookie),
        Some(json!({ "body": "Initial abusive draft text" })),
    )
    .await;
    assert_eq!(c_st, StatusCode::CREATED);
    let comment_id = comment["id"].as_str().unwrap().to_string();
    assert_eq!(comment["is_deleted"], false);
    assert!(comment["edited_at"].is_null());

    // Owner cannot edit member's comment (403 Forbidden).
    let (forbid_edit, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/comments/{comment_id}"),
        Some(&owner_cookie),
        Some(json!({ "body": "Owner trying to edit" })),
    )
    .await;
    assert_eq!(forbid_edit, StatusCode::FORBIDDEN);

    // Member edits their own comment to cover up original text.
    let (edit_st, _, edited) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/comments/{comment_id}"),
        Some(&member_cookie),
        Some(json!({ "body": "Polite edited comment text" })),
    )
    .await;
    assert_eq!(edit_st, StatusCode::OK);
    assert_eq!(edited["body"], "Polite edited comment text");
    assert!(edited["edited_at"].is_string());

    // Member soft-deletes their comment with an optional reason.
    let (del_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/comments/{comment_id}"),
        Some(&member_cookie),
        Some(json!({ "reason": "self_removed" })),
    )
    .await;
    assert_eq!(del_st, StatusCode::NO_CONTENT);

    // Editing a soft-deleted comment fails with 409 Conflict.
    let (conflict_edit, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/comments/{comment_id}"),
        Some(&member_cookie),
        Some(json!({ "body": "Edit after delete" })),
    )
    .await;
    assert_eq!(conflict_edit, StatusCode::CONFLICT);

    // Normal comment list returns redacted tombstone (body = "", is_deleted = true).
    let (list_st, _, list_comments) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/items/{item_id}/comments"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(list_st, StatusCode::OK);
    let arr = list_comments.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["id"], comment_id);
    assert_eq!(arr[0]["body"], "");
    assert_eq!(arr[0]["is_deleted"], true);
    assert!(arr[0]["deleted_at"].is_string());

    // Post a second active comment so we can test parent-card hard-delete evidence preservation.
    let (c2_st, _, comment2) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{item_id}/comments"),
        Some(&owner_cookie),
        Some(json!({ "body": "Evidence on card before deletion" })),
    )
    .await;
    assert_eq!(c2_st, StatusCode::CREATED);
    let comment2_id = comment2["id"].as_str().unwrap().to_string();

    // Hard-delete the parent card.
    let (del_item_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/items/{item_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(del_item_st, StatusCode::NO_CONTENT);

    // Regular member cannot read communication audit log (403 Forbidden).
    let (mem_audit_st, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/communication-audit"),
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(mem_audit_st, StatusCode::FORBIDDEN);

    // Owner inspects full communication audit log — all 5 revisions survive card hard-delete!
    let (audit_st, _, audit) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/communication-audit"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(audit_st, StatusCode::OK);
    let revs = audit["revisions"].as_array().unwrap();
    assert_eq!(revs.len(), 5);

    // Verify backward pagination (`before_seq`) pages cleanly from newest to oldest without duplicates.
    let (page1_st, _, page1) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/communication-audit?limit=2"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(page1_st, StatusCode::OK);
    let p1_revs = page1["revisions"].as_array().unwrap();
    assert_eq!(p1_revs.len(), 2);
    let oldest_p1_seq = p1_revs.last().unwrap()["seq"].as_i64().unwrap();

    let (page2_st, _, page2) = send_json(
        &app,
        Method::GET,
        &format!(
            "/api/v1/boards/{board_id}/communication-audit?limit=2&before_seq={oldest_p1_seq}"
        ),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(page2_st, StatusCode::OK);
    let p2_revs = page2["revisions"].as_array().unwrap();
    assert_eq!(p2_revs.len(), 2);
    assert!(p2_revs
        .iter()
        .all(|r| r["seq"].as_i64().unwrap() < oldest_p1_seq));

    // Check comment 1 trail (created -> edited -> deleted)
    let c1_revs: Vec<&Value> = revs
        .iter()
        .filter(|r| r["entity_id"] == comment_id)
        .collect();
    assert_eq!(c1_revs.len(), 3);
    assert!(c1_revs
        .iter()
        .any(|r| r["action"] == "created" && r["new_body"] == "Initial abusive draft text"));
    assert!(c1_revs.iter().any(|r| r["action"] == "edited"
        && r["previous_body"] == "Initial abusive draft text"
        && r["new_body"] == "Polite edited comment text"));
    assert!(c1_revs.iter().any(|r| r["action"] == "deleted"
        && r["previous_body"] == "Polite edited comment text"
        && r["new_body"].is_null()
        && r["reason"] == "self_removed"));

    // Check comment 2 trail (created -> deleted with reason = parent_item_deleted)
    let c2_revs: Vec<&Value> = revs
        .iter()
        .filter(|r| r["entity_id"] == comment2_id)
        .collect();
    assert_eq!(c2_revs.len(), 2);
    assert!(c2_revs.iter().any(|r| r["action"] == "deleted"
        && r["previous_body"] == "Evidence on card before deletion"
        && r["reason"] == "parent_item_deleted"
        && r["actor_user_id"] == owner_id));

    // Verify PostgreSQL BEFORE UPDATE trigger rejects tampering with communication_revisions.
    let first_rev_id = Uuid::parse_str(revs[0]["id"].as_str().unwrap()).unwrap();
    let tamper_err =
        sqlx::query("UPDATE communication_revisions SET new_body = 'tampered' WHERE id = $1")
            .bind(first_rev_id)
            .execute(&pool)
            .await
            .expect_err("immutability trigger must reject manual UPDATE");
    assert!(
        tamper_err
            .to_string()
            .contains("communication_revisions is append-only and immutable"),
        "unexpected trigger error: {tamper_err}"
    );
}

#[tokio::test]
async fn mentions_watchers_dedupe_and_confidential_hr_audit_isolation() {
    let (app, _pool) = setup_app().await;
    let (owner_cookie, owner_id, org_board_id) = register_tenant(&app, "m5_hr_owner").await;
    let (eng_admin_cookie, eng_admin_id) =
        invite_user(&app, &owner_cookie, "eng_admin", "admin").await;
    let (hr_lead_cookie, hr_lead_id) = invite_user(&app, &owner_cookie, "hr_lead", "member").await;
    let (dev_cookie, dev_id) = invite_user(&app, &owner_cookie, "dev_member", "member").await;

    // Create Engineering team (with eng_admin & dev) and HR team (led by hr_lead).
    let (st, _, eng_team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "Engineering",
            "leader_user_id": eng_admin_id
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let eng_team_id = eng_team["id"].as_str().unwrap().to_string();

    let (st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/teams/{eng_team_id}/members"),
        Some(&owner_cookie),
        Some(json!({ "user_id": dev_id })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, _, hr_team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "People & HR",
            "team_type": "Department",
            "leader_user_id": hr_lead_id
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let hr_team_id = hr_team["id"].as_str().unwrap().to_string();

    // Create confidential restricted HR board scoped only to HR team.
    let (st, _, hr_board) = send_json(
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
    assert_eq!(st, StatusCode::CREATED);
    let hr_board_id = hr_board["id"].as_str().unwrap().to_string();

    // Create a sensitive HR card.
    let (st, _, hr_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&hr_lead_cookie),
        Some(json!({
            "title": "Sensitive HR Investigation #1"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let hr_item_id = hr_item["id"].as_str().unwrap().to_string();

    // Owner comments on the HR card attempting to mention hr_lead (authorized),
    // eng_admin (unauthorized admin!), and eng_team (unauthorized team!).
    let (st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{hr_item_id}/comments"),
        Some(&owner_cookie),
        Some(json!({
            "body": "Looping in @hr_lead — must not leak to @eng_admin or @Engineering",
            "mentioned_user_ids": [hr_lead_id, eng_admin_id],
            "mentioned_team_ids": [eng_team_id]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    // hr_lead receives item.mentioned notification.
    let (_, _, hr_notifs) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications?unread_only=true",
        Some(&hr_lead_cookie),
        None,
    )
    .await;
    assert!(hr_notifs["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["event_type"] == "item.mentioned" && n["item_id"] == hr_item_id));

    // eng_admin and dev MUST receive ZERO notifications for the confidential HR card!
    let (_, _, eng_admin_notifs) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications",
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert!(!eng_admin_notifs["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["item_id"] == hr_item_id));

    let (_, _, dev_notifs) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications",
        Some(&dev_cookie),
        None,
    )
    .await;
    assert!(!dev_notifs["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["item_id"] == hr_item_id));

    // Non-HR org admin CANNOT read HR board's communication audit (404 Not Found).
    let (eng_audit_st, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/communication-audit"),
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert_eq!(eng_audit_st, StatusCode::NOT_FOUND);

    // HR Lead (leader of HR team on restricted board) CAN read HR communication audit (200 OK).
    let (hr_audit_st, _, hr_audit) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/communication-audit"),
        Some(&hr_lead_cookie),
        None,
    )
    .await;
    assert_eq!(hr_audit_st, StatusCode::OK);
    assert_eq!(hr_audit["revisions"].as_array().unwrap().len(), 1);

    // Verify watcher toggle & mention+watcher deduplication on org board.
    let (st, _, org_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{org_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({ "title": "Watch & mention dedupe test" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let org_item_id = org_item["id"].as_str().unwrap().to_string();

    // dev manually watches the card.
    let (w_st, _, w_resp) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{org_item_id}/watch"),
        Some(&dev_cookie),
        None,
    )
    .await;
    assert_eq!(w_st, StatusCode::OK);
    assert_eq!(w_resp["is_watching"], true);

    // owner comments AND mentions dev (who is also watching) AND mentions owner (self).
    let (c_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{org_item_id}/comments"),
        Some(&owner_cookie),
        Some(json!({
            "body": "Hey @dev_member please take a look",
            "mentioned_user_ids": [dev_id, owner_id]
        })),
    )
    .await;
    assert_eq!(c_st, StatusCode::CREATED);

    // dev gets EXACTLY ONE notification for this card (item.mentioned, not a duplicate comment_added).
    let (_, _, dev_notifs_after) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications?unread_only=true",
        Some(&dev_cookie),
        None,
    )
    .await;
    let for_item: Vec<&Value> = dev_notifs_after["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["item_id"] == org_item_id)
        .collect();
    assert_eq!(for_item.len(), 1);
    assert_eq!(for_item[0]["event_type"], "item.mentioned");

    // owner never gets notified for their own comment/self-mention.
    let (_, _, owner_notifs) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications",
        Some(&owner_cookie),
        None,
    )
    .await;
    assert!(!owner_notifs["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["item_id"] == org_item_id));

    // dev unwatches the card.
    let (unw_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/items/{org_item_id}/watch"),
        Some(&dev_cookie),
        None,
    )
    .await;
    assert_eq!(unw_st, StatusCode::NO_CONTENT);

    let (_, _, watchers_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/items/{org_item_id}/watchers"),
        Some(&dev_cookie),
        None,
    )
    .await;
    assert_eq!(watchers_after["is_watching"], false);
}
