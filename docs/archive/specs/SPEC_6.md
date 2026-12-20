# SPEC_6.md — Ashlar (`ashlar-pm`) Milestone 6 Specification

## 1. Goals & Philosophy
Milestone 6 activates Ashlar's channel-agnostic notification and invitation boundaries (`NotificationSink`, `InviteDelivery`, `organization_events`, and `notification_preferences.email_enabled`) with **real outbound delivery** — **Discord**, **Slack**, **Generic HMAC-SHA256 Webhooks**, and **optional SMTP email** — backed by a **PostgreSQL transactional outbox**.

Strict adherence to `AGENTS.md` principles:
- **Zero Bots, Zero External Brokers:** Teams connect Discord or Slack in 30 seconds by pasting an Incoming Webhook URL (no Discord bot hosting, no Gateway WebSockets, no Slack OAuth app). PostgreSQL (`FOR UPDATE SKIP LOCKED`) is the sole outbox queue.
- **Pure-Rust TLS:** Use `reqwest` (`rustls-tls`) and `lettre` (`tokio1-rustls-tls`) with zero OpenSSL system dependency friction.
- **Deterministic Offline Testing:** Thin `WebhookTransport` and `EmailTransport` traits allow integration tests to inject in-memory mock transports with zero live network calls.
- **Confidential HR Privacy & Secret Hygiene:** Encrypted webhook/signing secrets at rest, strict SSRF + DNS-rebinding guards, zero leakage of restricted/HR board events to org-wide channels, and zero unencrypted invite tokens persisted in delivery logs.

---

## 2. Configuration Additions (`AppConfig`, `.env.example`, Compose)

All Milestone 6 environment variables are **optional** with safe defaults so existing deployments continue working unchanged:

- **`PUBLIC_BASE_URL`** (optional, default `http://localhost:8080`):
  - Base URL prepended to `action_path` and `invite_path` in Discord/Slack embeds, webhook payloads, and SMTP emails (trailing `/` trimmed; must start with `http://` or `https://`).
- **`ALLOW_INSECURE_WEBHOOKS`** (optional boolean, default `false` — strictly `== "true"`):
  - Keep `false` in production. When `false`, webhook URLs must use `https://` and non-private/non-loopback hosts. Only set `true` in local development/testing harnesses targeting local webhook receivers.
- **Optional SMTP Settings** (disabled cleanly whenever `SMTP_HOST` is unset or empty):
  - `SMTP_HOST` (optional string)
  - `SMTP_PORT` (optional `u16`, default `587`)
  - `SMTP_USERNAME` (optional string)
  - `SMTP_PASSWORD` (optional string — **never** logged or returned by any API)
  - `SMTP_FROM` (required at startup if `SMTP_HOST` is set; must be a valid email / mailbox string)
  - `SMTP_TLS_MODE` (optional: `starttls` | `tls` | `none`, default `starttls`; invalid values fail fast at startup)

Update `.env.example`, root `docker-compose.yml`, and `deploy/docker-compose.yml` to document and pass through these optional environment variables safely (never committing real credentials).

---

## 3. Database Schema Additions (`0007_milestone_6.sql`)

### `outbound_channels` (Org-Wide & Board-Scoped Webhook Subscriptions)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `board_id` UUID FK -> `boards(id)` ON DELETE CASCADE
  - `NULL` = org-wide channel (**strictly limited to `visibility = 'org'` boards and org-level events**).
  - Non-`NULL` = board-scoped channel (**the only way a `visibility = 'restricted'` confidential/HR board can emit outbound webhooks**).
- `name` TEXT NOT NULL CHECK (`char_length(name) >= 1 AND char_length(name) <= 100`)
- `provider` TEXT NOT NULL CHECK (`provider IN ('discord', 'slack', 'generic')`)
- `target_url_encrypted` BYTEA NOT NULL (AES-256-GCM `nonce (12 bytes) || ciphertext`, key derived via `SHA-256("ashlar-m6-secret-v1:" || SESSION_SECRET)`)
- `target_url_masked` TEXT NOT NULL (safe display preview, e.g. `https://discord.com/api/webhooks/1234…abcd`)
- `signing_secret_encrypted` BYTEA (nullable; used by `generic` provider for `X-Ashlar-Signature-256` HMAC-SHA256 header)
- `event_types` TEXT[] NOT NULL CHECK (`cardinality(event_types) >= 1`)
  - Valid values: `'org.invite_created'` (org-wide channels only), `'team.task_unassigned'`, `'item.assigned'`, `'team.leader_assigned'`, `'item.comment_added'`, `'item.mentioned'`, `'board.message_posted'`.
- `is_enabled` BOOLEAN NOT NULL DEFAULT `true`
- `created_by` UUID FK -> `users(id)` ON DELETE SET NULL
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- `updated_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- Index on `(organization_id, board_id)` WHERE `is_enabled = true`

### `outbound_deliveries` (PostgreSQL Transactional Outbox & Delivery Audit Log)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `board_id` UUID FK -> `boards(id)` ON DELETE SET NULL
- `channel_id` UUID FK -> `outbound_channels(id)` ON DELETE SET NULL
- `delivery_kind` TEXT NOT NULL CHECK (`delivery_kind IN ('webhook', 'smtp_email')`)
- `event_type` TEXT NOT NULL (any `VALID_ORG_EVENT_TYPES` or `'channel.test'`)
- `recipient_summary` TEXT NOT NULL (safe masked display string, e.g. `#dev-alerts (discord)` or `a***@example.com` — never raw webhook URLs or invite tokens)
- `payload` JSONB (non-sensitive pre-rendered webhook payload; `NULL` for `smtp_email`)
- `payload_encrypted` BYTEA (AES-256-GCM encrypted JSON for `smtp_email` jobs containing `{ to, subject, text_body }`, protecting invite links/email content while queued; **wiped to `NULL`** once status reaches `'delivered'` or `'dead_letter'`)
- `status` TEXT NOT NULL CHECK (`status IN ('pending', 'delivered', 'failed', 'dead_letter')`) DEFAULT `'pending'`
- `attempt_count` INTEGER NOT NULL DEFAULT `0`
- `max_attempts` INTEGER NOT NULL DEFAULT `5`
- `next_attempt_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- `last_http_status` INTEGER
- `last_error` TEXT (sanitized, truncated <= 500 chars; never includes webhook URLs, tokens, or SMTP passwords)
- `delivered_at` TIMESTAMPTZ
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- Index on `(status, next_attempt_at)` WHERE `status IN ('pending', 'failed')`
- Index on `(organization_id, created_at DESC)`
- Index on `(channel_id, created_at DESC)` WHERE `channel_id IS NOT NULL`

---

## 4. Core Rules, Security & Delivery Invariants

### 1. Confidential Board & RBAC Isolation
- **Org-Wide Channels (`board_id IS NULL`):**
  - Managed only by org `owner` or `admin` (`require_admin_or_owner`).
  - When `emit_org_event_tx` enqueues matching webhook deliveries:
    - Inspect `payload["board_id"]` (if present) and query `boards.visibility`.
    - If `visibility = 'restricted'`, **NEVER** enqueue to any org-wide channel (`board_id IS NULL`). Only enqueue to enabled channels whose `channel.board_id = board_id` and whose `event_types` include `event_type`.
    - If `visibility = 'org'`, enqueue to enabled channels matching `channel.board_id = board_id` OR `channel.board_id IS NULL`.
    - Org-level events with no `board_id` (e.g., `org.invite_created`, `team.leader_assigned`) match only enabled org-wide channels (`board_id IS NULL`).
- **Board-Scoped Channels (`board_id IS NOT NULL`):**
  - Requires `ensure_board_access` AND `ensure_board_manage_access` (org `owner`, org `admin` with access to that board, or leader/co-manager of an allowed team on a restricted board).
  - Therefore, a non-HR `admin` receives `404 Not Found` and CANNOT view, create, edit, test, delete, or read delivery logs for an HR board's webhooks.
  - `org.invite_created` is rejected (`400 Bad Request`) on board-scoped channels.
- **Delivery Log Isolation:**
  - `GET /api/v1/outbound-deliveries` (org-level, `owner`/`admin`) filters out any delivery row whose `board_id` belongs to a `restricted` board that the caller does not have access to (`ensure_board_access` semantics).
  - `GET /api/v1/boards/:id/outbound-deliveries` requires `ensure_board_access` AND `ensure_board_manage_access`.

### 2. SSRF & DNS-Rebinding Protection
- **On Channel Create/Update (`validate_outbound_url`):**
  - Parse strictly with `url::Url`; reject credentials (`user:pass@host`) and non-`https` schemes (unless `ALLOW_INSECURE_WEBHOOKS=true` permits `http`).
  - Provider prefix rules (enforced when `ALLOW_INSECURE_WEBHOOKS=false`):
    - `discord`: host must be `discord.com`, `discordapp.com`, `ptb.discord.com`, or `canary.discord.com`, and path must start with `/api/webhooks/`.
    - `slack`: host must be `hooks.slack.com`, and path must start with `/services/`.
  - Reject `localhost`, `*.localhost`, `*.local`, `*.internal`, and IP literals in loopback (`127.0.0.0/8`, `::1`), RFC1918 private (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), link-local / cloud metadata (`169.254.0.0/16`, `fe80::/10`), CGNAT (`100.64.0.0/10`), IPv6 unique-local (`fc00::/7`), multicast, or unspecified (`0.0.0.0`, `::`).
- **At Delivery Time (Live `ReqwestWebhookTransport`):**
  - Resolve destination host with `tokio::net::lookup_host` and validate **every** returned `IpAddr` against the same non-private/non-loopback/non-link-local blocklist (unless `ALLOW_INSECURE_WEBHOOKS=true`) before sending.
  - Configure `reqwest::Client` with `redirect::Policy::none()` and a hard `10s` timeout so a public endpoint cannot 302-redirect into internal/metadata networks.

### 3. Provider Payload Formats & Signing
- **Discord (`provider = "discord"`):**
  - JSON `{ "username": "Ashlar", "embeds": [{ "title": ..., "description": ..., "url": "<PUBLIC_BASE_URL><action_path>", "color": 13938487, "fields": [...], "footer": { "text": "Ashlar • <event_type>" }, "timestamp": ... }] }` (`13938487` = `#D4AF37` brass accent).
- **Slack (`provider = "slack"`):**
  - JSON `{ "text": "<fallback summary>", "blocks": [{ "type": "header", ... }, { "type": "section", ... }, { "type": "context", ... }] }` with clickable link to `<PUBLIC_BASE_URL><action_path>`.
- **Generic (`provider = "generic"`):**
  - Structured JSON `{ "id": "<delivery_id>", "event_type": ..., "organization_id": ..., "board_id": ..., "timestamp": ..., "summary": ..., "url": ..., "data": <sanitized event payload> }`.
  - Signed with HMAC-SHA256 over the exact UTF-8 JSON request body bytes:
    - Header `X-Ashlar-Event: <event_type>`
    - Header `X-Ashlar-Delivery: <delivery_id>`
    - Header `X-Ashlar-Signature-256: sha256=<lowercase_hex>`
  - When creating a `generic` channel, if no `signing_secret` is supplied, Rust generates a random 32-byte hex secret, stores it AES-256-GCM encrypted, and returns `plaintext_signing_secret` **once** in the `201 Created` response (never returned again in `GET`/`PATCH`).

### 4. Transactional Outbox & Retry Worker
- **Transactional Enqueue:**
  - Webhook deliveries are inserted into `outbound_deliveries` inside the **same SQL transaction** as `emit_org_event_tx`.
  - SMTP notification emails are inserted into `outbound_deliveries` inside the **same SQL transaction** as `InAppDbSink` when SMTP is configured AND the recipient has `notification_preferences.email_enabled = true` for that `event_type`.
  - SMTP organization invite emails are inserted into `outbound_deliveries` inside `create_invite` when SMTP is configured (replacing `NoopInviteDelivery` with an outbox-backed `OutboxInviteDelivery` while keeping `NoopInviteDelivery` when SMTP is unconfigured).
- **Worker Processing (`process_due_deliveries`):**
  - Claims due rows via `SELECT ... FROM outbound_deliveries WHERE status IN ('pending', 'failed') AND next_attempt_at <= now() ORDER BY next_attempt_at ASC LIMIT 20 FOR UPDATE SKIP LOCKED`.
  - Background Tokio loop polls every 2 seconds (plus clean shutdown via cancellation/abort) when server runs; tests invoke `process_due_deliveries(&state)` directly for instant deterministic execution.
  - If a webhook delivery's channel was deleted (`channel_id IS NULL`) or disabled (`is_enabled = false`), mark `dead_letter` (`last_error = "channel deleted or disabled"`).
  - On transport success (`2xx` HTTP or SMTP accepted): set `status = 'delivered'`, `delivered_at = now()`, `last_http_status`, `last_error = NULL`, and wipe `payload_encrypted = NULL`.
  - On failure: increment `attempt_count`, record sanitized `last_error` and `last_http_status`.
    - Retry backoff schedule: attempt 1 -> `+10s`, attempt 2 -> `+30s`, attempt 3 -> `+120s`, attempt 4 -> `+600s`.
    - When `attempt_count >= max_attempts` (or permanent `4xx` except `408`/`429`): set `status = 'dead_letter'` and wipe `payload_encrypted = NULL`.
- **Manual Retry:** `POST /api/v1/outbound-deliveries/:id/retry` allows authorized managers to re-queue a `dead_letter` **webhook** delivery (`status = 'pending'`, `attempt_count = 0`, `next_attempt_at = now()`). Dead-lettered `smtp_email` jobs whose `payload_encrypted` was wiped return `409 Conflict` (cannot replay redacted invite/email secrets).
- **Demo Workspace Safety:** `seed_demo_workspace_if_needed` does NOT enqueue live deliveries (demo seeding skips outbound enqueue), and `reset_demo` deletes all `outbound_channels` and `outbound_deliveries` for the demo org.

---

## 5. REST API v1 Additions

### Outbound Status & Channels
- `GET /api/v1/integrations/status` (authenticated) — Returns `{ smtp_configured: bool, public_base_url: String, allow_insecure_webhooks: bool }` (strictly zero secrets).
- `GET /api/v1/outbound-channels` (`owner`/`admin`) — Lists org-wide channels (`board_id IS NULL`) with `target_url_masked` and `has_signing_secret` (never plaintext URL/secret).
- `POST /api/v1/outbound-channels` (`owner`/`admin`) — Creates an org-wide channel; returns `201 Created` (includes one-time `plaintext_signing_secret` for `generic` channels).
- `GET /api/v1/boards/:id/outbound-channels` (`ensure_board_access` + `ensure_board_manage_access`) — Lists channels scoped to `:id`.
- `POST /api/v1/boards/:id/outbound-channels` (`ensure_board_access` + `ensure_board_manage_access`) — Creates a board-scoped channel for `:id`.
- `PATCH /api/v1/outbound-channels/:id` (org `owner`/`admin` for org-wide; `ensure_board_access` + `ensure_board_manage_access` for board-scoped) — Updates `name`, `target_url` (re-validated & re-encrypted), `event_types`, `is_enabled`, or rotates `signing_secret`.
- `DELETE /api/v1/outbound-channels/:id` (same RBAC) — Deletes the channel (`204 No Content`), preserving historical deliveries with `channel_id = NULL`.
- `POST /api/v1/outbound-channels/:id/test` (same RBAC) — Enqueues a `'channel.test'` delivery and immediately attempts one delivery pass, returning the resulting `OutboundDelivery` record (`200 OK`) so the user gets instant feedback in the UI.

### Delivery Audit Logs & Retry
- `GET /api/v1/outbound-deliveries?channel_id=...&status=...&limit=50` (`owner`/`admin`) — Lists recent deliveries for the org, excluding restricted boards the caller cannot access.
- `GET /api/v1/boards/:id/outbound-deliveries?channel_id=...&status=...&limit=50` (`ensure_board_access` + `ensure_board_manage_access`) — Lists recent deliveries scoped to board `:id`.
- `POST /api/v1/outbound-deliveries/:id/retry` (matching org or board manager RBAC) — Re-queues a `dead_letter` webhook delivery (`200 OK`).
