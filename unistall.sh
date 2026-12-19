cat << 'EOF' > /home/omar/gettube-rs/uninstall.sh
#!/usr/bin/env bash
set -e

rm -f "$HOME/.local/bin/gettube"
rm -f "$HOME/.local/share/icons/hicolor/256x256/apps/gettube.png"
rm -f "$HOME/.local/share/applications/gettube.desktop"

command -v update-desktop-database >/dev/null && update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
echo "GetTube has been uninstalled."
EOF
chmod +x /home/omar/gettube-rs/uninstall.sh

