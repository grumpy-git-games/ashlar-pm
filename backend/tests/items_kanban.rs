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

#[tokio::test]
async fn item_crud_and_transactional_column_reordering() {
    let app = setup_app().await;
    let (cookie, board_id) = register_tenant(&app, "kanban").await;

    // Fetch board state to get Backlog and In Progress column IDs
    let (status, _, state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cols = state["columns"].as_array().unwrap();
    let backlog_id = cols[0]["id"].as_str().unwrap().to_string();
    let in_progress_id = cols[1]["id"].as_str().unwrap().to_string();

    // Create 3 items in Backlog (positions 0, 1, 2)
    let mut item_ids = Vec::new();
    for title in ["Card A", "Card B", "Card C"] {
        let (st, _, created) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/boards/{board_id}/items"),
            Some(&cookie),
            Some(json!({
                "column_id": backlog_id,
                "item_type": "bug",
                "title": title,
                "priority": "high",
                "severity": "major",
                "build_version": "0.1.0"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        item_ids.push(created["id"].as_str().unwrap().to_string());
    }

    // Patch Card B
    let (patch_status, _, patched) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/items/{}", item_ids[1]),
        Some(&cookie),
        Some(json!({
            "title": "Card B Updated",
            "priority": "critical"
        })),
    )
    .await;
    assert_eq!(patch_status, StatusCode::OK);
    assert_eq!(patched["title"], "Card B Updated");
    assert_eq!(patched["priority"], "critical");

    // Reorder within Backlog: move Card C (pos 2) -> pos 0 => [C, A, B]
    let (move_same, _, moved_c) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{}/move", item_ids[2]),
        Some(&cookie),
        Some(json!({
            "target_column_id": backlog_id,
            "target_position": 0
        })),
    )
    .await;
    assert_eq!(move_same, StatusCode::OK);
    assert_eq!(moved_c["position"], 0);

    let (_, _, state_after_same) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&cookie),
        None,
    )
    .await;
    let backlog_order: Vec<&str> = state_after_same["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["column_id"].as_str().unwrap() == backlog_id)
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        backlog_order,
        vec![
            item_ids[2].as_str(),
            item_ids[0].as_str(),
            item_ids[1].as_str()
        ]
    );

    // Move Card A across columns: Backlog -> In Progress pos 0
    let (move_cross, _, moved_a) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{}/move", item_ids[0]),
        Some(&cookie),
        Some(json!({
            "target_column_id": in_progress_id,
            "target_position": 0
        })),
    )
    .await;
    assert_eq!(move_cross, StatusCode::OK);
    assert_eq!(moved_a["column_id"], in_progress_id);
    assert_eq!(moved_a["position"], 0);

    let (_, _, state_after_cross) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&cookie),
        None,
    )
    .await;
    let backlog_items: Vec<(String, i64)> = state_after_cross["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["column_id"].as_str().unwrap() == backlog_id)
        .map(|i| {
            (
                i["id"].as_str().unwrap().to_string(),
                i["position"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        backlog_items,
        vec![(item_ids[2].clone(), 0), (item_ids[1].clone(), 1)]
    );

    // Another tenant cannot patch or move Org A's item
    let (other_cookie, _) = register_tenant(&app, "intruder").await;
    let (cross_patch, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/items/{}", item_ids[0]),
        Some(&other_cookie),
        Some(json!({ "title": "Stolen" })),
    )
    .await;
    assert_eq!(cross_patch, StatusCode::NOT_FOUND);

    let (cross_move, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{}/move", item_ids[0]),
        Some(&other_cookie),
        Some(json!({
            "target_column_id": backlog_id,
            "target_position": 0
        })),
    )
    .await;
    assert_eq!(cross_move, StatusCode::NOT_FOUND);
}

async fn invite_with_role(
    app: &Router,
    owner_cookie: &str,
    label: &str,
    role: &str,
) -> (String, String) {
    let unique = Uuid::new_v4().simple().to_string();
    let email = format!("{label}+{unique}@example.com");
    let (st, _, inv) = send_json(
        app,
        Method::POST,
        "/api/v1/org/invites",
        Some(owner_cookie),
        Some(json!({ "email": email, "role": role })),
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
async fn item_delete_enforces_owner_admin_or_assigned_team_leader() {
    let app = setup_app().await;
    let (owner_cookie, board_id) = register_tenant(&app, "del-owner").await;
    let (admin_cookie, _) = invite_with_role(&app, &owner_cookie, "del-admin", "admin").await;
    let (lead_a_cookie, lead_a_id) =
        invite_with_role(&app, &owner_cookie, "del-lead-a", "member").await;
    let (lead_b_cookie, lead_b_id) =
        invite_with_role(&app, &owner_cookie, "del-lead-b", "member").await;
    let (member_cookie, member_id) =
        invite_with_role(&app, &owner_cookie, "del-member", "member").await;

    // Create Team A (led by lead_a, with regular member) and Team B (led by lead_b)
    let (st, _, team_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "Gameplay",
            "leader_user_id": lead_a_id
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let team_a_id = team_a["id"].as_str().unwrap().to_string();

    let (st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/teams/{team_a_id}/members"),
        Some(&owner_cookie),
        Some(json!({ "user_id": member_id })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, _, team_b) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "Audio",
            "leader_user_id": lead_b_id
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let _team_b_id = team_b["id"].as_str().unwrap().to_string();

    // Create 3 cards: unassigned, assigned to Team A, and another assigned to Team A for admin/owner tests
    let (st, _, card_unassigned) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "item_type": "task",
            "title": "Unassigned card"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let unassigned_id = card_unassigned["id"].as_str().unwrap().to_string();

    let (st, _, card_team_a_1) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "item_type": "task",
            "title": "Team A card 1",
            "assignee_team_id": team_a_id
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let team_a_card_1 = card_team_a_1["id"].as_str().unwrap().to_string();

    let (st, _, card_team_a_2) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "item_type": "task",
            "title": "Team A card 2",
            "assignee_team_id": team_a_id
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let team_a_card_2 = card_team_a_2["id"].as_str().unwrap().to_string();

    // Regular member CANNOT delete unassigned or Team A card (even though they belong to Team A)
    let (st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/items/{unassigned_id}"),
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/items/{team_a_card_1}"),
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Regular member CAN still archive and unarchive cards
    let (st, _, archived) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{team_a_card_1}/archive"),
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(archived["archived_at"].is_string());

    let (st, _, unarchived) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{team_a_card_1}/restore"),
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(unarchived["archived_at"].is_null());

    // Team B leader CANNOT delete Team A card or unassigned card
    let (st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/items/{team_a_card_1}"),
        Some(&lead_b_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/items/{unassigned_id}"),
        Some(&lead_a_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Team A leader CAN delete a card assigned to Team A
    let (st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/items/{team_a_card_1}"),
        Some(&lead_a_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    // Org Admin CAN delete any accessible card (even assigned to Team A)
    let (st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/items/{team_a_card_2}"),
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    // Org Owner CAN delete unassigned card
    let (st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/items/{unassigned_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
}
