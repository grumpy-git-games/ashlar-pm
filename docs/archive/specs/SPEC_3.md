# SPEC_3.md — Ashlar (`ashlar-pm`) Milestone 3 Specification

## 1. Goals & Philosophy
Milestone 3 expands Ashlar from a single-owner workspace into a multi-user studio and B2B team collaboration tool while preserving `AGENTS.md` guardrails: minimal complexity, zero outbound network/SMTP/SaaS dependencies in M3, deterministic Rust + PostgreSQL state transitions, and strict `organization_id` tenant isolation.

To make future **Email, Discord, and Slack** integrations (for both invitations and notifications) plug-and-play in Milestone 4 without touching core route handlers, Milestone 3 introduces a channel-agnostic event envelope, a Rust `NotificationSink` / `InviteDelivery` boundary, per-user channel preferences, and a cursor-paginated organization event feed.

## 2. Database Schema Additions (`0003_milestone_3.sql`)

### `organization_invites` (Self-Hosted Copyable Invite Links)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `email` TEXT NOT NULL
- `role` TEXT NOT NULL DEFAULT 'member' CHECK (`role IN ('admin', 'member')`)
- `token_hash` TEXT UNIQUE NOT NULL (SHA-256 hash of one-time plaintext token)
- `invited_by` UUID FK -> `users(id)` ON DELETE SET NULL
- `expires_at` TIMESTAMPTZ NOT NULL
- `accepted_at` TIMESTAMPTZ
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()

### `teams` (Organization Groups with Designated Leaders)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `name` TEXT NOT NULL
- `description` TEXT
- `leader_user_id` UUID FK -> `users(id)` ON DELETE SET NULL
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- UNIQUE index on `(organization_id, lower(name))`

### `team_members`
- `team_id` UUID NOT NULL FK -> `teams(id)` ON DELETE CASCADE
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `user_id` UUID NOT NULL REFERENCES `users(id)` ON DELETE CASCADE
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- PRIMARY KEY (`team_id`, `user_id`)

### `notifications` (In-App Calm Notification Inbox)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `user_id` UUID NOT NULL FK -> `users(id)` ON DELETE CASCADE
- `event_type` TEXT NOT NULL CHECK (`event_type IN ('team.task_unassigned', 'item.assigned', 'team.leader_assigned', 'item.comment_added')`)
- `item_id` UUID FK -> `items(id)` ON DELETE CASCADE
- `team_id` UUID FK -> `teams(id)` ON DELETE CASCADE
- `title` TEXT NOT NULL
- `body` TEXT
- `payload` JSONB NOT NULL DEFAULT `'{}'::jsonb` (structured metadata: `board_id`, `team_name`, `item_title`, `actor_display_name`, `action_path`)
- `read_at` TIMESTAMPTZ
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- Index on `(organization_id, user_id, read_at, created_at DESC)`

### `notification_preferences` (Future-Ready Per-Channel User Settings)
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `user_id` UUID NOT NULL FK -> `users(id)` ON DELETE CASCADE
- `event_type` TEXT NOT NULL CHECK (`event_type IN ('team.task_unassigned', 'item.assigned', 'team.leader_assigned', 'item.comment_added')`)
- `in_app_enabled` BOOLEAN NOT NULL DEFAULT true
- `email_enabled` BOOLEAN NOT NULL DEFAULT false
- `chat_enabled` BOOLEAN NOT NULL DEFAULT false
- `updated_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- PRIMARY KEY (`organization_id`, `user_id`, `event_type`)

### `organization_events` (Append-Only Event Feed for Future Email/Discord/Slack Bridges)
- `seq` BIGSERIAL PK (monotonic cursor for polling)
- `id` UUID UNIQUE NOT NULL
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `event_type` TEXT NOT NULL CHECK (`event_type IN ('org.invite_created', 'team.task_unassigned', 'item.assigned', 'team.leader_assigned', 'item.comment_added')`)
- `actor_user_id` UUID FK -> `users(id)` ON DELETE SET NULL
- `item_id` UUID FK -> `items(id)` ON DELETE SET NULL
- `team_id` UUID FK -> `teams(id)` ON DELETE SET NULL
- `payload` JSONB NOT NULL DEFAULT `'{}'::jsonb` (strictly secret-free metadata — NEVER stores plaintext invite tokens, session tokens, or intake tokens)
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- Index on `(organization_id, seq)` and `(organization_id, event_type, seq)`

### `item_comments`
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `item_id` UUID NOT NULL FK -> `items(id)` ON DELETE CASCADE
- `author_id` UUID FK -> `users(id)` ON DELETE SET NULL
- `body` TEXT NOT NULL
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()

### `items` Table Extensions
- `assignee_user_id` UUID FK -> `users(id)` ON DELETE SET NULL
- `assignee_team_id` UUID FK -> `teams(id)` ON DELETE SET NULL
- `archived_at` TIMESTAMPTZ
- Indexes on `(organization_id, assignee_team_id, assignee_user_id)` and `(organization_id, board_id, archived_at)`

## 3. Core Workflow Rules & Invariants

1. **Organization RBAC & Invitations:**
   - Only `owner` and `admin` may create/revoke invites, remove org members (cannot remove the last `owner`), read `GET /api/v1/org/events`, manage custom columns, or manage board intake tokens.
   - Invite tokens are cryptographically random (`ash_inv_<64-hex>`), returned in plaintext once on creation, and stored SHA-256 hashed.
   - Creating an invite emits an `org.invite_created` event into `organization_events` (with `invite_id`, `role`, `expires_at`, `invited_by_name` — NEVER the plaintext token) and invokes a thin Rust `InviteDelivery` trait (no-op in M3; future SMTP/email provider plugs in cleanly with the one-time invite link).
   - Accepting an invite verifies `expires_at > now()`, `accepted_at IS NULL`, and matching email; inserts into `organization_members`, sets `accepted_at = now()`, and switches/creates session for that org.
   - **Demo Isolation Preserved:** `ashlar@example.com` may NEVER create cross-org invites, accept invites to other organizations, or switch out of `"Ashlar Demo Studio"`.
   - Removing a user from an organization transactionally clears their `team_members` rows, nulls `teams.leader_user_id` where they led a team, and nulls `items.assignee_user_id` in that organization.

2. **Teams & Team Leader Permissions:**
   - Org `owner` / `admin` may create, rename, delete teams, and designate or change `leader_user_id`.
   - Setting `leader_user_id` verifies the user belongs to `organization_members(organization_id, user_id)` and atomically ensures they are present in `team_members(team_id, organization_id, user_id)` (and dispatches a `team.leader_assigned` notification if designated by another user).
   - **Team Leader Roster Autonomy:** A team's designated `leader_user_id` (even with org role `'member'`) may add or remove existing organization members in **their own team** via `POST/DELETE /api/v1/teams/:id/members` without gaining org-wide admin rights. Removing the leader from `team_members` clears `leader_user_id = NULL` atomically.

3. **Flexible Task Assignment, Team Triage Queue & Leader Notifications:**
   - Any item may be assigned to an individual (`assignee_user_id`), a team (`assignee_team_id`), **both**, or neither. Both references are validated against the authenticated `organization_id`.
   - **Deterministic Team Triage Queue:** Any non-archived item in a non-done column (`archived_at IS NULL AND c.is_done_column = false`) with `assignee_team_id = <team_id> AND assignee_user_id IS NULL` is automatically in that team's triage queue (`GET /api/v1/teams/:id/triage`). No separate queue table is maintained, preventing state drift.
   - **Automatic Team Leader Notification & Event Emission:** Inside the same SQL transaction as `create_item`, `update_item`, or `promote_feedback`:
     - Whenever an item enters the unassigned-team state (`assignee_team_id IS NOT NULL AND assignee_user_id IS NULL`), emit `team.task_unassigned` into `organization_events`, and if that team has a `leader_user_id` (and their `in_app_enabled` preference is true, defaulting to true), insert a `team.task_unassigned` notification for `leader_user_id` (deduplicated if an unread notification already exists for `(user_id, item_id, team_id)`).
     - Whenever `assignee_user_id` is subsequently set on that item (claimed or designated by the Team Leader), automatically mark unread `team.task_unassigned` notifications for `(item_id, team_id)` as `read_at = now()`, emit `item.assigned` into `organization_events`, and notify the newly assigned individual if assigned by another user.
   - **Channel-Agnostic Rust Dispatcher (`NotificationSink` trait):** All notification emissions route through a thin Rust `NotificationSink` boundary (`InAppDbSink` in M3). Future Milestone 4 `SmtpSink`, `DiscordWebhookSink`, and `SlackWebhookSink` implementations consume the exact same `NotificationEvent` struct and user `notification_preferences` without modifying route handlers.

4. **Card Comments, Archive & Delete:**
   - Comments enforce non-empty `body` (<= 4000 chars); authors or org `owner`/`admin` may delete comments. Adding a comment emits `item.comment_added` and notifies the item's assignee (or team leader if unassigned) when the commenter is another user.
   - Archiving an item sets `archived_at = now()` and excludes it from default `GET /api/v1/boards/:id/state` (unless `?include_archived=true`). Deleting an item (`DELETE /api/v1/items/:id`) transactionally recalculates today's active sprint snapshot and sets any linked `feedback_entries` back to `status = 'untriaged'` (`linked_item_id = NULL`).

5. **Custom Columns & Release Notes:**
   - Columns can be added, renamed, reordered transactionally, toggled for `is_done_column` (recalculating active sprint snapshot), or deleted (returns `409 Conflict` if items still exist in the column).
   - `GET /api/v1/boards/:id/release-notes` returns done, non-archived items filtered by optional `build_version` and/or `sprint_id`, grouped by `bug`, `task`, and `deal` for clean Markdown export.

## 4. REST API v1 Additions

### Organizations, Invites & Event Feed
- `GET /api/v1/orgs` — List organizations the authenticated user belongs to.
- `POST /api/v1/auth/switch-org` — Updates `sessions.active_organization_id` after verifying membership.
- `GET /api/v1/org/members` & `PATCH /api/v1/org/members/:user_id` (role update) & `DELETE /api/v1/org/members/:user_id`
- `GET /api/v1/org/invites` & `POST /api/v1/org/invites` & `DELETE /api/v1/org/invites/:id`
- `POST /api/v1/auth/accept-invite` — Accepts invite token for logged-in or newly registered user.
- `GET /api/v1/org/events?after_seq=0&limit=50&event_type=...` — Cursor-paginated, secret-free org event feed (`owner`/`admin` only) for future external Discord/Slack/email bridges.

### Teams, Leaders & Team Triage
- `GET /api/v1/teams` & `POST /api/v1/teams` & `PATCH /api/v1/teams/:id` & `DELETE /api/v1/teams/:id`
- `POST /api/v1/teams/:id/members` & `DELETE /api/v1/teams/:id/members/:user_id`
- `GET /api/v1/teams/:id/triage` — Returns open, unassigned items (`assignee_team_id = :id AND assignee_user_id IS NULL`) for that team.

### Notifications & Preferences
- `GET /api/v1/notifications?unread_only=true` — Lists current user's notifications in active org (including `event_type` and structured `payload`) plus `unread_count`.
- `POST /api/v1/notifications/:id/read` & `POST /api/v1/notifications/read-all`
- `GET /api/v1/notifications/preferences` & `PATCH /api/v1/notifications/preferences` — Read/update per-event channel flags (`in_app_enabled`, `email_enabled`, `chat_enabled`).

### Card Depth, Custom Columns & Release Notes
- `GET /api/v1/items/:id/comments` & `POST /api/v1/items/:id/comments` & `DELETE /api/v1/comments/:id`
- `GET /api/v1/items/:id/feedback` — Lists collated `feedback_entries` linked to an item.
- `POST /api/v1/items/:id/archive` & `POST /api/v1/items/:id/restore` & `DELETE /api/v1/items/:id`
- `POST /api/v1/boards/:id/columns` & `PATCH /api/v1/columns/:id` & `POST /api/v1/columns/:id/move` & `DELETE /api/v1/columns/:id`
- `GET /api/v1/boards/:id/release-notes?build_version=...&sprint_id=...`
