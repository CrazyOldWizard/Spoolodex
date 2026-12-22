#!/bin/sh
# Install Spoolodex from this directory on a Debian / Raspberry Pi OS system.
#
#   sudo bash ./install.sh
#
# Run it with `bash` rather than `./install.sh`: a tarball produced on Windows
# records mode 0644, so the script arrives without its executable bit.
#
# Expects `spoolodex` and `spoolodex.service` to sit next to this script.
set -eu

BIN=/usr/local/bin/spoolodex
DATA_ROOT=/srv/spoolodex
UNIT=/etc/systemd/system/spoolodex.service

if [ "$(id -u)" -ne 0 ]; then
    echo "Run this with sudo: sudo bash ./install.sh" >&2
    exit 1
fi

if [ ! -f ./spoolodex ]; then
    echo "No 'spoolodex' binary beside this script." >&2
    exit 1
fi

# Service account: no login, no home, no shell.
if ! id -u spoolodex >/dev/null 2>&1; then
    useradd --system --no-create-home --shell /usr/sbin/nologin spoolodex
fi

install -d -o spoolodex -g spoolodex "$DATA_ROOT/data"
install -m 0755 ./spoolodex "$BIN"
install -m 0644 ./spoolodex.service "$UNIT"

# The scanner bridge needs /dev/input, which the hardened unit hides. Install the
# drop-in only when asked, so the sandbox stays tight by default. An existing
# drop-in is never removed: a plain reinstall must not silently disable a
# scanner someone deliberately configured.
DROPIN_DIR=/etc/systemd/system/spoolodex.service.d
if [ "${ENABLE_SCANNER:-0}" = "1" ]; then
    install -d "$DROPIN_DIR"
    install -m 0644 ./scanner.conf "$DROPIN_DIR/scanner.conf"
    echo "Scanner bridge drop-in installed (automatic scanner discovery enabled)."
fi

systemctl daemon-reload
systemctl enable spoolodex
systemctl restart spoolodex

sleep 2
if ! systemctl is-active --quiet spoolodex; then
    echo "Spoolodex failed to start. Recent log:" >&2
    journalctl -u spoolodex --no-pager --lines=20 >&2
    exit 1
fi

IP=$(hostname -I 2>/dev/null | awk '{print $1}')

echo
echo "Spoolodex is installed and running."
echo "  Open:    http://${IP:-localhost}:8080/"
echo "  Data:    $DATA_ROOT/data  (back this up)"
echo "  Logs:    journalctl -u spoolodex -f"
echo
echo "The phone camera and Web NFC need HTTPS. See docs/INSTALL-PI.md."
