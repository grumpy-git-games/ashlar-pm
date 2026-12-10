use ashlar_pm::{
    build_router, connect_db, demo::DEMO_USER_EMAIL, routes::orgs::hash_invite_token,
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

async fn register_tenant(app: &Router, label: &str) -> (String, String, String, String) {
    let unique = Uuid::new_v4().simple().to_string();
    let email = format!("{label}+{unique}@example.com");
    let (status, cookie, body) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": email,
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
        body["organization"]["id"].as_str().unwrap().to_string(),
        body["default_board_id"].as_str().unwrap().to_string(),
    )
}

#[tokio::test]
async fn invite_lifecycle_secret_free_events_rbac_and_org_switching() {
    let (app, pool) = setup_app().await;
    let (owner_cookie, owner_id, org_a_id, board_a_id) = register_tenant(&app, "owner_a").await;
    let (other_cookie, _other_id, org_b_id, _board_b_id) = register_tenant(&app, "owner_b").await;

    // 1. Inviting demo account to a non-demo org is rejected
    let (demo_inv_st, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({ "email": DEMO_USER_EMAIL, "role": "member" })),
    )
    .await;
    assert_eq!(demo_inv_st, StatusCode::FORBIDDEN);

    // 2. Owner invites a new member to Org A
    let unique = Uuid::new_v4().simple().to_string();
    let member_email = format!("member+{unique}@example.com");
    let (inv_st, _, inv_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({ "email": member_email, "role": "member" })),
    )
    .await;
    assert_eq!(inv_st, StatusCode::CREATED);
    let invite_id = inv_body["invite"]["id"].as_str().unwrap().to_string();
    let plaintext_token = inv_body["plaintext_token"].as_str().unwrap().to_string();
    assert!(plaintext_token.starts_with("ash_inv_"));

    // Verify DB stores SHA-256 hash, never plaintext
    let stored_hash: String =
        sqlx::query_scalar("SELECT token_hash FROM organization_invites WHERE id = $1")
            .bind(Uuid::parse_str(&invite_id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored_hash, hash_invite_token(&plaintext_token));
    assert_ne!(stored_hash, plaintext_token);

    // Verify org event feed recorded secret-free org.invite_created event
    let (ev_st, _, ev_body) = send_json(
        &app,
        Method::GET,
        "/api/v1/org/events?after_seq=0&event_type=org.invite_created",
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(ev_st, StatusCode::OK);
    let events = ev_body["events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    let ev_str = events[0].to_string();
    assert!(
        !ev_str.contains(&plaintext_token) && !ev_str.contains(&stored_hash),
        "event feed must NEVER leak invite tokens or hashes"
    );
    let cursor = ev_body["next_after_seq"].as_i64().unwrap();
    assert!(cursor > 0);

    // Cursor pagination with next_after_seq returns 0 further events
    let (_, _, ev_next) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/org/events?after_seq={cursor}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(ev_next["events"].as_array().unwrap().len(), 0);

    // Org B cannot see Org A's events or revoke Org A's invite
    let (cross_rev, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/org/invites/{invite_id}"),
        Some(&other_cookie),
        None,
    )
    .await;
    assert_eq!(cross_rev, StatusCode::NOT_FOUND);

    // 3. New user accepts invite and receives session in Org A as 'member'
    let (acc_st, member_cookie, acc_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": plaintext_token,
            "display_name": "Studio Member",
            "password": "member-secure-password"
        })),
    )
    .await;
    assert_eq!(acc_st, StatusCode::CREATED);
    let member_cookie = member_cookie.expect("member cookie");
    let member_id = acc_body["user"]["id"].as_str().unwrap().to_string();
    assert_eq!(acc_body["organization"]["id"], org_a_id);
    assert_eq!(acc_body["role"], "member");

    // Re-accepting the same invite fails with 409 Conflict
    let (reacc_st, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        Some(&member_cookie),
        Some(json!({ "token": plaintext_token })),
    )
    .await;
    assert_eq!(reacc_st, StatusCode::CONFLICT);

    // 4. RBAC: 'member' is forbidden from invites, events, role changes, and intake tokens
    let (m_inv, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/org/invites",
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(m_inv, StatusCode::FORBIDDEN);

    let (m_ev, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/org/events",
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(m_ev, StatusCode::FORBIDDEN);

    let (m_tok, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_a_id}/intake-tokens"),
        Some(&member_cookie),
        Some(json!({ "label": "Forbidden Token" })),
    )
    .await;
    assert_eq!(m_tok, StatusCode::FORBIDDEN);

    // 5. Owner promotes member to admin; admin can read events, cannot promote to owner or demote owner
    let (prom_st, _, prom_body) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/org/members/{member_id}"),
        Some(&owner_cookie),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(prom_st, StatusCode::OK);
    assert_eq!(prom_body["role"], "admin");

    let (admin_ev, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/org/events",
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(admin_ev, StatusCode::OK);

    let (admin_escalate, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/org/members/{member_id}"),
        Some(&member_cookie),
        Some(json!({ "role": "owner" })),
    )
    .await;
    assert_eq!(admin_escalate, StatusCode::FORBIDDEN);

    let (admin_demote_owner, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/org/members/{owner_id}"),
        Some(&member_cookie),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(admin_demote_owner, StatusCode::FORBIDDEN);

    // Owner cannot demote or remove the last owner
    let (last_owner_demote, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/org/members/{owner_id}"),
        Some(&owner_cookie),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(last_owner_demote, StatusCode::CONFLICT);

    let (last_owner_remove, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/org/members/{owner_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(last_owner_remove, StatusCode::CONFLICT);

    // 6. Existing user (member) invited to Org B -> joins Org B and switches between Org A & Org B
    let (inv_b_st, _, inv_b_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&other_cookie),
        Some(json!({ "email": member_email, "role": "member" })),
    )
    .await;
    assert_eq!(inv_b_st, StatusCode::CREATED);
    let token_b = inv_b_body["plaintext_token"].as_str().unwrap();

    let (acc_b_st, _, acc_b_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        Some(&member_cookie),
        Some(json!({ "token": token_b })),
    )
    .await;
    assert_eq!(acc_b_st, StatusCode::OK);
    assert_eq!(acc_b_body["organization"]["id"], org_b_id);

    let (orgs_st, _, orgs_list) = send_json(
        &app,
        Method::GET,
        "/api/v1/orgs",
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(orgs_st, StatusCode::OK);
    assert_eq!(orgs_list.as_array().unwrap().len(), 2);

    // Switch back to Org A
    let (sw_st, _, sw_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/switch-org",
        Some(&member_cookie),
        Some(json!({ "organization_id": org_a_id })),
    )
    .await;
    assert_eq!(sw_st, StatusCode::OK);
    assert_eq!(sw_body["organization"]["id"], org_a_id);
}

#[tokio::test]
async fn removing_org_member_cleans_teams_leader_item_assignee_and_session() {
    let (app, pool) = setup_app().await;
    let (owner_cookie, _owner_id, org_id, board_id) = register_tenant(&app, "cleanup_owner").await;

    let unique = Uuid::new_v4().simple().to_string();
    let email = format!("departing+{unique}@example.com");
    let (_, _, inv) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({ "email": email, "role": "member" })),
    )
    .await;
    let token = inv["plaintext_token"].as_str().unwrap();

    let (_, member_cookie, acc) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": token,
            "display_name": "Departing Dev",
            "password": "departing-password"
        })),
    )
    .await;
    let member_cookie = member_cookie.unwrap();
    let member_uuid = Uuid::parse_str(acc["user"]["id"].as_str().unwrap()).unwrap();
    let org_uuid = Uuid::parse_str(&org_id).unwrap();

    // Create a card and wire a team + leader + assignee directly to test transactional cleanup
    let (_, _, item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({ "title": "Assigned to departing member" })),
    )
    .await;
    let item_uuid = Uuid::parse_str(item["id"].as_str().unwrap()).unwrap();
    let team_uuid = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO teams (id, organization_id, name, leader_user_id) VALUES ($1, $2, 'Gameplay', $3)",
    )
    .bind(team_uuid)
    .bind(org_uuid)
    .bind(member_uuid)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query("INSERT INTO team_members (team_id, organization_id, user_id) VALUES ($1, $2, $3)")
        .bind(team_uuid)
        .bind(org_uuid)
        .bind(member_uuid)
        .execute(&pool)
        .await
        .unwrap();

    sqlx::query("UPDATE items SET assignee_user_id = $1, assignee_team_id = $2 WHERE id = $3")
        .bind(member_uuid)
        .bind(team_uuid)
        .bind(item_uuid)
        .execute(&pool)
        .await
        .unwrap();

    // Remove member from organization
    let (del_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/org/members/{member_uuid}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(del_st, StatusCode::NO_CONTENT);

    // Verify transactional cleanup
    let team_member_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM team_members WHERE team_id = $1 AND user_id = $2)",
    )
    .bind(team_uuid)
    .bind(member_uuid)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!team_member_exists);

    let team_leader: Option<Uuid> =
        sqlx::query_scalar("SELECT leader_user_id FROM teams WHERE id = $1")
            .bind(team_uuid)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(team_leader.is_none());

    let item_assignee: Option<Uuid> =
        sqlx::query_scalar("SELECT assignee_user_id FROM items WHERE id = $1")
            .bind(item_uuid)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(item_assignee.is_none());

    // Departed member's org session is invalidated
    let (me_st, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(me_st, StatusCode::UNAUTHORIZED);

    // Second scenario: removing a non-leader member notifies the team's leader about their
    // newly unassigned open team task.
    let (_, _, inv2) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({
            "email": format!("departing2+{unique}@example.com"),
            "role": "member"
        })),
    )
    .await;
    let tok2 = inv2["plaintext_token"].as_str().unwrap().to_string();
    let (_, _, acc2) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": tok2,
            "display_name": "Departing Teammate",
            "password": "departing-password-2"
        })),
    )
    .await;
    let member2_id = acc2["user"]["id"].as_str().unwrap().to_string();

    // Owner leads a team containing member2 and assigns an open item to (team, member2)
    let (_, _, me_owner) = send_json(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&owner_cookie),
        None,
    )
    .await;
    let owner_id = me_owner["user"]["id"].as_str().unwrap().to_string();

    let (t_st, _, team2) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({ "name": "Art Squad", "leader_user_id": owner_id })),
    )
    .await;
    assert_eq!(t_st, StatusCode::CREATED);
    let team2_id = team2["id"].as_str().unwrap().to_string();

    let (item2_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "title": "Handoff shader bug",
            "assignee_team_id": team2_id,
            "assignee_user_id": member2_id
        })),
    )
    .await;
    assert_eq!(item2_st, StatusCode::CREATED);

    let (del2_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/org/members/{member2_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(del2_st, StatusCode::NO_CONTENT);

    let (_, _, owner_notifs) = send_json(
        &app,
        Method::GET,
        "/api/v1/notifications?unread_only=true",
        Some(&owner_cookie),
        None,
    )
    .await;
    let has_triage_alert = owner_notifs["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["event_type"] == "team.task_unassigned" && n["team_id"] == team2_id);
    assert!(
        has_triage_alert,
        "team leader must be notified when a removed member leaves a team task unassigned"
    );
}
