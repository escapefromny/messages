# Messages

Native Linux SMS/RCS client backed by Google Messages via `libgm` (`mautrix/gmessages`).

## Architecture

Two strictly decoupled processes communicating over **HTTP/JSON + SSE**:

1. **Daemon (Go, wrapping `libgm`)**
   - Owns the Google Messages web pairing, encryption, long-polling, send/receive, reactions, and media.
   - Persists conversations, participants, messages, reactions, read state, and attachment metadata in SQLite.
   - Serves media blobs over HTTP (never passes local filesystem paths to the client).
   - Exposes a monotonic event sequence cursor (`seq`) for reconnect catch-up (`GET /events?since=<seq>`).
   - Defaults to listening locally on `127.0.0.1`.

2. **Client (Rust, GPUI 0.3)**
   - Styled to match `efny-settings` / `escapefromny/terminal` (libadwaita light/dark + GNOME accent colors via portal `SettingChanged`).
   - Zero Tokio. Uses blocking threads / channels or `smol` as needed.
   - Talks to the daemon exclusively over the HTTP/JSON + SSE API.

### Portability Requirement

Run locally per machine by default so no central server is required. **If the session handoff between machines ever gets annoying, pointing the client at `another-machine` later must be a one-line daemon URL config change**—same binary, same API.

Implications:
- No shared filesystem assumptions between client and daemon.
- Monotonic `seq` event cursor so multiple clients or waking laptops catch up cleanly.
- Connection state exposed via the API (`connected`, `phone_offline`, `displaced`, `auth_expired`, `reconnecting`).

## Auth & Session Handling

- Google discontinued QR pairing for third-party clients; pairing uses **Google Account (Gaia) cookies + emoji tap confirmation** on the phone.
- **v1 auth flow:** CLI cookie-paste / re-pair flow (e.g., from a clean Firefox private window). Avoids Chrome DBSC (Device Bound Session Credentials) breakage and profile scraping.
- Required cookies typically include `SID`, `HSID`, `SSID`, `OSID`, `APISID`, `SAPISID`, and `__Secure-1PSIDTS`.
- **Single active session limit:** Google Messages for Web allows only one active client session at a time, even with Gaia pairing. When displaced by another machine, the UI surfaces a **`Use here`** takeover button.
- Pin and track `mautrix/gmessages` (`libgm`) updates cleanly to absorb upstream Gaia/auth hash changes (`SAPISID1PHASH`, `SAPISID3PHASH`, etc.).

## License Note

`libgm` (`mautrix/gmessages`) is **AGPL-3.0**. Keep that in mind if this daemon is ever published.

## Scope & Roadmap

### v1 Core
- 1:1 and group SMS/RCS send and receive
- Read receipts
- Reactions
- Image send and receive
- Connection/status banner (`connected`, `phone_offline`, `displaced` with `Use here`, `auth_expired`)
- CLI cookie-paste pairing / re-pair flow

### Everyday UX (post-core)
- Starting a new conversation (raw phone number first; contact lookup later since `libgm` only knows existing participants)
- Replies / quoted messages
- Typing indicators (incoming and outgoing)
- Non-image media (videos, PDFs/files, GIFs) and link previews
- 2FA / OTP one-click copy
- Unreads, archive, mute, delete conversation, mark-as-read
- Full-text search across cached SQLite messages + conversation filter
- Delivery states (`sending` -> `sent` -> `delivered` -> `read` -> `failed` with retry) and SMS vs. RCS indicator
- Clipboard image paste and drag-and-drop into composer
- Per-conversation draft persistence
- Emoji picker
- Multi-line composer (`Enter` to send, `Shift+Enter` for newline, spellcheck)

### Desktop Integration (post-core)
- `org.freedesktop.Notifications` with sender/preview, click-to-jump-to-thread, and optional inline reply
- Unread badge on dock/tray icon
- Option to keep the daemon running when the window closes
- Re-auth notification / prompt when Google expires cookies

### Open Decisions (revisit as needed)
- **Media caching:** eager on receive vs. lazy on first view (and disk cache limits).
- **Offline sends:** local outbox queue + retry when the phone is unreachable vs. fail fast with manual retry.
- **Initial backfill depth:** how far back to sync on first pair.
- **Contacts:** raw phone number only vs. separate Google Contacts sync.

### Known `libgm` / Protocol Ceilings
- **Phone dependency:** the Android phone must stay powered on and online; the daemon relays through it.
- **Message editing:** not cleanly supported by the web protocol.
- **Delete-for-everyone:** limited to what the web client exposes.
- **Voice notes:** audio files can be sent as attachments, but native voice-note recording/playback is not seamless.
- **Periodic re-auth:** Google expires web sessions periodically, requiring re-pairing.
