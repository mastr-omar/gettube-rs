#!/usr/bin/env bash
set -euo pipefail

APP_NAME="gettube-rs"

rm -fv "$HOME/.local/bin/$APP_NAME"
rm -fv "$HOME/.local/share/icons/hicolor/256x256/apps/$APP_NAME.png"
rm -fv "$HOME/.local/share/applications/$APP_NAME.desktop"

if [ "${1:-}" = "--purge" ]; then
    CFG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/$APP_NAME"
    rm -rfv "$CFG_DIR"
fi

command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
command -v kbuildsycoca6 >/dev/null 2>&1 && kbuildsycoca6 2>/dev/null || true

echo "GetTube RS has been uninstalled."
if [ "${1:-}" != "--purge" ]; then
    echo "Tip: pass --purge to also remove saved settings (${XDG_CONFIG_HOME:-$HOME/.config}/$APP_NAME)."
fi
