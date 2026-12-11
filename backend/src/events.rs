use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{error::AppResult, models::OrganizationEvent, outbound::enqueue_webhook_deliveries_tx};

pub const VALID_ORG_EVENT_TYPES: &[&str] = &[
    "org.invite_created",
    "team.task_unassigned",
    "item.assigned",
    "team.leader_assigned",
    "item.comment_added",
    "item.mentioned",
    "board.message_posted",
];

#[derive(Debug, Clone)]
pub struct InviteDeliveryPayload {
    pub invite_id: Uuid,
    pub organization_id: Uuid,
    pub organization_name: String,
    pub recipient_email: String,
    pub role: String,
    pub invite_path: String,
    pub expires_at: DateTime<Utc>,
    pub invited_by_name: String,
}

/// Thin channel-agnostic boundary for delivering organization invitations.
/// In Milestone 3 this is a local no-op; Milestone 4 SMTP/email adapters plug in here
/// without touching route handlers.
pub trait InviteDelivery: Send + Sync {
    fn deliver(&self, payload: &InviteDeliveryPayload);
}

#[derive(Debug, Default)]
pub struct NoopInviteDelivery;

impl InviteDelivery for NoopInviteDelivery {
    fn deliver(&self, payload: &InviteDeliveryPayload) {
        tracing::debug!(
            invite_id = %payload.invite_id,
            organization_id = %payload.organization_id,
            role = %payload.role,
            "invite created (NoopInviteDelivery; copyable link returned to caller)"
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn emit_org_event_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    event_type: &str,
    actor_user_id: Option<Uuid>,
    item_id: Option<Uuid>,
    team_id: Option<Uuid>,
    payload: Value,
    outbound_public_base_url: Option<&str>,
) -> AppResult<OrganizationEvent> {
    let event = sqlx::query_as::<_, OrganizationEvent>(
        r#"
        INSERT INTO organization_events (
            id, organization_id, event_type, actor_user_id, item_id, team_id, payload
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        RETURNING
            seq, id, organization_id, event_type, actor_user_id, item_id, team_id, payload, created_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(organization_id)
    .bind(event_type)
    .bind(actor_user_id)
    .bind(item_id)
    .bind(team_id)
    .bind(&payload)
    .fetch_one(&mut **tx)
    .await?;

    if let Some(public_base_url) = outbound_public_base_url {
        enqueue_webhook_deliveries_tx(tx, organization_id, event_type, &payload, public_base_url)
            .await?;
    }

    Ok(event)
}
