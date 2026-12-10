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

async fn invite_and_join(app: &Router, owner_cookie: &str, label: &str) -> (String, String) {
    let unique = Uuid::new_v4().simple().to_string();
    let email = format!("{label}+{unique}@example.com");
    let (st, _, inv) = send_json(
        app,
        Method::POST,
        "/api/v1/org/invites",
        Some(owner_cookie),
        Some(json!({ "email": email, "role": "member" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let token = inv["plaintext_token"].as_str().unwrap();

    let (acc_st, cookie, body) = send_json(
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
    assert_eq!(acc_st, StatusCode::CREATED);
    (
        cookie.unwrap(),
        body["user"]["id"].as_str().unwrap().to_string(),
    )
}

#[tokio::test]
async fn team_leader_autonomy_triage_queue_and_calm_notifications() {
    let app = setup_app().await;
    let (owner_cookie, _owner_id, board_id) = register_tenant(&app, "studio_owner").await;
    let (leader_cookie, leader_id) = invite_and_join(&app, &owner_cookie, "lead_dev").await;
    let (dev_cookie, dev_id) = invite_and_join(&app, &owner_cookie, "gameplay_dev").await;

    // Regular member cannot create teams
    let (forbid_team, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&leader_cookie),
        Some(json!({ "name": "Unauthorized Team" })),
    )
    .await;
    assert_eq!(forbid_team, StatusCode::FORBIDDEN);

    // Owner creates Gameplay team with lead_dev as leader -> atomically added to team_members & notified
    let (team_st, _, gameplay_team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "Gameplay",
            "description": "Core loop & physics",
            "leader_user_id": leader_id
        })),
    )
    .await;
    assert_eq!(team_st, StatusCode::CREATED);
    let gameplay_team_id = gameplay_team["id"].as_str().unwrap().to_string();
    assert_eq!(gameplay_team["leader_user_id"], leader_id);
    assert_eq!(gameplay_team["members"].as_array().unwrap().len(), 1);
    assert_eq!(gameplay_team["members"][0]["user_id"], leader_id);

    // Duplicate team name (case-insensitive) -> 409 Conflict
    let (dup_st, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({ "name": "gameplay" })),
    )
    .await;
    assert_eq!(dup_st, StatusCode::CONFLICT);

    // Owner creates a second team (Art) without leader
    let (art_st, _, art_team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({ "name": "Art" })),
    )
    .await;
    assert_eq!(art_st, StatusCode::CREATED);
    let art_team_id = art_team["id"].as_str().unwrap().to_string();

    // Leader received team.leader_assigned notification
    let (_, _, leader_notifs) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications?unread_only=true",
        Some(&leader_cookie),
        None,
    )
    .await;
    assert_eq!(leader_notifs["unread_count"], 1);
    assert_eq!(
        leader_notifs["notifications"][0]["event_type"],
        "team.leader_assigned"
    );

    // Team Leader (org role 'member') CAN add gameplay_dev to their own team (Gameplay)
    let (add_ok, _, updated_team) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/teams/{gameplay_team_id}/members"),
        Some(&leader_cookie),
        Some(json!({ "user_id": dev_id })),
    )
    .await;
    assert_eq!(add_ok, StatusCode::CREATED);
    assert_eq!(updated_team["members"].as_array().unwrap().len(), 2);

    // Team Leader CANNOT add members to a different team (Art) or access org admin routes
    let (add_other_forbid, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/teams/{art_team_id}/members"),
        Some(&leader_cookie),
        Some(json!({ "user_id": dev_id })),
    )
    .await;
    assert_eq!(add_other_forbid, StatusCode::FORBIDDEN);

    let (org_admin_forbid, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/org/invites",
        Some(&leader_cookie),
        None,
    )
    .await;
    assert_eq!(org_admin_forbid, StatusCode::FORBIDDEN);

    // Create an unassigned item routed to Gameplay team
    let (item_st, _, item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "item_type": "bug",
            "title": "Physics jitter on sloped bridge",
            "priority": "high",
            "assignee_team_id": gameplay_team_id
        })),
    )
    .await;
    assert_eq!(item_st, StatusCode::CREATED);
    let item_id = item["id"].as_str().unwrap().to_string();

    // Item appears in Gameplay Team Triage Queue
    let (triage_st, _, triage) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/teams/{gameplay_team_id}/triage"),
        Some(&leader_cookie),
        None,
    )
    .await;
    assert_eq!(triage_st, StatusCode::OK);
    assert_eq!(triage.as_array().unwrap().len(), 1);
    assert_eq!(triage[0]["id"], item_id);

    // Leader has an unread team.task_unassigned notification with structured payload
    let (_, _, leader_notifs_after) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications?unread_only=true",
        Some(&leader_cookie),
        None,
    )
    .await;
    assert_eq!(leader_notifs_after["unread_count"], 2);
    let unassigned_notif = leader_notifs_after["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["event_type"] == "team.task_unassigned")
        .expect("team.task_unassigned notification");
    assert_eq!(unassigned_notif["item_id"], item_id);
    assert_eq!(unassigned_notif["payload"]["team_name"], "Gameplay");
    assert_eq!(unassigned_notif["payload"]["board_id"], board_id);

    // Leader assigns the item to gameplay_dev ->
    // 1. Leaves Team Triage Queue
    // 2. Auto-clears leader's unread team.task_unassigned notification
    // 3. Notifies gameplay_dev with item.assigned
    let (assign_st, _, assigned_item) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/items/{item_id}"),
        Some(&leader_cookie),
        Some(json!({ "assignee_user_id": dev_id })),
    )
    .await;
    assert_eq!(assign_st, StatusCode::OK);
    assert_eq!(assigned_item["assignee_user_id"], dev_id);
    assert_eq!(assigned_item["assignee_team_id"], gameplay_team_id);

    let (_, _, triage_empty) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/teams/{gameplay_team_id}/triage"),
        Some(&leader_cookie),
        None,
    )
    .await;
    assert_eq!(triage_empty.as_array().unwrap().len(), 0);

    let (_, _, leader_notifs_cleared) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications?unread_only=true",
        Some(&leader_cookie),
        None,
    )
    .await;
    // Only the earlier team.leader_assigned remains unread; team.task_unassigned was auto-read!
    assert_eq!(leader_notifs_cleared["unread_count"], 1);
    assert_eq!(
        leader_notifs_cleared["notifications"][0]["event_type"],
        "team.leader_assigned"
    );

    let (_, _, dev_notifs) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications?unread_only=true",
        Some(&dev_cookie),
        None,
    )
    .await;
    assert_eq!(dev_notifs["unread_count"], 1);
    assert_eq!(
        dev_notifs["notifications"][0]["event_type"],
        "item.assigned"
    );

    // Mark all read for dev
    let (read_all_st, _, read_all_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/notifications/read-all",
        Some(&dev_cookie),
        None,
    )
    .await;
    assert_eq!(read_all_st, StatusCode::OK);
    assert_eq!(read_all_body["updated"], 1);

    // Notification preferences: leader disables in_app_enabled for team.task_unassigned
    let (pref_st, _, prefs) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/notifications/preferences",
        Some(&leader_cookie),
        Some(json!({
            "event_type": "team.task_unassigned",
            "in_app_enabled": false,
            "email_enabled": true,
            "chat_enabled": true
        })),
    )
    .await;
    assert_eq!(pref_st, StatusCode::OK);
    let task_pref = prefs
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["event_type"] == "team.task_unassigned")
        .unwrap();
    assert_eq!(task_pref["in_app_enabled"], false);
    assert_eq!(task_pref["email_enabled"], true);
    assert_eq!(task_pref["chat_enabled"], true);

    // Promoting a feedback entry directly to Gameplay team respects in_app_enabled=false
    // (no new in-app notification for leader, but organization_events still records it!)
    let (_, _, fb) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/feedback"),
        Some(&owner_cookie),
        Some(json!({ "summary": "Player stuck in orchard mill" })),
    )
    .await;
    let fb_id = fb["id"].as_str().unwrap();

    let (prom_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/feedback/{fb_id}/promote"),
        Some(&owner_cookie),
        Some(json!({ "assignee_team_id": gameplay_team_id })),
    )
    .await;
    assert_eq!(prom_st, StatusCode::CREATED);

    let (_, _, leader_notifs_still_1) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications?unread_only=true",
        Some(&leader_cookie),
        None,
    )
    .await;
    assert_eq!(leader_notifs_still_1["unread_count"], 1);

    // Verify organization_events recorded both team.task_unassigned events + item.assigned + team.leader_assigned
    let (_, _, events_resp) = send_json(
        &app,
        Method::GET,
        "/api/v1/org/events?after_seq=0&limit=50",
        Some(&owner_cookie),
        None,
    )
    .await;
    let ev_types: Vec<&str> = events_resp["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["event_type"].as_str().unwrap())
        .collect();
    assert!(ev_types.contains(&"team.leader_assigned"));
    assert!(ev_types.contains(&"item.assigned"));
    assert_eq!(
        ev_types
            .iter()
            .filter(|&&t| t == "team.task_unassigned")
            .count(),
        2
    );

    // Removing the team leader from team_members clears leader_user_id atomically
    let (rem_leader_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/teams/{gameplay_team_id}/members/{leader_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(rem_leader_st, StatusCode::NO_CONTENT);

    let (_, _, teams_after) = send_json(
        &app,
        Method::GET,
        "/api/v1/teams",
        Some(&owner_cookie),
        None,
    )
    .await;
    let gp = teams_after
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == gameplay_team_id)
        .unwrap();
    assert!(gp["leader_user_id"].is_null());

    // Cross-tenant isolation: Org B cannot triage Org A's team or assign Org A's team
    let (other_cookie, _, other_board_id) = register_tenant(&app, "other_org").await;
    let (cross_triage, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/teams/{gameplay_team_id}/triage"),
        Some(&other_cookie),
        None,
    )
    .await;
    assert_eq!(cross_triage, StatusCode::NOT_FOUND);

    let (cross_assign, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{other_board_id}/items"),
        Some(&other_cookie),
        Some(json!({
            "title": "Cross tenant team bind",
            "assignee_team_id": gameplay_team_id
        })),
    )
    .await;
    assert_eq!(cross_assign, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn deleting_sole_board_team_is_blocked_and_archiving_clears_triage_notification() {
    let app = setup_app().await;
    let (owner_cookie, owner_id, board_id) = register_tenant(&app, "hardening_owner").await;
    let (leader_cookie, leader_id) = invite_and_join(&app, &owner_cookie, "hardening_leader").await;

    // Create two teams; lead team_a by leader
    let (t1_st, _, team_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "Restricted Ops",
            "leader_user_id": leader_id
        })),
    )
    .await;
    assert_eq!(t1_st, StatusCode::CREATED);
    let team_a_id = team_a["id"].as_str().unwrap().to_string();

    let (t2_st, _, team_b) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "Backup Ops",
            "leader_user_id": owner_id
        })),
    )
    .await;
    assert_eq!(t2_st, StatusCode::CREATED);
    let team_b_id = team_b["id"].as_str().unwrap().to_string();

    // Restrict board exclusively to team_a
    let (patch_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/boards/{board_id}"),
        Some(&owner_cookie),
        Some(json!({ "allowed_team_ids": [team_a_id] })),
    )
    .await;
    assert_eq!(patch_st, StatusCode::OK);

    // Deleting sole team granting access to a restricted board must return 409 Conflict
    let (del_blocked, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/teams/{team_a_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(del_blocked, StatusCode::CONFLICT);

    // Create an unassigned item for team_a -> leader gets unread team.task_unassigned notification
    let (item_st, _, created_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "title": "Unclaimed restricted task",
            "assignee_team_id": team_a_id
        })),
    )
    .await;
    assert_eq!(item_st, StatusCode::CREATED);
    let item_id = created_item["id"].as_str().unwrap();

    let (_, _, notifs_before) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications?unread_only=true",
        Some(&leader_cookie),
        None,
    )
    .await;
    let triage_before = notifs_before["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["event_type"] == "team.task_unassigned")
        .count();
    assert_eq!(triage_before, 1);

    // Archiving that unassigned team item clears the leader's unread team.task_unassigned notification
    let (arch_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{item_id}/archive"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(arch_st, StatusCode::OK);

    let (_, _, notifs_after) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications?unread_only=true",
        Some(&leader_cookie),
        None,
    )
    .await;
    let triage_after = notifs_after["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["event_type"] == "team.task_unassigned")
        .count();
    assert_eq!(triage_after, 0);

    // Once team_b also has access to the restricted board, deleting team_a succeeds cleanly
    let (add_b_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/boards/{board_id}"),
        Some(&owner_cookie),
        Some(json!({ "allowed_team_ids": [team_a_id, team_b_id] })),
    )
    .await;
    assert_eq!(add_b_st, StatusCode::OK);

    let (del_ok, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/teams/{team_a_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(del_ok, StatusCode::NO_CONTENT);
}
