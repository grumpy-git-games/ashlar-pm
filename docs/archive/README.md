# Historical Specs & Milestone Archive

This directory preserves the original engineering design specifications (`specs/`) and vertical-slice execution plans (`milestones/`) written while building Ashlar **v1.0**.

For current, user-facing documentation, see the **[Ashlar Help Wiki](../wiki/README.md)** and the root **[README.md](../../README.md)**.

> **Historical note:** Component names in older specs may reflect earlier architecture. Most notably, `TriageDrawer.tsx`, `TeamTriageDrawer.tsx`, and `NotificationsPopover.tsx` (referenced in `SPEC_7.md`, `SPEC_9.md`, and related milestones) were later unified into `frontend/src/components/InboxDrawer.tsx` during the v1.0 UI/UX polish pass.

## Milestone Index

| Milestone | Spec | Checklist | Scope |
| :---: | :--- | :--- | :--- |
| **1** | [SPEC.md](specs/SPEC.md) | [MILESTONE_1.md](milestones/MILESTONE_1.md) | Core auth, multi-tenancy, Kanban boards, feedback triage, calm progress bar |
| **2** | [SPEC_2.md](specs/SPEC_2.md) | [MILESTONE_2.md](milestones/MILESTONE_2.md) | Card comments, sprint planning, burndown, Markdown release notes, external intake API |
| **3** | [SPEC_3.md](specs/SPEC_3.md) | [MILESTONE_3.md](milestones/MILESTONE_3.md) | Multi-department teams, leaders/co-managers, invites, notifications, team triage |
| **4** | [SPEC_4.md](specs/SPEC_4.md) | [MILESTONE_4.md](milestones/MILESTONE_4.md) | Custom item types, per-board custom fields, linked subtasks, restricted HR boards |
| **5** | [SPEC_5.md](specs/SPEC_5.md) | [MILESTONE_5.md](milestones/MILESTONE_5.md) | Board discussion notes, `@mentions`, watchers, attachments, immutable audit revisions |
| **6** | [SPEC_6.md](specs/SPEC_6.md) | [MILESTONE_6.md](milestones/MILESTONE_6.md) | Outbound Discord/Slack/generic HMAC webhooks, retry queue, optional SMTP outbox |
| **7** | [SPEC_7.md](specs/SPEC_7.md) | [MILESTONE_7.md](milestones/MILESTONE_7.md) | UI/UX workflow hardening, deep links, filter-safe DnD, modal/toast primitives |
| **8** | [SPEC_8.md](specs/SPEC_8.md) | [MILESTONE_8.md](milestones/MILESTONE_8.md) | v1.0 production readiness: secure cookies, rate limiting, password reset, CSV/JSON exports |
| **9** | [SPEC_9.md](specs/SPEC_9.md) | [MILESTONE_9.md](milestones/MILESTONE_9.md) | Table & Calendar views, `Cmd/Ctrl+K` Global Search, cross-board My Work |
| **10** | [SPEC_10.md](specs/SPEC_10.md) | [MILESTONE_10.md](milestones/MILESTONE_10.md) | Dependencies/blockers, card templates, recurring tasks, 9-colour accent coding |
