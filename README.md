<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/branding/ashlar-banner-dark.jpg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/branding/ashlar-banner-light.jpg" />
    <img alt="Ashlar — Self-Hosted Project Management" src="docs/branding/ashlar-banner-light.jpg" width="100%" />
  </picture>
</p>

# Ashlar (`ashlar-pm`)

**Ashlar** is a calm, self-hosted, multi-tenant project management platform built for small-to-mid-sized studios and teams — engineered in **Rust (`axum` + `sqlx` + PostgreSQL 16)** and **React + TypeScript + Tailwind CSS**, packaged as a single production binary + static SPA bundle.

---

## Key Capabilities

- **Kanban, Custom Item Types & Sprints:** Drag-and-drop Kanban boards with custom columns, subtasks, per-board custom fields, sprint planning, daily burndown snapshots, Markdown release notes, and an optional calm progress bar (`gamification_enabled`, off by default).
- **Feedback Triage & External Intake:** Built-in feedback triage inbox (`promote`, `link`, `dismiss`) with deterministic collation counts (`feedback_count`), plus scoped bearer-token external intake (`POST /api/v1/intake`) protected by sliding-window rate limiting.
- **Departments, Teams & Confidential HR Boards:** Hierarchical departments/teams with team-leader autonomy, per-team triage queues, and restricted boards where confidential HR/safety data is strictly isolated from non-member organization admins (`404` fail-closed).
- **Discussions, Attachments & Immutable Compliance Audit:** Card comments, `@mentions`, watchers, threaded board notes with card promotion, local-filesystem SHA-256 verified attachments (soft-deleted for audit retention), append-only `communication_revisions`, and formula-safe CSV / JSON exports.
- **Outbound Webhooks & Optional SMTP Outbox:** Discord, Slack, and HMAC-SHA256 generic webhooks with SSRF protection, AES-256-GCM encrypted secrets, retry/dead-letter queue, and optional SMTP email delivery.
- **Account Security & Zero-SMTP Recovery:** Argon2id password hashing, HTTPS-aware `HttpOnly; SameSite=Lax; Secure` session cookies, active session inspection & revocation ("Sign out all other devices"), brute-force auth rate limiting, SMTP self-service password reset, and Owner/Admin-assisted one-time reset links for zero-SMTP studios.

---

## Quick Start (Docker Compose)

1. **Configure environment variables:**
   ```bash
   cp .env.example .env
   ```
   Edit `.env` and set strong random values for `POSTGRES_PASSWORD` and `SESSION_SECRET` (minimum 32 bytes — e.g. `openssl rand -hex 32`). Keep `SEED_DEMO_DATA=false` for production.

2. **Start Ashlar + PostgreSQL 16:**
   ```bash
   docker compose up -d --build
   ```

3. **Open Ashlar:**
   Visit `http://localhost:8080` (or your reverse-proxied `PUBLIC_BASE_URL`) and create your first workspace.

> **Evaluation / Local Demo Mode:** To try Ashlar with pre-seeded multi-persona sample data (`ashlar@example.com` / `ashlarexample`), set `SEED_DEMO_DATA=true` on a fresh local database. Never point a demo-seeded database at production.

---

## Environment Variables

| Variable | Required | Default | Description |
| :--- | :---: | :--- | :--- |
| `DATABASE_URL` | Yes | — | PostgreSQL 16 connection string. Backend fails fast if unset. |
| `SESSION_SECRET` | Yes | — | Minimum 32-byte random secret used for session token hashing and AES-256-GCM secret encryption. |
| `APP_HOST` | No | `0.0.0.0` | HTTP bind host. |
| `APP_PORT` | No | `8080` | HTTP bind port. |
| `PUBLIC_BASE_URL` | No | `http://localhost:8080` | Public `http://` or `https://` origin used in outbound deep-links and password reset emails. |
| `COOKIE_SECURE` | No | Auto | `"true"` or `"false"`. Defaults automatically to `true` when `PUBLIC_BASE_URL` starts with `https://`. |
| `TRUST_PROXY_HEADERS` | No | `false` | Set `true` **only** behind a trusted reverse proxy that strips/overwrites `X-Forwarded-For` / `X-Real-IP`. |
| `STATIC_DIR` | No | *(unset)* | Directory containing the built Vite frontend bundle (`/app/static` in Docker). |
| `UPLOAD_DIR` | No | `./uploads` | Persistent directory for local attachment storage. |
| `MAX_UPLOAD_BYTES` | No | `10485760` | Maximum attachment upload size in bytes (10 MiB default; hard cap 50 MiB). |
| `SEED_DEMO_DATA` | No | `false` | Seeds the local trial workspace when `true`. Keep `false` in production. |
| `ALLOW_INSECURE_WEBHOOKS` | No | `false` | Keep `false` in production. Only for local dev/test webhook harnesses. |
| `SMTP_HOST` | No | *(unset)* | Optional SMTP relay hostname. Leave unset to disable SMTP cleanly. |
| `SMTP_PORT` | No | `587` | SMTP port (`587` STARTTLS, `465` TLS). |
| `SMTP_FROM` | If SMTP set | — | Sender mailbox (e.g. `Ashlar <noreply@example.com>`). |
| `SMTP_USERNAME` / `SMTP_PASSWORD` | No | *(unset)* | Optional SMTP credentials. |
| `SMTP_TLS_MODE` | No | `starttls` | One of `starttls`, `tls`, or `none`. |

---

## Security & HR Confidentiality Guarantees

- **Strict Tenant Isolation:** Every database query is scoped to `organization_id` derived from the server-side authenticated session — never trusted from client request parameters.
- **Confidential Restricted Boards:** Non-member organization `admin` accounts cannot read, mutate, receive org-wide webhook broadcasts from, download attachments from, or export restricted HR/safety boards (`404 Not Found`). Organization `owner` retains break-glass visibility.
- **Formula-Safe Compliance Exports:** Board and communication-audit CSV exports neutralize leading spreadsheet formula characters (`=`, `+`, `-`, `@`, `\t`, `\r`) and send `X-Content-Type-Options: nosniff` + `Cache-Control: no-store`.
- **Encrypted Outbox & Token Hygiene:** Session tokens, invite tokens, intake tokens, and password reset tokens are stored only as cryptographic hashes in PostgreSQL; encrypted SMTP email payloads are automatically wiped to `NULL` after delivery or dead-letter.

---

## Local Development

### Prerequisites
- Rust stable toolchain (`rustfmt`, `clippy`)
- Node.js 22+
- PostgreSQL 16

### Running Locally
```bash
# 1. Start PostgreSQL and configure .env
cp .env.example .env

# 2. Run the backend (migrations run automatically on startup)
cd backend && cargo run

# 3. Run the frontend dev server (proxies /api to localhost:8080)
cd frontend && npm ci && npm run dev
```

### Verification Suite
Before opening a pull request or merging, run all checks:
```bash
# Backend formatting, lint, and full integration tests (against Postgres 16)
cd backend
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test -- --test-threads=1

# Frontend typecheck and production bundle
cd ../frontend
npm run typecheck && npm run build
```
