# AGENTS.md — Ashlar (`ashlar-pm`) Engineering Rules & Guardrails

## 1. Core Philosophy
- **Minimal in complexity as possible, as complex as necessary:** Prefer standard library idioms, explicit SQL queries, and flat state over heavy abstractions, ORMs, or premature microservices.
- **Deterministic Backend Rules:** All state transitions (board column moves, triage promotion, feedback collation counts, tenant isolation) must be enforced in Rust and PostgreSQL constraints, never trusted to client payloads.

## 2. Locked Tech Stack
- **Monorepo Layout:**
  - `/backend` — Rust crate `ashlar-pm` (`axum`, `tokio`, `sqlx` with Postgres, `argon2`, `aes-gcm`, `hmac`, `sha2`, `hex`, `lettre`, `reqwest`, `url`, `rand`, `tower-http`, `tracing`, `tracing-subscriber`, `dotenvy`, `serde`, `serde_json`, `uuid`, `chrono`, `thiserror`)
  - `/frontend` — Vite + React + TypeScript + Tailwind CSS + `@dnd-kit/core` + `lucide-react`
  - `/deploy` — Multi-stage `Dockerfile` (builds frontend static bundle and compiles the `ashlar-pm` Rust binary; frontend embedded or served statically by Axum) + `docker-compose.yml` (`ashlar-pm` + PostgreSQL 16)
- **Database:** PostgreSQL 16 via `sqlx` migrations (`/backend/migrations`).

## 3. Security & Secrets Hygiene (STRICT)
- NEVER commit `.env` files, real API keys, database credentials, or fallback `SESSION_SECRET` strings.
- Maintain `.env.example` with safe placeholder values and clear comments.
- Backend must fail fast at startup if `DATABASE_URL` or `SESSION_SECRET` (minimum 32 bytes) is unset.
- Passwords must be hashed with `Argon2id`. Sessions must use cryptographically random tokens stored hashed in DB and sent via `HttpOnly; SameSite=Lax` cookies.
- **Tenant Isolation:** Every multi-tenant query MUST filter by `organization_id` derived from the authenticated session—never from an unverified request body/query param.

## 4. Visual & UX Guardrails
- **Theme:** Crisp minimalist Light & Dark mode defaulting to OS `prefers-color-scheme`, with a manual theme toggle in the user menu.
- **Palette:** Slate-blue charcoal (`#1E242B` / `#2A323D`) dark surfaces, warm off-white (`#F8F9FA`) light surfaces, muted brass (`#C59B27` / `#D4AF37`) primary accents, high-contrast accessible status badges.
- **Gamification:** Minimal, calm, and toggleable per board (`gamification_enabled` boolean, default `false`). When enabled, display a clean "Triage Inbox Health / Milestone Progress" bar in the board header—no popups, confetti, or individual leaderboards.

## 5. Git & Definition of Done
- Work on feature branches (`feat/<milestone-or-feature>`, `fix/<topic>`, or `chore/<topic>`), committing atomically per vertical slice.
- Before marking any task or branch ready to merge, run and pass:
  1. `cargo fmt --check`
  2. `cargo clippy --all-targets -- -D warnings`
  3. `cargo test -- --test-threads=1`
  4. `npm run typecheck && npm run build` (inside `/frontend`)
