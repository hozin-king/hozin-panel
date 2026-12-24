#!/bin/sh
# Hozin Panel — install / update satu perintah untuk sandbox Ubuntu (root, tanpa systemd/Docker).
#
# Install biasa (password dibuat acak, ditampilkan sekali):
#   curl -fsSL https://raw.githubusercontent.com/hozin-king/hozin-panel/main/install.sh | sh
#
# Install dengan password pilihan sendiri:
#   curl -fsSL https://raw.githubusercontent.com/hozin-king/hozin-panel/main/install.sh | PANEL_PASSWORD='passwordku' sh
#
# Catatan password:
# - PANEL_PASSWORD hanya dipakai saat pertama kali install (belum ada password).
# - Install ulang / update TIDAK menimpa password lama, walau PANEL_PASSWORD diisi.
# - Paksa ganti password: tambahkan PANEL_PASSWORD_FORCE=1
#     curl -fsSL .../install.sh | PANEL_PASSWORD='passwordbaru' PANEL_PASSWORD_FORCE=1 sh
#
# Opsi lain: PANEL_PORT=7681  PANEL_DIR=/root/hozin-panel
#   PANEL_DISK_QUOTA_GB=15  (kuota disk container, supaya statistik disk
#   menampilkan kuota kamu, bukan disk host node; terpakai dihitung dari /root)
#
# Auto-start: install memasang hook di .sandbox/start.sh (startup Altare)
# secara idempotent - perintah lain di berkas itu dipertahankan, berkas
# lama dicadangkan ke start.sh.bak. Port & kuota disimpan di
# panel-data/panel.conf (mode 600), jadi restart/update tidak perlu env.
set -e
REPO="${PANEL_REPO:-hozin-king/hozin-panel}"
DIR="${PANEL_DIR:-/root/hozin-panel}"
CONF="$DIR/panel-data/panel.conf"
conf_get() { [ -f "$CONF" ] && sed -n "s/^$1=//p" "$CONF" | head -1 || true; }
mkdir -p "$DIR/panel-data"
PORT="${PANEL_PORT:-$(conf_get port)}"
PORT="${PORT:-7681}"
PANEL_DISK_QUOTA_GB="${PANEL_DISK_QUOTA_GB:-$(conf_get disk_quota_gb)}"
PANEL_DISK_PATH="${PANEL_DISK_PATH:-$(conf_get disk_path)}"
AUTO_UPDATE="$(conf_get auto_update)"; AUTO_UPDATE="${AUTO_UPDATE:-1}"
# simpan konfigurasi (mode 600)
( umask 077; printf 'port=%s\ndisk_quota_gb=%s\ndisk_path=%s\nauto_update=%s\n' \
    "$PORT" "$PANEL_DISK_QUOTA_GB" "$PANEL_DISK_PATH" "$AUTO_UPDATE" > "$CONF" )
chmod 600 "$CONF" 2>/dev/null || true
echo "== Hozin Panel: unduh binary terbaru =="
if [ -n "$PANEL_BINARY_URL" ]; then
  URL="$PANEL_BINARY_URL"
else
  URL="https://github.com/$REPO/releases/latest/download/hozin-panel-linux-x86_64"
fi
curl -fsSL -o "$DIR/hozin-panel.new" "$URL"
# verifikasi checksum SHA-256 dari aset rilis (kalau tersedia)
if curl -fsSL -o "$DIR/hozin-panel.sha256" "$URL.sha256" 2>/dev/null; then
  EXPECTED="$(awk '{print $1}' "$DIR/hozin-panel.sha256")"
  ACTUAL="$(sha256sum "$DIR/hozin-panel.new" | awk '{print $1}')"
  if [ "$EXPECTED" != "$ACTUAL" ]; then
    echo "Checksum tidak cocok! Binary dibuang, panel lama tidak diubah."
    rm -f "$DIR/hozin-panel.new" "$DIR/hozin-panel.sha256"
    exit 1
  fi
  echo "Checksum SHA-256 cocok."
else
  echo "Peringatan: aset checksum tidak ditemukan, lanjut tanpa verifikasi."
fi
chmod +x "$DIR/hozin-panel.new"
NEW_VER="$("$DIR/hozin-panel.new" --version 2>/dev/null | sed 's/^hozin-panel v//')"
echo "Versi binary baru: v${NEW_VER:-?}"
# curl & tar dipakai backup Telegram; pasang kalau belum ada
command -v curl >/dev/null 2>&1 || { apt-get update && apt-get install -y curl; }
command -v tar  >/dev/null 2>&1 || { apt-get update && apt-get install -y tar; }
# backup binary lama untuk rollback
[ -f "$DIR/hozin-panel" ] && cp -f "$DIR/hozin-panel" "$DIR/hozin-panel.bak"
# hentikan ttyd lama & panel lama supaya port bebas (tunnel yang sudah ada tetap menunjuk port ini)
pkill -x ttyd 2>/dev/null || true
# Tahan watchdog selama ganti binary: dulu watchdog menghidupkan binary
# LAMA dalam jeda pkill->mv, health-check lolos oleh proses lama, dan
# versi tidak naik (update harus 2x).
touch "$DIR/panel-data/update-in-progress"
pkill -x hozin-panel 2>/dev/null || true
i=0
while pgrep -x hozin-panel >/dev/null 2>&1 && [ $i -lt 6 ]; do
  sleep 1; i=$((i+1))
  if [ $i -eq 3 ]; then pkill -9 -x hozin-panel 2>/dev/null || true; fi
done
mv -f "$DIR/hozin-panel.new" "$DIR/hozin-panel"
# --- password ---
if [ -f "$DIR/panel-data/password.hash" ] && [ "$PANEL_PASSWORD_FORCE" != "1" ]; then
  echo "Password lama dipertahankan (install ulang tidak menimpanya)."
  PANEL_PASSWORD=""
elif [ -n "$PANEL_PASSWORD" ]; then
  echo "Memakai password pilihan kamu."
else
  PANEL_PASSWORD="$(head -c 9 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  echo "=================================================="
  echo "Password panel kamu: $PANEL_PASSWORD"
  echo "Simpan baik-baik, hanya ditampilkan sekali ini."
  echo "Mau password sendiri? Ulangi dengan:"
  echo "  curl -fsSL https://raw.githubusercontent.com/$REPO/main/install.sh | PANEL_PASSWORD='passwordku' PANEL_PASSWORD_FORCE=1 sh"
  echo "=================================================="
fi
start_panel() {
  cd "$DIR"
  PANEL_HOME="$DIR/panel-data" PANEL_PORT="$PORT" \
  PANEL_DISK_QUOTA_GB="$PANEL_DISK_QUOTA_GB" PANEL_DISK_PATH="$PANEL_DISK_PATH" \
  PANEL_PASSWORD="$PANEL_PASSWORD" PANEL_PASSWORD_FORCE="$PANEL_PASSWORD_FORCE" \
    nohup ./hozin-panel >> "$DIR/panel.log" 2>&1 &
}
# --- hook auto-start .sandbox/start.sh (idempotent, perintah lain utuh) ---
install_hook() {
  SANDBOX_DIR="${PANEL_SANDBOX_DIR:-${HOME:-/root}/.sandbox}"
  mkdir -p "$SANDBOX_DIR"
  HOOK_FILE="$SANDBOX_DIR/start.sh"
  HOOK_TMP="$(mktemp)"
  if [ -f "$HOOK_FILE" ]; then
    awk '/^# >>> hozin-panel autostart >>>$/{skip=1} !skip{print} /^# <<< hozin-panel autostart <<<$/{skip=0}' \
      "$HOOK_FILE" > "$HOOK_TMP"
  fi
  # buang baris kosong di ekor, pastikan shebang
  awk 'NF{last=NR} {line[NR]=$0} END{for(i=1;i<=last;i++)print line[i]}' "$HOOK_TMP" > "$HOOK_TMP.2"
  mv "$HOOK_TMP.2" "$HOOK_TMP"
  if [ ! -s "$HOOK_TMP" ]; then
    printf '#!/bin/sh\n# Startup sandbox. Perintahmu sendiri boleh ditambah di berkas ini;\n# blok hozin-panel di bawah diperbarui otomatis oleh panel.\n' > "$HOOK_TMP"
  elif ! head -1 "$HOOK_TMP" | grep -q '^#!'; then
    { printf '#!/bin/sh\n'; cat "$HOOK_TMP"; } > "$HOOK_TMP.2" && mv "$HOOK_TMP.2" "$HOOK_TMP"
  fi
  cat >> "$HOOK_TMP" <<EOF
# >>> hozin-panel autostart >>>
# Ditulis Hozin Panel: watchdog menjaga panel tetap hidup (Altare: ./.sandbox/start.sh).
# Port & kuota dibaca panel dari panel.conf. Blok ini diperbarui otomatis, jangan edit manual.
if [ -x '$DIR/hozin-panel' ]; then
  ( exec 9>'$DIR/panel-data/watchdog.lock'; if command -v flock >/dev/null 2>&1; then flock -n 9 || exit 0; fi
    while :; do
      if [ -f '$DIR/panel-data/update-in-progress' ]; then
        _now=$(date +%s); _mt=$(stat -c %Y '$DIR/panel-data/update-in-progress' 2>/dev/null || echo 0)
        if [ $((_now-_mt)) -lt 180 ]; then sleep 2; continue; fi
      fi
      if ! pgrep -x hozin-panel >/dev/null 2>&1; then
        PANEL_HOME='$DIR/panel-data' nohup '$DIR/hozin-panel' >> '$DIR/panel.log' 2>&1 9>&- &
      fi
      sleep 5
    done ) >/dev/null 2>&1 &
fi
# <<< hozin-panel autostart <<<
EOF
  if [ -f "$HOOK_FILE" ] && cmp -s "$HOOK_TMP" "$HOOK_FILE"; then
    rm -f "$HOOK_TMP"
    echo "Hook auto-start sudah terpasang ($HOOK_FILE)."
  else
    [ -f "$HOOK_FILE" ] && cp -f "$HOOK_FILE" "$HOOK_FILE.bak" && echo "start.sh lama dicadangkan ke $HOOK_FILE.bak"
    mv "$HOOK_TMP" "$HOOK_FILE"
    chmod +x "$HOOK_FILE"
    echo "Hook auto-start terpasang di $HOOK_FILE (panel jalan sendiri saat sandbox restart)."
  fi
}
install_hook
# jalankan watchdog sekarang juga (bukan hanya saat restart)
sh "${PANEL_SANDBOX_DIR:-${HOME:-/root}/.sandbox}/start.sh" >/dev/null 2>&1 &
echo "== Jalankan panel di port $PORT =="
start_panel
i=0; OK=0; BODY=""
while [ $i -lt 20 ]; do
  sleep 1
  BODY=$(curl -s --max-time 2 "http://127.0.0.1:$PORT/api/version" 2>/dev/null || true)
  case "$BODY" in *"\"version\":\"$NEW_VER\""*) OK=1; break;; esac
  i=$((i+1))
done
if [ "$OK" = 1 ]; then
  rm -f "$DIR/panel-data/update-in-progress"
  echo "Panel v$NEW_VER jalan di port $PORT (terverifikasi /api/version)."
  echo "Panel: /admin di alamat server ini (port $PORT), lalu login. Root / untuk situs utama."
  echo "Log: $DIR/panel.log"
else
  echo "Panel baru v${NEW_VER:-?} GAGAL verifikasi versi dalam 20 detik (respons /api/version: ${BODY:-kosong}), rollback ke binary lama..."
  echo "$(date '+%F %T') PERINGATAN install/update ke v${NEW_VER:-?} gagal verifikasi versi (respons: ${BODY:-kosong}); rollback ke versi lama" >> "$DIR/panel.log"
  pkill -x hozin-panel 2>/dev/null || true
  sleep 1; pkill -9 -x hozin-panel 2>/dev/null || true; sleep 1
  if [ -f "$DIR/hozin-panel.bak" ]; then
    mv -f "$DIR/hozin-panel.bak" "$DIR/hozin-panel"
    chmod +x "$DIR/hozin-panel"
    PANEL_PASSWORD="" start_panel
    sleep 2
    curl -s -o /dev/null "http://127.0.0.1:$PORT/admin" && echo "Rollback berhasil, panel versi lama jalan lagi."
  fi
  rm -f "$DIR/panel-data/update-in-progress"
  echo "Cek log: $DIR/panel.log"
  tail -20 "$DIR/panel.log" || true
  exit 1
fi
