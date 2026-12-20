# 1. Getting Started

## First Sign-In & Creating a Workspace

When you open a fresh Ashlar instance:

1. Select **Create Account** to register the first user.
2. Enter your **Display Name**, **Email**, **Password** (minimum 8 characters), and **Workspace Name**.
3. The first account automatically becomes the workspace **Owner**.

If you were sent an invite link (`/?invite=<token>`), opening it takes you directly to the workspace join flow—even if you are already signed in to another account. You can also paste an invite token manually from the sign-in screen.

> **Demo Sandbox Mode:** If your instance was launched with `SEED_DEMO_DATA=true`, you can sign in with `ashlar@example.com` / `ashlarexample` to explore sample Game Dev, Biz-Dev, and HR boards. Never run a demo-seeded database in production.

![Ashlar sign-in screen](images/01-login-screen.png)

## Navigating the Top Bar

From left to right, the top bar gives you fast access to:

- **Workspace & Board Switcher** — jump between boards (confidential HR boards show a lock badge).
- **Global Search (`Cmd/Ctrl+K`)** — search across every board you can access, or open **My Work**.
- **View Switcher** — toggle between **Kanban**, **Table**, and **Calendar**.
- **Unified Inbox** — view unread notifications, feedback triage, and team triage counts in one drawer.
- **Board Discussion** — open threaded board-level notes and announcements.
- **New Card (`N`)** — create a card (or start from a saved Card Template).
- **User Menu** — switch **Light / Dark** theme, open **Account & Security**, open the in-app **Workspace Guide**, or sign out.

## Theme, Profile & Accent Colours

Ashlar respects your OS `prefers-color-scheme` automatically, and you can toggle **Light** or **Dark** mode at any time from the **User Menu**.

Open **User Menu → Account & Security** to:

- Update your **Display Name**.
- Choose a personal **Accent Colour** (9 curated high-contrast options) used to identify your avatar and badges.
- **Change Password** (automatically signs out other devices).
- Inspect and revoke **Active Sessions** across browsers and devices.

![Account and Security modal with accent colour picker](images/01-account-security.png)

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| **`Cmd+K` / `Ctrl+K`** | Open Global Search & cross-board My Work |
| **`N`** | Create a new card on the active board |
| **`/`** | Focus the live board search & filter bar |
| **`Escape`** | Close the active modal, drawer, or popover |

---

**Next:** [2. Boards, Views & Search →](02-boards-and-views.md)
