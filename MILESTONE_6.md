# MILESTONE_6.md — Ashlar (`ashlar-pm`) Execution Slices

Ensure `main` includes the M5 hardening fixes (`6d632d8`) and branding integration (`bf5b68c`), then create branch `feat/milestone-6` and execute these slices sequentially. Run all verification checks in `AGENTS.md` before each commit.

- [ ] **Slice 1: Migration, Config, Secret Encryption & SSRF Validator**
  - Add pure-Rust TLS dependencies (`reqwest` with `rustls-tls`, `lettre` with `tokio1-rustls-tls`, `hmac`, `aes-gcm`, `url`) to `/backend/Cargo.toml`.
  - Add SQLx migration `0007_milestone_6.sql` creating `outbound_channels` and `outbound_deliveries` with all `CHECK` constraints and partial indexes.
  - Extend `AppConfig` (`PUBLIC_BASE_URL`, `ALLOW_INSECURE_WEBHOOKS`, optional `SMTP_HOST`/`SMTP_PORT`/`SMTP_USERNAME`/`SMTP_PASSWORD`/`SMTP_FROM`/`SMTP_TLS_MODE`) with fail-fast startup validation when `SMTP_HOST` is set without `SMTP_FROM` or with an invalid `SMTP_TLS_MODE`.
  - Implement AES-256-GCM secret encryption/decryption (key derived from `SESSION_SECRET`), URL masking, and strict SSRF URL/IP validation (Discord/Slack official prefixes, HTTPS enforcement, private/loopback/link-local/metadata IP blocking).
  - Add unit tests covering config parsing, secret round-trip + tamper rejection, URL masking, and SSRF allow/block cases.

- [ ] **Slice 2: Outbound Channels CRUD, Provider Formatters & Confidential Transactional Enqueue**
  - Implement `GET /api/v1/integrations/status`, org-wide `GET/POST /api/v1/outbound-channels`, board-scoped `GET/POST /api/v1/boards/:id/outbound-channels`, `PATCH/DELETE /api/v1/outbound-channels/:id`, and `POST /api/v1/outbound-channels/:id/test`.
  - Implement Discord Embed (`#D4AF37` brass accent), Slack Block Kit, and Generic JSON + `X-Ashlar-Signature-256` (HMAC-SHA256) formatters.
  - Wire transactional webhook enqueue into `emit_org_event_tx` with strict confidential-board routing (`visibility = 'restricted'` boards NEVER enqueue to org-wide channels) and ensure demo seeding skips outbound enqueue while `reset_demo` cleans up demo org channels/deliveries.
  - Add integration tests covering CRUD, one-time generic signing secret display, masked URLs, SSRF rejection, HR restricted-board isolation against non-HR admins, and non-leakage of HR events to org-wide channels.

- [ ] **Slice 3: Transactional Outbox Worker, Optional SMTP Delivery & Manual Retry**
  - Implement pluggable `WebhookTransport` (`ReqwestWebhookTransport` with DNS-resolution IP validation + `redirect::Policy::none()` + 10s timeout) and `EmailTransport` (`LettreEmailTransport`) traits plus in-memory test mocks.
  - Implement `process_due_deliveries` (`FOR UPDATE SKIP LOCKED`), background Tokio worker loop in `main.rs`, exponential backoff (`10s -> 30s -> 2m -> 10m -> dead_letter`), dead-lettering on deleted/disabled channels, and automatic wiping of `payload_encrypted` upon completion/dead-letter.
  - Wire optional SMTP into `InviteDelivery` (outbox-backed invite email) and `NotificationSink` (respecting `notification_preferences.email_enabled = true` inside the same SQL transaction).
  - Implement `GET /api/v1/outbound-deliveries` (restricted-board-filtered), `GET /api/v1/boards/:id/outbound-deliveries`, and `POST /api/v1/outbound-deliveries/:id/retry`.
  - Add offline integration tests verifying Discord/Slack/Generic delivery + HMAC signature verification, transient retry backoff + dead-lettering + manual retry, SMTP invite & `email_enabled` notification delivery + encrypted payload redaction, and HR delivery log isolation.

- [ ] **Slice 4: Frontend Integrations UI, Email Prefs Unlock & Compose/Env Updates**
  - Add an **Integrations** tab inside `WorkspaceSettingsModal` (visible to `owner`/`admin`): SMTP configuration status banner, org-wide webhook CRUD (Discord / Slack / Generic with inline setup hints and one-time HMAC signing secret copy modal), **"Send Test"** button with live result feedback, and recent delivery log with status badges & **Retry** action for `dead_letter` rows.
  - Add a **Board Webhooks** section/tab inside `BoardSettingsModal` (visible to authorized board managers) with board-scoped channel CRUD, test ping, delivery log, and an explicit privacy callout on `restricted` boards.
  - Unlock `email_enabled` toggles in the **Notifications** tab of `WorkspaceSettingsModal` (showing a helpful note when SMTP is not yet configured on the server).
  - Update `.env.example`, root `docker-compose.yml`, and `deploy/docker-compose.yml` with the optional `PUBLIC_BASE_URL`, `ALLOW_INSECURE_WEBHOOKS`, and `SMTP_*` environment variables.
