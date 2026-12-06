# Filament Tracker — Project Plan

## 1. Summary

A self-hosted, lightweight web app for tracking 3D printer filament spools and
their locations (storage bins, shelves, printers). The core interaction is
dead-simple: **scan a spool, scan a bin — done.** All other features exist to
reduce the friction of getting a new spool into the database and finding one
you own.

- **Primary user workflow:** scan spool → scan bin → spool is now "in" that bin.
- **Secondary workflows:** add a new spool via photo/vision or barcode lookup;
  query the inventory by voice; browse/manage via web UI.
- **Target hardware:** runs on a Raspberry Pi 2 (1 GB RAM, ARMv7) — this is a
  hard constraint and drives the tech-stack decisions below.
- **Deployment:** single Docker container; also supports bare-metal single
  binary.
- **License:** MIT (or Apache-2.0 — pick one; MIT is friendlier for a hobby
  tool).

## 2. Hardware Reality Check (Raspberry Pi 2)

The Pi 2 (2015, Cortex-A7 quad @ 900 MHz, **1 GB RAM**) is genuinely
constrained. Important implications:

- **Do NOT run local ML models** on the Pi (no LLaVA, no Whisper, no
  llama.cpp). Use cloud APIs for vision and speech-to-text if needed, or push
  those to the client.
- **Do NOT run Postgres.** Use SQLite.
- **Cross-compile on a laptop/desktop**, do not compile on the Pi (a debug
  Rust build will take hours).
- **Release target:** binary should stay under ~10 MB and use under ~50 MB RSS
  at idle.
- Docker works on the Pi but is heavier than a bare binary. Ship both options.

> If the actual target is a Pi 4 / Pi 5 / Pi Zero 2 W, this plan still works —
> nothing here is over-tuned. It just gets more comfortable.

## 3. Tech Stack Decision

### Language: Rust (recommended) — not C#

You said you're comfortable with C#. C# is fine for most of this, but the Pi 2
constraint tips the decision to Rust:

| Concern               | Rust (axum + sqlx)         | C# (ASP.NET Core minimal) |
|-----------------------|----------------------------|---------------------------|
| Idle RSS              | ~15–30 MB                  | ~80–150 MB                |
| Cold start            | ~30 ms                     | ~500 ms–1 s               |
| Binary size           | ~5–10 MB (musl, stripped)  | ~50–80 MB (self-contained)|
| ARMv7 support         | Tier-1                     | Tier-3 on .NET 8+         |
| Cross-compile tooling | `cross` (dockerized)       | Doable but fiddly         |

If you *strongly* prefer C#, use ASP.NET Core Minimal APIs + Dapper +
Microsoft.Data.Sqlite, publish `-p:PublishAot=true -r linux-arm`, and accept
~2× memory. But Rust is the better fit for the stated hardware.

**Stack:**
- **Web framework:** `axum` (async, tower-based, small)
- **Runtime:** `tokio`
- **DB access:** `sqlx` with the SQLite driver (compile-time checked queries)
  — or `rusqlite` + `tokio::task::spawn_blocking` if you want simplicity over
  async purity. **Recommendation: `sqlx`.**
- **Migrations:** `sqlx::migrate!` with numbered files in `migrations/`
- **Serialization:** `serde` + `serde_json`
- **Templates (if server-rendered UI):** `askama`
- **Logging:** `tracing` + `tracing-subscriber`
- **Config:** `figment` or `config` + `serde` (env vars + `config.toml`)
- **HTTP client (for lookups):** `reqwest`
- **Image handling:** `image` crate (resize/normalize on upload)

### Frontend

Two valid choices. Pick based on "how nice do the visuals need to be":

- **Option A (simplest, recommended for v1):** Server-rendered with **Askama**
  templates + **htmx** + **Tailwind (via CDN or prebuilt CSS)**. Zero JS build
  step. Tiny payload. Works great on Pi 2.
- **Option B (nicer, more work):** **Svelte 5 + Vite + Tailwind**, built to
  static assets, served by axum under `/`. Add `@tanstack/query` for data
  fetching. Svelte bundle is small (~30 KB gzipped for basic app).

**Recommendation:** start with Option A, migrate to B only if the UI needs
justify it. htmx gets you 90% of the interactivity for 5% of the effort.

### Database

**SQLite** via `sqlx`. Single file at `${DATA_DIR}/filament.db`. Enable WAL
mode (`PRAGMA journal_mode=WAL`) and `PRAGMA foreign_keys=ON` at startup. Add
`PRAGMA busy_timeout=5000`.

### Scanning

- **USB barcode scanner (HID keyboard-emulation):** acts as a keyboard. The
  web UI just needs a focused input. **No backend work required** — the
  browser receives the keystrokes, page JS decides what to do. Implement a
  small `KeyboardWedge` handler: a global keydown listener that
  auto-submits when it sees a burst of characters followed by Enter.
- **Phone camera:** use **`@zxing/browser`** (mature, cross-browser, ~150 KB
  gzipped). Do **not** rely on the `BarcodeDetector` Web API alone (Safari and
  Firefox gaps). Fallback chain: `BarcodeDetector` (fast) → `zxing-js`
  (compat). Supports Code128, Code39, EAN-13, UPC-A, QR, Data Matrix.
- **NFC tags:** two paths.
  - **Path A (recommended): encode an NDEF **URL** record** into each tag on
    creation, e.g. `https://<host>/scan/<short_code>`. Tapping the tag with a
    Chrome-Android phone opens the app straight to the "assign" action. Works
    without any server-side NFC code. No Web NFC writing needed on the Pi
    itself.
  - **Path B (optional phase 2): USB NFC reader on the Pi** (e.g. ACR122U),
    a small `nfc-agent` sidecar pushing scan events to `/api/scan`. Skip for
    v1.

### Vision / Spool Enrichment

Pluggable **`Recognizer`** trait. Ship with two implementations in v1:

1. **`CloudVisionRecognizer`** — sends an uploaded image to a configurable
   provider. Default to **OpenAI `gpt-4o-mini`** (cheap, good at reading
   labels); Gemini and Anthropic as alternates behind a config switch. Prompt:
   *"Return JSON with fields: brand, material, color_name, color_hex,
   weight_grams. If a field is unknown, set null."* Structured output via
   JSON mode.
2. **`BarcodeLookupRecognizer`** — if the spool's barcode is a UPC/EAN, look up
   product info via:
   - **UPCitemdb** (free tier, no signup — primary for retail codes)
   - **Open Food Facts** (broad coverage of EANs, surprisingly useful)
   - **Open Filament Database** (community-maintained, filament-specific —
     match by brand + material + color if no direct barcode)

Add a **`ManualRecognizer`** fallback in the UI: color picker + dropdowns. It
should never take more than ~10 seconds to add a spool by hand.

### Voice

Keep voice **client-side** — do not run STT on the Pi.

- **Speech input:** `SpeechRecognition` Web API (works in Chrome/Edge; Safari
  on iOS 17+ now supports it). Provide a text input as fallback so it works
  everywhere.
- **Intent parsing:** run server-side via a small **rule-based parser** in
  Rust. Grammar patterns like:
  - `what (bins|locations) have [COLOR] [MATERIAL]`
  - `where is (spool|filament) [COLOR] [MATERIAL]`
  - `move [SPOOL] to [BIN]`
  - `how many [MATERIAL] spools`
  Build this as a hand-written tokenizer + slot filler. Keep it to ~10
  patterns for v1; extend later.
- **Optional LLM fallback:** if no rule matches, forward the transcript to a
  configurable LLM endpoint with a JSON-schema output. Feature-flagged, off by
  default.
- **Speech output:** `SpeechSynthesis` Web API, client-side. Cross-platform,
  free.

Net effect: **voice adds zero server load** and works on Pi 2 without drama.

### Product Images

- Store under `${DATA_DIR}/images/{spool_id}.jpg`. Serve via axum with a small
  cache header. Resize on upload to max 800 px wide (JPEG q=80) using the
  `image` crate.
- On add: attempt to fetch a canonical product image from the recognizer
  (if the cloud API returns one) or from Open Filament Database. If found,
  cache locally. Otherwise show a colored swatch using `color_hex`.

## 4. High-Level Architecture

```
┌──────────────────────────────────────────────────────────┐
│  Browser (desktop or phone)                              │
│  ┌──────────────┐ ┌───────────────┐ ┌──────────────────┐ │
│  │ htmx / Svelte│ │ zxing-js cam  │ │ WebSpeech (STT/  │ │
│  │ UI           │ │ barcode reader│ │ TTS) + NFC URL   │ │
│  └──────┬───────┘ └───────┬───────┘ └────────┬─────────┘ │
│         │ HTTP            │ HTTP             │ HTTP      │
└─────────┼─────────────────┼──────────────────┼───────────┘
          ▼                 ▼                  ▼
┌──────────────────────────────────────────────────────────┐
│  axum server (single Rust binary, Docker container)      │
│                                                          │
│  ┌───────────┐ ┌────────────┐ ┌────────────┐ ┌─────────┐│
│  │ /api/...  │ │ recognizer │ │ voice int. │ │ static  ││
│  │ handlers  │ │  trait impl│ │  parser    │ │ assets  ││
│  └─────┬─────┘ └──────┬─────┘ └─────┬──────┘ └─────────┘│
│        │              │             │                    │
│        ▼              ▼             ▼                    │
│  ┌──────────────────────────────────────┐                │
│  │  SQLite (WAL) — spools, locations,   │                │
│  │  movements, tags                     │                │
│  └──────────────────────────────────────┘                │
│                                                          │
│  Outbound: reqwest → OpenAI / UPCitemdb / OpenFilamentDB │
└──────────────────────────────────────────────────────────┘
```

## 5. Data Model

`migrations/0001_init.sql`:

```sql
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE locations (
  id            INTEGER PRIMARY KEY,
  short_code    TEXT UNIQUE NOT NULL,           -- 'BIN-A1', 'PRN-ENDER3'
  name          TEXT NOT NULL,
  kind          TEXT NOT NULL CHECK (kind IN
                  ('room','shelf','bin','printer','other')),
  parent_id     INTEGER REFERENCES locations(id) ON DELETE SET NULL,
  nfc_uid       TEXT UNIQUE,                    -- optional
  image_url     TEXT,
  created_at    TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE spools (
  id                 INTEGER PRIMARY KEY,
  short_code         TEXT UNIQUE NOT NULL,      -- 'SP-0001'
  brand              TEXT,
  material           TEXT NOT NULL,             -- 'PLA','PETG','ABS',...
  color_name         TEXT,
  color_hex          TEXT,                      -- '#rrggbb'
  weight_total_g     INTEGER,
  weight_remaining_g INTEGER,
  diameter_mm        REAL DEFAULT 1.75,
  image_url          TEXT,
  barcode            TEXT,                      -- manufacturer UPC/EAN
  nfc_uid            TEXT UNIQUE,
  location_id        INTEGER REFERENCES locations(id) ON DELETE SET NULL,
  notes              TEXT,
  created_at         TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at         TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX idx_spools_location ON spools(location_id);
CREATE INDEX idx_spools_material ON spools(material);
CREATE INDEX idx_spools_color    ON spools(color_hex);
CREATE INDEX idx_spools_barcode  ON spools(barcode);

CREATE TABLE movements (
  id              INTEGER PRIMARY KEY,
  spool_id        INTEGER NOT NULL REFERENCES spools(id) ON DELETE CASCADE,
  from_location_id INTEGER REFERENCES locations(id) ON DELETE SET NULL,
  to_location_id   INTEGER REFERENCES locations(id) ON DELETE SET NULL,
  source          TEXT NOT NULL,                -- 'web','voice','plugin'
  occurred_at     TEXT NOT NULL DEFAULT (datetime('now'))
);

-- key/value for plugin config and app settings
CREATE TABLE settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
```

Consider adding a SQLite **FTS5** virtual table over
`spools(brand, material, color_name, notes)` for fast fuzzy search:

```sql
CREATE VIRTUAL TABLE spools_fts USING fts5(
  brand, material, color_name, notes,
  content='spools', content_rowid='id'
);
-- Triggers to keep in sync (see sqlx migration notes)
```

## 6. HTTP API

All under `/api`. JSON in / JSON out. Auth is out of scope for v1 (bind to
LAN only, note this in the README).

### Spools
| Method | Path                     | Notes                                       |
|--------|--------------------------|---------------------------------------------|
| GET    | `/spools`                | List. Query: `?q=&material=&location_id=`   |
| POST   | `/spools`                | Create. Body: `{brand,material,color_name,color_hex,weight_total_g,barcode}` |
| GET    | `/spools/:id_or_code`    | Fetch one                                   |
| PATCH  | `/spools/:id`            | Update fields                               |
| DELETE | `/spools/:id`            | Delete                                      |
| POST   | `/spools/:id/move`       | Body: `{to_location_code}`                  |
| POST   | `/spools/:id/photo`      | multipart upload → stored, resized          |

### Locations
| Method | Path                     | Notes                                       |
|--------|--------------------------|---------------------------------------------|
| GET    | `/locations`             | Tree, sorted by parent                       |
| POST   | `/locations`             | Create (kind='bin' / 'printer' / etc.)      |
| GET    | `/locations/:id_or_code` | Fetch one                                   |
| PATCH  | `/locations/:id`         | Update                                      |
| DELETE | `/locations/:id`         | Delete (spools→NULL)                        |

### Scan session (the *core* interaction)
| Method | Path                     | Notes                                       |
|--------|--------------------------|---------------------------------------------|
| POST   | `/scan`                  | Body: `{code, type_hint?}`. Server infers whether `code` is a spool, bin, or printer. Returns `{match:{kind,id,label}, action:'awaiting_bin' \| 'awaiting_spool' \| 'moved', from?, to?}` |
| POST   | `/scan/reset`            | Clear open scan session                     |

The scan endpoint is **stateless** if you're clever: if a spool code arrives
and no session is open, start one in a session cookie (server-side session
store is fine — SQLite table `scan_sessions` with 5-min TTL). If a bin/printer
code arrives while a spool session is open, perform the move and close it.

### Enrichment
| Method | Path                     | Notes                                       |
|--------|--------------------------|---------------------------------------------|
| POST   | `/lookup/barcode/:code`  | Returns `{candidates:[{source, brand, name, color_hex, image_url}]}` from UPCitemdb / OFF / OpenFilamentDB. Client picks one. |
| POST   | `/lookup/photo`          | multipart image → runs configured recognizer, returns candidate fields |
| GET    | `/lookup/filaments?q=`   | Search Open Filament Database cached locally or proxied |

### Voice / query
| Method | Path                     | Notes                                       |
|--------|--------------------------|---------------------------------------------|
| POST   | `/query`                 | Body: `{text}`. Returns `{answer, spools:[...], locations:[...]}`. Used by both voice and freeform search. |

### Admin / config
| Method | Path                     | Notes                                       |
|--------|--------------------------|---------------------------------------------|
| GET    | `/healthz`               | Liveness                                    |
| GET    | `/version`               | Build info                                  |
| GET    | `/config`                | Non-secret config for the UI (feature flags)|

## 7. UX Flows

### A. Move a spool (the killer feature)
1. User opens `/scan` on desktop or phone.
2. The page **auto-focuses a hidden input** with `autocomplete=off` — USB
   scanner types into it. On mobile, a **"Scan with camera"** button opens
   `zxing-js` fullscreen. NFC tag tap (phone) opens `/scan/<code>` directly.
3. The page POSTs the code to `/scan`. Response: "Spool **Prusament Galaxy
   Black PLA** — scan a bin." Page shows a big banner + the spool thumbnail
   (or color swatch).
4. User scans a bin. Page POSTs the bin code. Response: "Moved to **BIN-A1**."
   Audible chime (optional setting).
5. Session resets after 5 minutes of inactivity or on `/scan/reset`.

The visual state machine is trivial: `idle → have_spool → moved → idle`. Keep
it obvious with a giant colored status bar.

### B. Add a spool
1. `/spools/new`. Three tabs: **Photo**, **Barcode**, **Manual**.
2. **Photo tab:** file input opens camera on mobile; upload goes to
   `/lookup/photo`; the returned candidates prefill the form. User reviews,
   confirms.
3. **Barcode tab:** input accepts typed or scanned UPC. Calls
   `/lookup/barcode/:code`; if there are hits, they populate the form.
   (Most filament spools don't have a UPC on the spool itself — but the box
   often does. Photo is usually more useful for filament.)
4. **Manual tab:** material dropdown, color picker (native `<input
   type=color>` is fine and fast), brand, weight. **Must take < 10 s.**
5. On save, the server assigns the next `short_code` (`SP-0001`,
   `SP-0002`, ...) and — if configured — writes an NFC URL NDEF record to a
   tag (see below).

### C. Browse / search
- `/spools` — table/card grid. Color swatches, material chips, location chip.
  Quick filter bar: material, color family, location, "loaded in a printer"
  checkbox.
- `/locations` — tree view (rooms → shelves → bins → printers). Click a bin
  to see its contents. Print-bin-label button.
- `/spools/:id` — detail page: photo, fields, movement history (last 10),
  "move" button, "print NFC tag" button.

### D. Voice query
- Floating mic button top-right. Tap to talk (SpeechRecognition). On result,
  POST `/query` and show the answer inline plus a filtered list.
- Example responses:
  - "What bins have red PLA?" → "BIN-A1 has Prusament Galaxy Black (dark
    grey — did you mean dark?). BIN-C2 has Polymaker Red PLA."
  - "Where is the PETG?" → "Printer Ender3 has one spool: SUNLU PETG Clear."

### E. NFC tagging
- `/spools/:id` → "Write NFC tag" button. Uses Web NFC (Android/Chrome only)
  to write `https://<host>/scan/<short_code>`. Same for bins on
  `/locations/:id`.
- On devices without Web NFC, show a QR code instead that encodes the same
  URL — a phone camera can still open it, and NFC tags can be written with any
  cheap Android writer app.
- **No server-side NFC reader required in v1.**

## 8. Plugin / Scripting Architecture (Phase 2)

Design the seams now, implement later. Concretely:

1. **Event bus in-process.** Define an `Event` enum (`SpoolCreated`,
   `SpoolMoved`, `LocationCreated`, `Query`, ...). Emit from handlers through
   a `tokio::sync::broadcast` channel.
2. **Plugin config table** (already in the schema) stores enabled plugins.
3. **Plugin kinds (v2):**
   - **Webhook plugins** — every event fires an HTTP POST to a configurable
     URL with the JSON payload. Trivial, useful, safe. Ship this first.
   - **WASM plugins** via **Extism** — each plugin is a `.wasm` file loaded
     from `${DATA_DIR}/plugins/`. Exposes host functions for DB read
     (`get_spool`, `list_locations`) and HTTP out. Sandboxed. Best long-term
     option; more work.
   - **Script plugins** via **`rhai`** — Rust-native embedded scripting.
     Simpler than WASM, still sandboxed. Good middle ground.
4. **API stability contract:** document that `/api/*` endpoints are stable
   (`v1` prefix later) so external scripts can rely on them.
5. **Do not over-engineer phase 1.** Just emit events and provide webhooks.
   WASM/Rhai can wait.

## 9. Deployment

### Dockerfile (multi-stage)

```dockerfile
# ---------- build ----------
FROM rust:1.83-bookworm AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY . .
RUN cargo build --release --locked --target x86_64-unknown-linux-musl \
  || cargo build --release --locked

# ---------- runtime ----------
FROM scratch
COPY --from=builder /src/target/release/filament-tracker /filament-tracker
COPY --from=builder /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
ENV DATA_DIR=/data RUST_LOG=info
EXPOSE 8080
VOLUME ["/data"]
ENTRYPOINT ["/filament-tracker"]
```

For **Pi 2 (armv7)**, use `docker buildx`:

```bash
docker buildx build \
  --platform linux/arm/v7 \
  --build-arg TARGET=armv7-unknown-linux-musleabihf \
  -t yourname/filament-tracker:pi2 --push .
```

Or use [`cross`](https://github.com/cross-rs/cross) in the builder stage to
cross-compile from any host.

### docker-compose.yml (for the Pi)

```yaml
services:
  filament:
    image: yourname/filament-tracker:latest
    restart: unless-stopped
    ports: ["8080:8080"]
    volumes: ["/srv/filament:/data"]
    environment:
      RUST_LOG: info
      # Feature flags: leave empty to disable
      VISION_PROVIDER: openai        # or gemini / anthropic / none
      OPENAI_API_KEY: ""             # empty = feature disabled
      BARCODE_LOOKUP: upcitemdb      # upcitemdb | off
```

### Bare-metal (Pi 2, no Docker)
Ship a `.deb` (via `cargo-deb`) or a simple tarball + systemd unit. Document
both. Most users will use Docker.

### Config precedence
`config.toml` in `$DATA_DIR` → environment variables → defaults. Secrets only
via environment variables.

## 10. Milestones

Do these in order. Each milestone should leave the app running and testable.

### Milestone 0 — Toolchain smoke test (half a day)
- `cargo new filament-tracker` with axum "Hello, world!" on port 8080.
- Cross-compile for `armv7-unknown-linux-musleabihf`.
- Run on the Pi 2, confirm RSS < 30 MB and startup < 1 s.
- **If this fails, stop and reconsider the stack before proceeding.**

### Milestone 1 — Core CRUD + scan (1 weekend)
- SQLite schema + migrations.
- `/api/spools`, `/api/locations`, `/api/spools/:id/move`, `/api/scan`.
- Server-rendered UI (Askama + htmx) with three pages:
  `/scan`, `/spools`, `/locations`.
- USB scanner wedge input on `/scan`.
- **Definition of done:** type a spool code, type a bin code, see the
  database updated. Refresh the page — state is correct.

### Milestone 2 — Camera + NFC scan (1 weekend)
- `@zxing/browser` camera scanner on `/scan` (mobile).
- `/scan/:code` deep-link route for NFC tags / QR codes.
- Web NFC write on spool/location detail pages (Android Chrome only;
  feature-detected).
- **Definition of done:** fully scan a spool → bin from a phone with the
  camera, with no keyboard.

### Milestone 3 — Add-spool automation (1 weekend)
- Photo upload + `CloudVisionRecognizer` (OpenAI gpt-4o-mini).
- Barcode lookup pipeline (UPCitemdb + Open Food Facts).
- Manual form fallback.
- Local image caching + swatch rendering for missing images.
- **Definition of done:** photograph a Prusament box, get a prefilled form,
  confirm in under 20 seconds.

### Milestone 4 — Search + voice (1 weekend)
- FTS5 search on `/spools` and `/locations`.
- `/api/query` rule-based parser (10 patterns).
- `SpeechRecognition` + `SpeechSynthesis` on the `/scan` and `/spools`
  pages behind a mic button.
- **Definition of done:** say "what bins have red PLA" and get a spoken
  answer listing the correct bins.

### Milestone 5 — Packaging (half a weekend)
- Multi-arch Docker image (amd64 + armv7).
- `docker-compose.yml`, README with Pi 2 install steps.
- Optional: `.deb` + systemd unit.
- **Definition of done:** `docker run` on a fresh Pi 2 yields a working app
  reachable over the LAN.

### Milestone 6 — Open-source hardening (v1 release)
- Config file, env var docs, feature flags.
- Add `LICENSE`, `CONTRIBUTING.md`, GitHub Actions CI (build + test, multi-
  arch).
- Add a `plugins.example/` directory with a webhook example.
- Tag `v1.0.0`.

### Milestone 7+ (phase 2)
- Webhook event system.
- WASM or Rhai plugin loader.
- Auth (local users + OIDC).
- Multi-printer AMS integration (Bambu Lab, Prusa).
- Weight scale integration (optional: track remaining filament).

## 11. Risks & Mitigations

| Risk | Likelihood | Mitigation |
|------|------------|------------|
| Pi 2 too slow even for Rust | Low | Milestone 0 gates this; if true, target Pi 4 or ship as bare binary w/ systemd. |
| UPCitemdb rate limits | Medium | 100/day free; cache every lookup in `settings` or a `lookup_cache` table; allow user to paste API key. |
| Vision API cost | Low | gpt-4o-mini is ~$0.001/image; add a hard monthly budget cap in config; log spend. |
| Barcode scanner not recognized | Low | HID is universal; document how to test with `xinput` / a text field. |
| Phone camera permissions | Low | Show clear "enable camera" screen; always provide a text-input fallback. |
| NFC write on iOS | High | iOS Web NFC is not supported. Use QR codes as the universal fallback. NFC tags are Android + Pi-reader only. |
| Filament spools have no UPC | High | Photo-vision is the primary add-spool path; barcode is a bonus. Document this in README. |
| Cross-compile pain | Medium | Use `cross` (dockerized) in Milestone 0; don't waste a weekend fighting musl. |
| Concurrent write contention on SQLite | Low | WAL mode + `busy_timeout=5000`; single user anyway. |

## 12. Repository Layout

```
filament-tracker/
├── Cargo.toml
├── Cargo.lock
├── LICENSE
├── README.md
├── PLAN.md                          (this file)
├── docker-compose.yml
├── Dockerfile
├── .github/workflows/ci.yml
├── migrations/
│   └── 0001_init.sql
├── src/
│   ├── main.rs                      (bootstrap, config, tracing)
│   ├── config.rs
│   ├── db.rs                        (sqlx pool, migrations)
│   ├── routes/
│   │   ├── mod.rs
│   │   ├── spools.rs
│   │   ├── locations.rs
│   │   ├── scan.rs
│   │   ├── lookup.rs
│   │   └── query.rs
│   ├── recognizers/
│   │   ├── mod.rs                   (Recognizer trait)
│   │   ├── cloud_vision.rs
│   │   ├── barcode_lookup.rs
│   │   └── manual.rs
│   ├── voice/
│   │   ├── mod.rs
│   │   └── parser.rs
│   ├── models.rs                    (serde structs)
│   └── events.rs                    (event bus stub for phase 2)
├── templates/                       (Askama .html files if Option A)
│   ├── base.html
│   ├── scan.html
│   ├── spools.html
│   ├── spool_detail.html
│   └── locations.html
├── static/
│   ├── app.css
│   ├── scan.js                      (wedge + zxing wiring)
│   └── voice.js                     (WebSpeech wiring)
└── tests/
    ├── api_spools.rs
    └── api_scan.rs
```

## 13. Definition of Done (v1.0.0)

- [ ] On a Raspberry Pi 2, the container starts in < 5 s and idles under 60 MB
      RSS.
- [ ] A USB HID barcode scanner works on `/scan` with no config.
- [ ] A phone (iOS or Android) can complete "scan spool → scan bin" using the
      camera only.
- [ ] An NFC tag taps open the correct spool and let the user assign a bin in
      two clicks.
- [ ] Adding a new spool via photo takes < 20 s from "upload" to "saved" for a
      typical Prusament-style label.
- [ ] Voice query "what bins have [color] [material]" returns correct spoken
      locations in < 2 s after the user finishes speaking.
- [ ] Every API endpoint is documented in `README.md`.
- [ ] `docker buildx build --platform linux/arm/v7` succeeds from a clean
      clone.
- [ ] CI runs `cargo test` + `cargo clippy -- -D warnings` on every PR.

## 14. What to Build First (Concretely)

Start with **Milestone 0 and Milestone 1**. Do not start touching camera,
vision, or voice code until "scan spool → scan bin → database updated" works
end-to-end with manual text input. That loop is 80% of the value; everything
else is polish. Ship it, use it on your own spools for a week, *then* pick
Milestone 2.

## 15. Appendix — Useful Crates & Links

**Rust crates:**
- `axum`, `tower`, `tower-http` — web
- `tokio` — async runtime
- `sqlx` (features: `runtime-tokio-rustls`, `sqlite`) — DB
- `serde`, `serde_json` — serialization
- `askama`, `askama_axum` — templates
- `tracing`, `tracing-subscriber` — logging
- `reqwest` (features: `json`, `multipart`) — outbound HTTP
- `image` — photo processing
- `uuid`, `rand` — IDs
- `thiserror`, `anyhow` — errors
- `figment` — config
- `tower-http` (features: `fs`, `cors`, `trace`, `compression-gzip`) —
  static assets
- Phase 2: `rhai` or `extism` — plugins
- Phase 2: `ulid` — sortable IDs if you'd rather use them than integers

**Frontend:**
- `@zxing/browser` — camera barcode reader (cross-browser)
- `htmx` — if Option A
- `tailwindcss` — styles (pre-built CSS for Pi friendliness)
- `@sveltejs/kit` — if Option B
- `WebSpeech` — voice (built into browser)
- `Web NFC` — NFC write (Android Chrome only)

**External services (all optional, all behind config):**
- OpenAI `gpt-4o-mini` — vision recognition
- Google Gemini — vision alternative
- UPCitemdb — UPC lookup (free tier)
- Open Food Facts — EAN lookup (free, no key)
- Open Filament Database — filament catalog

**Docs to skim before starting:**
- axum examples: https://github.com/tokio-rs/axum/tree/main/examples
- sqlx SQLite setup: https://docs.rs/sqlx/latest/sqlx/sqlite/index.html
- zxing-js browser: https://github.com/zxing-js/browser
- Web NFC: https://developer.mozilla.org/en-US/docs/Web/API/Web_NFC_API
- cross-rs: https://github.com/cross-rs/cross