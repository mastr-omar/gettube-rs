#!/usr/bin/env bash
set -e

APP_NAME="gettube-rs"
BIN_DIR="$HOME/.local/bin"
ICON_DIR="$HOME/.local/share/icons/hicolor/256x256/apps"
APP_DIR="$HOME/.local/share/applications"

echo "Building gettube (release)..."
cargo build --release

mkdir -p "$BIN_DIR" "$ICON_DIR" "$APP_DIR"

# Install binary
install -m 755 target/release/gettube-rs "$BIN_DIR/$APP_NAME"

# Extract embedded 256x256 PNG from icon.ico (starts at byte 23)
if [ -f "icon.ico" ]; then
    tail -c +23 icon.ico > "$ICON_DIR/$APP_NAME.png"
fi

# Create .desktop entry for the applications menu
cat << DESKTOP > "$APP_DIR/$APP_NAME.desktop"
[Desktop Entry]
Name=GetTube RS
Comment=Fast YouTube Video, Playlist & Channel Downloader
Exec=$BIN_DIR/$APP_NAME
Icon=$APP_NAME
Terminal=false
Type=Application
Categories=AudioVideo;Network;Utility;
StartupNotify=true
DESKTOP

# Refresh desktop & icon caches if tools are available
command -v update-desktop-database >/dev/null && update-desktop-database "$APP_DIR" 2>/dev/null || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true

echo "Done! GetTube is now installed and available in your Applications menu."
