# MILESTONE_9.md — Ashlar (`ashlar-pm`) Execution Slices (Multi-View Planning, Global Search & "My Work")

Ensure `main` includes the M8 v1.0 hardening fixes (`c4165e1`), then create branch `feat/milestone-9` and execute these slices sequentially. Run all verification checks in `AGENTS.md` (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and `npm run typecheck && npm run build`) before each commit.

- [x] **Slice 1: Search & My Work Indexes (`0009_milestone_9.sql`) + Confidentiality-Safe Global Search API**
  - Add SQLx migration `0009_milestone_9.sql` adding GIN full-text search indexes on `items`, `item_comments` (`WHERE deleted_at IS NULL`), and `board_messages` (`WHERE deleted_at IS NULL`), plus partial indexes for cross-board assignee and due-date queries.
  - Implement `GET /api/v1/search` (`q`, `scope`, `board_id`, `include_archived`, `limit`) combining PostgreSQL `websearch_to_tsquery` ranking with properly escaped `ILIKE` prefix fallback, strict `organization_id` + confidential-board visibility filtering (matching `ensure_board_access`), and strict exclusion of soft-deleted comments/messages.
  - Add unit tests for `LIKE` wildcard escaping & snippet truncation, and integration tests proving full-text + prefix hits across cards/comments/notes, tenant isolation, exclusion of soft-deleted comments/notes, and zero leakage of confidential HR board content to non-HR admins.

- [ ] **Slice 2: Cross-Board "My Work" Dashboard API**
  - Implement `GET /api/v1/my-work` (`include_done`, `due_days`) returning `assigned_to_me`, `watching` (deduplicated against own assigned items), `team_triage_count`, and summary counts (`assigned_open`, `overdue_count`, `due_soon_count`, `watching_open`, `team_triage_count`) with board/column/sprint/team names and subtask rollups — strictly scoped by confidential board visibility.
  - Add integration tests verifying assigned vs. watching deduplication, `include_done` toggle, overdue/due-soon summary counts, team leader/co-manager triage counts, cross-tenant isolation, and exclusion of restricted HR cards when access is revoked.

- [ ] **Slice 3: Frontend Multi-View Planning (`BoardTableView` & `BoardCalendarView`) + URL View Sync**
  - Add a **Kanban | Table | Calendar** view switcher in `BoardHeader.tsx` synchronized with `?view=table|calendar` in `App.tsx`, sharing all existing `BoardFilterBar` and sprint filters.
  - Build `BoardTableView.tsx` with sortable headers (Title, Status, Priority, Due Date, Assignee, Updated), inline Status/Column `<select>` transitions calling `onMoveItem`, custom `show_on_card` columns, local-date overdue styling, and filtered empty-state reset banner.
  - Build `BoardCalendarView.tsx` with **Month** and **Week** modes, `Prev / Today / Next` controls, local-date `Today` highlighting, `+` quick-create per date cell (pre-populating `initialDueDate` in `ItemModal`), day overflow handling (`+N more`), and a collapsible **"Unscheduled (N)"** tray.

- [ ] **Slice 4: Frontend Global Search Command Palette (`Cmd/Ctrl+K`) & Cross-Board "My Work" View**
  - Build `GlobalSearchModal.tsx` (using `ModalShell`, `TopBar` trigger + `Cmd/Ctrl+K` shortcut respecting `hasOpenOverlay()`), debounced search against `GET /api/v1/search`, scope pills (`All`, `Cards`, `Comments`, `Board Notes`), `"Current board only"` toggle, full keyboard navigation (`ArrowUp`/`ArrowDown`/`Enter`/`Escape`), and deep-jump to card (`Details`), comment (`ItemModal` `Discussion & Files` tab via `initialTab`), or discussion message (`BoardDiscussionDrawer` `focusMessageId`).
  - Build `MyWorkView.tsx` toggled from `TopBar` (and synced with `?view=my-work`) showing summary metric cards, **Assigned to Me | Overdue | Watching** tabs, **"Include Done"** toggle, board/text filters, **Team Triage** shortcut, and one-click cross-board card navigation.
