#!/bin/sh
# Hozin Panel — install satu perintah untuk sandbox Ubuntu (root, tanpa systemd/Docker).
# Pakai: curl -fsSL https://raw.githubusercontent.com/hozin-king/hozin-panel/main/install.sh | sh
# Opsi: PANEL_PASSWORD=rahasia PANEL_PORT=7681 sh install.sh
set -e
REPO="${PANEL_REPO:-hozin-king/hozin-panel}"
PORT="${PANEL_PORT:-7681}"
DIR="${PANEL_DIR:-/root/hozin-panel}"
mkdir -p "$DIR/panel-data"
echo "== Hozin Panel: unduh binary =="
if [ -n "$PANEL_BINARY_URL" ]; then
  URL="$PANEL_BINARY_URL"
else
  URL="https://github.com/$REPO/releases/latest/download/hozin-panel-linux-x86_64"
fi
curl -fsSL -o "$DIR/hozin-panel" "$URL"
chmod +x "$DIR/hozin-panel"
# curl & tar dipakai backup Telegram; pasang kalau belum ada
command -v curl >/dev/null 2>&1 || { apt-get update && apt-get install -y curl; }
command -v tar  >/dev/null 2>&1 || { apt-get update && apt-get install -y tar; }
# hentikan ttyd lama & panel lama supaya port bebas (tunnel yang sudah ada tetap menunjuk port ini)
pkill -x ttyd 2>/dev/null || true
pkill -x hozin-panel 2>/dev/null || true
sleep 1
if [ -z "$PANEL_PASSWORD" ] && [ ! -f "$DIR/panel-data/password.hash" ]; then
  PANEL_PASSWORD="$(head -c 9 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  echo "=================================================="
  echo "Password panel kamu: $PANEL_PASSWORD"
  echo "Simpan baik-baik, hanya ditampilkan sekali ini."
  echo "=================================================="
fi
echo "== Jalankan panel di port $PORT =="
cd "$DIR"
PANEL_HOME="$DIR/panel-data" PANEL_PORT="$PORT" PANEL_PASSWORD="$PANEL_PASSWORD" \
  nohup ./hozin-panel > "$DIR/panel.log" 2>&1 &
sleep 2
if curl -s -o /dev/null "http://127.0.0.1:$PORT/"; then
  echo "Panel jalan di port $PORT."
  echo "Buka lewat alamat tunnel kamu yang sudah ada (port $PORT), lalu login."
  echo "Log: $DIR/panel.log"
else
  echo "Panel belum merespons, cek log: $DIR/panel.log"
  tail -20 "$DIR/panel.log" || true
  exit 1
fi
