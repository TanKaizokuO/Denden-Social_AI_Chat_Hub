#!/usr/bin/env bash
# Build Social Hub and install it for the current user. No root needed.
# Remove it again with: scripts/install.sh --uninstall   (logins and settings stay)
set -euo pipefail
cd "$(dirname "$0")/.."

id=io.github.TanKaizokuO.SocialHub
data="${XDG_DATA_HOME:-$HOME/.local/share}"
bin="$HOME/.local/bin/social-hub"
desktop="$data/applications/$id.desktop"
icon="$data/icons/hicolor/scalable/apps/$id.svg"

refresh() {
  update-desktop-database -q "$data/applications" 2>/dev/null || true
  gtk-update-icon-cache -qtf "$data/icons/hicolor" 2>/dev/null || true
}

if [ "${1:-}" = --uninstall ]; then
  rm -f "$bin" "$desktop" "$icon"
  refresh
  echo "Removed Social Hub. Logins are still in $data/social-hub"
  exit 0
fi

if ! pkg-config --exists webkitgtk-6.0 gtk4; then
  echo "Missing build packages. On Mint, Ubuntu or Debian run:" >&2
  echo "  sudo apt install libwebkitgtk-6.0-dev libgtk-4-dev" >&2
  exit 1
fi

cargo build --release --locked
install -Dm755 target/release/social-hub "$bin"
install -Dm644 "data/$id.svg" "$icon"
mkdir -p "$(dirname "$desktop")"
sed "s|@BIN@|$bin|" "data/$id.desktop.in" > "$desktop"
refresh
echo "Installed. Open \"Social Hub\" from your app launcher."
