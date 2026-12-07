# Contributing to Spoolodex

Thanks for taking a look. This is a hobby project, so the bar is "does it work
and is it clear", not process for its own sake.

## Getting set up

```bash
git clone https://github.com/CrazyOldWizard/Spoolodex.git
cd Spoolodex
cargo run
```

Then open <http://localhost:8080/>. The database is created at
`./data/spoolodex.db` on first run. Rust 1.83+ is required; there is nothing
else to install, because SQLite is compiled in.

VS Code settings, tasks, and debug configurations are committed in `.vscode/`.
Recommended extensions are offered when you open the folder.

### Windows

Rust defaults to the MSVC toolchain, which needs the *Desktop development with
C++* Visual Studio workload — headers and libraries, not just the compiler.
Without it you get:

```
LINK : fatal error LNK1104: cannot open file 'msvcrt.lib'
```

Either install that workload, or use the GNU toolchain, which only needs
MinGW-w64:

```powershell
winget install BrechtSanders.WinLibs.POSIX.UCRT
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal --component clippy,rustfmt
rustup override set stable-x86_64-pc-windows-gnu
```

`rustup override` is per-machine, so a fresh clone needs it run again.

## Before you open a pull request

CI runs these three, and they are not optional:

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```

If you touched `migrations/`, also run `sh scripts/check-migrations.sh` (or
`.\scripts\check-migrations.ps1` on Windows) — see
[Adding a migration](#adding-a-migration).

Clippy warnings are errors. If a lint is genuinely wrong for a given line,
justify the `#[allow(...)]` in a comment rather than disabling it crate-wide.

## How the code is arranged

```
src/
  config.rs     env + config.toml, feature flags
  db.rs         SQLite pool, pragmas, migrations
  error.rs      AppError -> JSON responses
  events.rs     in-process event bus (phase-2 plugin seam)
  images.rs     photo decode, downscale, re-encode
  models.rs     serde/sqlx types
  recognizers/  PhotoRecognizer trait, barcode providers, lookup cache
  repo.rs       shared queries, code generation, search
  search.rs     FTS5 query building
  voice/        intent parser and query answering
  routes/       one module per resource; pages.rs holds the HTML
templates/      Askama templates, compiled into the binary
static/         CSS and JS, embedded via include_str!
migrations/     numbered sqlx migrations
```

A few decisions that will look unusual until you know why:

- **Assets are embedded.** `include_str!` keeps the single binary
  self-contained. Adding a new JS file means adding a route in
  `routes/pages.rs`.
- **SQLite pragmas live in `db.rs`, never in a migration.** sqlx runs
  migrations inside a transaction, and SQLite refuses to change
  `journal_mode` there, so a `PRAGMA journal_mode = WAL` in a migration
  silently does nothing.
- **Search input never reaches FTS5 raw.** `search::fts_query` reduces text to
  alphanumeric prefix terms so a stray quote cannot become a syntax error.
- **Pages work without JavaScript.** Forms POST and redirect. JavaScript
  enhances; it never gates a core flow.

## Adding a migration

Create `migrations/000N_short_description.sql`. They run automatically at
startup and are applied in filename order.

**Never edit, rename or delete a migration that has already been applied.** Add
a new one instead.

This is enforced in three places, because getting it wrong breaks existing
installations rather than the build:

1. **sqlx checksums** every applied migration and refuses to start against an
   existing database when one changes:
   `migration 1 was previously applied but has been modified`. That is a real
   safety net, but it fires at deploy time — on your Pi, during an upgrade.
2. **CI** runs `scripts/check-migrations.sh` against the pull request's base
   branch and fails on any modified, deleted or renamed migration. It also
   rejects filenames that sqlx would silently ignore, such as `5-fix.sql`.
3. **Locally**, run the same check before pushing:

   ```powershell
   .\scripts\check-migrations.ps1          # Windows
   ```
   ```bash
   sh scripts/check-migrations.sh          # Linux / macOS
   ```

   It defaults to comparing against `origin/main`; pass a different ref as the
   first argument if needed. It fails closed if the ref cannot be resolved,
   rather than passing vacuously.

If you add a column that search should cover, update the `spools_fts` triggers
in a new migration and rebuild the index there.

### Optional: block it locally

On GitHub Free, branch protection is not available on private repositories, so
CI can only *flag* a migration edit — it cannot stop a merge, and it never sees
a direct push to `main` until after the fact. If you push straight to `main`, a
pre-push hook is the only thing that stops it beforehand:

```bash
git config core.hooksPath .githooks
```

That enables [.githooks/pre-push](./.githooks/pre-push), which refuses a push
that modifies, deletes or renames an existing migration. It is opt-in per
clone — a fresh clone or a second machine needs the command again — and a false
alarm can be bypassed with `git push --no-verify`.

See [docs/GOING-PUBLIC.md](./docs/GOING-PUBLIC.md) for enabling real branch
protection once the repository is public.

## Adding a vision provider

`recognizers::PhotoRecognizer` is the seam. Implement it, then select it in
`routes/lookup.rs` based on config. Keep the trait object-safe by returning the
boxed `RecognizerFuture`.

Providers must degrade gracefully: if the provider is misconfigured the feature
should report itself disabled, and if a request fails the user should get a
readable message rather than a 500.

## Tests

Integration tests live in `tests/` and use a real SQLite database in a temp
directory via `common::TestApp`. They must stay hermetic — the default harness
switches barcode lookup off so no test reaches the network.

When you add an endpoint, add a test that would fail without the new behaviour.
Prefer a few focused cases over broad coverage theatre.

## Style

- 100 column lines, `cargo fmt` default otherwise.
- Comments explain *why*. If a line needs a comment to explain *what* it does,
  rename something instead.
- Errors reach the user as plain language; internal detail is logged, never
  echoed. See `error.rs`.
- Don't leak secrets into logs or error bodies. `OPENAI_API_KEY` is
  `serde(skip)` on purpose — keep it that way.

## Reporting bugs

Include what you did, what you expected, what happened, and the output of
`journalctl -u spoolodex --lines=50` (or `docker compose logs`) if it is a
deployment problem. The startup log line records which features are enabled,
which is usually the fastest clue.

## License

Contributions are accepted under the MIT license in [LICENSE](./LICENSE).
