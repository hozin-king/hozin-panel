# Hozin Panel

Panel server super ringan ala Pterodactyl dalam **satu binary Rust** (±600 KB),
tanpa dependensi, tanpa database eksternal. Dibuat untuk sandbox/container
Ubuntu (root, tanpa systemd, tanpa Docker) seperti Altare Always Free,
tapi jalan di Linux x86_64 mana pun.

UI bahasa Indonesia.

## Fitur

- **Login aman** — password di-hash SHA-256 100.000 iterasi + salt,
  session cookie HttpOnly + SameSite=Strict (+ Secure di HTTPS),
  rate-limit: 5× gagal login → IP dikunci 5 menit.
- **File manager** — list, baca, edit, simpan, unggah, unduh, hapus,
  buat folder, ganti nama. File rahasia panel tidak bisa diakses dari sini.
- **Terminal web** — jalankan perintah, lihat output (maks 60 detik,
  proses lama pakai menu Aplikasi).
- **Pasang aplikasi sekali klik** — Python, Node.js, PHP + PHP-FPM, Nginx,
  FFmpeg, Git, MariaDB, PostgreSQL, Redis. Log pemasangan tampil langsung.
- **Hosting web** — situs statis, situs **PHP** (php built-in server per
  situs, di-proxy panel), atau reverse proxy ke app lokal (port berapa pun).
  Situs dibuka lewat `/s/nama-situs/` atau langsung di domain yang diarahkan
  ke server ini.
- **Manajer proses** — start/stop/restart aplikasi (bot, server game, dll)
  lengkap dengan log.
- **Status & peringatan** — CPU/RAM/disk, log kejadian panel, peringatan
  RAM/disk penuh, gagal login berulang, backup gagal.
- **Auto backup ke Telegram** — atur bot token + chat ID di panel, jadwal
  tiap N jam, arsip folder situs + config dikirim ke Telegram.
  Ada tombol tes kirim dan backup sekarang.
- Header keamanan (CSP, nosniff, frame, referrer), path traversal ditolak.
- **API agen untuk Stella** — token khusus (disimpan hash, tampil sekali,
  bisa dicabut) + saklar izin di panel: mati total / baca saja / boleh ubah.
  Endpoint terbatas: status, log, file di folder panel, perintah dari daftar
  izin, start/stop aplikasi, backup sekarang. Semua aksi agen tercatat di log.
  Default mati sampai pemilik mengaktifkan dan membuat token.

## Pasang (satu perintah)

Di server/sandbox kamu (sebagai root):

```sh
curl -fsSL https://raw.githubusercontent.com/hozin-king/hozin-panel/main/install.sh | sh
```

Script mengunduh binary dari GitHub Releases, membuat password awal
(ditampilkan sekali), menghentikan ttyd lama, dan menjalankan panel di
port **7681** — jadi tunnel yang sudah menunjuk port itu langsung bisa
dipakai membuka panel.

Opsi:

```sh
PANEL_PASSWORD=passwordku PANEL_PORT=7681 sh install.sh
```

## Jalankan manual

```sh
PANEL_HOME=/root/panel-data PANEL_PORT=7681 PANEL_PASSWORD=rahasia ./hozin-panel
```

Tanpa `PANEL_PASSWORD` dan belum ada password tersimpan, panel membuat
password acak dan mencetaknya sekali di log.

## Build dari source

```sh
cargo build --release
```

Tidak ada dependensi crate sama sekali — hanya standard library Rust.

## Batas jujur

- Terminal bukan PTY interaktif: perintah sekali jalan, program interaktif
  (vim, top, prompt) tidak cocok. Pakai SSH untuk itu.
- Proses aplikasi & situs PHP tidak auto-start setelah server/panel restart;
  start lagi dari panel. (Backup Telegram terjadwal jalan selama panel jalan.)
- Satu port publik: semua situs berbagi port panel lewat `/s/nama/` atau
  Host/domain. HTTPS diserahkan ke tunnel/reverse proxy di depannya.
- Backup Telegram memakai `curl` + `tar` di server (dipasang install.sh).
- Panel berjalan sebagai root dan memang memberi akses penuh ke server —
  jaga passwordnya, jangan bagikan alamat panel ke orang lain.

## Lisensi

MIT — lihat [LICENSE](LICENSE).
