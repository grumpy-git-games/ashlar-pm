use ashlar_pm::{build_router, connect_db, run_migrations, AppState};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use tower::ServiceExt;

#[tokio::test]
async fn health_endpoint_returns_ok_with_postgres() {
    let database_url = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ashlar:ashlar_local_dev@localhost:5432/ashlar_pm_test".to_string()
    });

    let pool = connect_db(&database_url)
        .await
        .expect("connect to test postgres");
    run_migrations(&pool).await.expect("run migrations");

    let app = build_router(AppState {
        db: pool,
        session_secret: "0123456789abcdef0123456789abcdef".to_string(),
    });

    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["status"], "ok");
    assert_eq!(json["database"], "ok");
}
