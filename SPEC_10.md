# SPEC_10.md — Ashlar (`ashlar-pm`) Milestone 10 Specification (Workflow Automation)

## 1. Goals & Philosophy
Milestone 10 adds **lightweight, deterministic workflow automation** and **visual colour coding** to Ashlar — **Card Dependencies / Blockers**, **Reusable Card Templates (with Preset Subtasks)**, **Recurring Tasks**, and **Accent Colour Coding for Users, Departments/Teams, and Tasks/Cards** — while strictly adhering to `AGENTS.md`:
- **Minimal Complexity, Zero External Brokers:** Reuses PostgreSQL 16 (`0010_milestone_10.sql`) and the existing background Tokio worker loop in `backend/src/main.rs` (`FOR UPDATE SKIP LOCKED`). No Celery, no Redis, no external cron service, and zero new Cargo or npm dependencies.
- **Composable Primitives:** Recurring rules reference `card_templates` directly instead of duplicating card-creation schemas, keeping one single transactional instantiation path for templates and scheduled tasks.
- **Deterministic Backend Rules & HR Confidentiality:** Every dependency edge, cycle check, template instantiation, and recurring rule strictly enforces `organization_id`, same-board boundaries, `ensure_board_access` / `ensure_board_manage_access`, and restricted-board assignee clearance.

---

## 2. Database Schema Additions (`0010_milestone_10.sql`)

### 2.1 `item_dependencies` (Directed Blocker Graph)
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `blocker_item_id` UUID NOT NULL FK -> `items(id)` ON DELETE CASCADE
- `blocked_item_id` UUID NOT NULL FK -> `items(id)` ON DELETE CASCADE
- `created_by` UUID FK -> `users(id)` ON DELETE SET NULL
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- `PRIMARY KEY (blocker_item_id, blocked_item_id)`
- `CHECK (blocker_item_id <> blocked_item_id)`
- Index on `(organization_id, blocked_item_id)`
- Index on `(organization_id, board_id)`

### 2.2 `card_templates` (Reusable Board Card Templates)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `name` TEXT NOT NULL CHECK (`char_length(name) >= 1 AND char_length(name) <= 100`)
- `item_type` TEXT NOT NULL
- `title_template` TEXT NOT NULL CHECK (`char_length(title_template) >= 1 AND char_length(title_template) <= 200`)
- `description` TEXT
- `priority` TEXT NOT NULL DEFAULT `'medium'` CHECK (`priority IN ('low', 'medium', 'high', 'critical')`)
- `default_column_id` UUID FK -> `columns(id)` ON DELETE SET NULL
- `assignee_user_id` UUID FK -> `users(id)` ON DELETE SET NULL
- `assignee_team_id` UUID FK -> `teams(id)` ON DELETE SET NULL
- `color` TEXT CHECK (`color IS NULL OR color IN ('slate', 'sky', 'rose', 'emerald', 'amber', 'brass', 'indigo', 'violet', 'orange')`)
- `story_points` INTEGER CHECK (`story_points IS NULL OR (story_points >= 0 AND story_points <= 1000)`)
- `custom_fields` JSONB NOT NULL DEFAULT `'{}'::jsonb`
- `preset_subtasks` JSONB NOT NULL DEFAULT `'[]'::jsonb` (array of up to 25 `{ title, item_type?, priority?, assignee_user_id?, assignee_team_id? }`)
- `created_by` UUID FK -> `users(id)` ON DELETE SET NULL
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- `updated_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- Foreign key `(organization_id, item_type)` -> `organization_item_types(organization_id, slug)` ON UPDATE CASCADE ON DELETE RESTRICT
- Index on `(organization_id, board_id, name)`

### 2.3 `recurring_rules` (Scheduled Template Instantiation)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `card_template_id` UUID NOT NULL FK -> `card_templates(id)` ON DELETE CASCADE
- `name` TEXT NOT NULL CHECK (`char_length(name) >= 1 AND char_length(name) <= 100`)
- `cadence` TEXT NOT NULL CHECK (`cadence IN ('daily', 'weekly', 'monthly')`)
- `interval_count` INTEGER NOT NULL DEFAULT `1` CHECK (`interval_count >= 1 AND interval_count <= 365`)
- `next_run_date` DATE NOT NULL
- `is_enabled` BOOLEAN NOT NULL DEFAULT `true`
- `last_run_at` TIMESTAMPTZ
- `last_created_item_id` UUID FK -> `items(id)` ON DELETE SET NULL
- `created_by` UUID FK -> `users(id)` ON DELETE SET NULL
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- `updated_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- Index on `(is_enabled, next_run_date)` WHERE `is_enabled = true`
- Index on `(organization_id, board_id)`

### 2.4 Colour Coding Extensions (`users`, `teams`, `items`)
Reuse Ashlar's existing accessible 9-color `AccentColor` palette (`'slate' | 'sky' | 'rose' | 'emerald' | 'amber' | 'brass' | 'indigo' | 'violet' | 'orange'`):
- `ALTER TABLE users ADD COLUMN color TEXT CHECK (color IS NULL OR color IN ('slate', 'sky', 'rose', 'emerald', 'amber', 'brass', 'indigo', 'violet', 'orange'));`
- `ALTER TABLE teams ADD COLUMN color TEXT NOT NULL DEFAULT 'slate' CHECK (color IN ('slate', 'sky', 'rose', 'emerald', 'amber', 'brass', 'indigo', 'violet', 'orange'));`
- `ALTER TABLE items ADD COLUMN color TEXT CHECK (color IS NULL OR color IN ('slate', 'sky', 'rose', 'emerald', 'amber', 'brass', 'indigo', 'violet', 'orange'));`

---

## 3. Core Backend Rules & Invariants

### 3.1 Card Dependencies / Blockers
- **Same-Org & Same-Board:** Both `blocker_item_id` and `blocked_item_id` must belong to `auth.organization_id` and the same `board_id` (gated by `ensure_board_access`). Cross-board or cross-tenant edges return `400`/`404`.
- **Cycle Prevention:** Before inserting `(blocker_item_id -> blocked_item_id)`, run a PostgreSQL recursive CTE starting from `blocked_item_id` to verify `blocker_item_id` is not already reachable downstream (`409 Conflict` `"dependency would create a cycle"`).
- **Item Rollup Counts:** Extend `Item` SQL projections (`get_board_state`, etc.) with `#[sqlx(default)]`:
  - `open_blocker_count: i64` — count of `item_dependencies` where `blocked_item_id = i.id` AND the blocker item is active (`archived_at IS NULL`) and not in a done column (`c.is_done_column = false`).
  - `blocking_count: i64` — count of `item_dependencies` where `blocker_item_id = i.id` AND the blocked item is active (`archived_at IS NULL`).
- **Soft Guard on Completion:** Moving a card with `open_blocker_count > 0` to a Done column is **not** hard-blocked at the API level (so teams can resolve edge cases), but the frontend displays a clear inline confirmation warning naming the open blockers.

### 3.2 Reusable Card Templates
- **RBAC:** Any user with `ensure_board_access` can **list** templates and **instantiate** them into cards on that board. Creating, updating, or deleting templates requires `ensure_board_manage_access` (org `owner`, org `admin` with board access, or leader/co-manager of a restricted board's allowed team).
- **Validation:**
  - `item_type` (and any subtask `item_type`) validated via `validate_board_item_type_tx`.
  - `default_column_id` (if set) must belong to the same `board_id` & `organization_id`.
  - `assignee_user_id` (on template and preset subtasks) must belong to `auth.organization_id` AND pass `load_board_accessible_user_ids_tx` (confidential HR board safety!).
  - `assignee_team_id` must belong to `auth.organization_id`.
  - `preset_subtasks` capped at `25` entries; each title trimmed `1..=200` chars.
- **Transactional Instantiation (`instantiate_card_template_tx`):**
  - Inserts parent item into `target_column_id` (falling back to template `default_column_id`, then first column on the board) with optional `title_override`, `sprint_id`, and `due_date`.
  - Inserts all `preset_subtasks` as children (`parent_item_id = parent.id`) inside the same SQL transaction.
  - Emits standard assignment notifications & auto-watcher subscriptions via `handle_assignment_transition_tx` (gracefully clearing any assignee who has since been removed from the org or lost access to a restricted board, rather than failing recurring runs!).
  - Re-uses the exact same `instantiate_card_template_tx` helper for both `POST /api/v1/card-templates/:id/instantiate` and `process_due_recurring_rules`.

### 3.3 Recurring Tasks Worker
- **RBAC:** Listing, creating, updating, deleting, and manually triggering (`run-now`) recurring rules requires `ensure_board_access` + `ensure_board_manage_access`.
- **Cadence Math (`advance_next_run_date`):**
  - `daily`: `date + interval_count days`
  - `weekly`: `date + (interval_count * 7) days`
  - `monthly`: calendar month step clamped to the target month's last day (e.g., Jan 31 + 1 month -> Feb 28/29).
  - Pure unit-tested helper in Rust.
- **Idempotent Background Processing (`process_due_recurring_rules`):**
  - Runs in the existing Tokio worker loop in `backend/src/main.rs` every `60s` (with clean shutdown).
  - Claims up to `20` due rules (`WHERE is_enabled = true AND next_run_date <= CURRENT_DATE ORDER BY next_run_date ASC LIMIT 20 FOR UPDATE SKIP LOCKED`) inside a SQL transaction per rule.
  - Instantiates the linked `card_template_id`, sets `last_run_at = now()`, `last_created_item_id = new_item.id`, and advances `next_run_date` forward until it is strictly `> CURRENT_DATE` (preventing a burst of duplicate catch-up cards after downtime!).
  - Demo safety: `reset_demo_workspace` deletes demo org `recurring_rules`, `card_templates`, and `item_dependencies` cleanly (covered by `ON DELETE CASCADE` on `boards`).

### 3.4 Colour Coding Validation
- Validate `color` against `VALID_ACCENT_COLORS` (`slate`, `sky`, `rose`, `emerald`, `amber`, `brass`, `indigo`, `violet`, `orange`) in Rust AND PostgreSQL `CHECK` constraints (`400 Bad Request` on unknown values).
- **Users:** `PATCH /api/v1/auth/profile` accepts optional double-option `color: Option<Option<String>>` (nullable to clear back to default). Include `color` on `UserSummary`, `OrgMember`, and `TeamMember`.
- **Teams / Departments:** `POST /api/v1/teams` and `PATCH /api/v1/teams/:id` accept optional `color: Option<String>` (defaulting to `'slate'`). Include `color` on `Team` / `TeamWithMembers`.
- **Items / Cards & Templates:** `POST /api/v1/boards/:id/items`, `PATCH /api/v1/items/:id`, `POST /api/v1/boards/:id/card-templates`, and `PATCH /api/v1/card-templates/:id` accept optional `color` (`Option<Option<String>>` on patch). `instantiate_card_template_tx` copies `template.color` onto the newly created card.

---

## 4. REST API v1 Additions

### Dependencies
- `GET /api/v1/items/:id/dependencies` — Returns `{ item_id, blockers: DependencyItem[], blocking: DependencyItem[], open_blocker_count }`.
- `POST /api/v1/items/:id/dependencies` — `{ blocker_item_id }` -> creates `blocker_item_id` blocks `:id` (`201 Created`; `409` on cycle or duplicate, `400` on self/cross-board).
- `DELETE /api/v1/items/:id/dependencies/:blocker_item_id` — Removes dependency (`204 No Content`).

### Card Templates
- `GET /api/v1/boards/:id/card-templates` — Lists templates for board `:id` (`ensure_board_access`).
- `POST /api/v1/boards/:id/card-templates` — Creates template (`ensure_board_manage_access`).
- `PATCH /api/v1/card-templates/:id` — Updates template (`ensure_board_manage_access`).
- `DELETE /api/v1/card-templates/:id` — Deletes template (`ensure_board_manage_access`; cascades associated recurring rules).
- `POST /api/v1/card-templates/:id/instantiate` — Optional `{ column_id?, sprint_id?, due_date?, title_override? }` -> creates parent card + preset subtasks (`201 Created`, returns `{ item, subtasks_created }`).

### Recurring Rules
- `GET /api/v1/boards/:id/recurring-rules` — Lists rules for board `:id` (`ensure_board_manage_access`).
- `POST /api/v1/boards/:id/recurring-rules` — Creates rule (`ensure_board_manage_access`).
- `PATCH /api/v1/recurring-rules/:id` — Updates `name`, `cadence`, `interval_count`, `next_run_date`, `is_enabled` (`ensure_board_manage_access`).
- `DELETE /api/v1/recurring-rules/:id` — Deletes rule (`ensure_board_manage_access`).
- `POST /api/v1/recurring-rules/:id/run-now` — Immediately instantiates once and updates `last_run_at` / `last_created_item_id` (`201 Created`).

---

## 5. Frontend Integration
- **Blocked Indicators:** Show a crisp amber/rose **`Blocked (N)`** pill (with `Lock`/`Ban` icon) on `KanbanCard`, `BoardTableView`, `BoardCalendarView`, and `CardSummaryModal` when `item.open_blocker_count > 0`.
- **Dependencies UI (`CardSummaryModal.tsx` & `ItemModal.tsx`):**
  - Display **Blocked by** and **Blocking** lists with status dots (Done vs. Open), clickable navigation to related cards, quick searchable "Add blocker" selector (same-board cards excluding self/existing), and remove button.
  - Display a clear inline confirmation warning when moving a card with `open_blocker_count > 0` into a Done column (in `ItemModal` status selector and `BoardTableView` inline status selector).
- **Templates Quick Flow:**
  - Add **"New from Template"** picker inside `BoardHeader` (visible when the board has `>= 1` template) and **"Save as Template"** button on existing cards for board managers.
- **Board Settings → Automation Tab (`BoardSettingsModal.tsx`):**
  - Clean tab for board managers (`ensure_board_manage_access`) with two sections:
    1. **Card Templates:** Create/edit/delete reusable templates with preset subtasks list, default type/priority/color/column/assignee, and **"Create Card"** test action.
    2. **Recurring Tasks:** Create/edit/delete recurring rules linked to a board template (`daily` / `weekly` / `monthly`, interval, next run date, enable/disable toggle, last run summary, and **"Run Now"** action).
- **Visual Colour Coding (Shared `AccentColorPicker` component reusing `ACCENT_COLORS` from `itemMeta.ts`):**
  - **Users:** Colour swatch picker in `AccountSecurityModal` (profile section); display coloured user initials pill/dot on `KanbanCard`, `BoardTableView`, `BoardCalendarView`, `CardSummaryModal`, `ItemModal`, `WorkspaceSettingsModal` members list, and `TopBar` user button.
  - **Departments / Teams:** Colour swatch picker on Create/Edit Team in `WorkspaceSettingsModal`; display coloured team badge/dot on `KanbanCard`, `BoardTableView`, `BoardCalendarView`, `CardSummaryModal`, and `WorkspaceSettingsModal`.
  - **Tasks / Cards:** Optional card colour swatch picker (with "None / Default" clear button) in `ItemModal` and `CardTemplate` editor; display a crisp left accent border (`border-l-4`) on `KanbanCard`, a coloured left bar/dot on `BoardCalendarView` pills, and a subtle colour indicator bar/swatch on `BoardTableView` rows. (Keep high contrast in both Light `#F8F9FA` and Dark `#1E242B` / `#2A323D` surfaces!)
