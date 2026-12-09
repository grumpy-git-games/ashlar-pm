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

async fn setup_app() -> (Router, sqlx::PgPool) {
    let database_url = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    });
    let pool = connect_db(&database_url)
        .await
        .expect("connect to test postgres");
    run_migrations(&pool).await.expect("run migrations");

    let app = build_router(AppState {
        db: pool.clone(),
        session_secret: "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
    });
    (app, pool)
}

fn extract_cookie_pair(headers: &axum::http::HeaderMap) -> Option<String> {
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
async fn auth_lifecycle_and_default_board_bootstrap() {
    let (app, _pool) = setup_app().await;
    let unique = Uuid::new_v4().simple().to_string();
    let email = format!("alice+{unique}@example.com");

    // 1. Register user + org + default board
    let (status, cookie, reg_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": email,
            "password": "super-secret-password",
            "display_name": "Alice",
            "organization_name": format!("Studio {unique}")
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let cookie = cookie.expect("session cookie must be set");
    let default_board_id = reg_body["default_board_id"]
        .as_str()
        .expect("default_board_id present");

    // 2. Duplicate registration returns 409 Conflict
    let (dup_status, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": email,
            "password": "super-secret-password",
            "display_name": "Alice Again"
        })),
    )
    .await;
    assert_eq!(dup_status, StatusCode::CONFLICT);

    // 3. GET /api/v1/auth/me works with cookie and fails without cookie
    let (me_unauth, _, _) = send_json(&app, Method::GET, "/api/v1/auth/me", None, None).await;
    assert_eq!(me_unauth, StatusCode::UNAUTHORIZED);

    let (me_status, _, me_body) =
        send_json(&app, Method::GET, "/api/v1/auth/me", Some(&cookie), None).await;
    assert_eq!(me_status, StatusCode::OK);
    assert_eq!(me_body["user"]["email"], email);
    assert_eq!(me_body["role"], "owner");

    // 4. Default board has Backlog, In Progress, Review, Done columns
    let (state_status, _, state_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{default_board_id}/state"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(state_status, StatusCode::OK);
    let col_names: Vec<&str> = state_body["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(col_names, vec!["Backlog", "In Progress", "Review", "Done"]);

    // 5. Logout revokes session
    let (logout_status, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/logout",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(logout_status, StatusCode::NO_CONTENT);

    let (after_logout, _, _) =
        send_json(&app, Method::GET, "/api/v1/auth/me", Some(&cookie), None).await;
    assert_eq!(after_logout, StatusCode::UNAUTHORIZED);

    // 6. Login with wrong password fails; login with right password succeeds
    let (bad_login, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({
            "email": email,
            "password": "wrong-password"
        })),
    )
    .await;
    assert_eq!(bad_login, StatusCode::UNAUTHORIZED);

    let (good_login, new_cookie, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({
            "email": email,
            "password": "super-secret-password"
        })),
    )
    .await;
    assert_eq!(good_login, StatusCode::OK);
    let new_cookie = new_cookie.expect("new session cookie");

    let (me_again, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&new_cookie),
        None,
    )
    .await;
    assert_eq!(me_again, StatusCode::OK);
}

#[tokio::test]
async fn cross_tenant_isolation_prevents_org_a_accessing_org_b() {
    let (app, pool) = setup_app().await;
    let unique = Uuid::new_v4().simple().to_string();

    // Register Org A
    let (status_a, cookie_a, body_a) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("org-a+{unique}@example.com"),
            "password": "password-org-a",
            "display_name": "Owner A",
            "organization_name": format!("Org A {unique}")
        })),
    )
    .await;
    assert_eq!(status_a, StatusCode::CREATED);
    let cookie_a = cookie_a.unwrap();
    let board_a_id = body_a["default_board_id"].as_str().unwrap().to_string();

    // Register Org B
    let (status_b, cookie_b, body_b) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("org-b+{unique}@example.com"),
            "password": "password-org-b",
            "display_name": "Owner B",
            "organization_name": format!("Org B {unique}")
        })),
    )
    .await;
    assert_eq!(status_b, StatusCode::CREATED);
    let cookie_b = cookie_b.unwrap();
    let board_b_id = body_b["default_board_id"].as_str().unwrap().to_string();
    let org_b_id: Uuid = body_b["organization"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    // Seed an item in Org B's board directly to verify Org A never sees Org B's items
    let board_b_uuid: Uuid = board_b_id.parse().unwrap();
    let col_b_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM columns WHERE board_id = $1 ORDER BY position ASC LIMIT 1",
    )
    .bind(board_b_uuid)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        r#"
        INSERT INTO items (id, organization_id, board_id, column_id, item_type, title, priority, position)
        VALUES ($1, $2, $3, $4, 'bug', 'Org B Secret Bug', 'critical', 0)
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(org_b_id)
    .bind(board_b_uuid)
    .bind(col_b_id)
    .execute(&pool)
    .await
    .unwrap();

    // Org A's board list must ONLY contain Org A's board
    let (list_status, _, boards_a) =
        send_json(&app, Method::GET, "/api/v1/boards", Some(&cookie_a), None).await;
    assert_eq!(list_status, StatusCode::OK);
    let board_ids: Vec<&str> = boards_a
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].as_str().unwrap())
        .collect();
    assert_eq!(board_ids, vec![board_a_id.as_str()]);

    // Org A CANNOT read Org B's board state
    let (cross_read, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_b_id}/state"),
        Some(&cookie_a),
        None,
    )
    .await;
    assert_eq!(cross_read, StatusCode::NOT_FOUND);

    // Org A CANNOT modify Org B's board
    let (cross_patch, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/boards/{board_b_id}"),
        Some(&cookie_a),
        Some(json!({ "name": "Hacked Board", "gamification_enabled": true })),
    )
    .await;
    assert_eq!(cross_patch, StatusCode::NOT_FOUND);

    // Verify Org B's board and item remain intact
    let (b_state_status, _, b_state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_b_id}/state"),
        Some(&cookie_b),
        None,
    )
    .await;
    assert_eq!(b_state_status, StatusCode::OK);
    assert_eq!(b_state["board"]["name"], "Main Board");
    assert_eq!(b_state["board"]["gamification_enabled"], false);
    assert_eq!(b_state["items"].as_array().unwrap().len(), 1);
    assert_eq!(b_state["items"][0]["title"], "Org B Secret Bug");
}
