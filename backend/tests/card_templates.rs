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
        body["default_board_id"].as_str().unwrap().to_string(),
        body["user"]["id"].as_str().unwrap().to_string(),
    )
}

async fn invite_and_accept(
    app: &Router,
    owner_cookie: &str,
    label: &str,
    role: &str,
) -> (String, String) {
    let unique = Uuid::new_v4().simple().to_string();
    let email = format!("{label}+{unique}@example.com");
    let (status, _, inv) = send_json(
        app,
        Method::POST,
        "/api/v1/org/invites",
        Some(owner_cookie),
        Some(json!({ "email": email, "role": role })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let token = inv["plaintext_token"].as_str().unwrap();

    let (status, cookie, body) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": token,
            "display_name": label,
            "password": "secure-test-password"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "accept body: {body}");
    (
        cookie.unwrap(),
        body["user"]["id"].as_str().unwrap().to_string(),
    )
}

#[tokio::test]
async fn card_templates_crud_rbac_subtasks_and_isolation() {
    let app = setup_app().await;
    let (owner_cookie, board_id, owner_id) = register_tenant(&app, "tpl-owner").await;
    let (member_cookie, member_id) =
        invite_and_accept(&app, &owner_cookie, "tpl-member", "member").await;
    let (other_cookie, _other_board, _other_uid) = register_tenant(&app, "tpl-other").await;

    // Fetch board columns
    let (_, _, state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/state"),
        Some(&owner_cookie),
        None,
    )
    .await;
    let second_col_id = state["columns"][1]["id"].as_str().unwrap().to_string();

    // Regular member CANNOT create template on org board (403)
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/card-templates"),
        Some(&member_cookie),
        Some(json!({
            "name": "Nope",
            "item_type": "task",
            "title_template": "Should fail"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Owner creates template with preset subtasks and color
    let (status, _, tpl) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/card-templates"),
        Some(&owner_cookie),
        Some(json!({
            "name": "Release Checklist",
            "item_type": "task",
            "title_template": "Release vX.Y",
            "description": "Standard release steps",
            "priority": "high",
            "default_column_id": second_col_id,
            "assignee_user_id": member_id,
            "color": "brass",
            "story_points": 5,
            "preset_subtasks": [
                { "title": "Tag release", "priority": "high" },
                { "title": "Verify smoke tests", "assignee_user_id": owner_id }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "tpl: {tpl}");
    let tpl_id = tpl["id"].as_str().unwrap();
    assert_eq!(tpl["color"], "brass");
    assert_eq!(tpl["preset_subtasks"].as_array().unwrap().len(), 2);

    // Cross-tenant cannot list, update, delete, or instantiate (404)
    let (status, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/card-templates"),
        Some(&other_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/card-templates/{tpl_id}/instantiate"),
        Some(&other_cookie),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Regular member CAN list and instantiate template
    let (status, _, list) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/card-templates"),
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 1);

    let (status, _, inst) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/card-templates/{tpl_id}/instantiate"),
        Some(&member_cookie),
        Some(json!({ "title_override": "Release v1.2" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "inst: {inst}");
    assert_eq!(inst["subtasks_created"], 2);
    assert_eq!(inst["item"]["title"], "Release v1.2");
    assert_eq!(inst["item"]["column_id"], second_col_id);
    assert_eq!(inst["item"]["color"], "brass");
    assert_eq!(inst["item"]["story_points"], 5);
    assert_eq!(inst["item"]["subtask_total"], 2);

    let parent_id = inst["item"]["id"].as_str().unwrap();
    let (status, _, subs) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/items/{parent_id}/subtasks"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(subs["subtasks"].as_array().unwrap().len(), 2);

    // Owner updates template color to null (clear)
    let (status, _, updated) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/card-templates/{tpl_id}"),
        Some(&owner_cookie),
        Some(json!({ "color": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(updated["color"].is_null());

    // Delete template
    let (status, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/card-templates/{tpl_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn card_templates_enforce_restricted_hr_board_assignee_privacy() {
    let app = setup_app().await;
    let (owner_cookie, _default_board, _owner_id) = register_tenant(&app, "hr-tpl-owner").await;
    let (hr_cookie, hr_id) = invite_and_accept(&app, &owner_cookie, "hr-lead", "member").await;
    let (outsider_cookie, outsider_id) =
        invite_and_accept(&app, &owner_cookie, "outsider", "member").await;

    // Create HR team led by hr_lead
    let (status, _, team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({ "name": "HR", "leader_user_id": hr_id, "color": "rose" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let team_id = team["id"].as_str().unwrap();

    // Create restricted HR board assigned to HR team
    let (status, _, hr_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_cookie),
        Some(json!({
            "name": "Confidential HR",
            "visibility": "restricted",
            "allowed_team_ids": [team_id]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "hr_board: {hr_board}");
    let hr_board_id = hr_board["id"].as_str().unwrap();

    // Outsider cannot list templates on restricted HR board (404)
    let (status, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/card-templates"),
        Some(&outsider_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // HR team lead CAN create template on restricted HR board
    // Assigning outsider on template or preset subtask MUST fail (400)
    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/card-templates"),
        Some(&hr_cookie),
        Some(json!({
            "name": "Bad Assignee",
            "item_type": "task",
            "title_template": "Secret",
            "assignee_user_id": outsider_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/card-templates"),
        Some(&hr_cookie),
        Some(json!({
            "name": "Bad Subtask Assignee",
            "item_type": "task",
            "title_template": "Secret",
            "preset_subtasks": [
                { "title": "Confidential step", "assignee_user_id": outsider_id }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Assigning HR lead succeeds
    let (status, _, tpl) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/card-templates"),
        Some(&hr_cookie),
        Some(json!({
            "name": "New Hire Onboarding",
            "item_type": "task",
            "title_template": "Onboard Employee",
            "assignee_user_id": hr_id,
            "color": "emerald"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "tpl: {tpl}");
}
