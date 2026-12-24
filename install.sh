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
# --- hook auto-start .sandbox/start.sh ---
# Blok hook WAJIB di paling atas start.sh (sesudah shebang): isi bawaan
# sandbox bisa exec/wait (sshd) sehingga blok di ekor tidak pernah
# tercapai — penyebab panel tidak auto-start sesudah sandbox Start.
# Startup Altare "./.sandbox/start.sh" relatif: tulis ke semua kandidat
# home (/root, /home/container, $HOME). Watchdog jalan via setsid
# (sesi sendiri) supaya tidak ikut mati saat start.sh selesai.
write_autostart_script() {
  cat > "$DIR/panel-data/autostart.sh" <<EOF
#!/bin/sh
# Hozin Panel auto-start watchdog — ditulis otomatis, jangan edit manual.
export PATH="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:\$PATH"
HP_HOME='$DIR/panel-data'
HP_EXE='$DIR/hozin-panel'
HP_LOG='$DIR/panel.log'
mkdir -p "\$HP_HOME" 2>/dev/null
exec 9>"\$HP_HOME/watchdog.lock"
if command -v flock >/dev/null 2>&1; then flock -n 9 || exit 0; fi
echo "[autostart] \$(date '+%F %T' 2>/dev/null) watchdog jalan (pid \$\$)" >> "\$HP_HOME/autostart.log" 2>/dev/null
hp_alive() {
  pgrep -x hozin-panel >/dev/null 2>&1 && return 0
  _port=\$(sed -n 's/^port=//p' "\$HP_HOME/panel.conf" 2>/dev/null | head -1)
  [ -n "\$_port" ] && command -v curl >/dev/null 2>&1 && curl -fsS -m 2 "http://127.0.0.1:\$_port/api/version" >/dev/null 2>&1
}
while :; do
  if [ -f "\$HP_HOME/update-in-progress" ]; then
    _now=\$(date +%s); _mt=\$(stat -c %Y "\$HP_HOME/update-in-progress" 2>/dev/null || echo 0)
    if [ \$((_now-_mt)) -lt 180 ]; then sleep 1; continue; fi
  fi
  if [ -x "\$HP_EXE" ] && ! hp_alive; then
    echo "[autostart] \$(date '+%F %T' 2>/dev/null) panel mati, dihidupkan" >> "\$HP_HOME/autostart.log" 2>/dev/null
    ( exec 8>"\$HP_HOME/panel-start.lock"; flock -n 8 || exit 0; hp_alive || PANEL_HOME="\$HP_HOME" nohup "\$HP_EXE" >> "\$HP_LOG" 2>&1 8>&- 9>&- & sleep 1 )
  fi
  sleep 2
done
EOF
  chmod +x "$DIR/panel-data/autostart.sh"
}
install_hook_one() {
  SANDBOX_DIR="$1"
  mkdir -p "$SANDBOX_DIR" 2>/dev/null || return 0
  HOOK_FILE="$SANDBOX_DIR/start.sh"
  HOOK_TMP="$(mktemp)"
  KEPT_TMP="$(mktemp)"
  if [ -f "$HOOK_FILE" ]; then
    awk '/^# >>> hozin-panel autostart >>>$/{skip=1} !skip{print} /^# <<< hozin-panel autostart <<<$/{skip=0}' \
      "$HOOK_FILE" > "$KEPT_TMP"
  fi
  # shebang dulu, lalu blok hook, baru isi lama (tanpa shebang lamanya)
  if head -1 "$KEPT_TMP" 2>/dev/null | grep -q '^#!'; then
    head -1 "$KEPT_TMP" > "$HOOK_TMP"
    tail -n +2 "$KEPT_TMP" > "$KEPT_TMP.2" && mv "$KEPT_TMP.2" "$KEPT_TMP"
  else
    printf '#!/bin/sh\n' > "$HOOK_TMP"
  fi
  cat >> "$HOOK_TMP" <<EOF
# >>> hozin-panel autostart >>>
# Ditulis Hozin Panel: auto-start panel sesudah sandbox Start/restart.
# Blok ini SENGAJA di paling atas: isi start.sh lain bisa exec/wait
# sehingga blok di ekor tidak pernah jalan. Jangan edit manual.
if [ -x '$DIR/hozin-panel' ]; then
  mkdir -p '$DIR/panel-data' 2>/dev/null
  echo "[autostart] \$(date '+%F %T' 2>/dev/null) start.sh jalan, watchdog dimulai" >> '$DIR/panel-data/autostart.log' 2>/dev/null
  if command -v setsid >/dev/null 2>&1; then
    setsid sh '$DIR/panel-data/autostart.sh' >/dev/null 2>&1 </dev/null &
  else
    nohup sh '$DIR/panel-data/autostart.sh' >/dev/null 2>&1 </dev/null &
  fi
fi
# <<< hozin-panel autostart <<<
EOF
  cat "$KEPT_TMP" >> "$HOOK_TMP"
  rm -f "$KEPT_TMP"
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
install_hook() {
  write_autostart_script
  if [ -n "$PANEL_SANDBOX_DIR" ]; then
    install_hook_one "$PANEL_SANDBOX_DIR"
  else
    install_hook_one "${HOME:-/root}/.sandbox"
    [ -d /root ] && install_hook_one /root/.sandbox
    [ -d /home/container ] && install_hook_one /home/container/.sandbox
  fi
}
install_hook
# jalankan watchdog sekarang juga (bukan hanya saat restart)
setsid sh "$DIR/panel-data/autostart.sh" >/dev/null 2>&1 </dev/null &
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
