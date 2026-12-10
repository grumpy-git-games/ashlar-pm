-- Ashlar (ashlar-pm) Milestone 4 schema additions:
-- Flexible board categories, customizable organization item types, per-board allowed types,
-- lightweight per-board custom fields, confidential board named members,
-- linked subtasks + due dates + item custom_fields JSONB, and department-ready teams.

CREATE TABLE board_categories (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    color TEXT NOT NULL DEFAULT 'slate',
    position INTEGER NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX idx_board_categories_org_name
    ON board_categories(organization_id, lower(name));
CREATE INDEX idx_board_categories_org_pos
    ON board_categories(organization_id, position, created_at);

CREATE TABLE organization_item_types (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    slug TEXT NOT NULL,
    label TEXT NOT NULL,
    color TEXT NOT NULL DEFAULT 'slate',
    icon TEXT NOT NULL DEFAULT 'check-square',
    show_bug_fields BOOLEAN NOT NULL DEFAULT false,
    show_story_points BOOLEAN NOT NULL DEFAULT true,
    show_deal_fields BOOLEAN NOT NULL DEFAULT false,
    show_due_date BOOLEAN NOT NULL DEFAULT true,
    contact_field_label TEXT,
    is_system BOOLEAN NOT NULL DEFAULT false,
    position INTEGER NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (organization_id, slug)
);

CREATE INDEX idx_org_item_types_org_pos
    ON organization_item_types(organization_id, position, created_at);

-- Backfill the 3 system item types (task, bug, deal) for every existing organization.
INSERT INTO organization_item_types (
    id, organization_id, slug, label, color, icon,
    show_bug_fields, show_story_points, show_deal_fields, show_due_date,
    contact_field_label, is_system, position
)
SELECT
    gen_random_uuid(),
    o.id,
    t.slug,
    t.label,
    t.color,
    t.icon,
    t.show_bug_fields,
    t.show_story_points,
    t.show_deal_fields,
    t.show_due_date,
    t.contact_field_label,
    true,
    t.position
FROM organizations o
CROSS JOIN (
    VALUES
        ('task', 'Task', 'sky', 'check-square', false, true, false, true, NULL::TEXT, 0),
        ('bug', 'Bug', 'rose', 'bug', true, true, false, true, NULL::TEXT, 1),
        ('deal', 'Deal', 'brass', 'briefcase', false, false, true, true, 'Partner Contact'::TEXT, 2)
) AS t(slug, label, color, icon, show_bug_fields, show_story_points, show_deal_fields, show_due_date, contact_field_label, position)
ON CONFLICT (organization_id, slug) DO NOTHING;

-- Replace legacy hardcoded item_type CHECK constraint with composite FK to organization_item_types.
ALTER TABLE items DROP CONSTRAINT IF EXISTS items_item_type_check;
ALTER TABLE items
    ADD CONSTRAINT items_org_item_type_fkey
    FOREIGN KEY (organization_id, item_type)
    REFERENCES organization_item_types(organization_id, slug)
    ON UPDATE CASCADE ON DELETE RESTRICT;

CREATE TABLE board_item_types (
    board_id UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    item_type_slug TEXT NOT NULL,
    PRIMARY KEY (board_id, item_type_slug),
    FOREIGN KEY (organization_id, item_type_slug)
        REFERENCES organization_item_types(organization_id, slug)
        ON UPDATE CASCADE ON DELETE CASCADE
);

CREATE INDEX idx_board_item_types_org_board
    ON board_item_types(organization_id, board_id);

CREATE TABLE board_custom_fields (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    board_id UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    field_key TEXT NOT NULL,
    label TEXT NOT NULL,
    field_type TEXT NOT NULL CHECK (field_type IN ('text', 'number', 'date', 'select', 'checkbox')),
    options TEXT[] NOT NULL DEFAULT ARRAY[]::TEXT[],
    required BOOLEAN NOT NULL DEFAULT false,
    show_on_card BOOLEAN NOT NULL DEFAULT false,
    position INTEGER NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (board_id, field_key)
);

CREATE INDEX idx_board_custom_fields_org_board_pos
    ON board_custom_fields(organization_id, board_id, position, created_at);

CREATE TABLE board_members (
    board_id UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY (board_id, user_id)
);

CREATE INDEX idx_board_members_org_user
    ON board_members(organization_id, user_id);

-- Extend boards with flexible category, explicit visibility, and optional default_item_type.
ALTER TABLE boards
    ADD COLUMN category_id UUID REFERENCES board_categories(id) ON DELETE SET NULL,
    ADD COLUMN visibility TEXT NOT NULL DEFAULT 'org' CHECK (visibility IN ('org', 'restricted')),
    ADD COLUMN default_item_type TEXT;

ALTER TABLE boards
    ADD CONSTRAINT boards_org_default_item_type_fkey
    FOREIGN KEY (organization_id, default_item_type)
    REFERENCES organization_item_types(organization_id, slug)
    ON UPDATE CASCADE ON DELETE SET NULL (default_item_type);

-- Backfill visibility = 'restricted' for any board that already has team restrictions.
UPDATE boards b
SET visibility = 'restricted'
WHERE EXISTS (
    SELECT 1
    FROM board_teams bt
    WHERE bt.board_id = b.id AND bt.organization_id = b.organization_id
);

CREATE INDEX idx_boards_org_category
    ON boards(organization_id, category_id);

-- Extend items with linked subtasks (parent_item_id), due_date, and custom_fields JSONB.
ALTER TABLE items
    ADD COLUMN parent_item_id UUID REFERENCES items(id) ON DELETE SET NULL,
    ADD COLUMN due_date DATE,
    ADD COLUMN custom_fields JSONB NOT NULL DEFAULT '{}'::jsonb,
    ADD CONSTRAINT items_parent_not_self CHECK (parent_item_id IS NULL OR parent_item_id <> id);

CREATE INDEX idx_items_org_parent
    ON items(organization_id, parent_item_id)
    WHERE parent_item_id IS NOT NULL;

-- Extend teams with customizable team_type and parent_team_id hierarchy.
ALTER TABLE teams
    ADD COLUMN team_type TEXT NOT NULL DEFAULT 'team',
    ADD COLUMN parent_team_id UUID REFERENCES teams(id) ON DELETE SET NULL,
    ADD CONSTRAINT teams_parent_not_self CHECK (parent_team_id IS NULL OR parent_team_id <> id);

CREATE INDEX idx_teams_org_parent
    ON teams(organization_id, parent_team_id)
    WHERE parent_team_id IS NOT NULL;

-- Extend team_members with customizable team_role title and delegated roster management flag.
ALTER TABLE team_members
    ADD COLUMN team_role TEXT NOT NULL DEFAULT 'member',
    ADD COLUMN can_manage_roster BOOLEAN NOT NULL DEFAULT false;
