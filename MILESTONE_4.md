# MILESTONE_4.md — Ashlar (`ashlar-pm`) Execution Slices

Ensure `fix/m3-hardening` is merged to `main`, then create branch `feat/milestone-4` and execute these slices sequentially. Run all verification checks in `AGENTS.md` before each commit.

- [x] **Slice 1: Milestone 4 Migrations, Flexible Board Categories & Confidential Board Privacy**
  - Add SQLx migration `0005_milestone_4.sql` creating `board_categories`, `organization_item_types` (with backfill of `task`/`bug`/`deal` and composite FK on `items`), `board_item_types`, `board_custom_fields`, `board_members`, and extensions to `boards`, `items` (`parent_item_id`, `due_date`, `custom_fields`), `teams`, and `team_members`.
  - Implement `board_categories` CRUD (`GET/POST/PATCH/DELETE /api/v1/board-categories`) and seed system item types on new org registration.
  - Upgrade `boards` visibility (`'org'` vs `'restricted'`), `board_members` named-user access, and `ensure_board_access` so non-member `admin` users cannot view confidential/restricted boards (while org `owner` retains recovery access).
  - Add integration tests proving confidential HR-style board isolation against non-member admins, board category assignment/cleanup, and zero regressions on existing tests.

- [ ] **Slice 2: Customizable Item Types, Per-Board Custom Fields, Due Dates & Linked Subtasks**
  - Implement `organization_item_types` CRUD (`GET/POST/PATCH/DELETE /api/v1/item-types`) with system-type and in-use deletion protection (`409 Conflict`) and per-board `allowed_item_types` / `default_item_type` enforcement.
  - Implement `board_custom_fields` CRUD (`GET/POST/PATCH/DELETE`), deterministic Rust validation of `items.custom_fields` (`text`, `number`, `date`, `select`, `checkbox`, `required`, 20-field cap), `items.due_date`, and field-deletion key cleanup.
  - Implement `items.parent_item_id` linked subtasks (same-board validation, cycle & max-depth-3 guard, derived `subtask_total`/`subtask_done` SQL rollups in board state, and `GET /api/v1/items/:id/subtasks`).
  - Extend `POST /api/v1/boards` to accept `initial_columns` and `initial_custom_fields` for starter presets, and extend `GET /api/v1/boards/:id/release-notes` with `by_type` grouping alongside legacy arrays.
  - Add unit and cross-tenant integration tests covering custom types, invalid/required custom field rejection, custom field cleanup, subtask cycle/depth/same-board guards, and rollup progress counts.

- [ ] **Slice 3: Department-Ready Teams, Hierarchy, Member Titles & Demo HR Showcase**
  - Extend `teams` CRUD with customizable `team_type` (e.g., `Department`, `Squad`, `Working Group`) and `parent_team_id` with Rust cycle-detection validation.
  - Extend `team_members` with customizable `team_role` titles and `can_manage_roster` co-manager permission (`PATCH /api/v1/teams/:id/members/:user_id`), plus allow restricted-board team leaders/co-managers to manage their board's columns and custom fields.
  - Extend `"Ashlar Demo Studio"` (`SEED_DEMO_DATA=true`) with board categories, custom HR types (`candidate`, `onboarding`, `policy`), the `"People & HR"` department team (led by `hr.lead@ashlar.demo`), a restricted `"HR — Hiring & Onboarding"` board with custom fields and an onboarding parent card with assigned subtasks, plus a Game Dev milestone parent card with linked subtasks.
  - Add integration tests covering hierarchy cycle rejection, co-manager roster autonomy, department lead board customization, and demo HR privacy across personas.

- [ ] **Slice 4: Frontend Board Categories, Custom Types/Fields, Starter Templates & Department UI**
  - Upgrade `TopBar` board switcher to group/filter boards by flexible **Board Category**, and upgrade the Create Board modal with one-click starter presets (*Software / Game Dev*, *HR Recruiting*, *HR Onboarding*, *Business Dev*, *Blank Custom*) plus category & visibility selection.
  - Add **Categories** & **Item Types** editors in `WorkspaceSettingsModal` (custom labels, accessible colors, icons, feature toggles), and upgrade **Teams** UI to show department kind, parent hierarchy, member role titles, and roster co-manager toggle.
  - Add **Custom Fields**, **Allowed Item Types**, and **Confidential Access (Teams + Named Members)** controls in `BoardSettingsModal`.
  - Upgrade `KanbanCard`, `ItemModal`, `BoardFilterBar`, and `ReleaseNotesModal` to dynamically render custom item types (color/icon/field toggles), `due_date` badges, validated per-board custom fields (`show_on_card` previews + typed form inputs), subtask rollup pills (`done/total`), a **Subtasks** section in `ItemModal` (inline quick-add with assignee/team picker, link/unlink existing card, jump to parent/child), and a board filter toggle for subtasks/parents.
