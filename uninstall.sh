#!/usr/bin/env bash
set -e

APP_NAME="gettube-rs"

rm -fv "$HOME/.local/bin/$APP_NAME"
rm -fv "$HOME/.local/share/icons/hicolor/256x256/apps/$APP_NAME.png"
rm -fv "$HOME/.local/share/applications/$APP_NAME.desktop"

command -v update-desktop-database >/dev/null && update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
command -v kbuildsycoca6 >/dev/null && kbuildsycoca6 2>/dev/null || true

echo "GetTube RS has been uninstalled."
