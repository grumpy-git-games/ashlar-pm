# SPEC_4.md — Ashlar (`ashlar-pm`) Milestone 4 Specification

## 1. Goals & Philosophy
Milestone 4 makes Ashlar cleanly customizable across **any department** — Engineering, Game Dev, Business Dev, **Human Resources**, Operations, Marketing, etc. — while preserving `AGENTS.md` principles: minimal complexity, flat deterministic PostgreSQL + Rust validation, strict multi-tenant isolation, and zero breaking changes to Milestones 1–3.

Key capabilities:
1. **Flexible Board Categories** with custom names, colors, and ordering.
2. **Customizable Item / Task Types** (replacing the hardcoded `task`/`bug`/`deal` enum) + **lightweight per-board custom fields** + `due_date`, all deterministically validated in Rust.
3. **Department-Ready Team Management** with customizable team kinds (`Department`, `Squad`, `Working Group`, etc.), parent-team hierarchy, per-member team titles/roles, and delegated roster co-managers.
4. **Confidential Board Privacy (`visibility = 'restricted'`)** supporting both team-based and named-user access where non-member admins do not automatically see confidential boards (such as HR) while org `owner` retains recovery access.
5. **First-Class Linked Subtasks (`items.parent_item_id`)** so milestone, epic, or HR onboarding cards can contain individually or team-assigned subtasks that participate fully in Kanban columns, Team Triage, and notifications with live SQL completion rollups.
6. **Board Starter Presets** (Software/Game Dev, HR Recruiting, HR Onboarding, Biz-Dev, Custom) and an expanded `"Ashlar Demo Studio"` showcasing an HR department alongside Game Dev and Biz-Dev.

## 2. Database Schema Additions (`0005_milestone_4.sql`)

### `board_categories` (Flexible Org-Defined Board Categories)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `name` TEXT NOT NULL
- `color` TEXT NOT NULL DEFAULT `'slate'`
- `position` INTEGER NOT NULL DEFAULT `0`
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- UNIQUE index on `(organization_id, lower(name))`

### `organization_item_types` (Customizable Task/Card Types)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `slug` TEXT NOT NULL (lowercase `^[a-z0-9][a-z0-9_-]{0,31}$`)
- `label` TEXT NOT NULL (1..=40 chars)
- `color` TEXT NOT NULL DEFAULT `'slate'` (`slate`, `rose`, `sky`, `emerald`, `amber`, `indigo`, `violet`, `orange`, `brass`)
- `icon` TEXT NOT NULL DEFAULT `'check-square'` (`check-square`, `bug`, `briefcase`, `user-plus`, `clipboard-check`, `shield-check`, `file-text`, `megaphone`, `wrench`, `flag`, `calendar`, `sparkles`)
- `show_bug_fields` BOOLEAN NOT NULL DEFAULT `false` (`severity`, `build_version`)
- `show_story_points` BOOLEAN NOT NULL DEFAULT `true`
- `show_deal_fields` BOOLEAN NOT NULL DEFAULT `false` (`deal_value_cents`, `deal_contact`)
- `show_due_date` BOOLEAN NOT NULL DEFAULT `true`
- `contact_field_label` TEXT (optional friendly label for `deal_contact`, e.g. `"Candidate / Employee"` or `"Partner Contact"`)
- `is_system` BOOLEAN NOT NULL DEFAULT `false`
- `position` INTEGER NOT NULL DEFAULT `0`
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- UNIQUE constraint on `(organization_id, slug)`

> **Migration Backfill:** `0005_milestone_4.sql` seeds the 3 system types (`task`, `bug`, `deal`) for every existing organization, drops the legacy `items_item_type_check` constraint on `items`, and adds a composite foreign key:
> `FOREIGN KEY (organization_id, item_type) REFERENCES organization_item_types(organization_id, slug) ON UPDATE CASCADE ON DELETE RESTRICT`.

### `board_item_types` (Optional Per-Board Allowed Types)
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `item_type_slug` TEXT NOT NULL
- PRIMARY KEY (`board_id`, `item_type_slug`)
- FOREIGN KEY (`organization_id`, `item_type_slug`) REFERENCES `organization_item_types(organization_id, slug)` ON UPDATE CASCADE ON DELETE CASCADE
- Empty set for a board = all organization item types are available on that board.

### `board_custom_fields` (Lightweight Per-Board Custom Field Definitions)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `field_key` TEXT NOT NULL (lowercase `^[a-z][a-z0-9_]{0,39}$`)
- `label` TEXT NOT NULL (1..=60 chars)
- `field_type` TEXT NOT NULL CHECK (`field_type IN ('text', 'number', 'date', 'select', 'checkbox')`)
- `options` TEXT[] NOT NULL DEFAULT `ARRAY[]::TEXT[]` (used when `field_type = 'select'`)
- `required` BOOLEAN NOT NULL DEFAULT `false`
- `show_on_card` BOOLEAN NOT NULL DEFAULT `false`
- `position` INTEGER NOT NULL DEFAULT `0`
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- UNIQUE constraint on `(board_id, field_key)`

### `board_members` (Explicit Individual Access for Confidential/Restricted Boards)
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `user_id` UUID NOT NULL FK -> `users(id)` ON DELETE CASCADE
- PRIMARY KEY (`board_id`, `user_id`)
- Index on `(organization_id, user_id)`

### Table Extensions
- **`boards`:**
  - `category_id` UUID FK -> `board_categories(id)` ON DELETE SET NULL
  - `visibility` TEXT NOT NULL DEFAULT `'org'` CHECK (`visibility IN ('org', 'restricted')`) — migration backfills `'restricted'` for any board that already has rows in `board_teams`.
  - `default_item_type` TEXT (nullable; must exist in `organization_item_types(organization_id, slug)` when set)
- **`items`:**
  - `parent_item_id` UUID FK -> `items(id)` ON DELETE SET NULL (with CHECK `parent_item_id <> id`; index on `(organization_id, parent_item_id)`)
  - `due_date` DATE
  - `custom_fields` JSONB NOT NULL DEFAULT `'{}'::jsonb`
- **`teams`:**
  - `team_type` TEXT NOT NULL DEFAULT `'team'` (customizable label <= 40 chars, e.g. `"Department"`, `"Squad"`, `"Working Group"`)
  - `parent_team_id` UUID FK -> `teams(id)` ON DELETE SET NULL (with CHECK `parent_team_id <> id`)
- **`team_members`:**
  - `team_role` TEXT NOT NULL DEFAULT `'member'` (customizable role/title <= 50 chars, e.g. `"HR Manager"`, `"Recruiter"`, `"Gameplay Lead"`)
  - `can_manage_roster` BOOLEAN NOT NULL DEFAULT `false`

## 3. Core Workflow Rules & Invariants

1. **Board Visibility & Confidential Department Privacy (HR-Safe):**
   - `visibility = 'org'`: visible to all members of `auth.organization_id`.
   - `visibility = 'restricted'`: visible ONLY to:
     1. Organization **`owner`** (retains break-glass/recovery visibility so boards can never be orphaned), OR
     2. Any user (whether `admin` or `member`) who belongs to at least one team in `board_teams(board_id)` **or** is explicitly listed in `board_members(board_id)`.
   - Non-member `admin` users do **NOT** see restricted boards (e.g., an Engineering Admin cannot view a restricted HR board unless explicitly added to the HR team or `board_members`).
   - Because visibility is stored explicitly in `boards.visibility`, removing teams/members never fails open to `'org'`. Deleting a team that is the sole remaining team on a restricted board with no `board_members` still returns `409 Conflict` to prevent accidental lockout.
   - **Department / Board Manager Autonomy:** Customizing a board's columns, custom fields, allowed item types, and board settings is authorized for: (a) org `owner`, (b) org `admin` who has access to that board, OR (c) a team leader (`teams.leader_user_id`) or co-manager (`team_members.can_manage_roster = true`) of one of that board's assigned `board_teams` (for restricted boards).

2. **Customizable Item Types & Backward Compatibility:**
   - Every newly registered organization (and demo org) automatically receives the 3 system item types: `task`, `bug`, `deal` (`is_system = true`).
   - Org `owner`/`admin` can create, edit, reorder, and delete custom item types (e.g., `candidate`, `onboarding`, `policy`, `campaign`).
   - System item types cannot be deleted (`409 Conflict`), and custom item types currently referenced by any item cannot be deleted (`409 Conflict`), enforced by both Rust and PostgreSQL `ON DELETE RESTRICT`.
   - When `board_item_types` is non-empty for a board, `create_item`, `update_item`, and `promote_feedback` verify the chosen `item_type` is allowed on that board (`400 Bad Request` otherwise).
   - `GET /api/v1/boards/:id/release-notes` preserves existing `bugs`, `tasks`, `deals` arrays for backward compatibility and adds `by_type: Vec<{ item_type, label, items }>` so custom item types also render cleanly in Markdown exports.

3. **Deterministic Per-Board Custom Field Validation:**
   - Maximum **20 custom fields** per board (`400 Bad Request` above cap).
   - On `create_item` and `update_item`, Rust validates `custom_fields` against the board's `board_custom_fields`:
     - Unknown keys are rejected (`400 Bad Request`).
     - `text`: JSON string <= 500 chars.
     - `number`: finite JSON number.
     - `date`: valid ISO `YYYY-MM-DD` string.
     - `select`: string present in `field.options`.
     - `checkbox`: JSON boolean.
     - `required = true`: must be non-null/non-empty on item creation and cannot be cleared on update.
   - Deleting a custom field definition removes its key from `board_custom_fields` (existing historical values in `items.custom_fields` are cleanly stripped in the same transaction so subsequent edits never fail unknown-key validation).

4. **Department Hierarchy & Team Co-Managers:**
   - Setting `teams.parent_team_id` validates the parent belongs to the same `organization_id` and walks ancestors in Rust to reject any cycle (`400 Bad Request`).
   - `POST/DELETE /api/v1/teams/:id/members` is authorized for org `owner`/`admin`, `team.leader_user_id`, or any `team_members` row for that team with `can_manage_roster = true`.
   - `PATCH /api/v1/teams/:id/members/:user_id` updates `team_role` (title) and `can_manage_roster` (authorized for org `owner`/`admin` or `team.leader_user_id`).
   - Removing a user from an organization (`DELETE /api/v1/org/members/:user_id`) also deletes their `board_members` rows cleanly in the same transaction.

5. **First-Class Linked Subtasks (`items.parent_item_id`):**
   - Any card can reference a parent card via `parent_item_id` on `create_item` or `update_item` (or clear it with `parent_item_id: null`).
   - **Same-Board & Permission Safety:** `parent_item_id` MUST belong to the same `organization_id` and `board_id` (`400 Bad Request` otherwise), guaranteeing subtask relationships inherit board confidentiality (`visibility = 'restricted'`) with zero cross-board data leakage.
   - **Cycle & Depth Guardrails:** PostgreSQL enforces `CHECK (parent_item_id <> id)`. On create/update, Rust walks ancestors and rejects any cycle (`400 Bad Request`) or nesting depth exceeding **3 levels** (`400 Bad Request`).
   - **Full Card Lifecycle:** Because subtasks are real `items`, every subtask supports individual or team assignment (`assignee_user_id` / `assignee_team_id`), automatic **Team Triage Queue** & **Team Leader notifications**, due dates, comments, custom fields, and independent column movement.
   - **Derived Rollup Progress (Zero Drift):** `GET /api/v1/boards/:id/state` (and `GET /api/v1/items/:id/subtasks`) includes `subtask_total` and `subtask_done` counts computed directly in SQL from non-archived child items and their column's `is_done_column`. Archiving or deleting a parent leaves children intact (`ON DELETE SET NULL` on delete).

6. **Expanded Local Demo Workspace (`SEED_DEMO_DATA=true`):**
   - Seeds 3 board categories (`Game Dev`, `Business Dev`, `Human Resources`), custom HR item types (`candidate`, `onboarding`, `policy`), a 3rd department team **`"People & HR"`** (`team_type = "Department"`, led by canonical demo persona `hr.lead@ashlar.demo`), and a **restricted** board **`"HR — Hiring & Onboarding"`** (`visibility = "restricted"`, columns `Applied / Screening / Interview / Offer / Hired`, custom fields `role_level`, `employment_type`, `target_start_date`, and realistic cards including a parent onboarding card with individually/team-assigned subtasks).
   - Also seeds a parent milestone card with linked subtasks on `"Clockwork Orchard — Alpha"` so evaluators immediately see rollup progress badges and subtask drill-down across departments.
   - Evaluators using the Demo Perspective Switcher can immediately verify that `"Engineering Admin"` / `"Gameplay Dev"` cannot see `"HR — Hiring & Onboarding"`, while `"HR Lead"` and `"Studio Owner"` can.

## 4. REST API v1 Additions

### Board Categories
- `GET /api/v1/board-categories` — Lists org categories ordered by `position`.
- `POST /api/v1/board-categories` — Create category (`owner`/`admin`).
- `PATCH /api/v1/board-categories/:id` — Rename, recolor, or reposition (`owner`/`admin`).
- `DELETE /api/v1/board-categories/:id` — Delete category (`owner`/`admin`; sets `boards.category_id = NULL`).

### Customizable Organization Item Types
- `GET /api/v1/item-types` — Lists org item types ordered by `position`.
- `POST /api/v1/item-types` — Create custom item type (`owner`/`admin`).
- `PATCH /api/v1/item-types/:id` — Update label, color, icon, feature toggles, `contact_field_label`, or position (`owner`/`admin`).
- `DELETE /api/v1/item-types/:id` — Delete unused non-system item type (`owner`/`admin`; `409 Conflict` if system or in use).

### Boards & Per-Board Custom Fields
- `POST /api/v1/boards` — Extended to accept `category_id`, `visibility`, `allowed_team_ids`, `allowed_user_ids`, `allowed_item_types`, `default_item_type`, `initial_columns`, and `initial_custom_fields`.
- `PATCH /api/v1/boards/:id` — Extended to update `category_id`, `visibility`, `allowed_team_ids`, `allowed_user_ids`, `allowed_item_types`, `default_item_type`.
- `GET /api/v1/boards/:id/state` — Extended to include `custom_fields: Vec<BoardCustomField>` and `item_types: Vec<OrganizationItemType>` (effective types for that board).
- `GET /api/v1/boards/:id/custom-fields` & `POST /api/v1/boards/:id/custom-fields` & `PATCH /api/v1/custom-fields/:id` & `DELETE /api/v1/custom-fields/:id`

### Items & Subtasks
- `POST /api/v1/boards/:id/items` & `PATCH /api/v1/items/:id` — Extended to accept `parent_item_id`, `due_date`, and validated `custom_fields` JSON object, plus any org/board-allowed `item_type` slug.
- `GET /api/v1/items/:id/subtasks` — Lists non-archived child items (`parent_item_id = :id`) with their column name, `is_done_column`, assignee info, and `subtask_total` / `subtask_done` rollup summary.
- `GET /api/v1/boards/:id/state` — Each item includes `parent_item_id`, `subtask_total`, and `subtask_done` counts (alongside `custom_fields` and board `item_types`).

### Teams & Department Structure
- `POST /api/v1/teams` & `PATCH /api/v1/teams/:id` — Extended to accept `team_type` and `parent_team_id` (with cycle detection).
- `POST /api/v1/teams/:id/members` — Extended to accept optional `team_role` and `can_manage_roster`.
- `PATCH /api/v1/teams/:id/members/:user_id` — Update member's `team_role` and `can_manage_roster`.
