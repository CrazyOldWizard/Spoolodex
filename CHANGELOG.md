# Changelog

All notable changes are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **Printable QR labels and plain-paper cards.** The label picker now offers QR
  codes alongside Code 128 barcodes, and a second layout fits six 3in cards on a
  Letter or A4 page without needing die-cut sticker stock. Large cards default
  to QR, include the record's name and code, and have dashed cut guides. QR
  labels on the existing 30-up stock place the square code beside the words;
  the original 30-up barcode sheet stays the default. Format, layout and paper
  survive *Change selection*, reprint, and the blank-card shortcut.
- **Any USB keyboard-wedge barcode scanner works without device setup.**
  `ENABLE_SCANNER=1` now enables automatic discovery as well as opening
  `/dev/input`: the server watches every USB HID keyboard node in
  `/dev/input/by-id`, follows hotplug, and reads wired scanners and wireless
  dongles side by side. A dongle often enumerates under a different name from
  the wired cable even when both share the same USB vendor and product ID.
  Automatic mode accepts only fast, Enter-terminated bursts of at least three
  characters, so ordinary typing on another attached keyboard is ignored. An
  explicit `scanner_device` / `SCANNER_DEVICE` still pins one device.
- **Colour at a glance on the locations page.** Each row of the location tree
  now ends with the colours held in it: up to six dots, most-stocked first, and
  a `+N` when a place holds more distinct colours than that. Only spools stored
  directly in the location are counted, so a shelf's dots never stand in for
  what is in a bin below it. It answers "does this bin have red?" without
  opening every bin in turn.
- **Save and Return.** The spool and location edit forms carry a second button
  beside *Save changes*. It saves exactly the same way and then goes back to
  `/spools` or `/locations` instead of the record, so a run of edits does not
  need a click on the breadcrumb between each one.
- **Print onto a part-used sheet.** A run always started at the first die cut, so
  feeding a half-empty sheet back through the printer wasted the rest of it. The
  print page now offers *Labels already used on this sheet* (`skip=N`), which
  leaves that many slots blank at the front and starts the real labels where the
  paper left off. The gap is echoed in the summary line, and the number is kept
  with the sheet so it can be adjusted without re-picking anything.
- **Search understands a colour, not just its name.** A spool that only carried a
  hex — a catalogue import, or a swatch picked from the form — was invisible to
  "red". Colour words are now resolved against a small palette
  ([`src/color.rs`](./src/color.rs)) and matched to the stored hex, so `red`
  finds `#b3202a` with no colour name at all. A family word covers its shades
  (`red` finds Maroon) while a specific shade keeps its meaning (`maroon` does
  not return every red), an intensity word sharpens rather than filters (`dark
  red`), and the rest of the query still applies, so `red PETG` stays a material
  filter. The ask box uses the same rule, so "where is the red PLA" answers for a
  hex-only spool.
- **The Ask box shows what it found.** Spoken answers named spools faster than
  they could be read, and an unparsed question left only a sentence. Whatever the
  query matched is now listed under the answer as a vertical row of swatch, brand,
  colour, material and code, and a question the parser cannot turn into a query
  falls back to a search of the same words and shows those results instead.
- **A scan is caught on every page.** A keyboard-wedge scanner types into
  whatever has focus, so scanning while the spools or locations page was open
  sent the code into a search box or nowhere. A scan-shaped burst of keystrokes
  (fast, ending in Enter) is now recognised on every page and handed to
  `/scan/{code}`, including when it lands in a focused empty box — the page's own
  form submit is suppressed. Ordinary typing is left alone, and a scan made by
  the server-side bridge pulls every open page to `/scan` as well.
- **Catalogue hits fill a cleaner form.** A provider that left `material` blank
  or wrote `UNKNOWN` usually names it in the product ("PLA+ Black"); the material
  is inferred from the name and finish, and the colour field now gets the product
  name minus the material and brand, so it receives "Black" rather than "PLA+
  Black". Barcode and photo suggestions get the same inference.
- **Brands remember themselves.** A brand typed while adding or editing a spool
  joins the known-brands list, so it is offered next time without a separate
  "add a brand" step. Case-insensitive, so "SUNLU" and "Sunlu" stay one entry.
- **Info labels that only report.** A second barcode per record answers a
  question instead of starting a move: `INFO-SP-0001` says which bin holds that
  spool, and `INFO-BIN-0001` lists the filaments inside the bin — code, brand,
  colour, material and what is left on the roll — rather than just how many
  there are. The `INFO-` marker lives in the printed payload, not in server
  state, so the same sticker works on a pre-printed sheet and nothing has to be
  remembered between scans. An info scan writes nothing: a spool already held
  for a move stays held, and its session survives. The scan page shows the
  answer, the filaments as a list, and a link to the record. `/api/scan`
  reports `action: "info"` with `location` and `contents`.
- **Printer labels.** Printers are a location kind, so they already had codes
  (`PRN-0001`); they now print with their own pictogram and caption like spools
  and bins, and `INFO-PRN-0001` answers with what is loaded in the machine.
  `/labels?kind=printer` prints a whole printer sheet.
- **Pick the labels that go on a sheet.** `/labels` now lists every live spool
  and location with a tick box for its own label and for its info label, so only
  the codes that still need printing end up on the paper — add a few spools,
  print a few labels, instead of reprinting the whole set. Spools, bins and info
  labels can share a sheet, the selection is de-duplicated, and the result can
  be linked to with `?codes=SP-0001,INFO-BIN-0002`. `kind=spool`, `kind=bin`,
  `start` and `count` print the whole set or a blank range as before.
- **Retire a spool or a bin.** Retirement is the everyday "it's gone" action: the
  row, its photo, its code and its movement history all stay, and scanning the
  sticker reports it as retired instead of offering a move. Deletion is the
  escape hatch for mistakes and needs the code typed out, because it cannot be
  undone. Either way a code is never handed out twice — numbers come from a
  high-water mark in `settings`, not `MAX(short_code) + 1`, so an old sticker can
  never quietly start pointing at a new record. A location that still holds
  spools, or has locations beneath it, refuses to be deleted. Retiring a bin that
  still holds spools asks what to do with them — retire them too, take them out
  and leave them unassigned, or leave them in the retired bin — since none of
  those is a safe default. Both are available over the JSON API too:
  `POST /api/spools/{code}/retire` and `/restore`, and the same pair for
  locations, where `?contents=keep|retire|unassign` answers the question and
  defaults to `keep`.
- **Edit an existing location.** The bin page now carries an edit form for the
  name, kind, parent and NFC tag — so `BIN-0003` can become "Shelf 2 / Bin A1"
  without touching the database. Its code is fixed, because printed labels and
  NFC tags already point at it. The parent picker leaves out the location and
  everything beneath it, since those choices would build a cycle.
- **Edit an existing spool.** The spool page now carries an edit form with the
  same four ways to fill it in as adding one — Catalogue search, barcode lookup,
  photo recognition, or by hand — plus remaining weight, diameter and location.
  The form always submits every field, so blanking one clears it. Changing the
  location records a real movement attributed to `edit`.
- **Scan an unknown label to create it.** A code that matches nothing now offers
  a *Create spool …* or *Create bin …* button, derived from the code's prefix, and
  opens the add form with that exact code prefilled. Scanning becomes the way to
  register a label rather than retyping it.
- **Printable label sheets.** `/labels?kind=spool` (or `kind=bin`) renders a
  30-up Letter sheet matching standard address-label stock: 2.625" × 1" labels,
  0.125" gutter, 3 across by 10 down. Each label carries a Code 128 barcode, a
  caption, the code, and optional artwork. `start` and `count` print a blank
  numbered range.
- **Code 128 barcode output.** `/barcode/{code}` returns an SVG barcode of the
  bare code. A USB laser scanner cannot read the QR labels, so a label for one
  has to be 1D. `?height=` and `?text=0` tune it for sheets.
- **On-device scanner bridge.** With `SCANNER_DEVICE` set, the server reads
  `/dev/input` itself, collects keystrokes until Enter, and posts the scan to its
  own API, so a scanner attached to the Pi works with a browser on a phone or
  laptop. Needs the opt-in systemd drop-in (`ENABLE_SCANNER=1`), since the
  hardened unit hides `/dev/input`. The scan page polls `/api/scan/last`, so
  results from any source appear everywhere.
- **Sub-type on spools.** A material can now carry a sub-type such as Matte or
  Silk. It is title-cased on the way in, included in the spool label, and part of
  the full-text index so `matte` finds it.
- **Filament catalogue.** SpoolmanDB and the Open Filament Database are imported
  and cached in SQLite, so the add form searches tens of thousands of spools
  locally instead of calling out per keystroke. Both publish the same
  Spoolman-compatible JSON, so one importer serves both. `CATALOG_SYNC=off`
  disables it, `CATALOG_REFRESH_HOURS` sets how stale the cache may get, and
  `POST /api/catalog/refresh` forces a pull.
- **Simpler add form.** Catalogue search, brand suggestions, a material dropdown,
  colour swatches with an exact-picker escape hatch, and a place to record a
  brand of your own.

### Security

- **Public-release hardening.** The README and Pi guide now put the LAN-only,
  no-authentication warning up front, and SECURITY.md directs reports to
  GitHub's private vulnerability reporting. The workflows pin Actions to commit
  SHAs with least-privilege token permissions, use the maintained Zig setup
  action, and are watched by Dependabot, which groups minor and patch updates
  and leaves major updates for manual review.

### Changed

- **Static assets are revalidated, not kept for an hour.** The JS, CSS and label
  artwork are baked into the binary with no version in their URLs, so a browser
  that cached them could keep running the previous install's scripts against the
  new HTML — an info scan then showed only the summary line, with no list under
  it. They are now cached with `max-age=0, must-revalidate`, so an upgrade takes
  effect on the next page load instead of up to an hour later.
- **The add-spool form starts expanded.** It was collapsed unless the list was
  empty, which hid the main way to get a spool into the app. It is still a
  `<details>` element, so it can be tucked away when it is in the way.
- **Page shortcuts are buttons.** The label-sheet and live/retired shortcuts at
  the top of `/spools` and `/locations` were plain text links and read as body
  copy. They now use the same secondary-button styling as the rest of the app.
- **Picking labels got faster.** Shift+click extends the last tick down a run of
  rows in the same column, and a new *Select unassigned* button ticks the label
  box of every spool that has no bin yet. Neither touches the other column, since
  a label and an info label are different stickers.
- **The spools page filters as you type.** Search was a GET form, so results
  changed only on Enter and clearing the box left the old matches on screen.
  Typing now redraws the table from `/api/spools?q=` after a short pause, and
  backspacing the box empty restores the whole list; the query stays in the URL
  so a filtered view can still be linked to, and the form still submits for
  anyone without JavaScript.

### Fixed

- **Tagged releases no longer try to attach the Buildx cache.** The publish job
  now downloads only `spoolodex-*` artifacts, so the image builder's internal
  cache artifact cannot block creating the GitHub Release.
- **The ask box gave up before it searched.** A question whose slots matched
  nothing answered "I couldn't find any spool" even when a plain search of the
  same words would have found one — the fallback ran in the browser and changed
  only what was shown, never the spoken sentence. The retry now happens inside
  `/api/query`, before the answer is written: "where is the silk" (a sub-type the
  slot filter does not look at) reports where it is, and the failure sentence is
  reserved for the case where the parsed query and the search both come up
  empty. The question's framing ("where is the") is dropped before searching, so
  FTS's all-terms match is not defeated by words that were never on the spool;
  an unrecognised question that does match comes back as `intent: "list"` with
  the spools instead of guidance.
- **"Change selection" kept nothing.** Coming back from a sheet dropped every
  tick, because the link pointed at a bare `/labels`. The sheet now carries its
  codes back with it, so the picker opens with the same boxes ticked and only
  the adjustment is left to make.
- **Pre-printed label sheets now scan.** Sheets in the wild say `SPOOL-0001` and
  `BIN-01`; this build generates `SP-0001` and `BIN-0001`. A code that does not
  match literally is retried in canonical form, while the literal code always
  wins so a deliberately chosen short code is never shadowed.
- **The add form can now store a product barcode.** The `barcode` column was
  matched by the scan loop and by search, but `create_spool_form` hardcoded
  `barcode: None`, so the browser could never write one. There is now a
  *Product barcode* field, and a successful barcode lookup keeps the code on the
  spool. Barcode matching is case-insensitive, so alphanumeric codes such as
  Amazon ASINs work.
- **The in-app camera can read Spoolodex's own QR labels.** Labels encode a deep
  link, so the camera reported `https://…/scan/SP-0001` and matching failed with
  `Nothing matches 'https://…'`. Scanned text is now reduced to the bare code
  before lookup, for spools and for bins.
- **Placeholder strings no longer count as recognition results.** Providers
  return words such as `N/A` or `unknown` instead of omitting a field, which kept
  otherwise-empty candidates visible. Those values are dropped while cleaning.

## [1.0.0] — unreleased

First complete build. Everything below works and is covered by tests unless
noted under *Known gaps*.

### Added

- **Core scan loop.** Scan a spool, then a bin, and the spool moves. Sessions
  live in SQLite with a five-minute TTL, so an interrupted scan survives a
  restart, and scanning a different spool replaces the held one.
- **Spools and locations CRUD**, with generated codes (`SP-0001`, `BIN-0001`)
  or codes you supply. Location reparenting rejects cycles.
- **Photo storage.** Uploads are downscaled to an 800 px longest edge, re-encoded
  as JPEG, and stored under `DATA_DIR/images`.
- **Barcode lookup** over Open Food Facts and UPCitemdb, both keyless, with
  results cached for 30 days including misses.
- **Photo recognition** via a `PhotoRecognizer` trait with an OpenAI
  implementation, disabled cleanly when no key is configured.
- **Full-text search** over brand, material, colour and notes using FTS5 with
  prefix terms and trigger-maintained indexing.
- **Spoken queries.** A rule-based parser covers where-is, what-bins-have,
  what-is-in, how-many, count-all, list, unassigned and move. Speech runs in the
  browser, so it costs the server nothing.
- **Camera scanning** with `BarcodeDetector` where available and a vendored
  `@zxing/browser` fallback, loaded only when the camera opens.
- **NFC and QR tagging.** `/scan/{code}` deep links, NDEF URL writing on Android
  Chrome, and server-rendered QR codes for everything else.
- **Optional TLS**, because the camera and Web NFC need a secure context.
- **Packaging:** a static binary per platform (Linux x86-64/arm64/armv7,
  Windows x64, macOS arm64/x86-64), a systemd unit with an installer, and a
  non-root Docker image for `linux/amd64` and `linux/arm64`.
- **CI:** format, clippy with warnings denied, the full test suite, and a Docker
  job that builds the image, runs it and requires `/healthz` to answer.
- **Docs:** [README](./README.md), [Pi install guide](./docs/INSTALL-PI.md),
  [contributing](./CONTRIBUTING.md), [security model](./SECURITY.md), and the
  phase-2 [webhook contract](./plugins.example/webhook/README.md).

### Fixed

- `PRAGMA journal_mode = WAL` in a migration silently does nothing, because sqlx
  runs migrations inside a transaction and SQLite refuses to change journal mode
  there. The pragmas moved to connection setup.
- All-digit short codes were parsed as numeric primary keys, so a spool whose
  code was a numeric sticker could never be fetched by code. Resolution now
  tries the short code first.
- The Docker image shipped the placeholder `fn main() {}` binary: a plain
  `cargo build` after `COPY` considered the placeholder fingerprint fresh. The
  build now runs `cargo clean -p` and asserts the binary is larger than 1 MB.
- The server handled only Ctrl-C, so `docker stop` and `systemctl stop` killed it
  without a graceful shutdown. SIGTERM is now handled.

### Known gaps

These are deliberate: v1 was declared feature-complete before the hardware and
paid integrations could be exercised.

- **Not measured on a real Pi.** RSS and startup time on target hardware are
  unverified; the static arm64 binary is 6.2 MB.
- **Camera and NFC are untested on a physical phone.** The server side, deep
  links and QR generation are tested; the browser code is feature-detected and
  defensive but has not run on a real device.
- **Photo recognition has never called the live API.** Response parsing is unit
  tested, including code-fence handling, but the first real request is untried.
- **No authentication.** Any device that can reach the port can change
  everything. See [SECURITY.md](./SECURITY.md).
- **Voice recognition is untested with a real microphone.** Parsing and
  answering are covered end to end.

[Unreleased]: https://github.com/CrazyOldWizard/Spoolodex/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/CrazyOldWizard/Spoolodex/releases/tag/v1.0.0
