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
- **WordPress sekali klik** — dari menu Pasang Aplikasi: PHP + ekstensi,
  MariaDB (datadir di folder panel, tanpa systemd), WordPress resmi terbaru
  (checksum SHA-1 diverifikasi), database + user dengan password acak
  (tampil sekali di panel, tersimpan mode 600), `wp-config.php` dengan salt
  acak (mode 600, tidak bisa diunduh/diedit dari file manager maupun API
  agen, tidak ikut backup Telegram). Terdaftar sebagai situs PHP, bisa
  start/stop/restart (MariaDB + PHP) dari panel, dan jalan di domain sendiri
  maupun `/s/nama-situs/`. Satu WordPress per panel. **Buka hanya lewat
  HTTPS**, lalu selesaikan halaman install WordPress untuk membuat akun
  admin. Setelah panel/server restart, tekan Start lagi di kartu WordPress.
- **Hosting web** — situs statis, situs **PHP** (php built-in server per
  situs, di-proxy panel), atau reverse proxy ke app lokal (port berapa pun).
  Situs dibuka lewat `/s/nama-situs/` atau langsung di domain yang diarahkan
  ke server ini. **Panel login ada di `/admin`**; root `/` menampilkan situs
  utama (tandai di menu Situs Web, WordPress otomatis jadi utama). Belum ada
  situs utama: root menampilkan halaman "Belum ada situs", panel tidak dibuka
  di root. API panel tetap `/api/...` di belakang login/token agen.
- **Manajer proses** — start/stop/restart aplikasi (bot, server game, dll)
  lengkap dengan log.
- **Status & peringatan real-time** — CPU/RAM/disk diperbarui otomatis
  tiap 2 detik tanpa refresh (ada skeleton loading + indikator
  langsung/terputus), log kejadian panel ikut ter-update sendiri,
  peringatan RAM/disk penuh, gagal login berulang, backup gagal.
  Statistik membaca **kuota container** dari cgroup (`memory.max`,
  `memory.current`, `cpu.max`) bila tersedia — bukan angka host node.
  Kalau kuota tidak terbaca, kartu diberi label jujur
  "host node (bukan kuota kamu)". Kuota disk tidak bisa dibaca dari
  cgroup; set `PANEL_DISK_QUOTA_GB=15` saat install supaya kartu Disk
  menampilkan kuota kamu (terpakai dihitung dari folder `/root`,
  bisa diganti `PANEL_DISK_PATH`).
- **Auto backup ke Telegram** — atur bot token + chat ID di panel, jadwal
  tiap N jam, arsip folder situs + config dikirim ke Telegram.
  Ada tombol tes kirim dan backup sekarang.
- **OTP email perangkat baru (opsional)** — atur email tujuan + aktifkan di
  menu Sistem. Login perangkat baru wajib kode 6 digit (10 menit, maks 5
  percobaan); perangkat dikenal lewat cookie acak (hash tersimpan, 90 hari,
  diperpanjang tiap login) dan perangkat yang mengaktifkan langsung dikenal.
  Email dikirim **SMTP langsung dari server** (MX tujuan, port 25, EHLO,
  tanpa relay) — bisa masuk spam/ditolak karena tanpa SPF/DKIM, ada tombol
  email tes dan log peringatan bila gagal. Config `otp.conf` mode 600 dan
  tersembunyi dari file manager/API agen. Jalan darurat lewat SSH/console:
  jalankan binary panel dengan `--reset-otp` untuk mematikan OTP.
  Override pengujian/relay sendiri: `PANEL_SMTP_HOST`, `PANEL_SMTP_PORT`,
  `PANEL_SMTP_FROM`.
- Header keamanan (CSP, nosniff, frame, referrer), path traversal ditolak.
- **Update otomatis** — panel mengecek rilis terbaru di GitHub tiap 6 jam,
  menampilkan pemberitahuan di Beranda + menu **Sistem**, dan tombol
  **Update sekarang**: unduh binary baru, verifikasi checksum SHA-256,
  backup binary lama, restart sendiri, rollback otomatis bila gagal jalan.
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

Script mengunduh binary dari GitHub Releases (checksum SHA-256 diverifikasi),
membuat password awal (ditampilkan sekali), menghentikan ttyd lama, dan
menjalankan panel di port **7681** — jadi tunnel yang sudah menunjuk port
itu langsung bisa dipakai membuka panel.

### Password pilihan sendiri

```sh
curl -fsSL https://raw.githubusercontent.com/hozin-king/hozin-panel/main/install.sh | PANEL_PASSWORD='passwordku' sh
```

- `PANEL_PASSWORD` hanya dipakai saat **pertama kali** install.
- Install ulang / update **tidak menimpa** password lama, walau
  `PANEL_PASSWORD` diisi lagi.
- Paksa ganti password:

  ```sh
  curl -fsSL https://raw.githubusercontent.com/hozin-king/hozin-panel/main/install.sh | PANEL_PASSWORD='passwordbaru' PANEL_PASSWORD_FORCE=1 sh
  ```

Opsi lain: `PANEL_PORT=7681`, `PANEL_DIR=/root/hozin-panel`,
`PANEL_DISK_QUOTA_GB=15` (kuota disk container untuk statistik).

## HTTPS di Altare (wajib sebelum login)

Panel sendiri jalan HTTP di port-nya. **Jangan login lewat alamat HTTP
publik** (mis. `http://us-dal02.altare.global:27981`) — password terkirim
tanpa enkripsi dan bisa disadap di tengah jalan. Pasang HTTPS bawaan
Altare dulu:

1. Di [console.altare.gg](https://console.altare.gg), buka server kamu →
   menu **Network** → tab **Domains**.
2. Tambah nama baru (mis. `panel`), pilih **Port** = port panel kamu
   (port tambahan yang sudah dialokasikan, mis. `...:27981`).
3. Pilih tipe **HTTPS** (bukan A record / SRV), lalu **Add domain**.
4. Buka alamat yang muncul, mis. `https://panel-xxxx.go.tryaltare.ai`,
   dan login di situ. Cookie sesi otomatis jadi `Secure` di HTTPS.

Catatan: port utama sandbox dipakai SSH; panel butuh port tambahan
(Always Free: beli slot port 11,25 bolts di Manage team resources, lalu
Network → New allocation, dan jalankan panel di port itu dengan
`PANEL_PORT=<port>`). Di luar Altare, taruh panel di belakang reverse
proxy/tunnel HTTPS (Caddy, Nginx, Cloudflare Tunnel) dengan cara yang sama.

## Update (patch / bug / keamanan)

Tiga cara, semuanya memverifikasi checksum SHA-256, membackup binary lama,
dan rollback otomatis bila binary baru gagal jalan. Password, situs, dan
pengaturan tidak berubah.

1. **Dari panel** — pemberitahuan muncul di Beranda; buka menu **Sistem** →
   **Cek update** → **Update sekarang**. Panel restart sendiri sebentar.
2. **Manual satu baris** dari terminal/SSH:

   ```sh
   curl -fsSL https://raw.githubusercontent.com/hozin-king/hozin-panel/main/update.sh | sh
   ```

3. **Install ulang** dengan perintah install di atas (password lama tetap).

Cek versi: `./hozin-panel --version` · cek update saja:
`PANEL_HOME=/root/hozin-panel/panel-data ./hozin-panel --check-update`

## Jalankan manual

```sh
PANEL_HOME=/root/panel-data PANEL_PORT=7681 PANEL_PASSWORD=rahasia ./hozin-panel
```

Tanpa `PANEL_PASSWORD` dan belum ada password tersimpan, panel membuat
password acak dan mencetaknya sekali di log. Bila password sudah tersimpan,
`PANEL_PASSWORD` diabaikan kecuali `PANEL_PASSWORD_FORCE=1`.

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
