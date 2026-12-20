<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/branding/ashlar-banner-dark.jpg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/branding/ashlar-banner-light.jpg" />
    <img alt="Ashlar — Self-Hosted Project Management" src="docs/branding/ashlar-banner-light.jpg" width="100%" />
  </picture>
</p>

# Ashlar (`ashlar-pm`)

**Ashlar** is a calm, self-hosted, multi-tenant project management platform built for small-to-mid-sized studios and teams — engineered in **Rust (`axum` + `sqlx` + PostgreSQL 16)** and **React + TypeScript + Tailwind CSS**, packaged as a single production binary + static SPA bundle.

📖 **[Read the Help Wiki (`docs/wiki/`)](docs/wiki/README.md)** for full user-friendly workflow guides, diagrams, and self-hosting recipes.  
🗂️ **[Historical Specs & Milestones (`docs/archive/`)](docs/archive/README.md)** preserves the design history for Milestones 1–10.

---

## Key Capabilities (v1.0)

- **Multi-View Planning (Kanban, Table & Calendar):** Drag-and-drop Kanban boards with custom columns, filter-safe full-card dragging, sortable/bulk-editable **Table** view, due-date **Calendar** view, `My Focus`, custom item types, per-board custom fields, sprint planning, daily burndown snapshots, Markdown release notes, and an optional calm progress bar (`gamification_enabled`, off by default).
- **Global Search & Cross-Board "My Work":** Press **`Cmd/Ctrl+K`** to search cards, discussions, and comments across every board you can access, or switch to **My Work** for a personal queue of assigned tasks, blockers, and due dates.
- **Workflow Automation & Visual Colour Coding:**
  - Quick **Card Summary** lightbox (`CardSummaryModal`) with full **Edit** modal (`ItemModal`), linked **Subtasks**, and **Dependencies / Blockers** with backend cycle detection.
  - **Card Templates** (with preset subtasks and defaults) and **Recurring Tasks** powered by a background scheduler.
  - **9-colour Accent Coding** for user profiles, teams/departments, and cards across Kanban, Table, and Calendar views in both light and dark modes.
- **Unified Inbox, Feedback Triage & External Intake:** Single **Inbox** drawer combining notifications, player/customer feedback triage (`promote`, `link`, `dismiss`) with deterministic collation counts (`feedback_count`), and team triage queues. Scoped bearer-token external intake (`POST /api/v1/intake`) includes sliding-window rate limiting.
- **Departments, Teams & Confidential HR Boards:** Hierarchical departments/teams with team-leader & co-manager autonomy, permanent card-deletion restricted to Owners, Admins, and assigned Team Leaders, and restricted boards where confidential HR/safety data is strictly isolated from non-member organization admins (`404` fail-closed).
- **Discussions, Attachments & Immutable Compliance Audit:** Card comments, `@mentions`, watchers, threaded board notes with card promotion, local-filesystem SHA-256 verified attachments (soft-deleted for audit retention), append-only `communication_revisions`, and formula-safe CSV / JSON exports.
- **Outbound Webhooks & Optional SMTP Outbox:** Discord, Slack, and HMAC-SHA256 generic webhooks with SSRF protection, AES-256-GCM encrypted secrets, retry/dead-letter queue, and optional SMTP email delivery.
- **Account Security & Zero-SMTP Recovery:** Argon2id password hashing, HTTPS-aware `HttpOnly; SameSite=Lax; Secure` session cookies, active session inspection & revocation ("Sign out all other devices"), brute-force auth rate limiting, SMTP self-service password reset, and Owner/Admin-assisted one-time reset links for zero-SMTP studios.

---

## Quick Start (Docker Compose)

1. **Clone the repository and configure environment variables:**
   ```bash
   git clone https://github.com/grumpy-git-games/ashlar-pm.git
   cd ashlar-pm
   cp .env.example .env
   ```
   Edit `.env` and set strong random values for `POSTGRES_PASSWORD` and `SESSION_SECRET` (minimum 32 bytes — e.g. `openssl rand -hex 32`). Keep `SEED_DEMO_DATA=false` for production.

2. **Start Ashlar + PostgreSQL 16:**
   ```bash
   docker compose up -d --build
   ```
   *(The root `docker-compose.yml` and `deploy/docker-compose.yml` are identical except for `build.context` (`.` vs `..`), so you can run Compose from either the repository root or `cd deploy && docker compose up -d --build`.)*

3. **Open Ashlar:**
   Visit `http://localhost:8080` (or your reverse-proxied `PUBLIC_BASE_URL`) and create your first workspace. Database migrations run automatically on startup.

> **Evaluation / Local Demo Mode:** To try Ashlar with pre-seeded multi-persona sample data (`ashlar@example.com` / `ashlarexample`), set `SEED_DEMO_DATA=true` on a fresh local database. Never point a demo-seeded database at production.

---

## Using Ashlar (At a Glance)

| Workflow | Where to Find It |
| :--- | :--- |
| **Create & organize work** | [Boards, Views & Search](docs/wiki/02-boards-and-views.md) |
| **Subtasks, blockers, templates, recurrence & colours** | [Workflows & Automation](docs/wiki/03-workflows-and-automation.md) |
| **Inbox, feedback triage, game Intake API & notes** | [Triage & Communication](docs/wiki/04-triage-and-communication.md) |
| **Departments, HR privacy, invites & exports** | [Teams, HR & Security](docs/wiki/05-teams-hr-and-security.md) |
| **Discord/Slack webhooks, SMTP, HTTPS proxy & backups** | [Integrations & Self-Hosting](docs/wiki/06-integrations-and-self-hosting.md) |

Common keyboard shortcuts: **`Cmd/Ctrl+K`** Global Search & My Work · **`N`** New Card · **`/`** Live Board Filter.

---

## Environment Variables

| Variable | Required | Default | Description |
| :--- | :---: | :--- | :--- |
| `DATABASE_URL` | Yes | — | PostgreSQL 16 connection string. Backend fails fast if unset. |
| `SESSION_SECRET` | Yes | — | Minimum 32-byte random secret used for session token hashing and AES-256-GCM secret encryption. |
| `APP_HOST` | No | `0.0.0.0` | HTTP bind host. |
| `APP_PORT` | No | `8080` | HTTP bind port. |
| `RUST_LOG` | No | `info,ashlar_pm=debug` | Tracing log filter expression. |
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
| `POSTGRES_USER` | Compose | `ashlar` | PostgreSQL container username (`docker-compose.yml`). |
| `POSTGRES_PASSWORD` | Compose | — | PostgreSQL container password (`docker-compose.yml`). |
| `POSTGRES_DB` | Compose | `ashlar_pm` | PostgreSQL container database name (`docker-compose.yml`). |
| `POSTGRES_HOST` | Compose | `localhost` | Local host used when constructing `DATABASE_URL` in `.env.example`. |
| `POSTGRES_PORT` | Compose | `5432` | PostgreSQL port used in `.env.example`. |

---

## Security & HR Confidentiality Guarantees

- **Strict Tenant Isolation:** Every database query is scoped to `organization_id` derived from the server-side authenticated session — never trusted from client request parameters.
- **Confidential Restricted Boards:** Non-member organization `admin` accounts cannot read, mutate, receive org-wide webhook broadcasts from, download attachments from, or export restricted HR/safety boards (`404 Not Found`). Organization `owner` retains break-glass visibility.
- **Role-Scoped Deletion:** Permanent card deletion is restricted to Organization Owners, Admins, and the card's assigned Team Leader.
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

---

## License & Commercial Use

Copyright © 2026 **Grumpy Git Games**.

Ashlar is open-source software licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** — see [LICENSE](LICENSE) and [NOTICE](NOTICE).

- **Free to use, modify, and use commercially:** You may run Ashlar internally, customize it, or build commercial products and services on top of it.
- **Copyleft / Share-Alike:** Any derivative work—including modified versions offered to users over a network as a hosted service/SaaS—must also be released as open source under the **AGPL-3.0-or-later** license, with corresponding source code made available to its users.
