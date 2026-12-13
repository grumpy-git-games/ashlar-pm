# SPEC_7.md — Ashlar (`ashlar-pm`) Milestone 7 Specification

## 1. Goals & Philosophy
Milestone 7 is a dedicated **UI/UX Workflow Hardening, Accessibility & Ergonomics** pass across Ashlar's frontend, directly resolving all P0–P2 issues surfaced in the post-M6 workflow audit while strictly honoring `AGENTS.md`:
- **Zero Database Migrations & Zero New Dependencies:** Uses standard React (`createPortal` from `react-dom`), TypeScript, Tailwind CSS, existing `@dnd-kit/core` (`PointerSensor`, `TouchSensor`, `KeyboardSensor`), and existing Milestone 1–6 REST APIs.
- **Calm, Predictable State:** Eliminate silent draft loss, cross-board confidential draft leaks, filter-corrupted DnD indices, double-fetching on login/demo-switch, and broken notification/email deep links.
- **Keyboard, Touch & Mobile First-Class:** Every modal/drawer supports `Escape`, dialog ARIA semantics, labeled controls, and consistent backdrop dismissal; Kanban cards are openable via keyboard and draggable on touch devices without colliding with vertical scrolling; mobile headers and filter bars stop crowding out the board.

---

## 2. Shared UI Primitives & UX Patterns (Frontend Architecture)

Introduce three small, reusable, zero-dependency frontend building blocks under `/frontend/src/components/`:

1. **`ModalShell.tsx` (Portal Modal & Drawer Primitive):**
   - Renders into `document.body` via `createPortal` (eliminating CSS `backdrop-filter` / `transform` containing-block bugs like `TopBar`'s `backdrop-blur`).
   - Sets `role="dialog"`, `aria-modal="true"`, and `aria-labelledby`.
   - Handles `Escape` key dismissal (skipping dismissal when a nested autocomplete like `MentionTextarea` already handled `Escape`, or invoking an optional `onRequestClose` unsaved-changes guard).
   - Consistent backdrop click-to-close (routing through `onRequestClose`), accessible `<X />` close button (`aria-label="Close"`), and restores focus to the previously focused element on unmount.
   - Exports a lightweight open-overlay counter/registry (e.g. `hasOpenOverlay()`) so `App.tsx` global keyboard shortcuts (`/` and `N`) are automatically suppressed whenever ANY modal or drawer—including `TopBar`'s Create Board modal—is open.

2. **`ConfirmAction.tsx` (Inline Two-Step Confirmation Control):**
   - Replaces single-click irreversible actions across modals/settings/drawers without using browser `window.confirm()`.
   - Clicking once reveals a compact inline `"Confirm?"` + `"Cancel"` pair (supporting custom warning text, e.g., HR self-lockout warning when restricting a board, or rotating a live HMAC signing secret).
   - Used consistently for: removing org members, revoking invites, deleting teams/categories/card types/columns/custom fields, revoking intake tokens, rotating HMAC secrets, deleting webhooks, deleting attachments/comments/board notes, dismissing feedback, completing sprints, resetting Demo Data, and switching a board to `Restricted` when the acting non-owner admin would lose access.

3. **`ToastProvider.tsx` / `useToast` (Calm Non-Intrusive Feedback):**
   - Lightweight bottom-right toast stack (`role="status"` / `role="alert"`, auto-dismiss after 4s, manual dismiss button, max 3 visible, slate/brass palette matching Light & Dark themes).
   - Provides crisp confirmation for inline actions that otherwise appear silent: card created/saved/moved/archived, feedback promoted/linked/dismissed, discussion note promoted ("Turn into Card" with clickable **"Open Card"** action!), team task claimed/assigned, inline rename saved, webhook retried, invite link copied, etc.

---

## 3. Detailed Workflow Specifications

### 3.1 Deep Links, URL Synchronization & Stable Workspace Lifecycle (`App.tsx`, `AuthScreen.tsx`)
- **Deep Link Consumption:**
  - Parse `?board=<uuid>`, `&item=<uuid>`, `&discussion=<uuid|1>`, and `?invite=<token>` from `window.location.search` on startup and post-login.
  - On initial load / sign-in: if `?board=` matches an accessible board, select that board (overriding `boards[0]`). If `&item=` is present, open `ItemModal` for that item (automatically loading with `includeArchived=true` fallback if the item isn't in active items). If `&discussion=` is present, open `BoardDiscussionDrawer` (and highlight/scroll to the target `board_message_id` when a UUID is given).
- **URL State Sync:**
  - Keep `window.history.replaceState` synchronized when switching boards (`/?board=<id>`), opening/closing a card (`&item=<id>`), or opening/closing discussion (`&discussion=1`), preserving clean reload and copy-URL sharing.
- **Cross-Board Notification Navigation (`handleNavigateNotification`):**
  - Make `handleNavigateNotification` `async`: when `targetBoardId !== activeBoardId`, `await` loading that board's state and resolve `notification.item_id` against the *returned* board state (with archived-item fallback) before opening `ItemModal`.
  - For `board.message_posted` and board-level `item.mentioned`, wait for the target board to load, open `BoardDiscussionDrawer`, and pass `focusMessageId = payload.board_message_id` to highlight/scroll to the post.
  - For `team.leader_assigned`, open `WorkspaceSettingsModal` directly on the `teams` tab.
- **Eliminate Double-Loading & Active-Board Resets:**
  - Decouple the mount-only `api.me()` bootstrap `useEffect` from `auth?.user.id` / `auth?.role` dependencies so logging in, switching Demo personas, or logging out never re-fires redundant `api.me()` + `loadWorkspace(undefined)` resets.
  - Preserve `activeBoardId` cleanly when switching Demo personas (falling back to `boards[0]` only if the newly active persona lacks access to the current board, e.g., switching from HR Lead to a non-HR Admin).
- **Auth & Boot Error Resilience:**
  - On startup, distinguish `401 Unauthorized` from `api.me()` (show `AuthScreen`) versus transient network/5xx failures during `loadWorkspace` (keep the authenticated session and show a dismissible error banner with a **"Retry"** button instead of logging the user out).
  - On `AuthScreen` sign-in with an `?invite=` token: if `api.acceptInvite` fails after login, pass the error message up to the workspace error banner (or toast) and clear/handle `?invite=` cleanly so the user always sees why the invite could not be accepted.
  - Always expose an `"Accept invite"` tab or toggle on `AuthScreen` so users with a raw token can paste it even without `?invite=` in the URL; add a helper note for existing-account users to use `"Sign in"` with the invite link; mark `"Workspace name"` as `(optional)`; remove `minLength={8}` / `"Minimum 8 characters"` from `login` mode; add a password visibility toggle; associate all `<label htmlFor>` / `id` attributes.
  - If an already-authenticated user visits `/?invite=<token>`, show a clean inline confirmation modal/banner ("Accept workspace invitation?") before calling `api.acceptInvite`, rather than auto-accepting silently on page load.
- **Calm Notification Freshness & Dismissible Errors:**
  - Refresh notifications on `window` `focus` / `visibilitychange` (throttled to >= 30s) and add a manual Refresh icon button inside `NotificationsPopover`.
  - Add a dismiss (`X`) button and `role="alert"` to the global error banner in `App.tsx`, and wrap unhandled async actions (`handleMarkNotificationRead`, `handleMarkAllNotificationsRead`, `handleArchiveToggle`, `handleDeleteItem`, `handleSelectSprint`, `handleLogout`) in `try/catch` with user-visible error feedback.

### 3.2 Accurate Drag-and-Drop, Keyboard Cards & Responsive Board Shell
- **Filter-Safe DnD Positioning (`BoardView.tsx`, `App.tsx`):**
  - Pass both `unfilteredItems` (`boardState.items`) and `filteredItems` (`filteredBoardState.items`) (or compute target index against `boardState.items`) so dropping a card onto another card `overCard` resolves `overCard`'s exact index in the **unfiltered** target column (never the filtered slice index!).
  - Dropping onto an empty column appends to the end of the unfiltered column. Dropping a card back onto its own unfiltered `(column_id, position)` is a clean no-op.
  - Replace the heavy 10-request `refreshActiveBoard()` after every card drag with a targeted refresh (`getBoardState` + `getSprintBurndown` if sprint selected + lightweight notifications refresh) guarded by a monotonic request sequence counter so rapid drags never overwrite newer optimistic state.
- **Keyboard-Accessible Cards & Conflict-Free Touch Drag (`KanbanCard.tsx`, `BoardView.tsx`):**
  - Separate card activation from drag initiation: render a dedicated visible-on-hover/focus drag handle (`GripVertical`, `touch-none`, `aria-label="Drag card"`, carrying `{...attributes}` and `{...listeners}`), while making the card title/body a proper interactive `<button>` (or click target) so keyboard users pressing `Enter`/`Space` open `ItemModal` and touch users can scroll columns cleanly without accidental drags.
  - Add `TouchSensor` (`activationConstraint: { delay: 200, tolerance: 8 }`) alongside `PointerSensor` (`distance: 6`) and `KeyboardSensor` in `BoardView.tsx`.
- **Responsive Chrome & Filter Clarity (`TopBar.tsx`, `BoardHeader.tsx`, `BoardFilterBar.tsx`, `KanbanColumn.tsx`, `KanbanCard.tsx`):**
  - Fix `TopBar` containing-block bug: render Create Board modal through `ModalShell` (`createPortal`), and dismiss User Menu & Notifications Popover via `document` `mousedown` + `Escape` listeners (no `fixed inset-0` trapped inside `<header className="backdrop-blur">`).
  - Reset `selectedCategoryFilter` when switching orgs, creating a board outside the selected category, or navigating via notifications.
  - Disable/hide `"New Card"` when `activeBoard` is `null`, and provide a **"Create Board"** CTA button in the empty workspace state.
  - Anchor `NotificationsPopover` cleanly on small screens (`fixed inset-x-3 top-16 sm:absolute sm:inset-x-auto sm:right-0 sm:top-auto sm:w-80`) so it never clips off mobile viewports.
  - Compact mobile chrome: collapse secondary `BoardFilterBar` dropdowns behind a clean **"Filters (N)"** toggle button on `< md` viewports while keeping Search + `My Focus` directly accessible; truncate long `My Focus (...)` labels (`max-w-[180px] truncate`); make `"Clear"` reset sprint filter too (or show an explicit active-filter summary); exclude archived items from `BoardHeader` Milestone Progress calculations even when `"Archived"` is checked.
  - Show a clear **"No cards match active filters"** banner with a one-click **"Reset filters"** button in `BoardView` when `boardState.items.length > 0` but `filteredBoardState.items.length === 0`.
  - Fix `KanbanCard` overdue date check to compare against **local** `YYYY-MM-DD` (not UTC `toISOString()`), fix negative `deal_value_cents` formatting (`-$100`, not `$-$100`), add `break-words line-clamp-3` to titles and truncation to card custom field badges.

### 3.3 Card Detail (`ItemModal`), Board Discussion (`BoardDiscussionDrawer`) & Triage Drawers
- **`ItemModal.tsx`:**
  - **Fix Unsaved Edit Wipe:** Key form-hydration `useEffect` strictly on `[open, editingItem?.id]` (never on `columns` or `itemTypes` references).
  - **Column / Status Selector on Existing Cards:** Render the Column `<select>` for existing cards too; changing it calls `onMoveItem` (or saves alongside `Save changes` via `api.moveItem`) so keyboard/mobile/deep-link users can see and update card status directly inside the modal.
  - **Clean Structured Layout & Clear Save Semantics:**
    - Use `ModalShell` with a pinned header, **pinned error banner** right below the header, and for existing cards a 3-tab bar: **`Details`** (metadata, description with Edit/Preview safe-Markdown toggle, custom fields), **`Subtasks & Links`** (subtasks + linked feedback, showing counts), and **`Discussion & Files`** (attachments + comments, showing counts).
    - Track `isDirty` on the `Details` form: highlight `"Save changes"` only when dirty, clarify instant-save sections, and prompt with inline confirmation if the user attempts to close (`X` / `Cancel` / `Escape` / backdrop) or jump to a Parent/Subtask card with unsaved `Details` edits.
  - **Confidential Board Assignee Filtering:** Filter card & subtask assignee team/user dropdowns to the board's authorized audience (`filterBoardMentionAudience`) on `restricted` boards, and pass filtered lists to `resolveMentionsFromBody`.
  - **Resilient Data Loading & Inline Lightbox:** Replace silent `Promise.all` catch in `loadItemExtras` with `Promise.allSettled` + visible error banner with **"Retry"**; add a clean inline image lightbox preview modal for image attachments; add busy/disabled state + inline `ConfirmAction` on comment/attachment delete.
- **`BoardDiscussionDrawer.tsx` & `MentionTextarea.tsx`:**
  - **Eliminate Confidential Draft Leakage:** Reset `showComposer`, `newTitle`, `newBody`, `newPinned`, `pendingFiles`, `replyingToId`, `replyBody`, `editingId`, and `error` whenever `boardId` changes!
  - **Fix Upward Mention Dropdown Clipping:** Upgrade `MentionTextarea` to inspect `getBoundingClientRect()` when opening and flip downward (`top-full mt-1`) whenever `< 240px` vertical room exists above the textarea; add `aria-expanded`, `aria-controls`, `aria-activedescendant`, scroll-into-view for keyboard navigation, a `"+N more"` overflow indicator when matches exceed 8, and a consistent explicit submit hint (no silent bare-Enter submit discrepancy).
  - **Attachment Retry & Reply Uploads:** In `handleCreateNote`, once the note is created, immediately refresh messages and clear the note title/body even if a subsequent attachment upload fails (displaying an upload error banner instead of leaving the composer open to create duplicate notes). Add an inline `Attach` button to replies and disable/explain `"Promoted to Card"` if the target card is archived/deleted (or fetch/open archived item cleanly). Support `focusMessageId` highlighting from deep links/notifications.
- **`TriageDrawer.tsx` & `TeamTriageDrawer.tsx`:**
  - `TriageDrawer`: Populate promotion buttons dynamically from the board's `allowed_item_types` (defaulting to board default + allowed types, supporting HR/Sales custom card types instead of hardcoded Bug/Task); fix the `statusTab` race when creating feedback from `Linked`/`Dismissed` tabs; exclude archived items from `"Link Existing"` and show `"Showing 8 of N"` if truncated; make linked card titles clickable to open `ItemModal`; add inline confirmation for Dismiss and toast confirmations.
  - `TeamTriageDrawer`: Add a **"View Card"** button on each triage item to open `ItemModal` (switching boards cleanly if needed); group assignee `<select>` into `<optgroup label="Team Members">` and `<optgroup label="Other Eligible Members">` (filtered by restricted-board access where applicable); show `"Assigning…"` busy feedback and toast confirmations.

### 3.4 Settings Modals, Webhooks & Secondary Modals Polish
- **`BoardSettingsModal.tsx`:**
  - Fix initialization `useEffect` (key on `[open, board.id]`, not `columns`) so toggling settings never resets `activeTab` to `'general'`, never wipes an uncopied one-time `newPlaintextToken`, and never fires redundant token fetches.
  - Add an explicit inline **Admin Self-Lockout Warning** (`ConfirmAction`) before switching a board to `Restricted` (or removing oneself from `board_members`/`board_teams`) if the current non-owner Admin would lose access.
  - Pin error banner above the scroll body; add email disambiguation + quick search on the HR named-members list; support `Enter` key + toast confirmation on inline column renames; add `Load more` pagination (`after_seq`) + search/actor filter + card title display on the Communication Audit Log; fix column reorder arrow icons (`ArrowLeft`/`ArrowRight` + `aria-label`).
- **`WorkspaceSettingsModal.tsx`:**
  - Fix Owner role display for non-owner Admins: render Owner rows with a read-only `"Owner"` badge (never an enabled `<select>` that falls back to `"Admin"`!).
  - Pin error banner above scroll area; add loading spinners to Invites & Notifications tabs (no empty-state flash); filter out descendants as well as self in Parent Department `<select>`; add `Enter` key + saved toast on blur-saved fields; add tooltip explaining the `Chat` notification toggle (or clearly label it `"In-App / Outbound Channel"` status); add inline `ConfirmAction` to all destructive buttons.
- **`OutboundWebhooksPanel.tsx`:**
  - Add inline **Edit** mode for existing channels (`PATCH /api/v1/outbound-channels/:id` for `name`, optional new `target_url`, and `event_types`) so users don't have to delete & recreate webhooks just to toggle an event subscription!
  - Add full error tooltip / expandable error detail on `last_error` and `testResult` (no silently truncated diagnostics), show `next_attempt_at` on `Retrying` rows, add `"Adding…"` button label, and wire `ConfirmAction` for Delete and Rotate Signing Secret.
- **`ReleaseNotesModal.tsx`, `SprintManagerModal.tsx`, `WorkspaceGuideModal.tsx`, `DemoBanner.tsx`:**
  - `ReleaseNotesModal`: Reset `sprintId`/`buildVersion` when `boardId` changes; use sanitized sprint name (not raw UUID) in downloaded `.md` filenames; add Preview / Raw Markdown toggle.
  - `SprintManagerModal`: Separate `creating` vs `updatingSprintId` busy flags (no `"Creating…"` flicker when activating/completing); reset form/error on open/board change; add `min={startDate}` date validation; confirm completing an active sprint.
  - `WorkspaceGuideModal`: Update Admin & Team Leader cards to accurately describe HR restricted-board isolation and co-manager permissions; cap `People & Roles` height with `max-h-60 overflow-y-auto`.
  - `DemoBanner`: Replace `role="status"` on the interactive toolbar with `<section aria-label="Demo sandbox controls">`; add inline `ConfirmAction` before `"Reset Demo Data"`; keep the `"Switch to Ashlar Demo to reset"` hint visible on mobile.
