# Geode

Open-source, self-hosted cloud drive built in fullstack Rust (Axum, SQLite FTS5, WebDAV, WOPI, and Leptos CSR/WASM).

## Features

- **Landing homepage and passwordless Email OTP:** Enter an email address, receive a 6-digit verification code via SMTP, and sign in directly. Accounts are created automatically on first sign-in; the first account becomes admin.
- **Google Drive workspace:** My Drive, Shared Drives, Shared with me, Recent, Starred, Trash, Storage usage, breadcrumbs, list and grid views, drag-and-drop chunked uploads, and dark/light theme support.
- **Content-addressed storage:** SHA-256 deduplication, resumable chunked uploads, HTTP Range `206` streaming, live folder ZIP downloads, version history with one-click restore, and unreferenced blob garbage collection.
- **Native Docs, Sheets, and Slides:** Creates real OOXML `.docx`, `.xlsx`, and `.pptx` files and embeds ArtCraft's pure-Rust WASM editors (`WordCraft`, `GridCraft`, `DeckCraft`) via the `craft-web-host` `postMessage` bridge when mounted under `GEODE_CRAFT_DIR`, with built-in fallback editors for legacy `.gdoc`, `.gsheet`, and `.gslides` files.
- **Sharing and real-time collaboration:** Granular ACL roles (`owner`, `editor`, `commenter`, `viewer`), auto-open file details panel on click, live per-document WebSocket rooms (`/api/ws/doc/{id}`) with active collaborator presence, editing indicator, real-time comment feed, remote version sync alerts, password-protected expiring public links (`/s/<token>`), and activity logs.
- **Full-text search:** SQLite FTS5 indexing across filenames and document contents with fallback matching.
- **WebDAV and WOPI:** Mount your drive via WebDAV Class 1 using a generated app password (`/webdav/`), and connect Collabora Online or OnlyOffice via signed WOPI endpoints (`/wopi/files/{id}`).
- **Real-time updates:** WebSocket event broadcast refreshes connected tabs when files change.

## Quick VPS Install

On Ubuntu or Debian:

```bash
curl -fsSL https://raw.githubusercontent.com/mhanafi09051998/geode/main/deploy/install.sh | bash
```

Or deploy manually with Docker Compose:

```bash
git clone https://github.com/mhanafi09051998/geode.git
cd geode
cp .env.example .env
# Fill in GEODE_DOMAIN, GEODE_PUBLIC_URL, and SMTP_* values
docker compose up -d --build
# Or with bundled Caddy TLS on ports 80/443:
docker compose --profile caddy up -d --build
```

## Local Development

Requirements: Rust toolchain, `wasm32-unknown-unknown` target, and `wasm-bindgen-cli` matching `0.2.130`.

```bash
# Build the WASM frontend
sh scripts/build-web.sh
# Or on Windows PowerShell:
./scripts/build-web.ps1

# Run server tests
cargo test -p geode-shared -p geode-server

# Run locally with dev OTP logging (never enable in production)
GEODE_DEV_LOG_OTP=1 GEODE_STATIC_DIR=web/dist cargo run -p geode-server
```

## Environment Variables

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| `GEODE_BIND` | `0.0.0.0:8080` | Server listen address |
| `GEODE_DATA_DIR` | `./data` | SQLite DB, blobs, and temp chunks |
| `GEODE_STATIC_DIR` | `./web/dist` | Built WASM frontend directory |
| `GEODE_CRAFT_DIR` | `./apps` | Optional directory containing `wordcraft/`, `gridcraft/`, and `deckcraft/` web builds |
| `GEODE_PUBLIC_URL` | `http://localhost:8080` | Public base URL (sets Secure cookies for `https://`) |
| `GEODE_DEFAULT_QUOTA_MB` | `15360` | Default per-user quota in MB |
| `SMTP_HOST`, `SMTP_PORT` | unset, `465` | SMTP server (`465` implicit TLS, `587` STARTTLS) |
| `SMTP_USER`, `SMTP_PASS` | unset | SMTP authentication credentials |
| `SMTP_FROM` | `Geode <noreply@localhost>` | Sender header for OTP emails |
| `GEODE_WOPI_URL` | unset | Optional Collabora/OnlyOffice base URL |
| `GEODE_DEV_LOG_OTP` | `0` | Dev/testing only: logs and returns OTP when SMTP is unset |

## Embedded Craft Suite Attribution

Optional WASM office editors integrate via the open-source `craft-web-host` protocol from the ArtCraft team (MIT OR Apache-2.0):

- [storytold/wordcraft](https://github.com/storytold/wordcraft) (Geode Docs, `.docx`)
- [storytold/gridcraft](https://github.com/storytold/gridcraft) (Geode Sheets, `.xlsx`)
- [storytold/deckcraft](https://github.com/storytold/deckcraft) (Geode Slides, `.pptx`)
- [storytold/craft-anything](https://github.com/storytold/craft-anything) (clean-room inspection and rebuild workbench)

## License

MIT
