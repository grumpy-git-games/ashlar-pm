-- Ashlar (ashlar-pm) board team-access scoping
-- Boards with zero rows in board_teams are visible to all organization members.
-- Boards with one or more rows in board_teams are visible only to org owners/admins
-- and members belonging to at least one of the listed teams.

CREATE TABLE board_teams (
    board_id UUID NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    organization_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    team_id UUID NOT NULL REFERENCES teams(id) ON DELETE CASCADE,
    PRIMARY KEY (board_id, team_id)
);

CREATE INDEX idx_board_teams_org_team ON board_teams(organization_id, team_id);
