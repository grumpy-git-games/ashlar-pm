# MILESTONE_3.md — Ashlar (`ashlar-pm`) Execution Slices

Ensure `fix/m2-hardening` is merged to `main`, then create branch `feat/milestone-3` and execute these slices sequentially. Run all verification checks in `AGENTS.md` before each commit.

- [ ] **Slice 1: Milestone 3 Migrations, Multi-User Orgs, Invites, RBAC & Org Event Feed**
  - Add SQLx migration `0003_milestone_3.sql` creating `organization_invites`, `teams`, `team_members`, `notifications`, `notification_preferences`, `organization_events`, `item_comments`, and `items` extensions (`assignee_user_id`, `assignee_team_id`, `archived_at`).
  - Implement org member listing/role updates/removal, SHA-256 hashed one-time invite links (`create`, `list`, `revoke`, `accept`), thin `InviteDelivery` trait, org switcher (`GET /api/v1/orgs`, `POST /api/v1/auth/switch-org`), cursor-paginated `GET /api/v1/org/events`, and RBAC enforcement (`owner`/`admin`/`member` + demo user isolation).
  - Add integration tests verifying invite lifecycle, secret-free `org.invite_created` events, RBAC rejections, cross-tenant isolation, and member removal cleanup.

- [ ] **Slice 2: Teams, Team Leaders, Flexible Assignment, Notifications & Team Triage**
  - Implement `teams` CRUD, `leader_user_id` assignment (atomically ensuring team membership), and `team_members` management authorized for org `owner`/`admin` OR that team's designated leader.
  - Implement thin `NotificationSink` trait (`InAppDbSink`), `GET/PATCH /api/v1/notifications/preferences`, `GET /api/v1/notifications`, and `read`/`read-all` endpoints with dot-namespaced `event_type` + structured `payload` JSONB.
  - Extend item create/update/promote to accept `assignee_user_id`, `assignee_team_id`, or both (org-validated), implement `GET /api/v1/teams/:id/triage`, and trigger transactional `team.task_unassigned` leader notifications (auto-cleared when an individual is assigned) + `organization_events` records.
  - Extend demo workspace seed (`SEED_DEMO_DATA=true`) with 2 sample teams and an unassigned team item in Team Triage; add full integration tests.

- [ ] **Slice 3: Card Comments, Linked Feedback Inspection, Archive/Delete, Custom Columns & Release Notes**
  - Implement `item_comments` CRUD (emitting `item.comment_added` events/notifications), `GET /api/v1/items/:id/feedback`, item `archive`/`restore`/`delete` (with sprint snapshot recalculation and feedback unlink cleanup).
  - Implement custom column CRUD + transactional column reordering (`POST/PATCH/DELETE` + `move`, returning `409 Conflict` when deleting non-empty columns).
  - Implement `GET /api/v1/boards/:id/release-notes` grouped by item type for Markdown export, with unit and cross-tenant integration tests.

- [ ] **Slice 4: Frontend Team Collaboration, Team Triage Queue, Notifications & Card Power Tools**
  - Add Workspace & Teams Settings UI (invite link generator, member roles, org switcher, team CRUD, Team Leader designation, team roster editor, and notification channel preferences).
  - Add calm Notifications bell popover in `TopBar` and a **Team Triage Queue** drawer/tab showing unassigned team tasks with one-click "Assign to Member" / "Claim" actions.
  - Upgrade Card Detail drawer with individual + team assignee pickers, assignee pills on cards, comments thread, linked feedback reports list, and archive/delete controls.
  - Add live Board Filter bar (`/` shortcut; search, type, priority, severity, Assigned Team, Assigned User, `build_version`, archived), custom column manager in `BoardSettingsModal`, and Markdown Release Notes export modal.
