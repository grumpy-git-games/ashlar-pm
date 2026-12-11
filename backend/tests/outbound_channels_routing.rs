use std::sync::{Arc, Mutex};

use ashlar_pm::{
    build_router, connect_db,
    outbound::{
        sign_generic_payload, WebhookFuture, WebhookRequest, WebhookResponse, WebhookTransport,
    },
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

#[derive(Default)]
struct RecordingWebhookTransport {
    requests: Mutex<Vec<WebhookRequest>>,
}

impl RecordingWebhookTransport {
    fn captured(&self) -> Vec<WebhookRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl WebhookTransport for RecordingWebhookTransport {
    fn send<'a>(&'a self, req: WebhookRequest) -> WebhookFuture<'a> {
        self.requests.lock().unwrap().push(req);
        Box::pin(async {
            WebhookResponse {
                status_code: Some(200),
                error: None,
            }
        })
    }
}

async fn setup_app() -> (Router, PgPool, Arc<RecordingWebhookTransport>) {
    let database_url = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    });
    let pool = connect_db(&database_url)
        .await
        .expect("connect to test postgres");
    run_migrations(&pool).await.expect("run migrations");

    let transport = Arc::new(RecordingWebhookTransport::default());
    let state = AppState::new(
        pool.clone(),
        "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
    )
    .with_public_base_url("https://ashlar.test.studio")
    .with_webhook_transport(transport.clone());

    (build_router(state), pool, transport)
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
    let (_, _, inv) = send_json(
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
async fn outbound_channels_crud_signing_secret_ssrf_and_test_ping() {
    let (app, _pool, transport) = setup_app().await;
    let (owner_cookie, _owner_id, _board_id) = register_tenant(&app, "m6_ch_owner").await;
    let (member_cookie, _member_id) = invite_user(&app, &owner_cookie, "m6_ch_mem", "member").await;

    // 1. Integrations status exposes safe booleans & public base URL only.
    let (st, _, status_body) = send_json(
        &app,
        Method::GET,
        "/api/v1/integrations/status",
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(status_body["smtp_configured"], false);
    assert_eq!(status_body["public_base_url"], "https://ashlar.test.studio");
    assert_eq!(status_body["allow_insecure_webhooks"], false);

    // 2. Member cannot manage org-wide channels (403 Forbidden).
    let (mem_st, _, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/outbound-channels",
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(mem_st, StatusCode::FORBIDDEN);

    // 3. SSRF & provider prefix validation rejects bad URLs with 400 Bad Request.
    for (provider, url) in [
        ("generic", "https://169.254.169.254/latest/meta-data/"),
        ("generic", "http://127.0.0.1:8080/hook"),
        ("discord", "https://evil.example.com/api/webhooks/123/abc"),
        ("slack", "https://hooks.slack.com/not-services/123"),
    ] {
        let (bad_st, _, _) = send_json(
            &app,
            Method::POST,
            "/api/v1/outbound-channels",
            Some(&owner_cookie),
            Some(json!({
                "name": "Bad hook",
                "provider": provider,
                "target_url": url,
                "event_types": ["item.comment_added"]
            })),
        )
        .await;
        assert_eq!(bad_st, StatusCode::BAD_REQUEST, "expected 400 for {url}");
    }

    // 4. Create generic org-wide channel -> returns one-time plaintext_signing_secret & masked URL.
    let raw_generic_url = "https://hooks.example.org/ashlar/secret_endpoint_token_9876";
    let (create_st, _, created) = send_json(
        &app,
        Method::POST,
        "/api/v1/outbound-channels",
        Some(&owner_cookie),
        Some(json!({
            "name": "Build Pipeline Webhook",
            "provider": "generic",
            "target_url": raw_generic_url,
            "event_types": ["item.assigned", "org.invite_created"]
        })),
    )
    .await;
    assert_eq!(create_st, StatusCode::CREATED);
    let channel_id = created["channel"]["id"].as_str().unwrap().to_string();
    let signing_secret = created["plaintext_signing_secret"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(signing_secret.len(), 64);
    assert_eq!(created["channel"]["has_signing_secret"], true);
    let masked = created["channel"]["target_url_masked"].as_str().unwrap();
    assert!(!masked.contains("secret_endpoint_token"));

    // 5. GET /api/v1/outbound-channels NEVER exposes plaintext secret or raw URL.
    let (list_st, _, list_body) = send_json(
        &app,
        Method::GET,
        "/api/v1/outbound-channels",
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(list_st, StatusCode::OK);
    let list_str = list_body.to_string();
    assert!(!list_str.contains(&signing_secret));
    assert!(!list_str.contains("secret_endpoint_token"));

    // 6. POST /api/v1/outbound-channels/:id/test sends immediate HMAC-signed delivery.
    let (test_st, _, test_delivery) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/outbound-channels/{channel_id}/test"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(test_st, StatusCode::OK);
    assert_eq!(test_delivery["status"], "delivered");
    assert_eq!(test_delivery["event_type"], "channel.test");
    assert_eq!(test_delivery["last_http_status"], 200);

    let captured = transport.captured();
    assert_eq!(captured.len(), 1);
    assert_eq!(captured[0].url, raw_generic_url);
    assert_eq!(captured[0].event_type, "channel.test");
    let expected_sig = sign_generic_payload(&signing_secret, &captured[0].body_bytes);
    assert_eq!(
        captured[0].signature_256.as_deref(),
        Some(expected_sig.as_str())
    );

    // 7. Rotate signing secret via PATCH -> returns new secret; DELETE removes channel.
    let (patch_st, _, patched) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/outbound-channels/{channel_id}"),
        Some(&owner_cookie),
        Some(json!({
            "name": "Build Pipeline Renamed",
            "rotate_signing_secret": true
        })),
    )
    .await;
    assert_eq!(patch_st, StatusCode::OK);
    assert_eq!(patched["channel"]["name"], "Build Pipeline Renamed");
    let rotated_secret = patched["plaintext_signing_secret"].as_str().unwrap();
    assert_ne!(rotated_secret, signing_secret);

    let (del_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/outbound-channels/{channel_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(del_st, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn confidential_hr_events_never_leak_to_org_wide_channels_and_block_non_hr_admins() {
    let (app, pool, _transport) = setup_app().await;
    let (owner_cookie, _owner_id, org_board_id) = register_tenant(&app, "m6_hr_owner").await;
    let (eng_admin_cookie, _eng_admin_id) =
        invite_user(&app, &owner_cookie, "m6_eng_admin", "admin").await;
    let (hr_lead_cookie, hr_lead_id) =
        invite_user(&app, &owner_cookie, "m6_hr_lead", "member").await;

    // Create org-wide Discord channel subscribed to comments and board messages.
    let (st, _, org_ch) = send_json(
        &app,
        Method::POST,
        "/api/v1/outbound-channels",
        Some(&owner_cookie),
        Some(json!({
            "name": "#studio-updates",
            "provider": "discord",
            "target_url": "https://discord.com/api/webhooks/111122223333/org_secret_token_abcd",
            "event_types": ["item.comment_added", "board.message_posted"]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let org_ch_id = Uuid::parse_str(org_ch["channel"]["id"].as_str().unwrap()).unwrap();

    // Create HR team + restricted HR board.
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
            "name": "HR Confidential",
            "visibility": "restricted",
            "allowed_team_ids": [hr_team_id]
        })),
    )
    .await;
    let hr_board_id = hr_board["id"].as_str().unwrap().to_string();

    // Non-HR admin gets 404 trying to list or create webhooks on the restricted HR board.
    let (admin_list_st, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/outbound-channels"),
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert_eq!(admin_list_st, StatusCode::NOT_FOUND);

    // HR Lead cannot subscribe a board-scoped channel to org.invite_created (400 Bad Request).
    let (bad_ev_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/outbound-channels"),
        Some(&hr_lead_cookie),
        Some(json!({
            "name": "#hr-private",
            "provider": "slack",
            "target_url": "https://hooks.slack.com/services/T111/B222/secret9999",
            "event_types": ["org.invite_created"]
        })),
    )
    .await;
    assert_eq!(bad_ev_st, StatusCode::BAD_REQUEST);

    // HR Lead creates a board-scoped Slack channel on the restricted HR board.
    let (hr_ch_st, _, hr_ch) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/outbound-channels"),
        Some(&hr_lead_cookie),
        Some(json!({
            "name": "#hr-private",
            "provider": "slack",
            "target_url": "https://hooks.slack.com/services/T111/B222/secret9999",
            "event_types": ["item.comment_added", "board.message_posted"]
        })),
    )
    .await;
    assert_eq!(hr_ch_st, StatusCode::CREATED);
    let hr_ch_id = Uuid::parse_str(hr_ch["channel"]["id"].as_str().unwrap()).unwrap();

    // Non-HR admin gets 404 trying to PATCH/DELETE/test the HR channel by ID.
    let (admin_patch_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/outbound-channels/{hr_ch_id}"),
        Some(&eng_admin_cookie),
        Some(json!({ "name": "Hijacked" })),
    )
    .await;
    assert_eq!(admin_patch_st, StatusCode::NOT_FOUND);

    // Post a confidential comment on an HR card.
    let (_, _, hr_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&hr_lead_cookie),
        Some(json!({ "title": "Confidential Comp Band Adjustment" })),
    )
    .await;
    let hr_item_id = hr_item["id"].as_str().unwrap().to_string();

    let (hr_cmt_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{hr_item_id}/comments"),
        Some(&hr_lead_cookie),
        Some(json!({ "body": "Approved executive offer package." })),
    )
    .await;
    assert_eq!(hr_cmt_st, StatusCode::CREATED);

    // Verify outbox: HR comment enqueued ONLY to HR board-scoped channel, NEVER to org-wide channel!
    let org_ch_hr_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM outbound_deliveries WHERE channel_id = $1 AND event_type = 'item.comment_added'",
    )
    .bind(org_ch_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        org_ch_hr_count, 0,
        "HR event must NEVER enqueue to org-wide channel"
    );

    let hr_ch_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM outbound_deliveries WHERE channel_id = $1 AND event_type = 'item.comment_added'",
    )
    .bind(hr_ch_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        hr_ch_count, 1,
        "HR event should enqueue to HR board-scoped channel"
    );

    // Post a comment on the standard org-visible board -> enqueues to org-wide Discord channel!
    let (_, _, org_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{org_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({ "title": "Public Sprint Card" })),
    )
    .await;
    let org_item_id = org_item["id"].as_str().unwrap().to_string();

    let (org_cmt_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{org_item_id}/comments"),
        Some(&owner_cookie),
        Some(json!({ "body": "Ready for playtest." })),
    )
    .await;
    assert_eq!(org_cmt_st, StatusCode::CREATED);

    let org_ch_after: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM outbound_deliveries WHERE channel_id = $1 AND event_type = 'item.comment_added'",
    )
    .bind(org_ch_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        org_ch_after, 1,
        "Org-visible board event should enqueue to org-wide channel"
    );
}
