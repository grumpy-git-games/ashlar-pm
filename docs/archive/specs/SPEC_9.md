# SPEC_9.md — Ashlar (`ashlar-pm`) Milestone 9 Specification (Multi-View Planning, Global Search & "My Work")

## 1. Goals & Philosophy
Milestone 9 elevates Ashlar's cross-board productivity and planning ergonomics by adding **Table/List and Calendar/Due-Date board views**, **PostgreSQL full-text Global Search (`Cmd/Ctrl+K`)**, and a unified cross-board **"My Work"** dashboard — while strictly adhering to `AGENTS.md`:
- **Zero New External Services or Packages:** Uses native PostgreSQL 16 GIN full-text search (`to_tsvector` / `websearch_to_tsquery`) + safe escaped `ILIKE` prefix fallback, zero Elasticsearch/Meilisearch, and zero new npm dependencies.
- **Strict Tenant & Confidential HR Board Isolation:** Every cross-board query (`GET /api/v1/search` and `GET /api/v1/my-work`) enforces the exact same confidential-board visibility predicate as `ensure_board_access` (`visibility = 'org'`, org `owner`, `board_teams`, or `board_members`). Non-HR admins and outsiders NEVER receive search hits, snippets, counts, or "My Work" rows from restricted HR boards.
- **Soft-Deleted Redaction Integrity:** Soft-deleted comments (`item_comments.deleted_at IS NOT NULL`) and soft-deleted board notes (`board_messages.deleted_at IS NOT NULL`) are strictly excluded from global search results and snippets.

---

## 2. Database Schema Additions (`0009_milestone_9.sql`)

Pure index additions (zero breaking table changes):
1. **GIN Full-Text Search Indexes:**
   - `idx_items_search_tsv` ON `items USING GIN (to_tsvector('english', coalesce(title, '') || ' ' || coalesce(description, '') || ' ' || coalesce(deal_contact, '') || ' ' || coalesce(build_version, '')))`
   - `idx_item_comments_search_tsv` ON `item_comments USING GIN (to_tsvector('english', coalesce(body, ''))) WHERE deleted_at IS NULL`
   - `idx_board_messages_search_tsv` ON `board_messages USING GIN (to_tsvector('english', coalesce(title, '') || ' ' || coalesce(body, ''))) WHERE deleted_at IS NULL`
2. **Cross-Board "My Work" & Calendar Indexes:**
   - `idx_items_org_assignee_active` ON `items(organization_id, assignee_user_id, due_date)` WHERE `archived_at IS NULL`
   - `idx_items_org_board_due` ON `items(organization_id, board_id, due_date)` WHERE `archived_at IS NULL AND due_date IS NOT NULL`

---

## 3. REST API v1 Additions

### 3.1 Global Full-Text Search (`GET /api/v1/search`)
Query parameters:
- `q` (required string, trimmed length `2..=200` chars; returns `400 Bad Request` otherwise)
- `scope` (optional: `"all"` | `"items"` | `"comments"` | `"messages"`, default `"all"`; invalid values return `400 Bad Request`)
- `board_id` (optional `Uuid`; if supplied, verified via `ensure_board_access` — returning `404 Not Found` if missing or unauthorized!)
- `include_archived` (optional `bool`, default `false` — applies to item search)
- `limit` (optional `i64`, default `25`, clamped `1..=50`, applied per entity category)

Behavior & Invariants:
- Matches using `to_tsvector('english', ...) @@ websearch_to_tsquery('english', $q)` **OR** case-insensitive substring fallback (`ILIKE $pattern ESCAPE '\'`, escaping `\`, `%`, and `_` in user input!) so short prefixes, build numbers (`v0.9.1`), and hyphenated terms match reliably alongside full-text stems.
- Ranks results by `ts_rank(...) DESC`, tie-broken by recency (`updated_at DESC` / `created_at DESC`).
- Strictly scopes every query to `organization_id = auth.organization_id` AND accessible boards (matching `ensure_board_access` rules: org `owner` sees all org boards; non-owner `admin` and `member` see ONLY `b.visibility = 'org'`, boards via `board_teams` + `team_members`, or boards via `board_members`).
- Strictly excludes `item_comments.deleted_at IS NOT NULL` and `board_messages.deleted_at IS NOT NULL`.
- Truncates returned `snippet` strings cleanly (`<= 180` chars).

Response (`200 OK`):
```json
{
  "query": "shader",
  "items": [
    {
      "id": "...",
      "board_id": "...",
      "board_name": "Clockwork Orchard",
      "board_visibility": "org",
      "column_id": "...",
      "column_name": "In Progress",
      "is_done_column": false,
      "item_type": "bug",
      "title": "Fix Steam Deck leaf culling",
      "priority": "high",
      "due_date": "2026-12-20",
      "assignee_display_name": "Maya Lin",
      "archived_at": null,
      "snippet": "...",
      "updated_at": "..."
    }
  ],
  "comments": [
    {
      "id": "...",
      "item_id": "...",
      "item_title": "Fix Steam Deck leaf culling",
      "board_id": "...",
      "board_name": "Clockwork Orchard",
      "author_display_name": "Maya Lin",
      "snippet": "...",
      "created_at": "..."
    }
  ],
  "messages": [
    {
      "id": "...",
      "parent_message_id": null,
      "board_id": "...",
      "board_name": "Clockwork Orchard",
      "title": "Release freeze schedule",
      "author_display_name": "Elena Vance",
      "is_pinned": true,
      "snippet": "...",
      "created_at": "..."
    }
  ],
  "total_hits": 3
}
```

### 3.2 Cross-Board "My Work" Dashboard (`GET /api/v1/my-work`)
Query parameters:
- `include_done` (optional `bool`, default `false`)
- `due_days` (optional `i64`, default `14`, clamped `1..=90` — window for `due_soon_count`)

Behavior & Invariants:
- Scoped strictly to `auth.organization_id`, `auth.user_id`, active (`archived_at IS NULL`) items, and **accessible boards** (same confidential-board SQL predicate as `ensure_board_access`).
- **`assigned_to_me`**: Active items where `i.assignee_user_id = auth.user_id` (filtering `c.is_done_column = false` unless `include_done = true`), sorted by `CASE WHEN i.due_date IS NULL THEN 1 ELSE 0 END ASC, i.due_date ASC`, priority rank (`critical` > `high` > `medium` > `low`), `i.updated_at DESC` (limit 200).
- **`watching`**: Active items in `item_watchers` for `auth.user_id` **excluding** items where `i.assignee_user_id = auth.user_id` (avoiding duplicate noise), filtering `c.is_done_column = false` unless `include_done = true`, same deterministic ordering (limit 200).
- **`team_triage_count`**: Count of active, non-done, unassigned (`assignee_user_id IS NULL`) items on accessible boards whose `assignee_team_id` is a team where `auth.user_id` is leader (`teams.leader_user_id = auth.user_id`) or co-manager (`team_members.can_manage_roster = true`).
- **`summary`**:
  - `assigned_open`: count of active, non-done items assigned to `auth.user_id` on accessible boards
  - `overdue_count`: count of active, non-done assigned items with `due_date < CURRENT_DATE`
  - `due_soon_count`: count of active, non-done assigned items with `due_date >= CURRENT_DATE AND due_date <= CURRENT_DATE + due_days`
  - `watching_open`: count of active, non-done watched items (excluding own assigned) on accessible boards
  - `team_triage_count`: matching `team_triage_count`
- Each `MyWorkItem` includes resolved `board_name`, `board_visibility`, `column_id`, `column_name`, `is_done_column`, `sprint_name`, `item_type`, `title`, `priority`, `due_date`, `assignee_team_name`, `subtask_total`, `subtask_done`, `updated_at`.

---

## 4. Frontend Multi-View Planning, Global Search & "My Work"

### 4.1 Board View Switcher & URL Sync (`BoardHeader.tsx`, `App.tsx`)
- Add a calm 3-way segmented toggle in `BoardHeader`: **Kanban** | **Table** | **Calendar** (with icons & `aria-pressed` / `role="tablist"` semantics).
- Synchronize active view with URL query parameters (`?board=<id>&view=table` or `&view=calendar`; omit `&view=` when `kanban` is active; support `?view=my-work` for the cross-board My Work dashboard).
- All existing `BoardFilterBar` and `Sprint` filters apply identically to Kanban, Table, and Calendar views.

### 4.2 Table / List View (`BoardTableView.tsx`)
- Displays all items in `filteredBoardState.items` in a crisp, responsive horizontal-scrollable table matching Light & Dark slate/brass palette.
- Columns: **Title** (with type badge, subtask `done/total` progress pill, archived/subtask indicators), **Status / Column** (inline `<select>` calling `onMoveItem` directly so users can transition card status right from the table!), **Priority**, **Assignee** (user + team), **Sprint**, **Due Date** (local-date overdue badge), plus up to 3 `show_on_card` custom fields on that board.
- Clickable sortable column headers (**Title**, **Status**, **Priority**, **Due Date**, **Assignee**, **Updated**) toggling ascending/descending order.
- Clicking a card title opens `ItemModal`; shows the same `"No cards match active filters"` + **"Reset filters"** banner when filtered empty.

### 4.3 Calendar / Due-Date View (`BoardCalendarView.tsx`)
- Supports **Month** and **Week** view toggle with **`< Prev` / `Today` / `Next >`** navigation and local-date `Today` highlighting.
- Renders filtered items with `due_date` directly inside their date cells (color-coded by done / overdue / priority; clicking a card opens `ItemModal`; day cells with > 3 cards show a clean `"+N more"` expand popover/toggle).
- Each date cell includes a subtle `+` button (`aria-label="Add card due YYYY-MM-DD"`) that opens `ItemModal` pre-populated with `due_date = YYYY-MM-DD` (add optional `initialDueDate?: string` prop on `ItemModal`).
- Includes a collapsible **"Unscheduled (N)"** tray below/beside the calendar listing filtered cards with `due_date === null` so nothing disappears out of sight; clicking any unscheduled card opens `ItemModal` to schedule it.

### 4.4 Global Search Palette (`GlobalSearchModal.tsx`, `Cmd+K` / `Ctrl+K`)
- Accessible from a compact **`Search` (`⌘K` / `Ctrl+K`)** trigger button in `TopBar` and via global `Cmd+K` / `Ctrl+K` shortcut (respecting `hasOpenOverlay()`).
- Uses `ModalShell`, auto-focuses the search input, debounces queries (200ms) against `GET /api/v1/search`, provides scope filter pills (**All** | **Cards** | **Comments** | **Board Notes**) and a **"Current board only"** checkbox.
- Full keyboard navigation (`ArrowUp` / `ArrowDown` / `Enter` / `Escape`):
  - Selecting a **Card** hit switches to its board (if different) and opens `ItemModal` on `Details`.
  - Selecting a **Comment** hit switches to its board and opens `ItemModal` directly on the **`Discussion & Files`** tab (add optional `initialTab?: 'details' | 'subtasks' | 'discussion'` prop on `ItemModal`).
  - Selecting a **Board Note** hit switches to its board and opens `BoardDiscussionDrawer` scrolled/highlighted to that `board_message_id`.

### 4.5 Cross-Board "My Work" Workspace View (`MyWorkView.tsx`)
- Accessible from a crisp **`My Work`** button in `TopBar` (with subtle overdue/open badge) and via `?view=my-work`.
- Renders a calm full-width workspace view (matching Ashlar's `max-w-[1600px]` layout) featuring:
  - 5 summary cards: **Assigned Open**, **Overdue**, **Due in 14d**, **Watching**, and **Team Triage** (clickable to open `TeamTriageDrawer` when `> 0`).
  - Filter tabs: **Assigned to Me**, **Overdue**, **Watching** + **"Include Done"** toggle + quick text filter & board filter dropdown + manual Refresh button.
  - Each row shows board badge (with Lock icon on restricted boards), column pill, item type & priority badge, title, subtask rollup, due date (local overdue highlight), and one-click open (switches to that board and opens `ItemModal`).
- Returning to any board from `TopBar`'s board selector (or a **"Back to Board"** button) exits My Work smoothly.
