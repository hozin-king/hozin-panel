#!/bin/sh
# Hozin Panel — update manual satu baris (patch / perbaikan bug / keamanan).
#   curl -fsSL https://raw.githubusercontent.com/hozin-king/hozin-panel/main/update.sh | sh
#
# Mengunduh binary terbaru dari GitHub Releases, memverifikasi checksum SHA-256,
# membackup binary lama, restart panel, dan rollback otomatis bila gagal jalan.
# Password, situs, dan pengaturan TIDAK berubah.
# Cara lain: tombol "Update sekarang" di panel menu Sistem.
set -e
DIR="${PANEL_DIR:-/root/hozin-panel}"
if [ -x "$DIR/hozin-panel" ]; then
  echo "Versi sekarang: $("$DIR/hozin-panel" --version 2>/dev/null || echo '?')"
  PANEL_HOME="$DIR/panel-data" PANEL_PORT="${PANEL_PORT:-7681}" "$DIR/hozin-panel" --update
else
  echo "Panel belum terpasang di $DIR, menjalankan install..."
  curl -fsSL "https://raw.githubusercontent.com/${PANEL_REPO:-hozin-king/hozin-panel}/main/install.sh" | sh
fi
