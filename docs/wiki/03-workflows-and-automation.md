# 3. Workflows & Automation

Ashlar includes lightweight automation so your team spends less time doing repetitive board maintenance.

## Quick Summary vs. Full Card Editor

- **Card Summary Lightbox (`CardSummaryModal`):** Clicking a card opens a clean, distraction-free summary showing its title, status, priority, accent colour, assignees, due date, description, subtasks progress, and blockers.
- **Full Card Editor (`ItemModal`):** Click **Edit** inside the summary to access all three tabs:
  1. **Details** — title, Markdown description, column/status, card type, priority, team/assignee, story points, due date, accent colour, and custom fields.
  2. **Subtasks & Links** — linked child subtasks, **Blocked By / Blocks** dependencies, and collated player feedback reports.
  3. **Discussion & Files** — card comments, `@mentions`, and local file attachments.

> Unsaved edits are protected: Ashlar keeps your draft intact while you add subtasks or comments, and warns before closing a dirty form.

![Quick Card Summary lightbox](images/03-card-summary-modal.png)

## Linked Subtasks

Break large milestones or features into individually assigned subtasks:

1. Open the parent card → **Subtasks & Links**.
2. Click **Add Subtask** (or link an existing card).
3. Assign each subtask to a teammate or team independently.
4. Progress rolls up visually onto the parent card across Kanban and Summary views.

## Dependencies & Blockers

Mark explicit relationships between cards using **Blocks** and **Blocked By** links:

- Blocked cards display a clear visual indicator so teammates know not to pick them up prematurely.
- **Cycle Protection:** Ashlar enforces acyclic dependency graphs on the backend—trying to create a circular chain (`A → B → A`) is rejected deterministically with a clear error.

## Card Templates

Standardize recurring workflows (such as *Bug Report*, *Patch Release Checklist*, or *Employee Onboarding*):

1. Open **Board Settings → Templates**.
2. Create a template with default title prefix, card type, priority, team, description, accent colour, and **preset subtasks**.
3. When creating a new card (**`N`**), choose the template to populate the card and generate its subtasks in one click.

## Recurring Tasks

Automate routine tasks (e.g., *Weekly Playtest Build*, *Monthly Expense Review*, *Backup Verification*):

1. Open **Board Settings → Recurring Tasks**.
2. Pick a frequency (**Daily**, **Weekly**, or **Monthly**), target column, optional template/subtasks, and default team/assignee.
3. Ashlar's background scheduler automatically creates the next occurrence when due—no external cron job required.

![Board Settings Templates and Recurring Tasks](images/03-card-automation.png)

## Visual Colour Coding (9-Colour Palette)

Ashlar supports consistent, high-contrast accent colours for quick visual scanning in both **Light** and **Dark** themes:

| Level | Where to Set | Where It Appears |
| :--- | :--- | :--- |
| **User Profile** | **User Menu → Account & Security** | Avatars and user chips across the workspace |
| **Team / Department** | **Workspace Settings → Teams** | Team badges, triage queues, and board headers |
| **Card** | **Card Details → Accent Colour** | Crisp left accent border on **Kanban** cards and **Calendar** chips, plus colour dots in **Table** view |

---

**Previous:** [← 2. Boards, Views & Search](02-boards-and-views.md) · **Next:** [4. Triage & Communication →](04-triage-and-communication.md)
