-- Ashlar (ashlar-pm) Milestone 5 schema additions:
-- Structured async communication, immutable communication audit log,
-- card watchers, board discussion feed, and self-hosted attachments.

-- 1. Extend item_comments with edit timestamp and soft-delete fields
ALTER TABLE item_comments
    ADD COLUMN edited_at TIMESTAMPTZ,
    ADD COLUMN deleted_at TIMESTAMPTZ,
    ADD COLUMN deleted_by UUID REFERENCES users(id) ON DELETE SET NULL;

-- 2. Card communication subscriptions (watchers)
CREATE TABLE item_watchers (
    item_id UUID NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (item_id, user_id)
);

CREATE INDEX idx_item_watchers_org_user
    ON item_watchers(organization_id, user_id);

-- 3. Calm per-board discussion / notes feed
CREATE TABLE board_messages (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    board_id UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    parent_message_id UUID REFERENCES board_messages(id) ON DELETE SET NULL,
    author_id UUID REFERENCES users(id) ON DELETE SET NULL,
    title TEXT,
    body TEXT NOT NULL,
    is_pinned BOOLEAN NOT NULL DEFAULT false,
    promoted_item_id UUID REFERENCES items(id) ON DELETE SET NULL,
    edited_at TIMESTAMPTZ,
    deleted_at TIMESTAMPTZ,
    deleted_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (parent_message_id IS NULL OR parent_message_id <> id),
    CHECK (char_length(body) >= 1 AND char_length(body) <= 4000),
    CHECK (title IS NULL OR char_length(title) <= 200)
);

CREATE INDEX idx_board_messages_org_board_pinned_created
    ON board_messages(organization_id, board_id, is_pinned DESC, created_at DESC);

CREATE INDEX idx_board_messages_org_parent
    ON board_messages(organization_id, parent_message_id)
    WHERE parent_message_id IS NOT NULL;

-- 4. Append-only immutable communication audit history
CREATE TABLE communication_revisions (
    seq BIGSERIAL PRIMARY KEY,
    id UUID UNIQUE NOT NULL,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    board_id UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    entity_type TEXT NOT NULL CHECK (entity_type IN ('item_comment', 'board_message')),
    entity_id UUID NOT NULL,
    item_id UUID REFERENCES items(id) ON DELETE SET NULL,
    action TEXT NOT NULL CHECK (action IN ('created', 'edited', 'deleted')),
    actor_user_id UUID REFERENCES users(id) ON DELETE SET NULL,
    previous_body TEXT,
    new_body TEXT,
    reason TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_comm_revisions_org_board_seq
    ON communication_revisions(organization_id, board_id, seq DESC);

CREATE INDEX idx_comm_revisions_org_entity_seq
    ON communication_revisions(organization_id, entity_type, entity_id, seq ASC);

-- Immutability trigger: blocks all manual UPDATEs while permitting PostgreSQL
-- ON DELETE SET NULL foreign-key cascades when a referenced item or user is deleted.
CREATE OR REPLACE FUNCTION prevent_communication_revision_update()
RETURNS TRIGGER AS $$
BEGIN
    IF (
        (OLD.item_id IS NOT NULL AND NEW.item_id IS NULL AND NOT EXISTS (SELECT 1 FROM items WHERE id = OLD.item_id))
        OR
        (OLD.actor_user_id IS NOT NULL AND NEW.actor_user_id IS NULL AND NOT EXISTS (SELECT 1 FROM users WHERE id = OLD.actor_user_id))
    )
       AND NEW.seq IS NOT DISTINCT FROM OLD.seq
       AND NEW.id IS NOT DISTINCT FROM OLD.id
       AND NEW.organization_id IS NOT DISTINCT FROM OLD.organization_id
       AND NEW.board_id IS NOT DISTINCT FROM OLD.board_id
       AND NEW.entity_type IS NOT DISTINCT FROM OLD.entity_type
       AND NEW.entity_id IS NOT DISTINCT FROM OLD.entity_id
       AND NEW.action IS NOT DISTINCT FROM OLD.action
       AND NEW.previous_body IS NOT DISTINCT FROM OLD.previous_body
       AND NEW.new_body IS NOT DISTINCT FROM OLD.new_body
       AND NEW.reason IS NOT DISTINCT FROM OLD.reason
       AND NEW.created_at IS NOT DISTINCT FROM OLD.created_at
       AND (
           NEW.item_id IS NOT DISTINCT FROM OLD.item_id
           OR (OLD.item_id IS NOT NULL AND NEW.item_id IS NULL AND NOT EXISTS (SELECT 1 FROM items WHERE id = OLD.item_id))
       )
       AND (
           NEW.actor_user_id IS NOT DISTINCT FROM OLD.actor_user_id
           OR (OLD.actor_user_id IS NOT NULL AND NEW.actor_user_id IS NULL AND NOT EXISTS (SELECT 1 FROM users WHERE id = OLD.actor_user_id))
       )
    THEN
        RETURN NEW;
    END IF;

    RAISE EXCEPTION 'communication_revisions is append-only and immutable';
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER trg_communication_revisions_immutable
    BEFORE UPDATE ON communication_revisions
    FOR EACH ROW
    EXECUTE FUNCTION prevent_communication_revision_update();

-- 5. Self-hosted file & screenshot attachments
CREATE TABLE attachments (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    board_id UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    item_id UUID REFERENCES items(id) ON DELETE SET NULL,
    board_message_id UUID REFERENCES board_messages(id) ON DELETE SET NULL,
    uploaded_by UUID REFERENCES users(id) ON DELETE SET NULL,
    original_filename TEXT NOT NULL CHECK (char_length(original_filename) >= 1 AND char_length(original_filename) <= 255),
    content_type TEXT NOT NULL,
    size_bytes BIGINT NOT NULL CHECK (size_bytes > 0),
    sha256 TEXT NOT NULL,
    storage_key TEXT UNIQUE NOT NULL,
    deleted_at TIMESTAMPTZ,
    deleted_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (
        (item_id IS NOT NULL AND board_message_id IS NULL)
        OR (item_id IS NULL AND board_message_id IS NOT NULL)
        OR (deleted_at IS NOT NULL AND item_id IS NULL AND board_message_id IS NULL)
    )
);

CREATE INDEX idx_attachments_org_item
    ON attachments(organization_id, item_id)
    WHERE item_id IS NOT NULL;

CREATE INDEX idx_attachments_org_board_message
    ON attachments(organization_id, board_message_id)
    WHERE board_message_id IS NOT NULL;

-- 6. Extend event_type CHECK constraints on notifications, notification_preferences, and organization_events
ALTER TABLE notifications
    DROP CONSTRAINT IF EXISTS notifications_event_type_check;
ALTER TABLE notifications
    ADD CONSTRAINT notifications_event_type_check CHECK (
        event_type IN (
            'team.task_unassigned',
            'item.assigned',
            'team.leader_assigned',
            'item.comment_added',
            'item.mentioned',
            'board.message_posted'
        )
    );

ALTER TABLE notification_preferences
    DROP CONSTRAINT IF EXISTS notification_preferences_event_type_check;
ALTER TABLE notification_preferences
    ADD CONSTRAINT notification_preferences_event_type_check CHECK (
        event_type IN (
            'team.task_unassigned',
            'item.assigned',
            'team.leader_assigned',
            'item.comment_added',
            'item.mentioned',
            'board.message_posted'
        )
    );

ALTER TABLE organization_events
    DROP CONSTRAINT IF EXISTS organization_events_event_type_check;
ALTER TABLE organization_events
    ADD CONSTRAINT organization_events_event_type_check CHECK (
        event_type IN (
            'org.invite_created',
            'team.task_unassigned',
            'item.assigned',
            'team.leader_assigned',
            'item.comment_added',
            'item.mentioned',
            'board.message_posted'
        )
    );
