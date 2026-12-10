use std::sync::Arc;

use ashlar_pm::{build_router, connect_db, run_migrations, storage::LocalFsStorage, AppState};
use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

async fn setup_app_with_upload_limit(max_upload_bytes: usize) -> (Router, std::path::PathBuf) {
    let database_url = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    });
    let pool = connect_db(&database_url)
        .await
        .expect("connect to test postgres");
    run_migrations(&pool).await.expect("run migrations");

    let temp_dir = std::env::temp_dir().join(format!("ashlar-test-uploads-{}", Uuid::new_v4()));
    let storage = Arc::new(LocalFsStorage::new(&temp_dir));

    let app = build_router(
        AppState::new(
            pool,
            "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
        )
        .with_attachment_storage(storage)
        .with_max_upload_bytes(max_upload_bytes),
    );

    (app, temp_dir)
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

async fn upload_multipart(
    app: &Router,
    uri: &str,
    cookie: &str,
    filename: &str,
    content_type: &str,
    data: &[u8],
) -> (StatusCode, Value) {
    let boundary = "----AshlarTestBoundary7MA4YWxkTrZu0gW";
    let mut payload = Vec::new();
    payload.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    payload.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    payload.extend_from_slice(data);
    payload.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let req = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::COOKIE, cookie)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(payload))
        .unwrap();

    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

async fn register_tenant(app: &Router, label: &str) -> (String, String, String, String) {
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
        body["organization"]["id"].as_str().unwrap().to_string(),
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
async fn attachments_mime_size_traversal_headers_and_audit_soft_delete() {
    let (app, temp_dir) = setup_app_with_upload_limit(1024).await;
    let (owner_cookie, _owner_id, org_id, board_id) = register_tenant(&app, "att_owner").await;
    let (member_cookie, _member_id) =
        invite_user(&app, &owner_cookie, "att_member", "member").await;

    let (_, _, item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/items"),
        Some(&owner_cookie),
        Some(json!({ "title": "Screenshot bug card" })),
    )
    .await;
    let item_id = item["id"].as_str().unwrap().to_string();

    // 1. Disallowed MIME types (HTML, SVG, JS) rejected with 400 Bad Request.
    for (fname, mime) in [
        ("xss.html", "text/html"),
        ("vector.svg", "image/svg+xml"),
        ("script.js", "application/javascript"),
    ] {
        let (st, _) = upload_multipart(
            &app,
            &format!("/api/v1/items/{item_id}/attachments"),
            &member_cookie,
            fname,
            mime,
            b"<script>alert(1)</script>",
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "expected 400 for {mime}");
    }

    // 2. Empty file rejected with 400 Bad Request.
    let (empty_st, _) = upload_multipart(
        &app,
        &format!("/api/v1/items/{item_id}/attachments"),
        &member_cookie,
        "empty.txt",
        "text/plain",
        b"",
    )
    .await;
    assert_eq!(empty_st, StatusCode::BAD_REQUEST);

    // 3. Oversized upload (> 1024 bytes) rejected with 413 Payload Too Large.
    let too_big = vec![b'a'; 1025];
    let (big_st, _) = upload_multipart(
        &app,
        &format!("/api/v1/items/{item_id}/attachments"),
        &member_cookie,
        "huge.txt",
        "text/plain",
        &too_big,
    )
    .await;
    assert_eq!(big_st, StatusCode::PAYLOAD_TOO_LARGE);

    // 4. Path-traversal filename sanitized & stored under UUID storage key.
    let png_bytes = b"\x89PNG\r\n\x1a\nfake-png-payload";
    let (up_st, up_body) = upload_multipart(
        &app,
        &format!("/api/v1/items/{item_id}/attachments"),
        &member_cookie,
        "../../etc/crash-shot.png",
        "image/png",
        png_bytes,
    )
    .await;
    assert_eq!(up_st, StatusCode::CREATED);
    let att_id = up_body["id"].as_str().unwrap().to_string();
    assert_eq!(up_body["original_filename"], "crash-shot.png");
    assert_eq!(up_body["content_type"], "image/png");
    assert_eq!(up_body["size_bytes"], png_bytes.len() as i64);
    assert_eq!(up_body["sha256"].as_str().unwrap().len(), 64);

    // Verify blob lives strictly at <temp_dir>/<org_id>/<att_id>.
    let expected_disk_path = temp_dir.join(&org_id).join(&att_id);
    assert!(expected_disk_path.exists());

    // 5. Authenticated PNG download returns inline + nosniff; unauthenticated returns 401.
    let unauth_req = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/v1/attachments/{att_id}/download"))
        .body(Body::empty())
        .unwrap();
    let unauth_resp = app.clone().oneshot(unauth_req).await.unwrap();
    assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

    let dl_req = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/v1/attachments/{att_id}/download"))
        .header(header::COOKIE, &owner_cookie)
        .body(Body::empty())
        .unwrap();
    let dl_resp = app.clone().oneshot(dl_req).await.unwrap();
    assert_eq!(dl_resp.status(), StatusCode::OK);
    assert_eq!(
        dl_resp
            .headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .unwrap(),
        "nosniff"
    );
    assert!(dl_resp
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("inline;"));
    let dl_bytes = dl_resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(dl_bytes.as_ref(), png_bytes);

    // 6. Non-image (text/plain) on board message returns Content-Disposition: attachment.
    let (msg_st, _, msg) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{board_id}/messages"),
        Some(&owner_cookie),
        Some(json!({ "title": "Crash logs", "body": "Attached crash log." })),
    )
    .await;
    assert_eq!(msg_st, StatusCode::CREATED);
    let msg_id = msg["id"].as_str().unwrap().to_string();

    let (msg_up_st, msg_att) = upload_multipart(
        &app,
        &format!("/api/v1/board-messages/{msg_id}/attachments"),
        &owner_cookie,
        "crash.log.txt",
        "text/plain",
        b"stack trace line 1",
    )
    .await;
    assert_eq!(msg_up_st, StatusCode::CREATED);
    let msg_att_id = msg_att["id"].as_str().unwrap().to_string();

    let txt_req = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/v1/attachments/{msg_att_id}/download"))
        .header(header::COOKIE, &member_cookie)
        .body(Body::empty())
        .unwrap();
    let txt_resp = app.clone().oneshot(txt_req).await.unwrap();
    assert_eq!(txt_resp.status(), StatusCode::OK);
    assert!(txt_resp
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("attachment;"));

    // 7. Audit-safe soft delete hides attachment from normal view but preserves blob for audit.
    let (del_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/attachments/{att_id}"),
        Some(&member_cookie),
        None,
    )
    .await;
    assert_eq!(del_st, StatusCode::NO_CONTENT);

    let (_, _, list_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/items/{item_id}/attachments"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(list_after.as_array().unwrap().len(), 0);

    // Normal download returns 404; regular member with include_deleted=true also gets 404.
    let normal_dl = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!("/api/v1/attachments/{att_id}/download"))
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(normal_dl.status(), StatusCode::NOT_FOUND);

    let member_audit_dl = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!(
                    "/api/v1/attachments/{att_id}/download?include_deleted=true"
                ))
                .header(header::COOKIE, &member_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(member_audit_dl.status(), StatusCode::NOT_FOUND);

    // Owner sees soft-deleted attachment in audit endpoint and can download with include_deleted=true.
    let (_, _, audit) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{board_id}/communication-audit"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert!(audit["deleted_attachments"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["id"] == att_id));

    let owner_audit_dl = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!(
                    "/api/v1/attachments/{att_id}/download?include_deleted=true"
                ))
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(owner_audit_dl.status(), StatusCode::OK);

    // 8. Hard-deleting a card with an active attachment soft-deletes it without DB constraint failure.
    let (up2_st, up2) = upload_multipart(
        &app,
        &format!("/api/v1/items/{item_id}/attachments"),
        &owner_cookie,
        "evidence.pdf",
        "application/pdf",
        b"%PDF-1.4 evidence",
    )
    .await;
    assert_eq!(up2_st, StatusCode::CREATED);
    let att2_id = up2["id"].as_str().unwrap().to_string();

    let (del_card_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/items/{item_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(del_card_st, StatusCode::NO_CONTENT);

    let owner_audit_dl2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!(
                    "/api/v1/attachments/{att2_id}/download?include_deleted=true"
                ))
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(owner_audit_dl2.status(), StatusCode::OK);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn confidential_hr_attachment_blocked_for_non_hr_admin() {
    let (app, temp_dir) = setup_app_with_upload_limit(10_485_760).await;
    let (owner_cookie, _owner_id, _org_id, _default_board) =
        register_tenant(&app, "hr_att_owner").await;
    let (eng_admin_cookie, _eng_admin_id) =
        invite_user(&app, &owner_cookie, "hr_att_admin", "admin").await;
    let (hr_lead_cookie, hr_lead_id) =
        invite_user(&app, &owner_cookie, "hr_att_lead", "member").await;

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
            "name": "HR Offer Packets",
            "visibility": "restricted",
            "allowed_team_ids": [hr_team_id]
        })),
    )
    .await;
    let hr_board_id = hr_board["id"].as_str().unwrap().to_string();

    let (_, _, hr_item) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&hr_lead_cookie),
        Some(json!({ "title": "Confidential Offer — Senior Engineer" })),
    )
    .await;
    let hr_item_id = hr_item["id"].as_str().unwrap().to_string();

    let (up_st, up_body) = upload_multipart(
        &app,
        &format!("/api/v1/items/{hr_item_id}/attachments"),
        &hr_lead_cookie,
        "offer-letter.pdf",
        "application/pdf",
        b"%PDF-1.4 confidential salary",
    )
    .await;
    assert_eq!(up_st, StatusCode::CREATED);
    let att_id = up_body["id"].as_str().unwrap().to_string();

    // Non-HR admin gets 404 trying to list or download the confidential HR attachment!
    let (admin_list_st, _, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/items/{hr_item_id}/attachments"),
        Some(&eng_admin_cookie),
        None,
    )
    .await;
    assert_eq!(admin_list_st, StatusCode::NOT_FOUND);

    let admin_dl = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!("/api/v1/attachments/{att_id}/download"))
                .header(header::COOKIE, &eng_admin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(admin_dl.status(), StatusCode::NOT_FOUND);

    // HR Lead can download cleanly.
    let hr_dl = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!("/api/v1/attachments/{att_id}/download"))
                .header(header::COOKIE, &hr_lead_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(hr_dl.status(), StatusCode::OK);

    let _ = std::fs::remove_dir_all(&temp_dir);
}
