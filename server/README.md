# Vouy on your own server

**Very early beta.** Keep copies of anything that matters.

Run Vouy on a computer that is always on, and connect the app to it. Your projects, chats and model keys stay on that server. A task goes on when you close your laptop.

## Start it

You need Docker with Compose, on x86_64 or arm64.

1. Put [compose.yaml](compose.yaml) in an empty folder on the server.
2. Copy [env.example](env.example) next to it as `.env`. Fill in the address of your server and one model key.
3. Start it and look for the link:

```bash
docker compose up -d
```

```bash
docker compose logs vouy
```

4. In the Vouy app, open **Settings**, **General**, **Your servers**, and paste the link.
5. Start a new task. Click **Local** under the message box, pick your server, then a project.

The link works once, for one hour. For another computer, make a new one:

```bash
docker compose exec vouy vouy-server link
```

To stay on one version, write its number in place of `beta` in `compose.yaml`, for example `vouy-server:0.1.48`.

## Who can connect

```bash
docker compose exec vouy vouy-server devices
```

```bash
docker compose exec vouy vouy-server remove "My laptop"
```

A removed app is cut off within 20 seconds.

## How it keeps you safe

- **The connection is always encrypted.** The link holds a fingerprint of your server's certificate. The app talks to that server and no other, so you need no domain name.
- **Agents work in a box.** They run as a plain user in a container with a read-only system, and write only to `/work`, their own home and `/tmp`. They can't read the server's certificate key or the list of apps that may connect.
- **Your computer stays out of it.** The app gives a server none of its own tools. A server can show text and ask you a question. It can't open your files, your browser or your screen.
- **It asks first.** New servers ask before they change files or run commands. Change that per task in the app.

What the box does not do: agents can use the internet and reach other machines on your network, and they work with your model key. Put the server on its own network if that matters to you. Anyone with an app that is connected can do all that the agents can.

## With a proxy in front

If Caddy, Traefik or Cloudflare Tunnel already gives you `https`, set `VOUY_PROXIED=1` and `VOUY_HOST=vouy.example.com` in `.env`. The port then has no encryption of its own, so change it to `127.0.0.1:7332:7332`.

## Settings

| Name | What it does |
| --- | --- |
| `VOUY_HOST` | The address in the link. |
| `VOUY_MODEL` | The first model for new tasks. |
| `VOUY_PROVIDER_URL`, `VOUY_PROVIDER_KEY` | Any other service with an OpenAI style API, over `https`. |
| `VOUY_PROXIED` | `1` when a proxy does the encryption. |
| `VOUY_LISTEN` | Address and port inside the container. `0.0.0.0:7332` if not set. |

The model settings are saved in the `data` volume the first time. Keys are read from the environment and never written there.

## Not there yet

- Files, Review, the browser and undo in the app work with projects on your computer only.
- You can attach pictures and text files up to 512 KB.
- When a task needs your OK and no app is connected, the answer is no.
- Deleting a chat in the app leaves it on the server.

## Build it yourself

```bash
docker build -f server/Dockerfile -t vouy-server .
```
