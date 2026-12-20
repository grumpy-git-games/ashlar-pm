<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../branding/ashlar-banner-dark.jpg" />
    <source media="(prefers-color-scheme: light)" srcset="../branding/ashlar-banner-light.jpg" />
    <img alt="Ashlar Help Wiki" src="../branding/ashlar-banner-light.jpg" width="100%" />
  </picture>
</p>

# Ashlar Help Wiki (v1.0)

Welcome to the **Ashlar** user and administrator guide. Ashlar is a calm, self-hosted project management platform designed for game studios, product teams, and multi-department organizations.

## Contents

| Guide | What You'll Learn |
| :--- | :--- |
| **[1. Getting Started](01-getting-started.md)** | First login, demo sandbox, creating workspaces, theme toggle, profile & accent colours, keyboard shortcuts |
| **[2. Boards, Views & Search](02-boards-and-views.md)** | Kanban, Table & Calendar views, custom item types & fields, `My Focus`, Global Search (`Cmd/Ctrl+K`), My Work, sprints & release notes |
| **[3. Workflows & Automation](03-workflows-and-automation.md)** | Card Summary vs. Edit modals, subtasks, dependencies/blockers, templates, recurring tasks, 9-colour accent coding |
| **[4. Triage & Communication](04-triage-and-communication.md)** | Unified Inbox, feedback triage & external Intake API, team queues, `@mentions`, board notes, attachments, audit log |
| **[5. Teams, HR & Security](05-teams-hr-and-security.md)** | Roles & RBAC, permanent delete rules, departments & co-managers, confidential HR boards, invites, password reset, CSV/JSON exports |
| **[6. Integrations & Self-Hosting](06-integrations-and-self-hosting.md)** | Discord/Slack/generic HMAC webhooks, optional SMTP outbox, Docker Compose, reverse proxy HTTPS, backups |

---

## How Ashlar Fits Together

```mermaid
flowchart LR
    Intake["External Feedback / Intake API"] --> Inbox["Unified Inbox"]
    TeamQ["Team Triage Queue"] --> Inbox
    Notifs["Mentions & Alerts"] --> Inbox
    Inbox -->|"Promote or Link"| Board["Board (Kanban / Table / Calendar)"]
    Board --> Card["Card Summary & Edit"]
    Card --> Sub["Subtasks & Blockers"]
    Card --> Sprint["Sprints & Burndown"]
    Sprint --> Notes["Release Notes (Markdown)"]
    Board --> Audit["Immutable Audit Log & Exports"]
```

---

## Screenshot Capture Checklist

This wiki includes ready-to-fill screenshot slots pointing to `docs/wiki/images/*.png`. Drop PNGs captured from a desktop browser (recommended width **1280px–1440px**, dark or light mode) into `docs/wiki/images/` using these filenames:

- [ ] `docs/wiki/images/01-login-screen.png` — Sign-in screen showing the Ashlar banner and optional demo login
- [ ] `docs/wiki/images/01-account-security.png` — **Account & Security** modal showing Profile accent colour picker and Active Sessions
- [ ] `docs/wiki/images/02-kanban-board.png` — Active Kanban board showing colour-coded cards, column counts, and Milestone Progress bar
- [ ] `docs/wiki/images/02-table-calendar-view.png` — **Table** or **Calendar** view switcher with filters expanded
- [ ] `docs/wiki/images/02-global-search-my-work.png` — **`Cmd/Ctrl+K`** Global Search & My Work modal
- [ ] `docs/wiki/images/03-card-summary-modal.png` — Quick **Card Summary** lightbox (`CardSummaryModal`)
- [ ] `docs/wiki/images/03-card-automation.png` — **Board Settings → Templates & Recurring Tasks** panel
- [ ] `docs/wiki/images/04-unified-inbox.png` — Unified **Inbox** drawer (Notifications, Feedback Triage, Team Queue)
- [ ] `docs/wiki/images/04-board-discussion.png` — **Board Discussion** drawer with `@mentions`, threaded replies, and attachment
- [ ] `docs/wiki/images/05-teams-and-hr.png` — **Workspace Settings → Teams** or restricted HR board privacy warning
- [ ] `docs/wiki/images/06-outbound-webhooks.png` — **Outbound Webhooks** configuration & delivery history

> **Tip:** You can capture all of these quickly against a local sandbox started with `SEED_DEMO_DATA=true` (`ashlar@example.com` / `ashlarexample`).
