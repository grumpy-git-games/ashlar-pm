# MILESTONE_5.md — Ashlar (`ashlar-pm`) Execution Slices

Ensure `fix/m4-hardening` is merged to `main`, then create branch `feat/milestone-5` and execute these slices sequentially. Run all verification checks in `AGENTS.md` before each commit.

- [x] **Slice 1: Milestone 5 Migrations, Immutable Comment Audit History, `@mentions` & Watchers**
  - Add SQLx migration `0006_milestone_5.sql` creating `item_watchers`, `board_messages`, `communication_revisions` (with PostgreSQL `BEFORE UPDATE` immutability trigger), `attachments`, `item_comments` extensions (`edited_at`, `deleted_at`, `deleted_by`), and extended notification/event `CHECK` constraints (`item.mentioned`, `board.message_posted`).
  - Upgrade `item_comments` to log immutable `created`/`edited`/`deleted` revisions transactionally, add `PATCH /api/v1/comments/:id` (edit own comment), convert `DELETE /api/v1/comments/:id` to soft-delete (redacted tombstones in normal listings), and preserve comment delete revisions on `DELETE /api/v1/items/:id`.
  - Implement `item_watchers` (`GET/POST/DELETE`), board-access-validated `@mentions` (`mentioned_user_ids`, `mentioned_team_ids`) with deduplicated calm notifications, and `GET /api/v1/boards/:id/communication-audit` gated by `ensure_board_access` + `ensure_board_manage_access`.
  - Add integration tests proving edit/delete history preservation, card-delete evidence preservation, DB trigger immutability, `@mention` confidential-board safety, and HR audit isolation against non-HR admins.

- [x] **Slice 2: Calm Board Discussion / Notes Feed (`board_messages`)**
  - Implement `GET/POST /api/v1/boards/:id/messages`, `PATCH/DELETE /api/v1/board-messages/:id` (with immutable `communication_revisions`, pinning for board managers, and single-level replies), and `POST /api/v1/board-messages/:id/promote` (one-click turn discussion post into a board card).
  - Emit `board.message_posted` and `item.mentioned` notifications/events respecting board confidentiality and user preferences.
  - Extend `"Ashlar Demo Studio"` seed with sample board notes, threaded replies, and an edited comment revision trail across Game Dev and HR boards; add full integration tests.

- [x] **Slice 3: Self-Hosted File & Screenshot Attachments (`attachments`)**
  - Enable `axum`'s `multipart` feature, add `UPLOAD_DIR` and `MAX_UPLOAD_BYTES` to `AppConfig` / `.env.example` / `docker-compose.yml` (`ashlar_uploads` volume), and implement the thin `AttachmentStorage` trait (`LocalFsStorage` using UUID disk keys + SHA-256 checksums).
  - Implement `GET/POST /api/v1/items/:id/attachments`, `GET/POST /api/v1/board-messages/:id/attachments`, authenticated `GET /api/v1/attachments/:id/download` (`X-Content-Type-Options: nosniff`, safe MIME allowlist blocking HTML/SVG/executables), and audit-safe soft-delete `DELETE /api/v1/attachments/:id`.
  - Add integration tests verifying MIME/size rejection (`400`/`413`), path-traversal safety, confidential HR attachment download blocking, and audit-safe soft-delete preservation.

- [ ] **Slice 4: Frontend Board Discussion, Rich Comments, Attachments & Audit Log Viewer**
  - Add a **Discussion / Notes** drawer or board tab (`BoardDiscussionDrawer.tsx`) with pinned notes, threaded replies, safe Markdown rendering (no raw HTML), `@mention` autocomplete, edit/soft-delete with `(edited)` / `[Message removed]` indicators, attachment uploads/previews, and one-click **"Turn into Card"**.
  - Upgrade `ItemModal` with editable comments, Watch/Unwatch toggle, `@mention` picker, and a drag-and-drop/file-picker **Attachments** section (inline thumbnails for images, download links for PDFs/logs, soft-delete).
  - Add a **Communication Audit Log** tab inside `BoardSettingsModal` (visible to authorized board managers/owners) displaying the immutable revision timeline (`created` / `edited` before→after / `deleted` snapshots & actors) for safety/abuse/HR review.
