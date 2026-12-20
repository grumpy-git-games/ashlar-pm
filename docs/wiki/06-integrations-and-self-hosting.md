# 6. Integrations & Self-Hosting

Ashlar runs anywhere Docker runs—no external message brokers, Redis clusters, or SaaS dependencies required.

## Outbound Webhooks (Discord, Slack & Generic HMAC)

Configure outbound notifications inside **Workspace Settings → Notifications** (org-wide) or **Board Settings → Webhooks** (board-scoped, including confidential restricted boards):

1. Click **Add Channel** and choose **Discord**, **Slack**, or **Generic Webhook (HMAC-SHA256)**.
2. Paste your destination HTTPS URL and select the events you want delivered (e.g., `item.created`, `item.moved`, `feedback.created`, `comment.created`).
3. Webhook secrets and URLs are encrypted at rest with **AES-256-GCM** using `SESSION_SECRET`.
4. All outbound deliveries pass through:
   - **SSRF protection** (blocks loopback/private/metadata IP ranges unless `ALLOW_INSECURE_WEBHOOKS=true` for local testing).
   - **Automatic retries & dead-letter tracking** visible directly in the channel's delivery history.
   - **HMAC-SHA256 signing** on generic webhooks with one-click secret rotation.

> **Do I need to build a Discord or Slack bot?** No. Just paste a standard Discord channel **Webhook URL** or Slack **Incoming Webhook URL**—Ashlar formats the embeds and deep-links using `PUBLIC_BASE_URL`.

![Outbound Webhooks configuration](images/06-outbound-webhooks.png)

## Optional SMTP Email Outbox

Email is completely optional. Leave `SMTP_HOST` empty to run Ashlar in zero-SMTP mode.

To enable email notifications and self-service password resets, set in `.env`:

```env
PUBLIC_BASE_URL=https://ashlar.example.com
SMTP_HOST=smtp.example.com
SMTP_PORT=587
SMTP_FROM=Ashlar <noreply@example.com>
SMTP_USERNAME=your-smtp-user
SMTP_PASSWORD=your-smtp-password
SMTP_TLS_MODE=starttls
```

Email payloads stored in the retry queue are **encrypted at rest with AES-256-GCM** and automatically wiped to `NULL` after successful delivery or dead-letter.

## Production Deployment (Docker Compose)

```bash
git clone https://github.com/grumpy-git-games/ashlar-pm.git
cd ashlar-pm
cp .env.example .env
```

Edit `.env` with production values:

```env
POSTGRES_PASSWORD=<strong-random-password>
SESSION_SECRET=<at-least-32-chars-of-random-entropy>
PUBLIC_BASE_URL=https://ashlar.example.com
SEED_DEMO_DATA=false
ALLOW_INSECURE_WEBHOOKS=false
# Enable ONLY behind a trusted reverse proxy (Caddy, Nginx, Traefik)
TRUST_PROXY_HEADERS=true
```

Generate a strong `SESSION_SECRET` with:

```bash
openssl rand -hex 32
```

Start the stack:

```bash
docker compose up -d --build
```

Verify health:

```bash
docker compose ps
docker compose logs -f ashlar-pm
```

Ashlar runs all PostgreSQL migrations automatically on boot and binds to `APP_HOST:APP_PORT` (default `0.0.0.0:8080`).

## Reverse Proxy Example (Caddy)

```caddyfile
ashlar.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

When serving over `https://`, set `PUBLIC_BASE_URL=https://ashlar.example.com` and `TRUST_PROXY_HEADERS=true`. Ashlar automatically enables the `Secure` flag on session cookies (`COOKIE_SECURE=true` is also available as an explicit override).

## Backups & Upgrades

### What to Back Up
1. **PostgreSQL 16 database** (all workspaces, boards, cards, audit logs, users, encrypted secrets).
2. **Uploads volume** (`UPLOAD_DIR`, default Docker volume `ashlar_uploads`) containing attachments.
3. **Your `.env` file** — specifically `SESSION_SECRET`! Changing or losing `SESSION_SECRET` invalidates active sessions and prevents decrypting stored webhook/SMTP secrets.

```bash
# Database dump
docker compose exec -T db pg_dump -U ashlar ashlar_pm > ashlar_backup_$(date +%F).sql

# Upgrade Ashlar
git pull origin main
docker compose up -d --build
```

---

**Previous:** [← 5. Teams, HR & Security](05-teams-hr-and-security.md) · **Back to:** [Wiki Home](README.md)
