#!/bin/sh
# OPT-IN: builds the strata control page and installs the strata-related systemd
# user units. Does NOT start or enable strata itself — start it when you want it:
#   systemctl --user start strata.service
# Re-runnable.
set -eu
cd "$(dirname "$0")"

command -v cargo >/dev/null 2>&1 || { echo "error: cargo not found — install Rust first (https://rustup.rs)" >&2; exit 1; }
command -v systemctl >/dev/null 2>&1 || { echo "error: systemctl not found — this script needs Linux with a systemd user session" >&2; exit 1; }

cargo build --release -p homelab-admin

mkdir -p ~/.config/systemd/user
ln -sf "$PWD/systemd/strata.service" "$PWD/systemd/homelab-admin.service" ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable homelab-admin.service
systemctl --user restart homelab-admin.service

echo "control page: http://localhost:2027 (or /admin/ behind the login page; password ADMIN_TOKEN)"
echo "strata was NOT started; when you want it: systemctl --user start strata.service"
echo "note: 'loginctl enable-linger $USER' (needs sudo) keeps the user units running when you log out"