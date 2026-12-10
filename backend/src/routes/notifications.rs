use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    error::{AppError, AppResult},
    models::{NotificationPreference, NotificationRecord},
    notifications::VALID_NOTIFICATION_EVENT_TYPES,
    AppState,
};

#[derive(Deserialize)]
pub struct ListNotificationsQuery {
    pub unread_only: Option<bool>,
}

#[derive(Serialize)]
pub struct ListNotificationsResponse {
    pub notifications: Vec<NotificationRecord>,
    pub unread_count: i64,
}

#[derive(Serialize)]
pub struct ReadAllResponse {
    pub updated: u64,
}

#[derive(Deserialize)]
pub struct PreferencePatchItem {
    pub event_type: String,
    pub in_app_enabled: Option<bool>,
    pub email_enabled: Option<bool>,
    pub chat_enabled: Option<bool>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum UpdatePreferencesRequest {
    Batch {
        preferences: Vec<PreferencePatchItem>,
    },
    Single(PreferencePatchItem),
}

pub async fn list_notifications(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(query): Query<ListNotificationsQuery>,
) -> AppResult<Json<ListNotificationsResponse>> {
    let unread_only = query.unread_only.unwrap_or(false);

    let notifications = if unread_only {
        sqlx::query_as::<_, NotificationRecord>(
            r#"
            SELECT
                id, organization_id, user_id, event_type, item_id, team_id,
                title, body, payload, read_at, created_at
            FROM notifications
            WHERE organization_id = $1 AND user_id = $2 AND read_at IS NULL
            ORDER BY created_at DESC
            LIMIT 100
            "#,
        )
        .bind(auth.organization_id)
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await?
    } else {
        sqlx::query_as::<_, NotificationRecord>(
            r#"
            SELECT
                id, organization_id, user_id, event_type, item_id, team_id,
                title, body, payload, read_at, created_at
            FROM notifications
            WHERE organization_id = $1 AND user_id = $2
            ORDER BY created_at DESC
            LIMIT 100
            "#,
        )
        .bind(auth.organization_id)
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await?
    };

    let unread_count: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM notifications
        WHERE organization_id = $1 AND user_id = $2 AND read_at IS NULL
        "#,
    )
    .bind(auth.organization_id)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(ListNotificationsResponse {
        notifications,
        unread_count,
    }))
}

pub async fn mark_notification_read(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(notification_id): Path<Uuid>,
) -> AppResult<Json<NotificationRecord>> {
    let updated = sqlx::query_as::<_, NotificationRecord>(
        r#"
        UPDATE notifications
        SET read_at = COALESCE(read_at, now())
        WHERE id = $1 AND organization_id = $2 AND user_id = $3
        RETURNING
            id, organization_id, user_id, event_type, item_id, team_id,
            title, body, payload, read_at, created_at
        "#,
    )
    .bind(notification_id)
    .bind(auth.organization_id)
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("notification not found".to_string()))?;

    Ok(Json(updated))
}

pub async fn mark_all_notifications_read(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<ReadAllResponse>> {
    let res = sqlx::query(
        r#"
        UPDATE notifications
        SET read_at = now()
        WHERE organization_id = $1 AND user_id = $2 AND read_at IS NULL
        "#,
    )
    .bind(auth.organization_id)
    .bind(auth.user_id)
    .execute(&state.db)
    .await?;

    Ok(Json(ReadAllResponse {
        updated: res.rows_affected(),
    }))
}

pub async fn get_preferences(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<NotificationPreference>>> {
    let rows = sqlx::query_as::<_, NotificationPreference>(
        r#"
        SELECT
            organization_id, user_id, event_type,
            in_app_enabled, email_enabled, chat_enabled, updated_at
        FROM notification_preferences
        WHERE organization_id = $1 AND user_id = $2
        "#,
    )
    .bind(auth.organization_id)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await?;

    let mut by_type: HashMap<String, NotificationPreference> = rows
        .into_iter()
        .map(|r| (r.event_type.clone(), r))
        .collect();

    let now = Utc::now();
    let complete = VALID_NOTIFICATION_EVENT_TYPES
        .iter()
        .map(|&ev_type| {
            by_type
                .remove(ev_type)
                .unwrap_or_else(|| NotificationPreference {
                    organization_id: auth.organization_id,
                    user_id: auth.user_id,
                    event_type: ev_type.to_string(),
                    in_app_enabled: true,
                    email_enabled: false,
                    chat_enabled: false,
                    updated_at: now,
                })
        })
        .collect();

    Ok(Json(complete))
}

pub async fn update_preferences(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<UpdatePreferencesRequest>,
) -> AppResult<Json<Vec<NotificationPreference>>> {
    let patches = match payload {
        UpdatePreferencesRequest::Batch { preferences } => preferences,
        UpdatePreferencesRequest::Single(item) => vec![item],
    };

    if patches.is_empty() {
        return Err(AppError::BadRequest(
            "at least one notification preference update is required".to_string(),
        ));
    }

    for patch in &patches {
        if !VALID_NOTIFICATION_EVENT_TYPES.contains(&patch.event_type.as_str()) {
            return Err(AppError::BadRequest(format!(
                "invalid event_type '{}': must be one of {}",
                patch.event_type,
                VALID_NOTIFICATION_EVENT_TYPES.join(", ")
            )));
        }
    }

    let mut tx = state.db.begin().await?;

    for patch in patches {
        let existing = sqlx::query_as::<_, NotificationPreference>(
            r#"
            SELECT
                organization_id, user_id, event_type,
                in_app_enabled, email_enabled, chat_enabled, updated_at
            FROM notification_preferences
            WHERE organization_id = $1 AND user_id = $2 AND event_type = $3
            FOR UPDATE
            "#,
        )
        .bind(auth.organization_id)
        .bind(auth.user_id)
        .bind(&patch.event_type)
        .fetch_optional(&mut *tx)
        .await?;

        let in_app = patch
            .in_app_enabled
            .unwrap_or_else(|| existing.as_ref().map(|e| e.in_app_enabled).unwrap_or(true));
        let email = patch
            .email_enabled
            .unwrap_or_else(|| existing.as_ref().map(|e| e.email_enabled).unwrap_or(false));
        let chat = patch
            .chat_enabled
            .unwrap_or_else(|| existing.as_ref().map(|e| e.chat_enabled).unwrap_or(false));

        sqlx::query(
            r#"
            INSERT INTO notification_preferences (
                organization_id, user_id, event_type,
                in_app_enabled, email_enabled, chat_enabled, updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, now())
            ON CONFLICT (organization_id, user_id, event_type)
            DO UPDATE SET
                in_app_enabled = EXCLUDED.in_app_enabled,
                email_enabled = EXCLUDED.email_enabled,
                chat_enabled = EXCLUDED.chat_enabled,
                updated_at = now()
            "#,
        )
        .bind(auth.organization_id)
        .bind(auth.user_id)
        .bind(&patch.event_type)
        .bind(in_app)
        .bind(email)
        .bind(chat)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    get_preferences(auth, State(state)).await
}
