# MILESTONE_8.md — Ashlar (`ashlar-pm`) Execution Slices (v1.0 Production Readiness)

Ensure `main` includes the M7 hardening fixes (`cda3e7b`), then create branch `feat/milestone-8` and execute these slices sequentially. Run all verification checks in `AGENTS.md` (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and `npm run typecheck && npm run build`) before each commit.

- [x] **Slice 1: Migration, Secure Cookies, Auth Rate Limiting & Active Session Management**
  - Add SQLx migration `0008_milestone_8.sql` extending `sessions` (`id`, `user_agent`, `ip_address`, `created_at`, `last_seen_at`) and creating `password_reset_tokens`.
  - Add `COOKIE_SECURE` to `AppConfig` (auto-defaulting from `PUBLIC_BASE_URL.starts_with("https://")`, overridable via env), update `build_session_cookie` / `build_clear_session_cookie`, and update `.env.example`, root `docker-compose.yml`, and `deploy/docker-compose.yml`.
  - Add brute-force sliding-window rate limiting on `login`, `register`, `forgot-password`, and `reset-password` (reusing trusted client IP extraction respecting `TRUST_PROXY_HEADERS`).
  - Implement `PATCH /api/v1/auth/profile`, `GET /api/v1/auth/sessions` (never exposing `token_hash`), `DELETE /api/v1/auth/sessions/:id`, `POST /api/v1/auth/sessions/revoke-others`, throttled `last_seen_at` updates, and expired session/reset-token cleanup in the background worker.
  - Add integration tests verifying `COOKIE_SECURE`, auth `429` rate limiting, session listing/revocation isolation across users, and `revoke-others`.

- [x] **Slice 2: Change Password, SMTP Forgot/Reset Password & Owner-Assisted Reset Links**
  - Implement `POST /api/v1/auth/change-password` (Argon2id verification, revoking other sessions, blocking demo sandbox account).
  - Implement `POST /api/v1/auth/forgot-password` (zero account enumeration, revoking prior unused reset tokens, enqueuing AES-256-GCM encrypted `auth.password_reset` SMTP email via M6 outbox when SMTP is configured).
  - Implement `POST /api/v1/org/members/:user_id/password-reset-link` (Owner-assisted 1-hour one-time reset link for zero-SMTP studios, enforcing strict role hierarchy so Admins cannot reset Owners or other Admins, and never persisting plaintext tokens).
  - Implement `POST /api/v1/auth/reset-password` (atomic single-use SHA-256 token claim, Argon2id update, revoking ALL active sessions).
  - Add integration tests covering change password + session revocation, zero-enumeration forgot-password + encrypted SMTP delivery + payload wipe, single-use/expiry reset enforcement, role hierarchy on owner-assisted reset links, and demo-account guard.

- [x] **Slice 3: Compliance & Board Data Exports (Formula-Safe CSV & JSON)**
  - Implement RFC-4180 CSV writer helper with strict CSV formula-injection neutralization (`=`, `+`, `-`, `@`, `\t`, `\r` prefixed with `'`) and unit tests.
  - Implement `GET /api/v1/boards/:id/export?format=csv|json&include_archived=false` gated by `ensure_board_access`, returning resolved card/board data with `Content-Disposition: attachment`, `X-Content-Type-Options: nosniff`, and `Cache-Control: no-store`.
  - Implement `GET /api/v1/boards/:id/communication-audit/export?format=csv|json&entity_type=...&actor_user_id=...` strictly gated by `ensure_board_access` + `ensure_board_manage_access`, exporting immutable revisions and soft-deleted attachment metadata.
  - Add integration tests verifying CSV formula neutralization, JSON/CSV structure, tenant isolation, and HR confidential board export blocking (`404`) for non-HR admins.

- [x] **Slice 4: Frontend Account Security, Reset Flow, Export UI, GitHub Actions CI & `README.md`**
  - Create `AccountSecurityModal.tsx` (accessible from `TopBar` User Menu) with Profile display-name editing, Change Password form (with Demo notice), and Active Sessions management (current session badge, per-session revoke, and `ConfirmAction` "Sign out all other devices").
  - Upgrade `AuthScreen.tsx` with `"Forgot password?"` flow and `/?reset=<token>` one-time **"Set New Password"** screen.
  - Add one-time **"Reset Link"** action (`ConfirmAction` + copyable link banner) to `WorkspaceSettingsModal.tsx` Members tab for Owners (and Admins on Members).
  - Add **"Export CSV"** / **"Export JSON"** buttons in `BoardSettingsModal.tsx` (General tab for board export; Audit Log tab for HR/safety compliance audit export).
  - Add `.github/workflows/ci.yml` (Rust fmt/clippy/test with Postgres 16 + Frontend typecheck/build + `deploy/Dockerfile` build verification) and root `README.md` featuring the light/dark Ashlar banners (`docs/branding/`), Quick Start, and v1.0 deployment guide.
