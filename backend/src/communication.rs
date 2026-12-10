use std::collections::HashSet;

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::error::AppResult;

pub struct RevisionInsert<'a> {
    pub organization_id: Uuid,
    pub board_id: Uuid,
    pub entity_type: &'a str,
    pub entity_id: Uuid,
    pub item_id: Option<Uuid>,
    pub action: &'a str,
    pub actor_user_id: Option<Uuid>,
    pub previous_body: Option<&'a str>,
    pub new_body: Option<&'a str>,
    pub reason: Option<&'a str>,
}

/// Appends an immutable audit row to `communication_revisions` inside the caller's transaction.
pub async fn record_communication_revision_tx(
    tx: &mut Transaction<'_, Postgres>,
    entry: RevisionInsert<'_>,
) -> AppResult<()> {
    sqlx::query(
        r#"
        INSERT INTO communication_revisions (
            id, organization_id, board_id, entity_type, entity_id,
            item_id, action, actor_user_id, previous_body, new_body, reason
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(entry.organization_id)
    .bind(entry.board_id)
    .bind(entry.entity_type)
    .bind(entry.entity_id)
    .bind(entry.item_id)
    .bind(entry.action)
    .bind(entry.actor_user_id)
    .bind(entry.previous_body)
    .bind(entry.new_body)
    .bind(entry.reason)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

/// Idempotently subscribes `user_id` to watch `item_id` inside the caller's transaction.
pub async fn ensure_item_watcher_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    item_id: Uuid,
    user_id: Uuid,
) -> AppResult<()> {
    sqlx::query(
        r#"
        INSERT INTO item_watchers (item_id, organization_id, user_id)
        VALUES ($1, $2, $3)
        ON CONFLICT (item_id, user_id) DO NOTHING
        "#,
    )
    .bind(item_id)
    .bind(organization_id)
    .bind(user_id)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

/// Resolves all organization members who currently have access to `board_id`
/// according to Ashlar's confidential board privacy rules (matching `ensure_board_access`).
pub async fn load_board_accessible_user_ids_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    board_id: Uuid,
) -> AppResult<HashSet<Uuid>> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT om.user_id
        FROM organization_members om
        INNER JOIN boards b ON b.id = $2 AND b.organization_id = om.organization_id
        WHERE om.organization_id = $1
          AND (
              om.role = 'owner'
              OR b.visibility = 'org'
              OR EXISTS (
                  SELECT 1
                  FROM board_teams bt
                  INNER JOIN team_members tm
                      ON tm.team_id = bt.team_id AND tm.organization_id = bt.organization_id
                  WHERE bt.board_id = b.id
                    AND bt.organization_id = b.organization_id
                    AND tm.user_id = om.user_id
              )
              OR EXISTS (
                  SELECT 1
                  FROM board_members bm
                  WHERE bm.board_id = b.id
                    AND bm.organization_id = b.organization_id
                    AND bm.user_id = om.user_id
              )
          )
        "#,
    )
    .bind(organization_id)
    .bind(board_id)
    .fetch_all(&mut **tx)
    .await?;

    Ok(ids.into_iter().collect())
}

/// Resolves deduplicated, board-authorized recipient user IDs from explicit `mentioned_user_ids`
/// and `mentioned_team_ids`. Outsiders or users without access to `board_id` are silently skipped
/// so confidential board text can never leak via mentions.
pub async fn resolve_authorized_mention_recipients_tx(
    tx: &mut Transaction<'_, Postgres>,
    organization_id: Uuid,
    board_id: Uuid,
    mentioned_user_ids: &[Uuid],
    mentioned_team_ids: &[Uuid],
) -> AppResult<Vec<Uuid>> {
    if mentioned_user_ids.is_empty() && mentioned_team_ids.is_empty() {
        return Ok(Vec::new());
    }

    let accessible = load_board_accessible_user_ids_tx(tx, organization_id, board_id).await?;
    let mut seen = HashSet::new();
    let mut resolved = Vec::new();

    for &uid in mentioned_user_ids {
        if accessible.contains(&uid) && seen.insert(uid) {
            resolved.push(uid);
        }
    }

    if !mentioned_team_ids.is_empty() {
        let team_member_ids: Vec<Uuid> = sqlx::query_scalar(
            r#"
            SELECT DISTINCT tm.user_id
            FROM team_members tm
            INNER JOIN teams t
                ON t.id = tm.team_id AND t.organization_id = tm.organization_id
            WHERE tm.organization_id = $1
              AND tm.team_id = ANY($2)
            "#,
        )
        .bind(organization_id)
        .bind(mentioned_team_ids)
        .fetch_all(&mut **tx)
        .await?;

        for uid in team_member_ids {
            if accessible.contains(&uid) && seen.insert(uid) {
                resolved.push(uid);
            }
        }
    }

    Ok(resolved)
}

pub fn truncate_preview(body: &str, max_chars: usize) -> String {
    if body.chars().count() > max_chars {
        let take_len = max_chars.saturating_sub(3);
        let truncated: String = body.chars().take(take_len).collect();
        format!("{truncated}...")
    } else {
        body.to_string()
    }
}
