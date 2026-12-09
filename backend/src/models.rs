use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct UserSummary {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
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
pub struct Board {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub gamification_enabled: bool,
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
    pub item_type: String,
    pub title: String,
    pub description: Option<String>,
    pub priority: String,
    pub severity: Option<String>,
    pub build_version: Option<String>,
    pub story_points: Option<i32>,
    pub deal_value_cents: Option<i64>,
    pub deal_contact: Option<String>,
    pub position: i32,
    pub feedback_count: i32,
    pub created_by: Option<Uuid>,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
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
