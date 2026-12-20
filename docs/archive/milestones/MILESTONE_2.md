# MILESTONE_2.md — Ashlar (`ashlar-pm`) Execution Slices

Ensure `feat/milestone-1` is merged to `main`, then create branch `feat/milestone-2` and execute these slices sequentially. Run all verification checks in `AGENTS.md` before each commit.

- [x] **Slice 1: Milestone 2 Migrations, Sprints & Burndown Backend**
  - Add SQLx migration for `sprints` (including partial unique index for single active sprint per board), `sprint_daily_snapshots`, `board_intake_tokens`, and `items` extensions (`sprint_id`, `story_points`, `deal_value_cents`, `deal_contact`, `completed_at`).
  - Implement sprint CRUD, transactional `completed_at` + snapshot updates on card moves, and `GET /api/v1/sprints/:id/burndown` with unit and cross-tenant integration tests.

- [x] **Slice 2: External Feedback Intake API**
  - Implement intake token creation (returning plaintext token once, storing SHA-256 hash), listing, and revocation endpoints.
  - Implement `POST /api/v1/intake` with Bearer token auth, input length validation, rate limiting, and tenant isolation integration tests.

- [x] **Slice 3: Opt-In Local Demo Seed (`ashlar@example.com`) & Reset**
  - Update `.env.example` and `docker-compose.yml` with `SEED_DEMO_DATA=false` (documented as `true` for local evaluation).
  - Implement idempotent startup seeder for `"Ashlar Demo Studio"` (`ashlar@example.com` / `ashlarexample`) strictly isolated from other orgs, plus `POST /api/v1/demo/reset`.
  - Add integration tests proving: (1) demo user is NOT created when `SEED_DEMO_DATA=false`, (2) demo user cannot access or create other organizations, and (3) `POST /api/v1/demo/reset` is blocked when `SEED_DEMO_DATA=false` or called by non-demo users.

- [x] **Slice 4: Frontend Sprints, Burndown Chart, Biz-Dev Fields & Demo Banner**
  - Add sprint selector/manager and lightweight SVG/Canvas burndown chart (ideal vs. actual line) to the board UI.
  - Surface `story_points` on tasks/bugs, `deal_value_cents` + `deal_contact` on deals, and Intake Token management in board settings.
  - Display the persistent `"Sandbox Demo Mode"` banner with `"Reset Demo Data"` button when logged in as `ashlar@example.com`.