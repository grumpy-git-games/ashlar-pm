# MILESTONE_10.md — Ashlar (`ashlar-pm`) Execution Slices (Workflow Automation & Colour Coding)

Ensure `main` includes the UI/UX polish merge (`d915c05`), then create branch `feat/milestone-10` and execute these slices sequentially. Run all verification checks in `AGENTS.md` (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and `npm run typecheck && npm run build`) before each commit.

- [x] **Slice 1: Migration (`0010_milestone_10.sql`) & Card Dependencies / Blockers API**
  - Add SQLx migration `0010_milestone_10.sql` creating `item_dependencies`, `card_templates` (including `color`), and `recurring_rules`, plus `color` columns with `CHECK` constraints on `users`, `teams`, and `items`.
  - Implement `GET/POST /api/v1/items/:id/dependencies` and `DELETE /api/v1/items/:id/dependencies/:blocker_item_id` with same-board enforcement, recursive CTE cycle detection (`409 Conflict`), and `ensure_board_access` isolation.
  - Extend `Item` SQL queries with `open_blocker_count` and `blocking_count` rollups (`#[sqlx(default)]`), plus colour-coding fields (`color`) on `UserSummary`, `OrgMember`, `TeamMember`, `Team`, and `Item` across existing auth/org/team/item endpoints with strict allowlist validation.
  - Add integration tests covering direct/transitive cycle rejection, cross-board/cross-tenant isolation, `open_blocker_count` recalculation when blockers move to Done or are archived, cascade cleanup on card deletion, and valid/invalid `color` handling on users/teams/items.

- [x] **Slice 2: Reusable Card Templates API (with Preset Subtasks)**
  - Implement `GET/POST /api/v1/boards/:id/card-templates`, `PATCH/DELETE /api/v1/card-templates/:id`, and `POST /api/v1/card-templates/:id/instantiate`.
  - Build shared transactional `instantiate_card_template_tx` helper creating the parent card + preset subtasks, validating `item_type` and restricted-board assignee clearance, and firing standard assignment notifications/auto-watch.
  - Add integration tests covering CRUD RBAC (`ensure_board_access` vs `ensure_board_manage_access`), preset subtask creation, restricted HR board assignee safety, and cross-tenant isolation.

- [x] **Slice 3: Recurring Tasks API & Idempotent Background Worker**
  - Implement `advance_next_run_date` (`daily`, `weekly`, `monthly` with month-end clamping) + unit tests.
  - Implement `GET/POST /api/v1/boards/:id/recurring-rules`, `PATCH/DELETE /api/v1/recurring-rules/:id`, and `POST /api/v1/recurring-rules/:id/run-now`.
  - Implement `process_due_recurring_rules` (`FOR UPDATE SKIP LOCKED`, advancing `next_run_date` strictly past `CURRENT_DATE` to avoid catch-up bursts, gracefully clearing stale/revoked assignees) and wire it into `backend/src/main.rs`'s existing Tokio worker loop (`60s` interval).
  - Add integration tests proving idempotent scheduling (running the worker twice creates only 1 card), `run-now`, disabled rules skipped, template-deletion cascade, and HR confidential board RBAC isolation.

- [x] **Slice 4: Frontend Dependencies UI, Templates Picker, Automation Tab & Visual Colour Coding**
  - Add **`Blocked (N)`** badges on `KanbanCard.tsx`, `BoardTableView.tsx`, `BoardCalendarView.tsx`, and `CardSummaryModal.tsx` (plus blocked-card warning on Done transition in `ItemModal.tsx` & `BoardTableView.tsx`).
  - Add **Dependencies (Blocked by / Blocking)** section to `CardSummaryModal.tsx` and `ItemModal.tsx` with clickable card links, searchable same-board add selector, remove action, and cycle error display.
  - Add **"New from Template"** quick picker in `BoardHeader.tsx` and **"Save as Template"** action on existing cards for board managers.
  - Add **Automation** tab (Templates + Recurring Tasks) to `BoardSettingsModal.tsx` with full CRUD, preset subtask editor, enable/disable toggle, and **"Run Now"** action with toast feedback.
  - Add reusable `AccentColorPicker` component (reusing `ACCENT_COLORS`) and wire colour coding across `AccountSecurityModal.tsx` (user colour), `WorkspaceSettingsModal.tsx` (team/department colour & member dots), `ItemModal.tsx` & template editor (optional card colour with clear button), and visual rendering on `KanbanCard.tsx` (`border-l-4` + coloured user/team badges), `BoardTableView.tsx`, `BoardCalendarView.tsx`, `CardSummaryModal.tsx`, and `TopBar.tsx`.
