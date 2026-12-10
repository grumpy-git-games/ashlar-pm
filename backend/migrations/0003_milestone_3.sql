-- Ashlar (ashlar-pm) Milestone 3 schema additions:
-- Multi-user organizations, invites, teams & leaders, calm notifications,
-- notification preferences, append-only org event feed, card comments, and item extensions.

CREATE TABLE organization_invites (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    email TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT 'member' CHECK (role IN ('admin', 'member')),
    token_hash TEXT UNIQUE NOT NULL,
    invited_by UUID REFERENCES users(id) ON DELETE SET NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    accepted_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_org_invites_org_created
    ON organization_invites(organization_id, created_at DESC);

CREATE TABLE teams (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    description TEXT,
    leader_user_id UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX uq_teams_org_lower_name
    ON teams(organization_id, lower(name));

CREATE TABLE team_members (
    team_id UUID NOT NULL REFERENCES teams(id) ON DELETE CASCADE,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (team_id, user_id)
);

CREATE INDEX idx_team_members_org_user
    ON team_members(organization_id, user_id);

CREATE TABLE notifications (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    event_type TEXT NOT NULL CHECK (
        event_type IN (
            'team.task_unassigned',
            'item.assigned',
            'team.leader_assigned',
            'item.comment_added'
        )
    ),
    item_id UUID REFERENCES items(id) ON DELETE CASCADE,
    team_id UUID REFERENCES teams(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    body TEXT,
    payload JSONB NOT NULL DEFAULT '{}'::jsonb,
    read_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_notifications_org_user_read_created
    ON notifications(organization_id, user_id, read_at, created_at DESC);

CREATE TABLE notification_preferences (
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    event_type TEXT NOT NULL CHECK (
        event_type IN (
            'team.task_unassigned',
            'item.assigned',
            'team.leader_assigned',
            'item.comment_added'
        )
    ),
    in_app_enabled BOOLEAN NOT NULL DEFAULT true,
    email_enabled BOOLEAN NOT NULL DEFAULT false,
    chat_enabled BOOLEAN NOT NULL DEFAULT false,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, user_id, event_type)
);

CREATE TABLE organization_events (
    seq BIGSERIAL PRIMARY KEY,
    id UUID UNIQUE NOT NULL,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    event_type TEXT NOT NULL CHECK (
        event_type IN (
            'org.invite_created',
            'team.task_unassigned',
            'item.assigned',
            'team.leader_assigned',
            'item.comment_added'
        )
    ),
    actor_user_id UUID REFERENCES users(id) ON DELETE SET NULL,
    item_id UUID REFERENCES items(id) ON DELETE SET NULL,
    team_id UUID REFERENCES teams(id) ON DELETE SET NULL,
    payload JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_org_events_org_seq
    ON organization_events(organization_id, seq);

CREATE INDEX idx_org_events_org_type_seq
    ON organization_events(organization_id, event_type, seq);

CREATE TABLE item_comments (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    item_id UUID NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    author_id UUID REFERENCES users(id) ON DELETE SET NULL,
    body TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_item_comments_org_item_created
    ON item_comments(organization_id, item_id, created_at ASC);

ALTER TABLE items
    ADD COLUMN assignee_user_id UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN assignee_team_id UUID REFERENCES teams(id) ON DELETE SET NULL,
    ADD COLUMN archived_at TIMESTAMPTZ;

CREATE INDEX idx_items_org_assignee_team_user
    ON items(organization_id, assignee_team_id, assignee_user_id);

CREATE INDEX idx_items_org_board_archived
    ON items(organization_id, board_id, archived_at);
