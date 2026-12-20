# 2. Boards, Views & Search

Ashlar gives every department a dedicated workspace board with three views backed by the exact same live PostgreSQL data.

## Kanban View

Drag cards freely between columns and reorder them vertically—even while filters or **`My Focus`** are active. Drop positions are mapped accurately back to the unfiltered column order on the server.

- **Click anywhere on a card** to open the quick **Card Summary** lightbox.
- **Drag the card** to move it across columns or reorder priority.
- **On touch devices**, press and hold briefly before dragging to avoid accidental moves while scrolling.
- **Calm Progress Bar:** Board owners/admins can toggle `gamification_enabled` in **Board Settings** to display a subtle Milestone Progress bar in the header (off by default—no popups, confetti, or leaderboards).

![Ashlar Kanban board with colour-coded cards](images/02-kanban-board.png)

## Table & Calendar Views

Switch views directly from the board header:

- **Table View:** Dense spreadsheet-style overview ideal for sprint grooming, backlog reviews, and bulk status/priority checks. Sort by column, priority, due date, assignee, or type.
- **Calendar View:** Monthly due-date layout showing colour-coded cards on their target dates so you can spot release bottlenecks and overdue items at a glance.

![Table and Calendar views](images/02-table-calendar-view.png)

## Filters & `My Focus`

Use the filter bar (press **`/`** to jump straight to it) to narrow cards by:

- Free-text search (title, summary, or tags)
- Card Type, Priority, Team, Assignee, Category, or Sprint
- **`My Focus`** — one-click toggle showing only cards assigned to you or your teams

> Active filters never interfere with dragging cards on the Kanban board.

## Custom Card Types & Per-Board Fields

Every board can configure its own **Allowed Card Types** (e.g., *Task*, *Bug*, *Feature*, *Policy*, *Deal*) and **Custom Fields** (text, number, currency, date, select, boolean) inside **Board Settings**:

- Game Dev boards might add *Build Version* or *Repro Steps*.
- Biz-Dev boards can track *Deal Value* (currency) or *Partner Stage*.
- HR boards can track *Effective Date* or *Review Cycle*.

## Global Search (`Cmd/Ctrl+K`) & "My Work"

Press **`Cmd+K`** (macOS) or **`Ctrl+K`** (Windows/Linux) from anywhere to open the command palette:

- **Global Search** finds matching cards, board discussion notes, and comments across **every board you have permission to access** (confidential restricted boards you cannot access never appear in results).
- **My Work** gives you a single cross-board queue of cards assigned to you, grouped by due date and status, with blocker indicators so you never miss urgent items on another team's board.

![Global Search and My Work palette](images/02-global-search-my-work.png)

## Sprints, Burndown & Release Notes

Open **Board Settings → Sprints** (or the header Sprint pill) to:

1. Create a sprint with a start date and end date.
2. Assign story points and link cards to the active sprint.
3. Move cards into or out of any **Done** column—Ashlar atomically recalculates today's **Burndown** snapshot (ideal vs. actual remaining points).
4. Open **Release Notes** to export clean, grouped **Markdown** release notes for any sprint or build, ready to paste into Steam, Discord, or GitHub Releases.

---

**Previous:** [← 1. Getting Started](01-getting-started.md) · **Next:** [3. Workflows & Automation →](03-workflows-and-automation.md)
