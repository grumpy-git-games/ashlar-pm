-- Ashlar (ashlar-pm) Milestone 6 schema additions:
-- Outbound webhook channels (Discord, Slack, Generic HMAC-SHA256)
-- and PostgreSQL transactional outbox / delivery audit log for webhooks & SMTP email.

CREATE TABLE outbound_channels (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    board_id UUID REFERENCES boards(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (char_length(name) >= 1 AND char_length(name) <= 100),
    provider TEXT NOT NULL CHECK (provider IN ('discord', 'slack', 'generic')),
    target_url_encrypted BYTEA NOT NULL,
    target_url_masked TEXT NOT NULL,
    signing_secret_encrypted BYTEA,
    event_types TEXT[] NOT NULL CHECK (cardinality(event_types) >= 1),
    is_enabled BOOLEAN NOT NULL DEFAULT true,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_outbound_channels_org_board_enabled
    ON outbound_channels(organization_id, board_id)
    WHERE is_enabled = true;

CREATE TABLE outbound_deliveries (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    board_id UUID REFERENCES boards(id) ON DELETE SET NULL,
    channel_id UUID REFERENCES outbound_channels(id) ON DELETE SET NULL,
    delivery_kind TEXT NOT NULL CHECK (delivery_kind IN ('webhook', 'smtp_email')),
    event_type TEXT NOT NULL,
    recipient_summary TEXT NOT NULL,
    payload JSONB,
    payload_encrypted BYTEA,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'delivered', 'failed', 'dead_letter')),
    attempt_count INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 5,
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_http_status INTEGER,
    last_error TEXT,
    delivered_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_outbound_deliveries_due
    ON outbound_deliveries(status, next_attempt_at)
    WHERE status IN ('pending', 'failed');

CREATE INDEX idx_outbound_deliveries_org_created
    ON outbound_deliveries(organization_id, created_at DESC);

CREATE INDEX idx_outbound_deliveries_channel_created
    ON outbound_deliveries(channel_id, created_at DESC)
    WHERE channel_id IS NOT NULL;
