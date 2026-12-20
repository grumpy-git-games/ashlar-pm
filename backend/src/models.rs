use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

use crate::error::{AppError, AppResult};

pub const VALID_ACCENT_COLORS: &[&str] = &[
    "slate", "sky", "rose", "emerald", "amber", "brass", "indigo", "violet", "orange",
];

pub fn validate_accent_color(color: &str) -> AppResult<&str> {
    if VALID_ACCENT_COLORS.contains(&color) {
        Ok(color)
    } else {
        Err(AppError::BadRequest(format!(
            "invalid color: must be one of {}",
            VALID_ACCENT_COLORS.join(", ")
        )))
    }
}

pub fn validate_optional_accent_color(color: Option<&str>) -> AppResult<Option<String>> {
    match color.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(c) => Ok(Some(validate_accent_color(c)?.to_string())),
    }
}

pub fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct UserSummary {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub color: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct OrganizationSummary {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct BoardCategory {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub name: String,
    pub color: String,
    pub position: i32,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct OrganizationItemType {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub slug: String,
    pub label: String,
    pub color: String,
    pub icon: String,
    pub show_bug_fields: bool,
    pub show_story_points: bool,
    pub show_deal_fields: bool,
    pub show_due_date: bool,
    pub contact_field_label: Option<String>,
    pub is_system: bool,
    pub position: i32,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct BoardCustomField {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub field_key: String,
    pub label: String,
    pub field_type: String,
    pub options: Vec<String>,
    pub required: bool,
    pub show_on_card: bool,
    pub position: i32,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Board {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub gamification_enabled: bool,
    pub category_id: Option<Uuid>,
    pub visibility: String,
    pub default_item_type: Option<String>,
    pub allowed_team_ids: Vec<Uuid>,
    pub allowed_user_ids: Vec<Uuid>,
    pub allowed_item_types: Vec<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Column {
    pub id: Uuid,
    pub board_id: Uuid,
    pub organization_id: Uuid,
    pub name: String,
    pub position: i32,
    pub is_done_column: bool,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Item {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub column_id: Uuid,
    pub sprint_id: Option<Uuid>,
    pub parent_item_id: Option<Uuid>,
    pub assignee_user_id: Option<Uuid>,
    pub assignee_team_id: Option<Uuid>,
    pub item_type: String,
    pub title: String,
    pub description: Option<String>,
    pub priority: String,
    pub severity: Option<String>,
    pub build_version: Option<String>,
    pub story_points: Option<i32>,
    pub deal_value_cents: Option<i64>,
    pub deal_contact: Option<String>,
    pub due_date: Option<NaiveDate>,
    pub color: Option<String>,
    pub custom_fields: Value,
    pub position: i32,
    pub feedback_count: i32,
    pub created_by: Option<Uuid>,
    pub completed_at: Option<DateTime<Utc>>,
    pub archived_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[sqlx(default)]
    pub subtask_total: i64,
    #[sqlx(default)]
    pub subtask_done: i64,
    #[sqlx(default)]
    pub open_blocker_count: i64,
    #[sqlx(default)]
    pub blocking_count: i64,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Sprint {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub name: String,
    pub goal: Option<String>,
    pub status: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct SprintDailySnapshot {
    pub sprint_id: Uuid,
    pub organization_id: Uuid,
    pub snapshot_date: NaiveDate,
    pub total_points: i32,
    pub remaining_points: i32,
    pub total_items: i32,
    pub remaining_items: i32,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct BoardIntakeToken {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub label: String,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct OrganizationMembership {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    pub role: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct OrgMember {
    pub user_id: Uuid,
    pub email: String,
    pub display_name: String,
    pub role: String,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct OrganizationInvite {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub email: String,
    pub role: String,
    pub invited_by: Option<Uuid>,
    pub expires_at: DateTime<Utc>,
    pub accepted_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct OrganizationEvent {
    pub seq: i64,
    pub id: Uuid,
    pub organization_id: Uuid,
    pub event_type: String,
    pub actor_user_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    pub team_id: Option<Uuid>,
    pub payload: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Team {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub team_type: String,
    pub parent_team_id: Option<Uuid>,
    pub leader_user_id: Option<Uuid>,
    pub color: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct NotificationRecord {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub user_id: Uuid,
    pub event_type: String,
    pub item_id: Option<Uuid>,
    pub team_id: Option<Uuid>,
    pub title: String,
    pub body: Option<String>,
    pub payload: Value,
    pub read_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct NotificationPreference {
    pub organization_id: Uuid,
    pub user_id: Uuid,
    pub event_type: String,
    pub in_app_enabled: bool,
    pub email_enabled: bool,
    pub chat_enabled: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct ItemComment {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub item_id: Uuid,
    pub author_id: Option<Uuid>,
    pub author_display_name: Option<String>,
    pub author_email: Option<String>,
    pub body: String,
    pub edited_at: Option<DateTime<Utc>>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by: Option<Uuid>,
    pub is_deleted: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct ItemWatcher {
    pub user_id: Uuid,
    pub display_name: String,
    pub email: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct CommunicationRevision {
    pub seq: i64,
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub entity_type: String,
    pub entity_id: Uuid,
    pub item_id: Option<Uuid>,
    pub action: String,
    pub actor_user_id: Option<Uuid>,
    pub actor_display_name: Option<String>,
    pub actor_email: Option<String>,
    pub previous_body: Option<String>,
    pub new_body: Option<String>,
    pub reason: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct AttachmentRecord {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub item_id: Option<Uuid>,
    pub board_message_id: Option<Uuid>,
    pub uploaded_by: Option<Uuid>,
    pub uploaded_by_display_name: Option<String>,
    pub original_filename: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct BoardMessageRow {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub parent_message_id: Option<Uuid>,
    pub author_id: Option<Uuid>,
    pub author_display_name: Option<String>,
    pub author_email: Option<String>,
    pub title: Option<String>,
    pub body: String,
    pub is_pinned: bool,
    pub promoted_item_id: Option<Uuid>,
    pub edited_at: Option<DateTime<Utc>>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by: Option<Uuid>,
    pub is_deleted: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BoardMessageWithAttachments {
    #[serde(flatten)]
    pub message: BoardMessageRow,
    pub attachments: Vec<AttachmentRecord>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BoardMessageThread {
    #[serde(flatten)]
    pub message: BoardMessageRow,
    pub attachments: Vec<AttachmentRecord>,
    pub replies: Vec<BoardMessageWithAttachments>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct OutboundChannel {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Option<Uuid>,
    pub name: String,
    pub provider: String,
    pub target_url_masked: String,
    pub has_signing_secret: bool,
    pub event_types: Vec<String>,
    pub is_enabled: bool,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct OutboundDelivery {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Option<Uuid>,
    pub channel_id: Option<Uuid>,
    pub delivery_kind: String,
    pub event_type: String,
    pub recipient_summary: String,
    pub status: String,
    pub attempt_count: i32,
    pub max_attempts: i32,
    pub next_attempt_at: DateTime<Utc>,
    pub last_http_status: Option<i32>,
    pub last_error: Option<String>,
    pub delivered_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct FeedbackEntry {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub linked_item_id: Option<Uuid>,
    pub status: String,
    pub source: String,
    pub reporter_label: Option<String>,
    pub summary: String,
    pub details: Option<String>,
    pub created_at: DateTime<Utc>,
}
