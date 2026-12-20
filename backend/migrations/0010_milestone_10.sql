-- Milestone 10: Workflow Automation (Card Dependencies, Templates, Recurring Tasks) & Visual Colour Coding

CREATE TABLE item_dependencies (
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    board_id UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    blocker_item_id UUID NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    blocked_item_id UUID NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (blocker_item_id, blocked_item_id),
    CHECK (blocker_item_id <> blocked_item_id)
);

CREATE INDEX idx_item_dependencies_org_blocked ON item_dependencies (organization_id, blocked_item_id);
CREATE INDEX idx_item_dependencies_org_board ON item_dependencies (organization_id, board_id);

CREATE TABLE card_templates (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    board_id UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (char_length(name) >= 1 AND char_length(name) <= 100),
    item_type TEXT NOT NULL,
    title_template TEXT NOT NULL CHECK (char_length(title_template) >= 1 AND char_length(title_template) <= 200),
    description TEXT,
    priority TEXT NOT NULL DEFAULT 'medium' CHECK (priority IN ('low', 'medium', 'high', 'critical')),
    default_column_id UUID REFERENCES columns(id) ON DELETE SET NULL,
    assignee_user_id UUID REFERENCES users(id) ON DELETE SET NULL,
    assignee_team_id UUID REFERENCES teams(id) ON DELETE SET NULL,
    color TEXT CHECK (color IS NULL OR color IN ('slate', 'sky', 'rose', 'emerald', 'amber', 'brass', 'indigo', 'violet', 'orange')),
    story_points INTEGER CHECK (story_points IS NULL OR (story_points >= 0 AND story_points <= 1000)),
    custom_fields JSONB NOT NULL DEFAULT '{}'::jsonb,
    preset_subtasks JSONB NOT NULL DEFAULT '[]'::jsonb,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    FOREIGN KEY (organization_id, item_type)
        REFERENCES organization_item_types(organization_id, slug)
        ON UPDATE CASCADE ON DELETE RESTRICT
);

CREATE INDEX idx_card_templates_org_board_name ON card_templates (organization_id, board_id, name);

CREATE TABLE recurring_rules (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    board_id UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    card_template_id UUID NOT NULL REFERENCES card_templates(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (char_length(name) >= 1 AND char_length(name) <= 100),
    cadence TEXT NOT NULL CHECK (cadence IN ('daily', 'weekly', 'monthly')),
    interval_count INTEGER NOT NULL DEFAULT 1 CHECK (interval_count >= 1 AND interval_count <= 365),
    next_run_date DATE NOT NULL,
    is_enabled BOOLEAN NOT NULL DEFAULT true,
    last_run_at TIMESTAMPTZ,
    last_created_item_id UUID REFERENCES items(id) ON DELETE SET NULL,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_recurring_rules_due ON recurring_rules (is_enabled, next_run_date) WHERE is_enabled = true;
CREATE INDEX idx_recurring_rules_org_board ON recurring_rules (organization_id, board_id);

-- Colour coding extensions
ALTER TABLE users
    ADD COLUMN color TEXT CHECK (color IS NULL OR color IN ('slate', 'sky', 'rose', 'emerald', 'amber', 'brass', 'indigo', 'violet', 'orange'));

ALTER TABLE teams
    ADD COLUMN color TEXT NOT NULL DEFAULT 'slate' CHECK (color IN ('slate', 'sky', 'rose', 'emerald', 'amber', 'brass', 'indigo', 'violet', 'orange'));

ALTER TABLE items
    ADD COLUMN color TEXT CHECK (color IS NULL OR color IN ('slate', 'sky', 'rose', 'emerald', 'amber', 'brass', 'indigo', 'violet', 'orange'));
