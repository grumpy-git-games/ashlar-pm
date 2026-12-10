-- Ashlar (ashlar-pm) Milestone 2 schema additions:
-- sprints, sprint_daily_snapshots, board_intake_tokens, and items extensions

CREATE TABLE sprints (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    board_id UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    goal TEXT,
    status TEXT NOT NULL DEFAULT 'planned' CHECK (status IN ('planned', 'active', 'completed')),
    start_date DATE NOT NULL,
    end_date DATE NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (end_date >= start_date)
);

CREATE UNIQUE INDEX uq_sprints_one_active_per_board
    ON sprints(board_id)
    WHERE status = 'active';

CREATE INDEX idx_sprints_org_board ON sprints(organization_id, board_id, start_date DESC);

CREATE TABLE sprint_daily_snapshots (
    sprint_id UUID NOT NULL REFERENCES sprints(id) ON DELETE CASCADE,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    snapshot_date DATE NOT NULL,
    total_points INTEGER NOT NULL CHECK (total_points >= 0),
    remaining_points INTEGER NOT NULL CHECK (remaining_points >= 0),
    total_items INTEGER NOT NULL CHECK (total_items >= 0),
    remaining_items INTEGER NOT NULL CHECK (remaining_items >= 0),
    PRIMARY KEY (sprint_id, snapshot_date)
);

CREATE INDEX idx_sprint_snapshots_org_sprint
    ON sprint_daily_snapshots(organization_id, sprint_id, snapshot_date);

CREATE TABLE board_intake_tokens (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    board_id UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    token_hash TEXT UNIQUE NOT NULL,
    label TEXT NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_board_intake_tokens_org_board
    ON board_intake_tokens(organization_id, board_id);

ALTER TABLE items
    ADD COLUMN sprint_id UUID REFERENCES sprints(id) ON DELETE SET NULL,
    ADD COLUMN story_points INTEGER CHECK (story_points IS NULL OR story_points >= 0),
    ADD COLUMN deal_value_cents BIGINT CHECK (deal_value_cents IS NULL OR deal_value_cents >= 0),
    ADD COLUMN deal_contact TEXT,
    ADD COLUMN completed_at TIMESTAMPTZ;

CREATE INDEX idx_items_org_sprint ON items(organization_id, sprint_id);
