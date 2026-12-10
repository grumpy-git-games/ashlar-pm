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

#[tokio::test]
async fn custom_item_types_starter_presets_custom_fields_and_release_notes() {
    let app = setup_app().await;
    let (owner_a, _) = register_org(&app, "m4-types-a").await;
    let (owner_b, _) = register_org(&app, "m4-types-b").await;

    // 1. Newly registered org automatically has the 3 system item types
    let (list_st, _, types) = send_json(
        &app,
        Method::GET,
        "/api/v1/item-types",
        Some(&owner_a),
        None,
    )
    .await;
    assert_eq!(list_st, StatusCode::OK);
    let types_arr = types.as_array().unwrap();
    assert_eq!(types_arr.len(), 3);
    let task_type_id = types_arr.iter().find(|t| t["slug"] == "task").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Deleting a system item type -> 409 Conflict
    let (del_sys, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/item-types/{task_type_id}"),
        Some(&owner_a),
        None,
    )
    .await;
    assert_eq!(del_sys, StatusCode::CONFLICT);

    // 2. Create custom HR item types
    let (st_cand, _, cand_type) = send_json(
        &app,
        Method::POST,
        "/api/v1/item-types",
        Some(&owner_a),
        Some(json!({
            "slug": "candidate",
            "label": "Candidate",
            "color": "emerald",
            "icon": "user-plus",
            "show_bug_fields": false,
            "show_story_points": false,
            "show_deal_fields": true,
            "show_due_date": true,
            "contact_field_label": "Candidate Email"
        })),
    )
    .await;
    assert_eq!(st_cand, StatusCode::CREATED);
    let cand_type_id = cand_type["id"].as_str().unwrap().to_string();

    let (st_unused, _, unused_type) = send_json(
        &app,
        Method::POST,
        "/api/v1/item-types",
        Some(&owner_a),
        Some(json!({
            "slug": "policy",
            "label": "Policy Review",
            "color": "indigo",
            "icon": "shield-check"
        })),
    )
    .await;
    assert_eq!(st_unused, StatusCode::CREATED);
    let unused_type_id = unused_type["id"].as_str().unwrap().to_string();

    // 3. Create board with starter preset (initial_columns + initial_custom_fields + allowed_item_types + default_item_type)
    let (board_st, _, hr_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_a),
        Some(json!({
            "name": "HR Recruiting Pipeline",
            "allowed_item_types": ["candidate", "task"],
            "default_item_type": "candidate",
            "initial_columns": [
                { "name": "Applied", "is_done_column": false },
                { "name": "Interview", "is_done_column": false },
                { "name": "Hired", "is_done_column": true }
            ],
            "initial_custom_fields": [
                {
                    "field_key": "role_level",
                    "label": "Role Level",
                    "field_type": "select",
                    "options": ["Mid", "Senior", "Staff"],
                    "required": true,
                    "show_on_card": true
                },
                {
                    "field_key": "target_start",
                    "label": "Target Start",
                    "field_type": "date",
                    "required": false,
                    "show_on_card": true
                }
            ]
        })),
    )
    .await;
    assert_eq!(board_st, StatusCode::CREATED);
    let hr_board_id = hr_board["id"].as_str().unwrap().to_string();
    assert_eq!(hr_board["default_item_type"], "candidate");

    // Verify board state exposes custom_fields, scoped item_types (2), and 3 custom columns
    let (state_st, _, state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/state"),
        Some(&owner_a),
        None,
    )
    .await;
    assert_eq!(state_st, StatusCode::OK);
    assert_eq!(state["columns"].as_array().unwrap().len(), 3);
    assert_eq!(state["custom_fields"].as_array().unwrap().len(), 2);
    assert_eq!(state["item_types"].as_array().unwrap().len(), 2);
    let hired_col_id = state["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Hired")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let role_level_field_id = state["custom_fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["field_key"] == "role_level")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 4. Disallowed item_type ('bug') rejected on this board -> 400 Bad Request
    let (bad_type_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&owner_a),
        Some(json!({
            "item_type": "bug",
            "title": "Not allowed here",
            "custom_fields": { "role_level": "Senior" }
        })),
    )
    .await;
    assert_eq!(bad_type_st, StatusCode::BAD_REQUEST);

    // 5. Missing required custom field rejected -> 400 Bad Request
    let (missing_req_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&owner_a),
        Some(json!({
            "title": "Candidate without role_level"
        })),
    )
    .await;
    assert_eq!(missing_req_st, StatusCode::BAD_REQUEST);

    // Invalid select option rejected -> 400 Bad Request
    let (bad_opt_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&owner_a),
        Some(json!({
            "title": "Candidate with bad select",
            "custom_fields": { "role_level": "CEO" }
        })),
    )
    .await;
    assert_eq!(bad_opt_st, StatusCode::BAD_REQUEST);

    // Valid item omitting item_type uses board's default_item_type ('candidate') + due_date + custom_fields
    let (ok_item_st, _, cand_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&owner_a),
        Some(json!({
            "column_id": hired_col_id,
            "title": "Jordan Avery — Senior Shader Engineer",
            "deal_contact": "jordan.avery@example.org",
            "due_date": "2026-07-01",
            "custom_fields": {
                "role_level": "Senior",
                "target_start": "2026-07-15"
            }
        })),
    )
    .await;
    assert_eq!(ok_item_st, StatusCode::CREATED);
    assert_eq!(cand_item["item_type"], "candidate");
    assert_eq!(cand_item["due_date"], "2026-07-01");
    assert_eq!(cand_item["custom_fields"]["role_level"], "Senior");
    let cand_item_id = cand_item["id"].as_str().unwrap().to_string();

    // 6. Deleting an in-use custom item type -> 409 Conflict; deleting unused custom type -> 204 No Content
    let (del_in_use, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/item-types/{cand_type_id}"),
        Some(&owner_a),
        None,
    )
    .await;
    assert_eq!(del_in_use, StatusCode::CONFLICT);

    let (del_unused, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/item-types/{unused_type_id}"),
        Some(&owner_a),
        None,
    )
    .await;
    assert_eq!(del_unused, StatusCode::NO_CONTENT);

    // 7. Release notes include by_type grouping and custom type in markdown
    let (rn_st, _, rn) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/release-notes"),
        Some(&owner_a),
        None,
    )
    .await;
    assert_eq!(rn_st, StatusCode::OK);
    let by_type = rn["by_type"].as_array().unwrap();
    assert_eq!(by_type.len(), 1);
    assert_eq!(by_type[0]["item_type"], "candidate");
    assert_eq!(by_type[0]["label"], "Candidate");
    assert!(rn["markdown"].as_str().unwrap().contains(
        "## Candidate\n- Jordan Avery — Senior Shader Engineer — jordan.avery@example.org"
    ));

    // 8. Deleting a custom field cleans its key from existing items.custom_fields so future updates succeed
    let (del_cf_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/custom-fields/{role_level_field_id}"),
        Some(&owner_a),
        None,
    )
    .await;
    assert_eq!(del_cf_st, StatusCode::NO_CONTENT);

    let (patch_after_del, _, updated_cand) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/items/{cand_item_id}"),
        Some(&owner_a),
        Some(json!({
            "custom_fields": { "target_start": "2026-08-01" }
        })),
    )
    .await;
    assert_eq!(patch_after_del, StatusCode::OK);
    assert!(updated_cand["custom_fields"].get("role_level").is_none());
    assert_eq!(updated_cand["custom_fields"]["target_start"], "2026-08-01");

    // 9. Enforce max 20 custom fields per board (1 already exists: target_start)
    for i in 1..20 {
        let (cf_st, _, _) = send_json(
            &app,
            Method::POST,
            &format!("/api/v1/boards/{hr_board_id}/custom-fields"),
            Some(&owner_a),
            Some(json!({
                "field_key": format!("extra_field_{i}"),
                "label": format!("Extra {i}"),
                "field_type": "text"
            })),
        )
        .await;
        assert_eq!(cf_st, StatusCode::CREATED);
    }
    let (cap_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/custom-fields"),
        Some(&owner_a),
        Some(json!({
            "field_key": "overflow_field",
            "label": "Overflow",
            "field_type": "text"
        })),
    )
    .await;
    assert_eq!(cap_st, StatusCode::BAD_REQUEST);

    // 10. Cross-tenant isolation: Org B cannot read or mutate Org A's item types or custom fields
    let (cross_type, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/item-types/{cand_type_id}"),
        Some(&owner_b),
        Some(json!({ "label": "Stolen" })),
    )
    .await;
    assert_eq!(cross_type, StatusCode::NOT_FOUND);

    let (cross_cf, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/custom-fields"),
        Some(&owner_b),
        None,
    )
    .await;
    assert_eq!(cross_cf, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn linked_subtasks_enforce_same_board_cycles_depth_3_and_sql_rollups() {
    let app = setup_app().await;
    let (owner_a, body_a) = register_org(&app, "m4-sub-a").await;
    let (owner_b, _) = register_org(&app, "m4-sub-b").await;
    let board1_id = body_a["default_board_id"].as_str().unwrap().to_string();

    // Create a second board in Org A to verify same-board enforcement
    let (_, _, board2) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_a),
        Some(json!({ "name": "Other Board" })),
    )
    .await;
    let board2_id = board2["id"].as_str().unwrap().to_string();

    let (_, _, b1_state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board1_id}/state"),
        Some(&owner_a),
        None,
    )
    .await;
    let done_col_id = b1_state["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["is_done_column"] == true)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Level 1: Root milestone card
    let (st1, _, root) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board1_id}/items"),
        Some(&owner_a),
        Some(json!({ "title": "Milestone Root (Level 1)" })),
    )
    .await;
    assert_eq!(st1, StatusCode::CREATED);
    let root_id = root["id"].as_str().unwrap().to_string();

    // Cross-board parent rejected -> 400 Bad Request
    let (cross_board_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board2_id}/items"),
        Some(&owner_a),
        Some(json!({
            "title": "Cross-board child",
            "parent_item_id": root_id
        })),
    )
    .await;
    assert_eq!(cross_board_st, StatusCode::BAD_REQUEST);

    // Level 2: Two children under root
    let (st2a, _, child_a) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board1_id}/items"),
        Some(&owner_a),
        Some(json!({
            "title": "Subtask A (Level 2)",
            "parent_item_id": root_id
        })),
    )
    .await;
    assert_eq!(st2a, StatusCode::CREATED);
    let child_a_id = child_a["id"].as_str().unwrap().to_string();

    let (st2b, _, child_b) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board1_id}/items"),
        Some(&owner_a),
        Some(json!({
            "title": "Subtask B (Level 2)",
            "parent_item_id": root_id
        })),
    )
    .await;
    assert_eq!(st2b, StatusCode::CREATED);
    let child_b_id = child_b["id"].as_str().unwrap().to_string();

    // Level 3: Grandchild under child_a (allowed!)
    let (st3, _, grandchild) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board1_id}/items"),
        Some(&owner_a),
        Some(json!({
            "title": "Grandchild (Level 3)",
            "parent_item_id": child_a_id
        })),
    )
    .await;
    assert_eq!(st3, StatusCode::CREATED);
    let grandchild_id = grandchild["id"].as_str().unwrap().to_string();

    // Level 4: Great-grandchild under grandchild -> rejected (max depth 3)!
    let (st4, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board1_id}/items"),
        Some(&owner_a),
        Some(json!({
            "title": "Too Deep (Level 4)",
            "parent_item_id": grandchild_id
        })),
    )
    .await;
    assert_eq!(st4, StatusCode::BAD_REQUEST);

    // Self-parenting rejected -> 400 Bad Request
    let (self_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/items/{root_id}"),
        Some(&owner_a),
        Some(json!({ "parent_item_id": root_id })),
    )
    .await;
    assert_eq!(self_st, StatusCode::BAD_REQUEST);

    // Cycle (root -> grandchild) rejected -> 400 Bad Request
    let (cycle_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/items/{root_id}"),
        Some(&owner_a),
        Some(json!({ "parent_item_id": grandchild_id })),
    )
    .await;
    assert_eq!(cycle_st, StatusCode::BAD_REQUEST);

    // Reparenting a level-2 item that has a child under another level-2 item (would create depth 4) -> rejected!
    let (reparent_deep_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/items/{child_a_id}"),
        Some(&owner_a),
        Some(json!({ "parent_item_id": child_b_id })),
    )
    .await;
    assert_eq!(reparent_deep_st, StatusCode::BAD_REQUEST);

    // Move child_a to Done column and check live SQL rollup counts on board state & /subtasks endpoint
    let (move_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{child_a_id}/move"),
        Some(&owner_a),
        Some(json!({ "target_column_id": done_col_id, "target_position": 0 })),
    )
    .await;
    assert_eq!(move_st, StatusCode::OK);

    let (_, _, state_after_move) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board1_id}/state"),
        Some(&owner_a),
        None,
    )
    .await;
    let root_in_state = state_after_move["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == root_id)
        .unwrap();
    assert_eq!(root_in_state["subtask_total"], 2);
    assert_eq!(root_in_state["subtask_done"], 1);

    let (sub_st, _, sub_resp) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/items/{root_id}/subtasks"),
        Some(&owner_a),
        None,
    )
    .await;
    assert_eq!(sub_st, StatusCode::OK);
    assert_eq!(sub_resp["subtask_total"], 2);
    assert_eq!(sub_resp["subtask_done"], 1);
    assert_eq!(sub_resp["subtasks"].as_array().unwrap().len(), 2);

    // Archiving child_b drops root's non-archived subtask_total to 1 (1/1 done)
    let (arch_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{child_b_id}/archive"),
        Some(&owner_a),
        None,
    )
    .await;
    assert_eq!(arch_st, StatusCode::OK);

    let (_, _, sub_after_arch) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/items/{root_id}/subtasks"),
        Some(&owner_a),
        None,
    )
    .await;
    assert_eq!(sub_after_arch["subtask_total"], 1);
    assert_eq!(sub_after_arch["subtask_done"], 1);

    // Cross-tenant isolation: Org B gets 404 on /subtasks
    let (cross_sub, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/items/{root_id}/subtasks"),
        Some(&owner_b),
        None,
    )
    .await;
    assert_eq!(cross_sub, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn promote_feedback_falls_back_to_board_default_item_type_when_bug_disabled() {
    let app = setup_app().await;
    let (owner_cookie, _) = register_org(&app, "hr_promote").await;

    // Create custom 'candidate' item type
    let (ct_st, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/item-types",
        Some(&owner_cookie),
        Some(json!({
            "slug": "candidate",
            "label": "Candidate",
            "color": "indigo",
            "icon": "user-plus"
        })),
    )
    .await;
    assert_eq!(ct_st, StatusCode::CREATED);

    // Create HR board allowing ONLY 'candidate' (not 'bug') with default_item_type = 'candidate'
    let (b_st, _, hr_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_cookie),
        Some(json!({
            "name": "HR Referrals",
            "allowed_item_types": ["candidate"],
            "default_item_type": "candidate"
        })),
    )
    .await;
    assert_eq!(b_st, StatusCode::CREATED);
    let hr_board_id = hr_board["id"].as_str().unwrap();

    // Log raw referral feedback and promote WITHOUT specifying item_type
    let (fb_st, _, fb) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/feedback"),
        Some(&owner_cookie),
        Some(json!({
            "source": "internal",
            "summary": "Referral: Senior Graphics Engineer"
        })),
    )
    .await;
    assert_eq!(fb_st, StatusCode::CREATED);
    let fb_id = fb["id"].as_str().unwrap();

    let (prom_st, _, promoted) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/feedback/{fb_id}/promote"),
        Some(&owner_cookie),
        Some(json!({})),
    )
    .await;
    assert_eq!(prom_st, StatusCode::CREATED);
    assert_eq!(promoted["item"]["item_type"], "candidate");
}
