# SPEC_5.md — Ashlar (`ashlar-pm`) Milestone 5 Specification

## 1. Goals & Philosophy
Milestone 5 adds **structured, asynchronous task & board communication**, **tamper-resistant communication audit history** (for safety, abuse, and HR compliance), and **self-hosted file/screenshot attachments** — while strictly honoring `AGENTS.md` principles: minimal complexity, zero WebSocket/chat bloat, zero external S3/SMTP dependencies, deterministic Rust + PostgreSQL enforcement, and full confidential board privacy (`ensure_board_access`).

Key capabilities:
1. **Immutable Communication Audit Log (`communication_revisions`):** Every creation, edit, and deletion of card comments and board messages is recorded transactionally in an append-only audit table protected by a PostgreSQL immutability trigger — even if a user deletes a comment, edits away abusive text, or hard-deletes an entire card.
2. **Rich Async Task Communication:** Editable card comments (`edited_at`), soft-delete tombstones, `@mentions` (users & teams verified against `ensure_board_access`), and `item_watchers` (auto-subscribe on assign/comment + manual Watch/Unwatch).
3. **Calm Board Discussion / Notes Feed (`board_messages`):** Per-board async notes and announcements scoped by `ensure_board_access`, with pinned notes, single-level threaded replies, `@mentions`, edit/soft-delete audit logging, and one-click **"Turn into Card"**.
4. **Self-Hosted File & Screenshot Attachments (`attachments`):** Multipart upload on cards and board messages via a clean Rust `AttachmentStorage` trait (`LocalFsStorage` backed by `UPLOAD_DIR` + Docker volume), UUID storage keys, strict MIME/size validation, SHA-256 checksums, authenticated download with `X-Content-Type-Options: nosniff`, and audit-safe soft-delete.

## 2. Database Schema Additions (`0006_milestone_5.sql`)

### `item_comments` Extensions
- `edited_at` TIMESTAMPTZ
- `deleted_at` TIMESTAMPTZ
- `deleted_by` UUID FK -> `users(id)` ON DELETE SET NULL

### `item_watchers` (Card Communication Subscriptions)
- `item_id` UUID NOT NULL FK -> `items(id)` ON DELETE CASCADE
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `user_id` UUID NOT NULL FK -> `users(id)` ON DELETE CASCADE
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- PRIMARY KEY (`item_id`, `user_id`)
- Index on `(organization_id, user_id)`

### `board_messages` (Calm Board Notes & Discussion Feed)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `parent_message_id` UUID FK -> `board_messages(id)` ON DELETE SET NULL (with CHECK `parent_message_id IS NULL OR parent_message_id <> id`)
- `author_id` UUID FK -> `users(id)` ON DELETE SET NULL
- `title` TEXT (optional, <= 200 chars, used for top-level notes/announcements)
- `body` TEXT NOT NULL (1..=4000 chars)
- `is_pinned` BOOLEAN NOT NULL DEFAULT `false`
- `promoted_item_id` UUID FK -> `items(id)` ON DELETE SET NULL
- `edited_at` TIMESTAMPTZ
- `deleted_at` TIMESTAMPTZ
- `deleted_by` UUID FK -> `users(id)` ON DELETE SET NULL
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- Index on `(organization_id, board_id, is_pinned DESC, created_at DESC)`
- Index on `(organization_id, parent_message_id)` WHERE `parent_message_id IS NOT NULL`

### `communication_revisions` (Append-Only Immutable Audit History)
- `seq` BIGSERIAL PK
- `id` UUID UNIQUE NOT NULL
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `entity_type` TEXT NOT NULL CHECK (`entity_type IN ('item_comment', 'board_message')`)
- `entity_id` UUID NOT NULL
- `item_id` UUID FK -> `items(id)` ON DELETE SET NULL
- `action` TEXT NOT NULL CHECK (`action IN ('created', 'edited', 'deleted')`)
- `actor_user_id` UUID FK -> `users(id)` ON DELETE SET NULL
- `previous_body` TEXT (NULL on `created`; exact pre-edit or pre-delete body on `edited`/`deleted`)
- `new_body` TEXT (full body on `created`/`edited`; NULL on `deleted`)
- `reason` TEXT (optional moderation/system reason, e.g. `"parent_item_deleted"`)
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- Index on `(organization_id, board_id, seq DESC)`
- Index on `(organization_id, entity_type, entity_id, seq ASC)`
- **PostgreSQL Immutability Trigger:** A `BEFORE UPDATE` trigger on `communication_revisions` unconditionally raises an exception (`'communication_revisions is append-only and immutable'`), guaranteeing tamper resistance at the database level while still permitting org-level `ON DELETE CASCADE`.

### `attachments` (Self-Hosted Files & Screenshots)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `item_id` UUID FK -> `items(id)` ON DELETE SET NULL
- `board_message_id` UUID FK -> `board_messages(id)` ON DELETE SET NULL
- `uploaded_by` UUID FK -> `users(id)` ON DELETE SET NULL
- `original_filename` TEXT NOT NULL (sanitized display name <= 255 chars; NEVER used as disk path)
- `content_type` TEXT NOT NULL
- `size_bytes` BIGINT NOT NULL CHECK (`size_bytes > 0`)
- `sha256` TEXT NOT NULL
- `storage_key` TEXT UNIQUE NOT NULL (e.g. `<organization_id>/<attachment_id>`)
- `deleted_at` TIMESTAMPTZ
- `deleted_by` UUID FK -> `users(id)` ON DELETE SET NULL
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- CHECK (`(item_id IS NOT NULL) <> (board_message_id IS NOT NULL)`)
- Index on `(organization_id, item_id)` WHERE `item_id IS NOT NULL`
- Index on `(organization_id, board_message_id)` WHERE `board_message_id IS NOT NULL`

### Event & Notification Type Extensions
Extend `CHECK` constraints on `notifications.event_type`, `notification_preferences.event_type`, and `organization_events.event_type` to include:
- `'item.mentioned'`
- `'board.message_posted'`

## 3. Core Workflow Rules & Invariants

1. **Immutable Audit Logging for Safety / Abuse / HR Compliance:**
   - Creating a comment (`POST /api/v1/items/:id/comments`) or board message (`POST /api/v1/boards/:id/messages`) inserts a `created` row into `communication_revisions` in the **same SQL transaction**.
   - Editing (`PATCH /api/v1/comments/:id` or `PATCH /api/v1/board-messages/:id`) is allowed ONLY for the original author (and rejected with `409 Conflict` if already soft-deleted), updates `body` + `edited_at = now()`, and appends an `edited` revision capturing exact `previous_body` and `new_body` in the same transaction.
   - Deleting (`DELETE /api/v1/comments/:id` or `DELETE /api/v1/board-messages/:id`) is allowed for the author, org `owner`, org `admin` with board access, or a leader/co-manager of a restricted board's allowed team. It **soft-deletes** (`deleted_at = now()`, `deleted_by = auth.user_id`) and appends a `deleted` revision capturing `previous_body` and optional `reason` — returning `204 No Content`.
   - **Normal Views Redact Soft-Deleted Content:** `GET /api/v1/items/:id/comments` and `GET /api/v1/boards/:id/messages` return soft-deleted entries with `body: ""`, `is_deleted: true`, `deleted_at`, keeping thread continuity without revealing deleted text to general members.
   - **Card Hard-Delete Evidence Preservation:** Before `DELETE /api/v1/items/:id` deletes an item, any non-deleted `item_comments` on that item receive a `deleted` revision in `communication_revisions` with `reason = "parent_item_deleted"`, and any non-deleted `attachments` on that item are soft-deleted (`deleted_at = now()`, `deleted_by = auth.user_id`, `item_id` preserved via audit/metadata or cleared via `ON DELETE SET NULL` while blob stays intact on disk).
   - **Confidential Audit Access (`GET /api/v1/boards/:id/communication-audit`):**
     - Requires `ensure_board_access` AND `ensure_board_manage_access` (i.e., org `owner`, org `admin` who has access to that board, OR a leader/co-manager of a team assigned to a restricted board).
     - Therefore, a non-HR admin CANNOT read HR communication audit history, while org `owner` and HR Leads can inspect full `created`/`edited`/`deleted` history (including `previous_body`, `new_body`, actor name/email, timestamps, and soft-deleted attachment records).

2. **`@mentions` & Card Watchers (`item_watchers`):**
   - `POST /api/v1/items/:id/comments` and `POST /api/v1/boards/:id/messages` accept optional `mentioned_user_ids: Vec<Uuid>` and `mentioned_team_ids: Vec<Uuid>` (in addition to `body`).
   - **Confidentiality Guard on Mentions:** Before dispatching an `item.mentioned` notification to any user (directly mentioned or via a mentioned team), Rust verifies that recipient belongs to `auth.organization_id` AND has board access to `board_id` (`visibility = 'org'`, org `owner`, `board_teams`, or `board_members`) — outsiders are silently skipped (or rejected on explicit unauthorized `mentioned_user_ids`? Silently skipping team members without board access and validating explicit `mentioned_user_ids` against board access ensures confidential HR text NEVER leaks to unauthorized users!).
   - Commenting on an item or being assigned to an item auto-subscribes the user in `item_watchers` (`ON CONFLICT DO NOTHING`).
   - New comments notify: (a) explicitly mentioned authorized users (`item.mentioned`), and (b) remaining `item_watchers` + assignee/team leader (`item.comment_added`), deduplicated so no user receives two notifications for the same comment, and never notifying the commenter themselves.
   - Users can explicitly toggle watching via `POST /api/v1/items/:id/watch` and `DELETE /api/v1/items/:id/watch`.

3. **Board Discussion / Notes Feed (`board_messages`):**
   - Strictly gated by `ensure_board_access`.
   - Top-level messages may include an optional `title` and may be pinned/unpinned (`PATCH /api/v1/board-messages/:id` with `is_pinned` — allowed for board managers via `ensure_board_manage_access`).
   - Replies set `parent_message_id` pointing to a top-level message on the **same board** (single-level threading: replying to a reply returns `400 Bad Request`).
   - `POST /api/v1/board-messages/:id/promote` creates a new actionable card on the same board (using board default or specified `item_type`, `column_id`, `assignee_user_id`, `assignee_team_id`), sets `board_messages.promoted_item_id = new_item.id`, and returns `201 Created` (`409 Conflict` if already promoted or soft-deleted).

4. **Self-Hosted File & Screenshot Attachments (`attachments`):**
   - **Config (`AppConfig`):**
     - `UPLOAD_DIR` (optional, defaults to `./uploads` locally and `/app/uploads` in Docker Compose via persistent `ashlar_uploads` volume).
     - `MAX_UPLOAD_BYTES` (optional, defaults to `10_485_760` = 10 MiB; hard upper sanity bound `52_428_800` = 50 MiB).
   - **Rust `AttachmentStorage` trait (`LocalFsStorage` in M5):** Stores blobs at `<UPLOAD_DIR>/<organization_id>/<attachment_id>`, computes SHA-256 checksum, and never writes user-supplied filenames to the filesystem.
   - **Strict Allowlist Validation:**
     - Allowed MIME types: `image/png`, `image/jpeg`, `image/webp`, `image/gif`, `application/pdf`, `text/plain`, `text/csv`, `application/json`, `application/zip`.
     - Rejects empty files, files exceeding `MAX_UPLOAD_BYTES` (`413 Payload Too Large`), and disallowed MIME types (`400 Bad Request`, explicitly blocking `text/html`, `image/svg+xml`, scripts, and executables).
   - **Authenticated Serving:** `GET /api/v1/attachments/:id/download` requires `AuthUser` + `ensure_board_access`, sets `X-Content-Type-Options: nosniff`, `Cache-Control: private, max-age=3600`, and `Content-Disposition: inline` ONLY for safe raster images (`png`, `jpeg`, `webp`, `gif`) and `attachment` for all other types (PDF, CSV, TXT, JSON, ZIP).
   - **Audit-Safe Soft Delete:** `DELETE /api/v1/attachments/:id` (allowed for uploader or board manager) sets `deleted_at = now()`, `deleted_by = auth.user_id` — hiding the attachment from normal card/message listings while preserving the file & metadata for board audit review (`GET /api/v1/attachments/:id/download` returns `404` for regular users on soft-deleted attachments, and remains downloadable for authorized audit reviewers via `?include_deleted=true`).
   - **Demo Workspace Safety:** `"Ashlar Demo Studio"` seeds sample board notes, edited/reply comments, and a communication revision trail in PostgreSQL without requiring pre-populated files on disk (and demo resets clean up demo org attachment blobs safely inside `UPLOAD_DIR/<demo_org_id>`).

## 4. REST API v1 Additions

### Comments, Watchers & Audit History
- `PATCH /api/v1/comments/:id` — Edit own comment body (records immutable `edited` revision).
- `DELETE /api/v1/comments/:id` — Soft-delete comment with optional `{ reason }` body (records immutable `deleted` revision, returns `204`).
- `GET /api/v1/items/:id/watchers` & `POST /api/v1/items/:id/watch` & `DELETE /api/v1/items/:id/watch`
- `GET /api/v1/boards/:id/communication-audit?entity_type=...&entity_id=...&actor_user_id=...&after_seq=0&limit=50` — Returns immutable `communication_revisions` (plus optional soft-deleted attachments metadata) for authorized board audit reviewers.

### Board Discussion / Notes Feed
- `GET /api/v1/boards/:id/messages` — Lists top-level board messages (pinned first, then newest) with nested replies and attachment metadata.
- `POST /api/v1/boards/:id/messages` — Create a top-level note or reply (`parent_message_id`, optional `title`, `body`, `is_pinned`, `mentioned_user_ids`, `mentioned_team_ids`).
- `PATCH /api/v1/board-messages/:id` — Edit own message body (records revision) and/or toggle `is_pinned` (board manager).
- `DELETE /api/v1/board-messages/:id` — Soft-delete message with optional `{ reason }` (records revision, returns `204`).
- `POST /api/v1/board-messages/:id/promote` — Promotes a board discussion post into an actionable card on the same board.

### Attachments
- `GET /api/v1/items/:id/attachments` & `POST /api/v1/items/:id/attachments` (multipart/form-data)
- `GET /api/v1/board-messages/:id/attachments` & `POST /api/v1/board-messages/:id/attachments` (multipart/form-data)
- `GET /api/v1/attachments/:id/download` — Authenticated, board-access-checked file download (`?include_deleted=true` for authorized board audit reviewers).
- `DELETE /api/v1/attachments/:id` — Audit-safe soft-delete (`204 No Content`).
