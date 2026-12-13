use std::sync::{Arc, Mutex};

use ashlar_pm::{
    build_router, connect_db,
    notifications::NotificationEvent,
    outbound::{
        process_due_deliveries, sign_generic_payload, EmailFuture, EmailMessage, EmailResponse,
        EmailTransport, WebhookFuture, WebhookRequest, WebhookResponse, WebhookTransport,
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
use tokio::sync::Mutex as AsyncMutex;
use tower::ServiceExt;
use uuid::Uuid;

static OUTBOX_TEST_LOCK: AsyncMutex<()> = AsyncMutex::const_new(());

struct MockWebhookTransport {
    next_status: Mutex<u16>,
    requests: Mutex<Vec<WebhookRequest>>,
}

impl MockWebhookTransport {
    fn new(status: u16) -> Self {
        Self {
            next_status: Mutex::new(status),
            requests: Mutex::new(Vec::new()),
        }
    }

    fn set_status(&self, status: u16) {
        *self.next_status.lock().unwrap() = status;
    }

    fn captured(&self) -> Vec<WebhookRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl WebhookTransport for MockWebhookTransport {
    fn send<'a>(&'a self, req: WebhookRequest) -> WebhookFuture<'a> {
        self.requests.lock().unwrap().push(req);
        let status = *self.next_status.lock().unwrap();
        Box::pin(async move {
            if (200..300).contains(&status) {
                WebhookResponse {
                    status_code: Some(status),
                    error: None,
                }
            } else {
                WebhookResponse {
                    status_code: Some(status),
                    error: Some(format!("mock HTTP {status}")),
                }
            }
        })
    }
}

struct MockEmailTransport {
    fail_mode: Mutex<bool>,
    sent: Mutex<Vec<EmailMessage>>,
}

impl MockEmailTransport {
    fn new() -> Self {
        Self {
            fail_mode: Mutex::new(false),
            sent: Mutex::new(Vec::new()),
        }
    }

    fn set_fail(&self, fail: bool) {
        *self.fail_mode.lock().unwrap() = fail;
    }

    fn captured(&self) -> Vec<EmailMessage> {
        self.sent.lock().unwrap().clone()
    }
}

impl EmailTransport for MockEmailTransport {
    fn send<'a>(&'a self, msg: EmailMessage) -> EmailFuture<'a> {
        let should_fail = *self.fail_mode.lock().unwrap();
        if !should_fail {
            self.sent.lock().unwrap().push(msg);
        }
        Box::pin(async move {
            if should_fail {
                EmailResponse::err("mock SMTP temporary error")
            } else {
                EmailResponse::ok()
            }
        })
    }
}

async fn setup_app() -> (
    Router,
    AppState,
    PgPool,
    Arc<MockWebhookTransport>,
    Arc<MockEmailTransport>,
) {
    let database_url = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    });
    let pool = connect_db(&database_url)
        .await
        .expect("connect to test postgres");
    run_migrations(&pool).await.expect("run migrations");

    let webhook_transport = Arc::new(MockWebhookTransport::new(200));
    let email_transport = Arc::new(MockEmailTransport::new());

    let state = AppState::new(
        pool.clone(),
        "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
    )
    .with_public_base_url("https://ashlar.studio.test")
    .with_webhook_transport(webhook_transport.clone())
    .with_email_transport(email_transport.clone());

    let router = build_router(state.clone());
    (router, state, pool, webhook_transport, email_transport)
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
) -> (String, String, String) {
    let unique = Uuid::new_v4().simple().to_string();
    let email = format!("{label}+{unique}@example.com");
    let (_, _, inv) = send_json(
        app,
        Method::POST,
        "/api/v1/org/invites",
        Some(owner_cookie),
        Some(json!({
            "email": email,
            "role": role
        })),
    )
    .await;
    let token = inv["plaintext_token"].as_str().unwrap().to_string();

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
        email,
    )
}

#[tokio::test]
async fn outbox_worker_delivers_webhooks_retries_dead_letters_and_preserves_hr_isolation() {
    let _guard = OUTBOX_TEST_LOCK.lock().await;
    let (app, state, pool, webhook_transport, _email_transport) = setup_app().await;
    let (owner_cookie, _owner_id, org_board_id) = register_tenant(&app, "m6_wrk_owner").await;
    let (eng_admin_cookie, _eng_admin_id, _) =
        invite_user(&app, &owner_cookie, "m6_wrk_admin", "admin").await;
    let (hr_lead_cookie, hr_lead_id, _) =
        invite_user(&app, &owner_cookie, "m6_wrk_hr", "member").await;

    // Drain any invite emails enqueued during setup so we start cleanly.
    let _ = process_due_deliveries(&state).await.unwrap();

    // 1. Create Discord, Slack, and Generic org-wide channels.
    let (_, _, ch_discord) = send_json(
        &app,
        Method::POST,
        "/api/v1/outbound-channels",
        Some(&owner_cookie),
        Some(json!({
            "name": "Discord Dev",
            "provider": "discord",
            "target_url": "https://discord.com/api/webhooks/99999/discord_token_1234",
            "event_types": ["item.comment_added"]
        })),
    )
    .await;
    let discord_id = ch_discord["channel"]["id"].as_str().unwrap().to_string();

    let (_, _, ch_slack) = send_json(
        &app,
        Method::POST,
        "/api/v1/outbound-channels",
        Some(&owner_cookie),
        Some(json!({
            "name": "Slack Dev",
            "provider": "slack",
            "target_url": "https://hooks.slack.com/services/T111/B222/slack_token_5678",
            "event_types": ["item.comment_added"]
        })),
    )
    .await;
    let _slack_id = ch_slack["channel"]["id"].as_str().unwrap().to_string();

    let generic_url = format!(
        "https://ci.example.org/hooks/ashlar_{}",
        Uuid::new_v4().simple()
    );
    let (_, _, ch_generic) = send_json(
        &app,
        Method::POST,
        "/api/v1/outbound-channels",
        Some(&owner_cookie),
        Some(json!({
            "name": "Generic CI",
            "provider": "generic",
            "target_url": generic_url,
            "event_types": ["item.comment_added"]
        })),
    )
    .await;
    let generic_secret = ch_generic["plaintext_signing_secret"]
        .as_str()
        .unwrap()
        .to_string();

    // Trigger item.comment_added on org board -> 3 pending deliveries.
    let (_, _, item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{org_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({ "title": "Outbox Delivery Card" })),
    )
    .await;
    let item_id = item["id"].as_str().unwrap().to_string();

    let (cmt_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{item_id}/comments"),
        Some(&owner_cookie),
        Some(json!({ "body": "Delivering to Discord, Slack, and Generic." })),
    )
    .await;
    assert_eq!(cmt_st, StatusCode::CREATED);

    // Run worker until all due deliveries (including our 3) are processed.
    let mut processed = 0usize;
    loop {
        let batch = process_due_deliveries(&state).await.unwrap();
        processed += batch;
        if batch < 20 {
            break;
        }
    }
    assert!(processed >= 3);

    let reqs = webhook_transport.captured();
    let generic_req = reqs
        .iter()
        .find(|r| r.url == generic_url)
        .expect("generic webhook sent");
    let expected_sig = sign_generic_payload(&generic_secret, &generic_req.body_bytes);
    assert_eq!(
        generic_req.signature_256.as_deref(),
        Some(expected_sig.as_str())
    );

    let discord_req = reqs
        .iter()
        .find(|r| r.url.contains("discord.com"))
        .expect("discord webhook sent");
    let discord_json: Value = serde_json::from_slice(&discord_req.body_bytes).unwrap();
    assert_eq!(discord_json["username"], "Ashlar");
    assert_eq!(discord_json["embeds"][0]["color"], 13938487);

    let slack_req = reqs
        .iter()
        .find(|r| r.url.contains("hooks.slack.com"))
        .expect("slack webhook sent");
    let slack_json: Value = serde_json::from_slice(&slack_req.body_bytes).unwrap();
    assert!(slack_json["blocks"].is_array());

    // 2. Test transient 500 -> failed with backoff, permanent 400 -> dead_letter, manual retry -> delivered!
    webhook_transport.set_status(500);
    let (_, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{item_id}/comments"),
        Some(&owner_cookie),
        Some(json!({ "body": "Transient error comment" })),
    )
    .await;
    let _ = process_due_deliveries(&state).await.unwrap();

    let (_, _, failed_list) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/outbound-deliveries?channel_id={discord_id}&status=failed"),
        Some(&owner_cookie),
        None,
    )
    .await;
    let failed_arr = failed_list.as_array().unwrap();
    assert_eq!(failed_arr.len(), 1);
    assert_eq!(failed_arr[0]["attempt_count"], 1);
    assert_eq!(failed_arr[0]["last_http_status"], 500);
    let failed_delivery_id = failed_arr[0]["id"].as_str().unwrap().to_string();

    // Force next_attempt_at due now and switch mock to permanent 400 -> dead_letter.
    sqlx::query("UPDATE outbound_deliveries SET next_attempt_at = now() - interval '1 second' WHERE id = $1")
        .bind(Uuid::parse_str(&failed_delivery_id).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    webhook_transport.set_status(400);
    let _ = process_due_deliveries(&state).await.unwrap();

    let (_, _, dl_list) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/outbound-deliveries?channel_id={discord_id}&status=dead_letter"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert!(dl_list
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["id"] == failed_delivery_id && d["last_http_status"] == 400));

    // Manual retry via POST /api/v1/outbound-deliveries/:id/retry -> back to pending, attempt_count = 0.
    let (retry_st, _, retried) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/outbound-deliveries/{failed_delivery_id}/retry"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(retry_st, StatusCode::OK);
    assert_eq!(retried["status"], "pending");
    assert_eq!(retried["attempt_count"], 0);

    // Flip mock back to 200 -> worker delivers it!
    webhook_transport.set_status(200);
    let _ = process_due_deliveries(&state).await.unwrap();

    let (_, _, delivered_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/outbound-deliveries?channel_id={discord_id}&status=delivered"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert!(delivered_after
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["id"] == failed_delivery_id));

    // 3. Confidential HR delivery log isolation against non-HR admin.
    let (_, _, hr_team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({ "name": "HR Dept", "leader_user_id": hr_lead_id })),
    )
    .await;
    let hr_team_id = hr_team["id"].as_str().unwrap().to_string();

    let (_, _, hr_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_cookie),
        Some(json!({
            "name": "HR Private",
            "visibility": "restricted",
            "allowed_team_ids": [hr_team_id]
        })),
    )
    .await;
    let hr_board_id = hr_board["id"].as_str().unwrap().to_string();

    let (_, _, hr_ch) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/outbound-channels"),
        Some(&hr_lead_cookie),
        Some(json!({
            "name": "#hr-alerts",
            "provider": "slack",
            "target_url": "https://hooks.slack.com/services/T999/B888/hr_secret_1234",
            "event_types": ["item.comment_added"]
        })),
    )
    .await;
    let hr_ch_id = hr_ch["channel"]["id"].as_str().unwrap().to_string();

    let (_, _, hr_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&hr_lead_cookie),
        Some(json!({ "title": "HR Sensitive Case" })),
    )
    .await;
    let hr_item_id = hr_item["id"].as_str().unwrap().to_string();

    webhook_transport.set_status(400);
    let (_, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{hr_item_id}/comments"),
        Some(&hr_lead_cookie),
        Some(json!({ "body": "Confidential note." })),
    )
    .await;
    let _ = process_due_deliveries(&state).await.unwrap();

    // HR Lead sees the delivery on the HR board endpoint.
    let (hr_dl_st, _, hr_dls) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/outbound-deliveries"),
        Some(&hr_lead_cookie),
        None,
    )
    .await;
    assert_eq!(hr_dl_st, StatusCode::OK);
    let hr_arr = hr_dls.as_array().unwrap();
    assert_eq!(hr_arr.len(), 1);
    let hr_delivery_id = hr_arr[0]["id"].as_str().unwrap().to_string();

    // Non-HR admin gets 404 on HR board delivery log and HR delivery retry,
    // and HR deliveries are filtered OUT of GET /api/v1/outbound-deliveries!
    let (admin_hr_board_st, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/outbound-deliveries"),
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert_eq!(admin_hr_board_st, StatusCode::NOT_FOUND);

    let (admin_hr_retry_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/outbound-deliveries/{hr_delivery_id}/retry"),
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert_eq!(admin_hr_retry_st, StatusCode::NOT_FOUND);

    let (_, _, admin_org_dls) = send_json(
        &app,
        Method::GET,
        "/api/v1/outbound-deliveries",
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert!(!admin_org_dls
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["channel_id"] == hr_ch_id || d["board_id"] == hr_board_id));
}

#[tokio::test]
async fn smtp_invites_and_email_enabled_notifications_deliver_and_wipe_encrypted_payload() {
    let _guard = OUTBOX_TEST_LOCK.lock().await;
    let (app, state, pool, _webhook_transport, email_transport) = setup_app().await;
    let (owner_cookie, _owner_id, board_id) = register_tenant(&app, "m6_smtp_owner").await;

    // 1. Invite member -> creates encrypted smtp_email outbox row; worker delivers and wipes payload_encrypted.
    let (member_cookie, member_id, member_email) =
        invite_user(&app, &owner_cookie, "m6_smtp_mem", "member").await;

    // Verify encrypted payload exists in DB before worker runs.
    let pre_encrypted_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM outbound_deliveries WHERE delivery_kind = 'smtp_email' AND event_type = 'org.invite_created' AND payload_encrypted IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(pre_encrypted_count >= 1);

    let _ = process_due_deliveries(&state).await.unwrap();

    let sent_emails = email_transport.captured();
    assert!(sent_emails.iter().any(
        |m| m.to == member_email && m.text_body.contains("https://ashlar.studio.test/?invite=")
    ));

    // Verify payload_encrypted was wiped to NULL upon delivery!
    let remaining_encrypted: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM outbound_deliveries WHERE delivery_kind = 'smtp_email' AND status = 'delivered' AND payload_encrypted IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(remaining_encrypted, 0);

    // 2. Enable email_enabled = true on item.assigned for member -> assigning a card delivers SMTP email.
    let (pref_st, _, _) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/notifications/preferences",
        Some(&member_cookie),
        Some(json!({
            "event_type": "item.assigned",
            "in_app_enabled": true,
            "email_enabled": true
        })),
    )
    .await;
    assert_eq!(pref_st, StatusCode::OK);

    let (item_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "title": "Fix Email Notification Link",
            "assignee_user_id": member_id
        })),
    )
    .await;
    assert_eq!(item_st, StatusCode::CREATED);

    let _ = process_due_deliveries(&state).await.unwrap();

    let emails_after = email_transport.captured();
    assert!(emails_after.iter().any(|m| m.to == member_email
        && m.subject.contains("Fix Email Notification Link")
        && m.text_body.contains("https://ashlar.studio.test/?board=")));

    // 3. Dead-lettered SMTP email wipes payload_encrypted and rejects manual retry with 409 Conflict.
    email_transport.set_fail(true);
    let (_, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({
            "email": format!("deadletter+{}@example.com", Uuid::new_v4().simple()),
            "role": "member"
        })),
    )
    .await;

    // Simulate reaching max attempts so the SMTP delivery dead-letters.
    sqlx::query(
        "UPDATE outbound_deliveries SET attempt_count = max_attempts - 1 WHERE delivery_kind = 'smtp_email' AND status = 'pending'",
    )
    .execute(&pool)
    .await
    .unwrap();

    let _ = process_due_deliveries(&state).await.unwrap();

    let dead_smtp: (Uuid, Option<Vec<u8>>) = sqlx::query_as(
        "SELECT id, payload_encrypted FROM outbound_deliveries WHERE delivery_kind = 'smtp_email' AND status = 'dead_letter' ORDER BY created_at DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        dead_smtp.1.is_none(),
        "dead_letter smtp_email must wipe payload_encrypted"
    );

    let (retry_smtp_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/outbound-deliveries/{}/retry", dead_smtp.0),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(retry_smtp_st, StatusCode::CONFLICT);
}

#[tokio::test]
async fn undecryptable_webhook_dead_letters_and_deduped_triage_skips_duplicate_email() {
    let _guard = OUTBOX_TEST_LOCK.lock().await;
    let (app, state, pool, _webhook_transport, email_transport) = setup_app().await;
    let (owner_cookie, owner_id, board_id) = register_tenant(&app, "m6_hardening_owner").await;

    // 1. Undecryptable channel secret transitions webhook delivery to dead_letter cleanly.
    let (ch_st, _, ch_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/outbound-channels",
        Some(&owner_cookie),
        Some(json!({
            "name": "#corrupt-secret",
            "provider": "discord",
            "target_url": "https://discord.com/api/webhooks/111111111/valid_token_abc",
            "event_types": ["item.assigned"]
        })),
    )
    .await;
    assert_eq!(ch_st, StatusCode::CREATED);
    let channel_id = Uuid::parse_str(ch_body["channel"]["id"].as_str().unwrap()).unwrap();

    let (item_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "title": "Trigger webhook before key mismatch",
            "assignee_user_id": owner_id
        })),
    )
    .await;
    assert_eq!(item_st, StatusCode::CREATED);

    // Corrupt stored target_url_encrypted (simulating rotated SESSION_SECRET).
    sqlx::query("UPDATE outbound_channels SET target_url_encrypted = $1 WHERE id = $2")
        .bind(vec![0u8; 32])
        .bind(channel_id)
        .execute(&pool)
        .await
        .unwrap();

    let _ = process_due_deliveries(&state).await.unwrap();

    let dead_row: (String, Option<String>) = sqlx::query_as(
        "SELECT status, last_error FROM outbound_deliveries WHERE channel_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(channel_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(dead_row.0, "dead_letter");
    assert!(dead_row.1.as_deref().unwrap_or("").contains("decrypt"));

    // 2. Deduplicated unread team.task_unassigned alert must not enqueue a duplicate SMTP email.
    let (pref_st, _, _) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/notifications/preferences",
        Some(&owner_cookie),
        Some(json!({
            "event_type": "team.task_unassigned",
            "in_app_enabled": true,
            "email_enabled": true
        })),
    )
    .await;
    assert_eq!(pref_st, StatusCode::OK);

    let (team_st, _, team_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "Gameplay Triage",
            "leader_user_id": owner_id
        })),
    )
    .await;
    assert_eq!(team_st, StatusCode::CREATED);
    let team_id = team_body["id"].as_str().unwrap().to_string();

    let (t_item_st, _, t_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "title": "Unassigned team triage task",
            "assignee_team_id": team_id
        })),
    )
    .await;
    assert_eq!(t_item_st, StatusCode::CREATED);
    let t_item_id = t_item["id"].as_str().unwrap().to_string();

    let _ = process_due_deliveries(&state).await.unwrap();
    let count_first = email_transport
        .captured()
        .iter()
        .filter(|m| m.subject.contains("Unassigned task in Gameplay Triage"))
        .count();
    assert_eq!(count_first, 1);

    // Dispatch a duplicate team.task_unassigned notification while the first alert is still unread.
    let org_id: Uuid = sqlx::query_scalar("SELECT organization_id FROM items WHERE id = $1")
        .bind(Uuid::parse_str(&t_item_id).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let inserted = state
        .notification_sink
        .dispatch_in_tx(
            &mut tx,
            &NotificationEvent {
                organization_id: org_id,
                recipient_user_id: Uuid::parse_str(&owner_id).unwrap(),
                event_type: "team.task_unassigned".to_string(),
                item_id: Some(Uuid::parse_str(&t_item_id).unwrap()),
                team_id: Some(Uuid::parse_str(&team_id).unwrap()),
                title: "Unassigned task in Gameplay Triage".to_string(),
                body: Some("Duplicate unread triage alert".to_string()),
                payload: json!({ "board_id": board_id, "action_path": "/" }),
                dedupe_unread_by_item_team: true,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(!inserted, "duplicate unread in-app alert must be skipped");

    let _ = process_due_deliveries(&state).await.unwrap();
    let count_second = email_transport
        .captured()
        .iter()
        .filter(|m| m.subject.contains("Unassigned task in Gameplay Triage"))
        .count();
    assert_eq!(
        count_second, 1,
        "unread dedupe must suppress duplicate team.task_unassigned SMTP emails"
    );
}
