use chrono::{DateTime, Utc};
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
    pub item_type: String,
    pub title: String,
    pub description: Option<String>,
    pub priority: String,
    pub severity: Option<String>,
    pub build_version: Option<String>,
    pub position: i32,
    pub feedback_count: i32,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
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
