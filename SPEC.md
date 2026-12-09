# SPEC.md — Ashlar (`ashlar-pm`) Domain Schema & API Contract

## 1. PostgreSQL Data Model (Multi-Tenant)

### `organizations`
- `id` UUID PK
- `name` TEXT NOT NULL
- `slug` TEXT UNIQUE NOT NULL
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()

### `users`
- `id` UUID PK
- `email` TEXT UNIQUE NOT NULL
- `password_hash` TEXT NOT NULL
- `display_name` TEXT NOT NULL
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()

### `organization_members`
- `organization_id` UUID FK -> `organizations(id)` ON DELETE CASCADE
- `user_id` UUID FK -> `users(id)` ON DELETE CASCADE
- `role` TEXT NOT NULL CHECK (`role IN ('owner', 'admin', 'member')`)
- PRIMARY KEY (`organization_id`, `user_id`)

### `sessions`
- `token_hash` TEXT PK
- `user_id` UUID FK -> `users(id)` ON DELETE CASCADE
- `active_organization_id` UUID FK -> `organizations(id)` ON DELETE CASCADE
- `expires_at` TIMESTAMPTZ NOT NULL

### `boards`
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `name` TEXT NOT NULL
- `description` TEXT
- `gamification_enabled` BOOLEAN NOT NULL DEFAULT false
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()

### `columns`
- `id` UUID PK
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `name` TEXT NOT NULL
- `position` INTEGER NOT NULL
- `is_done_column` BOOLEAN NOT NULL DEFAULT false

### `items` (Actionable Cards: Tasks, Bugs, Deals)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `column_id` UUID NOT NULL FK -> `columns(id)` ON DELETE RESTRICT
- `item_type` TEXT NOT NULL CHECK (`item_type IN ('task', 'bug', 'deal')`)
- `title` TEXT NOT NULL
- `description` TEXT
- `priority` TEXT NOT NULL DEFAULT 'medium' CHECK (`priority IN ('low', 'medium', 'high', 'critical')`)
- `severity` TEXT CHECK (`severity IN ('cosmetic', 'minor', 'major', 'blocker')`) -- used for bugs
- `build_version` TEXT -- optional build/release tag
- `position` INTEGER NOT NULL
- `feedback_count` INTEGER NOT NULL DEFAULT 0 -- denormalized counter updated transactionally
- `created_by` UUID FK -> `users(id)`
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()
- `updated_at` TIMESTAMPTZ NOT NULL DEFAULT now()

### `feedback_entries` (Separate Raw Feedback & Triage Queue)
- `id` UUID PK
- `organization_id` UUID NOT NULL FK -> `organizations(id)` ON DELETE CASCADE
- `board_id` UUID NOT NULL FK -> `boards(id)` ON DELETE CASCADE
- `linked_item_id` UUID FK -> `items(id)` ON DELETE SET NULL
- `status` TEXT NOT NULL DEFAULT 'untriaged' CHECK (`status IN ('untriaged', 'linked', 'dismissed')`)
- `source` TEXT NOT NULL DEFAULT 'internal' -- e.g., playtest, discord, email, internal
- `reporter_label` TEXT -- optional player/customer handle
- `summary` TEXT NOT NULL
- `details` TEXT
- `created_at` TIMESTAMPTZ NOT NULL DEFAULT now()

## 2. Core Workflow Rules
1. **Collation / Linking:** Linking an `untriaged` `feedback_entry` to an existing `item` sets `linked_item_id = item.id`, sets `status = 'linked'`, and atomically increments `items.feedback_count` within a single SQL transaction.
2. **Promotion to Bug/Task:** Promoting a `feedback_entry` creates a new `item` (default `item_type = 'bug'`), links the entry to it, and sets `feedback_count = 1` in one transaction.
3. **Unlinking / Dismissing:** Reversing a link decrements `items.feedback_count` (never below 0).

## 3. REST API v1 Endpoints
- `POST /api/v1/auth/register` — Creates user + initial organization + default board (`Backlog`, `In Progress`, `Review`, `Done`) + session cookie.
- `POST /api/v1/auth/login` & `POST /api/v1/auth/logout` & `GET /api/v1/auth/me`
- `GET /api/v1/boards` & `POST /api/v1/boards` & `PATCH /api/v1/boards/:id` (toggle `gamification_enabled`)
- `GET /api/v1/boards/:id/state` — Returns board, columns, items (ordered by `position`), and untriaged feedback count.
- `POST /api/v1/boards/:id/items` & `PATCH /api/v1/items/:id` & `POST /api/v1/items/:id/move`
- `GET /api/v1/boards/:id/feedback?status=untriaged` — Triage queue listing.
- `POST /api/v1/boards/:id/feedback` — Internal feedback logging form.
- `POST /api/v1/feedback/:id/promote` — Promotes feedback into a new actionable item.
- `POST /api/v1/feedback/:id/link` — Collates feedback onto an existing item.
- `POST /api/v1/feedback/:id/dismiss` — Marks feedback dismissed.
