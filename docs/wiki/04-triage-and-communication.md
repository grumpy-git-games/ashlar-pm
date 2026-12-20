# 4. Triage & Communication

Ashlar keeps raw bug reports, team handoffs, and internal discussion organized without drowning your Kanban columns in noise.

## The Unified Inbox

The **Inbox** drawer (top bar) combines three quiet workflows into one place:

1. **Notifications** — `@mentions`, assignments, watched card updates, and team leader alerts. Clicking any alert navigates directly to the target board, card, or discussion message.
2. **Feedback Triage** — raw player/customer reports waiting to be reviewed before entering the board.
3. **Team Triage Queue** — cards assigned to a **Team** without an individual assignee yet.

![Unified Inbox drawer](images/04-unified-inbox.png)

## Feedback Triage & Duplicate Collation

Keep unverified playtest or customer submissions out of your sprint backlog until someone triages them:

- **Promote** — converts a feedback report into a new card using the board's allowed card types.
- **Link Existing** — attaches the report to an existing card and increments its deterministic **`feedback_count`** badge (e.g., `×4 reports`) so high-demand bugs surface naturally.
- **Dismiss** — archives spam or non-actionable reports cleanly.

### External Intake API (`POST /api/v1/intake`)

Send in-game bug reports, web contact forms, or Discord bot submissions straight into a board's Feedback Triage inbox using a scoped bearer token:

1. Open **Board Settings → Intake Tokens** and generate a token (shown once—store it securely).
2. Send a `POST` request from your game client or backend:

```bash
curl -X POST https://ashlar.example.com/api/v1/intake \
  -H "Authorization: Bearer <YOUR_INTAKE_TOKEN>" \
  -H "Content-Type: application/json" \
  -d '{
    "title": "Crash when opening inventory on Linux",
    "body": "Reproduced on build 0.8.4 after picking up a relic.",
    "source": "in-game",
    "reporter_email": "player@example.com"
  }'
```

The endpoint is protected by sliding-window rate limiting (configured with `TRUST_PROXY_HEADERS` behind a reverse proxy).

```mermaid
flowchart LR
    Game["Game Client / Web Form"] -->|"POST /api/v1/intake"| API["Ashlar Intake API"]
    API --> Triage["Feedback Triage (Inbox)"]
    Triage -->|"Promote"| Card["New Board Card"]
    Triage -->|"Link Existing"| Count["Existing Card (×N reports)"]
    Triage -->|"Dismiss"| Done["Archived Report"]
```

## Team Triage Handoffs

Need to send work to another department without knowing who is free?

1. Assign the card to a **Team** and leave the individual **Assignee** blank.
2. The card automatically enters that team's **Team Triage Queue** inside the **Inbox** and sends a calm alert to the **Team Leader**.
3. The Team Leader (or any teammate) assigns or claims the card in one click, clearing the triage alert automatically.

## Board Discussions, `@mentions` & Watchers

Open **Board Discussion** from the top bar for threaded team notes, design decisions, and announcements tied to a board:

- **Safe Markdown** — format code blocks, lists, links, and quotes safely.
- **`@mentions`** — type `@` in any comment or discussion note to notify a teammate directly.
- **Turn into Card** — promote any discussion message straight into a board card while preserving the link back to the original conversation.
- **Card Comments & Watchers** — discuss directly on cards inside **ItemModal → Discussion & Files**.

![Board Discussion drawer with mentions and attachments](images/04-board-discussion.png)

## Self-Hosted Attachments

Attach screenshots, logs, PDFs, or build notes to cards and board discussions:

- Files are stored locally on disk under `UPLOAD_DIR` (default `./uploads`, Docker volume `ashlar_uploads`).
- Every upload is verified with a **SHA-256** checksum and enforces `MAX_UPLOAD_BYTES` (default 10 MiB; hard cap 50 MiB).
- Deleting an attachment performs a **soft delete** for audit retention while removing it from active view.

## Immutable Compliance Audit Log

For HR, safety, and accountability, every edit or deletion of a card comment, board discussion note, or attachment is recorded in an append-only **`communication_revisions`** table.

- Original text, editor identity, and timestamps are preserved historically.
- Authorized board managers can inspect, filter by actor/keyword, and export the log under **Board Settings → Audit Log**.

---

**Previous:** [← 3. Workflows & Automation](03-workflows-and-automation.md) · **Next:** [5. Teams, HR & Security →](05-teams-hr-and-security.md)
