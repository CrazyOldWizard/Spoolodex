# Spoolodex

Self-hosted 3D printer filament spool tracker. The core interaction is
deliberately small: **scan a spool, scan a bin — done.** Everything else exists
to reduce the friction of getting a spool into the database or finding one you
own.

> **LAN-only, no authentication.** Anyone who can reach the port can read and
> change every record. Do not expose Spoolodex directly to the internet; keep it
> on a trusted network or behind an authenticated tunnel. See the
> [security model](./SECURITY.md).

See [PLAN.md](./PLAN.md) for the full design and milestone breakdown.

- [Installing on a Raspberry Pi](./docs/INSTALL-PI.md)
- [Contributing](./CONTRIBUTING.md) · [Security model](./SECURITY.md) · [Releasing](./docs/RELEASING.md) · [Changelog](./CHANGELOG.md)

## Status

**Milestone 6 — v1.** Feature-complete for the scope in [PLAN.md](./PLAN.md). It
packages for a Raspberry Pi as a static arm64 binary in a systemd service, or as
a multi-arch Docker image. The release workflow publishes the image to GHCR and
ships prebuilt binaries for Linux, Windows and macOS. See
[CHANGELOG.md](./CHANGELOG.md) for what is done and what is still unverified.

### Pages

| Path | Purpose |
|---|---|
| `/scan` | Scan a spool, then a bin. Info labels are answered here too; auto-focuses the input for USB HID scanners; has a mic for spoken questions |
| `/scan/{code}` | Deep link for an NFC tag or QR label — auto-submits the code, then drops it from the URL |
| `/spools?q=` | Spool list with a search box and mic, plus the add form, which starts expanded. Search covers brand, material, colour, notes, codes and barcodes |
| `/spools/{id_or_code}` | Spool detail: an edit form (catalogue, barcode, photo, or by hand) that can save in place or save and return to the list, photo upload, movement history, QR, NFC write, and retire/delete |
| `/locations` · `/locations/{id_or_code}` | Location tree with colour dots per row / detail with contents, an edit form for the name, kind, parent and NFC tag, QR code, NFC write, and retire/delete |
| `/qr/{code}` | SVG QR encoding the absolute `/scan/{code}` URL — for printing bin labels |
| `/images/{id}.jpg` | Stored spool photo |

### Search

`spools_fts` is an FTS5 external-content table over brand, material, colour and
notes, kept in sync by triggers. User text is never handed to FTS5 raw: it is
split into alphanumeric terms, each becomes a prefix query, so `prus` matches
`Prusament` and a stray quote cannot cause a syntax error. Multi-word queries
are ANDed. `short_code` and `barcode` are matched separately, because the index
deliberately does not cover them.

Colour words are also matched against each spool's stored hex through a small
palette in `src/color.rs` — 23 names, each with a family. `red` finds a spool
whose only colour is `#b3202a`, and a family word covers its shades, so `red`
finds `Maroon`; a specific shade keeps its meaning, so `maroon` does not return
every red. The rest of the query still has to match, so `red PETG` is not
widened to every red spool, and an intensity word (`dark`, `neon`, `pastel`)
sharpens the colour rather than filtering on itself.

The spools page filters as you type: the table is redrawn from `/api/spools?q=`
after each pause, and backspacing the box empty restores the whole list instead
of leaving the previous matches on screen. The form still submits normally when
JavaScript is off.

Locations get a plain substring search instead of a second FTS index — the table
is small and the extra machinery would not pay for itself.

### Voice

Speech recognition and synthesis run in the browser, so voice adds no load to
the Pi. The transcript is POSTed to `/api/query`, parsed by a hand-written
tokenizer and slot filler, and answered from SQLite. Unrecognised phrasing gets
guidance rather than an error, and bare search terms fall back to a search.

The Ask box on the scan page also shows what it found: whatever spools matched
are listed under the sentence with their colour swatch and code. A question the
parser cannot classify, or whose slots match nothing, is retried as a search of
its meaningful words (the "where is the" framing is dropped), so the "I couldn't
find any spool" answer is only spoken and shown when both ways of looking come
up empty.

| Phrasing | Intent |
|---|---|
| "where is the red PLA" | locations of matching spools |
| "what bins have red PLA" | matching spools grouped by bin |
| "what is in BIN-0001" | contents of that location |
| "how many PETG spools" | count with filters |
| "how many spools" | total, plus how many are unassigned |
| "list red PLA" / "show me Prusament" | matching spools |
| "which spools are unassigned" | spools with no location |
| "move SP-0001 to BIN-0002" | moves the spool, recorded with source `voice` |

Voice-triggered moves are supported because the phrasing is explicit; the answer
states what happened and the page reloads to show the new state.

### Adding a spool

- **Catalogue** — search SpoolmanDB and the Open Filament Database locally, then
  pick a match to fill the form. When a provider left the material blank or wrote
  `UNKNOWN` but named it in the product ("PLA+ Black"), the material is inferred
  from the name, and the material and brand are taken out of it before the
  remainder goes in the colour field.
- **Manual** — the form takes under 10 seconds; it is the fallback for everything.
- **Barcode** — scan a retail UPC/EAN and pick a candidate. Only the box usually
  has one, so this is a bonus path rather than the main one.
- **Photo** — photograph the spool, label, or box and let the vision provider
  prefill the form. Disabled, with an explanation, when no key is configured.

A brand typed into a spool — while adding or editing — is remembered in the
brands table, so it is offered as a suggestion next time and survives the spool
being renamed or deleted.

The form also accepts an optional **sticker code**. Fill it with a pre-printed
barcode's number and that number becomes the spool's scan code, which is the
quickest way to bring a set of blank barcode labels into use.

### Enrichment providers

| Provider | Needs a key | Used for |
|---|---|---|
| Open Food Facts | no | EAN lookup, broad coverage |
| UPCitemdb (trial) | no | Retail UPC lookup, ~100 requests/day |
| OpenAI `gpt-4o-mini` | yes | Reading photographed labels |

Barcode results are cached in SQLite for 30 days, including misses — the free
tiers are rate limited, and re-asking for a code nobody knows about would burn
the daily quota.

### Scanning without a keyboard

- **USB HID scanners** type into the focused input and press Enter. No config.
- **Camera** uses `BarcodeDetector` where available and lazily loads the
  vendored `@zxing/browser` bundle otherwise, so Safari and Firefox work too.
  The 395 KB library is only fetched when the camera is first opened.
- **NFC** writes an NDEF URL record pointing at `/scan/{code}`. Web NFC is
  Android Chrome only; everywhere else the page shows a QR code and a copyable
  URL for any tag-writer app.

> **The camera and Web NFC need a secure context.** Browsers refuse to expose
> `getUserMedia` and `NDEFReader` over plain `http://` on a LAN address, so on a
> Pi you must serve HTTPS (see `TLS_CERT`/`TLS_KEY` below) or front the app with
> a TLS-terminating proxy such as Caddy or Tailscale. `localhost` is exempt. Over
> plain HTTP the scan page says so and disables the camera button rather than
> failing silently.

### JSON API

| Endpoint | Purpose |
|---|---|
| `GET /healthz` · `GET /version` | Liveness and build info |
| `GET /api/spools?q=&material=&location=&retired=1` | List, full-text search, filters; `retired=1` lists retired spools instead of live ones |
| `POST /api/spools` | Create; `short_code` is generated as `SP-0001` when omitted |
| `GET /api/spools/{id_or_code}` | Fetch one (code is case-insensitive) |
| `PATCH /api/spools/{id_or_code}` | Update; omitted fields are left alone |
| `DELETE /api/spools/{id_or_code}` | Delete |
| `POST /api/spools/{id_or_code}/move` | `{"to_location": "BIN-0001"}` |
| `POST /api/spools/{id_or_code}/retire` · `/restore` | Take a spool out of circulation / put it back |
| `GET /api/spools/{id_or_code}/history` | Last 10 movements |
| `GET /api/locations?retired=1` · `POST /api/locations` | List (same `retired` switch) / create |
| `GET` · `PATCH` · `DELETE /api/locations/{id_or_code}` | Fetch / update / delete (spools are unassigned, not deleted) |
| `POST /api/locations/{id_or_code}/retire` · `/restore` | Take a bin out of circulation / put it back; `?contents=keep` (default), `retire`, or `unassign` decides what happens to the spools inside |
| `POST /api/scan` | `{"code": "...", "session_id": "..."}` — the core state machine |
| `GET /api/scan/state?session_id=...` | Restore an in-flight scan after a refresh |
| `POST /api/scan/reset` | Drop an open session |
| `POST /api/spools/{id_or_code}/photo` | Multipart upload; downscaled and stored |
| `GET /api/lookup/barcode/{code}` | `{enabled, cached, candidates[]}` from the lookup pipeline |
| `POST /api/lookup/photo` | Multipart upload; `{enabled, candidates[]}` from the vision provider |
| `GET /api/config` | Which enrichment features are switched on |
| `POST /api/query` | `{"text": "what bins have red PLA"}` → `{intent, answer, spools[], locations[]}` |

`/api/scan` returns `action` as one of `awaiting_bin`, `awaiting_spool`,
`moved`, `retired`, `unknown`, or `idle`. Sessions live in SQLite with a 5-minute
TTL, so they survive a restart; a scan of another spool replaces the held one.

`/api/scan` also accepts the `INFO-` payloads printed on info labels, and answers
them with `action: "info"` — `location` names the place and `contents` names the
filaments inside it (`short_code`, `label`, `material`, `color_hex`,
`remaining_g`). No session is opened, replaced or dropped: a spool held for a
move stays held.

Location kinds are `room`, `shelf`, `bin`, `printer`, and `other`. Codes are
generated per kind (`BIN-0001`, `PRN-0001`, …) unless supplied. Numbers are
handed out from a high-water mark kept in the `settings` table, so a deleted
spool or bin never frees its code — a sticker on a shelf must not silently
become a different record.

Retiring a bin that still holds spools asks what should happen to them, because
there is no safe default: **retire the spools too**, **take them out and leave
them unassigned**, or **leave them in the retired bin** (they are still
physically there). Over the API the default is the conservative one, `keep`.

### Deliberate deviations from PLAN.md

- **No htmx.** Pages are Askama templates with small purpose-built scripts.
  Normal form POSTs with redirects keep the app fully usable without
  JavaScript, and there is no CDN dependency — important for a LAN-only device.
- **Static assets are embedded** via `include_str!`, so the single binary stays
  self-contained; nothing needs to ship next to it.
- **Scan session id travels in the request body**, not a cookie, which keeps
  the API stateless to test and avoids cookie parsing dependencies.
- **TLS is built in** rather than left to the deployment. Without it the
  milestone's own definition of done is unreachable on a LAN.
- **`@zxing/browser` is vendored** (MIT, `static/vendor/ZXING-LICENSE.txt`)
  instead of loaded from a CDN, so scanning works with no internet access.
- **Photo recognition is behind a trait** (`PhotoRecognizer`) so another
  provider can be added without touching the routes.
- **Barcode lookups are cached including misses**, for 30 days. The free tiers
  are rate limited, and a repeat lookup of an unknown code would otherwise burn
  the daily quota.
- **Voice needs no server-side speech code.** Recognition and synthesis are
  browser APIs, so the Pi only ever sees a text string.
- **Locations use substring search, not FTS5.** The table is tiny; a second
  index would be machinery without a payoff.
- **Webhooks are specified but not implemented.** `plugins.example/webhook/`
  documents the event contract and ships a receiver, and a test fails if the
  samples drift, but the outbound delivery itself is phase 2.

## Requirements

- Rust 1.83+ (`rustup` recommended; the MSVC toolchain needs Visual Studio
  Build Tools on Windows)
- No SQLite install needed — it is compiled in

## Run

```bash
cargo run
```

Then open <http://localhost:8080/> — it redirects to `/scan`. The database is
created at `./data/spoolodex.db` along with `-wal`/`-shm` files.

```bash
cargo test          # unit and integration tests: CRUD, scan, pages, lookups, images, search, voice
cargo clippy --all-targets -- -D warnings
cargo fmt --all --check
```

## Development environment

VS Code settings, tasks, and debug configs are committed in `.vscode/`.
Recommended extensions are listed in `.vscode/extensions.json` — VS Code
offers to install them when the folder is opened.

Tasks (Ctrl+Shift+B / Terminal → Run Task): `cargo build`, `cargo test`,
`cargo clippy`, `cargo fmt`, `cargo run`, and `cross-compile (aarch64
linux-musl)`.

Debugging: pick **Debug spoolodex (CodeLLDB)** or **Debug spoolodex (gdb)** and
press F5. Both start the server with `DATA_DIR=./data` and `RUST_LOG=debug`.

The database is registered as a SQLTools connection, so it can be browsed from
the SQLTools sidebar once `cargo run` has created `data/spoolodex.db`.

`api.http` holds request snippets for the REST Client extension.

### Windows

Rust on Windows defaults to the `msvc` toolchain, which needs the *Desktop
development with C++* Visual Studio workload (headers and libs, not just the
compiler). Without it builds fail with:

```
LINK : fatal error LNK1104: cannot open file 'msvcrt.lib'
```

Either install that workload from the Visual Studio Installer, or stay on the
GNU toolchain, which only needs MinGW-w64:

```bash
winget install BrechtSanders.WinLibs.POSIX.UCRT
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal --component clippy,rustfmt
rustup override set stable-x86_64-pc-windows-gnu   # applies to this directory
```

`rustup override` is stored per-machine, so a fresh clone needs it run again.
`unset` it with `rustup override unset` once the MSVC workload is installed.

## Configuration

Precedence: environment variables → `$DATA_DIR/config.toml` → defaults.

| Variable   | Default  | Notes                                          |
|------------|----------|------------------------------------------------|
| `DATA_DIR` | `./data` | Database, images, and `config.toml` live here   |
| `PORT`     | `8080`   | Listen port (binds `0.0.0.0`)                   |
| `RUST_LOG` | `info`   | `tracing` filter directives                     |
| `TLS_CERT` | —        | PEM certificate chain; enables HTTPS            |
| `TLS_KEY`  | —        | PEM private key; must be set with `TLS_CERT`    |
| `BARCODE_LOOKUP` | `on` | `off` disables the UPCitemdb / Open Food Facts pipeline |
| `CATALOG_SYNC` | `on` | `off` disables the filament catalogue import |
| `CATALOG_REFRESH_HOURS` | `24` | How stale the cached catalogue may get before a background refresh |
| `SCANNER_DEVICE` | — | Pin the on-device bridge to one device: a full path, or a fragment of its `/dev/input/by-id` name. Overrides auto-discovery |
| `SCANNER_AUTO` | `off` | Read every USB HID keyboard as a scanner candidate (Linux; installed as `on` by `ENABLE_SCANNER=1`) |
| `VISION_PROVIDER` | `none` | `none` or `openai`                    |
| `OPENAI_API_KEY` | —   | Secret, environment-only; required by `VISION_PROVIDER=openai` |
| `VISION_MODEL` | `gpt-4o-mini` | Any chat model that accepts images |

```toml
# $DATA_DIR/config.toml
port = 8080
log_filter = "info"
busy_timeout_secs = 5
image_max_px = 800
lookup_cache_days = 30
barcode_lookup = true
catalog_sync = true
catalog_refresh_hours = 24
vision_provider = "none"
# tls_cert = "/etc/spoolodex/cert.pem"
# tls_key  = "/etc/spoolodex/key.pem"
```

Secrets are environment-only by policy; `OPENAI_API_KEY` is `serde(skip)` in the
config struct, so it physically cannot be read from `config.toml`. Setting
`VISION_PROVIDER=openai` without a key fails at startup rather than silently
disabling the feature.

### Enabling HTTPS on the Pi

The phone camera and Web NFC require a secure context. A self-signed
certificate works for a hobby LAN setup — browsers warn once and then remember
the exception:

```bash
openssl req -x509 -newkey rsa:2048 -nodes -days 825 \
  -keyout key.pem -out cert.pem -subj "/CN=spoolodex.local" \
  -addext "subjectAltName=DNS:spoolodex.local,IP:192.168.1.50"

TLS_CERT=/srv/spoolodex/cert.pem TLS_KEY=/srv/spoolodex/key.pem ./spoolodex
```

Use the LAN IP or hostname you actually browse to in `subjectAltName`, or the
browser will reject the certificate. If you'd rather terminate TLS elsewhere,
Caddy or Tailscale Serve work fine and need no `TLS_*` settings here.

## Database notes

`journal_mode=WAL`, `foreign_keys=ON`, and `busy_timeout` are applied per
connection in [src/db.rs](./src/db.rs). They must **not** go in a migration
file: sqlx runs migrations inside a transaction, and SQLite will not change
`journal_mode` there — the pragma is silently ignored.

## Target hardware

Pi 3 and newer (aarch64). armv7 remains a fallback target. No local ML, no
Postgres, and no compiling on the device — build on a desktop or in CI.

## Prebuilt binaries

Every tagged release attaches builds for all six targets:

| Artifact | Runs on |
|---|---|
| `spoolodex-<v>-x86_64-unknown-linux-musl.tar.gz` | Any Linux x86-64, statically linked |
| `spoolodex-<v>-aarch64-unknown-linux-musl.tar.gz` | Pi 3/4/5, Zero 2 W, other arm64 Linux |
| `spoolodex-<v>-armv7-unknown-linux-musleabihf.tar.gz` | Pi 2 and other armv7 Linux |
| `spoolodex-<v>-x86_64-pc-windows-msvc.zip` | Windows 10/11 x64 |
| `spoolodex-<v>-aarch64-apple-darwin.tar.gz` | Apple Silicon Macs |
| `spoolodex-<v>-x86_64-apple-darwin.tar.gz` | Intel Macs |

The Linux archives also contain the systemd unit and installer. Or use the
multi-arch Docker image, which works on all three operating systems via Docker
Desktop.

## Plugins (phase 2)

Domain events are already emitted on an in-process bus in `src/events.rs`, but
nothing subscribes yet. [plugins.example/webhook/](./plugins.example/webhook/)
documents the event contract and includes a runnable receiver, so external
scripts can be written against a stable shape.

## Installing on a Pi

See **[docs/INSTALL-PI.md](./docs/INSTALL-PI.md)** for the full walkthrough
(binary + systemd, or Docker), configuration, HTTPS for the phone camera, and
backups.

The short version, from Windows:

```powershell
.\scripts\package.ps1 -Target linux-arm64   # -> dist\spoolodex-<version>-aarch64-...-musl.tar.gz
scp dist\*.tar.gz pi@<pi>:/tmp/
ssh pi@<pi>
#   tar -xzf /tmp/spoolodex-*.tar.gz -C /tmp && cd /tmp/spoolodex-* && sudo bash ./install.sh
```

`.\scripts\package.ps1 -Target all` builds linux-arm64, linux-amd64 and
windows-amd64 locally. macOS builds come from the release workflow, since
Darwin binaries can only be produced on Apple hardware.

## Cross-compile

Don't compile on the Pi. For an aarch64 static binary from Windows or Linux
without Docker (uses Zig as the C toolchain so bundled SQLite cross-builds too):

```bash
rustup target add aarch64-unknown-linux-musl
cargo install cargo-zigbuild
cargo zigbuild --release --target aarch64-unknown-linux-musl
```

Result: `target/aarch64-unknown-linux-musl/release/spoolodex`, a statically
linked binary around **6.2 MB** — well under the 10 MB budget.

For armv7 (Pi 2), substitute `armv7-unknown-linux-musleabihf`.

Docker `buildx` covers multi-arch once Docker is available: CI builds the image
on every push and runs it, and the release workflow publishes
`linux/amd64` + `linux/arm64` to GHCR on a `v*` tag. See
[docs/RELEASING.md](./docs/RELEASING.md) for tagging a release and making the
GHCR package public.

## Layout

```
src/
  main.rs      bootstrap: config, tracing, pool, serve
  config.rs    env + config.toml loading
  db.rs        SQLite pool, pragmas, migrations
  error.rs     AppError → JSON error responses
  events.rs    in-process event bus (phase-2 plugin seam)
  images.rs    photo decode, downscale, re-encode, serving guard
  models.rs    serde/sqlx types
  recognizers/ vision trait, barcode providers, lookup cache
  repo.rs      shared queries and code generation
  search.rs    FTS5 query building and result merging
  voice/       intent parser and query answering
  routes/
    mod.rs     router assembly, AppState, health
    spools.rs  spools CRUD + move + history + photo upload
    locations.rs locations CRUD + tree validation
    scan.rs    the scan state machine
    lookup.rs  barcode and photo enrichment endpoints
    query.rs   /api/query
    pages.rs   HTML pages, form handlers, embedded assets
templates/     Askama templates (compiled in)
static/        app.css, scan.js, add.js, nfc.js, voice.js, vendor/
migrations/    numbered sqlx migrations
tests/         integration tests
deploy/        systemd unit and installer
scripts/       package.ps1 (build release artifacts)
docs/          Pi install and release guides
plugins.example/ documented phase-2 webhook contract
```

## Labels and scanning

Two label styles are produced per spool and per location:

- `/qr/{code}` — a QR code encoding the deep link, for a phone camera.
- `/barcode/{code}` — a Code 128 barcode of the bare code, for a USB laser
  scanner. A laser scanner is a keyboard wedge and cannot read QR, so a label
  for one must be 1D.

`/labels` lets you choose both the code format and the page layout:

- **Code format** — Code 128 for USB laser scanners, or QR for a phone camera
  (including Spoolodex's own camera scanner).
- **Layout** — the existing 30-up sticker sheet, or **large cards on plain
  paper**: six 3in square cards per Letter or A4 page, with dashed cut guides.
  The cards default to QR, show the record's name as well as its code, and can
  be cut out and taped or laminated.

`/labels` lists every live spool and location with a tick box for each, so a
sheet holds only what still needs printing — tick a handful after adding new
spools, rather than reprinting the whole set. Shift+click extends the last tick
down a run of rows in the same column, and **Select unassigned** ticks the label
box of every spool that has no bin yet. Each row offers two labels:

| Tick | Code | Scanning it |
|---|---|---|
| **Label** | `SP-0001` | Holds the spool, so the next scan is its new bin |
| **Info** | `INFO-SP-0001` | Reports which bin holds that spool; moves nothing |

The same pair applies to bins: `BIN-0002` moves a held spool into it, while
`INFO-BIN-0002` lists the filaments inside. Printers work the same way —
`PRN-0001` is a target for a held spool, and `INFO-PRN-0001` lists what is
loaded in it. An info label is a plain printed payload, not server state, so it
works on a sticker that was printed before the record existed. Spools, bins,
printers and info labels can share one sheet; the 30-up stock gives each series
its own pictogram.

`/labels?kind=spool` (or `kind=bin`, `kind=printer`) still prints every record of
that kind on a print-ready 30-up Letter sheet, matching standard address-label
stock (2.625" × 1" labels, 0.125" gutter). Print at **100% / actual size**; "fit
to page" moves every label off its die cut. Add `start` and `count` to print a
blank numbered range before the spools exist, and `codes=SP-0001,INFO-BIN-0002`
to print a chosen set from a link.

The 30-up sheet still defaults to barcodes; add `format=qr` to put QR codes on
that same stock. Add `layout=cards` for large QR cards, `format=barcode` to put
1D codes on the cards, or `paper=a4` to use A4 instead of Letter. On QR sheets
and cards the record's name is printed beside or above its code.

A print run no longer has to start at the first die cut: **Labels already used
on this sheet** (`skip=N`) leaves that many slots blank, so a part-used sheet
can go through the printer again and the new labels land where the paper left
off. This works for the six-card pages too. **Change selection** returns to the
picker with the same ticks, format, layout and paper, so adjusting a run does
not mean starting over.

Pre-printed sheets that name things `SPOOL-0001` or `BIN-01` still scan: a code
that does not match literally is retried in this app's own form (`SP-0001`,
`BIN-0001`). The literal code always wins, so a short code you chose yourself is
never shadowed.

A scan is caught on every page, not just `/scan`. A keyboard-wedge scanner's
keystrokes are buffered by `/static/scan-capture.js` and, if they arrived at
scanner speed and ended with Enter, handed to `/scan/{code}` — including when
they land in a focused, empty search box, where the form submit is suppressed.
Keystrokes that look like typing are left alone, so the search boxes still work.
A scan from the server-side bridge (below) pulls every open page to `/scan` too.

### Scanning with a USB scanner

A USB barcode scanner types into whichever window has focus on the machine it is
plugged into, so one attached to the server cannot reach a browser on a phone or
laptop. Let Spoolodex read scanners attached to the server by installing the
scanner drop-in:

```bash
# from the extracted tarball
sudo ENABLE_SCANNER=1 bash ./install.sh
```

That is the only setup. No device name or USB ID is needed. The drop-in opens
`/dev/input` and turns on automatic discovery: Spoolodex watches every keyboard
input node in `/dev/input/by-id`, including wired scanners, wireless dongles,
and devices plugged in later. More than one may be connected at a time; whichever
one sends a scan is read.

The bridge reads `/dev/input` directly. Automatic mode accepts only fast,
Enter-terminated bursts of at least three characters, like the browser-side
keyboard capture. Ordinary typing on another keyboard attached to the Pi is
left alone. Accepted scans are posted to the local API, and every open `/scan`
page picks them up within about a second.

If you need to pin one particular device, set `scanner_device` in
`$DATA_DIR/config.toml` to its full path or a unique fragment of its by-id name
(or set `SCANNER_DEVICE`). That disables auto-discovery. Remove an older
`scanner_device` line if the bridge keeps opening the old device instead of
discovering the new one.

`/dev/input` is hidden without the drop-in, so the automatic bridge logs that it
cannot list devices until the installer has been run with `ENABLE_SCANNER=1`.
Scanner keystrokes are also delivered normally to any local desktop session, so
if a browser is running on the Pi itself the scan arrives both ways.

## Filament data

The add form can search a filament catalogue imported from two open projects and
cached in the local database:

- [SpoolmanDB](https://github.com/Donkie/SpoolmanDB) — the catalogue that ships
  with Spoolman.
- [Open Filament Database](https://openfilamentdatabase.org) — community-driven,
  maintained by SimplyPrint, published under the MIT licence.

Both publish the same Spoolman-compatible JSON, so one importer serves both.
Spoolodex only caches this data locally; it never modifies or redistributes it.
If a filament is missing or wrong, contributing the correction upstream fixes it
for every tool that uses these databases. Set `CATALOG_SYNC=off` to run fully
offline.

## License

MIT — see [LICENSE](./LICENSE).
