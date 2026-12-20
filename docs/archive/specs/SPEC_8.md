# SPEC_8.md — Ashlar (`ashlar-pm`) Milestone 8 Specification (v1.0 Production Readiness)

## 1. Goals & Philosophy
Milestone 8 prepares Ashlar (`ashlar-pm`) for **self-hosted v1.0 production deployment** by closing the remaining operational, account-security, compliance, and CI gaps — while strictly adhering to `AGENTS.md`: minimal complexity, explicit SQL queries, deterministic Rust + PostgreSQL enforcement, zero external auth/export SaaS dependencies, and strict tenant + confidential HR board isolation.

Key capabilities:
1. **Account Security & Password Lifecycle:** Profile display-name editing, self-service change password (revoking other sessions), one-time SHA-256 password reset via M6 SMTP outbox **plus** Owner-assisted one-time reset links for zero-SMTP studios, active session inspection & revocation ("Sign out all other devices"), login/reset brute-force rate limiting, and HTTPS-aware `Secure` session cookies.
2. **Compliance & Board Data Exports (CSV & JSON):** Authenticated, confidentiality-enforced CSV (formula-injection neutralized) and JSON exports for any accessible board's cards/metadata **and** for HR/safety `communication_revisions` + soft-deleted attachment audit trails.
3. **Production CI & Self-Hosted Documentation:** GitHub Actions CI (`.github/workflows/ci.yml`) enforcing all `AGENTS.md` checks (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` against Postgres 16, `npm run typecheck && npm run build`, and multi-stage `deploy/Dockerfile` build) plus a clean root `README.md` showcasing Ashlar's light/dark brand banners and deployment guide.

---

## 2. Configuration Additions (`AppConfig`, `.env.example`, Compose)

- **`COOKIE_SECURE`** (optional boolean: `"true"` | `"false"`):
  - When unset or empty, automatically defaults to `true` if `PUBLIC_BASE_URL` starts with `https://`, and `false` otherwise (so local `http://localhost:8080` dev works seamlessly while HTTPS production deployments automatically set `Secure` cookies).
  - Invalid non-boolean values fail fast at startup.
- Update `.env.example`, root `docker-compose.yml`, and `deploy/docker-compose.yml` to document `COOKIE_SECURE` cleanly.

---

## 3. Database Schema Additions (`0008_milestone_8.sql`)

### `sessions` Extensions
- `id` UUID UNIQUE NOT NULL DEFAULT `gen_random_uuid()` (safe public identifier for listing/revoking sessions — `token_hash` is NEVER exposed by any API!)
- `user_agent` TEXT (nullable, sanitized & truncated <= 200 chars at login/register/accept-invite)
- `ip_address` TEXT (nullable, derived from `ConnectInfo` / trusted proxy header when `TRUST_PROXY_HEADERS=true`, truncated <= 64 chars)
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- `last_seen_at` TIMESTAMPTZ NOT NULL DEFAULT now()

### `password_reset_tokens` (One-Time SHA-256 Hashed Reset Tokens)
- `id` UUID PK
- `user_id` UUID NOT NULL FK -> `users(id)` ON DELETE CASCADE
- `token_hash` TEXT UNIQUE NOT NULL (SHA-256 lowercase hex of 32-byte random token; plaintext token is NEVER stored in PostgreSQL)
- `created_by_user_id` UUID FK -> `users(id)` ON DELETE SET NULL (`NULL` for self-service forgot-password; org manager ID for owner-assisted reset link)
- `expires_at` TIMESTAMPTZ NOT NULL (1-hour TTL)
- `used_at` TIMESTAMPTZ
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- Index on `(user_id, expires_at DESC)`

---

## 4. Core Security, Export & CI Invariants

### 1. Password Lifecycle & Brute-Force Rate Limiting
- **Rate Limiting (`rate_limit.rs`):**
  - Reuse the existing sliding-window limiter pattern (`IntakeRateLimiter` / generalized `SlidingWindowRateLimiter`) with separate buckets for:
    - `POST /api/v1/auth/login`: max `15` attempts per `300s` per client IP AND max `10` attempts per `300s` per normalized email -> `429 Too Many Requests`.
    - `POST /api/v1/auth/register`: max `10` attempts per `300s` per client IP -> `429 Too Many Requests`.
    - `POST /api/v1/auth/forgot-password`: max `5` attempts per `900s` per client IP AND max `5` attempts per `900s` per normalized email -> `429 Too Many Requests`.
    - `POST /api/v1/auth/reset-password`: max `10` attempts per `900s` per client IP -> `429 Too Many Requests`.
  - Extract client IP using the exact same trusted-proxy helper as M2 Intake (`ConnectInfo<SocketAddr>` by default; only honor `X-Forwarded-For` / `X-Real-IP` when `TRUST_PROXY_HEADERS=true`).
  - Expose configurable rate-limiter constructor hooks on `AppState` so integration tests can verify `429` behavior deterministically without polluting other tests.
- **Profile & Change Password:**
  - `PATCH /api/v1/auth/profile` (`{ display_name }`): trims and validates `1..=100` chars; updates `users.display_name` and returns updated `UserSummary`.
  - `POST /api/v1/auth/change-password` (`{ current_password, new_password, revoke_other_sessions?: bool }`):
    - Rejects demo user accounts (`is_demo_email(&auth.email)` when `state.seed_demo_data` is `true`) with `403 Forbidden` so local evaluation sandbox credentials cannot be broken.
    - Validates `new_password` (`8..=128` chars, distinct from `current_password`), verifies `current_password` via Argon2id (`401 Unauthorized` on mismatch), updates `users.password_hash` with Argon2id, and when `revoke_other_sessions.unwrap_or(true)` is true, executes `DELETE FROM sessions WHERE user_id = $1 AND token_hash <> $2`.
- **Self-Service Password Reset (Zero Enumeration):**
  - `POST /api/v1/auth/forgot-password` (`{ email }`):
    - Always returns `200 OK` `{ status: "accepted", smtp_configured: bool }` regardless of whether the email exists or is a demo account (preventing user-email enumeration!).
    - When SMTP is configured (`state.smtp_config.is_some() || state.email_transport.is_some()`) AND user exists AND is not a demo account: inside a single SQL transaction, revokes any unused prior `password_reset_tokens` for that user (`UPDATE password_reset_tokens SET used_at = now() WHERE user_id = $1 AND used_at IS NULL`), inserts a new 1-hour SHA-256 hashed token, and enqueues an AES-256-GCM encrypted `smtp_email` (`event_type = "auth.password_reset"`) with `{PUBLIC_BASE_URL}/?reset=<plaintext_token>` via `enqueue_smtp_email_tx` (whose `payload_encrypted` is automatically wiped to `NULL` by M6's worker upon delivery/dead-letter!).
- **Owner-Assisted Password Reset Link (Zero-SMTP Self-Hosted Fallback):**
  - `POST /api/v1/org/members/:user_id/password-reset-link`:
    - Requires `auth.require_org_admin()`.
    - Verifies target `user_id` belongs to `auth.organization_id`, is not the caller themselves (use Change Password), and is not a demo account (`403 Forbidden`).
    - Role hierarchy guard: a non-owner `admin` can ONLY generate reset links for `member` accounts (never for an `owner` or another `admin` -> `403 Forbidden`). An `owner` can generate reset links for any non-self org member.
    - Revokes prior unused reset tokens for `target_user_id`, inserts a 1-hour SHA-256 hashed token with `created_by_user_id = Some(auth.user_id)`, and returns `201 Created` `{ reset_path: "/?reset=<plaintext_token>", expires_at }` **once** (never stored in `organization_events` or logs!).
- **Complete Password Reset:**
  - `POST /api/v1/auth/reset-password` (`{ token, new_password }`):
    - Validates `new_password` (`8..=128` chars) and non-empty `token`.
    - Inside a SQL transaction, claims `SELECT id, user_id FROM password_reset_tokens WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now() FOR UPDATE` (returns `400 Bad Request` `"invalid or expired password reset token"` if missing/expired/used).
    - Marks `used_at = now()`, updates `users.password_hash` with Argon2id, and terminates **ALL** active sessions (`DELETE FROM sessions WHERE user_id = $1`). Returns `200 OK` `{ status: "password_reset" }`.

### 2. Active Session Management & Cookie Hardening
- **`GET /api/v1/auth/sessions`:** Returns caller's non-expired sessions ordered by `last_seen_at DESC`: `{ id, user_agent, ip_address, created_at, last_seen_at, expires_at, is_current }` (strictly zero `token_hash`).
- **`DELETE /api/v1/auth/sessions/:id`:** Deletes session `WHERE id = $1 AND user_id = $2` (`204 No Content`, or `404 Not Found` if not found / belongs to another user).
- **`POST /api/v1/auth/sessions/revoke-others`:** Deletes `WHERE user_id = $1 AND token_hash <> $2`, returning `200 OK` `{ revoked_count }`.
- **Session Metadata & Maintenance:**
  - Populate `user_agent` and `ip_address` on `register`, `login`, and `accept_invite` session inserts.
  - In `AuthUser` extractor, throttle `last_seen_at` updates (`UPDATE sessions SET last_seen_at = now() WHERE token_hash = $1 AND last_seen_at < now() - interval '5 minutes'`) to avoid per-request write amplification.
  - Background worker in `main.rs` periodically prunes expired sessions and expired/used reset tokens older than 24 hours.
- **Secure Cookie Flag:**
  - `build_session_cookie` and `build_clear_session_cookie` include `; Secure` when `state.cookie_secure` is `true` (keeping `HttpOnly; SameSite=Lax; Path=/`).

### 3. Compliance & Board Data Exports (CSV & JSON)
- **CSV Formula-Injection Neutralization (`sanitize_csv_cell`):**
  - Any CSV cell value whose trimmed/leading character starts with `=`, `+`, `-`, `@`, `\t`, or `\r` MUST be prefixed with a single quote (`'`) before RFC-4180 quoting so spreadsheets (Excel / LibreOffice / Google Sheets) cannot execute formulas from user-entered card titles, descriptions, or abusive comments!
  - All export responses set `X-Content-Type-Options: nosniff`, `Cache-Control: no-store`, and `Content-Disposition: attachment; filename="<sanitized-name>"`.
- **Board Data Export (`GET /api/v1/boards/:id/export?format=csv|json&include_archived=false`):**
  - Requires `AuthUser` + `ensure_board_access` (confidential HR boards return `404` to non-members/non-HR admins!).
  - Supports `format=csv` (default `json` or explicit `csv`/`json`; invalid format returns `400 Bad Request`).
  - Exports board metadata + items with resolved column name, sprint name, assignee display name/email, team name, parent card title, priority, severity, build version, story points, deal value/contact, due date, feedback count, archived/completed/created timestamps, and serialized custom fields.
- **HR / Safety Communication Audit Export (`GET /api/v1/boards/:id/communication-audit/export?format=csv|json&entity_type=...&actor_user_id=...`):**
  - Requires `ensure_board_access` AND `ensure_board_manage_access` (exact same confidentiality & RBAC barrier as the audit log viewer!).
  - Exports up to `10_000` immutable revisions (newest first) + soft-deleted attachment records (`id`, `original_filename`, `content_type`, `size_bytes`, `sha256`, `deleted_at`, `deleted_by`) in formula-safe CSV or structured JSON.

### 4. GitHub Actions CI & Self-Hosted Documentation
- **`.github/workflows/ci.yml`:**
  - Triggered on `push` to `main` and `pull_request`.
  - **Job 1 (`backend`):** Postgres 16 service container, runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` (`TEST_DATABASE_URL` pointing to Postgres 16 service).
  - **Job 2 (`frontend`):** Node 22, runs `npm ci`, `npm run typecheck`, `npm run build`.
  - **Job 3 (`docker`):** Runs `docker build -f deploy/Dockerfile .` verifying the production multi-stage image builds cleanly.
- **Root `README.md`:**
  - Displays Ashlar's adaptive dark/light branding banner (`<picture>` referencing `docs/branding/ashlar-banner-dark.jpg` and `docs/branding/ashlar-banner-light.jpg`).
  - Concise feature overview, Docker Compose quick start, environment variable reference, security & HR confidentiality highlights, and local development instructions.
