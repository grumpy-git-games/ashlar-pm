use axum::{
    extract::{Query, State},
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::{ensure_board_access, AuthUser},
    error::{AppError, AppResult},
    AppState,
};

pub const MIN_SEARCH_QUERY_CHARS: usize = 2;
pub const MAX_SEARCH_QUERY_CHARS: usize = 200;
pub const DEFAULT_SEARCH_LIMIT: i64 = 25;
pub const MAX_SEARCH_LIMIT: i64 = 50;
pub const MAX_SNIPPET_CHARS: usize = 180;

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    pub q: Option<String>,
    pub scope: Option<String>,
    pub board_id: Option<Uuid>,
    pub include_archived: Option<bool>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SearchScope {
    All,
    Items,
    Comments,
    Messages,
}

impl SearchScope {
    fn parse(raw: Option<&str>) -> AppResult<Self> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            None => Ok(Self::All),
            Some("all") => Ok(Self::All),
            Some("items") => Ok(Self::Items),
            Some("comments") => Ok(Self::Comments),
            Some("messages") => Ok(Self::Messages),
            Some(_) => Err(AppError::BadRequest(
                "scope must be one of 'all', 'items', 'comments', or 'messages'".to_string(),
            )),
        }
    }

    fn includes_items(self) -> bool {
        matches!(self, Self::All | Self::Items)
    }

    fn includes_comments(self) -> bool {
        matches!(self, Self::All | Self::Comments)
    }

    fn includes_messages(self) -> bool {
        matches!(self, Self::All | Self::Messages)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchItemHit {
    pub id: Uuid,
    pub board_id: Uuid,
    pub board_name: String,
    pub board_visibility: String,
    pub column_id: Uuid,
    pub column_name: String,
    pub is_done_column: bool,
    pub item_type: String,
    pub title: String,
    pub priority: String,
    pub due_date: Option<NaiveDate>,
    pub assignee_display_name: Option<String>,
    pub archived_at: Option<DateTime<Utc>>,
    pub snippet: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchCommentHit {
    pub id: Uuid,
    pub item_id: Uuid,
    pub item_title: String,
    pub board_id: Uuid,
    pub board_name: String,
    pub author_display_name: Option<String>,
    pub snippet: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchMessageHit {
    pub id: Uuid,
    pub parent_message_id: Option<Uuid>,
    pub board_id: Uuid,
    pub board_name: String,
    pub title: Option<String>,
    pub author_display_name: Option<String>,
    pub is_pinned: bool,
    pub snippet: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResponse {
    pub query: String,
    pub items: Vec<SearchItemHit>,
    pub comments: Vec<SearchCommentHit>,
    pub messages: Vec<SearchMessageHit>,
    pub total_hits: usize,
}

#[derive(FromRow)]
struct SearchItemRow {
    id: Uuid,
    board_id: Uuid,
    board_name: String,
    board_visibility: String,
    column_id: Uuid,
    column_name: String,
    is_done_column: bool,
    item_type: String,
    title: String,
    description: Option<String>,
    deal_contact: Option<String>,
    build_version: Option<String>,
    priority: String,
    due_date: Option<NaiveDate>,
    assignee_display_name: Option<String>,
    archived_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct SearchCommentRow {
    id: Uuid,
    item_id: Uuid,
    item_title: String,
    board_id: Uuid,
    board_name: String,
    author_display_name: Option<String>,
    body: String,
    created_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct SearchMessageRow {
    id: Uuid,
    parent_message_id: Option<Uuid>,
    board_id: Uuid,
    board_name: String,
    title: Option<String>,
    author_display_name: Option<String>,
    is_pinned: bool,
    body: String,
    created_at: DateTime<Utc>,
}

/// Escapes SQL `LIKE`/`ILIKE` wildcard characters (`\`, `%`, `_`) using `\` as the escape char.
pub fn escape_like_literal(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Builds a safe `%...%` substring `ILIKE` pattern with wildcards escaped for `ESCAPE '\'`.
pub fn build_ilike_contains_pattern(input: &str) -> String {
    format!("%{}%", escape_like_literal(input))
}

/// Collapses runs of whitespace and truncates cleanly to at most `max_chars` Unicode scalar values,
/// centering around a case-insensitive match of `query` when possible.
pub fn build_search_snippet(text: &str, query: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }

    let normalized: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = normalized.chars().collect();
    if chars.len() <= max_chars {
        return normalized;
    }

    if max_chars <= 3 {
        return chars.into_iter().take(max_chars).collect();
    }

    // Locate first case-insensitive match of full query (or first >=2-char token) in char indices.
    let lower_chars: Vec<char> = chars.iter().flat_map(|c| c.to_lowercase()).collect();
    // Map lowercase char position back to approximate original char index safely when 1:1,
    // falling back to 0 if Unicode case folding changes length.
    let find_match_char_idx = || -> Option<usize> {
        if lower_chars.len() != chars.len() {
            return None;
        }
        let needles: Vec<Vec<char>> = std::iter::once(query.trim())
            .chain(query.split_whitespace().filter(|w| w.chars().count() >= 2))
            .map(|n| n.chars().flat_map(|c| c.to_lowercase()).collect::<Vec<_>>())
            .filter(|n| !n.is_empty())
            .collect();

        for needle in needles {
            if needle.len() > lower_chars.len() {
                continue;
            }
            if let Some(pos) = lower_chars.windows(needle.len()).position(|w| w == needle) {
                return Some(pos);
            }
        }
        None
    };

    let match_idx = find_match_char_idx().unwrap_or(0);
    let prefix_context = max_chars / 3;
    let raw_start = match_idx.saturating_sub(prefix_context);

    let has_leading_ellipsis = raw_start > 0;
    let leading_overhead = if has_leading_ellipsis { 1 } else { 0 };
    // Reserve 1 char for trailing ellipsis if we won't reach the end.
    let window_without_trailing = max_chars.saturating_sub(leading_overhead);

    if raw_start + window_without_trailing >= chars.len() {
        // Tail fits cleanly with optional leading ellipsis.
        let start = chars.len().saturating_sub(window_without_trailing);
        let mut out = String::new();
        if start > 0 {
            out.push('…');
        }
        out.extend(chars[start..].iter());
        return out;
    }

    let body_budget = max_chars.saturating_sub(leading_overhead + 1);
    let end = (raw_start + body_budget).min(chars.len());
    let mut out = String::new();
    if has_leading_ellipsis {
        out.push('…');
    }
    out.extend(chars[raw_start..end].iter());
    out.push('…');
    out
}

fn select_item_snippet(row: &SearchItemRow, query: &str) -> String {
    let q_lower = query.to_lowercase();
    let desc = row.description.as_deref().map(str::trim).unwrap_or("");
    let contact = row.deal_contact.as_deref().map(str::trim).unwrap_or("");
    let build = row.build_version.as_deref().map(str::trim).unwrap_or("");

    let primary = if !desc.is_empty() && desc.to_lowercase().contains(&q_lower) {
        desc
    } else if !contact.is_empty() && contact.to_lowercase().contains(&q_lower) {
        contact
    } else if !build.is_empty() && build.to_lowercase().contains(&q_lower) {
        build
    } else if !desc.is_empty() {
        desc
    } else if !contact.is_empty() {
        contact
    } else if !build.is_empty() {
        build
    } else {
        row.title.as_str()
    };

    build_search_snippet(primary, query, MAX_SNIPPET_CHARS)
}

pub async fn global_search(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> AppResult<Json<SearchResponse>> {
    let trimmed_q = query.q.as_deref().map(str::trim).unwrap_or("");
    let q_len = trimmed_q.chars().count();
    if !(MIN_SEARCH_QUERY_CHARS..=MAX_SEARCH_QUERY_CHARS).contains(&q_len) {
        return Err(AppError::BadRequest(format!(
            "q must be between {MIN_SEARCH_QUERY_CHARS} and {MAX_SEARCH_QUERY_CHARS} characters"
        )));
    }

    let scope = SearchScope::parse(query.scope.as_deref())?;
    let include_archived = query.include_archived.unwrap_or(false);
    let limit = query
        .limit
        .unwrap_or(DEFAULT_SEARCH_LIMIT)
        .clamp(1, MAX_SEARCH_LIMIT);

    if let Some(board_id) = query.board_id {
        ensure_board_access(&state.db, &auth, board_id).await?;
    }

    let like_pattern = build_ilike_contains_pattern(trimmed_q);
    let is_owner = auth.is_org_owner();

    let items = if scope.includes_items() {
        let rows = sqlx::query_as::<_, SearchItemRow>(
            r#"
            SELECT
                i.id,
                i.board_id,
                b.name AS board_name,
                b.visibility AS board_visibility,
                i.column_id,
                c.name AS column_name,
                c.is_done_column,
                i.item_type,
                i.title,
                i.description,
                i.deal_contact,
                i.build_version,
                i.priority,
                i.due_date,
                u.display_name AS assignee_display_name,
                i.archived_at,
                i.updated_at
            FROM items i
            INNER JOIN boards b
                ON b.id = i.board_id AND b.organization_id = i.organization_id
            INNER JOIN columns c
                ON c.id = i.column_id AND c.organization_id = i.organization_id
            LEFT JOIN users u
                ON u.id = i.assignee_user_id
            WHERE i.organization_id = $1
              AND ($2::UUID IS NULL OR i.board_id = $2)
              AND ($3::BOOL = true OR i.archived_at IS NULL)
              AND (
                  $4::BOOL = true
                  OR b.visibility = 'org'
                  OR EXISTS (
                      SELECT 1
                      FROM board_teams bt
                      INNER JOIN team_members tm
                          ON tm.team_id = bt.team_id AND tm.organization_id = bt.organization_id
                      WHERE bt.board_id = b.id
                        AND bt.organization_id = b.organization_id
                        AND tm.user_id = $5
                  )
                  OR EXISTS (
                      SELECT 1
                      FROM board_members bmem
                      WHERE bmem.board_id = b.id
                        AND bmem.organization_id = b.organization_id
                        AND bmem.user_id = $5
                  )
              )
              AND (
                  to_tsvector(
                      'english',
                      coalesce(i.title, '')
                          || ' '
                          || coalesce(i.description, '')
                          || ' '
                          || coalesce(i.deal_contact, '')
                          || ' '
                          || coalesce(i.build_version, '')
                  ) @@ websearch_to_tsquery('english', $6)
                  OR i.title ILIKE $7 ESCAPE '\'
                  OR coalesce(i.description, '') ILIKE $7 ESCAPE '\'
                  OR coalesce(i.deal_contact, '') ILIKE $7 ESCAPE '\'
                  OR coalesce(i.build_version, '') ILIKE $7 ESCAPE '\'
              )
            ORDER BY
                ts_rank(
                    to_tsvector(
                        'english',
                        coalesce(i.title, '')
                            || ' '
                            || coalesce(i.description, '')
                            || ' '
                            || coalesce(i.deal_contact, '')
                            || ' '
                            || coalesce(i.build_version, '')
                    ),
                    websearch_to_tsquery('english', $6)
                ) DESC,
                i.updated_at DESC
            LIMIT $8
            "#,
        )
        .bind(auth.organization_id)
        .bind(query.board_id)
        .bind(include_archived)
        .bind(is_owner)
        .bind(auth.user_id)
        .bind(trimmed_q)
        .bind(&like_pattern)
        .bind(limit)
        .fetch_all(&state.db)
        .await?;

        rows.into_iter()
            .map(|row| {
                let snippet = select_item_snippet(&row, trimmed_q);
                SearchItemHit {
                    id: row.id,
                    board_id: row.board_id,
                    board_name: row.board_name,
                    board_visibility: row.board_visibility,
                    column_id: row.column_id,
                    column_name: row.column_name,
                    is_done_column: row.is_done_column,
                    item_type: row.item_type,
                    title: row.title,
                    priority: row.priority,
                    due_date: row.due_date,
                    assignee_display_name: row.assignee_display_name,
                    archived_at: row.archived_at,
                    snippet,
                    updated_at: row.updated_at,
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    let comments = if scope.includes_comments() {
        let rows = sqlx::query_as::<_, SearchCommentRow>(
            r#"
            SELECT
                ic.id,
                ic.item_id,
                i.title AS item_title,
                i.board_id,
                b.name AS board_name,
                u.display_name AS author_display_name,
                ic.body,
                ic.created_at
            FROM item_comments ic
            INNER JOIN items i
                ON i.id = ic.item_id AND i.organization_id = ic.organization_id
            INNER JOIN boards b
                ON b.id = i.board_id AND b.organization_id = i.organization_id
            LEFT JOIN users u
                ON u.id = ic.author_id
            WHERE ic.organization_id = $1
              AND ic.deleted_at IS NULL
              AND ($2::UUID IS NULL OR i.board_id = $2)
              AND ($3::BOOL = true OR i.archived_at IS NULL)
              AND (
                  $4::BOOL = true
                  OR b.visibility = 'org'
                  OR EXISTS (
                      SELECT 1
                      FROM board_teams bt
                      INNER JOIN team_members tm
                          ON tm.team_id = bt.team_id AND tm.organization_id = bt.organization_id
                      WHERE bt.board_id = b.id
                        AND bt.organization_id = b.organization_id
                        AND tm.user_id = $5
                  )
                  OR EXISTS (
                      SELECT 1
                      FROM board_members bmem
                      WHERE bmem.board_id = b.id
                        AND bmem.organization_id = b.organization_id
                        AND bmem.user_id = $5
                  )
              )
              AND (
                  to_tsvector('english', coalesce(ic.body, ''))
                      @@ websearch_to_tsquery('english', $6)
                  OR ic.body ILIKE $7 ESCAPE '\'
              )
            ORDER BY
                ts_rank(
                    to_tsvector('english', coalesce(ic.body, '')),
                    websearch_to_tsquery('english', $6)
                ) DESC,
                ic.created_at DESC
            LIMIT $8
            "#,
        )
        .bind(auth.organization_id)
        .bind(query.board_id)
        .bind(include_archived)
        .bind(is_owner)
        .bind(auth.user_id)
        .bind(trimmed_q)
        .bind(&like_pattern)
        .bind(limit)
        .fetch_all(&state.db)
        .await?;

        rows.into_iter()
            .map(|row| {
                let snippet = build_search_snippet(&row.body, trimmed_q, MAX_SNIPPET_CHARS);
                SearchCommentHit {
                    id: row.id,
                    item_id: row.item_id,
                    item_title: row.item_title,
                    board_id: row.board_id,
                    board_name: row.board_name,
                    author_display_name: row.author_display_name,
                    snippet,
                    created_at: row.created_at,
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    let messages = if scope.includes_messages() {
        let rows = sqlx::query_as::<_, SearchMessageRow>(
            r#"
            SELECT
                m.id,
                m.parent_message_id,
                m.board_id,
                b.name AS board_name,
                m.title,
                u.display_name AS author_display_name,
                m.is_pinned,
                m.body,
                m.created_at
            FROM board_messages m
            INNER JOIN boards b
                ON b.id = m.board_id AND b.organization_id = m.organization_id
            LEFT JOIN users u
                ON u.id = m.author_id
            WHERE m.organization_id = $1
              AND m.deleted_at IS NULL
              AND ($2::UUID IS NULL OR m.board_id = $2)
              AND (
                  $3::BOOL = true
                  OR b.visibility = 'org'
                  OR EXISTS (
                      SELECT 1
                      FROM board_teams bt
                      INNER JOIN team_members tm
                          ON tm.team_id = bt.team_id AND tm.organization_id = bt.organization_id
                      WHERE bt.board_id = b.id
                        AND bt.organization_id = b.organization_id
                        AND tm.user_id = $4
                  )
                  OR EXISTS (
                      SELECT 1
                      FROM board_members bmem
                      WHERE bmem.board_id = b.id
                        AND bmem.organization_id = b.organization_id
                        AND bmem.user_id = $4
                  )
              )
              AND (
                  to_tsvector('english', coalesce(m.title, '') || ' ' || coalesce(m.body, ''))
                      @@ websearch_to_tsquery('english', $5)
                  OR coalesce(m.title, '') ILIKE $6 ESCAPE '\'
                  OR m.body ILIKE $6 ESCAPE '\'
              )
            ORDER BY
                ts_rank(
                    to_tsvector('english', coalesce(m.title, '') || ' ' || coalesce(m.body, '')),
                    websearch_to_tsquery('english', $5)
                ) DESC,
                m.created_at DESC
            LIMIT $7
            "#,
        )
        .bind(auth.organization_id)
        .bind(query.board_id)
        .bind(is_owner)
        .bind(auth.user_id)
        .bind(trimmed_q)
        .bind(&like_pattern)
        .bind(limit)
        .fetch_all(&state.db)
        .await?;

        rows.into_iter()
            .map(|row| {
                let snippet = build_search_snippet(&row.body, trimmed_q, MAX_SNIPPET_CHARS);
                SearchMessageHit {
                    id: row.id,
                    parent_message_id: row.parent_message_id,
                    board_id: row.board_id,
                    board_name: row.board_name,
                    title: row.title,
                    author_display_name: row.author_display_name,
                    is_pinned: row.is_pinned,
                    snippet,
                    created_at: row.created_at,
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    let total_hits = items.len() + comments.len() + messages.len();

    Ok(Json(SearchResponse {
        query: trimmed_q.to_string(),
        items,
        comments,
        messages,
        total_hits,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_like_literal_escapes_wildcards_and_backslash() {
        assert_eq!(escape_like_literal("plain-text"), "plain-text");
        assert_eq!(
            escape_like_literal("100%_done\\now"),
            "100\\%\\_done\\\\now"
        );
        assert_eq!(build_ilike_contains_pattern("v0.9_1%"), "%v0.9\\_1\\%%");
    }

    #[test]
    fn build_search_snippet_collapses_whitespace_and_truncates_utf8_safely() {
        assert_eq!(
            build_search_snippet("  hello\n\tworld   again  ", "world", 180),
            "hello world again"
        );

        let long_text = format!(
            "{} shader optimization {}",
            "a ".repeat(120),
            "b ".repeat(120)
        );
        let snippet = build_search_snippet(&long_text, "shader", 180);
        assert!(snippet.chars().count() <= 180);
        assert!(snippet.contains("shader"));
        assert!(snippet.starts_with('…'));
        assert!(snippet.ends_with('…'));

        // Multibyte UTF-8 characters must not panic or exceed max_chars
        let emoji_text = "🔥".repeat(250);
        let emoji_snippet = build_search_snippet(&emoji_text, "missing", 180);
        assert_eq!(emoji_snippet.chars().count(), 180);
        assert!(emoji_snippet.ends_with('…'));
    }
}
