# SPEC_M2.md — Ashlar (`ashlar-pm`) Milestone 2 Specification

## 1. Security & Isolation Guardrails for the Local Demo Workspace
- **100% Local Self-Contained Execution:** The demo workspace runs exclusively inside the local PostgreSQL database of the running instance. It must NEVER make outbound network calls to any external SaaS or telemetry endpoint.
- **Explicit Opt-In Default (`false`):** `SEED_DEMO_DATA` MUST default to `false` in the Rust application configuration when unset or set to anything other than `true`. (Set `SEED_DEMO_DATA=false` in `.env.example` with a clear comment explaining how evaluators can enable it locally).
- **Strict Tenant & Privilege Isolation:**
  - When `SEED_DEMO_DATA=true`, create `ashlar@example.com` (password `ashlarexample`, hashed via Argon2id at startup) as `owner` ONLY of a dedicated `"Ashlar Demo Studio"` organization.
  - The demo user MUST NEVER be added to any other organization, granted global admin privileges, or allowed to create/join other organizations.
  - Startup seeding must be **idempotent** (safe across container restarts without duplicating boards, sprints, or items).
- **Visible UI Warning & Scoped Reset:**
  - When authenticated as `ashlar@example.com`, display a persistent, unmistakable `"Sandbox Demo Mode — Local Evaluation Workspace"` banner in the top bar with a `"Reset Demo Data"` button.
  - `POST /api/v1/demo/reset` must return `403 Forbidden` unless `SEED_DEMO_DATA=true` AND the authenticated user's email is `ashlar@example.com`, and it must wipe/re-seed ONLY `"Ashlar Demo Studio"`.

## 2. Database Schema Additions (New SQLx Migration)

### `sprints`
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `name` TEXT NOT NULL
- `goal` TEXT
- `status` TEXT NOT NULL DEFAULT 'planned' CHECK (`status IN ('planned', 'active', 'completed')`)
- `start_date` DATE NOT NULL
- `end_date` DATE NOT NULL
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()

### `sprint_daily_snapshots` (Deterministic Burndown History)
- `sprint_id` UUID NOT NULL FK -> `sprints(id)` ON DELETE CASCADE
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `snapshot_date` DATE NOT NULL
- `total_points` INTEGER NOT NULL
- `remaining_points` INTEGER NOT NULL
- `total_items` INTEGER NOT NULL
- `remaining_items` INTEGER NOT NULL
- PRIMARY KEY (`sprint_id`, `snapshot_date`)

### `board_intake_tokens` (External Player/Customer Feedback Intake)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `token_hash` TEXT UNIQUE NOT NULL
- `label` TEXT NOT NULL
- `is_active` BOOLEAN NOT NULL DEFAULT true
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()

### `items` Table Extensions
- `sprint_id` UUID FK -> `sprints(id)` ON DELETE SET NULL
- `story_points` INTEGER CHECK (`story_points >= 0`)
- `deal_value_cents` BIGINT CHECK (`deal_value_cents >= 0`)
- `deal_contact` TEXT
- `completed_at` TIMESTAMPTZ

## 3. Core Workflow Rules
1. **Sprint Lifecycle & Burndown:**
   - Only one sprint per board may have `status = 'active'` at any time (enforced via partial unique index `UNIQUE (board_id) WHERE status = 'active'`).
   - Moving an item into a column with `is_done_column = true` sets `completed_at = now()`; moving it out clears `completed_at = NULL`. Both actions atomically recalculate today's `sprint_daily_snapshots` row for the item's active sprint.
   - `GET /api/v1/sprints/:id/burndown` returns daily dates (`start_date`..`end_date`), ideal linear remaining points/items, and actual recorded remaining points/items.
2. **External Feedback Intake (`POST /api/v1/intake`):**
   - Authenticates via `Authorization: Bearer <intake_token>` (SHA-256 hashed and matched against active `board_intake_tokens`). Plaintext tokens are shown only once on creation and never stored.
   - Enforces payload bounds (`summary` <= 200 chars, `details` <= 4000 chars, `source` <= 50 chars) and per-IP/token rate limiting.
   - Inserts into `feedback_entries` with `status = 'untriaged'` scoped to the token's `organization_id` and `board_id`.
3. **Demo Workspace Contents (When `SEED_DEMO_DATA=true`):**
   - **Board 1 — Game Dev (`"Clockwork Orchard — Alpha"`):** `gamification_enabled = true`, columns (`Backlog`, `In Progress`, `Playtest QA`, `Done`), an active 14-day sprint with 7 days of historical `sprint_daily_snapshots` data, 10–12 realistic tasks & bugs (severities, build tags `v0.4.2-alpha`, story points, and collated `feedback_count` badges), plus 5 `untriaged` player feedback entries ready to promote or link in the Triage Queue.
   - **Board 2 — Business Dev (`"Publisher & B2B Outreach"`):** `gamification_enabled = false`, columns (`Leads`, `Pitched`, `Negotiation`, `Closed Won`), and 6–8 deal cards (`item_type = 'deal'`) with `deal_value_cents` and `deal_contact` populated.

## 4. REST API v1 Additions
- `GET /api/v1/boards/:id/sprints` & `POST /api/v1/boards/:id/sprints` & `PATCH /api/v1/sprints/:id`
- `GET /api/v1/sprints/:id/burndown`
- `POST /api/v1/boards/:id/intake-tokens` & `GET /api/v1/boards/:id/intake-tokens` & `DELETE /api/v1/intake-tokens/:id`
- `POST /api/v1/intake` (Bearer intake-token authenticated)
- `POST /api/v1/demo/reset` (requires `SEED_DEMO_DATA=true` + authenticated as `ashlar@example.com`)