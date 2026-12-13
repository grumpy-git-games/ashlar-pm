use ashlar_pm::{
    build_router,
    config::AppConfig,
    connect_db, create_app,
    demo::{DEMO_ORG_NAME, DEMO_ORG_SLUG, DEMO_TEAMMATES, DEMO_USER_EMAIL, DEMO_USER_PASSWORD},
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
use tokio::sync::Mutex;
use tower::ServiceExt;
use uuid::Uuid;

static DEMO_TEST_LOCK: Mutex<()> = Mutex::const_new(());

fn test_db_url() -> String {
    std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    })
}

fn test_config(seed_demo_data: bool) -> AppConfig {
    AppConfig {
        host: "127.0.0.1".to_string(),
        port: 8080,
        database_url: test_db_url(),
        session_secret: "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
        static_dir: None,
        seed_demo_data,
        trust_proxy_headers: false,
        upload_dir: std::env::temp_dir()
            .join(format!("ashlar-demo-test-uploads-{}", Uuid::new_v4()))
            .to_string_lossy()
            .to_string(),
        max_upload_bytes: 10_485_760,
        public_base_url: "http://localhost:8080".to_string(),
        cookie_secure: false,
        allow_insecure_webhooks: false,
        smtp: None,
    }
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

#[tokio::test]
async fn demo_user_not_created_when_seed_demo_data_is_false() {
    let _guard = DEMO_TEST_LOCK.lock().await;
    let pool = connect_db(&test_db_url()).await.unwrap();
    run_migrations(&pool).await.unwrap();
    purge_demo_records(&pool).await;

    let app = create_app(&test_config(false))
        .await
        .expect("create_app with SEED_DEMO_DATA=false");

    let user_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE email = $1)")
            .bind(DEMO_USER_EMAIL)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        !user_exists,
        "demo user must NOT exist when SEED_DEMO_DATA=false"
    );

    for &(email, _, _) in DEMO_TEAMMATES {
        let teammate_exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE email = $1)")
                .bind(email)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(
            !teammate_exists,
            "demo teammate {email} must NOT exist when SEED_DEMO_DATA=false"
        );
    }

    let org_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM organizations WHERE slug = $1)")
            .bind(DEMO_ORG_SLUG)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        !org_exists,
        "demo org must NOT exist when SEED_DEMO_DATA=false"
    );

    let (login_st, _, _) = send_json(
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
    assert_eq!(login_st, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn demo_seed_idempotent_and_isolated_from_other_organizations() {
    let _guard = DEMO_TEST_LOCK.lock().await;
    let pool = connect_db(&test_db_url()).await.unwrap();
    run_migrations(&pool).await.unwrap();
    purge_demo_records(&pool).await;

    // First startup seeds demo data; second startup must be idempotent (no duplicates).
    let _app1 = create_app(&test_config(true)).await.unwrap();
    let app = create_app(&test_config(true)).await.unwrap();

    // Login as demo user
    let (login_st, demo_cookie, login_body) = send_json(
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
    let demo_cookie = demo_cookie.expect("demo session cookie");
    assert_eq!(login_body["organization"]["name"], DEMO_ORG_NAME);
    assert_eq!(login_body["demo_mode"], true);

    // Exactly 3 demo boards seeded (Game Dev, BizDev, HR — idempotency verified)
    let (boards_st, _, boards) = send_json(
        &app,
        Method::GET,
        "/api/v1/boards",
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(boards_st, StatusCode::OK);
    let boards_arr = boards.as_array().unwrap();
    assert_eq!(boards_arr.len(), 3);

    let gamedev = boards_arr
        .iter()
        .find(|b| b["name"] == "Clockwork Orchard — Alpha")
        .expect("Game Dev demo board");
    assert_eq!(gamedev["gamification_enabled"], true);

    let bizdev = boards_arr
        .iter()
        .find(|b| b["name"] == "Publisher & B2B Outreach")
        .expect("Biz Dev demo board");
    assert_eq!(bizdev["gamification_enabled"], false);

    let hr_board = boards_arr
        .iter()
        .find(|b| b["name"] == "HR — Hiring & Onboarding")
        .expect("HR demo board");
    assert_eq!(hr_board["visibility"], "restricted");

    // Verify Game Dev board items (11 sprint items + 1 milestone parent + 3 subtasks = 15),
    // feedback queue, active sprint, and 7 days of snapshots
    let gamedev_id = gamedev["id"].as_str().unwrap();
    let (_, _, gamedev_state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{gamedev_id}/state"),
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(gamedev_state["items"].as_array().unwrap().len(), 15);
    assert_eq!(gamedev_state["untriaged_feedback_count"], 5);

    let (_, _, sprints) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{gamedev_id}/sprints"),
        Some(&demo_cookie),
        None,
    )
    .await;
    let active_sprint_id = sprints[0]["id"].as_str().unwrap();
    let (_, _, burndown) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/sprints/{active_sprint_id}/burndown"),
        Some(&demo_cookie),
        None,
    )
    .await;
    let recorded_days = burndown["days"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| !d["actual_remaining_points"].is_null())
        .count();
    assert_eq!(recorded_days, 7);

    // Verify 5 demo members spanning owner, admin, and member roles (including HR Lead)
    let (members_st, _, demo_members) = send_json(
        &app,
        Method::GET,
        "/api/v1/org/members",
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(members_st, StatusCode::OK);
    let members_arr = demo_members.as_array().unwrap();
    assert_eq!(members_arr.len(), 5);
    assert!(members_arr.iter().any(|m| m["role"] == "owner"));
    assert!(members_arr.iter().any(|m| m["role"] == "admin"));
    assert!(members_arr.iter().any(|m| m["role"] == "member"));

    // Verify 4 sample demo teams (Gameplay Engineering, Art & Audio, Production & BizDev, People & HR)
    let (teams_st, _, demo_teams) =
        send_json(&app, Method::GET, "/api/v1/teams", Some(&demo_cookie), None).await;
    assert_eq!(teams_st, StatusCode::OK);
    let teams_arr = demo_teams.as_array().unwrap();
    assert_eq!(teams_arr.len(), 4);
    assert!(teams_arr
        .iter()
        .all(|t| t["members"].as_array().unwrap().len() >= 2 && t["leader_user_id"].is_string()));
    let gameplay_team_id = teams_arr
        .iter()
        .find(|t| t["name"] == "Gameplay Engineering")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let (triage_st, _, team_triage) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/teams/{gameplay_team_id}/triage"),
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(triage_st, StatusCode::OK);
    assert!(!team_triage.as_array().unwrap().is_empty());

    // Verify Biz Dev board deals
    let bizdev_id = bizdev["id"].as_str().unwrap();
    let (_, _, bizdev_state) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{bizdev_id}/state"),
        Some(&demo_cookie),
        None,
    )
    .await;
    let deals = bizdev_state["items"].as_array().unwrap();
    assert_eq!(deals.len(), 7);
    assert!(deals.iter().all(|d| d["item_type"] == "deal"
        && d["deal_value_cents"].is_i64()
        && d["deal_contact"].is_string()));

    // Register a separate organization
    let unique = Uuid::new_v4().simple().to_string();
    let (reg_st, _, other_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("realuser+{unique}@example.com"),
            "password": "secure-real-password",
            "display_name": "Real User",
            "organization_name": format!("Real Studio {unique}")
        })),
    )
    .await;
    assert_eq!(reg_st, StatusCode::CREATED);
    let other_board_id = other_body["default_board_id"].as_str().unwrap();

    // Demo user belongs ONLY to Ashlar Demo Studio
    let demo_org_count: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM organization_members om
        INNER JOIN users u ON u.id = om.user_id
        WHERE u.email = $1
        "#,
    )
    .bind(DEMO_USER_EMAIL)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(demo_org_count, 1);

    // Demo user CANNOT access the other org's board
    let (cross_st, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{other_board_id}/state"),
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(cross_st, StatusCode::NOT_FOUND);

    // Demo user CANNOT create another organization while authenticated as demo user
    let (create_org_st, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        Some(&demo_cookie),
        Some(json!({
            "email": format!("escape+{unique}@example.com"),
            "password": "attempt-escape-password",
            "display_name": "Escaped Demo",
            "organization_name": "Forbidden New Org"
        })),
    )
    .await;
    assert_eq!(create_org_st, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn demo_reset_enforces_flag_and_user_guard_and_only_resets_demo_org() {
    let _guard = DEMO_TEST_LOCK.lock().await;
    let pool = connect_db(&test_db_url()).await.unwrap();
    run_migrations(&pool).await.unwrap();
    purge_demo_records(&pool).await;

    let app_enabled = create_app(&test_config(true)).await.unwrap();
    let app_disabled = build_router(
        AppState::new(
            pool.clone(),
            "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
        )
        .with_seed_demo_data(false),
    );

    // Login as demo user
    let (_, demo_cookie, _) = send_json(
        &app_enabled,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({
            "email": DEMO_USER_EMAIL,
            "password": DEMO_USER_PASSWORD
        })),
    )
    .await;
    let demo_cookie = demo_cookie.unwrap();

    // Register a non-demo tenant and add a card to verify it survives demo reset untouched
    let unique = Uuid::new_v4().simple().to_string();
    let (_, normal_cookie, normal_body) = send_json(
        &app_enabled,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("normal+{unique}@example.com"),
            "password": "secure-real-password",
            "display_name": "Normal User",
            "organization_name": format!("Normal Org {unique}")
        })),
    )
    .await;
    let normal_cookie = normal_cookie.unwrap();
    let normal_board_id = normal_body["default_board_id"]
        .as_str()
        .unwrap()
        .to_string();

    let (item_st, _, _) = send_json(
        &app_enabled,
        Method::POST,
        &format!("/api/v1/boards/{normal_board_id}/items"),
        Some(&normal_cookie),
        Some(json!({ "title": "Protected customer card" })),
    )
    .await;
    assert_eq!(item_st, StatusCode::CREATED);

    // 1. Non-demo user calling /demo/reset -> 403 Forbidden
    let (non_demo_reset, _, _) = send_json(
        &app_enabled,
        Method::POST,
        "/api/v1/demo/reset",
        Some(&normal_cookie),
        None,
    )
    .await;
    assert_eq!(non_demo_reset, StatusCode::FORBIDDEN);

    // 2. Demo user calling /demo/reset when SEED_DEMO_DATA=false -> 403 Forbidden
    let (disabled_reset, _, _) = send_json(
        &app_disabled,
        Method::POST,
        "/api/v1/demo/reset",
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(disabled_reset, StatusCode::FORBIDDEN);

    // 3. Mutate demo org by adding a scratch board, then call /demo/reset as demo user when enabled
    let (scratch_st, _, _) = send_json(
        &app_enabled,
        Method::POST,
        "/api/v1/boards",
        Some(&demo_cookie),
        Some(json!({ "name": "Scratch Board To Wipe" })),
    )
    .await;
    assert_eq!(scratch_st, StatusCode::CREATED);

    let (reset_ok, _, reset_body) = send_json(
        &app_enabled,
        Method::POST,
        "/api/v1/demo/reset",
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(reset_ok, StatusCode::OK);
    assert_eq!(reset_body["status"], "reset");
    assert_eq!(reset_body["boards_seeded"], 3);

    // Scratch board is gone and canonical 3 boards remain
    let (_, _, demo_boards) = send_json(
        &app_enabled,
        Method::GET,
        "/api/v1/boards",
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(demo_boards.as_array().unwrap().len(), 3);

    // Normal org's board and card are completely untouched
    let (normal_st, _, normal_state) = send_json(
        &app_enabled,
        Method::GET,
        &format!("/api/v1/boards/{normal_board_id}/state"),
        Some(&normal_cookie),
        None,
    )
    .await;
    assert_eq!(normal_st, StatusCode::OK);
    assert_eq!(normal_state["items"].as_array().unwrap().len(), 1);
    assert_eq!(normal_state["items"][0]["title"], "Protected customer card");
}

#[tokio::test]
async fn demo_perspective_switching_and_board_team_access_scoping() {
    let _guard = DEMO_TEST_LOCK.lock().await;
    let pool = connect_db(&test_db_url()).await.unwrap();
    run_migrations(&pool).await.unwrap();
    purge_demo_records(&pool).await;

    let app_enabled = create_app(&test_config(true)).await.unwrap();
    let app_disabled = build_router(
        AppState::new(
            pool.clone(),
            "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
        )
        .with_seed_demo_data(false),
    );

    // Sign in as Ashlar Demo (owner)
    let (_, demo_cookie, login_body) = send_json(
        &app_enabled,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(json!({
            "email": DEMO_USER_EMAIL,
            "password": DEMO_USER_PASSWORD
        })),
    )
    .await;
    let demo_cookie = demo_cookie.unwrap();
    let owner_id = login_body["user"]["id"].as_str().unwrap().to_string();

    // Owner sees all 3 boards; capture BizDev & HR board IDs
    let (_, _, owner_boards) = send_json(
        &app_enabled,
        Method::GET,
        "/api/v1/boards",
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(owner_boards.as_array().unwrap().len(), 3);
    let bizdev_id = owner_boards
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "Publisher & B2B Outreach")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Look up Devon Park (member, Art & Audio Lead) and Maya Lin (admin)
    let (_, _, members) = send_json(
        &app_enabled,
        Method::GET,
        "/api/v1/org/members",
        Some(&demo_cookie),
        None,
    )
    .await;
    let devon_id = members
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["email"] == "devon.park@demo.ashlar.local")
        .unwrap()["user_id"]
        .as_str()
        .unwrap()
        .to_string();
    let maya_id = members
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["email"] == "maya.lin@demo.ashlar.local")
        .unwrap()["user_id"]
        .as_str()
        .unwrap()
        .to_string();

    // 1. Perspective switching is strictly forbidden when SEED_DEMO_DATA=false
    let (disabled_sw, _, _) = send_json(
        &app_disabled,
        Method::POST,
        "/api/v1/demo/switch-user",
        Some(&demo_cookie),
        Some(json!({ "user_id": devon_id })),
    )
    .await;
    assert_eq!(disabled_sw, StatusCode::FORBIDDEN);

    // 2. Switch perspective to Devon Park (Artist / member)
    let (sw_devon_st, _, sw_devon_body) = send_json(
        &app_enabled,
        Method::POST,
        "/api/v1/demo/switch-user",
        Some(&demo_cookie),
        Some(json!({ "user_id": devon_id })),
    )
    .await;
    assert_eq!(sw_devon_st, StatusCode::OK);
    assert_eq!(sw_devon_body["role"], "member");
    assert_eq!(sw_devon_body["demo_mode"], true);

    // Devon Park ONLY sees "Clockwork Orchard — Alpha" (BizDev board is hidden!)
    let (_, _, devon_boards) = send_json(
        &app_enabled,
        Method::GET,
        "/api/v1/boards",
        Some(&demo_cookie),
        None,
    )
    .await;
    let devon_boards_arr = devon_boards.as_array().unwrap();
    assert_eq!(devon_boards_arr.len(), 1);
    assert_eq!(devon_boards_arr[0]["name"], "Clockwork Orchard — Alpha");

    // Direct access to Production/BizDev board state is blocked (404 Not Found)
    let (bizdev_blocked, _, _) = send_json(
        &app_enabled,
        Method::GET,
        &format!("/api/v1/boards/{bizdev_id}/state"),
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(bizdev_blocked, StatusCode::NOT_FOUND);

    // Devon cannot call org admin routes or demo reset while viewing as member
    let (devon_invites_forbid, _, _) = send_json(
        &app_enabled,
        Method::GET,
        "/api/v1/org/invites",
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(devon_invites_forbid, StatusCode::FORBIDDEN);

    let (devon_reset_forbid, _, _) = send_json(
        &app_enabled,
        Method::POST,
        "/api/v1/demo/reset",
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(devon_reset_forbid, StatusCode::FORBIDDEN);

    // 3. Switch perspective to Maya Lin (admin) -> sees BOTH boards
    let (sw_maya_st, _, sw_maya_body) = send_json(
        &app_enabled,
        Method::POST,
        "/api/v1/demo/switch-user",
        Some(&demo_cookie),
        Some(json!({ "user_id": maya_id })),
    )
    .await;
    assert_eq!(sw_maya_st, StatusCode::OK);
    assert_eq!(sw_maya_body["role"], "admin");

    let (_, _, maya_boards) = send_json(
        &app_enabled,
        Method::GET,
        "/api/v1/boards",
        Some(&demo_cookie),
        None,
    )
    .await;
    assert_eq!(maya_boards.as_array().unwrap().len(), 2);

    // 4. Switch back to Ashlar Demo (owner)
    let (sw_back_st, _, _) = send_json(
        &app_enabled,
        Method::POST,
        "/api/v1/demo/switch-user",
        Some(&demo_cookie),
        Some(json!({ "user_id": owner_id })),
    )
    .await;
    assert_eq!(sw_back_st, StatusCode::OK);

    // 5. Non-demo tenant cannot call /api/v1/demo/switch-user
    let unique = Uuid::new_v4().simple().to_string();
    let (_, normal_cookie, _) = send_json(
        &app_enabled,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("outsider+{unique}@example.com"),
            "password": "secure-real-password",
            "display_name": "Outsider",
            "organization_name": format!("Outsider Org {unique}")
        })),
    )
    .await;
    let normal_cookie = normal_cookie.unwrap();

    let (outsider_sw, _, _) = send_json(
        &app_enabled,
        Method::POST,
        "/api/v1/demo/switch-user",
        Some(&normal_cookie),
        Some(json!({ "user_id": owner_id })),
    )
    .await;
    assert_eq!(outsider_sw, StatusCode::FORBIDDEN);
}
