# Hozin Panel

**v1.0.94:** hanya gerakan lag + suara rusak Warung Bakso.
Ekspresi PTS video lama `floor(...)/20/TB` terbukti turun 1 slot
pada ~1/3 frame karena float `k/20/0.05 = k-epsilon` lalu
tertruncasi; filter fps membuang frame unik dan menduplikat frame
lain walau log speed/pacer sehat. PTS sekarang mengikuti hitungan
frame CFR mulus (`PREV_OUTPTS+1`) dan hanya melompat ke jam dinding
bila tertinggal >=2 slot, dengan +0,5 tick anti-truncasi. Fase
render digeser memberi anggaran ~45ms sebelum slot pacer. Chunk
audio kembali 1024 sampel (wakeup mixer separuh; PTS audio tetap
dari jumlah sampel kontinu, tanpa asetpts RTCTIME). Render
720x1280 20fps, bitrate, backsound Kas, dan Bot Chat default MATI
tidak diubah. SESSION_VERSION 22.

**v1.0.93:** perbaikan pacing v1.0.92 benar-benar diterapkan.
Log Kas membuktikan panel sudah v1.0.92 tetapi sesi Warung Bakso
aktif masih pacing v1.0.91 (speed 1,00x, slot terlewat + duplikat
naik, suara rusak, gerakan patah-patah) karena proses lama
dipertahankan tanpa batas. Sekarang kode sesi baru diterapkan
SEKALI secara terkendali: debounce 10 detik, restart Warung Bakso
cepat satu instance (tidak dobel), state lanjut dari database,
penanda anti-loop maks 2x/10 menit, dan panel mencatat bukti
session_version aktif dari denyut game. Headroom CPU tanpa
menurunkan render/resolusi/fps/bitrate: encode utama
ultrafast/animation (benchmark 1 core +21% vs superfast), chunk
audio 512 sampel, cache PCM backsound di disk untuk restart
cepat, cek hot-reload via mtime, watchdog pgrep 0,5 detik.
Pratinjau panel auto-refresh 4x/detik (frame JPEG ditukar sebagai
blob, frame terakhir tetap tampil saat gagal) — tidak lagi MJPEG
yang bisa membeku dan memaksa refresh manual. Gerakan freeze
padahal suara benar ditutup: encode JPEG pratinjau tidak lagi
memegang lock render, frame unik/pacer diawasi (render gagal
beruntun = frame darurat beranimasi + restart bersih terbatas,
pacer terblokir >8 detik = restart sesi, panel restart freeze
terbukti sesudah konfirmasi 10 detik). Pemasangan panel tidak
lagi lama/merebut CPU live: unduh binary prioritas rendah +
batas laju, timeout cek dipersingkat, HTTP panel menjawab segera
sesudah bind sebelum adopsi proses. Restart aplikasi di panel
menampilkan info status real-time (menghentikan/memulai/menunggu/
berhasil/gagal + waktu + pid) tanpa refresh manual, termasuk
tombol Restart Warung Bakso. Login panel memakai cookie persisten 90 hari (Max-Age + Expires, diperpanjang tiap /admin dibuka, sesi server tersimpan hash di sessions.conf): refresh/tutup browser/restart panel tidak meminta password lagi; form password hanya tampil bila cookie tidak valid, layar awal adalah cek sesi. SESSION_VERSION 21.
Bot Chat tetap default MATI, backsound hanya lagu Kas.

**v1.0.92:** Warung Bakso ringan + gerakan/suara mulus, live tidak
berhenti (Kas 27 Des 13:31 gerakan+suara patah-patah). Audio PTS dari
jumlah sampel kontinu (bukan waktu tiba chunk RTCTIME yang membuat
celah suara); pacer mengirim tiap slot 20fps dengan PTS video
terkuantisasi grid slot (duplikat merata, media time = waktu nyata,
speed 1,00x). Render/resolusi/fps/bitrate TIDAK diturunkan; CPU
dipangkas: x264 threads 1 + aq-mode 0, web sekunder 270x480 6fps,
kanvas frame RGB, chunk mixer audio 1024. SESSION_VERSION 20:
pacing baru berlaku saat Warung Bakso start berikutnya, yang aktif
tidak ditimpa (restart Warung Bakso sekali dari panel sesudah update
untuk menerapkannya). Bot Chat tetap default MATI, backsound hanya
lagu Kas.

**v1.0.91:** Warung Bakso tetap 20fps, pacing disinkronkan ke
jam dinding (RTCTIME + fps=20) supaya speed 1,00x tanpa
menurunkan render; restart panel target 1 detik maks 10 detik;
sesudah update Warung Bakso langsung aktif, yang sudah aktif
diadopsi apa adanya (tidak ditimpa, tidak dobel). Kode sesi
baru berlaku saat start berikutnya bila live sedang aktif.
Bot Chat tetap default MATI.

**v1.0.90:** live awet, speed 1,00x, panel tidak restart sendiri
(log Kas 27 Des 2026: speed 0,93-0,94x menetap, duplikat 15,7%,
live putus ±1 jam, panel restart berulang, watchdog RTMP 0).
Warung Bakso 15fps superfast 1600k + live web 8fps (benchmark
1 core render+encode 1,72x -> 2,20x, +28% headroom; preset dan
bitrate tidak turun), SESSION_VERSION 18 (restart sesi sekali).
Watchdog RTMP terbaca 0 tidak lagi me-restart live yang frame
ffmpeg-nya maju (restart hanya bila menetap 10 menit), dan
instance panel duplikat versi sama keluar diam tanpa membunuh
panel sehat. Bot Chat tetap default MATI.

**v1.0.89:** auto-update tidak lagi terlambat terpasang (audit
27 Des 2026: v1.0.88 rilis + aset siap 09:22 WIB, panel v1.0.87
baru naik ~09:27 walau auto-update aktif). Tiga sumber jeda
dihapus: polling update selalu 60 detik (webhook hidup tidak lagi
memperlambatnya ke 15 menit; cek redirect halaman rilis murah dan
tanpa kuota API), gagal cek dicoba lagi 60 detik berikutnya
(bukan backoff 5 menit), dan jeda percobaan 10 menit hanya dicatat
sesudah binary terunduh + checksum + versi terverifikasi —
kegagalan unduh sementara (mis. webhook datang sebelum workflow
selesai mengunggah aset) langsung dicoba lagi menit berikutnya.
Banner update di Beranda kini menampilkan tahap/progres saat
memasang dan alasan kegagalan terakhir. SESSION_VERSION tetap 17.

**v1.0.88:** Bot Chat Warung Bakso (gaya Nightbot) dibuat di panel
tetapi **default MATI dan tidak langsung aktif** sesudah update.
Sakelar, sambutan penonton, perintah bawaan/custom, filter spam,
dan pengingat berkala diatur di bagian Bot Chat; hanya hidup bila
Kas sendiri mencentang aktif lalu menyimpan. Jawaban bot tampil di
banner live + log. Posting balasan ke chat YouTube belum tersambung
(butuh izin OAuth akun bot terpisah), jadi bot tidak mengaku bisa
menulis ke chat YouTube. SESSION_VERSION tetap 17 (hot-reload).

Panel server super ringan ala Pterodactyl dalam **satu binary Rust** (±600 KB),
tanpa dependensi, tanpa database eksternal. Dibuat untuk sandbox/container
Ubuntu (root, tanpa systemd, tanpa Docker) seperti Altare Always Free,
tapi jalan di Linux x86_64 mana pun.

UI bahasa Indonesia.

**v1.0.87:** popup subscriber baru Warung Bakso tampil TOTAL
tepat 3,0 detik sudah termasuk animasi muncul (0,4 detik
meluncur naik) dan menghilang (0,4 detik meluncur turun),
diam penuh 2,2 detik di tengah (minta Kas 27 Des 2026).
Berlaku subscribe YouTube dan follow TikTok, tunggal maupun
gabungan massal. Popup langsung memotong banner lain (banner
lama antre sesudahnya); subscriber baru berikutnya langsung
menimpa popup subscriber sebelumnya — popup lama dibuang,
tidak antre/diputar ulang, timer 3,0 detik mulai lagi untuk
nama terbaru. Popup hanya sekali per orang selamanya:
unsubscribe lalu subscribe lagi tidak ditampilkan lagi
(penanda persisten di database penonton, tidak terhapus
prune). Like juga popup sama persis: 3,0 detik total,
timpa popup sebelumnya, sekali per orang selamanya
(unlike lalu like lagi tidak tampil lagi; penanda like
terpisah dari subscriber). SESSION_VERSION tetap 17
(hot-reload, live tidak restart).

**v1.0.86:** backsound Warung Bakso hanya lagu Kas (minta Kas
27 Des 2026 sesudah live Tahun Baru bunyi melodi sintesis, bukan
backsound-nya). Event Natal/Tahun Baru/event lain tidak lagi
mengganti musik; melodi sintesis event dan musik sintesis cadangan
dihapus. Berkas backsound Kas gagal dibaca = musik diam, bukan
diganti melodi lain. SESSION_VERSION 16 -> 17: sesi audio lama
restart sekali sesudah update supaya melodi sintesis yang sedang
bunyi berhenti, lalu hanya backsound Kas yang jalan.

**v1.0.85:** NPC Warung Bakso adaptif (minta Kas 27 Des 2026:
live ramai pelanggan uji padahal penonton asli ikut pesan). Penonton
asli aktif >= 6 orang (tampil + daftar tunggu + aktif chat 2 menit
terakhir) -> NPC dimatikan: pelanggan uji/contoh dan NPC biasa
pulang jalan keluar, daftar tunggu contoh dibuang, mode Uji Ramai
jeda tanpa menghanguskan durasinya, warung penuh orang asli. Sepi
lagi (asli <= 2 selama 45 detik berturut) -> NPC hidup lagi dan Uji
Ramai yang jeda lanjut mengisi. Ambang mati/hidup beda (6/2) supaya
tidak kedip-kedip. SESSION_VERSION tetap 16 (hot-reload, live tidak
restart). Panel/live tidak lagi dibunuh watchdog sendiri: watchdog
panel tidak pernah membunuh panel yang masih hidup (HTTP lambat
17 detik saat CPU jenuh hanya dicatat, restart hanya bila proses
mati), pengaman keluaran brutal konfirmasi 120 detik, frame hitam
sendiri dan koneksi RTMP berlebih bukan sebab restart, batas
2x/10 menit, panel restart mempertahankan scene katalog sehat.
CPU dihemat: pytchat backoff 2->60 detik dan mati untuk video
invalid (chat tetap Innertube), pembaca Innertube backoff,
deteksi video ID berkedip tidak me-restart pembaca, sampler
statistik 1 detik, supervisor 2 detik, scan proses yatim 5 detik,
PHP/MariaDB nice +10 supaya panel+live menang CPU.

**v1.0.84:** perbaikan live YouTube Warung Bakso berhenti terus
(log Kas 27 Des 2026: speed ffmpeg 0,82–0,98x, frame duplikat
16%, cache/RAM aman). Sebab: di 24fps render unik sandbox hanya
~20fps sehingga timestamp video tertinggal waktu nyata makin jauh
sampai ingest memutus live. Sekarang keluaran 20fps (render +
encode + pipe −17%, gerakan yang terlihat sama karena sebelumnya
16% frame memang duplikat), live web publik 12fps, cek frame
hitam maks 1x/detik (sebelumnya tiap frame), dan salinan bytes
frame ganda dihilangkan. Bitrate/resolusi tidak berubah. Crash loop `php:laswate` mati
kode 1 tiap 4 detik diperbaiki: php yatim di port situs yang sama
diadopsi (tidak distart ulang sampai gagal bind), port sibuk bukan
PHP = error jelas, supervisor memakai backoff 4→60 detik. Watchdog
panel tidak lagi membunuh panel sehat yang lambat menjawab saat CPU
jenuh (curl 5 detik, 6x gagal/30 detik, tenggang 60 detik sesudah
start) dan konfirmasi kesehatan live 60 detik, supaya restart
panel/live palsu tidak memutus live. Halaman Sistem: tombol besar
**Update manual sekarang** selalu tampil (cek GitHub dulu, pasang
bila ada versi baru) dan tombol **Auto-update AKTIF/MATI** yang
jelas, menggantikan tombol yang hanya muncul saat update tersedia
dan checkbox kecil.

**v1.0.83:** perbaikan UI panel berkedip seperti refresh di semua
halaman (bukti video Kas 26 Des 2026). Katalog Live tidak lagi
membangun ulang seluruh halaman tiap 2 detik (hanya bila struktur
berubah, hitung mundur diperbarui di tempat), polling status
500 ms hanya menulis DOM bila isi berubah, animasi kartu muncul
hanya kunjungan pertama tab, cache tampilan tidak lagi di-clone
tiap mutasi polling, dan blur kaca per kartu dimatikan di layar
sentuh (penyebab repaint berkedip di Chrome Android; header/nav
tetap blur). Data tetap real-time tanpa refresh halaman.

**v1.0.82:** audit regresi watchdog v1.0.81 sesudah live berhenti
tidak lama sesudah layar hitam diperbaiki. Satu tujuan sekunder mati
tidak lagi merestart live utama (restart hanya bila semua koneksi
RTMP mati), denyut hilang/basi diberi tenggang 180 detik untuk
proses baru, batas restart pengaman tidak menyerah permanen
(sesudah 5 menit boleh satu restart lagi), sebab terdeteksi dicatat
ke log sejak awal, denyut Warung Bakso berbasis waktu dinding,
kegagalan slave tee berulang mengeskalasi restart sesi, speed
adaptif memakai kecepatan sesaat (bukan kumulatif berjam-jam),
fd/thread audio ditutup tiap restart sesi, exception sesi tidak
membunuh live, dan scene katalog mengecek ffmpeg mati + antrean
event dibatasi.

**v1.0.81:** perbaikan layar live hitam. Pengaman keluaran supervisor:
denyut status Warung Bakso (frame hitam/basi, frame ffmpeg macet) dan
jumlah koneksi RTMP ffmpeg dicek berkala; kaki ingest mati/berebut
atau keluaran hitam >30 detik = Warung Bakso direstart bersih
(batas 3x/10 menit), ffmpeg live ekstra berebut stream key dibunuh,
tujuan live duplikat server+key ditolak/didedupe di panel dan kedua
program live, deteksi instance Warung Bakso lama memakai cwd, dan
`init.mp4` HLS web tidak lagi 503 sesudah 60 detik.

**v1.0.80:** pindah langsung antar aplikasi Katalog Live tanpa Stop dulu
(tombol **Pindah ke sini**), tombol jelas **Kembali ke Warung Bakso
(Default)**, pilihan durasi scene 15/30/60 menit atau sampai dihentikan
dengan hitung mundur di kartu aktif; habis durasi otomatis balik
Warung Bakso. Warung Bakso tetap default sesudah update/restart dan
bila scene stuck/gagal.

**v1.0.79:** paksa balik Warung Bakso setiap panel menyala; deteksi
proses scene lama diperbaiki.

**v1.0.77:** scene katalog area aman (tidak terpotong UI live), chat Innertube sama Warung Bakso + deteksi handle, folder scene otomatis, watchdog auto balik Warung Bakso bila scene gagal/stuck/chat mati.

**v1.0.76:** menu **Katalog Live** (Warung Bakso Live, Toko Kelontong
Live, Akuarium Penonton, Klinik Curhat Live, Gerbang Uji Nyali,
Avatar AI Live, Panggung Kutipan — semua berfungsi, satu live pada
satu waktu, mode Uji demo penonton simulasi), **multi stream key**
(daftar tujuan live maks 6, satu render tee ke semua tujuan aktif,
pengaturan YouTube/TikTok lama otomatis menjadi tujuan), dan UI
**glassmorphism** ringan khusus panel. Scene katalog render 540x960
20fps, encoder superfast 1200k tetap; terukur lokal CPU ±23% satu
core, RAM ±124 MB.

## Fitur

- **Login aman** — password di-hash SHA-256 100.000 iterasi + salt,
  session cookie HttpOnly + SameSite=Lax (+ Secure di HTTPS; v1.0.63: balasan HTML gateway 502 saat panel restart tidak lagi tampil sebagai error JSON mentah — login dan cek sesi mencoba lagi otomatis, form login hanya tampil bila panel sendiri menjawab 401, sesi disimpan atomik, watchdog me-restart panel yang hidup tapi tidak menjawab HTTP),
  rate-limit: 5× gagal login → IP dikunci 5 menit. Sesi persisten 90 hari
  (diperpanjang saat dipakai, tersimpan sebagai hash di `sessions.conf`
  mode 600): perangkat tetap masuk walau panel restart/update, sampai
  kamu menekan Keluar.
- **File manager** — list, baca, edit, simpan, unggah, unduh, hapus,
  buat folder, ganti nama. File rahasia panel tidak bisa diakses dari sini.
- **Terminal web** — jalankan perintah, lihat output (maks 60 detik,
  proses lama pakai menu Aplikasi).
- **Pasang aplikasi sekali klik** — Python, Node.js, PHP + PHP-FPM, Nginx,
  FFmpeg, Git, MariaDB, PostgreSQL, Redis. Log pemasangan tampil langsung
  dengan hasil akhir jelas (berhasil/gagal + kode keluar). Status terpasang
  dideteksi dari PATH **dan lokasi umum** (`/usr/sbin`, `/usr/local/bin`,
  dst. — proses panel dari start.sh sering ber-PATH sempit) dan diperbarui
  real-time tanpa refresh; setelah pasang, binary diverifikasi benar-benar
  ketemu, kalau tidak statusnya gagal, bukan "belum terpasang" diam-diam.
- **Bot WA Baileys (v1.0.195, PERCOBAAN)** — tab **Bot WA**: install
  source bot Node dari **URL repo GitHub publik**
  (`https://github.com/pemilik/repo`, boleh `/tree/<branch>`) atau
  **upload zip source**. `node_modules`/`.git` tidak perlu ikut:
  panel menjalankan `npm install` sendiri dengan log tampil, entry
  dideteksi dari `package.json` `main`/`scripts.start` atau
  `index.js`. Start/Stop/Restart/auto-start (crash dihidupkan lagi
  backoff 4–60 detik, Stop manual dihormati), log langsung bisa
  disalin dengan nomor/kode/token tersensor, proses nice +15 supaya
  live Warung Bakso tetap prioritas CPU. **Tautkan nomor** dari panel:
  isi nomor lalu **Tautkan pakai Kode** (kode pairing tampil besar)
  atau **Tautkan pakai QR**; runner Baileys bawaan panel memakai
  `@whiskeysockets/baileys` dari `node_modules` bot (dipasang
  `--no-save` bila belum ada, `package.json` bot tidak diubah).
  Sesi WhatsApp disimpan terpisah di `wa-sessions/<id>/` (folder 700,
  berkas 600, tidak tampil di file manager/API agen/zip) dan kode bot
  memakainya lewat env `HOZIN_WA_SESSION`
  (`useMultiFileAuthState(process.env.HOZIN_WA_SESSION)`). Status
  tertaut tampil dengan nomor ter-mask (4 awal/akhir). Sesi ikut
  backup Telegram **hanya terenkripsi** password admin
  (`secrets.enc`); source bot ikut arsip tanpa `node_modules`,
  `.env`, dan folder sesi di dalam source. Node.js belum terpasang:
  tab Bot WA menawarkannya lewat resep Node.js 20 panel. Repo
  private belum didukung (tanpa token GitHub).
- **Warung Bakso Live (YouTube Shorts + TikTok)** — 720x1280 24fps (v1.0.68 darurat buffering: live masih buffering terus sesudah v1.0.67; profil 30fps superfast 2200k + web 540x960 selalu-encode terlalu berat untuk CPU sandbox + total uplink 2,71Mbps dekat batas, dan adaptif restart ffmpeg berulang membuat celah ingest; sekarang 24fps, main superfast 1600k threads=2, web 360x640 ultrafast 250k, total ~1,96Mbps, rtmp_buffer 1000ms, adaptif hanya restart speed <0,6x 10 statistik jeda 180 dtk; anti-black-screen v1.0.57: exception render/event tidak mematikan live, frame hitam diganti frame bagus terakhir, hot-reload gagal/ack hilang tidak me-restart game selama frame segar, penurunan bitrate tidak restart untuk speed rendah sesaat, halaman web menampilkan gambar terakhir selama menyambung ulang; papan stok/ruko di fasad gerobak digambar sebelum pelanggan sejak v1.0.56: papan tidak lagi menutupi pelanggan yang antre/duduk; audit CPU v1.0.55: 60fps membuat CPU sandbox 98,1% dari kuota 1,25 core -> buffering; 30fps unik + konversi warna ffmpeg sekali sebelum split RTMP/web + cache RAM besar untuk sprite/teks/HUD/TTS menurunkan CPU jauh tanpa burik, SSIM main 0,992), bitrate adaptif 500-2200k mulai 2200k (v1.0.65 darurat stabil: v1.0.64 veryfast ganda 2800k+550k terbukti burik+patah+buffering di sandbox saat ramai — render 41% core + encode 72% core melewati kuota 1,25 core dan total uplink 3,49Mbps; sekarang main superfast/animation/High 2200k VBV 1 detik lookahead 0 audio 64k + web superfast maks 400k, total maks ~2,71Mbps, encode ganda terukur ~1,97x di 1 core, warna BT.709; Uji Ramai manual saja, banner uji tidak menimpa chat asli; pembaca chat konteks Innertube halaman + SOCS + deteksi dua URL + stiker; adaptif turun <0,85x 5 statistik/<0,65x 2 statistik); dari menu Pasang Aplikasi: isi
  stream key YouTube (tersimpan mode 600 di `bakso.conf`, tidak ditampilkan
  lagi, tidak masuk log/file manager/API agen) + video ID opsional untuk
  live chat, tekan **Pasang & Start**. Panel memasang Python/FFmpeg/
  Pillow/pytchat lewat antrean install dengan progres, menulis aplikasi
  warung bakso (tertanam di binary panel), mendaftarkannya auto-start
  dengan stream key sebagai env, lalu menjalankannya. Setiap Start
  (termasuk auto-start) panel menulis ulang `main.py` dari salinan tertanam
  di binary panel, jadi update panel langsung mengganti game lama tanpa
  Pasang ulang; `backsound.mp3`/`events.txt` tidak ditimpa. Start/Stop/Log
  dan status live real-time dari kartunya. **Mode brutal:** selama stream
  key tersimpan, Warung Bakso tidak boleh menetap berhenti — supervisor
  panel mengecek tiap detik dan menghidupkannya lagi otomatis (backoff
  1–10 detik) apa pun sebab berhentinya: crash, dibunuh, Stop manual,
  habis update/restart panel/sandbox, entri aplikasi terhapus, atau
  auto-start dimatikan (dipaksa aktif lagi). **Update panel tidak
  mematikan aplikasi yang jalan**: hanya binary panel yang diganti,
  panel baru mengambil alih pemantauan proses lama lewat catatan pid,
  dan game Warung Bakso versi baru langsung diterapkan: hot-reload
  tanpa memutus live, atau restart game sekali otomatis bila kode
  sesi/ffmpeg/pembaca chat berubah (dengan transisi animasi crossfade + pil "Warung diperbarui" saat hot-reload, dan running LED nama channel di bawah papan Ruko Sendiri). Cek update tiap 60 detik lewat redirect halaman rilis GitHub (tanpa kuota API; cek API tiap 15 detik dulu kena HTTP 403 batas 60/jam tanpa token) dan
  versi baru langsung dipasang (auto-update aktif). Bitrate tidak
  pernah naik di atas 2800k. Komentar penonton jadi pelanggan,
  LIKE = kuah ngebul, SUBSCRIBE = lampu nyala, Super Chat = hujan bakso.
  **TikTok juga:** isi server RTMP + stream key TikTok (dari TikTok LIVE
  Studio / Cast to PC, key bisa berganti tiap sesi) + username TikTok di
  kartu yang sama, tekan **Simpan TikTok**. Satu render + satu encode
  dikirim ke YouTube+TikTok sekaligus lewat tee muxer ffmpeg (CPU hampir
  sama, bandwidth upload dobel; TikTok putus tidak mematikan YouTube).
  Chat/gift/like/follow/share TikTok dibaca ringan (TikTokLive, tanpa
  login) dan masuk game yang sama: chat jadi pelanggan/pesanan, gift
  jadi hujan bakso + banner + TTS terima kasih, follow menyalakan lampu.
  Key TikTok tersimpan mode 600 di `bakso.conf`, tidak ditampilkan lagi,
  tidak masuk log. Salju Natal memakai satu layer gabungan yang disalin
  jadi 3 salinan bergerak turun berbeda kecepatan/fase/ayunan.
  **RAM ditukar untuk CPU:** siklus frame latar animasi, sprite pelanggan
  semua varian, teks, audio/TTS di-cache di RAM dengan budget dari kuota
  cgroup (target total pemakaian <=70% kuota 4 GB, cadangan aman, eviksi
  otomatis anti-OOM bila pemakaian naik; log anti-buffering menunjukkan
  cache_ram terpakai/budget).
  Penonton bisa pesan menu lewat chat (bakso biasa/urat/mercon/beranak/
  telur/tusuk/bakar/jumbo/keju/campur/tetelan, mie ayam, mie ayam bakso,
  mie bakso, pangsit bakso, es teh, es jeruk, es campur, kerupuk)
  dengan skor uang, ada leaderboard
  Pelanggan Setia top 3, warung naik level tiap target terlayani, dan
  pelanggan antre di depan gerobak, pesan dan dilayani bergilir, lalu
  duduk acak di banyak meja/kursi (jalan masuk/keluar bervariasi),
  selesai pergi dan antrean maju. Ramai/level naik membuka meja
  tambahan, karyawan pembantu ikut melayani antrean kedua, lampu,
  dekorasi, dan gerobak makin bagus; saat sepi pelanggan NPC sesekali
  datang supaya warung tetap hidup. Identitas penonton (channel
  id/username dari pytchat bila tersedia, nama, kunjungan, pesanan,
  poin, like/subscribe/share/Super Chat, unlike/unsubscribe,
  pertama/terakhir datang) disimpan persisten di database SQLite
  lokal panel `bakso-viewers.db` (mode 600, disembunyikan dari file
  manager/agen/zip, bertahan restart/update); pelanggan lama/langganan
  dikenali dan disapa beda, leaderboard diambil dari database itu.
  Unlike/unsubscribe dari chat tercatat, lampu meredup, pelanggan
  sedih/pergi, poin berkurang wajar. Data tidak aktif >180 hari
  dibersihkan otomatis dan ukuran database dibatasi (maks 5.000
  pelanggan/20 MB); pelanggan aktif/setia tidak dihapus.
  penonton baru disapa namanya dengan TTS lokal espeak-ng (dipasang
  sekalian saat Pasang & Start; tanpa TTS fallback bunyi sambutan).
  **Event musiman otomatis WIB (Asia/Jakarta):** Natal (20–26 Des,
  malam Natal 24 Des termasuk), Tahun Baru (27 Des–2 Jan, hitung
  mundur WIB + kembang api/mercon), Ramadan dan Idulfitri (kalender
  Islam, jendela longgar karena penetapan resmi bisa bergeser sehari),
  HUT RI (10–18 Agu), Halloween (29–31 Okt), Imlek (tabel tanggal
  sampai 2035) — dekorasi, banner, menu spesial lewat chat (Bakso
  Natal/Tahun Baru/Ketupat, Kolak Takjil, Bakso Merah Putih/Labu/Hoki),
  kostum pelanggan/penjual (Natal: jaket puffer tebal + syal + sarung tangan + topi Santa, salju lebat menumpuk, napas dingin), efek salju/kembang api/
  lentera/bunting/kelelawar/koin emas. Backsound selalu hanya lagu
  Bakso Tycoon buatan Kas tertanam di panel, termasuk saat event;
  loop mulus dan otomatis mengecil (ducking ke 15%) saat
  TTS/pemberitahuan/Saweria bicara, lalu naik mulus.
  **Tidak boleh mati >5 detik:** supervisor cek 500ms menghidupkan lagi
  panel (watchdog eksternal), Warung Bakso, ffmpeg (jeda restart maks
  2 detik), pembaca live chat (reconnect 2–5 detik), WordPress
  (PHP/MariaDB), dan aplikasi auto-start; state game (level, uang,
  terlayani, pelanggan antre/duduk, leaderboard) tersimpan di database
  SQLite dan dilanjutkan saat start lagi.
  Aset tiap event dibuat prosedural di kode (tanpa berkas gambar
  tambahan), jadwalnya diatur di kode dalam WIB, dan perpindahan
  event real-time tanpa restart live: dekorasi crossfade 10 detik
  tepat pergantian tanggal, backsound tetap lagu Kas.
- **WordPress sekali klik** — dari menu Pasang Aplikasi: PHP + ekstensi,
  WordPress resmi terbaru (checksum SHA-1 diverifikasi), `wp-config.php`
  dengan salt acak (mode 600, tidak bisa diunduh/diedit dari file manager
  maupun API agen, tidak ikut backup Telegram). Terdaftar sebagai situs
  PHP dan situs utama, bisa start/stop/restart dari panel, dan jalan di
  domain sendiri maupun `/s/nama-situs/`. Satu WordPress per panel.
  **Buka hanya lewat HTTPS**, lalu selesaikan halaman install WordPress
  untuk membuat akun admin. Setelah restart sandbox/server, panel +
  WordPress jalan lagi sendiri lewat hook auto-start. Dua pilihan database:
  - **MariaDB lokal** — datadir di folder panel (tanpa systemd), database +
    user dengan password acak (tampil sekali di panel, tersimpan mode 600).
  - **MySQL eksternal** (mis. MySQL Altare di menu Storage) — isi
    host/port/nama database/user/password di kartu WordPress, tekan
    **Tes koneksi** (login + `SELECT 1` sungguhan lewat PHP mysqli, hasil
    jujur; tes tidak menyimpan apa pun), lalu pasang. MariaDB lokal
    **tidak dipasang/dijalankan** di mode ini (dan dihentikan bila sedang
    jalan), jadi server lebih ringan. MySQL Altare mewajibkan TLS
    (`ssl-mode=REQUIRED`): centang **SSL/TLS wajib** — `wp-config.php`
    mendefinisikan `MYSQL_CLIENT_FLAGS` dengan `MYSQLI_CLIENT_SSL` dan tes
    koneksi memakai TLS. Sertifikat CA (PEM) opsional: bila diberikan,
    disimpan mode 600 tersembunyi dari file manager/API agen dan
    `wp-config.php` mendefinisikan `MYSQL_SSL_CA` untuk verifikasi
    sertifikat server; tanpa CA koneksi tetap terenkripsi tapi identitas
    server tidak diverifikasi penuh. Password eksternal tersimpan mode 600
    di `wordpress.conf` (tersembunyi) dan **tidak pernah ditampilkan lagi**
    di UI/log setelah simpan. Pasang ulang mempertahankan pilihan database
    (password/CA kosong = pakai yang tersimpan); tes koneksi yang gagal
    membatalkan pemasangan tanpa mengubah config lama. Setelah terpasang,
    kartu WordPress tampil **ringkas** (status situs/database/PHP +
    Buka situs/Start/Stop/Restart); form database disembunyikan di balik
    tombol **Ubah database**.
- **Hosting web** — situs statis, situs **PHP** (php built-in server per
  situs, di-proxy panel), atau reverse proxy ke app lokal (port berapa pun).
  Situs dibuka lewat `/s/nama-situs/` atau langsung di domain yang diarahkan
  ke server ini. **Panel login ada di `/admin`**; root `/` menampilkan situs
  utama (tandai di menu Situs Web, WordPress otomatis jadi utama). Belum ada
  situs utama: root menampilkan halaman "Belum ada situs", panel tidak dibuka
  di root. API panel tetap `/api/...` di belakang login/token agen.
  Proxy panel meneruskan **Host + skema publik asli**
  (`X-Forwarded-Host`/`X-Forwarded-Proto` dari HTTPS Altare/reverse proxy)
  ke PHP/app, dan `wp-config.php` memakainya untuk `WP_HOME`/`WP_SITEURL`
  dinamis — URL aset WordPress jadi `https://domain-publik/...`, bukan
  `http://alamat-upstream:port/...` yang diblokir sebagai mixed content.
  **Chat live API murni (v1.0.67)**: komentar live di sandbox tidak
  terdeteksi meski publik terbaca — pembaca lama bergantung halaman
  HTML live_chat/pytchat yang dari IP datacenter bisa diblokir.
  Sekarang pembaca ketiga Innertube API murni (resolve_url deteksi
  live, next continuation, get_live_chat) jalan paralel, dan status
  chat (video/pembaca/polling/pesan/error terakhir) tampil di panel.
  **Paksa HTTPS WordPress (v1.0.66)**: login WordPress tampil polos tanpa
  CSS karena URL aset/form masih `http://domain-publik/...` (mixed content
  diblokir browser) — instalasi lama tidak ikut berubah saat panel update.
  Sekarang panel memperbaiki `wp-config.php` yang sudah ada secara otomatis
  (blok berpenanda `hozin-panel https`, idempoten, cek sintaks PHP, mode
  600, rahasia DB tidak disentuh): skema publik dibaca dari
  `X-Forwarded-Proto`/`CF-Visitor`/domain `*.go.altare.global`,
  `FORCE_SSL_ADMIN` aktif, `WP_HOME`/`WP_SITEURL` dinamis https. Proxy juga
  meneruskan `Forwarded`/`X-Forwarded-Port`/`X-Forwarded-Ssl`, menulis ulang
  `http://domain-publik` → `https://domain-publik` di badan teks
  (HTML/CSS/JS/JSON, termasuk action form login) dan header `Location`,
  serta menambah `Secure` pada cookie — jadi CSS termuat dan form mengirim
  ke https walau database WordPress masih menyimpan alamat http.
  **WP_SECRETS_KEY otomatis (v1.0.69)**: WordPress AI Key Encryption
  mewajibkan `WP_SECRETS_KEY` di `wp-config.php` (tanpanya API key
  provider tersimpan tidak terenkripsi dan muncul peringatan). Panel
  membuatnya otomatis — base64 dari 32 byte acak kriptografis, mode 600,
  nilai tidak pernah tampil di UI/log/API — untuk instalasi baru maupun
  lama (repair `wp-config.php` yang sama, idempoten, cek sintaks PHP).
  Key layak yang sudah ada **tidak pernah diganti/di-rotate**, termasuk
  saat pasang ulang WordPress (menggantinya membuat secret terenkripsi
  tidak terbaca); hanya nilai kosong/placeholder/salinan salt — yang
  ditolak WordPress — yang diganti. Sesudah update panel, muat ulang
  halaman WordPress AI: peringatan hilang dan API key terenkripsi pada
  muatan berikutnya. **Konektor Stella**: Stella tidak ada di
  Settings → Connectors karena halaman itu khusus provider model ber-API
  key (Anthropic/Google/OpenAI) dan Stella tidak punya API key/endpoint
  model untuk dimasukkan ke sana; jalur Stella adalah menu Agen Stella
  panel untuk mengatur server. Fitur AI WordPress memakai API key
  provider yang dipasang di Connectors, dan key itulah yang dienkripsi
  `WP_SECRETS_KEY`.
- **Manajer proses** — start/stop/restart aplikasi (bot, server game, dll)
  lengkap dengan log, plus tanda **auto-start** per aplikasi.
- **Log tidak ganda + auto-start idempotent (v1.0.75)** — bukti log
  sandbox 25 Des 2026: setiap baris log panel tertulis dua kali
  persis karena `elog()` menulis ke `panel.log` dan mencetak ke
  stdout, padahal launcher mengarahkan stdout ke file yang sama.
  Sekarang stdout hanya dicetak bila terminal sungguhan. Race
  supervisor brutal vs auto-start Warung Bakso sesudah restart
  sandbox juga tidak lagi menulis "PERINGATAN auto-start gagal:
  sudah jalan"; sudah jalan (satu instance) dicatat sebagai info.
  Dari log yang sama terbukti: backup Telegram terbelah 2 bagian
  berhasil, banjir OTP berhenti sesudah v1.0.72, auto-update
  berurutan tanpa mematikan aplikasi, dan panel + Warung Bakso
  hidup lagi otomatis sesudah sandbox restart.
- **Anti live berhenti setelah berjam-jam (v1.0.74)** — bukti log
  sandbox 25 Des 2026: cache RAM Warung Bakso menetap 1440MB/2048MB
  berjam-jam (speed tetap 1.00x), lalu proses mati tanpa alasan
  tercatat dan broadcast YouTube berakhir, encoder menyambung jadi
  broadcast baru (YouTube tidak punya batas 7 jam; tersangka utama
  OOM/kill: cache sprite 1,44 GB + fragmentasi Python + panel/
  WordPress/MariaDB di sandbox 4 GB). Sekarang budget cache maks
  **768 MB** (`BAKSO_RAM_CACHE_MB` tetap menang), penjaga memori
  membuang cache sprite/teks di atas 70% kuota container, cache
  sprite/teks dipangkas ke 50% tiap 30 menit dan RAM bebas
  dikembalikan ke OS, baris log anti-buffering menampilkan
  `rss=` dan `kontainer=` persen kuota, dan panel menulis satu baris
  alasan kematian (kode keluar atau sinyal, mis. SIGKILL tersangka
  OOM) ke log aplikasi saat proses tracked terdeteksi mati.
  `SESSION_VERSION` 12->13: game restart sekali sesudah update supaya
  budget baru benar-benar aktif. Belum terbukti live >7 jam di
  sandbox sampai benar-benar dilewati.
- **Backup 6 jam, pecah 50 MB, restore (v1.0.73)** — auto backup
  bawaan tiap 6 jam (pengaturan lama 24 jam dimigrasi sekali), arsip
  di atas batas bot Telegram 50 MB dipecah per 45 MB, dump database
  WordPress ikut, cache/log/node_modules/.git dikecualikan. Restore
  dari panel: teruskan berkas backup ke bot lalu **Restore dari
  Telegram** (Bot API tidak bisa mengambil pesan dari tautan t.me),
  atau unggah semua bagian sekaligus. Kondisi sekarang dicadangkan ke
  `restore-snapshot-*.tar.gz` sebelum ditimpa; isi arsip divalidasi.
- **Login tidak terkunci OTP rusak + penjaga tema + kartu keepalive
  (v1.0.72)** — OTP perangkat baru hanya ditegakkan bila relay SMTP
  diatur; email langsung port 25 yang timeout tidak lagi mengunci
  pemilik di luar panel (password + rate-limit tetap berlaku, relay
  gagal diberi jeda 10 menit, bukan dicoba tiap klik). `functions.php`
  tema WordPress yang terbukti error sintaks (`php -l`) disimpan sebagai
  `functions.php.rusak-*` dan diganti minimal supaya situs/wp-admin
  tidak 500 total. Beranda menampilkan kartu ping keepalive Cloudflare
  (target hidup, kode, ms, terakhir dicek) untuk domain Las Wate.
- **Tanpa API key tertanam (v1.0.71)** — pembaca chat YouTube tidak lagi
  membawa Google API key di source; endpoint Innertube dipanggil tanpa
  key (terbukti jalan), jadi pemindai rahasia GitHub tidak terpicu.
- **Auto-start setelah restart sandbox/server (diperbaiki v1.0.70)** —
  dulu blok hook ditempel di ekor `.sandbox/start.sh`; isi bawaan sandbox
  yang berakhir `exec`/menunggu (sshd) membuat blok itu tidak pernah
  tercapai, jadi panel tidak jalan sesudah sandbox Start/restart.
  Sekarang blok hook dipasang **paling atas** (tepat sesudah shebang),
  ditulis ke semua kandidat `.sandbox` (`$HOME`, `/root`,
  `/home/container` — startup Altare `./.sandbox/start.sh` itu relatif),
  watchdog shell mandiri `panel-data/autostart.sh` dijalankan dengan
  `setsid` (sesi sendiri, tidak ikut mati saat start.sh selesai),
  menulis log ke `panel-data/autostart.log`, ditulis ulang oleh hook
  setiap boot (self-healing), ada pemicu cadangan di `.bashrc`/`.profile`,
  dan panel memperbaiki hook berkala tiap 60 detik bila start.sh
  direset. Install (dan panel saat start) memasang hook secara
  idempotent: perintah lain di berkas itu dipertahankan, berkas lama
  dicadangkan ke `start.sh.bak`. Port & kuota
  disk disimpan di `panel-data/panel.conf` (mode 600), jadi hook/update/
  restart tidak perlu env ulang. Saat panel menyala, ia otomatis
  menjalankan WordPress (MariaDB lokal bila mode lokal + PHP situsnya)
  dan aplikasi yang ditandai auto-start.
- **Status & peringatan real-time** — CPU/RAM/disk, **grafik jaringan masuk/keluar KB/s** (canvas ringan, riwayat 60 detik dari `/proc/net/dev`, total masuk/keluar tersimpan terus di `network-totals.conf` dan tidak reset saat panel/sandbox restart), **Uptime VPS/sandbox**
  (sejak pertama dibuat/dinyalakan sejauh yang bisa diketahui panel:
  saat pertama dicatat dihitung mundur dari umur proses init sandbox,
  lalu disimpan persisten di `sandbox-uptime.conf` dan tidak pernah
  direset oleh panel restart/update maupun sandbox restart, termasuk
  waktu mati saat restart; uptime sesi sandbox yang sedang berjalan
  dan jumlah restart terdeteksi — dari identitas namespace/cgroup/
  PID 1 container — ditampilkan di catatan kartu yang sama, bukan
  umur host node) dan
  **Uptime panel** terpisah, semuanya diperbarui otomatis
  tiap 500 ms tanpa refresh dari cache sampler server (respons <100 ms,
  CPU tidak terbebani polling; skeleton loading maksimal 100ms, setelah itu data terakhir/kerangka konten asli yang tampil + indikator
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
- **Mode Uji Ramai Warung Bakso (v1.0.61, manual sejak v1.0.65)** — tombol
  **Uji Ramai (10 menit)** di kartu Warung Bakso Live (Status & kontrol
  live) membuat live asli langsung sangat ramai sementara: pelanggan
  contoh berlabel **(uji)** duduk, antre, dan masuk daftar tunggu
  besar, pil **MODE UJI RAMAI** tampil di layar, efek
  like/subscribe/share hanya visual. Data asli tidak berubah: uang,
  terlayani, level, stok, poin, database penonton, dan state tersimpan
  tidak disentuh pelanggan uji; pesanan penonton asli didahulukan dari
  daftar tunggu uji. Mati otomatis 10 menit atau tekan tombolnya lagi
  (**Matikan Uji Ramai**); pelanggan uji pulang berjalan keluar dan
  warung kembali normal. Sejak v1.0.62 mode ini juga hidup
  **otomatis sekali tiap versi panel baru masuk** (sesudah game
  hot-reload/restart selesai, penanda versi persisten
  `bakso-uji-auto.conf` tersembunyi dari file manager), supaya live
  ramai langsung terlihat sesudah update tanpa mencari tombol;
  restart panel/game tidak mengulanginya dan **Matikan Uji Ramai**
  tetap menang (tidak dihidupkan lagi oleh supervisor).
- **Warung Bakso saat sangat ramai (v1.0.60)** — pesanan yang belum muat
  di antrean tampil masuk **daftar tunggu FIFO maks 200** (tersimpan di
  state game, naik otomatis saat tempat kosong, nomor tunggu tampil di
  banner dan HUD `Antre` menghitung antrean + daftar tunggu), bukan
  hilang diam-diam. Komentar tanpa pesanan tidak merebut antrean saat
  ramai, layanan dipercepat saat daftar tunggu panjang, poin
  like/share/subscribe massal dan catatan pesanan ditulis ke database
  dalam satu transaksi, dan render dioptimalkan (detektor frame hitam
  `reduce()`, downscale sprite BOX, label menu terpisah dari sprite
  badan pelanggan).
- **Auto-update (default AKTIF, bisa dimatikan di menu Sistem)** — komunikasi
  dua arah panel ↔ GitHub tanpa kena limit: (1) **webhook rilis** — GitHub
  memberi tahu panel seketika saat rilis terbit lewat
  `POST /webhook/github-release` bertanda tangan HMAC-SHA256
  (`X-Hub-Signature-256`, secret dibuat di menu Sistem, tampil sekali,
  tersimpan `github-webhook.conf` mode 600 dan tersembunyi dari file
  manager), panel membalas tanda terima, pengiriman dobel ditolak, dan
  tag dari payload tidak dipercaya mentah: panel memverifikasi ulang tag
  terbaru ke GitHub sebelum update; (2) **polling fallback** lewat redirect
  halaman rilis (tidak memakan kuota API 60/jam tanpa token yang dulu
  membuat HTTP 403; API hanya dipanggil sekali saat versi baru terdeteksi,
  gagal cek ditunda 5 menit) — tiap 60 detik, dan melambat ke 15 menit
  bila webhook terbukti hidup (pernah diterima < 7 hari). Pasang webhook
  sekali di GitHub repo → Settings → Webhooks → Payload URL
  `https://domain-panel-kamu/webhook/github-release`, Content type
  `application/json`, Secret dari menu Sistem, event **Releases** saja.
  Tanpa webhook pun auto-update tetap jalan penuh lewat fallback. Bila ada
  versi baru langsung diunduh, diverifikasi checksum SHA-256 + versi
  binary, dipasang, dan panel restart sendiri. Aplikasi yang sedang jalan
  dan yang ditandai auto-start (termasuk Warung Bakso, game-nya ditulis
  ulang dari binary panel terbaru) dijalankan lagi otomatis — sekali
  update langsung naik versi, tanpa langkah manual. Watchdog ditahan
  selama update dan versi yang menjawab diverifikasi; bila gagal,
  rollback ke versi lama dengan alasan tercatat di log, dan versi yang
  sama tidak dicoba otomatis lagi selama 6 jam. Bila auto-update
  dimatikan, update hanya ditandai badge ● baru + banner Beranda dan
  menunggu tombol **Update sekarang**.
- **API agen untuk Stella** — token khusus (disimpan hash, tampil sekali,
  bisa dicabut) + saklar izin di panel: mati total / baca saja / boleh ubah.
  Endpoint terbatas: status, log, file di folder panel, perintah dari daftar
  izin, start/stop aplikasi, backup sekarang. Semua aksi agen tercatat di log.
  Default mati sampai pemilik mengaktifkan dan membuat token.

## Media eksternal U3 (opsional)

Di Altare, menu **Storage → U3** menyediakan object storage kompatibel S3
(kuota terpisah dari disk server, mis. 10 GB di Always Free). Panel
**tidak memaksa** dan tidak memasang plugin apa pun untuk ini; WordPress
tetap menyimpan media di disk server secara default. Bila ingin media
WordPress di U3 supaya disk server ringan:

1. Di console Altare → Storage → U3, buat bucket dan access key.
2. Di WordPress, pasang sendiri plugin offload media S3 pilihanmu
   (mis. plugin "media offload" yang mendukung endpoint S3 kustom),
   lalu isi endpoint, bucket, dan access key dari console Altare di
   pengaturan plugin itu.
3. Kredensial U3 disimpan plugin di database WordPress — bukan di panel.
   Jaga access key seperti password; tentukan sendiri bucket publik
   (media bisa dibuka langsung) atau privat (plugin membuat URL bertanda
   tangan) sesuai kebutuhan.

Catatan jujur: backup Telegram panel hanya membackup folder situs +
config, media yang sudah dioffload ke U3 tidak ikut — andalkan backup
bucket dari penyedia atau unduh berkala sendiri.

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

Semuanya memverifikasi checksum SHA-256, membackup binary lama, memverifikasi
versi yang jalan setelah restart, dan rollback otomatis (alasan di log) bila
binary baru gagal jalan. Password, situs, dan pengaturan tidak berubah.
Aplikasi auto-start dan yang sedang jalan (termasuk Warung Bakso dengan game
terbaru) dijalankan lagi otomatis setelah panel baru naik.

1. **Auto-update (default aktif)** — webhook rilis GitHub memberi tahu panel seketika (pasang sekali di menu Sistem, lihat di atas) + polling fallback tanpa kuota API, versi
   baru langsung terpasang sendiri real-time. Tampilan panel yang sedang
   terbuka berubah di tempat tanpa refresh halaman (UI polling versi,
   tab aktif dirender ulang dengan data segar, isian form dipertahankan).
   Matikan/nyalakan di menu **Sistem**.
2. **Dari panel** — pemberitahuan muncul di Beranda; buka menu **Sistem** →
   **Cek update** → **Update sekarang**. Panel restart sendiri sebentar.
3. **Manual satu baris** dari terminal/SSH:

   ```sh
   curl -fsSL https://raw.githubusercontent.com/hozin-king/hozin-panel/main/update.sh | sh
   ```

4. **Install ulang** dengan perintah install di atas (password lama tetap).

Cek versi: `./hozin-panel --version` · cek update saja:
`PANEL_HOME=/root/hozin-panel/panel-data ./hozin-panel --check-update`

## Jalankan manual

```sh
PANEL_HOME=/root/panel-data PANEL_PORT=7681 PANEL_PASSWORD=rahasia ./hozin-panel
```

Tanpa `PANEL_PASSWORD` dan belum ada password tersimpan, panel membuat
password acak dan mencetaknya sekali di log. Bila password sudah tersimpan,
`PANEL_PASSWORD` diabaikan kecuali `PANEL_PASSWORD_FORCE=1`.

## Warung Bakso Live: sapaan & donasi Saweria

- Tiap penonton masuk/komentar pertama disambut bunyi **klunting** bel
  warung + suara TTS **"Selamat datang {nama}"**, nama channel dipotong
  maksimal **2 kata pertama**. Antrean suara terbatas (maks 3 menunggu,
  kelebihan banjir digabung jadi satu sapaan "Selamat datang semuanya"),
  hasil TTS di-cache per nama.
- **Donasi Saweria**: pasang URL webhook
  `https://domain-panel-kamu/webhook/saweria` di Saweria >
  Integrations > Webhook, lalu isi **token Saweria** di kartu Warung
  Bakso panel dengan stream key Saweria dari halaman Integrations yang
  sama. Panel memverifikasi tanda tangan `Saweria-Callback-Signature`
  (HMAC-SHA256 stream key atas
  `version+id+amount_raw+donator_name+donator_email`); token tersimpan
  di `bakso.conf` mode 600 dan tidak pernah ditampilkan lagi.
- Donasi terverifikasi memicu hujan bakso + hujan uang, banner
  nama + nominal + pesan, klunting/TTS terima kasih, pelanggan donatur
  datang antre, dan tercatat di database pelanggan SQLite
  (`donations` + total per pelanggan, anti dobel bila webhook di-retry).
  Bila game sedang restart, donasi diantre di disk dan dikirim ulang
  otomatis. Tombol **Tes Donasi** mengirim donasi contoh Rp25.000.
- **QR donasi Saweria** kecil tampil di pojok live dari username/link
  publik Saweria yang diisi di panel (atau dicari server-side dari token
  tersimpan); token/stream key rahasia tidak pernah masuk QR.
- **Stok & belanja pasar**: pesanan mengurangi stok bakso/mie/minuman
  (panel stok tampil di depan warung, tersimpan di database). Stok
  menipis -> pembantu pergi belanja ke pasar membawa keranjang,
  menunggu, lalu pulang membawa kantong belanjaan dan stok penuh lagi.
  Ketik `stok` di chat untuk melihat stok.
- **Meja penuh -> beli bungkus**: bila semua meja/kursi yang terbuka
  sudah terisi saat pelanggan pesan/bayar, pesanannya langsung
  dibungkus (label "Pesan bungkus/Dibungkus", banner "Meja & kursi
  penuh, ... beli bungkus"); pelanggan menerima kantong plastik
  berisi wadah bakso + minuman lalu pulang, tanpa menunggu kursi,
  tanpa diantar pembantu ke meja, dan tanpa meninggalkan piring
  kotor. Penonton juga bisa minta sendiri lewat chat, misalnya
  "bakso urat dibungkus" / "mie ayam bungkus aja" / "es teh bawa
  pulang" (satuan jumlah "2 bungkus" tetap makan di tempat).
- **Bereskan meja kotor**: pelanggan selesai makan meninggalkan
  mangkuk, piring, dan gelas kotor sesuai pesanannya di meja.
  Pembantu datang membereskannya dengan nampan saat tidak sedang
  membuat/mengantar pesanan atau belanja, lalu membawanya kembali
  ke gerobak; pelanggan baru diutamakan duduk di meja bersih.
- **Progresi warung**: Gerobak Kaki Lima -> Gerobak Premium
  (Lv3 + Rp300rb) -> Sewa Ruko (Lv6 + Rp1,5jt) -> Ruko Sendiri
  (Lv9 + Rp5jt), permanen dan tersimpan; visual gerobak/fasad ruko
  berubah, progres berikutnya tampil di depan warung. Ketik `ruko`.
- **Menu tidak ada**: penonton meminta menu yang tidak dijual
  (mis. pizza, nasi goreng, ramen) -> penjual menyodorkan
  mangkok menu yang tersedia dengan gelembung kata, banner, dan TTS
  tawaran; pelanggan menerima menu tawaran itu.
- **Live web publik + pratinjau panel**: halaman tontonan publik
  tanpa login di `https://domain-panel-kamu/live` (alias `/tonton`)
  menampilkan video HLS fMP4 540x960 30fps veryfast maks 550k +
  suara AAC 48k dari render yang sama, dengan tombol
  **Nyalakan suara** (browser melarang autoplay bersuara) dan
  **Layar penuh**. Maksimal 4 penonton HLS bersamaan; bitrate web
  ikut turun bersama bitrate adaptif RTMP supaya total uplink
  (RTMP + web) muat di sandbox dan tidak buffering. Pemutar
  mengunduh segmen paralel dan melompat ke live edge bila
  tertinggal, bukan mengejar segmen lama sampai buffering terus. Tidak ada kontrol/API atau
  stream key di halaman publik. Pratinjau kecil di kartu panel tetap
  MJPEG ringan tanpa suara; MJPEG juga jadi cadangan halaman publik
  bila pemutar video browser tidak mendukung HLS/MSE.
- **Delay minimal tanpa buffering**: keyframe 1 detik, VBV 0,25 detik,
  buffer RTMP ffmpeg diturunkan 3000ms -> 100ms + TCP_NODELAY,
  paket langsung di-flush, polling chat mengikuti timeout YouTube
  (lantai 0,3 detik), dedupe chat ditulis di latar, efek gabungan
  like/share tampil maks 0,5 detik. Untuk delay penonton paling
  kecil, pilih juga **Latensi ultra-rendah** di YouTube Studio.
- **Form Warung Bakso per bagian**: Status & kontrol, YouTube, Harga
  menu, TikTok, Donasi Saweria, Suara narator, Pratinjau & halaman
  publik — tiap bagian berlabel dan menampilkan status tersimpan
  (kunci/token tidak pernah ditampilkan, hanya statusnya).
- **Harga bakso** bisa dinaikkan/diturunkan dari panel (tombol
  **Harga -1rb/+1rb**, tersimpan di `bakso.conf`); papan nama, papan menu,
  dan uang pesanan mengikuti harga baru secara live.
- **Harga dari live chat (pemilik saja)**: pemilik channel mengetik
  `harga naik 1rb` / `harga turun 1rb` di live chat YouTube/TikTok dan
  harga langsung berubah (tanpa nominal = 1rb; `harga mie ayam naik 2rb`
  mengubah menu itu saja, `harga semua turun 500` mengubah semua menu).
  Penonton biasa tidak bisa mengubah harga. Perubahan tersinkron ke
  panel/`bakso.conf`, jadi tetap berlaku sesudah restart.
- **Full auto sesudah update**: panel auto-update menulis game baru dan
  game yang sedang live **hot-reload** di proses yang sama — ffmpeg/RTMP
  tidak putus, state (pelanggan, uang, level) dilanjutkan, tanpa restart
  manual. Bila hot-reload tidak terkonfirmasi 30 detik, panel me-restart
  game sekali sebagai cadangan.
- Chat live: pesan menu seperti **BAKSO NATAL** dikenali dalam berbagai
  format (huruf besar, emoji, tanda baca) dan banner pesanan langsung
  tampil. Pembaca chat mengikuti live aktif dari handle channel bila
  video ID tersimpan sudah basi.
- TTS sapaan wajib suara Indonesia: espeak-ng voice `id` atau model
  Piper Indonesia; model bahasa lain tidak dipakai (klunting saja).

## Build dari source

```sh
cargo build --release
```

Tidak ada dependensi crate sama sekali — hanya standard library Rust.

## Batas jujur

- Terminal bukan PTY interaktif: perintah sekali jalan, program interaktif
  (vim, top, prompt) tidak cocok. Pakai SSH untuk itu.
- Auto-start bergantung hook `.sandbox/start.sh` benar-benar dijalankan
  penyedia saat server start (Altare: ya). Aplikasi yang tidak ditandai
  auto-start dan situs PHP non-WordPress tidak dijalankan otomatis
  (situs PHP menyala saat pertama dibuka). Backup Telegram terjadwal
  jalan selama panel jalan.
- Satu port publik: semua situs berbagi port panel lewat `/s/nama/` atau
  Host/domain. HTTPS diserahkan ke tunnel/reverse proxy di depannya.
- Backup Telegram memakai `curl` + `tar` di server (dipasang install.sh).
- Bot WA PERCOBAAN sampai nomor benar-benar tertaut di sandbox:
  koneksi WhatsApp butuh WebSocket keluar (wss) yang tidak diblokir
  jaringan; bila putus, panel menampilkan kode putusnya. Sesi yang
  disimpan bot di dalam source sendiri (bukan `HOZIN_WA_SESSION`)
  tidak ikut perlindungan folder sesi panel dan tidak ikut backup.
- Panel berjalan sebagai root dan memang memberi akses penuh ke server —
  jaga passwordnya, jangan bagikan alamat panel ke orang lain.

## Lisensi

MIT — lihat [LICENSE](LICENSE).
