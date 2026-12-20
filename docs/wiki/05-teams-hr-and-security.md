# 5. Teams, HR & Security

Ashlar is designed to host **Game Dev**, **Biz-Dev**, and **confidential HR / People Ops** in a single workspace without leaking sensitive records across departments.

## Roles & Permissions

| Capability | Owner | Admin | Team Leader / Co-Manager | Member |
| :--- | :---: | :---: | :---: | :---: |
| Manage workspace settings & invites | ✅ | ✅ | — | — |
| Promote/demote Admins & transfer ownership | ✅ | — | — | — |
| Create/move/edit/archive cards & comments | ✅ | ✅ | ✅ | ✅ |
| Manage own department roster & co-managers | ✅ | ✅ | ✅ | — |
| **Permanently delete cards** | ✅ | ✅ | ✅ *(assigned to their team)* | — |
| Access confidential restricted boards | ✅ *(break-glass)* | Only if explicitly added | Only if team/member added | Only if team/member added |
| Export board & communication audit logs | ✅ | Accessible boards | Managed restricted boards | — |

## Departments, Teams & Co-Managers

Open **Workspace Settings → Teams** to organize your studio:

- Create **Departments** and nested sub-teams (with cycle-safe parent selection).
- Assign a **Team Leader** and optional **Co-Managers**.
- Pick a **Team Accent Colour** from the 9-colour palette for clear visual grouping.
- Add or remove team members at any time.

![Workspace Settings Teams and HR privacy](images/05-teams-and-hr.png)

## Confidential Restricted Boards (HR & Safety)

To create a confidential HR, legal, or executive board:

1. Create a board and assign it to the **HR** team (or set **Visibility → Restricted** in **Board Settings**).
2. Explicitly select which **Teams** and **Named Members** may access the board.
3. **Fail-Closed Isolation:** Even organization **Admins** who are *not* on the access list receive **`404 Not Found`** across:
   - Board & card APIs
   - Global Search (`Cmd/Ctrl+K`)
   - Attachments & downloads
   - Org-wide outbound webhooks
   - CSV & JSON exports
4. Only the organization **Owner** retains break-glass recovery access.

> **Admin Self-Lockout Warning:** Ashlar displays an inline warning before saving a restricted board configuration that would remove your own access.

## Inviting Teammates

Open **Workspace Settings → Invites** to generate copyable invite links:

- Invite links use cryptographically random tokens stored only as hashes in PostgreSQL.
- Revoke any unused invite link with one click.
- When SMTP is configured, invites can also be sent via email.

## Password Recovery (With or Without SMTP)

- **Change Password:** Any signed-in user can update their password under **User Menu → Account & Security** (revokes all other active sessions).
- **Self-Service Reset (SMTP enabled):** Click **Forgot password?** on the sign-in screen. Ashlar always returns a generic confirmation (zero account enumeration) and sends an encrypted, single-use reset link expiring in 1 hour.
- **Zero-SMTP Recovery (Owner/Admin-Assisted):** Open **Workspace Settings → Members → Reset Link** to generate a one-time 1-hour link you can share privately. Role hierarchy is strictly enforced (Admins cannot generate reset links for Owners or other Admins).

## Active Sessions & Rate Limiting

- View every active browser/device session in **Account & Security**, revoke individual devices, or click **Sign out all other devices**.
- Login, registration, forgot-password, and reset-password endpoints are protected by sliding-window brute-force rate limiting.
- Session cookies use `HttpOnly; SameSite=Lax`, and automatically enable `Secure` whenever `PUBLIC_BASE_URL` uses `https://` (or `COOKIE_SECURE=true`).

## Compliance & Board Exports (CSV / JSON)

Export data from **Board Settings**:

- **General tab:** Export active (or all, including archived) cards as **CSV** or **JSON**.
- **Audit Log tab:** Export immutable `communication_revisions` and soft-deleted attachment records as **CSV** or **JSON**.

All CSV exports automatically neutralize leading spreadsheet formula characters (`=`, `+`, `-`, `@`, `\t`, `\r`) and send `X-Content-Type-Options: nosniff` + `Cache-Control: no-store`.

---

**Previous:** [← 4. Triage & Communication](04-triage-and-communication.md) · **Next:** [6. Integrations & Self-Hosting →](06-integrations-and-self-hosting.md)
