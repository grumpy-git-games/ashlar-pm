-- Ashlar (ashlar-pm) Milestone 9 schema additions:
-- Native PostgreSQL full-text search GIN indexes and cross-board "My Work" / calendar indexes.
-- Pure index additions; zero breaking table changes.

-- 1. GIN Full-Text Search Indexes
CREATE INDEX idx_items_search_tsv
    ON items
    USING GIN (
        to_tsvector(
            'english',
            coalesce(title, '')
                || ' '
                || coalesce(description, '')
                || ' '
                || coalesce(deal_contact, '')
                || ' '
                || coalesce(build_version, '')
        )
    );

CREATE INDEX idx_item_comments_search_tsv
    ON item_comments
    USING GIN (to_tsvector('english', coalesce(body, '')))
    WHERE deleted_at IS NULL;

CREATE INDEX idx_board_messages_search_tsv
    ON board_messages
    USING GIN (
        to_tsvector(
            'english',
            coalesce(title, '') || ' ' || coalesce(body, '')
        )
    )
    WHERE deleted_at IS NULL;

-- 2. Cross-Board "My Work" & Calendar Indexes
CREATE INDEX idx_items_org_assignee_active
    ON items(organization_id, assignee_user_id, due_date)
    WHERE archived_at IS NULL;

CREATE INDEX idx_items_org_board_due
    ON items(organization_id, board_id, due_date)
    WHERE archived_at IS NULL AND due_date IS NOT NULL;
