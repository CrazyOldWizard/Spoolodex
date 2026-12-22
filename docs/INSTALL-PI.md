# Installing Spoolodex on a Raspberry Pi

> **LAN-only, no authentication.** Anyone who can reach port 8080 can read and
> change every record. Do not expose it directly to the internet; keep it on a
> trusted network or behind an authenticated tunnel. See
> [SECURITY.md](../SECURITY.md).

Two ways to run it. Pick one:

| | Best for | Needs |
|---|---|---|
| **A. Binary + systemd** | A Pi used only for Spoolodex | Nothing on the Pi but systemd |
| **B. Docker** | Sharing the Pi with other containers | Docker |

Both end up serving the same thing on port 8080.

> **You only need HTTPS if you want the phone camera or NFC.** Typing on a
> desktop, and a USB barcode scanner, work fine over plain HTTP.

---

## Before you start

You need the Pi's address. On Raspberry Pi OS:

```bash
hostname -I
```

Write down the first address, e.g. `192.168.1.50`. Everything below uses
`$PI` for it.

---

## Path A — binary + systemd

### 1. Build on your computer, not on the Pi

Cross-compiling from Windows (or Linux/WSL):

```powershell
.\scripts\package.ps1 -Target linux-arm64   # arm64: Pi 3, 4, 5, Zero 2 W
.\scripts\package.ps1 -Target linux-armv7   # Pi 2
.\scripts\package.ps1 -Target linux-amd64   # any x86-64 Linux
.\scripts\package.ps1 -Target all           # arm64, armv7, amd64, plus a Windows zip
```

Or, once a release has been published, grab a prebuilt archive from the
[releases page](https://github.com/CrazyOldWizard/Spoolodex/releases), which
also includes macOS builds.

First run only, install the toolchain:

```powershell
winget install BrechtSanders.WinLibs.POSIX.UCRT
rustup target add aarch64-unknown-linux-musl
cargo install cargo-zigbuild
```

You get `dist\spoolodex-<version>-aarch64-unknown-linux-musl.tar.gz` (~3.3 MB),
containing the static binary, the systemd unit, the installer, and this guide.

### 2. Copy it over

```bash
scp dist/spoolodex-0.1.0-aarch64-unknown-linux-musl.tar.gz pi@$PI:/tmp/
ssh pi@$PI
tar -xzf /tmp/spoolodex-0.1.0-aarch64-unknown-linux-musl.tar.gz -C /tmp
```

### 3. Install

```bash
cd /tmp/spoolodex-0.1.0-aarch64-unknown-linux-musl
sudo bash ./install.sh
```

Use `bash` explicitly: a tarball built on Windows records mode 0644, so the
script arrives without its executable bit and `sudo ./install.sh` reports
"command not found".

That creates a `spoolodex` system user, installs the binary to
`/usr/local/bin/spoolodex`, puts data in `/srv/spoolodex/data`, and enables the
service.

### 4. Check it

```bash
systemctl status spoolodex
curl -s localhost:8080/healthz      # {"status":"ok"}
journalctl -u spoolodex -f          # live logs
```

Then open `http://$PI:8080/` from any device on your network.

---

## Path B — Docker

If the Pi does not have Docker yet:

```bash
curl -fsSL https://get.docker.com | sh
sudo usermod -aG docker $USER    # log out and back in
```

Then either pull the published image (available once a version has been
tagged):

```bash
mkdir -p ~/spoolodex && cd ~/spoolodex
curl -O https://raw.githubusercontent.com/CrazyOldWizard/Spoolodex/main/docker-compose.yml
docker compose up -d
```

The image is published to GitHub Container Registry (GHCR), not Docker Hub.
See [RELEASING.md](./RELEASING.md) for how tagged releases publish it and how to
make the package public.

…or build it on the Pi (slow — this compiles Rust on the Pi, expect 30+ minutes):

```bash
git clone https://github.com/CrazyOldWizard/Spoolodex.git
cd Spoolodex
docker compose up -d --build
```

Data lives in `./data` next to the compose file.

```bash
docker compose logs -f
docker compose exec spoolodex wget -qO- localhost:8080/healthz
```

---

## Configuration

Everything is environment variables or `$DATA_DIR/config.toml`. Environment
wins. **Secrets are environment-only** — `OPENAI_API_KEY` is deliberately
unreadable from `config.toml`.

| Variable | Default | Meaning |
|---|---|---|
| `DATA_DIR` | `/srv/spoolodex/data` (service) | Database, photos, `config.toml` |
| `PORT` | `8080` | Listen port |
| `RUST_LOG` | `info` | Log verbosity |
| `BARCODE_LOOKUP` | `on` | `off` stops all outbound lookups |
| `TLS_CERT` / `TLS_KEY` | — | PEM files; both required to enable HTTPS |
| `VISION_PROVIDER` | `none` | `openai` to enable photo recognition |
| `OPENAI_API_KEY` | — | Required by `VISION_PROVIDER=openai` |
| `VISION_MODEL` | `gpt-4o-mini` | Any image-capable chat model |

With the systemd unit, edit `/etc/systemd/system/spoolodex.service` and
`systemctl daemon-reload && systemctl restart spoolodex`. With Docker, edit the
compose file's `environment:` block and `docker compose up -d`.

---

## HTTPS, if you want the phone camera or NFC

Browsers refuse `getUserMedia` and `NDEFReader` on plain HTTP over a LAN
address, so the camera button disables itself and the scan page explains why.
`localhost` is exempt, which is why it works on your desktop.

### Option 1 — Tailscale (reliable, real certificate)

```bash
curl -fsSL https://tailscale.com/install.sh | sh
sudo tailscale up
sudo tailscale serve --bg 8080
```

Install Tailscale on your phone too, then use the `https://<machine>.<tailnet>.ts.net`
address it prints. The certificate is genuinely trusted, so the camera and NFC
just work, and you can reach the Pi from anywhere on your tailnet.

### Option 2 — self-signed certificate (LAN only)

```bash
sudo openssl req -x509 -newkey rsa:2048 -nodes -days 825 \
  -keyout /srv/spoolodex/key.pem -out /srv/spoolodex/cert.pem \
  -subj "/CN=spoolodex.local" \
  -addext "subjectAltName=IP:192.168.1.50,DNS:spoolodex.local"
sudo chown spoolodex:spoolodex /srv/spoolodex/*.pem
sudo chmod 600 /srv/spoolodex/key.pem
```

Use your actual LAN address in `subjectAltName`, then uncomment `TLS_CERT` and
`TLS_KEY` in the unit file and restart.

**Clicking through the browser warning is not enough** — a page with an
untrusted certificate is not a secure context, so the camera stays blocked. To
make it work you must install `cert.pem` on the phone as a trusted CA:

- **Android**: Settings → Security → Encryption & credentials → Install a
  certificate → CA certificate → *Install anyway* → pick `cert.pem`.
- **iOS**: AirDrop or email `cert.pem`, then Settings → General → VPN & Device
  Management → install the profile, and finally Settings → General → About →
  Certificate Trust Settings → enable full trust.

---

## Backups

Everything lives in one directory. Stop the service, copy it, start it again:

```bash
sudo systemctl stop spoolodex
sudo tar -czf ~/spoolodex-$(date +%F).tar.gz -C /srv spoolodex
sudo systemctl start spoolodex
```

Using SQLite's WAL mode, stopping first guarantees a consistent copy. A cron
job doing the above nightly is plenty for a hobby setup.

---

## Updating

**Path A:** copy a new tarball over and run `sudo bash ./install.sh` again — it
replaces the binary and restarts. Your data is untouched.

**Path B:** `docker compose pull && docker compose up -d`.

Migrations run automatically at startup.

---

## Troubleshooting

| Symptom | Cause |
|---|---|
| `http://$PI:8080` refused | `systemctl status spoolodex`; check `journalctl -u spoolodex`. If using `ufw`, `sudo ufw allow 8080/tcp` |
| Camera button greyed out | Not a secure context — see HTTPS above |
| "Web NFC needs a secure context" | Same; also Web NFC is Android Chrome only |
| Barcode lookup returns nothing | Expected for filament: spools rarely carry retail UPCs. It is a bonus path |
| `VISION_PROVIDER=openai needs OPENAI_API_KEY` at startup | Set the key, or set `VISION_PROVIDER=none` |
| Photos not appearing | Check `DATA_DIR/images` is writable by the `spoolodex` user |
| Service restarts in a loop | Usually a bad `TLS_CERT`/`TLS_KEY` path — the logs say which |

---

## About your barcode scanner

A 1D laser scanner (such as the Tera 4100) emulates a USB keyboard: it types
the code and presses Enter. Use it on `/scan`, or in the add-spool form's
sticker-code field to adopt a pre-printed label as the spool's code.

It reads Code 128, Code 39, EAN-13 and UPC-A — **not** QR codes. Use
`/labels?kind=spool` to print Code 128 sheets it can read.

### Reading the scanner on the server

A keyboard-wedge scanner types into whichever window has focus **on the machine
it is plugged into**, so a scanner on the Pi does nothing if you are watching
Spoolodex from a laptop or phone. Let the server read it instead:

Install with the scanner drop-in once (or again after upgrading):

```bash
sudo ENABLE_SCANNER=1 bash ./install.sh
```

There is no device name or USB ID to configure. The installer opens
`/dev/input` and enables automatic discovery. The server watches every USB HID
keyboard in `/dev/input/by-id`, so a wired scanner, its wireless dongle, or both
are picked up without changing settings. New devices are found while the
service is running. A dongle can enumerate under a completely different name
from the wired connection, even when both report the same USB vendor and product
ID; automatic discovery does not depend on either.

Automatic mode accepts fast, Enter-terminated bursts of at least three
characters, just like scanning into a browser. Keyboard typing at human speed is
ignored, so another USB keyboard on the Pi does not submit searches or other
input as scans. Scans appear on every open `/scan` page within about a second.
If you run a browser on the Pi itself, the scanner still types into it as well;
both paths land on the same API.

To check discovery, look for these lines:

```bash
sudo journalctl -u spoolodex -n 30 --no-pager | grep -i scanner
```

After installation there should be `scanner auto-discovery watching`, followed
by `added keyboard device` and `opened keyboard device` when a scanner is
attached. Unplugging and reconnecting one logs that it closed and then reopened.

An old `scanner_device` line in `/srv/spoolodex/data/config.toml` takes priority
and limits the bridge to that one device. Remove it and restart the service if
you want automatic discovery. To pin a particular scanner deliberately, set
`scanner_device` to its full `/dev/input/by-id` path or a unique fragment of
that name; `SCANNER_DEVICE` in the environment does the same.

## Printing labels

`/labels?kind=spool` and `/labels?kind=bin` produce a 30-up Letter sheet laid out
for standard address-label stock (2.625" × 1", 3 across by 10 down). Print at
**100% / actual size** — "fit to page" shifts every label off its die cut — and
turn off browser headers and footers.

Add `&start=1&count=30` to print a blank numbered range before the spools exist,
so a sheet can be applied as spools are created.

The print picker can switch the 30-up sheet from barcodes to QR codes, or choose
**large cards on plain paper** instead of buying sticker stock. That layout fits
six 3in squares on a Letter or A4 page, shows each record's name and code, and
draws dashed cut guides. Large cards default to QR; select the barcode format if
a USB laser scanner needs to read them. Print at **100% / actual size**, cut
along the guides, and tape or laminate the cards.
