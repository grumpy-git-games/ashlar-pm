use std::sync::Arc;

use ashlar_pm::{build_router, connect_db, run_migrations, storage::LocalFsStorage, AppState};
use axum::{
    body::Body,
    http::{header, HeaderMap, Method, Request, StatusCode},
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

    let upload_dir = std::env::temp_dir().join(format!("ashlar-export-test-{}", Uuid::new_v4()));
    let state = AppState::new(
        pool.clone(),
        "test-session-secret-with-more-than-32-bytes-entropy".to_string(),
    )
    .with_attachment_storage(Arc::new(LocalFsStorage::new(upload_dir)));

    (build_router(state), pool)
}

fn extract_cookie_pair(headers: &HeaderMap) -> Option<String> {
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

async fn send_raw(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    let req = builder.body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, headers, bytes)
}

async fn upload_text_attachment(
    app: &Router,
    uri: &str,
    cookie: &str,
    filename: &str,
    content: &str,
) -> (StatusCode, Value) {
    let boundary = "----AshlarExportBoundary7MA4YWxkTrZu0gW";
    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: text/plain\r\n\r\n{content}\r\n--{boundary}--\r\n"
    );
    let req = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::COOKIE, cookie)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let parsed = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, parsed)
}

#[tokio::test]
async fn board_and_audit_exports_neutralize_csv_formulas_and_enforce_hr_isolation() {
    let (app, _pool) = setup_app().await;
    let unique = Uuid::new_v4().simple().to_string();

    // 1. Register Tenant A Owner
    let (st_owner, owner_cookie, owner_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("exp-owner+{unique}@example.com"),
            "password": "owner-password-1",
            "display_name": "Export Owner",
            "organization_name": format!("Export Studio {unique}")
        })),
    )
    .await;
    assert_eq!(st_owner, StatusCode::CREATED);
    let owner_cookie = owner_cookie.unwrap();
    let owner_id = owner_body["user"]["id"].as_str().unwrap().to_string();

    // 2. Invite & accept Non-HR Admin and HR Member
    let (_, _, inv_admin) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({ "email": format!("exp-admin+{unique}@example.com"), "role": "admin" })),
    )
    .await;
    let (_, non_hr_admin_cookie, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": inv_admin["plaintext_token"].as_str().unwrap(),
            "display_name": "Ops Admin",
            "password": "admin-password-1"
        })),
    )
    .await;
    let non_hr_admin_cookie = non_hr_admin_cookie.unwrap();

    let (_, _, inv_hr) = send_json(
        &app,
        Method::POST,
        "/api/v1/org/invites",
        Some(&owner_cookie),
        Some(json!({ "email": format!("exp-hrmember+{unique}@example.com"), "role": "member" })),
    )
    .await;
    let (_, hr_member_cookie, hr_member_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/accept-invite",
        None,
        Some(json!({
            "token": inv_hr["plaintext_token"].as_str().unwrap(),
            "display_name": "HR Specialist",
            "password": "member-password-1"
        })),
    )
    .await;
    let hr_member_cookie = hr_member_cookie.unwrap();
    let hr_member_id = hr_member_body["user"]["id"].as_str().unwrap().to_string();

    // 3. Register Tenant B Owner (cross-tenant isolation check)
    let (_, tenant_b_cookie, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/register",
        None,
        Some(json!({
            "email": format!("exp-tenantb+{unique}@example.com"),
            "password": "tenant-b-password-1",
            "display_name": "Tenant B Owner"
        })),
    )
    .await;
    let tenant_b_cookie = tenant_b_cookie.unwrap();

    // 4. Create HR Team and Confidential HR Board
    let (t_st, _, hr_team) = send_json(
        &app,
        Method::POST,
        "/api/v1/teams",
        Some(&owner_cookie),
        Some(json!({
            "name": "People & Safety",
            "team_type": "department",
            "leader_user_id": owner_id
        })),
    )
    .await;
    assert_eq!(t_st, StatusCode::CREATED);
    let hr_team_id = hr_team["id"].as_str().unwrap().to_string();

    let (add_m_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/teams/{hr_team_id}/members"),
        Some(&owner_cookie),
        Some(json!({ "user_id": hr_member_id })),
    )
    .await;
    assert_eq!(add_m_st, StatusCode::CREATED);

    let (b_st, _, hr_board) = send_json(
        &app,
        Method::POST,
        "/api/v1/boards",
        Some(&owner_cookie),
        Some(json!({
            "name": "HR Confidential Cases",
            "visibility": "restricted",
            "allowed_team_ids": [hr_team_id]
        })),
    )
    .await;
    assert_eq!(b_st, StatusCode::CREATED);
    let hr_board_id = hr_board["id"].as_str().unwrap().to_string();

    // Load board state to get first column ID
    let (_, _, state_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/state"),
        Some(&owner_cookie),
        None,
    )
    .await;
    let first_col_id = state_body["columns"][0]["id"].as_str().unwrap().to_string();

    // 5. Create formula-injection card + archived card on the HR board
    let (item1_st, _, item1) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": first_col_id,
            "item_type": "task",
            "title": "=CMD|' /C calc'!A0",
            "description": "+1+1, \"formula\" test",
            "priority": "high"
        })),
    )
    .await;
    assert_eq!(item1_st, StatusCode::CREATED);
    let item1_id = item1["id"].as_str().unwrap().to_string();

    let (item2_st, _, item2) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/boards/{hr_board_id}/items"),
        Some(&owner_cookie),
        Some(json!({
            "column_id": first_col_id,
            "item_type": "task",
            "title": "Archived HR Case",
            "priority": "low"
        })),
    )
    .await;
    assert_eq!(item2_st, StatusCode::CREATED);
    let item2_id = item2["id"].as_str().unwrap().to_string();

    let (arch_st, _, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{item2_id}/archive"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(arch_st, StatusCode::OK);

    // 6. Add comment, edit it to a formula string, upload and soft-delete an attachment
    let (c_st, _, comment) = send_json(
        &app,
        Method::POST,
        &format!("/api/v1/items/{item1_id}/comments"),
        Some(&owner_cookie),
        Some(json!({ "body": "Initial HR intake note" })),
    )
    .await;
    assert_eq!(c_st, StatusCode::CREATED);
    let comment_id = comment["id"].as_str().unwrap().to_string();

    let (edit_st, _, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/comments/{comment_id}"),
        Some(&owner_cookie),
        Some(json!({
            "body": "=HYPERLINK(\"http://evil.invalid\")",
            "reason": "Updated evidence note"
        })),
    )
    .await;
    assert_eq!(edit_st, StatusCode::OK);

    let (att_st, att_body) = upload_text_attachment(
        &app,
        &format!("/api/v1/items/{item1_id}/attachments"),
        &owner_cookie,
        "=evidence.txt",
        "confidential hr statement",
    )
    .await;
    assert_eq!(att_st, StatusCode::CREATED);
    let att_id = att_body["id"].as_str().unwrap().to_string();
    let att_sha256 = att_body["sha256"].as_str().unwrap().to_string();

    let (del_att_st, _, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/v1/attachments/{att_id}"),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(del_att_st, StatusCode::NO_CONTENT);

    // 7. Confidentiality & Tenant Isolation Checks
    // Non-HR admin gets 404 on both board export and audit export
    let (admin_b_st, _, _) = send_raw(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/export?format=csv"),
        Some(&non_hr_admin_cookie),
    )
    .await;
    assert_eq!(admin_b_st, StatusCode::NOT_FOUND);

    let (admin_a_st, _, _) = send_raw(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/communication-audit/export?format=json"),
        Some(&non_hr_admin_cookie),
    )
    .await;
    assert_eq!(admin_a_st, StatusCode::NOT_FOUND);

    // Tenant B gets 404
    let (tb_st, _, _) = send_raw(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/export?format=json"),
        Some(&tenant_b_cookie),
    )
    .await;
    assert_eq!(tb_st, StatusCode::NOT_FOUND);

    // Regular HR team member CAN export board data (200), but CANNOT export compliance audit (403)
    let (hm_board_st, _, _) = send_raw(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/export?format=json"),
        Some(&hr_member_cookie),
    )
    .await;
    assert_eq!(hm_board_st, StatusCode::OK);

    let (hm_audit_st, _, _) = send_raw(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/communication-audit/export?format=csv"),
        Some(&hr_member_cookie),
    )
    .await;
    assert_eq!(hm_audit_st, StatusCode::FORBIDDEN);

    // Invalid format -> 400
    let (bad_fmt_st, _, _) = send_raw(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/export?format=xlsx"),
        Some(&owner_cookie),
    )
    .await;
    assert_eq!(bad_fmt_st, StatusCode::BAD_REQUEST);

    // 8. Owner Board CSV Export: headers, formula neutralization, archived filtering
    let (csv_st, csv_headers, csv_bytes) = send_raw(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/export?format=csv"),
        Some(&owner_cookie),
    )
    .await;
    assert_eq!(csv_st, StatusCode::OK);
    assert_eq!(
        csv_headers.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
        "nosniff"
    );
    assert_eq!(csv_headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
    assert!(csv_headers
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap()
        .contains("hr-confidential-cases-export.csv"));

    let csv_text = String::from_utf8(csv_bytes).unwrap();
    assert!(
        csv_text.contains("'=CMD|' /C calc'!A0"),
        "expected neutralized formula in board CSV: {csv_text}"
    );
    assert!(
        csv_text.contains("\"'+1+1, \"\"formula\"\" test\""),
        "expected neutralized + quoted description in board CSV: {csv_text}"
    );
    assert!(
        !csv_text.contains("Archived HR Case"),
        "archived card should be excluded when include_archived=false"
    );

    // 9. Owner Board JSON Export with include_archived=true
    let (json_st, json_headers, json_bytes) = send_raw(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/export?format=json&include_archived=true"),
        Some(&owner_cookie),
    )
    .await;
    assert_eq!(json_st, StatusCode::OK);
    assert_eq!(
        json_headers.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
        "nosniff"
    );
    let board_json: Value = serde_json::from_slice(&json_bytes).unwrap();
    assert_eq!(board_json["board"]["name"], "HR Confidential Cases");
    assert_eq!(board_json["items"].as_array().unwrap().len(), 2);

    // 10. Owner Compliance Audit CSV & JSON Export
    let (audit_csv_st, audit_csv_headers, audit_csv_bytes) = send_raw(
        &app,
        Method::GET,
        &format!("/api/v1/boards/{hr_board_id}/communication-audit/export?format=csv"),
        Some(&owner_cookie),
    )
    .await;
    assert_eq!(audit_csv_st, StatusCode::OK);
    assert_eq!(
        audit_csv_headers
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .unwrap(),
        "nosniff"
    );
    assert_eq!(
        audit_csv_headers.get(header::CACHE_CONTROL).unwrap(),
        "no-store"
    );
    let audit_csv = String::from_utf8(audit_csv_bytes).unwrap();
    assert!(
        audit_csv.contains("'=HYPERLINK(\"\"http://evil.invalid\"\")"),
        "expected formula-neutralized revision body in audit CSV: {audit_csv}"
    );
    assert!(
        audit_csv.contains(&att_sha256) && audit_csv.contains("deleted_attachment"),
        "expected soft-deleted attachment forensic row in audit CSV: {audit_csv}"
    );

    let (audit_json_st, _, audit_json_bytes) = send_raw(
        &app,
        Method::GET,
        &format!(
            "/api/v1/boards/{hr_board_id}/communication-audit/export?format=json&entity_type=item_comment"
        ),
        Some(&owner_cookie),
    )
    .await;
    assert_eq!(audit_json_st, StatusCode::OK);
    let audit_json: Value = serde_json::from_slice(&audit_json_bytes).unwrap();
    assert_eq!(audit_json["board_id"], hr_board_id);
    assert!(audit_json["revisions"].as_array().unwrap().len() >= 2);
    assert_eq!(
        audit_json["deleted_attachments"].as_array().unwrap().len(),
        1
    );
    assert_eq!(audit_json["deleted_attachments"][0]["sha256"], att_sha256);
}
