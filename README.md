# Spoolodex

Self-hosted 3D printer filament spool tracker. The core interaction is
deliberately small: **scan a spool, scan a bin — done.** Everything else exists
to reduce the friction of getting a spool into the database or finding one you
own.

See [PLAN.md](./PLAN.md) for the full design and milestone breakdown.

## Status

**Milestone 0 — toolchain smoke test.** The server boots, applies migrations,
and serves liveness/version endpoints. No scanning, CRUD, camera, vision, or
voice yet.

| Endpoint       | Purpose                                       |
|----------------|-----------------------------------------------|
| `GET /`        | Placeholder page                              |
| `GET /healthz` | Liveness; queries SQLite (503 on failure)      |
| `GET /version` | Package name and version                       |

## Requirements

- Rust 1.83+ (`rustup` recommended; the MSVC toolchain needs Visual Studio
  Build Tools on Windows)
- No SQLite install needed — it is compiled in

## Run

```bash
cargo run
```

Then open <http://localhost:8080/healthz>. The database is created at
`./data/spoolodex.db` along with `-wal`/`-shm` files.

```bash
cargo test          # includes an end-to-end migration + /healthz test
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

```toml
# $DATA_DIR/config.toml
port = 8080
log_filter = "info"
busy_timeout_secs = 5
```

Secrets are environment-only by policy and never read from `config.toml`.

## Database notes

`journal_mode=WAL`, `foreign_keys=ON`, and `busy_timeout` are applied per
connection in [src/db.rs](./src/db.rs). They must **not** go in a migration
file: sqlx runs migrations inside a transaction, and SQLite will not change
`journal_mode` there — the pragma is silently ignored.

## Target hardware

Pi 3 and newer (aarch64). armv7 remains a fallback target. No local ML, no
Postgres, and no compiling on the device — build on a desktop or in CI.

## Cross-compile

Don't compile on the Pi. For an aarch64 static binary from Windows or Linux
without Docker (uses Zig as the C toolchain so bundled SQLite cross-builds too):

```bash
rustup target add aarch64-unknown-linux-musl
cargo install cargo-zigbuild
cargo zigbuild --release --target aarch64-unknown-linux-musl
```

Result: `target/aarch64-unknown-linux-musl/release/spoolodex`, a statically
linked binary around **2.6 MB** — well under the 10 MB budget. Copy it to the Pi
and run it with `DATA_DIR=/srv/spoolodex`.

For armv7 (Pi 2), substitute `armv7-unknown-linux-musleabihf`.

Docker `buildx` remains the supported multi-arch path once Docker is available:
`docker buildx build --platform linux/arm64 -t spoolodex .`

## Layout

```
src/
  main.rs      bootstrap: config, tracing, pool, serve
  config.rs    env + config.toml loading
  db.rs        SQLite pool, pragmas, migrations
  events.rs    in-process event bus (phase-2 plugin seam)
  routes/      HTTP handlers
migrations/    numbered sqlx migrations
tests/         integration tests
```

Later milestones add `templates/`, `static/`, `recognizers/`, and `voice/`.

## License

MIT — see [LICENSE](./LICENSE).

