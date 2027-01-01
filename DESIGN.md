# Messages

Native Linux SMS/RCS client (`efny-messages`) powered by GPUI 0.3 and `grcs`.

## Architecture

`efny-messages` talks to a unified `BackendClient` that defaults to an in-process **embedded `grcs::Client`** while preserving an optional **remote HTTP/JSON + SSE** fallback:

1. **Embedded `grcs` Mode (Default)**
   - Activated whenever `daemon_url` is unset (`None`).
   - Embeds `grcs::Client` directly in-process: no separate daemon, `protoc`, OpenSSL, or Tokio runtime.
   - Owns Google Messages pairing (Gaia + BotGuard + UKEY2 P-256), request/media cryptography, chunked long-polling, SQLite WAL persistence (`grcs.db`), FTS5 search, ~4% fringe-trimmed avatar caching, SSRF-guarded OpenGraph link previews, and Bugle protocol workarounds (2-step `CREATE_RCS` group priming + `FAILURE_2`/`FAILURE_3` retry recovery).
   - Stores state under `$XDG_DATA_HOME/escapefromny-messages` or `~/.local/share/escapefromny-messages` (overridable via `data_dir` in `config.toml` or `EFNY_MESSAGES_DATA_DIR`), and transparently imports any existing `session.json` on first open.
   - Bridges `grcs::Client::events_since(seq)` and `grcs::Client::subscribe()` directly into monotonic `DaemonEvent` updates for the UI.

2. **Remote HTTP/SSE Mode (Optional Fallback)**
   - Activated by setting `daemon_url = "https://..."` in `~/.config/escapefromny-messages/config.toml` or `EFNY_MESSAGES_URL`.
   - Routes all operations and `/v1/events?since=<seq>` SSE streaming through `HttpClient` (`ureq`, zero Tokio) with no shared filesystem assumptions.
   - No server for it is included. The Go daemon it was written for was removed once `grcs` replaced it.

3. **Desktop UI (Rust, GPUI 0.3)**
   - Styled to match `efny-settings` / `escapefromny/terminal` (libadwaita light/dark + GNOME accent colors via portal `SettingChanged`).
   - Zero Tokio. Uses `std::thread` and `async-channel`.

### Portability Requirement

Run self-contained locally per machine by default so no central server or separate daemon process is required. **If session handoff between machines ever gets annoying, pointing the client at a remote daemon later remains a one-line `daemon_url` config change**—same binary, same UI state model.

Implications:
- Media and avatars resolve through logical routes (`/v1/media/{id}`, `/v1/contacts/{id}/avatar`) rather than leaking local filesystem paths into UI views.
- Monotonic `seq` event cursor so waking laptops or remote clients catch up cleanly.
- Connection state surfaced consistently (`connected`, `phone_offline`, `displaced`, `auth_expired`, `reconnecting`, `unpaired`).

## Auth & Session Handling

- Google discontinued QR pairing for third-party clients; pairing uses **Google Account (Gaia) cookies + BotGuard attestation + UKEY2 emoji confirmation** on the phone.
- **Standalone pairing (`efny-messages pair`):**
  - Default mode launches an ephemeral WebKit2GTK sign-in window (`python3` + GTK3/WebKit2 4.1) executing `grcs::Client::botguard_script()` on `https://messages.google.com/web/config` to capture session cookies and a BotGuard token automatically.
  - Headless/manual fallback accepts `--cookies <file-or-header>` and `--botguard <token-or-file>` (plus `--print-botguard-js`).
  - Prints the verification emoji and Noto Emoji SVG URL, waits via `PairingSession::wait_for_confirmation`, and persists credentials into `grcs.db`.
- Required cookies include `SID`, `HSID`, `OSID`, `SSID`, `APISID`, and `SAPISID` (with optional `__Secure-1PSIDTS`, `__Secure-3PSIDTS`, `__Secure-OSID`, `SIDCC`).
- **Single active session limit:** Google Messages for Web allows only one active client session at a time. When displaced by another window, the UI surfaces a **`Use here`** takeover button (`grcs::Client::takeover`).

## License Note

`grcs` (and protocol schemas derived from `mautrix/gmessages`) is **AGPL-3.0-or-later**, so this repository is too. See `LICENSE`.

## Scope & Roadmap

### Core (Implemented)
- 1:1 and group SMS/MMS/RCS send and receive (including named RCS group creation)
- Read receipts, inline replies, message deletion, and reactions
- Attachments by file picker, drag-and-drop and image paste, and a draft for each conversation
- Image receive/preview, fringe-trimmed contact avatars, and SSRF-safe OpenGraph link previews
- Address-book contact sync, search, and multi-recipient `New Message` picker
- Connection/status banner (`connected`, `phone_offline`, `displaced` with `Use here`, `auth_expired`, `unpaired`)
- Standalone `efny-messages pair` CLI (WebKit2GTK ephemeral browser + manual fallback)

### Everyday UX (Next)
- Typing indicators (incoming and outgoing via `grcs::Client::set_typing`)
- Full-text message search UI wired to `grcs::Client::search_messages` (SQLite FTS5)
- Non-image media downloads (videos, PDFs/files) and 2FA / OTP one-click copy
- Archive/unarchive and delete conversation actions in UI
- Drafts that survive a restart, and an emoji picker

### Desktop Integration (Next)
- `org.freedesktop.Notifications` with sender/preview, click-to-jump-to-thread, and inline reply
- Unread badge on dock/tray icon and background window-close mode
- Re-auth notification prompt when Google expires session credentials

### Known Protocol Ceilings
- **Phone dependency:** the Android phone must stay powered on and online; Google Messages relays through it.
- **Message editing & delete-for-everyone:** limited to what the Google Messages web relay exposes.
- **Periodic re-auth:** Google expires web sessions periodically, requiring `efny-messages pair`.
