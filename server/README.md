# Vouy on your own server

**Very early beta.** Keep copies of anything that matters.

Run Vouy on a computer that is always on, and connect the Vouy desktop app or Web Beta (`/beta`) to it. Your projects, chats, org policy (up to **10 seats**), Google OAuth, and model keys stay on your server. A task goes on when you close your laptop.

## Quick start (Docker or Bare Server)

### Option A — Interactive CLI Setup Wizard

Run the setup wizard on a bare server or inside Docker:

```bash
vouy-server setup
# or with Docker:
docker run --rm -it -v vouy-data:/data ghcr.io/mohameodo/vouy-server:beta setup
```

The wizard walks you through:
1. **Hosting mode**: `docker`, `reverse-proxy` (Caddy / Nginx / Cloudflare Tunnel), or `bare` (built-in TLS)
2. **Public host/domain & port**
3. **Organization name & Admin email** (hard cap: **10 seats**)
4. **Google OAuth** (`GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, with auto-computed `<public_url>/auth/google/callback`)
5. **Optional provider API keys** (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, `OPENROUTER_API_KEY`)

It saves private `0600` config files (`/data/org/org.json` and `/data/org/secrets.env`) and prints your exact start command, Admin Panel URL (`/admin`), and one-time desktop connect link.

### Option B — Docker Compose + One-Time Web Setup Wizard (`/setup`)

1. Put [compose.yaml](compose.yaml) in an empty folder on the server.
2. Optionally copy [env.example](env.example) next to it as `.env`.
3. Start the container:

```bash
docker compose up -d
```

4. Open **`https://<your-host>:7332/setup`** in your browser to finish the one-time Web Setup Wizard, then manage your team at **`/admin`**.

To stay on one version, write its number in place of `beta` in `compose.yaml`, for example `vouy-server:0.1.49`.

### Connect the Desktop App

In the Vouy app, open **Settings**, **General**, **Your servers**:
- Click **Connect with Google** (launches `<server>/auth/google?client=desktop`), **or**
- Paste a one-time link from the setup output or `docker compose exec vouy vouy-server link`.

### Connect the phone app

On a computer that is already connected, open **Settings**, **General**, **Your servers** and press **Pair mobile app** next to the server. In Vouy on the phone, tap **Scan the code**. `/admin` shows a code under **Connect link**, and so does `docker compose exec vouy vouy-server link` in a terminal once `VOUY_HOST` is set. Without a camera, paste the link under **Paste a link instead**. Each link works once, for one hour, and only an admin can make one. See [mobile/README.md](../mobile/README.md).

## Admin Panel & 10-Seat Organization Policy

Open **`/admin`** on your server (or the **Admin** view inside `vo.uy/beta` while connected to your server):

- **Hard 10-seat cap**: Enforced server-side on every invite (`POST /api/admin/members`) and Google OAuth login (`403 Org seat limit reached (10/10)`).
- **Realtime WebSocket sync (`/ws`)**: Toggling features (`allow_web_beta`, `allow_desktop_app`, `allow_mobile_app`, `allow_terminal`, `allow_browser_preview`, `allow_glide`), toggling providers, or disabling/removing a member immediately broadcasts an `org_update` event and disconnects any active WebSocket session belonging to a disabled or removed user.
- **Last-admin protection**: The server blocks disabling, demoting, or removing the last active admin.

Need a fresh admin session token from the terminal?

```bash
docker compose exec vouy vouy-server admin-token
```

## Who can connect (legacy device links)

```bash
docker compose exec vouy vouy-server devices
```

```bash
docker compose exec vouy vouy-server remove "My laptop"
```

A removed device is cut off within 20 seconds (disabled org members are cut off immediately).

## How it keeps you safe

- **The connection is always encrypted.** Self-signed TLS with certificate pinning for bare/Docker installs, or HTTPS via your reverse proxy (`VOUY_PROXIED=1`).
- **Agents work in a box.** They run as a plain user (`uid 10001`) in a container with a read-only filesystem, and write only to `/work`, their own home, and `/tmp`. They cannot read `/data/gate` or `/data/org` (`0700` dirs / `0600` files).
- **Constant-time HMAC-SHA256 sessions & single-use OAuth CSRF state.** Raw provider keys and `GOOGLE_CLIENT_SECRET` are never returned by `/api/admin/state`.

## With a proxy in front

If Caddy, Traefik, Nginx, or Cloudflare Tunnel already gives you `https`, set `VOUY_PROXIED=1` and `VOUY_HOST=vouy.example.com` in `.env`. Change the port mapping in `compose.yaml` to `127.0.0.1:7332:7332`.

## Settings

| Name | What it does |
| --- | --- |
| `VOUY_HOST` | Public host/domain for links and Google OAuth callback URL. |
| `VOUY_ORG_NAME` | Organization name when bootstrapping via env. |
| `VOUY_ADMIN_EMAIL` | Initial admin email when bootstrapping via env. |
| `VOUY_SETUP_REQUIRED` | Set to `1` to keep `/setup` available until submitted. |
| `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET` | Google OAuth 2.0 credentials (`<public_url>/auth/google/callback`). |
| `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, `OPENROUTER_API_KEY` | Optional model provider keys (also manageable in `/admin`). |
| `VOUY_MODEL` | First model for new tasks. |
| `VOUY_PROVIDER_URL`, `VOUY_PROVIDER_KEY` | Custom OpenAI-compatible provider over `https`. |
| `VOUY_PROXIED` | `1` when a reverse proxy handles TLS. |
| `VOUY_LISTEN` | Address and port inside the container (`0.0.0.0:7332` default). |
| `VOUY_NAME` | The name a phone shows for this server |
| `VOUY_RUNS` | How many phone tasks may be open at once, 16 if not set |
| `VOUY_PUSH_RELAY` | The push relay that sends phone notifications (see `mobile/relay`). Notifications are off without it |

## Build it yourself

```bash
docker build -f server/Dockerfile -t vouy-server .
```
