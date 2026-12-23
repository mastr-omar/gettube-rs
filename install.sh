#!/usr/bin/env bash
set -euo pipefail

APP_NAME="gettube-rs"
BIN_DIR="$HOME/.local/bin"
ICON_DIR="$HOME/.local/share/icons/hicolor/256x256/apps"
APP_DIR="$HOME/.local/share/applications"

if ! command -v cargo >/dev/null 2>&1; then
    echo "[Error] Rust/Cargo not found. Install it from https://rustup.rs"
    exit 1
fi

if [ ! -f "icon.rgba" ] && [ -f "icon.ico" ]; then
    echo "[Info] icon.rgba not found; please ensure icon.rgba is present in the repo root."
    exit 1
fi

echo "Building gettube-rs (release)..."
cargo build --release

mkdir -p "$BIN_DIR" "$ICON_DIR" "$APP_DIR"

# Install binary
install -m 755 "target/release/$APP_NAME" "$BIN_DIR/$APP_NAME"

# Extract embedded 256x256 PNG from icon.ico (PNG starts at byte 23)
if [ -f "icon.ico" ]; then
    tail -c +23 icon.ico > "$ICON_DIR/$APP_NAME.png"
fi

# Create .desktop entry for the applications menu
cat << DESKTOP > "$APP_DIR/$APP_NAME.desktop"
[Desktop Entry]
Name=GetTube RS
GenericName=Media Downloader
Comment=Fast YouTube, Music, Playlist, Channel & yt-dlp Downloader (v2.0.0)
Exec=$BIN_DIR/$APP_NAME
Icon=$APP_NAME
Terminal=false
Type=Application
Categories=AudioVideo;Network;Utility;
StartupWMClass=$APP_NAME
StartupNotify=true
DESKTOP

# Refresh desktop, icon & KDE caches if tools are available
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APP_DIR" 2>/dev/null || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
command -v kbuildsycoca6 >/dev/null 2>&1 && kbuildsycoca6 2>/dev/null || true

echo "✔ Installed binary : $BIN_DIR/$APP_NAME"
echo "✔ Installed icon   : $ICON_DIR/$APP_NAME.png"
echo "✔ Installed menu   : $APP_DIR/$APP_NAME.desktop"

# Runtime dependency check
missing=()
command -v yt-dlp >/dev/null 2>&1 || missing+=("yt-dlp")
command -v ffmpeg >/dev/null 2>&1 || missing+=("ffmpeg")

if [ "${#missing[@]}" -gt 0 ]; then
    echo ""
    echo "[!] Missing required runtime tool(s): ${missing[*]}"
    if command -v pacman >/dev/null 2>&1; then
        echo "    Install with: sudo pacman -S ${missing[*]}   (optional: aria2)"
    elif command -v apt >/dev/null 2>&1; then
        echo "    Install with: sudo apt install ${missing[*]}   (optional: aria2)"
    elif command -v dnf >/dev/null 2>&1; then
        echo "    Install with: sudo dnf install ${missing[*]}   (optional: aria2)"
    fi
else
    if command -v aria2c >/dev/null 2>&1; then
        echo "✔ Runtime tools OK (yt-dlp, ffmpeg, aria2c)."
    else
        echo "✔ Required tools OK (yt-dlp, ffmpeg). Optional: install aria2 for multi-connection acceleration."
    fi
fi

echo "Done! GetTube RS is now available in your Applications menu."
