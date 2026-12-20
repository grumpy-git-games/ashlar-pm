use std::{future::Future, pin::Pin};

use serde_json::{json, Value};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{
    communication::{ensure_item_watcher_tx, load_board_accessible_user_ids_tx},
    error::AppResult,
    events::emit_org_event_tx,
    outbound::{build_action_url, enqueue_smtp_email_tx, EmailMessage},
};

pub const VALID_NOTIFICATION_EVENT_TYPES: &[&str] = &[
    "team.task_unassigned",
    "item.assigned",
    "team.leader_assigned",
    "item.comment_added",
    "item.mentioned",
    "board.message_posted",
];

#[derive(Debug, Clone)]
pub struct NotificationEvent {
    pub organization_id: Uuid,
    pub recipient_user_id: Uuid,
    pub event_type: String,
    pub item_id: Option<Uuid>,
    pub team_id: Option<Uuid>,
    pub title: String,
    pub body: Option<String>,
    pub payload: Value,
    pub dedupe_unread_by_item_team: bool,
}

pub type SinkFuture<'a> = Pin<Box<dyn Future<Output = AppResult<bool>> + Send + 'a>>;

/// Channel-agnostic notification dispatcher boundary.
/// In Milestone 3, `InAppDbSink` persists in-app notifications respecting user preferences.
/// Milestone 4 `SmtpSink`, `DiscordWebhookSink`, and `SlackWebhookSink` plug in cleanly
/// without modifying route handlers.
pub trait NotificationSink: Send + Sync {
    fn dispatch_in_tx<'a>(
        &'a self,
        tx: &'a mut Transaction<'_, Postgres>,
        event: &'a NotificationEvent,
    ) -> SinkFuture<'a>;
}

#[derive(Debug, Clone)]
struct SmtpOutboxContext {
    session_secret: String,
    public_base_url: String,
}

#[derive(Debug, Default, Clone)]
pub struct InAppDbSink {
    smtp_outbox: Option<SmtpOutboxContext>,
}

impl InAppDbSink {
    pub fn with_smtp_outbox(session_secret: String, public_base_url: String) -> Self {
        Self {
            smtp_outbox: Some(SmtpOutboxContext {
                session_secret,
                public_base_url,
            }),
        }
    }
}

impl NotificationSink for InAppDbSink {
    fn dispatch_in_tx<'a>(
        &'a self,
        tx: &'a mut Transaction<'_, Postgres>,
        event: &'a NotificationEvent,
    ) -> SinkFuture<'a> {
        Box::pin(async move {
            let prefs: Option<(bool, bool)> = sqlx::query_as(
                r#"
                SELECT in_app_enabled, email_enabled
                FROM notification_preferences
                WHERE organization_id = $1 AND user_id = $2 AND event_type = $3
                "#,
            )
            .bind(event.organization_id)
            .bind(event.recipient_user_id)
            .bind(&event.event_type)
            .fetch_optional(&mut **tx)
            .await?;

            // Defaults to in_app=true, email=false when user has not explicitly saved preferences.
            let (in_app_enabled, email_enabled) = prefs.unwrap_or((true, false));

            let mut inserted_in_app = false;
            let mut skip_dedupe = false;

            if event.dedupe_unread_by_item_team && (in_app_enabled || email_enabled) {
                if let (Some(item_id), Some(team_id)) = (event.item_id, event.team_id) {
                    let already_unread: bool = sqlx::query_scalar(
                        r#"
                        SELECT EXISTS(
                            SELECT 1
                            FROM notifications
                            WHERE organization_id = $1
                              AND user_id = $2
                              AND event_type = $3
                              AND item_id = $4
                              AND team_id = $5
                              AND read_at IS NULL
                        )
                        "#,
                    )
                    .bind(event.organization_id)
                    .bind(event.recipient_user_id)
                    .bind(&event.event_type)
                    .bind(item_id)
                    .bind(team_id)
                    .fetch_one(&mut **tx)
                    .await?;

                    if already_unread {
                        skip_dedupe = true;
                    }
                }
            }

            if in_app_enabled && !skip_dedupe {
                sqlx::query(
                    r#"
                    INSERT INTO notifications (
                        id, organization_id, user_id, event_type,
                        item_id, team_id, title, body, payload
                    )
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
                    "#,
                )
                .bind(Uuid::new_v4())
                .bind(event.organization_id)
                .bind(event.recipient_user_id)
                .bind(&event.event_type)
                .bind(event.item_id)
                .bind(event.team_id)
                .bind(&event.title)
                .bind(&event.body)
                .bind(&event.payload)
                .execute(&mut **tx)
                .await?;
                inserted_in_app = true;
            }

            // Enqueue optional SMTP email in the same SQL transaction when enabled by user prefs
            // and SMTP is configured on the server (respecting unread dedupe).
            if email_enabled && !skip_dedupe {
                if let Some(ref smtp_ctx) = self.smtp_outbox {
                    let recipient_email: Option<String> =
                        sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
                            .bind(event.recipient_user_id)
                            .fetch_optional(&mut **tx)
                            .await?;

                    if let Some(to_email) = recipient_email {
                        let board_id = event
                            .payload
                            .get("board_id")
                            .and_then(|v| v.as_str())
                            .and_then(|s| Uuid::parse_str(s).ok());
                        let action_url =
                            build_action_url(&smtp_ctx.public_base_url, &event.payload);
                        let body_text = match event.body.as_deref() {
                            Some(b) if !b.is_empty() => {
                                format!("{b}\n\nOpen in Ashlar: {action_url}\n")
                            }
                            _ => format!("{}\n\nOpen in Ashlar: {action_url}\n", event.title),
                        };
                        let email_msg = EmailMessage {
                            to: to_email,
                            subject: format!("[Ashlar] {}", event.title),
                            text_body: body_text,
                        };
                        enqueue_smtp_email_tx(
                            tx,
                            &smtp_ctx.session_secret,
                            event.organization_id,
                            board_id,
                            &event.event_type,
                            &email_msg,
                        )
                        .await?;
                    }
                }
            }

            Ok(inserted_in_app)
        })
    }
}

pub async fn mark_team_unassigned_notifications_read_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    item_id: Uuid,
    team_id: Uuid,
) -> AppResult<()> {
    sqlx::query(
        r#"
        UPDATE notifications
        SET read_at = now()
        WHERE organization_id = $1
          AND event_type = 'team.task_unassigned'
          AND item_id = $2
          AND team_id = $3
          AND read_at IS NULL
        "#,
    )
    .bind(organization_id)
    .bind(item_id)
    .bind(team_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub struct AssignmentTransition<'a> {
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub item_id: Uuid,
    pub item_title: &'a str,
    pub actor_user_id: Uuid,
    pub actor_display_name: &'a str,
    pub prev_team_id: Option<Uuid>,
    pub prev_user_id: Option<Uuid>,
    pub next_team_id: Option<Uuid>,
    pub next_user_id: Option<Uuid>,
    pub outbound_public_base_url: Option<&'a str>,
}

/// Applies deterministic event emission and calm notification delivery for item assignment
/// transitions inside the caller's SQL transaction.
pub async fn handle_assignment_transition_tx(
    tx: &mut Transaction<'_, Postgres>,
    sink: &dyn NotificationSink,
    tr: AssignmentTransition<'_>,
) -> AppResult<()> {
    let action_path = format!("/?board={}&item={}", tr.board_id, tr.item_id);

    // 1. Clear stale unread `team.task_unassigned` notifications if an individual was assigned
    // or the item moved away from its previous team.
    if let Some(prev_team_id) = tr.prev_team_id {
        if tr.next_user_id.is_some() || tr.next_team_id != Some(prev_team_id) {
            mark_team_unassigned_notifications_read_tx(
                tx,
                tr.organization_id,
                tr.item_id,
                prev_team_id,
            )
            .await?;
        }
    }
    if let (Some(next_team_id), Some(_)) = (tr.next_team_id, tr.next_user_id) {
        mark_team_unassigned_notifications_read_tx(
            tx,
            tr.organization_id,
            tr.item_id,
            next_team_id,
        )
        .await?;
    }

    // 2. If item entered unassigned-team state, emit `team.task_unassigned` event and notify team leader.
    let was_same_unassigned_team = tr.prev_team_id == tr.next_team_id && tr.prev_user_id.is_none();
    if let Some(team_id) = tr.next_team_id {
        if tr.next_user_id.is_none() && !was_same_unassigned_team {
            let team_info: Option<(String, Option<Uuid>)> = sqlx::query_as(
                r#"
                SELECT name, leader_user_id
                FROM teams
                WHERE id = $1 AND organization_id = $2
                "#,
            )
            .bind(team_id)
            .bind(tr.organization_id)
            .fetch_optional(&mut **tx)
            .await?;

            if let Some((team_name, leader_user_id)) = team_info {
                let payload = json!({
                    "board_id": tr.board_id,
                    "team_name": team_name,
                    "item_title": tr.item_title,
                    "actor_display_name": tr.actor_display_name,
                    "action_path": action_path,
                });

                emit_org_event_tx(
                    tx,
                    tr.organization_id,
                    "team.task_unassigned",
                    Some(tr.actor_user_id),
                    Some(tr.item_id),
                    Some(team_id),
                    payload.clone(),
                    tr.outbound_public_base_url,
                )
                .await?;

                if let Some(leader_id) = leader_user_id {
                    // Confidential HR board safety: only notify the team leader if they actually
                    // have access to this board (prevents leaking restricted card titles).
                    let accessible =
                        load_board_accessible_user_ids_tx(tx, tr.organization_id, tr.board_id)
                            .await?;
                    if accessible.contains(&leader_id) {
                        let event = NotificationEvent {
                            organization_id: tr.organization_id,
                            recipient_user_id: leader_id,
                            event_type: "team.task_unassigned".to_string(),
                            item_id: Some(tr.item_id),
                            team_id: Some(team_id),
                            title: format!("Unassigned task in {team_name}"),
                            body: Some(format!(
                                "\"{}\" needs an assignee in {team_name}.",
                                tr.item_title
                            )),
                            payload,
                            dedupe_unread_by_item_team: true,
                        };
                        sink.dispatch_in_tx(tx, &event).await?;
                    }
                }
            }
        }
    }

    // 3. If an individual assignee was newly set or changed, auto-subscribe them as a watcher,
    // emit `item.assigned`, and notify them when assigned by another user.
    if let Some(assignee_id) = tr.next_user_id {
        if tr.prev_user_id != Some(assignee_id) {
            ensure_item_watcher_tx(tx, tr.organization_id, tr.item_id, assignee_id).await?;
            let team_name: Option<String> = match tr.next_team_id {
                Some(team_id) => {
                    sqlx::query_scalar(
                        "SELECT name FROM teams WHERE id = $1 AND organization_id = $2",
                    )
                    .bind(team_id)
                    .bind(tr.organization_id)
                    .fetch_optional(&mut **tx)
                    .await?
                }
                None => None,
            };

            let payload = json!({
                "board_id": tr.board_id,
                "team_name": team_name,
                "item_title": tr.item_title,
                "assignee_user_id": assignee_id,
                "actor_display_name": tr.actor_display_name,
                "action_path": action_path,
            });

            emit_org_event_tx(
                tx,
                tr.organization_id,
                "item.assigned",
                Some(tr.actor_user_id),
                Some(tr.item_id),
                tr.next_team_id,
                payload.clone(),
                tr.outbound_public_base_url,
            )
            .await?;

            if assignee_id != tr.actor_user_id {
                let event = NotificationEvent {
                    organization_id: tr.organization_id,
                    recipient_user_id: assignee_id,
                    event_type: "item.assigned".to_string(),
                    item_id: Some(tr.item_id),
                    team_id: tr.next_team_id,
                    title: format!("Assigned to you: {}", tr.item_title),
                    body: Some(format!(
                        "{} assigned \"{}\" to you.",
                        tr.actor_display_name, tr.item_title
                    )),
                    payload,
                    dedupe_unread_by_item_team: false,
                };
                sink.dispatch_in_tx(tx, &event).await?;
            }
        }
    }

    Ok(())
}
