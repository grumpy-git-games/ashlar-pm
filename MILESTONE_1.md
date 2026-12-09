# MILESTONE_1.md — Ashlar (`ashlar-pm`) Execution Slices

Execute these slices sequentially on branch `feat/milestone-1`. Verify tests and builds after each slice before committing.

- [x] **Slice 1: Repo Scaffold & Docker Compose**
  - Initialize `/backend` Cargo project (`ashlar-pm`) and `/frontend` Vite + React + TS + Tailwind project.
  - Add `.gitignore`, `.env.example`, and root `docker-compose.yml` running PostgreSQL 16 and `ashlar-pm`.
  - Configure `sqlx` migrations and health check endpoint `GET /api/v1/health`.

- [x] **Slice 2: Database Migrations & Multi-Tenant Auth**
  - Create initial SQL migrations matching `SPEC.md`.
  - Implement Argon2id registration (bootstrapping org + default board), login, logout, `me`, and auth extractor middleware enforcing `organization_id`.
  - Add integration tests verifying cross-tenant isolation (Org A cannot read/modify Org B boards or items).

- [ ] **Slice 3: Kanban Board & Card Movement**
  - Implement board/column/item CRUD and transactional `POST /api/v1/items/:id/move` position reordering.
  - Build crisp Light/Dark minimalist board UI (`prefers-color-scheme` + manual toggle) with `@dnd-kit` drag-and-drop and quick-create (`N` shortcut).

- [ ] **Slice 4: Separate Feedback Store, Triage Queue & Collation**
  - Implement `feedback_entries` endpoints (`create`, `list`, `promote`, `link`, `dismiss`) with transactional `feedback_count` updates and integration tests.
  - Build Triage Queue drawer/view in frontend allowing one-click promotion to Bug/Task or search-and-link collation onto an existing card, displaying report count badges (`×12 reports`) on cards.

- [ ] **Slice 5: Toggleable Minimal Gamification & Single-Binary Build**
  - Wire board-level `gamification_enabled` toggle; when enabled, render a calm "Triage & Milestone Health" progress bar in the board header.
  - Configure multi-stage `Dockerfile` building `/frontend` and embedding/serving static assets from the `ashlar-pm` Rust binary. Verify full `docker compose up --build` end-to-end.
