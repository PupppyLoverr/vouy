# Vouy push relay

A Vouy server can't send to an iPhone by itself: Apple wants every notification signed with the app owner's key.
This small program holds that key. A Vouy server encrypts each notification for the phone and posts it here.
The relay signs it, sends it to Apple and forgets it. It has no database and never sees what a notification says.

## Run it

```sh
cargo build
APNS_KEY_FILE=AuthKey_ABC123DEFG.p8 APNS_KEY_ID=ABC123DEFG APNS_TEAM_ID=TEAM123456 \
RELAY_TOPICS=uy.vo.mobile RELAY_LISTEN=127.0.0.1:8740 target/debug/vouy-push-relay
```

Put it behind HTTPS (Caddy or nginx), then set `VOUY_PUSH_RELAY=https://push.example.com` on each Vouy server.
Without that setting a server says: "Notifications are off on this server. Its owner can set VOUY_PUSH_RELAY."

Settings: `RELAY_PER_TOKEN` (messages a minute for one phone, 30) and `RELAY_PER_ADDR` (messages a minute from one
address, 600). Behind a proxy every message seems to come from the proxy, so set `RELAY_PROXIED=1` when the proxy
adds `X-Forwarded-For`; the relay then counts by the last address in it. `APNS_HOST` and `APNS_SANDBOX_HOST` point it at a fake Apple for tests.

## What it takes

`POST /push` with `{"token","env":"production"|"sandbox","topic","type":"alert"|"liveactivity","priority":5|10,"payload"}`.

It refuses anything that could carry readable text: an alert may hold only `aps` with a title and body of at most
60 characters (like "Vouy needs you") and the sealed fields `v` (a number), `epk`, `n`, `box`. A Live Activity update may hold
only a sealed `content-state`. The other `aps` fields must be short names (`sound`, `category`, `interruption-level`,
`thread-id`), numbers (`mutable-content`, `timestamp`, `dismissal-date`, `stale-date`) or `update`/`end` (`event`). Payloads over 4 KB are refused.

Answers: `200 {"ok":true}`, `400` (refused), `410` (the phone no longer takes notifications; the server forgets it),
`429` (too many), `502` (Apple said no). `GET /health` answers `{"ok":true}`.

It needs `curl` with HTTP/2, as the Vouy server does. `cargo test` runs it against a fake Apple.
