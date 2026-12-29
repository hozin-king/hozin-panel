#!/usr/bin/env python3
"""Warung Bakso Live — live interaktif YouTube Shorts.

Tajam stabil: render langsung keluaran 720x1280 30fps, bitrate adaptif
500-2200k (mulai 2200k, TIDAK pernah naik di atas itu; turun bertingkat
bila speed ffmpeg tidak berkelanjutan supaya tidak buffering),
keyframe 2 detik, kunci file satu
instance, proses yatim dibersihkan sebelum start, watchdog restart ffmpeg dengan
backoff (tidak beruntun) bila mati/stall.
RAM ditukar untuk CPU: siklus frame latar animasi, sprite pelanggan semua
varian, teks, audio/TTS di-cache di RAM dengan budget dari kuota cgroup
(target total pemakaian <=70% kuota, cadangan aman, eviksi otomatis bila
pemakaian naik) supaya render per frame tinggal menyalin + menempel.
- Ada YT_STREAM_KEY dan/atau server+key TikTok -> live RTMP. Bila
  keduanya ada, SATU render + SATU encode dikirim ke YouTube+TikTok
  sekaligus lewat tee muxer ffmpeg (bukan render/encode dua kali).
- Tanpa key          -> mode demo, menghasilkan pratinjau.mp4 (15 detik).
- Live web publik /live: HLS fMP4 540x960 30fps veryfast maks 550k
  + AAC 48k dari render yang sama, disajikan panel tanpa login.
  Audit v1.0.54: 720p ultrafast 1500k + RTMP 2500k menjenuhkan
  uplink sandbox (~3,3Mbps) -> web buffering terus dan poster
  kecil terlihat burik; 540p veryfast 850k terukur lebih tajam
  (SSIM 0,9696 vs 0,9686 pada lebar tampil 430px) dengan bitrate
  43% lebih kecil, jadi total RTMP+web muat di uplink.
Audit CPU v1.0.55 (panel Kas 98,1% dari kuota 1,25 core, RAM baru
648MB/4GB): render Python 60fps +-9ms/frame + encode RTMP superfast
720p60 + encode web veryfast 540p30 menumpuk melewati kuota ->
buffering/patah. Sekarang 30fps unik (animasi tetap waktu nyata,
bitrate sama = tiap frame lebih tajam, SSIM main terukur 0,992),
konversi warna ffmpeg sekali sebelum split RTMP/web (encode gabungan
-23% CPU, SSIM sama), dan RAM dipakai penuh untuk cache sprite/teks/
HUD/TTS (alokasi sprite dinaikkan, varian sprite dikuantisasi kasar
supaya tidak resize berulang). Preset ultrafast ditolak: SSIM main
turun 0,992->0,984 dan web 0,968->0,933 (burik).
Audit black screen v1.0.57: playlist HLS sandbox kembali ke seg_00000
sesudah update = sesi ffmpeg/game restart, celahnya terlihat hitam di
penonton. Sekarang exception event/render tidak mematikan proses,
frame hitam diganti frame bagus terakhir/frame darurat berwarna,
pacer disemai frame sebelum ffmpeg mulai, penurunan bitrate adaptif
tidak restart untuk speed rendah sesaat, hot-reload gagal tidak
membunuh live (panel tidak restart selama pratinjau segar), dan
halaman web menampilkan gambar terakhir di atas video selama
menyambung ulang. SESSION_VERSION tetap 7 supaya update dari
v1.0.56 hot-reload tanpa restart game/live.
v1.0.58: running LED nama channel (@handle panel) di bawah papan
Ruko Sendiri dengan lampu kelap-kelip, dan transisi animasi saat
update game hot-reload (crossfade frame lama -> scene baru + sapuan
cahaya + pil "Warung diperbarui") supaya pergantian versi terlihat
mulus, bukan lompat mendadak. HUD atas: tiga pil diukur lebar
aslinya dan disusun dengan celah (font turun bila angka membesar),
nama leaderboard dipotong menurut lebar teks terukur -- tidak ada
lagi teks bertumpuk. SESSION_VERSION tetap 7.
Audit ramai v1.0.60 (simulasi 120 order + 240 komentar/40 detik):
antrean tampil mentok 6 dan komentar biasa merebut tempatnya,
sehingga hampir semua pesanan banjir tidak pernah jadi pelanggan
(banner tampil, tapi tidak dilayani). Sekarang pesanan yang belum
muat masuk daftar tunggu FIFO maks 200 (tersimpan di state, naik
otomatis saat tempat kosong, nomor tunggu tampil di banner/HUD),
komentar tanpa pesanan tidak merebut antrean saat ramai, layanan
dipercepat saat antrean+daftar tunggu panjang, dan detektor frame
hitam memakai reduce() C yang jauh lebih murah daripada resize
penuh tiap frame. SESSION_VERSION tetap 7 (hot-reload).
v1.0.61: mode Uji Ramai dari panel -- live asli langsung sangat
ramai sementara (pelanggan contoh berlabel "(uji)" duduk + antre +
daftar tunggu, pil MODE UJI RAMAI tampil di layar, mati otomatis
10 menit atau dimatikan dari panel). Pelanggan uji TIDAK menyentuh
data asli: uang/terlayani/level/stok tidak berubah, tidak ada poin,
catatan pesanan, atau baris database penonton, dan tidak masuk
state tersimpan (restart saat uji = uji hilang, data asli utuh).
Pesanan penonton asli didahulukan dari daftar tunggu uji.
SESSION_VERSION tetap 7 (hot-reload; event panel memakai jalur
teks Panel yang juga dikenali handler lama).
v1.0.62: panel menghidupkan mode Uji Ramai otomatis SEKALI tiap
versi panel baru masuk (penanda versi persisten di panel, jadi
restart panel/game tidak mengulanginya dan tombol Matikan Uji
Ramai tetap menang), supaya Kas langsung melihat live sangat
ramai sesudah update tanpa mencari tombol. Tetap mati otomatis
10 menit dan data asli tetap tidak disentuh pelanggan uji.
SESSION_VERSION tetap 7 (hot-reload).
v1.0.64 audit burik (frame ramai Natal asli 12 detik, encode 1 core):
pengaturan lama superfast/zerolatency/Main 2500k VBV 1 detik SSIM
0,931; salju + teks kecil rakus bitrate dan zerolatency membuang
lookahead. Sekarang veryfast/tune animation/High 2800k VBV 1,5 detik
+ rc-lookahead 10 + aq-mode 3: SSIM 0,952. Bitrate web diturunkan
850k -> 550k supaya total uplink tetap sama (~3,49Mbps dengan audio),
preset web tetap veryfast/animation (SSIM540 0,864). Encode gabungan
terukur 53,4% -> 64,5% satu core (kuota sandbox 1,25 core; render
tetap cache RAM), jadi lebih tajam tanpa menaikkan total bitrate.
Upscale 1080 ditolak: CPU 57,1% core hanya untuk main dan SSIM
turun 0,940 pada bitrate sama. Warna dikunci BT.709 limited range.
Pembaca chat: supervisor kesehatan untuk pytchat + Innertube,
reconnect otomatis bila keduanya tidak sukses >45 detik atau sesi
20 detik tanpa satu pun sukses, kandidat video ID deteksi handle dan
tersimpan digilir bila satu gagal, deteksi live ulang tiap 15 detik
mengikuti live baru, dan pembaca tetap start walau tujuan live hanya
TikTok. SESSION_VERSION 7 -> 8: restart game sekali sesudah update
v1.0.65 darurat stabil: di sandbox Kas v1.0.64 burik+patah+buffering
saat Uji Ramai. Audit: render ramai 13,7ms/frame (41% satu core) +
encode ganda veryfast 2800k+550k speed 1,38x di 1 core (72% core) =
melewati kuota 1,25 core; total uplink 3,49Mbps di atas teramati
~3,3Mbps. Sekarang SATU profil ringan: main superfast/animation/High
2200k VBV 1 detik rc-lookahead 0 aq-mode 1 audio 64k, web superfast
540x960 maks 400k skala bilinear, total maks ~2,71Mbps; encode ganda
terukur speed ~1,97x di 1 core. Adaptif turun lebih cepat
(<0,85x 5 statistik / <0,65x 2 statistik, jeda 20 detik). Uji Ramai
tidak lagi hidup otomatis tiap update (manual saja) dan banner
pesanan uji tidak menimpa banner chat penonton asli. Pembaca chat:
konteks Innertube dari halaman, cookie SOCS, deteksi live dua URL,
stiker berbayar + emoji terbaca, log judul halaman bila continuation
gagal. SESSION_VERSION 8 -> 9: restart game sekali sesudah update
supaya encoder + pembaca chat baru aktif, state dilanjutkan.
supaya encoder + pembaca chat baru benar-benar aktif (hot-reload
scene saja tidak mengganti ffmpeg/thread chat lama); state lanjut.
v1.0.68 darurat buffering: sesudah v1.0.67 live Kas MASIH buffering
terus (screenshot 21:41, antre 1, tidak ramai). Audit: profil v1.0.65
(30fps superfast 2200k threads=1 + web 540x960 superfast 400k selalu
encode walau tanpa penonton web) diukur di VM cepat, tetapi CPU
sandbox Kas jauh lebih lambat + panel/WordPress/MariaDB/chat/TTS
berbagi kuota 1,25 core; total uplink 2,71Mbps dekat batas teramati
~3,3Mbps; dan adaptif me-restart ffmpeg tiap speed <0,85x 5 statistik
(jeda 20 dtk) = celah ingest berulang = buffering, padahal menurunkan
bitrate hampir tidak mengurangi CPU encode. Sekarang: 24fps unik
(render+encode -20%), main superfast 1600k threads=2, web 360x640
24fps ultrafast 250k, total maks ~1,96Mbps, rtmp_buffer 1000ms,
adaptif hanya restart bila speed <0,6x 10 statistik berturut dengan
jeda 180 dtk. SSIM lokal frame ramai: superfast 1500k/24fps 0,914
vs 2200k/30fps 0,934 — sedikit lebih lunak tetapi stabil; stabil
1600k lebih tajam di penonton daripada 2200k yang buffering.
SESSION_VERSION 10->11.
v1.0.67 darurat chat: di sandbox Kas komentar live tetap tidak
terdeteksi meski halaman publik terbaca dari luar -- pembaca lama
bergantung halaman HTML live_chat + pytchat yang dari IP datacenter
sandbox bisa diblokir/dialihkan YouTube tanpa continuation.
Sekarang tiga pembaca paralel: (1) Innertube API murni tanpa HTML
(navigation/resolve_url untuk deteksi live dari handle, next untuk
continuation liveChatRenderer, get_live_chat polling), (2) halaman
live_chat lama, (3) pytchat; dedupe ID mencegah dobel. Status chat
(video, pembaca sehat, polling/pesan terakhir, error terakhir)
tersedia di 127.0.0.1:8765/chat-status.json dan ditampilkan panel,
jadi kegagalan sandbox terlihat, bukan diam. SESSION_VERSION 9->10.
v1.0.85 NPC adaptif (minta Kas 27 Des 2026, screenshot live ramai
pelanggan uji + penonton asli): penonton asli aktif >= 6 (tampil +
daftar tunggu + aktif chat 2 menit terakhir, dihitung per orang)
-> NPC dimatikan: pelanggan uji/contoh dan NPC biasa pulang jalan
keluar, daftar tunggu contoh dibuang, mode Uji Ramai jeda (durasi
tidak hangus), tempat penuh untuk orang asli. Sepi lagi (asli
<= 2 selama 45 detik berturut) -> NPC hidup lagi dan Uji Ramai
yang tadi jeda lanjut mengisi. Ambang beda (6 mati / 2 hidup)
supaya tidak kedip-kedip di batas. SESSION_VERSION tetap 16
(hot-reload, live tidak restart).
v1.0.85 chat hemat CPU (log Kas 27 Des: pytchat reconnect tiap
2 detik membebani, video ID berpindah, speed live membaik 1,00x
di v1.0.84): pytchat gagal cepat beruntun memakai backoff
2->5->10->20->40->60 detik, error invalid/tidak live atau 5x
gagal cepat = pytchat dimatikan untuk video itu (Innertube API +
halaman tetap membaca chat, live tidak berhenti). Pembaca
Innertube juga backoff 5->60 detik. Video ID baru dari deteksi
harus terlihat 2x berturut sebelum sesi chat pindah, supaya
deteksi berkedip tidak me-restart pembaca berulang.
v1.0.86 backsound hanya lagu Kas (minta Kas 27 Des 2026 sesudah
live Tahun Baru bunyi melodi sintesis, bukan backsound-nya):
event musiman tidak lagi mengganti musik; Natal/Tahun Baru/event
lain tetap memakai backsound Kas yang sama, melodi sintesis event
dan musik sintesis cadangan dihapus. Berkas backsound Kas gagal
dibaca = musik diam, bukan diganti melodi lain. SESSION_VERSION
16 -> 17 supaya sesi audio lama restart sekali sesudah update dan
melodi sintesis yang sedang bunyi benar-benar berhenti.
v1.0.87 popup subscriber baru (minta Kas 27 Des 2026): popup
tampil TOTAL tepat 3,0 detik sudah termasuk animasi muncul
(0,4 detik meluncur naik) dan animasi menghilang (0,4 detik
meluncur turun di akhir), jadi diam penuhnya 2,2 detik di
tengah. Berlaku untuk event subscribe YouTube dan follow
TikTok, tunggal maupun gabungan massal; popup langsung tampil
memotong banner lain (banner lama antre sesudahnya), bukan
menunggu giliran. Subscriber baru berikutnya LANGSUNG menimpa
popup subscriber sebelumnya: popup lama dibuang (tidak antre,
tidak diputar ulang), timer 3,0 detik mulai lagi dari nol untuk
nama terbaru, dan popup subscriber yang sempat antre juga
dibuang supaya tidak ada tumpukan popup basi. Popup hanya
SEKALI per orang selamanya (minta Kas): penanda persisten di
tabel sub_popup_shown database penonton (tidak ikut terhapus
prune retensi), unsubscribe TIDAK mereset penanda, jadi
unsubscribe lalu subscribe lagi tidak memunculkan popup lagi.
Subscribe massal: yang dihitung/ditampilkan hanya orang yang
belum pernah popup; bila semua sudah pernah, tidak ada popup.
Like juga popup yang sama persis (susulan Kas): total 3,0
detik termasuk animasi masuk+keluar, like baru langsung
menimpa popup sebelumnya (popup lama dibuang), dan hanya
sekali per orang selamanya -- unlike lalu like lagi tidak
ditampilkan lagi. Penanda like terpisah dari penanda
subscriber (orang yang sama boleh popup like sekali DAN
popup subscriber sekali). Popup like/subscriber/follower
saling menimpa: yang terbaru menang, yang lama dibuang.
SESSION_VERSION tetap 17 (hot-reload).
v1.0.88 Bot Chat gaya Nightbot (minta Kas 27 Des 2026: "buatkan
aja dulu tapi jangan langsung aktif"): mesin bot + pengaturan
panel dibuat, DEFAULT MATI (BAKSO_BOT_ENABLED kosong/0) dan tidak
pernah hidup sendiri sesudah update/restart. Hanya sakelar panel
yang dicentang Kas yang menghidupkannya. Saat hidup: sambutan
penonton, perintah !help/!menu/!harga/!pesan/!poin/!antre +
perintah custom panel, filter spam (pesan sama beruntun/link/
huruf kapital berlebihan diabaikan sementara + peringatan sekali),
pengingat berkala. Jawaban tampil banner live + log; posting ke
chat YouTube BELUM tersambung (butuh OAuth akun bot terpisah).
v1.0.91: render TETAP 20fps (minta Kas: jangan diturunkan, sinkronkan
pacing-nya). Pacer slot absolut hanya mengirim frame unik, timestamp
ffmpeg mengikuti jam dinding (setpts RTCTIME) dan filter fps=20 mengisi
slot kosong, jadi speed menetap 1,00x walau render sesaat <20fps.
SESSION_VERSION 19 (sesi baru hanya saat Warung Bakso start berikutnya;
yang sudah aktif tidak ditimpa panel).
v1.0.92: gerakan+suara patah-patah (Kas 27 Des 13:31). Sebab: timestamp
audio RTCTIME dari waktu TIBA chunk di ffmpeg -- jitter antre CPU jadi
celah/tumpuk sampel yang dipaksa aresample async (suara patah), dan
frame unik tidak teratur + PTS waktu tiba membuat fps filter
menduplikat/membuang tidak merata (gerakan patah). Sekarang: audio PTS
dari jumlah sampel (kontinu, mixer pacing wallclock), pacer mengirim
TIAP slot 20fps (duplikat frame terakhir bila render belum unik) dengan
PTS video RTCTIME dikuantisasi ke grid slot terdekat, jadi duplikat
merata di grid dan media time tetap = waktu nyata (speed 1,00x, live
tidak tertinggal). CPU dipangkas tanpa menurunkan render/resolusi/fps/
bitrate: x264 main threads 2->1 + aq-mode 1->0 (benchmark 1 core
encode 3,72x -> 4,91x bersama web sekunder 270x480 6fps), kanvas
frame RGB (tanpa convert RGBA->RGB tiap frame, teks paste-mask),
chunk mixer audio 512->1024 sampel. SESSION_VERSION 20: pacing baru
berlaku saat Warung Bakso start berikutnya; yang aktif tidak ditimpa
panel (restart Warung Bakso sekali dari panel untuk menerapkannya).
v1.0.93: log Kas membuktikan sesi aktif masih pacing v1.0.91
(speed 1,00x tetapi slot terlewat + duplikat naik, suara rusak)
karena panel mempertahankan proses lama dan kode sesi v1.0.92 tidak
pernah ditulis. Sekarang panel menerapkan kode sesi baru SEKALI
secara terkendali (restart Warung Bakso cepat, satu instance, state
lanjut, penanda anti-loop), bukan menunggu start berikutnya tanpa
batas. Headroom CPU ditambah tanpa menurunkan render/resolusi/fps/
bitrate: encode utama ultrafast/animation (benchmark 1 core +21%
vs superfast, SSIM uji setara), chunk audio kembali 512 sampel,
decode backsound di-cache PCM di disk supaya restart penerapan
cepat, dan cek hot-reload memakai mtime/ukuran sebelum hash.
SESSION_VERSION 21.
Freeze gerakan padahal suara benar ditutup: encode JPEG pratinjau
tidak lagi memegang lock render (render tidak pernah menunggu
pratinjau), frame unik/pacer diawasi (render gagal beruntun =
frame darurat beranimasi lalu restart bersih terbatas; pacer
terblokir >8 detik = restart sesi ffmpeg), dan denyut status
melaporkan umur frame unik supaya panel bisa membedakan freeze
dari live sehat.
Event musiman otomatis WIB: Natal, Tahun Baru, Ramadan, Idulfitri,
HUT RI, Halloween, Imlek (dekorasi, menu, kostum, efek).
v1.0.101 (paket Muse Tahap 1, audit v1.0.100): T18 kind=bot_config
dari panel kini benar-benar diteruskan Handler.do_POST ke Scene/BOT
live (nyala/mati berlaku tanpa restart game sesudah versi ini aktif;
status BOT juga diteruskan saat hot-reload, tidak balik ke env lama),
kind tidak dikenal dibalas 400 (bukan ok:true palsu). T16 perintah
harga hanya badge OWNER / channel_id pemilik terkonfigurasi / TikTok
unique_id; nama tampil mirip handle tanpa badge ditolak. Menu dinamis
chat dibatasi 50, yang tertua dieviksi. SESSION_VERSION 27 -> 28:
handler HTTP lama tidak ikut hot-reload, jadi restart game SEKALI
sesudah update supaya handler baru aktif; sesudah itu sakelar bot
panel berlaku langsung di live. Aturan mutlak tidak berubah: render
720x1280/20fps/bitrate tetap, backsound hanya Kas (gagal=diam), Bot
Chat DEFAULT MATI dan tidak aktif otomatis sesudah update/restart,
popup tepat 3,0 detik sekali per orang, NPC hysteresis >=6 mati
<=2 selama 45 detik hidup.
v1.0.107 Penggemar Teratas (minta Kas, screenshot YouTube
"Penggemar teratas" @handle + XP): daftar top50 + XP resmi
YouTube TIDAK tersedia via API resmi/Innertube tanpa login, jadi
angka XP resmi tidak pernah dikarang/ditampilkan. Yang bisa:
(1) badge mahkota peringkat #1-#3 resmi YouTube yang ikut di
authorBadges payload chat Innertube kini diparse (selain OWNER,
tanpa salah tangkap member/moderator/owner), diteruskan sebagai
identity["fan_rank"] ke event penonton dan dicatat di
CHAT_STATUS["crowns"] (nama/handle, rank, waktu terakhir
terlihat; hanya terlihat saat orangnya chat, bisa basi);
(2) daftar penggemar teratas versi panel top 10 nama/@handle +
poin SQLite penonton diterbitkan ke CHAT_STATUS["top_fans"]
menumpang refresh leaderboard ter-throttle yang ada (satu query
top(10), papan live tetap top3, labelnya "Penggemar Teratas").
Poin panel bukan XP resmi YouTube. SESSION_VERSION 30 -> 31:
parser chat di thread Innertube lama tidak ikut hot-reload,
jadi restart game SEKALI sesudah update supaya badge mahkota
mulai terbaca; sesudah itu tidak ada restart tambahan.
Aturan mutlak tidak berubah: render 720x1280/20fps, audio
128k, backsound hanya Kas (gagal=diam), Bot Chat default MATI,
popup tepat 3,0 detik sekali per orang, NPC adaptif
>=6/<=2 45 dtk, Hujan ASMR live kedua, QR Saweria, hook
penonton.
v1.0.117 sinkronisasi otomatis video live terbaru (minta Kas
27 Des 2026, screenshot panel masih menunjuk video lama): chat,
penonton, mahkota Penggemar Teratas selalu mengikuti live yang
BENAR-BENAR sedang live / paling baru di @handle. Deteksi
@handle/live tiap 5 detik (dulu 15), tiap kandidat diverifikasi
lewat Innertube player (videoDetails.isLive +
liveBroadcastDetails.startTimestamp, tanpa login; terbukti dari
VM 27 Des: live Kas sekarang isLive=True + startTimestamp,
live sebelumnya isLive kosong/LIVE_STREAM_OFFLINE). Aturan
pilih: live terverifikasi dengan waktu mulai paling baru menang;
video tersimpan manual hanya cadangan bila deteksi kosong dan
ia masih live; live yang sudah berakhir tidak pernah dipilih
selama ada kandidat lain / deteksi bisa diulang. Selama sesi:
live sekarang berakhir -> langsung lepas dan cari live terbaru
(tanpa menunggu 2x deteksi); live lain yang LEBIH BARU terlihat
2x berturut (10 detik) -> pindah; live lain yang lebih tua
(mis. Hujan ASMR mulai duluan, @handle/live berkedip ke sana)
tidak menarik chat pergi dari live utama yang lebih baru.
Status sinkron (tersinkron/mencari, video terdeteksi, live
sejak, terakhir dicek) masuk CHAT_STATUS dan ditampilkan panel.
SESSION_VERSION 32 -> 33.
v1.0.139 delay maksimal 3 detik (Kas 27 Des 21:36, debug
latency 10,93 detik): jalur panel dipangkas tanpa menurunkan
render 720x1280/20fps -- keyframe/GOP 2 -> 1 detik, VBV
1,5 -> 1,0 detik, fifo tee 90 -> 30 paket (maks ~0,5 detik
media pada 20 video + ~43 audio pkt/dtk), rtmp_buffer
200 -> 100ms, recovery tee 1 -> 0,5 detik, flush/muxdelay 0.
Pembaca chat API tunggu maks 0,3 detik, halaman maks 0,5
detik, backoff awal 1 detik, deteksi live tiap 2 detik, dan
umur event antrean dicatat ke status/log bila >1 detik.
Target total <=3 detik hanya realistis bila YouTube Studio
memakai Ultra-low latency + RTMP (bukan HLS/4K manual);
panel tidak bisa memaksa setelan Studio itu. SESSION 38->39
+ SESSION_APPLY_SEGERA: encoder baru aktif lewat satu restart
cepat terkendali, bukan ditunda tanpa batas.
Stream key hanya dari env, tidak pernah ditulis ke log.
"""
import array, fcntl, hashlib, importlib.util, io, json, math, os, queue, random, re, shutil, signal, sqlite3, struct, subprocess, sys, threading, time, wave
from datetime import date, datetime, timedelta, timezone
import urllib.request
from collections import OrderedDict
from http.server import BaseHTTPRequestHandler, HTTPServer

W, H, FPS = 720, 1280, 20  # v1.0.91: render tidak diturunkan (Kas 27 Des); pacing disinkronkan ke jam dinding, bukan fps dipotong
SESSION_VERSION = 74  # v1.0.183 papan stok/ruko di belakang karakter: gambar-ulang papan paling akhir v180 dihapus, orang lewat menutupi papan (bukan sebaliknya); label pembantu/pelanggan digeser bila menabrak papan/LED. Basis v1.0.182.
# SESSION_APPLY_SEGERA = 1  # v1.0.150 encoder kualitas gambar harus aktif segera; v1.0.149 egress adaptif harus aktif segera; v1.0.148 QR Saweria harus aktif segera; v1.0.147 gabungan menu + aksi Hujan async harus aktif segera; v1.0.146 menu Bakso Beranak + batas harga Jumbo harus aktif segera; v1.0.143 menu Bakso Pedas/Mercon harus aktif segera; v1.0.142 gabungan level/bangunan + suara Hujan harus aktif segera lewat handover/restart terkendali v1.0.139; v1.0.139 encoder delay baru harus aktif segera, bukan ditunda; v1.0.137 gabungan: panel menerapkan sesi ini SEKALI walau denyut segar (restart cepat terkendali), karena supervisor chat lama tidak ikut hot-reload dan penundaan tanpa batas membuat perbaikan chat v1.0.134/135 tidak pernah aktif di live yang sehat. Hapus penanda ini di versi berikutnya bila tidak ada perbaikan thread-lama yang mendesak.
# v1.0.87: popup subscriber/follower baru TOTAL 3,0 detik
# termasuk animasi masuk+keluar (minta Kas: "3 detik itu semua
# sudah dihitung sama pop up muncul dan pop up menghilangnya").
SUB_POPUP_TOTAL = 3.0
SUB_POPUP_IN = 0.4
SUB_POPUP_OUT = 0.4
# Popup like/subscribe/follow: aturan sama persis.
POPUP_KINDS = ("like", "subscribe", "follow")
# v1.0.176 KUNCI TOTAL portrait full (Kas: full panjang portrait
# saja): output SELALU 720x1280, game native full lebar tanpa
# scale/crop/stretch/pad, dagu atas 80px + dagu bawah 96px
# overlay transparan di atas game. Tidak ada sakelar, env, atau
# konfigurasi yang bisa mengubah dimensi/komposisi ini.
OUT_W, OUT_H = 720, 1280
PORTRAIT_FULL = True
# v1.0.139 profil delay panel: angka ini dipakai ffmpeg_cmd,
# log sesi, dan uji regresi. Target total <=3 detik tetap
# bergantung Ultra-low latency YouTube Studio + jaringan.
DELAY_TARGET_DETIK = 3.0
KEYFRAME_DETIK = 1
VBV_DETIK = 1.0
FIFO_QUEUE_PACKETS = 30
RTMP_BUFFER_MS = 100
# v1.0.150 kualitas gambar pada bitrate/egress yang sama.
# Benchmark frame game 720x1280/20fps 8 detik, 1000k, GOP/VBV
# 1 detik: ultrafast/AQ0 PSNR 28,62 SSIM 0,8938; veryfast/
# animation/AQ2 PSNR 31,62 SSIM 0,9486 dan QR tetap terdekode
# sesudah frame diperkecil separuh (ultrafast gagal). CPU encode
# lokal 0,20 -> 0,27 core; fallback adaptif di bawah menurunkan
# preset bila speed/write/frame membuktikan CPU sandbox tidak kuat.
ENCODER_PRESETS = ("superfast", "ultrafast")  # v1.0.153 CPU seminim mungkin: superfast SSIM 0,9344 terukur (veryfast 0,9486 CPU 0,27 core), fallback ultrafast
ENCODER_X264_PARAMS = ("aq-mode=2:aq-strength=0.8:psy-rd=0.6:"
                       "deblock=-1,-1")
CHAT_API_POLL_MAX_DETIK = 0.3
CHAT_PAGE_POLL_MAX_DETIK = 0.5
STALL_TIMEOUT = float(os.environ.get("BAKSO_STALL_TIMEOUT", "20"))
KEY = os.environ.get("YT_STREAM_KEY", "").strip()
# TikTok LIVE: server RTMP + stream key dari TikTok LIVE Studio /
# Cast to PC (key bisa berganti tiap sesi live), username untuk
# membaca chat/gift. Semua hanya dari env panel, tidak masuk log.
TIKTOK_SERVER = os.environ.get("TIKTOK_RTMP_SERVER", "").strip()
TIKTOK_KEY = os.environ.get("TIKTOK_STREAM_KEY", "").strip()
TIKTOK_USER = os.environ.get("TIKTOK_USERNAME", "").strip().lstrip("@")
# ---------- Bot Chat gaya Nightbot (v1.0.88, DEFAULT MATI) ----------
# Tidak aktif kecuali panel mengirim BAKSO_BOT_ENABLED=1 sesudah
# Kas sendiri mencentang sakelarnya. Update/restart tidak pernah
# menghidupkan bot. Konfigurasi bisa diganti hot-reload lewat
# event panel kind="bot_config" tanpa restart live.
def _bot_bool(v, default=False):
    if isinstance(v, bool):
        return v
    if v is None:
        return default
    return str(v).strip().lower() in ("1", "true", "on", "ya", "yes")
def _bot_commands_parse(text):
    """Perintah custom panel: satu baris "!kata=jawaban"."""
    out = {}
    for line in str(text or "").replace("\\n", "\n").splitlines():
        if "=" not in line:
            continue
        cmd, ans = line.split("=", 1)
        cmd = re.sub(r"[^0-9a-z_]", "", cmd.strip().lower().lstrip("!"))
        ans = " ".join(ans.split())[:180]
        if cmd and ans and len(out) < 30:
            out[cmd] = ans
    return out
BOT = {
    "enabled": _bot_bool(os.environ.get("BAKSO_BOT_ENABLED"), False),
    "welcome": _bot_bool(os.environ.get("BAKSO_BOT_WELCOME"), True),
    "commands": _bot_bool(os.environ.get("BAKSO_BOT_COMMANDS"), True),
    "spam": _bot_bool(os.environ.get("BAKSO_BOT_SPAM"), True),
    "timer_mins": max(0, min(120, int(os.environ.get(
        "BAKSO_BOT_TIMER_MINS", "0") or 0) if str(os.environ.get(
        "BAKSO_BOT_TIMER_MINS", "0")).strip().isdigit() else 0)),
    "welcome_text": (os.environ.get("BAKSO_BOT_WELCOME_TEXT", "").strip()
                     or "Selamat datang {nama}! Ketik nama menu untuk pesan, !help untuk perintah."),
    "timer_text": (os.environ.get("BAKSO_BOT_TIMER_TEXT", "").strip()
                   or "Ketik nama menu untuk pesan • !menu daftar menu • LIKE & subscribe ya!"),
    "custom": _bot_commands_parse(os.environ.get("BAKSO_BOT_CUSTOM", "")),
}
def bot_apply_config(cfg):
    """Terapkan konfigurasi bot dari panel (hot-reload)."""
    if not isinstance(cfg, dict):
        return
    if "enabled" in cfg:
        BOT["enabled"] = _bot_bool(cfg.get("enabled"), False)
    for k in ("welcome", "commands", "spam"):
        if k in cfg:
            BOT[k] = _bot_bool(cfg.get(k), True)
    if "timer_mins" in cfg:
        try:
            BOT["timer_mins"] = max(0, min(120, int(cfg.get("timer_mins") or 0)))
        except (TypeError, ValueError):
            BOT["timer_mins"] = 0
    for k in ("welcome_text", "timer_text"):
        if cfg.get(k):
            BOT[k] = " ".join(str(cfg[k]).split())[:220]
    if "custom" in cfg:
        BOT["custom"] = _bot_commands_parse(cfg.get("custom"))
    print("bot chat: " + ("AKTIF (dihidupkan dari panel)" if BOT["enabled"]
          else "MATI (default/dimatikan dari panel)"), flush=True)
def _rtmp_join(server, key):
    server = (server or "").strip().rstrip("/")
    key = (key or "").strip().lstrip("/")
    if not server or not key:
        return ""
    if not re.match(r"rtmps?://[^\s]+$", server):
        return ""
    return f"{server}/{key}"
_KAKI_KARANTINA_SAMPAI = [0.0]
_FFMPEG_LOG_LAST = {}  # v1.0.152 sesi racun: hanya tujuan pertama
def live_destinations():
    """[(nama, url_rtmp)] tujuan live aktif (multi stream key dari
    panel). URL mengandung stream key: hanya untuk argumen ffmpeg,
    tidak pernah dicatat ke log. Env lama YouTube/TikTok tetap
    diterima sebagai cadangan."""
    out = []
    try:
        for d in json.loads(os.environ.get("BAKSO_LIVE_DESTINATIONS", "[]")):
            url = _rtmp_join(d.get("server") or "", d.get("key") or "")
            # Dedupe URL persis: dua koneksi stream key sama saling
            # menendang di ingest (layar hitam) walau render normal.
            if url and all(url != u for _n, u in out):
                out.append(((d.get("name") or "Tujuan")[:32], url))
    except Exception:
        out = []
    if out:
        if len(out) > 1 and time.monotonic() < _KAKI_KARANTINA_SAMPAI[0]:
            return out[:1]
        return out
    if KEY:
        out.append(("YouTube", f"rtmp://a.rtmp.youtube.com/live2/{KEY}"))
    tt = _rtmp_join(TIKTOK_SERVER, TIKTOK_KEY)
    if tt:
        out.append(("TikTok", tt))
    return out
def extract_video_id(value):
    """Terima URL watch/youtu.be/live/shorts atau ID polos -> video ID.

    Video ID YouTube tepat 11 karakter. Nilai lain (mis. 16 karakter dari
    salinan yang salah) dianggap invalid -> "" supaya deteksi otomatis
    handle yang jalan, bukan pytchat error/traceback."""
    v = (value or "").strip()
    m = re.search(r"(?:[?&]v=|youtu\.be/|/live/|/shorts/|/embed/)([A-Za-z0-9_-]{11})(?![A-Za-z0-9_-])", v)
    if m: return m.group(1)
    return v if re.fullmatch(r"[A-Za-z0-9_-]{11}", v) else ""
_RAW_VIDEO_ID = os.environ.get("YT_VIDEO_ID", "").strip()
VIDEO_ID = extract_video_id(_RAW_VIDEO_ID)
if _RAW_VIDEO_ID and not VIDEO_ID:
    print("URL/ID live tidak valid (video ID harus 11 karakter); diabaikan, "
          "deteksi otomatis dari handle channel.", flush=True)
HANDLE = os.environ.get("YT_HANDLE", "hozinwate").strip().lstrip("@") or "hozinwate"
# QR donasi Saweria: HANYA link publik (saweria.co/<username>) yang
# di-encode. Token/stream key tersimpan dipakai server-side untuk
# mencari username dari widget Saweria; token tidak pernah masuk QR,
# log, atau layar.
SAWERIA_QR_DEFAULT_URL = "https://saweria.co/hozinking"
SAWERIA_QR_URL = (os.environ.get("SAWERIA_QR_URL", "").strip()
                  or SAWERIA_QR_DEFAULT_URL)
_SAWERIA_TOKEN = os.environ.get("SAWERIA_TOKEN", "").strip()
_SAWERIA_QR_FILE = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                "saweria-qr.txt")
_SAWERIA_RESERVED = ("widgets", "admin", "login", "register",
                     "overlay", "integrations", "tutorial", "faq",
                     "dashboard", "donations", "transactions", "users",
                     "auth", "api", "stream-key", "leaderboard",
                     "milestone", "alert", "qr", "vote", "running-text")
def _saweria_username_from_text(txt):
    # v1.0.129: halaman widget Saweria adalah aplikasi JS; username
    # bisa muncul sebagai JSON biasa, JSON ter-escape (\/), atau link
    # publik. Hanya field eksplisit kreator yang diterima dari JSON
    # generik supaya nama donatur di leaderboard tidak salah diambil.
    t = (txt or "").replace("\\/", "/")
    pats = (r'"(?:creator_username|streamer_username|owner_username)"'
            r'\s*:\s*"([A-Za-z0-9._-]{3,40})"',
            r'"user"\s*:\s*\{[^}]{0,300}?"username"\s*:\s*"'
            r'([A-Za-z0-9._-]{3,40})"',
            r'"username"\s*:\s*"([A-Za-z0-9._-]{3,40})"',
            r'saweria\.co/([A-Za-z0-9._-]{3,40})')
    for pat in pats:
        for m in re.finditer(pat, t):
            u = m.group(1)
            if u.lower() not in _SAWERIA_RESERVED:
                return u
    return ""
def _saweria_cari_username():
    """Cari username publik dari token tersimpan, server-side saja.
    Urutan: API backend widget (header stream-key, sama seperti
    widget OBS), lalu halaman widget qr/alert/leaderboard/milestone.
    Token tidak pernah masuk QR/log/layar."""
    import urllib.parse, urllib.request
    hdr = {"User-Agent": "Mozilla/5.0", "Accept": "application/json"}
    sumber = []
    for ep in ("milestone-progress", "vote", "leaderboard"):
        sumber.append((f"https://backend.saweria.co/widgets/{ep}",
                       dict(hdr, **{"stream-key": _SAWERIA_TOKEN})))
    for w in ("qr", "alert", "leaderboard", "milestone"):
        sumber.append(("https://saweria.co/widgets/" + w
                       + "?streamKey="
                       + urllib.parse.quote(_SAWERIA_TOKEN),
                       {"User-Agent": "Mozilla/5.0"}))
    for url, headers in sumber:
        try:
            req = urllib.request.Request(url, headers=headers)
            with urllib.request.urlopen(req, timeout=12) as r:
                txt = r.read(600000).decode("utf-8", "ignore")
            u = _saweria_username_from_text(txt)
            if u:
                return u
        except Exception:
            continue
    return ""
_SAWERIA_QR_THREAD = False
def _resolve_saweria_qr():
    """Tentukan URL QR: dari panel, cache file, atau token tersimpan.
    v1.0.129: bila pencarian gagal (mis. Saweria sesaat tidak bisa
    dihubungi saat game start) dicoba lagi berkala tiap 2 menit
    sampai ketemu -- sebelumnya sekali gagal QR tidak pernah tampil
    sampai game direstart, itu sebab QR Kas belum tampil."""
    global SAWERIA_QR_URL, _SAWERIA_QR_THREAD
    if SAWERIA_QR_URL:
        return
    try:
        with open(_SAWERIA_QR_FILE) as f:
            u = _saweria_username_from_text(f.read())
        if u:
            SAWERIA_QR_URL = f"https://saweria.co/{u}"
            return
    except OSError:
        pass
    if not _SAWERIA_TOKEN or _SAWERIA_QR_THREAD:
        return
    _SAWERIA_QR_THREAD = True
    def cari():
        global SAWERIA_QR_URL, _SAWERIA_QR_THREAD
        percobaan = 0
        while not SAWERIA_QR_URL:
            percobaan += 1
            u = _saweria_cari_username()
            if u:
                SAWERIA_QR_URL = f"https://saweria.co/{u}"
                try:
                    with open(_SAWERIA_QR_FILE, "w") as f:
                        f.write(u)
                except OSError:
                    pass
                print("QR Saweria aktif dari token tersimpan "
                      f"(saweria.co/{u}).", flush=True)
                break
            if percobaan == 1:
                print("QR Saweria: username belum ketemu dari token; "
                      "dicoba lagi tiap 2 menit. Isi username/link "
                      "Saweria di panel (Pasang Aplikasi > Donasi "
                      "Saweria) supaya QR langsung tampil.",
                      flush=True)
            time.sleep(120)
        _SAWERIA_QR_THREAD = False
    threading.Thread(target=cari, daemon=True).start()
AUDIO = os.environ.get("BACKSOUND", "backsound.mp3")
DEMO_SECONDS = int(os.environ.get("DEMO_SECONDS", "15"))

# ---------- event musiman otomatis (WIB Asia/Jakarta) ----------
# Tanggal selalu dihitung dalam WIB (UTC+7), bukan zona server sandbox
# yang biasanya UTC. BAKSO_EVENT_DATE=YYYY-MM-DD[THH:MM] atau
# BAKSO_EVENT=natal|tahunbaru|ramadan|idulfitri|hutri|halloween|imlek
# hanya untuk simulasi/tes tampilan.
WIB = timezone(timedelta(hours=7), "WIB")
_IMLEK = {2024:(2,10),2025:(1,29),2026:(2,17),2027:(2,6),2028:(1,26),
          2029:(2,13),2030:(2,3),2031:(1,23),2032:(2,11),2033:(1,31),
          2034:(2,19),2035:(2,8)}
SEASONAL_EVENTS = {
 "natal": {"title":"EVENT NATAL", "subtitle":"Selamat Natal! Ketik BAKSO NATAL",
           "banner":"Selamat Natal! Menu spesial Bakso Natal",
           "menu":("Bakso Natal",18000,"natal"), "color":(72,199,116),
           "shirts":[(214,64,52),(46,160,90),(250,240,224)]},
 "tahunbaru": {"title":"TAHUN BARU", "subtitle":"Selamat Tahun Baru! BAKSO TAHUN BARU",
           "banner":"Selamat Tahun Baru! Kembang api di warung",
           "menu":("Bakso Tahun Baru",20000,"tahunbaru"), "color":(255,210,70),
           "shirts":[(255,210,70),(168,102,230),(64,201,201)]},
 "ramadan": {"title":"RAMADAN", "subtitle":"Selamat berpuasa! Ketik TAKJIL",
           "banner":"Ramadan tiba! Menu takjil dan kolak tersedia",
           "menu":("Kolak Takjil",8000,"takjil"), "color":(72,199,180),
           "shirts":[(46,160,140),(250,240,224),(64,150,170)]},
 "idulfitri": {"title":"IDULFITRI", "subtitle":"Maaf lahir batin! Ketik KETUPAT",
           "banner":"Selamat Idulfitri! Bakso Ketupat spesial",
           "menu":("Bakso Ketupat",20000,"ketupat"), "color":(120,220,140),
           "shirts":[(46,180,110),(250,240,224),(255,210,70)]},
 "hutri": {"title":"HUT RI", "subtitle":"Dirgahayu RI! BAKSO MERAH PUTIH",
           "banner":"Dirgahayu Republik Indonesia! Merdeka!",
           "menu":("Bakso Merah Putih",17000,"merahputih"), "color":(240,70,60),
           "shirts":[(214,64,52),(250,250,250)]},
 "halloween": {"title":"HALLOWEEN", "subtitle":"Halloween! Ketik BAKSO LABU",
           "banner":"Halloween! Bakso Labu menyeramkan tapi enak",
           "menu":("Bakso Labu",16000,"labu"), "color":(245,140,40),
           "shirts":[(90,50,140),(245,140,40),(40,40,50)]},
 "imlek": {"title":"IMLEK", "subtitle":"Gong Xi Fa Cai! Ketik BAKSO HOKI",
           "banner":"Selamat Imlek! Bakso Hoki dan angpao",
           "menu":("Bakso Hoki",19000,"hoki"), "color":(240,60,50),
           "shirts":[(214,40,40),(255,190,60),(250,220,160)]},
}
def _islamic_date(y, m, d):
    """Kalender Islam tabular -> tanggal Gregorian. Penetapan resmi
    Indonesia bisa bergeser sehari; jendela event dibuat longgar."""
    jd = d + math.ceil(29.5 * (m - 1)) + (y - 1) * 354 + ((3 + 11 * y) // 30) + 1948439
    return date.fromordinal(jd - 1721425)
def _ramadan_eid(year):
    out=[]
    for hy in range(1440, 1480):
        r=_islamic_date(hy,9,1); e=_islamic_date(hy,10,1)
        if r.year==year or e.year==year: out.append((r,e))
    return out
def _now_wib():
    sim=os.environ.get("BAKSO_EVENT_DATE","").strip()
    if sim:
        try:
            d=datetime.fromisoformat(sim)
            return d.replace(tzinfo=WIB) if d.tzinfo is None else d.astimezone(WIB)
        except ValueError:
            pass
    return datetime.now(WIB)
def seasonal_event(now=None):
    """Event aktif menurut tanggal WIB, atau None. now boleh datetime
    aware/naive (naive dianggap WIB) untuk tes simulasi."""
    forced=os.environ.get("BAKSO_EVENT","").strip().lower()
    if forced in SEASONAL_EVENTS:
        return dict(SEASONAL_EVENTS[forced], key=forced)
    sim=os.environ.get("BAKSO_EVENT_DATE","").strip()
    if now is None and sim:
        try: now=datetime.fromisoformat(sim)
        except ValueError: now=None
    if now is None: now=datetime.now(WIB)
    elif now.tzinfo is not None: now=now.astimezone(WIB)
    d=now.date(); md=(d.month,d.day)
    def ev(k): return dict(SEASONAL_EVENTS[k], key=k)
    # Prioritas tumpang tindih: hari raya spesifik dulu.
    for r,e in _ramadan_eid(d.year):
        if e-timedelta(days=1) <= d <= e+timedelta(days=3): return ev("idulfitri")
    im0=_IMLEK.get(d.year)
    if im0 and d==date(d.year,im0[0],im0[1]): return ev("imlek")  # hari H Imlek menang dari malam Ramadan
    for r,e in _ramadan_eid(d.year):
        if r-timedelta(days=1) <= d < e-timedelta(days=1): return ev("ramadan")
    if md==(12,31) or md in ((1,1),(1,2)): return ev("tahunbaru")
    if (12,20) <= md <= (12,26): return ev("natal")
    if (12,27) <= md <= (12,30): return ev("tahunbaru")
    im=_IMLEK.get(d.year)
    if im:
        imd=date(d.year,im[0],im[1])
        if imd-timedelta(days=2) <= d <= imd+timedelta(days=3): return ev("imlek")
    if (8,10) <= md <= (8,18): return ev("hutri")
    if (10,29) <= md <= (10,31): return ev("halloween")
    return None

# ---------- budget cache RAM (tukar RAM untuk CPU, anti-OOM) ----------
# v1.0.74: budget maks 768 MB (dulu 2 GB). Bukti log sandbox Kas
# 25 Des 2026: cache menetap 1440MB/2048MB berjam-jam lalu proses mati
# tanpa alasan tercatat dan broadcast YouTube berakhir (tersangka
# OOM/kill: cache sprite 1,44 GB + fragmentasi Python + panel/
# WordPress/MariaDB di sandbox 4 GB). Cache besar memang menukar RAM
# untuk CPU, tapi 1,44 GB terlalu rakus untuk tetangga secontainer.
# Budget dihitung dari cgroup saat start (target 70% - pemakaian
# sekarang - cadangan 256 MB), dibatasi maks 768 MB. Tanpa kuota
# cgroup terbaca, budget 768 MB. BAKSO_RAM_CACHE_MB menimpa manual
# dan tetap menang atas batas ini.
def _cgroup_mem():
    """(kuota, terpakai) byte dari cgroup v2/v1, atau (0,0)."""
    for lim_p, cur_p in (("/sys/fs/cgroup/memory.max", "/sys/fs/cgroup/memory.current"),
                         ("/sys/fs/cgroup/memory/memory.limit_in_bytes",
                          "/sys/fs/cgroup/memory/memory.usage_in_bytes")):
        try:
            with open(lim_p) as f: lim_raw = f.read().strip()
            with open(cur_p) as f: cur = int(f.read().strip())
            lim = 0 if lim_raw == "max" else int(lim_raw)
            if 0 < lim < (1 << 62):
                return lim, cur
        except (OSError, ValueError):
            continue
    return 0, 0

def _cache_budget():
    env = os.environ.get("BAKSO_RAM_CACHE_MB", "").strip()
    if env:
        try: return max(16, int(env)) * 1024 * 1024
        except ValueError: pass
    quota, current = _cgroup_mem()
    if quota:
        budget = int(quota * 0.70) - current - 256 * 1024 * 1024
        return max(128 * 1024 * 1024, min(budget, 768 * 1024 * 1024))
    return 768 * 1024 * 1024

CACHE_BUDGET = _cache_budget()  # v1.0.153 Kas alihkan CPU ke RAM: formula 70% kuota-terpakai-cadangan 256MB maks 768MB, LRU byte membatasi
# Layer statis kini hanya 1 frame, jadi jatah RAM terbesar untuk sprite
# pelanggan/sign/banner/HUD (yang dulu resize/render berulang = CPU).
LAYER_BUDGET = int(CACHE_BUDGET * 0.20)    # layer statis + cadangan
SPRITE_BUDGET = int(CACHE_BUDGET * 0.55)   # sprite pelanggan/glow/puff/sign/banner/HUD
TEXT_BUDGET = int(CACHE_BUDGET * 0.15)     # sprite teks + label nama
TTS_BUDGET = int(CACHE_BUDGET * 0.10)      # sapaan TTS per nama

class ByteLRU:
    """Cache LRU dibatasi byte (bukan jumlah entri): entri besar tidak
    bisa diam-diam membengkakkan RAM melewati budget."""
    def __init__(self, budget):
        self.budget = budget; self.bytes = 0; self.map = OrderedDict()
    def get(self, key):
        v = self.map.get(key)
        if v is not None:
            self.map.move_to_end(key)
            return v[0]
        return None
    def put(self, key, value, size):
        old = self.map.pop(key, None)
        if old: self.bytes -= old[1]
        if size > self.budget:
            return value
        while self.bytes + size > self.budget and self.map:
            _k, (_v, s) = self.map.popitem(last=False)
            self.bytes -= s
        self.map[key] = (value, size); self.bytes += size
        return value
    def clear(self):
        self.map.clear(); self.bytes = 0
    def trim(self, frac):
        """Buang entri LRU sampai sisa byte <= frac dari byte sekarang.
        Dipakai pangkas berkala: cache yang menetap penuh berjam-jam
        (plus fragmentasi allocator) menaikkan RSS sampai OOM."""
        target = int(self.bytes * max(0.0, min(1.0, frac)))
        while self.bytes > target and self.map:
            _k, (_v, sz) = self.map.popitem(last=False)
            self.bytes -= sz
        return self.bytes
    def __len__(self):
        return len(self.map)

def _img_bytes(img):
    return img.width * img.height * len(img.getbands())

def _rss_mb():
    """RSS proses ini (MB) dari /proc/self/status, 0 bila tak terbaca."""
    try:
        with open("/proc/self/status") as f:
            for line in f:
                if line.startswith("VmRSS:"):
                    return int(line.split()[1]) // 1024
    except (OSError, ValueError, IndexError):
        pass
    return 0

def _container_pct():
    """Pemakaian memori container (% kuota cgroup), 0 bila tak terbaca."""
    quota, current = _cgroup_mem()
    return int(current * 100 / quota) if quota else 0

def _release_ram():
    """Kembalikan memori bebas ke OS sesudah cache dibuang/dipangkas:
    gc + malloc_trim, supaya RSS benar-benar turun, bukan hanya
    berpindah ke arena bebas Python (fragmentasi berjam-jam)."""
    try:
        import gc; gc.collect()
    except Exception:
        pass
    try:
        import ctypes
        ctypes.CDLL("libc.so.6").malloc_trim(0)
    except Exception:
        pass

# Antrean chat dibatasi + digabung supaya banjir penonton tidak menaikkan
# CPU: like/share/subscribe massal tidak antre satu-satu, melainkan
# dihitung lalu jadi satu efek besar tiap ~2 detik. Komentar/pesanan
# antre maks 200, sisanya dibuang (Super Chat selalu didahulukan).
events = queue.Queue(maxsize=200)
_COALESCE = ("like", "share", "subscribe", "follow", "unlike", "unsubscribe")
_agg_lock = threading.Lock()
def _agg_baru():
    # anon = event jumlah resmi YouTube tanpa nama (siapa yang
    # like/subscribe tidak dikirim YouTube); total = jumlah
    # resmi terakhir untuk teks popup.
    return {"count": 0, "names": [], "points": {}, "anon": 0,
            "total": None}
_agg = {k: _agg_baru() for k in _COALESCE}
_dropped = 0

def _identity_key(name, identity):
    identity = identity or {}
    cid = str(identity.get("channel_id") or "").strip()
    if cid:
        return cid if ":" in cid else "yt:" + cid
    uname = str(identity.get("username") or name or "Penonton").strip().lstrip("@")
    return "name:" + re.sub(r"\s+", " ", uname).lower()

# v1.0.135 deteksi subscribe/like ASLI: YouTube tidak mengirim
# event "siapa subscribe/like" ke live chat; yang terbaca tanpa
# login adalah JUMLAH resmi (like video + subscriber channel).
# Kenaikan jumlah = popup generik tanpa nama. Klaim chat
# ("udah subscribe") yang berdekatan waktunya dianggap orang
# yang sama supaya tidak dobel: klaim bernama membatalkan
# event jumlah yang masih ditahan, atau dicatat untuk
# mengurangi kenaikan jumlah berikutnya.
_sosial_lock = threading.Lock()
_sosial_bernama = {k: [] for k in
                   ("like", "subscribe", "unlike", "unsubscribe")}
_sosial_pending = []  # {due, kind, count, total}
def _catat_sosial_bernama(kind, identity):
    if kind not in _sosial_bernama:
        return
    cid = str((identity or {}).get("channel_id") or "")
    if cid.startswith("tiktok:"):
        return  # like/follow TikTok bukan jumlah YouTube
    now = time.monotonic()
    with _sosial_lock:
        # Klaim bernama sesudah jumlah naik: batalkan satu event
        # jumlah yang masih ditahan (orang yang sama).
        for pend in _sosial_pending:
            if pend["kind"] == kind and pend["count"] > 0:
                pend["count"] -= 1
                return
        lst = [t for t in _sosial_bernama[kind] if now - t < 180]
        lst.append(now)
        _sosial_bernama[kind] = lst[-50:]
def push(kind, name="", text="", identity=None, extra=None):
    """Antrekan event ke Scene. Return True bila benar-benar masuk
    antrean/digabung, False bila dibuang karena antrean penuh --
    pemanggil kontrol panel (bot_config) memakai ini supaya ack ke
    panel jujur, bukan ok:true untuk event yang hilang."""
    global _dropped
    name = (name or "Penonton")[:24]
    identity = identity or {}
    if kind in _COALESCE:
        pts = {"like": 1, "share": 3, "subscribe": 5, "follow": 5, "unlike": -1, "unsubscribe": -5}[kind]
        # TikTok LikeEvent membawa count sekaligus (tap beruntun).
        n = max(1, min(1000, int((extra or {}).get("count", 1) or 1)))
        if (extra or {}).get("anon"):
            # Jumlah resmi naik tapi namanya tidak diketahui:
            # jangan buat baris penonton/poin/penanda popup
            # palsu; cukup hitung untuk popup generik.
            with _agg_lock:
                a = _agg[kind]
                a["count"] += n
                a["anon"] = a.get("anon", 0) + n
                if (extra or {}).get("total") is not None:
                    a["total"] = extra["total"]
            return True
        _catat_sosial_bernama(kind, identity)
        key = _identity_key(name, identity)
        with _agg_lock:
            a = _agg[kind]
            a["count"] += n
            if name not in a["names"] and len(a["names"]) < 3:
                a["names"].append(name)
            if key in a["points"] or len(a["points"]) < 500:
                e = a["points"].setdefault(key, {"name": name,
                        "identity": identity, "pts": 0, "count": 0})
                e["name"] = name; e["identity"] = identity
                e["pts"] += pts * n; e["count"] += n
        return True
    ev = {"kind": kind, "name": name, "text": text[:160], "identity": identity,
          "_queued_at": time.monotonic()}  # v1.0.139 umur antrean event
    if extra: ev.update(extra)
    try:
        events.put_nowait(ev)
        return True
    except queue.Full:
        # bot_config = perintah kontrol panel (nyala/mati Bot Chat):
        # tidak boleh hilang diam-diam di banjir chat, sama seperti
        # Super Chat/Saweria/gift. Buang event tertua demi dia.
        if kind in ("superchat", "saweria", "gift", "bot_config"):
            try: events.get_nowait()  # buang yang paling lama demi event prioritas
            except queue.Empty: pass
            try: events.put_nowait(ev); return True
            except queue.Full: pass
        _dropped += 1
        if _dropped % 100 == 1:
            print(f"chat banjir: antrean penuh, {_dropped} event dibuang "
                  "(efek massal tetap digabung)", flush=True)
        return False

def drain_aggregates():
    """Ambil gabungan like/share/subscribe yang terkumpul (reset)."""
    out = {}
    with _agg_lock:
        for k, a in _agg.items():
            if a["count"]:
                out[k] = a
                _agg[k] = _agg_baru()
    return out

# ---------- audio: backsound file lagu Kas + efek ----------
SR = 22050
def _note(freq, dur, vol, kind="tri"):
    n = int(SR * dur); out = array.array("f", bytes(4 * n))
    for i in range(n):
        t = i / SR; ph = freq * t
        v = (2 * abs(2 * (ph - math.floor(ph + .5))) - 1) if kind == "tri" else math.sin(2 * math.pi * ph)
        env = min(1, i / (SR * .01)) * (1 - i / n) ** 1.4
        out[i] = v * vol * env
    return out

def _bell(freq, dur, vol=.22):
    n=int(SR*dur); out=array.array("f",bytes(4*n))
    for i in range(n):
        t=i/SR; env=math.exp(-3.2*t/dur)
        out[i]=vol*env*(math.sin(2*math.pi*freq*t)+.45*math.sin(4*math.pi*freq*t)+.18*math.sin(6*math.pi*freq*t))
    return out
def _sfx(kind):
    if kind == "klunting":
        # Bel pintu warung "klunting": dua denting logam berharmonik
        # tumpang tindih (sintesis sendiri), jelas terdengar di atas musik.
        out = array.array("f", bytes(4 * int(SR * .85)))
        for freq, at, vol in ((1567.98, 0.0, .34), (1174.66, .16, .30),
                              (2093.0, .16, .12)):
            seg = _bell(freq, .62, vol)
            st = int(at * SR)
            for i, v in enumerate(seg):
                if st + i < len(out): out[st + i] += v
        return out
    seqs = {"comment": [(880, .12), (1174.66, .18)],
            "welcome": [(659.25, .12), (783.99, .12), (1046.5, .22)],
            "like": [(1046.5, .10), (1318.5, .16)],
            "subscribe": [(523.25, .12), (659.25, .12), (783.99, .12), (1046.5, .3)],
            "share": [(587.33, .09), (880, .09), (1174.66, .09), (1567.98, .24)],
            "superchat": [(783.99, .1), (1046.5, .1), (1318.5, .1), (1567.98, .35)]}
    out = array.array("f")
    for f, d in seqs.get(kind, seqs["comment"]):
        out.extend(_note(f, d, .34, "sine"))
    return out

# Backsound + SFX di-cache global sebagai PCM s16 siap kirim; mixer
# tanpa efek tinggal menyalin potongan PCM dari RAM tanpa loop Python
# per sampel.
_MUSIC_PCM = {}
_SFX_PCM = {}
_FILE_MUSIC = {}  # (path,mtime,size) -> PCM; lagu Kas di-decode sekali
def _file_music_pcm(path):
    """Decode file backsound Kas jadi PCM mono SR untuk mixer supaya
    ducking berlaku. Gagal -> None (musik diam, tanpa melodi pengganti)."""
    try:
        st = os.stat(path)
    except OSError:
        return None
    key = (os.path.abspath(path), int(st.st_mtime), st.st_size)
    if key in _FILE_MUSIC:
        return _FILE_MUSIC[key]
    # v1.0.93: cache PCM hasil decode di disk (kunci mtime+ukuran+
    # SR+volume+versi crossfade). Restart penerapan sesi tidak lagi
    # membayar decode lagu penuh sebelum ffmpeg/RTMP menyambung.
    cache_path = os.path.join(os.path.dirname(os.path.abspath(path)),
                              ".backsound-pcm-cache")
    cache_key = f"{key[0]}|{st.st_mtime_ns}|{st.st_size}|{SR}|0.40|xf1"
    try:
        with open(cache_path, "rb") as f:
            head = f.readline().decode("utf-8", "ignore").strip()
            raw = f.read()
        if head == cache_key and len(raw) >= SR * 2 * 2 and len(raw) % 2 == 0:
            print(f"backsound file {os.path.basename(path)}: "
                  f"{len(raw) / 2 / SR:.0f} detik (cache PCM), ducking aktif",
                  flush=True)
            _FILE_MUSIC.clear(); _FILE_MUSIC[key] = raw
            return raw
    except OSError:
        pass
    pcm = None
    try:
        out = subprocess.run(
            [os.environ.get("FFMPEG_BIN", "ffmpeg"), "-v", "error", "-i", path,
             "-t", "600", "-af", "volume=0.40", "-f", "s16le",
             "-ar", str(SR), "-ac", "1", "-"],
            capture_output=True, timeout=60)
        raw = out.stdout[:len(out.stdout) // 2 * 2]
        if out.returncode == 0 and len(raw) >= SR * 2 * 2:
            vals = array.array("h"); vals.frombytes(raw)
            # Loop mulus: crossfade 1 dtk ekor lagu dengan kepalanya,
            # lalu kepala dibuang -> titik loop tidak bunyi "klik"/putus.
            fade = min(len(vals) // 4, SR)
            if fade > SR // 4:
                for i in range(fade):
                    k = i / fade
                    vals[-fade + i] = int(vals[-fade + i] * (1 - k) + vals[i] * k)
                vals = vals[fade:]
            pcm = vals.tobytes()
            print(f"backsound file {os.path.basename(path)}: "
                  f"{len(pcm) / 2 / SR:.0f} detik, ducking aktif", flush=True)
            try:
                tmp = cache_path + f".tmp-{os.getpid()}"
                with open(tmp, "wb") as f:
                    f.write(cache_key.encode() + b"\n"); f.write(pcm)
                os.replace(tmp, cache_path)
            except OSError:
                pass
    except Exception as e:
        print(f"backsound Kas gagal di-decode ({e}); musik diam.", flush=True)
    _FILE_MUSIC.clear(); _FILE_MUSIC[key] = pcm
    return pcm
def _to_pcm(samples, gain=1.0):
    return array.array("h", [int(max(-1, min(1, v * gain)) * 26000)
                             for v in samples]).tobytes()
def _music_key():
    # v1.0.86: event tidak pernah mengganti backsound.
    return "kas"
def _music_pcm_for(key=None):
    """Satu-satunya backsound: lagu Kas, untuk semua event.

    backsound.mp3 pilihan Kas menang; selain itu backsound-kas.ogg
    tertanam panel. Keduanya gagal/tidak ada -> None (diam), tidak
    ada melodi sintesis atau lagu event sebagai pengganti.
    """
    if "kas" not in _MUSIC_PCM:
        pcm = None
        for path in dict.fromkeys((AUDIO, "backsound-kas.ogg")):
            if os.path.exists(path):
                pcm = _file_music_pcm(path)
                if pcm is not None:
                    break
        if pcm is None:
            print("backsound Kas tidak terbaca; musik diam.", flush=True)
        _MUSIC_PCM["kas"] = pcm
    return _MUSIC_PCM["kas"]
def _music_pcm():
    return _music_pcm_for()

class AudioMixer:
    """Menulis PCM s16le mono ke pipe ffmpeg: musik loop + efek event."""
    def __init__(self, music=True):
        self.music_key = _music_key()
        self.music = _music_pcm() if music else None
        self.music_old = None; self.music_old_pos = 0
        self.fade_left = 0; self.fade_total = 1
        self.pos = 0; self.voices = []; self.lock = threading.Lock()
        # Ducking: gain backsound turun mulus saat suara bicara.
        self.duck_gain = 1.0
        self._duck_attack = 1 - math.exp(-1 / (SR * 0.12))   # turun ~120ms
        self._duck_release = 1 - math.exp(-1 / (SR * 0.90))  # naik ~0,9 dtk
        self.rfd, self.wfd = os.pipe()
        self.stop = False
        for kind in ("comment", "welcome", "like", "subscribe", "share", "superchat", "klunting"):
            if kind not in _SFX_PCM: _SFX_PCM[kind] = _to_pcm(_sfx(kind))
    def set_music(self, key):
        """Kompatibilitas hot-reload: event tidak mengganti backsound Kas."""
        return
    def trigger(self, kind):
        # Pemberitahuan penting ikut mengecilkan backsound sebentar.
        duck = {"superchat": 0.20, "saweria": 0.15, "gift": 0.20,
                "subscribe": 0.40, "follow": 0.40,
                "welcome": 0.35}.get(kind)
        kind = {"gift": "superchat", "follow": "subscribe"}.get(kind, kind)
        self.play_pcm(_SFX_PCM.get(kind) or _SFX_PCM["comment"], duck=duck)
    def play(self, samples, duck=None):
        self.play_pcm(_to_pcm(samples), duck=duck)
    def play_pcm(self, pcm, duck=None):
        """duck=0.15 -> backsound turun ke 15% selama suara ini bunyi."""
        with self.lock:
            if len(self.voices) < 6: self.voices.append([pcm, 0, duck])
    def run(self):
        # Tulis PCM tepat realtime wallclock. Tanpa pacing, audio lari mendahului
        # video (timestamp sampel >> waktu nyata), muxer menumpuk lalu membuang/
        # menggeser audio -> di YouTube terdengar hilang dan A/V tidak sinkron.
        chunk = 1024; nbytes = chunk * 2  # v1.0.94: 46ms/chunk, wakeup/GIL mixer separuh; PTS sampel + pipe menyerap jitter
        deadline = time.monotonic()
        try:
            while not self.stop:
                deadline += chunk / SR
                delay = deadline - time.monotonic()
                if delay > 0:
                    time.sleep(delay)
                # v1.0.94: deadline TIDAK pernah direset. Reset lama
                # saat tertinggal >1 dtk membuang sampel permanen:
                # suara melompat + desync A/V ~sebesar stall dan
                # ffmpeg berhenti mengonsumsi video (freeze).
                # Tertinggal dikejar burst lewat buffer pipe supaya
                # jumlah sampel kembali = waktu nyata; pipe sendiri
                # membatasi burst bila ffmpeg benar-benar macet.
                with self.lock:
                    voices = self.voices
                if self.music and not voices and not self.fade_left and self.duck_gain >= 0.999:
                    # Jalur cepat: salin PCM musik dari cache RAM.
                    end = self.pos + nbytes
                    if end <= len(self.music):
                        data = self.music[self.pos:end]
                    else:
                        data = self.music[self.pos:] + self.music[:end - len(self.music)]
                    self.pos = end % len(self.music)
                    os.write(self.wfd, data)
                    continue
                mix = array.array("h", bytes(nbytes))
                def _samples(pcm, pos):
                    end = pos + nbytes
                    raw = pcm[pos:end] if end <= len(pcm) else pcm[pos:] + pcm[:end - len(pcm)]
                    vals = array.array("h"); vals.frombytes(raw[:len(raw) // 2 * 2])
                    return vals
                # Target ducking = suara bicara paling keras yang aktif.
                ducks = [v[2] for v in voices if len(v) > 2 and v[2] is not None]
                duck_target = min(ducks) if ducks else 1.0
                if self.music:
                    vals = _samples(self.music, self.pos)
                    self.pos = (self.pos + nbytes) % len(self.music)
                    old = None
                    if self.fade_left and self.music_old:
                        old = _samples(self.music_old, self.music_old_pos)
                        self.music_old_pos = (self.music_old_pos + nbytes) % len(self.music_old)
                    for i in range(min(chunk, len(vals))):
                        coef = (self._duck_attack if duck_target < self.duck_gain
                                else self._duck_release)
                        self.duck_gain += (duck_target - self.duck_gain) * coef
                        if old is not None and i < len(old):
                            k = 1 - max(0, self.fade_left - i) / self.fade_total
                            base = old[i] * (1 - k) + vals[i] * k
                        else:
                            base = vals[i]
                        mix[i] = int(base * self.duck_gain)
                    if old is not None:
                        self.fade_left = max(0, self.fade_left - chunk)
                        if not self.fade_left:
                            self.music_old = None
                with self.lock:
                    alive = []
                    for voice in self.voices:
                        pcm, at = voice[0], voice[1]
                        duck = voice[2] if len(voice) > 2 else None
                        seg = pcm[at:at + nbytes]
                        vals = array.array("h"); vals.frombytes(seg[:len(seg) // 2 * 2])
                        for i, v in enumerate(vals):
                            mix[i] = max(-32768, min(32767, mix[i] + v))
                        if at + nbytes < len(pcm): alive.append([pcm, at + nbytes, duck])
                    self.voices = alive
                os.write(self.wfd, mix.tobytes())
        except (BrokenPipeError, OSError, ValueError):
            pass
    def close(self):
        # v1.0.82: tanpa ini tiap restart sesi membocorkan thread+2 fd
        # (parent memegang rfd sehingga write tidak pernah EPIPE).
        self.stop = True
        for fd in (self.rfd, self.wfd):
            if fd is not None and fd >= 0:
                try: os.close(fd)
                except OSError: pass
        self.rfd = self.wfd = -1
audio = None

# ---------- TTS sapaan/donasi: narator Indonesia natural ----------
# Urutan: edge-tts (suara neural id-ID-ArdiNeural, paling natural,
# paket pip kecil, perlu internet yang memang sudah ada untuk live)
# -> Piper model Indonesia bila terpasang (offline, model ~63MB)
# -> espeak-ng voice id (robot, fallback terakhir) -> klunting saja.
# BAKSO_TTS=edge|piper|espeak|off memaksa satu mesin.
_TTS_MODE = os.environ.get("BAKSO_TTS", "auto").lower()
# Pilihan narator manusia Indonesia (panel): dua suara neural id-ID
# resmi edge-tts + varian pelan. Rate diturunkan: default edge-tts
# terasa ngebut/aneh untuk sapaan live.
_TTS_PRESETS = {
    "ardi": ("id-ID-ArdiNeural", "-8%", "+0Hz"),
    "gadis": ("id-ID-GadisNeural", "-8%", "+0Hz"),
    "ardi-pelan": ("id-ID-ArdiNeural", "-18%", "-10Hz"),
    "gadis-pelan": ("id-ID-GadisNeural", "-18%", "+0Hz"),
}
_TTS_PRESET = os.environ.get("BAKSO_TTS_VOICE", "ardi").lower()
if _TTS_PRESET not in _TTS_PRESETS:
    # Nilai lama berupa nama suara mentah tetap diterima bila id-ID.
    _TTS_PRESET = "gadis" if "Gadis" in _TTS_PRESET else "ardi"
_TTS_VOICE, _TTS_RATE, _TTS_PITCH = _TTS_PRESETS[_TTS_PRESET]
def set_tts_voice(preset):
    """Ganti narator dari panel tanpa restart live."""
    global _TTS_PRESET, _TTS_VOICE, _TTS_RATE, _TTS_PITCH
    if preset not in _TTS_PRESETS:
        return False
    _TTS_PRESET = preset
    _TTS_VOICE, _TTS_RATE, _TTS_PITCH = _TTS_PRESETS[preset]
    print(f"narator diganti: {preset} ({_TTS_VOICE} rate {_TTS_RATE} "
          f"pitch {_TTS_PITCH})", flush=True)
    return True
_EDGE_OK = None
def _edge_available():
    global _EDGE_OK
    if _EDGE_OK is None:
        try:
            import edge_tts  # noqa: F401
            _EDGE_OK = True
        except Exception:
            _EDGE_OK = False
    return _EDGE_OK
def _ensure_edge_tts():
    """Pasang edge-tts di latar bila belum ada (pengguna lama yang
    hanya auto-update panel tidak perlu Pasang ulang). Tidak
    memblokir live; selama belum terpasang fallback yang bicara."""
    global _EDGE_OK
    if _TTS_MODE in ("piper", "espeak", "off") or _edge_available():
        return
    # v1.0.160: pip install/upgrade TIDAK pernah jalan saat live
    # (CPU+egress berebut render/RTMP, spike render_max log Kas).
    # Paket dipasang jalur Pasang panel; live cukup klunting.
    print("edge-tts belum terpasang; TTS klunting saja, pip tidak dijalankan saat live.", flush=True)
    return
    def pasang():
        global _EDGE_OK
        for cmd in ([sys.executable, "-m", "pip", "install", "-q",
                     "--break-system-packages", "edge-tts"],
                    [sys.executable, "-m", "pip", "install", "-q",
                     "edge-tts"]):
            try:
                r = subprocess.run(cmd, capture_output=True, timeout=180)
                if r.returncode == 0:
                    _EDGE_OK = None
                    if _edge_available():
                        print("TTS narator natural (edge-tts) terpasang.",
                              flush=True)
                        return
            except Exception:
                pass
        print("edge-tts gagal dipasang; TTS fallback dipakai, "
              "coba pasang lagi 5 menit lagi.", flush=True)
        time.sleep(300)
        pasang()
    threading.Thread(target=pasang, daemon=True).start()
def _edge_upgrade_once():
    """v1.0.160: upgrade pip dilarang saat live; cooldown saja."""
    return
    global _EDGE_OK
    if _EDGE_UPGRADE_TRIED[0]:
        return
    _EDGE_UPGRADE_TRIED[0] = True
    def naik():
        global _EDGE_OK
        for cmd in ([sys.executable, "-m", "pip", "install", "-q", "-U",
                     "--break-system-packages", "edge-tts"],
                    [sys.executable, "-m", "pip", "install", "-q", "-U",
                     "edge-tts"]):
            try:
                r = subprocess.run(cmd, capture_output=True, timeout=180)
                if r.returncode == 0:
                    import importlib
                    importlib.invalidate_caches()
                    _EDGE_OK = None
                    if _edge_available():
                        _EDGE_FAIL_UNTIL[0] = 0.0
                        print("TTS narator: edge-tts di-upgrade, "
                              "suara Indonesia natural dicoba lagi.",
                              flush=True)
                        return
            except Exception:
                pass
        print("TTS narator: upgrade edge-tts gagal; klunting saja "
              "sampai edge pulih (bukan suara robot).", flush=True)
    threading.Thread(target=naik, daemon=True).start()
_TTS_BIN = shutil.which("espeak-ng") or shutil.which("espeak")
_PIPER = shutil.which("piper")
_PIPER_MODEL = os.environ.get("PIPER_MODEL", "")
def _piper_indonesian():
    """Piper HANYA bila modelnya jelas Indonesia (nama id_ID/indonesia
    atau PIPER_MODEL_ID=1). Model Inggris tidak pernah dipakai: sapaan
    wajib logat Indonesia, lebih baik klunting saja daripada Inggris."""
    if not (_PIPER and _PIPER_MODEL and os.path.exists(_PIPER_MODEL)):
        return False
    if os.environ.get("PIPER_MODEL_ID") == "1":
        return True
    name = os.path.basename(_PIPER_MODEL).lower()
    return "id_id" in name or "indonesia" in name or name.startswith("id-")
_ESPEAK_ID = None
def _espeak_indonesian():
    """Cek voice 'id' benar ada di espeak-ng/espeak (sekali, di-cache)."""
    global _ESPEAK_ID
    if _ESPEAK_ID is None:
        _ESPEAK_ID = False
        if _TTS_BIN:
            try:
                out = subprocess.run([_TTS_BIN, "--voices=id"], capture_output=True,
                                     text=True, timeout=5).stdout
                _ESPEAK_ID = any(line.split()[1:2] == ["id"] or " id " in line
                                 for line in out.splitlines()[1:])
            except Exception:
                _ESPEAK_ID = False
    return _ESPEAK_ID
_TTS_CACHE = ByteLRU(TTS_BUDGET)
# v1.0.182 cache disk frasa/nama (s16, maks 200 berkas): restart
# container/sesi tidak menghanguskan sapaan nama yang sudah pernah
# berhasil disintesis. Kunci hash, tanpa nama mentah di nama berkas.
def _tts_disk_dir():
    return os.environ.get("BAKSO_TTS_CACHE_DIR", "").strip() or os.path.join(
        os.path.dirname(os.path.abspath(__file__)), ".tts-cache")
def _tts_disk_path(kunci):
    return os.path.join(_tts_disk_dir(),
                        hashlib.sha256(kunci.encode()).hexdigest()[:32] + ".s16")
def _tts_disk_get(kunci):
    try:
        with open(_tts_disk_path(kunci), "rb") as f:
            raw = f.read()
    except OSError:
        return None
    if len(raw) < SR or len(raw) % 2 or len(raw) > SR * 2 * 30:
        return None
    vals = array.array("h"); vals.frombytes(raw)
    return array.array("f", [v / 32768 for v in vals])
def _tts_disk_put(kunci, samples):
    try:
        d = _tts_disk_dir(); os.makedirs(d, exist_ok=True)
        path = _tts_disk_path(kunci); tmp = path + f".tmp-{os.getpid()}"
        with open(tmp, "wb") as f:
            f.write(_to_pcm(samples))
        os.replace(tmp, path)
        berkas = sorted((os.path.join(d, n) for n in os.listdir(d)
                         if n.endswith(".s16")),
                        key=lambda x: os.path.getmtime(x))
        for lama in berkas[:-200]:
            try: os.remove(lama)
            except OSError: pass
    except Exception:
        pass
_EDGE_FAIL_UNTIL = [0.0]  # circuit breaker edge-tts (monotonic)
_EDGE_FAIL_STREAK = [0]
_EDGE_LOG_AT = [0.0]
_EDGE_UPGRADE_TRIED = [False]
def tts_available(kind="umum"):
    if _TTS_MODE == "off":
        return False
    # v1.0.182 espeak lokal hanya cadangan nama/donasi supaya
    # penyebutan nama tidak berhenti; TTS umum tetap natural saja.
    return bool(_edge_available() or _piper_indonesian()
                or ((_TTS_MODE == "espeak" or kind in ("nama", "donasi"))
                    and _espeak_indonesian()))
def _edge_tts_samples(text, voice=None, rate=None, pitch=None):
    """Suara neural Indonesia via edge-tts -> PCM. Timeout 10 detik;
    gagal (internet/endpoint) -> None, fallback yang bicara."""
    import asyncio
    import edge_tts
    async def ambil():
        data = b""
        async for chunk in edge_tts.Communicate(
                text, voice or _TTS_VOICE, rate=rate or _TTS_RATE,
                pitch=pitch or _TTS_PITCH).stream():
            if chunk.get("type") == "audio":
                data += chunk["data"]
        return data
    mp3 = b""
    # v1.0.104: SATU percobaan maks 6 dtk di jalur sapaan live;
    # retry 2x12 dtk lama membuat nama terbaca belasan detik telat.
    # Gagal = klunting+banner saja, circuit breaker 5 menit jalan.
    mp3 = asyncio.run(asyncio.wait_for(ambil(), timeout=3))
    if len(mp3) < 1000:
        return None
    raw = subprocess.run(
        ["nice", "-n", "10", "ffmpeg", "-v", "error", "-i", "pipe:0", "-f", "s16le",
         "-ar", str(SR), "-ac", "1", "pipe:1"],
        input=mp3, capture_output=True, timeout=5).stdout
    if len(raw) < SR:  # kurang dari 0,5 detik = bukan suara utuh
        return None
    pcm = array.array("h"); pcm.frombytes(raw[:len(raw) // 2 * 2])
    # Normalisasi puncak ke 0,89: gain tetap lama (x1,1) bisa clipping
    # dan membuat suara pecah/aneh.
    peak = max((abs(v) for v in pcm), default=0) / 32768
    gain = 0.89 / peak if peak > 0.89 else 1.0
    return array.array("f", [v / 32768 * gain for v in pcm])
def _resample(samples, src_sr):
    if src_sr == SR: return samples
    n = int(len(samples) * SR / src_sr); out = array.array("f", bytes(4 * n))
    for i in range(n):
        pos = i * src_sr / SR; j = int(pos); frac = pos - j
        a = samples[j]; b = samples[j + 1] if j + 1 < len(samples) else a
        out[i] = a + (b - a) * frac
    return out
def short_name(name):
    """Nama sapaan maks 2 kata pertama channel: simbol/emoji dibuang,
    pemisah _ . - jadi spasi, CamelCase dipecah. "Hozin King Official"
    -> "Hozin King"; "@hozinwate" -> "hozinwate"."""
    raw = (name or "").strip().lstrip("@")
    raw = re.sub(r"(?<=[a-z0-9])(?=[A-Z])", " ", raw)
    words = re.findall(r"[^\W_]+", raw, flags=re.UNICODE)
    # v1.0.95: digit nempel dibuang supaya narator tidak membaca
    # "user delapan delapan dua..." / "x X"; nama murni digit
    # jadi "penonton".
    words = [re.sub(r"\d+", "", w)[:16] for w in words]
    words = [w for w in words if len(w) > 1 or w.isalpha()]
    return " ".join(words[:2]) or "penonton"
def welcome_text(name):
    return f"Selamat datang {short_name(name)}"
def _tts_text_samples(text, kind="umum", attempt=0):
    """Sintesis/cache TTS. v1.0.182 audit jalur nama: frasa umum
    yang ter-cache bisa tetap bunyi, sedangkan nama channel unik
    belum ada di cache dan langsung hilang saat edge gagal/
    cooldown + antrean penuh. Sekarang cache RAM+disk dicek
    SEBELUM cooldown, cooldown pendek 20/60/180 dtk, retry nama
    memakai suara alternatif, dan espeak lokal jadi cadangan
    terakhir khusus nama/donasi (bukan TTS umum)."""
    cooldown_aktif = time.monotonic() < _EDGE_FAIL_UNTIL[0]
    alt = _TTS_PRESETS["gadis" if _TTS_PRESET.startswith("ardi") else "ardi"]
    mesin = []
    if _TTS_MODE in ("auto", "edge") and _edge_available():
        mesin.append(("edge-tts",
                      _edge_tts_samples if attempt == 0 and not cooldown_aktif else None,
                      f"edge|{_TTS_VOICE}|{_TTS_RATE}|{_TTS_PITCH}|{text}"))
        mesin.append(("edge-tts-alt",
                      (lambda t: _edge_tts_samples(t, alt[0], alt[1], alt[2]))
                      if attempt >= 1 and not cooldown_aktif else None,
                      f"edge|{alt[0]}|{alt[1]}|{alt[2]}|{text}"))
    if _TTS_MODE in ("auto", "piper") and _piper_indonesian():
        mesin.append(("piper", _piper_samples, f"piper|{text}"))
    if _espeak_indonesian() and (_TTS_MODE == "espeak" or
            (kind in ("nama", "donasi") and (attempt >= 1 or cooldown_aktif))):
        mesin.append(("espeak-lokal", _espeak_samples, f"espeak|{text}"))
    for nama, _fn, kunci in mesin:
        hit = _TTS_CACHE.get(kunci)
        if hit is None:
            hit = _tts_disk_get(kunci)
            if hit is not None:
                _TTS_CACHE.put(kunci, hit, len(hit) * 4)
        if hit is not None:
            print(f"TTS cache {nama} kind={kind}: {text[:60]}", flush=True)
            return hit
    for nama, fn, kunci in mesin:
        if fn is None:
            continue
        try:
            samples = fn(text)
        except Exception as e:
            samples = None
            if nama.startswith("edge-tts"):
                _EDGE_FAIL_STREAK[0] += 1
                jeda = (20, 60, 180)[min(_EDGE_FAIL_STREAK[0] - 1, 2)]
                _EDGE_FAIL_UNTIL[0] = time.monotonic() + jeda
                print(f"TTS edge-tts gagal kind={kind} attempt={attempt} "
                      f"({e}); cooldown {jeda} detik, retry/fallback lokal "
                      f"khusus nama tetap jalan.", flush=True)
            else:
                print(f"TTS {nama} gagal kind={kind} ({e}); "
                      f"coba fallback berikutnya.", flush=True)
        if samples is not None and len(samples) > SR // 4:
            if nama.startswith("edge-tts"): _EDGE_FAIL_STREAK[0] = 0
            print(f"TTS bicara via {nama} kind={kind} attempt={attempt}"
                  + (f" {_TTS_VOICE} rate {_TTS_RATE}" if nama == "edge-tts" else "")
                  + f": {text[:60]}", flush=True)
            _TTS_CACHE.put(kunci, samples, len(samples) * 4)
            _tts_disk_put(kunci, samples)
            return samples
    return None
def _piper_samples(text):
    raw = subprocess.run(["nice", "-n", "10", _PIPER, "--model",
                          _PIPER_MODEL, "--output-raw"],
                         input=text.encode(), capture_output=True,
                         timeout=10).stdout
    pcm = array.array("h"); pcm.frombytes(raw[:len(raw) // 2 * 2])
    return _resample(array.array("f", [v / 32768 for v in pcm]), 22050)
def _espeak_samples(text):
    raw = subprocess.run(["nice", "-n", "10", _TTS_BIN, "-v", "id",
                          "-s", "145", "-p", "40", "--stdout", text],
                         capture_output=True, timeout=8).stdout
    with wave.open(io.BytesIO(raw)) as wf:
        frames, ch, sw, rate = (wf.readframes(wf.getnframes()),
                                wf.getnchannels(), wf.getsampwidth(),
                                wf.getframerate())
    if sw != 2:
        return None
    pcm = array.array("h"); pcm.frombytes(frames[:len(frames) // 2 * 2])
    mono = [pcm[i] / 32768 for i in range(0, len(pcm), max(1, ch))]
    return _resample(array.array(
        "f", [max(-1, min(1, v * 0.95)) for v in mono]), rate)
def _tts_samples(name, greeting="new"):
    return _tts_text_samples(welcome_text(name))
# Antrean suara sapaan/donasi (v1.0.104 dua tahap): thread sintesis
# menyiapkan PCM berikutnya SELAMA suara sekarang diputar (prefetch),
# thread playback memutar berurutan. Klunting dibunyikan SEGERA saat
# speak_text diterima, tidak menunggu sintesis edge-tts selesai --
# penonton dengar respons audible <1 dtk, nama menyusul. Maks 3
# menunggu; banjir digabung jadi "Selamat datang semuanya".
# v1.0.182 antre prioritas: nama/donasi tidak lagi kalah oleh TTS
# umum/event dan tidak hilang karena antrean lama hanya 3.
_TTS_QUEUE = queue.PriorityQueue(maxsize=16)
_TTS_READY = queue.PriorityQueue(maxsize=16)
_TTS_PENDING = set()
_TTS_PENDING_KIND = {}
_TTS_SEQ = [0]
_TTS_LOCK = threading.Lock()
_TTS_WORKER_STARTED = False
_TTS_OVERFLOW = [0]
_TTS_BELL_AT = [0.0]
_TTS_PRIO = {"nama": 0, "donasi": 1, "pesanan": 2, "umum": 3}
def _voice_pcm(text, kind="umum", attempt=0):
    """PCM TTS saja (klunting sudah bunyi di speak_text)."""
    samples = (_tts_text_samples(text, kind, attempt)
               if tts_available(kind) else None)
    if samples is None:
        return None
    gap = array.array("f", bytes(4 * int(SR * .12)))
    return _to_pcm(gap + samples)
def _play_ducked(pcm):
    """TTS/Saweria bicara: backsound turun ke 15%, naik mulus sesudahnya.
    Mixer lama (sebelum hot-reload) tidak kenal duck -> tetap bunyi."""
    try:
        audio.play_pcm(pcm, duck=0.15)
    except TypeError:
        audio.play_pcm(pcm)
def _tts_synth_worker():
    while True:
        prio, _seq, text, kind, attempt = _TTS_QUEUE.get()
        try:
            pcm = _voice_pcm(text, kind, attempt)
        except Exception as e:
            print(f"sintesis TTS error kind={kind} ({e}); lanjut.", flush=True)
            pcm = None
        if pcm is None and kind in ("nama", "donasi") and attempt < 2:
            jeda = 25 if attempt == 0 else 75
            print(f"TTS {kind} retry {attempt + 1}/2 dalam {jeda} detik: "
                  f"{text[:60]}", flush=True)
            threading.Timer(jeda, speak_text,
                            args=(text,), kwargs={"kind": kind,
                            "attempt": attempt + 1, "_retry": True}).start()
            _TTS_QUEUE.task_done()
            continue
        _TTS_READY.put((prio, _seq, text, kind, pcm))
        _TTS_QUEUE.task_done()
def _tts_play_worker():
    while True:
        _prio, _seq, text, kind, pcm = _TTS_READY.get()
        try:
            if pcm and audio:
                _play_ducked(pcm)
                time.sleep(len(pcm) / 2 / SR)
            elif kind in ("nama", "donasi"):
                print(f"TTS {kind} tetap gagal sesudah retry/fallback; "
                      f"klunting+banner tetap: {text[:60]}", flush=True)
            with _TTS_LOCK:
                # Sapaan gabungan tidak mendahului nama asli antre.
                overflow = 0
                if not any(k in ("nama", "donasi")
                           for k in _TTS_PENDING_KIND.values()):
                    overflow = _TTS_OVERFLOW[0]; _TTS_OVERFLOW[0] = 0
            if overflow:
                pcm = _voice_pcm("Selamat datang semuanya", "nama", 2)
                if pcm and audio:
                    _play_ducked(pcm)
                    time.sleep(len(pcm) / 2 / SR)
        except Exception as e:
            print(f"antrean TTS error ({e}); lanjut.", flush=True)
        finally:
            with _TTS_LOCK:
                _TTS_PENDING.discard(text)
                _TTS_PENDING_KIND.pop(text, None)
            _TTS_READY.task_done()
def speak_text(text, kind="umum", attempt=0, _retry=False):
    """Antre prioritas nama>donasi>pesanan>umum; klunting sekarang.
    True=masuk, 'duplikat'=sudah antre, False=penuh/digabung.
    Slot nama/donasi dicadangkan: umum maks 4 pending, pesanan
    maks 8, total maks 16; satu worker sintesis membatasi CPU."""
    global _TTS_WORKER_STARTED
    with _TTS_LOCK:
        if not _TTS_WORKER_STARTED:
            _TTS_WORKER_STARTED = True
            threading.Thread(target=_tts_synth_worker, daemon=True).start()
            threading.Thread(target=_tts_play_worker, daemon=True).start()
        if text in _TTS_PENDING and not _retry:
            return "duplikat"
        batas = {"umum": 4, "pesanan": 8}.get(kind, 16)
        if not _retry and len(_TTS_PENDING) >= batas:
            _TTS_OVERFLOW[0] += 1
            print(f"TTS antre penuh kind={kind} pending={len(_TTS_PENDING)}; "
                  f"digabung: {text[:60]}", flush=True)
            return False
        _TTS_SEQ[0] += 1
        try:
            _TTS_QUEUE.put_nowait((_TTS_PRIO.get(kind, 3), _TTS_SEQ[0],
                                   text, kind, attempt))
        except queue.Full:
            _TTS_OVERFLOW[0] += 1
            return False
        _TTS_PENDING.add(text); _TTS_PENDING_KIND[text] = kind
    now = time.monotonic()
    if audio and now - _TTS_BELL_AT[0] >= 0.4 and not _retry:
        _TTS_BELL_AT[0] = now
        try:
            audio.trigger("klunting")
        except Exception:
            pass
    return True
def tts_idle():
    """True bila tidak ada TTS menunggu/diproses."""
    with _TTS_LOCK:
        return not _TTS_PENDING
def speak_welcome(name, greeting="new"):
    return speak_text(welcome_text(name), kind="nama")
def terbilang(n):
    """Angka -> kata Indonesia supaya TTS membaca nominal dengan jelas,
    bukan digit yang bisa ambigu ("25000" -> "dua puluh lima ribu")."""
    n = max(0, int(n))
    satuan = ["nol", "satu", "dua", "tiga", "empat", "lima", "enam",
              "tujuh", "delapan", "sembilan", "sepuluh", "sebelas"]
    if n < 12:
        return satuan[n]
    if n < 20:
        return terbilang(n - 10) + " belas"
    if n < 100:
        return (terbilang(n // 10) + " puluh"
                + (" " + terbilang(n % 10) if n % 10 else ""))
    if n < 200:
        return "seratus" + (" " + terbilang(n - 100) if n % 100 else "")
    if n < 1000:
        return (terbilang(n // 100) + " ratus"
                + (" " + terbilang(n % 100) if n % 100 else ""))
    if n < 2000:
        return "seribu" + (" " + terbilang(n - 1000) if n % 1000 else "")
    for nilai, kata in ((1_000_000_000, "miliar"), (1_000_000, "juta"),
                        (1000, "ribu")):
        if n >= nilai:
            return (terbilang(n // nilai) + " " + kata
                    + (" " + terbilang(n % nilai) if n % nilai else ""))
    return str(n)
def donation_text(name, amount):
    """Kalimat pemberitahuan donasi yang jelas dan natural: siapa,
    berapa (terbilang), lalu terima kasih. Nama maks 2 kata."""
    siapa = short_name(name)
    return (f"Donasi masuk dari {siapa}. "
            f"Jumlahnya {terbilang(amount)} rupiah. "
            f"Terima kasih banyak, {siapa}!")
def speak_donation(name, amount):
    return speak_text(donation_text(name, amount), kind="donasi")

# ---------- menu pesanan lewat chat ----------
# (kata kunci, label, harga rupiah, jenis gambar)
MENU = [("bakso natal", "Bakso Natal", 18000, "natal"),
        ("bakso tahun baru", "Bakso Tahun Baru", 20000, "tahunbaru"),
        ("ketupat", "Bakso Ketupat", 20000, "ketupat"),
        ("takjil", "Kolak Takjil", 8000, "takjil"), ("kolak", "Kolak Takjil", 8000, "takjil"),
        ("merah putih", "Bakso Merah Putih", 17000, "merahputih"),
        ("bakso labu", "Bakso Labu", 16000, "labu"), ("labu", "Bakso Labu", 16000, "labu"),
        ("bakso hoki", "Bakso Hoki", 19000, "hoki"), ("hoki", "Bakso Hoki", 19000, "hoki"),
        ("mie ayam bakso pangsit", "Mie Ayam Bakso Pangsit", 25000, "miebaksopangsit"),
        ("mie ayam bakso urat", "Mie Ayam Bakso Urat", 26000, "miebaksourat"),
        ("mie ayam bakso", "Mie Ayam Bakso", 17000, "miebakso"),
        ("mie bakso", "Mie Bakso", 15000, "miebakso"),
        ("pangsit bakso", "Pangsit Bakso", 14000, "pangsit"),
        ("bakso tusuk", "Bakso Tusuk", 8000, "tusuk"),
        ("bakso halus", "Bakso Halus", 12000, "bakso"),
        ("bakso iga", "Bakso Iga", 25000, "tetelan"), ("iga", "Bakso Iga", 25000, "tetelan"),
        ("bakso goreng", "Bakso Goreng", 10000, "bakar"),
        ("tahu bakso", "Tahu Bakso", 10000, "pangsit"),
        ("siomay bakso", "Siomay Bakso", 12000, "pangsit"), ("siomay", "Siomay Bakso", 12000, "pangsit"),
        ("bakso aci", "Bakso Aci", 10000, "bakso"), ("aci", "Bakso Aci", 10000, "bakso"),
        ("bakso bola raksasa", "Bakso Bola", 500000, "bola"),
        ("bakso bola", "Bakso Bola", 500000, "bola"),
        ("bola bakso", "Bakso Bola", 500000, "bola"),
        ("bakso sapi", "Bakso Sapi", 25000, "sapi"),
        ("bakso bakar", "Bakso Bakar", 10000, "bakar"),
        ("bakso pedas mercon", "Bakso Mercon", 18000, "mercon"),
        ("bakso mercon pedas", "Bakso Mercon", 18000, "mercon"),
        ("bakso super pedas", "Bakso Pedas", 15000, "pedas"),
        ("bakso pedas", "Bakso Pedas", 15000, "pedas"),
        ("bakso mercon", "Bakso Mercon", 18000, "mercon"),
        ("bakso beranak", "Bakso Beranak", 50000, "beranak"),
        ("bakso jumbo", "Bakso Jumbo", 45000, "jumbo"),
        ("bakso keju", "Bakso Keju", 17000, "keju"),
        ("bakso campur", "Bakso Campur", 18000, "campur"),
        ("bakso tetelan", "Bakso Tetelan", 18000, "tetelan"),
        ("tetelan", "Bakso Tetelan", 18000, "tetelan"),
        ("pangsit", "Pangsit Kuah", 12000, "pangsit"),
        ("es campur", "Es Campur", 8000, "escampur"),
        ("urat", "Bakso Urat", 15000, "urat"), ("mercon", "Bakso Mercon", 18000, "mercon"),
        ("beranak", "Bakso Beranak", 50000, "beranak"), ("telur", "Bakso Telur", 14000, "telur"),
        ("mie ayam", "Mie Ayam", 12000, "mie"), ("mie", "Mie", 8000, "mie"),
        ("jus buah naga", "Jus Buah Naga", 10000, "jusnaga"),
        ("jus naga", "Jus Buah Naga", 10000, "jusnaga"),
        ("jus mangga", "Jus Mangga", 10000, "jusmangga"),
        ("es boba", "Es Boba", 10000, "esboba"),
        ("boba", "Es Boba", 10000, "esboba"),
        ("es teh jumbo", "Es Teh Jumbo", 15000, "estehjumbo"),
        ("teh jumbo", "Es Teh Jumbo", 15000, "estehjumbo"),
        ("es teh manis", "Es Teh Manis", 5000, "esteh"), ("esteh manis", "Es Teh Manis", 5000, "esteh"),
        ("es kopi susu", "Es Kopi Susu", 8000, "esteh"), ("kopi susu", "Kopi Susu", 7000, "esteh"),
        ("es kopi", "Es Kopi", 7000, "esteh"), ("kopi", "Kopi", 5000, "esteh"),
        ("susu hangat", "Susu Hangat", 7000, "esteh"), ("susu panas", "Susu Hangat", 7000, "esteh"),
        ("es susu", "Es Susu", 7000, "esteh"),
        ("es kelapa muda", "Es Kelapa Muda", 10000, "escampur"), ("kelapa muda", "Es Kelapa Muda", 10000, "escampur"),
        ("es buah", "Es Buah", 10000, "escampur"), ("soda gembira", "Soda Gembira", 10000, "escampur"),
        ("es teh", "Es Teh", 5000, "esteh"), ("esteh", "Es Teh", 5000, "esteh"),
        ("es jeruk", "Es Jeruk", 10000, "esjeruk"),
        ("teh hangat", "Teh Hangat", 4000, "esteh"), ("teh panas", "Teh Hangat", 4000, "esteh"),
        ("jeruk hangat", "Jeruk Hangat", 5000, "esjeruk"), ("jeruk panas", "Jeruk Hangat", 5000, "esjeruk"),
        ("air mineral", "Air Mineral", 4000, "esteh"), ("air putih", "Air Putih", 3000, "esteh"),
        ("kerupuk", "Kerupuk", 3000, "kerupuk"),
        ("ayam bakar", "Ayam Bakar", 18000, "bakar"),
        ("sop buah", "Sop Buah", 12000, "escampur"),
        ("es krim", "Es Krim", 10000, "escampur"),
        ("pop ice strawberry leci", "Pop Ice Strawberry Leci", 5000, "escampur"),
        ("pop ice", "Pop Ice Strawberry Leci", 5000, "escampur"),
        ("bakso", "Bakso Biasa", 10000, "bakso")]
# Harga TIAP menu terpisah dan bisa diatur sendiri-sendiri di panel
# (Mie Ayam, Es Teh, dst. tidak ikut harga Bakso Biasa). Tersimpan di
# bakso.conf, diteruskan env BAKSO_MENU_PRICES + event live "prices".
MENU_MIN_PRICES = {"es-teh-jumbo": 15000, "bakso-jumbo": 45000, "bakso-bola": 500000,
                   "mie-ayam-bakso-pangsit": 25000,
                   "mie-ayam-bakso-urat": 26000}
MENU_MAX_PRICES = {"bakso-bola": 2000000}
def _clamp_price(v, default=10000, slug=None):
    try: v = int(v)
    except (TypeError, ValueError): v = default
    return max(MENU_MIN_PRICES.get(slug, 500),
               min(MENU_MAX_PRICES.get(slug, 100000),
                   round(v / 500) * 500))
MENU_ITEMS = [('bakso-biasa', 'Bakso Biasa', 10000), ('bakso-urat', 'Bakso Urat', 15000), ('bakso-halus', 'Bakso Halus', 12000), ('bakso-telur', 'Bakso Telur', 14000), ('bakso-beranak', 'Bakso Beranak', 50000), ('bakso-pedas', 'Bakso Pedas', 15000), ('bakso-mercon', 'Bakso Mercon', 18000), ('bakso-jumbo', 'Bakso Jumbo', 45000), ('bakso-keju', 'Bakso Keju', 17000), ('bakso-campur', 'Bakso Campur', 18000), ('bakso-tetelan', 'Bakso Tetelan', 18000), ('bakso-iga', 'Bakso Iga', 25000), ('bakso-bakar', 'Bakso Bakar', 10000), ('bakso-tusuk', 'Bakso Tusuk', 8000), ('bakso-goreng', 'Bakso Goreng', 10000), ('tahu-bakso', 'Tahu Bakso', 10000), ('siomay-bakso', 'Siomay Bakso', 12000), ('bakso-aci', 'Bakso Aci', 10000), ('mie-ayam', 'Mie Ayam', 12000), ('mie-ayam-bakso', 'Mie Ayam Bakso', 17000), ('mie-bakso', 'Mie Bakso', 15000), ('mie', 'Mie', 8000), ('pangsit-bakso', 'Pangsit Bakso', 14000), ('pangsit-kuah', 'Pangsit Kuah', 12000), ('es-teh', 'Es Teh', 5000), ('es-teh-jumbo', 'Es Teh Jumbo', 15000), ('es-teh-manis', 'Es Teh Manis', 5000), ('kopi', 'Kopi', 5000), ('kopi-susu', 'Kopi Susu', 7000), ('es-kopi', 'Es Kopi', 7000), ('es-kopi-susu', 'Es Kopi Susu', 8000), ('susu-hangat', 'Susu Hangat', 7000), ('es-susu', 'Es Susu', 7000), ('es-kelapa-muda', 'Es Kelapa Muda', 10000), ('es-buah', 'Es Buah', 10000), ('soda-gembira', 'Soda Gembira', 10000), ('es-jeruk', 'Es Jeruk', 10000), ('es-campur', 'Es Campur', 8000), ('teh-hangat', 'Teh Hangat', 4000), ('jeruk-hangat', 'Jeruk Hangat', 5000), ('air-mineral', 'Air Mineral', 4000), ('air-putih', 'Air Putih', 3000), ('kerupuk', 'Kerupuk', 3000), ('bakso-natal', 'Bakso Natal', 18000), ('bakso-tahun-baru', 'Bakso Tahun Baru', 20000), ('kolak-takjil', 'Kolak Takjil', 8000), ('bakso-ketupat', 'Bakso Ketupat', 20000), ('bakso-merah-putih', 'Bakso Merah Putih', 17000), ('bakso-labu', 'Bakso Labu', 16000), ('bakso-hoki', 'Bakso Hoki', 19000), ('bakso-bola', 'Bakso Bola', 500000), ('bakso-sapi', 'Bakso Sapi', 25000), ('mie-ayam-bakso-pangsit', 'Mie Ayam Bakso Pangsit', 25000), ('mie-ayam-bakso-urat', 'Mie Ayam Bakso Urat', 26000), ('es-boba', 'Es Boba', 10000), ('jus-buah-naga', 'Jus Buah Naga', 10000), ('jus-mangga', 'Jus Mangga', 10000), ('ayam-bakar', 'Ayam Bakar', 18000), ('sop-buah', 'Sop Buah', 12000), ('es-krim', 'Es Krim', 10000), ('pop-ice-strawberry-leci', 'Pop Ice Strawberry Leci', 5000)]
MENU_DEFAULT_PRICES = {slug: price for slug, _label, price in MENU_ITEMS}
MENU_LABEL_SLUG = {label: slug for slug, label, _price in MENU_ITEMS}
MENU_PRICES = dict(MENU_DEFAULT_PRICES)
def apply_menu_prices(raw):
    """Terima dict slug->harga atau teks slug:harga,slug:harga."""
    global BAKSO_PRICE
    if isinstance(raw, str):
        raw = dict(part.split(":", 1) for part in raw.split(",") if ":" in part)
    if isinstance(raw, dict):
        # v1.0.146: Es Jeruk sudah ada sejak lama (bukan menu
        # dobel); harga resmi barunya Rp10rb. Save/pengaturan
        # lama yang masih tepat harga default lama Rp6rb
        # bermigrasi ke Rp10rb; harga custom pemilik lain
        # dibiarkan. Es Teh lama tidak disentuh sama sekali.
        try:
            if int(raw.get("es-jeruk")) == 6000:
                raw = dict(raw); raw["es-jeruk"] = 10000
        except (TypeError, ValueError):
            pass
        for slug, price in raw.items():
            if slug in MENU_PRICES:
                MENU_PRICES[slug] = _clamp_price(price, MENU_DEFAULT_PRICES[slug], slug)
    # Migrasi pengaturan/save lama: menu berbatas minimum yang
    # masih di bawah batasnya naik ke harga resmi, walau raw tidak
    # menyebut slug itu (Jumbo 45rb, Bola 500rb, Mie Ayam Bakso
    # Pangsit 25rb, Mie Ayam Bakso Urat 26rb).
    for slug, minimum in MENU_MIN_PRICES.items():
        MENU_PRICES[slug] = _clamp_price(
            MENU_PRICES.get(slug, minimum), minimum, slug)
    BAKSO_PRICE = MENU_PRICES["bakso-biasa"]
    return dict(MENU_PRICES)
BAKSO_PRICE = _clamp_price(os.environ.get("BAKSO_PRICE", "10000"))
MENU_PRICES["bakso-biasa"] = BAKSO_PRICE
apply_menu_prices(os.environ.get("BAKSO_MENU_PRICES", ""))
def menu_price(label, base=None):
    slug = MENU_LABEL_SLUG.get(label)
    return (_clamp_price(MENU_PRICES[slug], MENU_DEFAULT_PRICES[slug], slug)
            if slug else _clamp_price(base or BAKSO_PRICE))

# --- v1.0.157 Mesin harga pasar bahan (RAM cache) ---
# JUJUR: basis harga bahan pokok daerah Jakarta internal (perkiraan
# wajar pasar Jakarta, BUKAN data live eksternal terverifikasi dan
# bukan klaim real-time). Fluktuasi simulasi deterministik seed
# tanggal: restart tidak loncat liar. Semua hitungan berat maks
# 1x/10 menit ke tabel RAM; frame/order/chat hanya baca dict O(1).
# Mode default "pasar" (algoritma). Harga manual pemilik (panel/chat
# owner) mengunci menu itu (MENU_PRICE_LOCKS) dan tidak ditimpa
# algoritma; harga lama dari env/save TIDAK dianggap kunci.
HARGA_MODE = os.environ.get("BAKSO_HARGA_MODE", "pasar").strip().lower()
MENU_PRICE_LOCKS = set()
# bahan: (label, harga dasar Jakarta Rp/kg atau Rp/unit, amplitudo)
BAHAN_JAKARTA = {
 "daging_sapi": ("Daging sapi", 135000, .045), "tepung": ("Tepung terigu", 12000, .02),
 "mie": ("Mie basah", 18000, .025), "telur": ("Telur ayam", 28000, .05),
 "cabai": ("Cabai rawit", 45000, .09), "teh": ("Teh", 60000, .02),
 "gula": ("Gula pasir", 17500, .025), "es": ("Es batu", 3000, .03),
 "susu": ("Susu", 22000, .03), "buah": ("Buah segar", 30000, .06),
 "minyak": ("Minyak goreng", 19000, .03), "gas_listrik": ("Gas/listrik", 15000, .015),
 "kemasan": ("Kemasan", 8000, .02), "ayam": ("Ayam", 38000, .05),
 "kopi": ("Kopi", 90000, .03), "keju": ("Keju", 110000, .03),
 "air": ("Air mineral", 4000, .01), "soda": ("Soda", 12000, .02),
 "tapioka": ("Tapioka", 14000, .025), "pangsit": ("Kulit pangsit", 25000, .03),
}
# resep gram per menu (kategori); biaya = gram/1000*harga bahan
def _resep(slug):
    if slug.startswith("bakso") or slug in ("tahu-bakso","siomay-bakso"):
        r={"daging_sapi":90,"tepung":35,"gas_listrik":20,"kemasan":15}
        if "jumbo" in slug or "beranak" in slug: r["daging_sapi"]=260
        if slug=="bakso-bola": r["daging_sapi"]=4500
        if "pedas" in slug or "mercon" in slug: r["cabai"]=25
        if "telur" in slug: r["telur"]=60
        if "keju" in slug: r["keju"]=40
        if "sapi" in slug or "iga" in slug or "tetelan" in slug: r["daging_sapi"]=160
        if "aci" in slug: r={"tapioka":120,"gas_listrik":20,"kemasan":15}
        return r
    if slug.startswith("mie"):
        r={"mie":140,"ayam":50,"gas_listrik":20,"kemasan":15}
        if "bakso" in slug: r["daging_sapi"]=70; r["tepung"]=25
        if "pangsit" in slug: r["pangsit"]=50
        if "urat" in slug: r["daging_sapi"]=110
        return r
    if slug.startswith("pangsit"): return {"pangsit":90,"ayam":50,"minyak":20,"gas_listrik":15,"kemasan":15}
    if "teh" in slug:
        jumbo = "jumbo" in slug
        return {"teh":12 if jumbo else 6,"gula":45 if jumbo else 25,"es":250 if jumbo else 140,"kemasan":30 if jumbo else 15,"air":500 if jumbo else 250}
    if "kopi" in slug:
        r={"kopi":18,"gula":20,"kemasan":15}
        if "susu" in slug: r["susu"]=120
        if slug.startswith("es"): r["es"]=150
        return r
    if "susu" in slug: return {"susu":200,"gula":15,"es":120,"kemasan":15}
    if "jus" in slug or "buah" in slug or "kelapa" in slug or "campur" in slug:
        return {"buah":180,"gula":25,"es":180,"susu":60,"kemasan":20}
    if "boba" in slug: return {"tapioka":60,"gula":40,"susu":150,"es":180,"kemasan":20}
    if "jeruk" in slug: return {"buah":150,"gula":25,"es":180,"kemasan":15}
    if "soda" in slug: return {"soda":250,"susu":60,"es":180,"kemasan":15}
    if "air" in slug: return {"air":600,"kemasan":20}
    if "kerupuk" in slug: return {"tepung":60,"minyak":30,"kemasan":10}
    return {"tepung":80,"gas_listrik":20,"kemasan":15}
RESEP_MENU = {slug:_resep(slug) for slug,_l,_p in MENU_ITEMS}
MARGIN_PERSEN = 0.45      # untung target 45% dari biaya
MARGIN_MIN_RP = 2500      # atau minimal Rp2.500/menu (yang lebih besar)
PASAR_CACHE = {"at":0.0,"bahan":{},"biaya":{},"margin":{},"alasan":"basis Jakarta internal"}
def _faktor_bahan(key, now):
    # deterministik: gelombang halus + offset harian seed tanggal,
    # total dibatasi amplitudo bahan (batas naik/turun harian).
    import hashlib, math as _m
    amp = BAHAN_JAKARTA[key][2]
    hari = int(now//86400)
    h = int(hashlib.sha256(f"{key}:{hari}".encode()).hexdigest()[:8],16)/0xffffffff
    fase = (int(hashlib.sha256(key.encode()).hexdigest()[:6],16)%628)/100.0
    gelombang = _m.sin(now/21600.0 + fase)  # siklus 6 jam, halus
    return 1.0 + amp*(0.6*gelombang + 0.8*(h-0.5))
def hitung_harga_pasar(now=None, bahan_override=None, sumber=None):
    """Precompute tabel harga semua menu sekali; hasil cache RAM."""
    global BAKSO_PRICE
    now = time.time() if now is None else now
    bahan = ({k:int(bahan_override[k]) for k in BAHAN_JAKARTA} if bahan_override else {k: round(v[1]*_faktor_bahan(k,now)) for k,v in BAHAN_JAKARTA.items()})
    biaya={}; margin={}; baru={}
    for slug,_label,default in MENU_ITEMS:
        c = sum(g/1000.0*bahan[b] for b,g in RESEP_MENU[slug].items())
        c += 1200  # operasional tetap per porsi (tenaga/sewa alokasi)
        biaya[slug]=round(c)
        target = c + max(c*MARGIN_PERSEN, MARGIN_MIN_RP)
        # kalibrasi ke harga resmi: indeks biaya vs biaya dasar resep
        c0 = sum(g/1000.0*BAHAN_JAKARTA[b][1] for b,g in RESEP_MENU[slug].items())+1200
        indeks = c/c0 if c0 else 1.0
        harga = default*indeks
        # plafon anti-loncat: maks +25% / min -15% dari harga resmi
        harga = max(default*0.85, min(default*1.25, harga))
        harga = _clamp_price(harga, default, slug)
        margin[slug]=round(harga-c)
        baru[slug]=harga
    berubah=[]
    if HARGA_MODE=="pasar":
        for slug,harga in baru.items():
            if slug in MENU_PRICE_LOCKS: continue
            if MENU_PRICES.get(slug)!=harga:
                berubah.append((slug,MENU_PRICES.get(slug),harga))
                MENU_PRICES[slug]=harga
        BAKSO_PRICE=MENU_PRICES["bakso-biasa"]
    PASAR_CACHE.update({"at":now,"bahan":bahan,"biaya":biaya,"margin":margin,
        "alasan":sumber or "basis Jakarta internal, fluktuasi deterministik, margin 45%/min Rp2.500"})
    if berubah:
        print("harga pasar bahan (basis Jakarta internal) diperbarui: "+
              ", ".join(f"{s} {a}->{b}" for s,a,b in berubah[:8])+
              (f" (+{len(berubah)-8} menu)" if len(berubah)>8 else ""), flush=True)
    return dict(MENU_PRICES)
def maybe_refresh_market(now=None):
    now = time.time() if now is None else now
    maybe_poll_harga(now)
    if HARGA_STATE["sumber"]=="github-actions" and now<=HARGA_STATE["expires_at"]: return False
    if HARGA_STATE["sumber"]=="github-actions": HARGA_STATE["sumber"]="lokal"  # kedaluwarsa: algoritma lokal lagi
    if now-PASAR_CACHE["at"]>=600:  # maks 1x/10 menit
        hitung_harga_pasar(now); return True
    return False

# --- v1.0.158 Harga bahan dari GitHub Actions (bertanda tangan) ---
# Private key HANYA di GitHub Secrets; panel hanya public key.
# Poll ETag 30 menit di thread latar; frame hanya baca RAM.
# Gagal/verifikasi buruk/kedaluwarsa/rollback -> cache lama atau
# algoritma lokal v1.0.157. Tidak ada secret di panel/repo/log.
HARGA_URL = os.environ.get("BAKSO_HARGA_URL",
    "https://raw.githubusercontent.com/hozin-king/hozin-panel/data-harga/harga.json")
HARGA_PUBKEY_HEX = os.environ.get("BAKSO_HARGA_PUBKEY_HEX", "").strip().lower()
HARGA_CACHE_FILE = os.environ.get("BAKSO_HARGA_CACHE", ".harga-bahan-cache.json")
HARGA_STATE = {"etag": "", "version": 0, "next_poll": 0.0, "sumber": "lokal", "expires_at": 0}

def _ed25519_verify(pub, msg, sig):
    """Verifikasi Ed25519 murni Python (RFC 8032), tanpa dependensi."""
    import hashlib
    if len(pub) != 32 or len(sig) != 64: return False
    q = 2**255 - 19; l = 2**252 + 27742317777372353535851937790883648493
    d = -121665 * pow(121666, q-2, q) % q
    I = pow(2, (q-1)//4, q)
    def xrecover(y):
        xx = (y*y-1) * pow(d*y*y+1, q-2, q) % q
        x = pow(xx, (q+3)//8, q)
        if (x*x-xx) % q: x = x*I % q
        if x % 2: x = q-x
        return x
    def decodeint(b): return int.from_bytes(b, "little")
    def decodepoint(b):
        y = decodeint(b) & (2**255-1); sign = b[31] >> 7
        x = xrecover(y)
        if x & 1 != sign: x = q-x
        return (x, y)
    def edwards(P, Q):
        x1,y1 = P; x2,y2 = Q
        den = pow(1+d*x1*x2*y1*y2, q-2, q); den2 = pow(1-d*x1*x2*y1*y2, q-2, q)
        return ((x1*y2+x2*y1)*den % q, (y1*y2+x1*x2)*den2 % q)
    def scalarmult(P, e):
        if e == 0: return (0,1)
        Q = scalarmult(P, e//2); Q = edwards(Q,Q)
        return edwards(Q,P) if e & 1 else Q
    try:
        By = 4*pow(5, q-2, q) % q; B = (xrecover(By), By)
        A = decodepoint(pub); R = decodepoint(sig[:32]); S = decodeint(sig[32:])
        if S >= l: return False
        h = decodeint(hashlib.sha512(sig[:32]+pub+msg).digest())
        return scalarmult(B, S) == edwards(R, scalarmult(A, h))
    except Exception:
        return False

def _harga_canonical(payload):
    return json.dumps(payload, sort_keys=True, separators=(",",":"),
                      ensure_ascii=False).encode()

def validasi_envelope_harga(env, now=None, versi_min=0):
    """Return payload sah atau None. Tolak sig rusak/kedaluwarsa/rollback."""
    now = time.time() if now is None else now
    try:
        if not HARGA_PUBKEY_HEX: return None
        payload, sig = env["payload"], bytes.fromhex(env["sig"])
        if not _ed25519_verify(bytes.fromhex(HARGA_PUBKEY_HEX),
                               _harga_canonical(payload), sig): return None
        if payload["skema"] != 1 or payload["basis"] != "Jakarta internal": return None
        if int(payload["version"]) <= int(versi_min): return None  # anti-rollback
        if not (int(payload["issued_at"]) - 300 <= now <= int(payload["expires_at"])): return None
        if int(payload["expires_at"]) - int(payload["issued_at"]) > 86400: return None
        if not (8 <= len(str(payload["nonce"])) <= 64): return None
        bahan = payload["bahan"]
        if set(bahan) != set(BAHAN_JAKARTA): return None
        for k, v in bahan.items():
            dasar = BAHAN_JAKARTA[k][1]
            if not isinstance(v, int) or not (dasar*0.5 <= v <= dasar*2): return None
        return payload
    except Exception:
        return None

def _terapkan_payload_harga(payload):
    hitung_harga_pasar(bahan_override=payload["bahan"],
        sumber=f"GitHub Actions bertanda tangan v{payload['version']} basis Jakarta internal")
    HARGA_STATE.update(version=int(payload["version"]), sumber="github-actions", expires_at=int(payload["expires_at"]))

def _muat_cache_harga():
    try:
        with open(HARGA_CACHE_FILE, "rb") as f: env = json.loads(f.read(65536))
        payload = validasi_envelope_harga(env, versi_min=0)
        if payload: _terapkan_payload_harga(payload); return True
    except Exception: pass
    return False

def poll_harga_github():
    """Satu poll ETag; hemat CPU/egress. Return status string."""
    import urllib.request, urllib.error
    if not HARGA_PUBKEY_HEX: return "nonaktif: public key belum dipasang"
    if not HARGA_URL.startswith("https://raw.githubusercontent.com/hozin-king/hozin-panel/"):
        return "ditolak: URL di luar allowlist"
    req = urllib.request.Request(HARGA_URL, headers={
        "User-Agent": "hozin-panel-harga/1",
        **({"If-None-Match": HARGA_STATE["etag"]} if HARGA_STATE["etag"] else {})})
    try:
        with urllib.request.urlopen(req, timeout=5) as r:
            raw = r.read(65537)
            if len(raw) > 65536: return "ditolak: payload terlalu besar"
            env = json.loads(raw)
            payload = validasi_envelope_harga(env, versi_min=HARGA_STATE["version"])
            if not payload: return "ditolak: verifikasi gagal, cache lama dipertahankan"
            HARGA_STATE["etag"] = r.headers.get("ETag", "")
            _terapkan_payload_harga(payload)
            tmp = HARGA_CACHE_FILE + ".tmp"
            with open(tmp, "wb") as f: f.write(raw)
            os.replace(tmp, HARGA_CACHE_FILE)
            print(f"harga bahan GitHub Actions v{payload['version']} diterapkan (bertanda tangan)", flush=True)
            return "diterapkan"
    except urllib.error.HTTPError as e:
        return "304 tidak berubah" if e.code == 304 else f"gagal HTTP {e.code}, cache lama dipertahankan"
    except Exception as e:
        return f"gagal {type(e).__name__}, cache lama dipertahankan"

def maybe_poll_harga(now=None):
    now = time.time() if now is None else now
    if now < HARGA_STATE["next_poll"]: return False
    HARGA_STATE["next_poll"] = now + 1800  # 30 menit
    import threading
    threading.Thread(target=poll_harga_github, daemon=True,
                     name="harga-github").start()
    return True

_muat_cache_harga() or hitung_harga_pasar()
def fmt_uang(v):
    """Format uang ringkas dan logis: Rp500, Rp14rb, Rp4,1jt, Rp1,2M.

    Skala naik tiap seribu (rb -> jt -> M -> T), satu angka desimal
    dibulatkan setengah ke atas dan nol desimal dibuang. Nilai yang
    pembulatannya mencapai 1.000 pada satu skala dipromosikan ke skala
    berikutnya (Rp999.950 -> Rp1jt, bukan Rp1.000rb).
    """
    try:
        v = int(round(float(v or 0)))
    except (TypeError, ValueError):
        v = 0
    sign = "-" if v < 0 else ""
    v = abs(v)
    if v < 1000:
        return f"{sign}Rp{v}"
    scales = ((1_000_000_000_000, "T"), (1_000_000_000, "M"),
              (1_000_000, "jt"), (1_000, "rb"))
    for i, (div, suffix) in enumerate(scales):
        if v < div:
            continue
        tenths = (v * 10 + div // 2) // div
        if tenths >= 10_000 and i > 0:
            div, suffix = scales[i - 1]
            tenths = (v * 10 + div // 2) // div
        whole, frac = divmod(tenths, 10)
        return f"{sign}Rp{whole}" + (f",{frac}" if frac else "") + suffix
    return f"{sign}Rp{v}"  # tidak tercapai; v >= 1000 selalu kena skala rb
def fmt_rb(v):
    # Nama lama dipertahankan untuk pemanggil yang ada; formatnya kini
    # mengikuti skala uang penuh, bukan selalu ribu.
    return fmt_uang(v)
def fmt_k(v):
    # Papan menu tanpa awalan Rp, skala sama: 14rb / 1,5jt / 1,2M.
    text = fmt_uang(v)
    return text.replace("Rp", "", 1)
def menu_by_label(label):
    for _kw, lab, price, kind in MENU:
        if lab == label: return lab, menu_price(lab, price), kind
    return "Bakso Biasa", BAKSO_PRICE, "bakso"
def _norm_chat(msg):
    """Normalisasi pesan chat: huruf kecil, emoji/tanda baca jadi spasi,
    spasi rangkap dirapikan. "BAKSO NATAL!!", "bakso-natal", "Bakso🎄Natal"
    semua jadi "bakso natal"."""
    m = re.sub(r"[^0-9a-z]+", " ", (msg or "").lower())
    return " ".join(m.split())
def _norm_order(msg):
    """Bahasa alami chat: pisahkan huruf-angka (esteh1, 2bakso),
    rapikan ejaan umum (mi ayam, baksoo, esteh, donk)."""
    m = _norm_chat(msg)
    m = re.sub(r"([a-z])(\d)", r"\1 \2", m)
    m = re.sub(r"(\d)([a-z])", r"\1 \2", m)
    alias = {"mi": "mie", "baksoo": "bakso", "baso": "bakso",
             "pedes": "pedas", "esteh": "es teh",
             "esjeruk": "es jeruk", "esboba": "es boba", "mieayam": "mie ayam",
             "donk": "dong", "plis": "tolong", "please": "tolong",
             "pengen": "mau", "pingin": "mau", "ingin": "mau",
             "order": "pesan", "mesan": "pesan", "pesen": "pesan",
             "gua": "aku", "gue": "aku", "gw": "aku",
             "bg": "bang", "jum": "jumbo", "jumb": "jumbo",
             "popice": "pop ice", "eskrim": "es krim",
             "strawberi": "strawberry", "stroberi": "strawberry"}
    m = " ".join(alias.get(w, w) for w in m.split())
    # v1.0.162 'bakso nya satu pake kecap' = Bakso Biasa, bukan
    # menu dinamis 'Bakso Nya'; 'nya' sesudah menu dibuang.
    m = re.sub(r"\b(bakso|mie|es teh|esteh) nya\b", r"\1", m)
    # "pop ice rasa strawberry leci" = Pop Ice Strawberry Leci
    m = re.sub(r"\bpop ice rasa\b", "pop ice", m)
    return m
_QTY_WORDS = {"satu": 1, "se": 1, "dua": 2, "tiga": 3, "empat": 4,
              "lima": 5, "enam": 6, "tujuh": 7, "delapan": 8,
              "sembilan": 9, "sepuluh": 10}
def _order_qty(text):
    m = _norm_order(text)
    mm = re.search(r"\bx\s*(\d{1,2})\b|\b(\d{1,2})\s*x\b", m)
    if mm: return max(1, min(99, int(mm.group(1) or mm.group(2))))
    mm = re.search(r"\b(\d{1,2})\s*(?:porsi|gelas|bungkus|biji|buah|mangkok|mangkuk)?\b", m)
    if mm: return max(1, min(99, int(mm.group(1))))
    for w, n in _QTY_WORDS.items():
        if re.search(rf"\b{w}\s*(?:porsi|gelas|bungkus|biji|buah|mangkok|mangkuk)?\b", m):
            return n
    if re.search(r"\bse(?:porsi|gelas|bungkus|biji|buah|mangkok|mangkuk)\b", m):
        return 1
    return 1
def _is_sapi_question(msg):
    """Kalimat tanya soal sapi/lembu bukan pesanan dan bukan menu
    baru: 'apakah ada sapi di sini?', 'lembu ada tak bang?'."""
    m = _norm_order(msg)
    if not re.search(r"\b(?:sapi|lembu)\b", m):
        return False
    return bool(re.search(
        r"\bapakah\b|\bada\s+(?:sapi|lembu)\b|"
        r"\b(?:sapi|lembu)\s+ada\s+tak\b|\bada\s+tak\b|"
        r"\bdi\s+sini\b|\bkah\b", m))
def _is_bot_or_example(name, msg):
    """Bot/Nightbot/perintah/contoh pesanan bukan order (v1.0.162).

    Respons Nightbot '!menu' berisi contoh 'ketik bakso mercon
    esteh' dan dulu terbaca pesanan sungguhan. Nama bot, pesan
    diawali '!', atau frasa contoh/misalnya/ketik-untuk-pesan
    tidak pernah jadi order, termasuk dari owner.
    """
    n = _norm_chat(name or "")
    m = _norm_chat(msg or "")
    if "nightbot" in n or n in ("bot", "streamelements", "streamlabs"):
        return True
    if m.startswith("!"):
        return True
    return bool(re.search(
        r"\b(contoh|misalnya|misal|example)\b|"
        r"ketik\b[^.]{0,60}\b(untuk|buat)\s+(pesan|order|memesan)\b|"
        r"cara\s+(pesan|order|memesan)\b", m))
def _sapi_order_tokens(tokens):
    """Token 'sapi' tunggal hanya jadi Bakso Sapi dalam konteks
    pesanan jelas: jumlah bersebelahan, kata pesan/mau/beli,
    penghubung menu lain, atau berdiri sendiri sebagai pesanan.
    Kalimat tanya dibuang token sapi/lembu-nya supaya tidak jadi
    pesanan/menu baru."""
    m = " ".join(tokens)
    if _is_sapi_question(m):
        out = []
        i = 0
        while i < len(tokens):
            if tokens[i] == "bakso" and i + 1 < len(tokens) and tokens[i + 1] in ("sapi", "lembu"):
                i += 2
            elif tokens[i] in ("sapi", "lembu"):
                i += 1
            else:
                out.append(tokens[i]); i += 1
        return out
    out = []
    for i, tok in enumerate(tokens):
        if tok != "sapi" or (out and out[-1] == "bakso"):
            out.append(tok)
            continue
        prev = tokens[i - 1] if i else ""
        nxt = tokens[i + 1] if i + 1 < len(tokens) else ""
        jelas = (
            _qty_token(prev) is not None or _qty_token(nxt) is not None
            or prev in ("mau", "pesan", "beli", "minta", "order",
                        "tambah", "sama", "dan", "plus")
            or nxt in ("sama", "dan", "plus", "dong", "ya", "bang",
                       "kak", "x")
            or len(tokens) == 1)
        if jelas:
            out.extend(["bakso", "sapi"])
        else:
            out.append(tok)
    return out

def _jumbo_order_tokens(tokens):
    """Token 'jumbo' tunggal jadi Bakso Jumbo hanya dalam
    konteks pesanan jelas: berdiri sendiri, jumlah/kata pesan/
    penghubung bersebelahan, atau ada menu lain disebut
    'esteh jumbo' adalah Es Teh Jumbo (menu sendiri), bukan
    Bakso Jumbo: 'bakso mercon esteh jumbo' = Mercon + Es Teh Jumbo.
    Di luar konteks itu (mis. 'pesawat jumbo lewat') bukan
    pesanan dan bukan menu baru."""
    menu_words = {"bakso", "mie", "es", "esteh", "kopi", "teh",
                  "urat", "mercon", "beranak", "pangsit", "sapi"}
    ada_menu_lain = any(t in menu_words for t in tokens)
    out = []
    for i, tok in enumerate(tokens):
        if tok != "jumbo" or (out and out[-1] in ("bakso", "teh")):
            out.append(tok)
            continue
        prev = tokens[i - 1] if i else ""
        nxt = tokens[i + 1] if i + 1 < len(tokens) else ""
        jelas = (
            ada_menu_lain or len(tokens) == 1
            or _qty_token(prev) is not None or _qty_token(nxt) is not None
            or prev in ("mau", "pesan", "beli", "minta", "tambah",
                        "sama", "dan", "plus")
            or nxt in ("sama", "dan", "plus", "dong", "ya", "bang",
                       "kak", "x"))
        if jelas:
            out.extend(["bakso", "jumbo"])
        else:
            out.append(tok)
    return out
def find_menu(msg):
    if _is_sapi_question(msg):
        # Tanya sapi/lembu bukan pesanan; menu lain yang disebut
        # eksplisit tetap boleh terbaca sesudah token sapi dibuang.
        msg = " ".join(_sapi_order_tokens(_norm_order(msg).split()))
        if not msg:
            return None
    m = " ".join(_jumbo_order_tokens(_sapi_order_tokens(_norm_order(msg).split())))
    squashed = m.replace(" ", "")
    for kw, label, price, kind in MENU:
        if kw in m or kw.replace(" ", "") in squashed:
            return label, menu_price(label, price), kind
    return None
_QTY_UNITS = {"porsi", "gelas", "bungkus", "biji", "buah", "mangkok",
              "mangkuk", "x"}
def _qty_token(tok):
    """Nilai jumlah dari satu token (angka/kata/seporsi), atau None."""
    if tok.isdigit() and len(tok) <= 2:
        return max(1, min(99, int(tok)))
    if tok in _QTY_WORDS:
        return _QTY_WORDS[tok]
    if tok in ("seporsi", "segelas", "sebungkus", "sebiji", "sebuah",
               "semangkok", "semangkuk"):
        return 1
    return None
_MENU_KEYWORDS_CACHE = [None, None]
def _menu_keywords():
    # v1.0.160: kata kunci menu di-precompute RAM; dulu daftar
    # ~120 kata kunci dibangun+diurutkan ulang TIAP pesan chat.
    sig = (len(MENU), MENU[0][1] if MENU else "", MENU[-1][1] if MENU else "")
    if _MENU_KEYWORDS_CACHE[0] != sig:
        _MENU_KEYWORDS_CACHE[0] = sig
        _MENU_KEYWORDS_CACHE[1] = sorted(
            ((tuple(_norm_order(kw).split()), label, price, kind)
             for kw, label, price, kind in MENU
             for kw in (kw, label)),
            key=lambda item: -len(item[0]))
    return _MENU_KEYWORDS_CACHE[1]
def _scan_menus(tokens):
    """Semua menu yang disebut dalam token chat, urut kemunculan:
    [(awal, akhir, menu_tuple), ...]. Di tiap posisi kata kunci
    terpanjang menang, jadi 'mie ayam bakso' satu menu (bukan
    'mie ayam' + 'bakso') dan menu berikutnya tetap terbaca walau
    tanpa kata penghubung: 'mie ayam bakso esteh' dua menu."""
    # Nama lengkap menu ikut jadi kata kunci: sebagian menu hanya
    # punya kata kunci pendek ('urat', 'ketupat', 'merah putih'),
    # tanpa ini 'bakso urat' terbaca dua menu ('bakso' + 'urat').
    keywords = _menu_keywords()
    found = []
    i = 0
    while i < len(tokens):
        for kw, label, price, kind in keywords:
            if kw and tokens[i:i + len(kw)] == list(kw):
                found.append((i, i + len(kw),
                              (label, menu_price(label, price), kind)))
                i += len(kw)
                break
        else:
            i += 1
    return found
def wants_takeaway(msg):
    """Minta dibungkus eksplisit: "dibungkus", "bungkus aja",
    "bawa pulang", "take away". Bukan satuan jumlah "2 bungkus"."""
    m = _norm_chat(msg)
    return bool(re.search(
        r"\bdi\s*bungkus\b|\bbungkus(?:in)?\s+(?:aja|saja|ya|dong)\b|"
        r"\bbawa\s+pulang\b|\btake\s*away\b|\bbuat\s+dibawa\b", m))

def parse_orders(msg):
    """[(menu_tuple, jumlah), ...] dari bahasa alami, termasuk
    'es teh 1 donk', 'aku pesan es teh1', 'aku mau bakso natal',
    'dua mie ayam sama es teh x2', dan pesanan gabungan dengan atau
    tanpa tanda tambah/kata penghubung: 'mie ayam bakso + esteh'
    maupun 'mie ayam bakso esteh' sama-sama dua menu. Jumlah boleh
    di depan atau belakang tiap menu ('2 mie ayam bakso esteh 3').
    Menu sama digabung jumlahnya."""
    # '+' dan '&' dipertahankan sebagai kata penghubung supaya
    # 'mie ayam bakso + 3 esteh' jelas jumlahnya milik esteh,
    # sedangkan tanpa tanda pun menu berikutnya tetap terbaca.
    m = _norm_order(re.sub(r"\+", " plus ", msg or "").replace("&", " dan "))
    # v1.0.179 CTA permanen "Ketik 1 = Bakso Biasa": komentar
    # persis "1"/"satu"/"pesan 1" adalah pesanan Bakso Biasa x1.
    # Hanya bentuk persis itu; angka lain (jawaban kuis harga,
    # "10 ribu", jumlah tanpa menu) tidak berubah jadi pesanan.
    if m.split() in (["1"], ["satu"], ["pesan", "1"], ["ketik", "1"]):
        return [(menu_by_label("Bakso Biasa"), 1)]
    tokens = _jumbo_order_tokens(_sapi_order_tokens(m.split()))
    m = " ".join(tokens)
    scanned = _scan_menus(tokens)
    if not scanned:
        # Bentuk menyatu tanpa spasi ('baksonatal') tetap tertangkap.
        menu = find_menu(m)
        return [(menu, _order_qty(m))] if menu else []
    # Jumlah dicari di celah sebelum/di antara/sesudah menu, diproses
    # kiri ke kanan. Celah di antara dua menu: jumlah sesudah kata
    # penghubung milik menu berikutnya ('+ 3 esteh'), jumlah dengan
    # tanda x milik menu sebelumnya ('mie ayam x2 esteh'), selain itu
    # milik menu sebelumnya kecuali menu itu sudah punya jumlah
    # ('2 mie ayam 3 esteh' = mie 2, esteh 3).
    qtys = [None] * len(scanned)
    bounds = [(0, scanned[0][0])]
    bounds += [(scanned[i][1], scanned[i + 1][0])
               for i in range(len(scanned) - 1)]
    bounds.append((scanned[-1][1], len(tokens)))
    connectors = {"sama", "dan", "plus", "tambah"}
    for gap_idx, (lo, hi) in enumerate(bounds):
        qty_at = next(
            (j for j in range(lo, hi)
             if _qty_token(tokens[j]) is not None
             and not (j > lo and tokens[j - 1] in ("level", "lv",
                                                   "harga", "rp"))),
            None)
        if qty_at is None:
            continue
        if gap_idx == 0:
            owner = 0
        elif gap_idx == len(bounds) - 1:
            owner = len(scanned) - 1
        elif any(tok in connectors for tok in tokens[lo:qty_at]):
            owner = gap_idx
        elif tokens[qty_at - 1:qty_at] == ["x"] or \
                tokens[qty_at + 1:qty_at + 2] == ["x"]:
            owner = gap_idx - 1
        elif qtys[gap_idx - 1] is not None:
            owner = gap_idx
        else:
            owner = gap_idx - 1
        if qtys[owner] is None:
            qtys[owner] = _qty_token(tokens[qty_at])
    found = {}
    for (_start, _end, menu), qty in zip(scanned, qtys):
        qty = qty or 1
        if menu[0] in found:
            found[menu[0]] = (found[menu[0]][0],
                              min(99, found[menu[0]][1] + qty))
        else:
            found[menu[0]] = (menu, qty)
    return list(found.values())
# ---------- perintah harga dari pemilik di chat live ----------
# Pemilik mengetik di komentar live chat, mis. "harga naik 1rb"
# (TAMBAH 1rb: Rp10rb -> Rp11rb, bukan jadi 1rb) / "harga +1rb" /
# "harga tambah 1rb" / "harga turun 1rb" / "harga mie ayam naik 2rb"
# / "harga semua turun 500": harga
# langsung berubah di live dan tersinkron ke panel (bakso.conf),
# jadi tidak hilang saat game restart. Penonton biasa yang mengetik
# perintah sama TIDAK mengubah harga.
def is_owner(name, identity=None):
    """Pemilik HANYA dikenali dari bukti yang tidak bisa dipalsukan
    penonton biasa (v1.0.101/T16):

    1. Badge OWNER YouTube (authorBadges OWNER / pytchat isOwner)
       -> identity["owner"].
    2. channel_id yang sama persis dengan channel_id pemilik yang
       dikonfigurasi eksplisit: env BAKSO_OWNER_CHANNEL_ID /
       YT_OWNER_CHANNEL_ID (pisah koma), atau entri berbentuk
       channel ID (UC...) / "tiktok:<id>" di BAKSO_OWNER.
    3. TikTok unique_id (display_id) yang sama dengan username
       TikTok pemilik terkonfigurasi (TIKTOK_USERNAME), dibuktikan
       identity TikTok (channel_id "tiktok:..." + username/
       unique_id), atau entri nama di BAKSO_OWNER dalam konteks
       TikTok yang sama.

    Nama tampil TIDAK PERNAH cukup: penonton bisa mengganti nama
    tampil YouTube/TikTok jadi mirip handle pemilik ("@hozinwate",
    "Hozin King") tanpa badge, dan itu wajib ditolak. Karena itu
    parameter name sengaja tidak dipakai untuk keputusan ini, dan
    handle YouTube (YT_HANDLE) tidak lagi memberi hak harga."""
    if not isinstance(identity, dict):
        return False
    if identity.get("owner"):
        return True
    def _norm(v):
        return re.sub(r"[^0-9a-z._]+", "",
                      str(v or "").strip().lstrip("@").lower())
    cid = str(identity.get("channel_id") or "").strip()
    # --- channel_id pemilik terkonfigurasi (cocok persis) ---
    configured_ids = set()
    for env_name in ("BAKSO_OWNER_CHANNEL_ID", "YT_OWNER_CHANNEL_ID"):
        for part in os.environ.get(env_name, "").split(","):
            if part.strip():
                configured_ids.add(part.strip())
    owner_names = set()  # entri nama BAKSO_OWNER: hanya konteks TikTok
    for extra in os.environ.get("BAKSO_OWNER", "").split(","):
        extra = extra.strip()
        if not extra:
            continue
        if extra.startswith("tiktok:") or re.fullmatch(
                r"UC[0-9A-Za-z_-]{22}", extra):
            configured_ids.add(extra)
        elif _norm(extra):
            owner_names.add(_norm(extra))
    if cid and cid in configured_ids:
        return True
    # --- TikTok unique_id pemilik ---
    if cid.startswith("tiktok:"):
        unique = _norm(identity.get("unique_id")
                       or identity.get("username") or "")
        if unique and TIKTOK_USER and unique == _norm(TIKTOK_USER):
            return True
        if unique and unique in owner_names:
            return True
    return False

def _price_cmd_amount(raw, m):
    """Nominal perintah harga dari teks mentah (koma desimal dan titik
    ribuan Indonesia tidak boleh hilang oleh normalisasi chat:
    '1,5rb' = 1500 bukan 5000, '1.000' = 1000 bukan 500)."""
    raw = (raw or "").lower()
    mm = re.search(r"(\d+(?:[.,]\d+)?)\s*(rb|ribu|k)\b", raw)
    if mm:
        return int(float(mm.group(1).replace(",", ".")) * 1000)
    if re.search(r"\bseribu\b", m):
        return 1000
    mm = re.search(r"\b(satu|dua|tiga|empat|lima|enam|tujuh|"
                   r"delapan|sembilan|sepuluh)\s*(rb|ribu)\b", m)
    if mm:
        return _QTY_WORDS[mm.group(1)] * 1000
    mm = re.search(r"\brp\s*(\d[\d.]*)", raw)
    if mm:
        return int(mm.group(1).replace(".", ""))
    mm = re.search(r"\b\d{1,3}(?:\.\d{3})+\b", raw)
    if mm:
        return int(mm.group(0).replace(".", ""))
    mm = re.search(r"\b(\d{3,6})\b", m)
    if mm:
        return int(mm.group(1))
    mm = re.search(r"\b(\d{1,2})\b", m)
    if mm:  # 'harga naik 1' di konteks ini = 1rb
        return int(mm.group(1)) * 1000
    return 1000

def parse_owner_price_cmd(text):
    """(delta_rupiah, [label menu] | 'semua') atau None.

    Ini TAMBAHAN/KURANGAN harga, bukan harga jadi: "harga naik 1rb"
    pada Bakso Rp10rb menghasilkan Rp11rb. Pola yang diterima pemilik
    di komentar live chat YouTube/TikTok:
      harga naik 1rb | harga tambah 1rb | harga +1rb
      harga turun 1rb | harga kurang 1rb | harga -1rb
      naikkan harga mie ayam 2rb | harga semua naik 500
      harga naik rp2.000 | harga naik 1,5rb | harga naik seribu
    Tanpa nominal = 1rb. Menu disebut -> menu itu saja (boleh
    beberapa); 'semua' -> semua menu; tanpa menu -> Bakso Biasa
    (harga utama di papan). Kata 'harga' wajib ada supaya komentar
    penonton biasa tidak terseret; haknya tetap hanya pemilik
    terbukti (lihat is_owner)."""
    m = _norm_order(text)
    if "harga" not in m.split():
        return None
    raw = (text or "").lower()
    naik = bool(re.search(
        r"\bnaik(?:kan)?\b|\bnaikin\b|\btambah(?:kan)?\b|\bnambah\b",
        m)) or bool(re.search(r"harga[^0-9a-z]{0,12}\+", raw))
    turun = bool(re.search(
        r"\bturun(?:kan)?\b|\bturunin\b|\bkurang(?:i|kan)?\b|"
        r"\bngurang\b", m)) or bool(
        re.search(r"harga[^0-9a-z]{0,12}-(?![a-z])", raw))
    if naik == turun:
        return None
    amount = _price_cmd_amount(raw, m)
    amount = max(500, min(50000, round(amount / 500) * 500))
    if re.search(r"\bsemua\b|\bseluruh\b", m):
        return (amount if naik else -amount), "semua"
    labels = []
    for _s, _e, menu in _scan_menus(_sapi_order_tokens(
            ["mau" if w == "harga" else w for w in m.split()])):
        if menu[0] in MENU_LABEL_SLUG and menu[0] not in labels:
            labels.append(menu[0])
    return (amount if naik else -amount), labels or ["Bakso Biasa"]

def owner_price_hint_needed(text):
    """Pemilik mengetik 'harga 1rb' tanpa naik/turun: ambigu (tambah
    atau harga jadi), jadi jangan diubah diam-diam; Scene membalas
    petunjuk sintaksnya di banner live."""
    m = _norm_order(text)
    return ("harga" in m.split()
            and parse_owner_price_cmd(text) is None
            and bool(re.search(r"\d|\bseribu\b|\brb\b|\bribu\b", m)))

def sync_prices_to_panel():
    """Kirim harga terkini ke panel (localhost) supaya tersimpan di
    bakso.conf dan panel menampilkan harga yang sama. Gagal diam:
    harga tetap berlaku di live + tersimpan di state game."""
    port = os.environ.get("PANEL_PORT", "").strip()
    if not port.isdigit():
        return
    def kirim():
        try:
            import urllib.parse
            body = urllib.parse.urlencode(
                {f"price_{slug}": price
                 for slug, price in MENU_PRICES.items()}).encode()
            req = urllib.request.Request(
                f"http://127.0.0.1:{port}/internal/bakso/prices",
                data=body)
            with urllib.request.urlopen(req, timeout=5) as r:
                r.read()
            print("harga tersinkron ke panel", flush=True)
        except Exception as e:
            print(f"sinkron harga ke panel gagal ({e}); "
                  "harga tetap berlaku di live", flush=True)
    threading.Thread(target=kirim, daemon=True).start()

# Menu baru dari pesanan penonton yang belum ada: otomatis ditambahkan
# dengan harga wajar menurut jenisnya, tersimpan di state game, lalu
# bisa dipesan lagi seperti menu biasa. Dibatasi 50 (v1.0.101): chat
# ramai/berniat jahat tidak bisa menumbuhkan MENU tanpa batas (biaya
# _scan_menus per pesan + state tersimpan); menu dinamis tertua
# dieviksi FIFO saat menu ke-51 masuk. Menu bawaan tidak pernah
# dieviksi, dan pelanggan yang sedang memegang menu tereviksi tetap
# dilayani dari tuple pesanannya (menu_by_label jatuh ke Bakso Biasa
# hanya saat labelnya dicari ulang).
DYNAMIC_MENU_MAX = 50
DYNAMIC_MENUS = {}
def _dynamic_price(label):
    m = _norm_order(label)
    if any(w in m for w in ("lobster", "wagyu", "steak", "sushi", "salmon")): return 30000
    if any(w in m for w in ("pizza", "burger", "seafood", "udang", "cumi", "kepiting", "rendang", "sate")): return 22000
    if any(w in m for w in ("nasi", "ayam", "bebek", "ikan", "soto", "rawon", "bakso", "mie", "ramen", "pasta")): return 18000
    if m.startswith("es ") or any(w in m for w in ("jus", "kopi", "susu", "soda", "boba", "matcha", "coklat", "teh")): return 8000
    if any(w in m for w in ("gorengan", "martabak", "donat", "roti", "kue", "tempe", "tahu", "kerupuk")): return 8000
    return 15000
def register_dynamic_menu(label, price=None, kind=None):
    label = " ".join(str(label or "").split()).title()[:32]
    # Alias menu resmi minuman tidak boleh jadi menu dinamis
    # dobel dari save lama (Jus Naga = Jus Buah Naga, dst.).
    label = {"Jus Naga": "Jus Buah Naga", "Boba": "Es Boba",
             "Esjeruk": "Es Jeruk", "Esteh": "Es Teh"}.get(label, label)
    if not label: return None
    # v1.0.162 menu dinamis generik warisan save lama ('Beli',
    # 'Bakso Nya', 'Minum Buat Keluarga') dibersihkan: tidak
    # didaftarkan lagi, jadi 'gua beli 50' tidak jadi Beli x20.
    _norm_label = _norm_order(label)
    # v1.0.177 cek label mentah juga: _norm_order membuang
    # 'nya' sesudah bakso sehingga 'Bakso Nya' lolos jadi
    # menu dinamis warisan state lama di log Kas.
    if _norm_chat(label) in ("beli", "bakso nya", "bg", "bang",
                             "minum buat keluarga") or \
            _norm_label in ("beli", "bakso nya", "minum buat keluarga") or \
            all(w in _GENERIC_ORDER_WORDS for w in _norm_label.split()):
        return menu_by_label("Bakso Biasa") if _norm_label.startswith("bakso") else None
    existing = menu_by_label(label)
    if existing[0] == label: return existing
    price = _clamp_price(price or _dynamic_price(label), _dynamic_price(label))
    kind = kind or ("esteh" if _norm_order(label).startswith("es ") or
                    any(w in _norm_order(label) for w in ("jus", "kopi", "susu", "soda", "boba")) else "bakso")
    # Cap 50 + eviksi tertua (urutan sisip DYNAMIC_MENUS) sebelum
    # menambah yang baru, supaya MENU dan state tidak tumbuh liar.
    while len(DYNAMIC_MENUS) >= DYNAMIC_MENU_MAX:
        oldest = next(iter(DYNAMIC_MENUS))
        del DYNAMIC_MENUS[oldest]
        MENU[:] = [m for m in MENU if m[1] != oldest]
    DYNAMIC_MENUS[label] = {"price": price, "kind": kind}
    MENU.insert(0, (_norm_order(label), label, price, kind))
    return label, price, kind
def restore_dynamic_menus(raw):
    if isinstance(raw, dict):
        # State lama bisa berisi >50: ambil 50 entri valid TERBARU
        # (urutan sisip dipertahankan), jangan register semuanya.
        valid = [(label, data) for label, data in raw.items()
                 if isinstance(data, dict)][-DYNAMIC_MENU_MAX:]
        for label, data in valid:
            register_dynamic_menu(label, data.get("price"), data.get("kind"))
_GENERIC_ORDER_WORDS = {
    "beli", "mau", "pesan", "minta", "tolong", "boleh", "ada", "jual",
    "minum", "makanan", "makan", "toko", "warung", "keluarga", "dong",
    "ya", "kak", "bang", "bg", "mas", "mbak", "aku", "saya", "lagi", "buat",
    "untuk", "nya", "ini", "itu", "aja", "saja", "menu", "harga",
    "level", "antre", "stok", "ruko", "joget", "lompat", "halo", "hai",
    "like", "subscribe", "share", "pulang", "pergi", "lihat", "nonton",
    "main", "tidur", "duduk", "berdiri", "traktir", "yang", "apa",
    "lengkap", "kecap", "pake", "pakai", "gua", "gue", "gw",
}
_KNOWN_FOOD_WORDS = {
    "bakso", "mie", "nasi", "ayam", "bebek", "ikan", "sate", "es",
    "jus", "kopi", "susu", "soda", "boba", "gorengan", "martabak",
    "soto", "sop", "pizza", "burger", "sushi", "ramen", "seafood",
    "udang", "cumi", "rendang", "bubur", "lontong", "siomay",
    "batagor", "pempek", "kebab", "donat", "roti", "kue", "pasta",
    "spaghetti", "steak", "rawon", "pecel", "ketoprak", "matcha",
    "coklat", "kwetiau", "bihun", "capcay", "hotdog", "kentang",
}
def requested_new_menu(msg):
    """Menu baru HANYA frasa makanan/minuman jelas (v1.0.160).

    Kata kerja/generik bukan menu: 'beli minum 28 buat keluarga',
    'mau beli dong', 'aku mau beli toko nya' -> None. Menu resmi
    yang sudah terbaca (termasuk gabungan) dilayani apa adanya.
    """
    if _is_sapi_question(msg) or _is_bot_or_example("", msg):
        return None
    m = _norm_order(msg)
    if parse_orders(m):
        return None
    unavailable = detect_unavailable_menu(m)
    if unavailable:
        return unavailable
    mm = re.search(r"\b(?:aku\s+)?(?:mau|pesan|beli|minta|tolong|boleh|ada|jual)\s+(.+)$", m)
    if not mm:
        return None
    phrase = re.split(r"\b(?:buat|untuk|dong|ya|kak|bang|mas|mbak|tolong)\b", mm.group(1))[0]
    words = [w for w in phrase.split()
             if w not in _QTY_WORDS and not w.isdigit()
             and w not in _QTY_UNITS]
    # Buang kata kerja beruntun di depan ('mau beli X' -> X).
    while words and words[0] in _GENERIC_ORDER_WORDS:
        words.pop(0)
    if not words or len(words) > 4:
        return None
    if any(w in _GENERIC_ORDER_WORDS for w in words):
        return None
    if not any(w in _KNOWN_FOOD_WORDS for w in words):
        return None
    return " ".join(words).title()

# Makanan/minuman yang TIDAK dijual warung: penonton memintanya ->
# menu baru otomatis berharga wajar (bukan diam / salah pesan).
UNAVAILABLE_FOODS = [
    "nasi goreng", "nasi padang", "nasi ayam", "nasi bebek", "nasi",
    "sate", "rendang", "ayam goreng", "bebek goreng",
    "pizza", "burger", "sushi", "ramen", "pasta", "spaghetti",
    "steak", "seafood", "soto", "rawon", "gado gado", "pecel",
    "bubur ayam", "bubur", "lontong", "ketoprak", "batagor",
    "pempek", "martabak", "gorengan", "tempe", "tahu goreng",
    "ikan bakar", "udang", "cumi", "kepiting", "kebab", "hotdog",
    "kentang goreng", "roti bakar", "donat", "kue",
    "matcha", "coklat",
    "mie goreng", "mie kuah", "kwetiau", "bihun", "capcay",
    "bakso cumi", "bakso lobster",
    "bakso wagyu", "bakso salmon", "es coklat",
]
_BAKSO_VARIANTS = {"natal", "tahun", "ketupat", "merah", "labu", "hoki",
                   "urat", "mercon", "beranak", "telur", "biasa", "sapi", "bola", "lembu",
                   "tusuk", "bakar", "jumbo", "keju", "campur", "tetelan", "halus", "iga", "goreng", "aci",
                   "asli", "satu", "dua", "tiga", "pedas", "enak",
                   "es", "esteh", "esjeruk", "esboba", "jus", "boba", "kopi", "teh", "susu",
                   "air", "soda", "kerupuk", "pangsit", "mie", "ayam",
                   "sama", "dan", "plus", "tambah", "dong", "ya", "nya", "kecap", "lengkap", "pake", "pakai",
                   "bg", "bang", "kak", "mas", "mbak"}
def detect_unavailable_menu(msg):
    """Makanan dikenal yang belum ada / varian bakso asing.

    v1.0.160: pola umum mau/beli+X DIHAPUS -- pola itu yang
    membuat 'mau beli dong' jadi menu Beli dan 'beli minum 28
    buat keluarga' jadi Minum Buat Keluarga.
    """
    if _is_sapi_question(msg):
        return None
    m = _norm_order(msg)
    if not m:
        return None
    words = m.split()
    for i, w in enumerate(words[:-1]):
        if w == "bakso" and words[i + 1] not in _BAKSO_VARIANTS \
                and words[i + 1].isalpha():
            return f"Bakso {words[i + 1].title()}"
    for food in UNAVAILABLE_FOODS:
        if re.search(rf"\b{re.escape(food)}\b", m):
            return food.title()
    return None

# ---------- sumber event ----------
def file_watcher():
    path, pos = "events.txt", 0
    while True:
        try:
            if os.path.exists(path):
                with open(path, encoding="utf-8", errors="ignore") as f:
                    f.seek(pos); lines = f.readlines(); pos = f.tell()
                for ln in lines:
                    ln = ln.strip()
                    if ln:
                        name, _, msg = ln.partition("|")
                        classify(name.strip() or "Penonton", msg.strip() or ln)
        except OSError:
            pass
        time.sleep(1)

def classify(name, msg, identity=None):
    m = _norm_chat(msg)
    if _is_bot_or_example(name, msg):
        push("comment", name, msg, identity); return
    if parse_owner_price_cmd(msg):
        # Perintah harga pemilik (atau percobaan penonton, ditolak di
        # Scene) harus sampai ke _interactive utuh: tanpa ini kata
        # "subscribe/share/like/menu" di kalimat yang sama membuat
        # perintahnya hilang jadi event lain.
        push("comment", name, msg, identity)
    elif "superchat" in m or "super chat" in m: push("superchat", name, msg, identity)
    elif any(w in m for w in ("unsubscribe", "unsub", "batal subscribe",
                              "berhenti langganan")):
        push("unsubscribe", name, msg, identity)
    elif any(w in m for w in ("unlike", "dislike", "tidak suka",
                              "batal like")):
        # v1.0.135: "dislike" mengandung "like" -- dulu terbaca
        # LIKE, sekarang benar unlike.
        push("unlike", name, msg, identity)
    elif re.search(r"\b(?:jangan|tidak|belum|nggak|gak|ga|no)\s+"
                   r"(?:subscribe|subs|subrek|like)\b", m):
        # "jangan/belum subscribe" bukan klaim subscribe.
        push("comment", name, msg, identity)
    elif re.search(r"\b(?:subscribe|subs|subrek)\b", m):
        # Kata utuh saja: "subsidi" bukan subscribe. Klaim chat
        # ini popup bernama; jumlah resmi YouTube (v1.0.135)
        # yang membuktikan tombolnya benar-benar ditekan, dan
        # detektor jumlah tidak menghitung orang yang sama dobel.
        push("subscribe", name, msg, identity)
    elif "share" in m or "bagikan" in m:       push("share", name, msg, identity)
    elif find_menu(msg):                       push("order", name, msg, identity)
    elif re.search(r"\blike\b", m):           push("like", name, msg, identity)
    else:                                      push("comment", name, msg, identity)

class Handler(BaseHTTPRequestHandler):
    def handle_error(self, request, client_address):
        # v1.0.154: panel menutup preview di tengah kirim =
        # BrokenPipe/ConnectionReset biasa, bukan traceback log.
        exc = __import__("sys").exc_info()[1]
        if isinstance(exc, (BrokenPipeError, ConnectionResetError)):
            return
        super().handle_error(request, client_address)
    def do_GET(self):
        try:
            self._do_GET()
        except (BrokenPipeError, ConnectionResetError):
            pass
    def _do_GET(self):
        # Hanya pratinjau JPEG untuk panel (localhost saja, server ini
        # memang bind 127.0.0.1). Publik mengakses lewat panel /live.
        if self.path.split("?")[0] == "/chat-status.json":
            with _chat_status_lock:
                body = json.dumps(CHAT_STATUS).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers(); self.wfile.write(body); return
        if self.path.split("?")[0] != "/preview.jpg":
            self.send_response(404); self.end_headers(); return
        body = _preview_jpeg()
        if not body:
            self.send_response(503); self.end_headers(); return
        self.send_response(200)
        self.send_header("Content-Type", "image/jpeg")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        try:
            self.wfile.write(body)
        except (BrokenPipeError, OSError):
            pass
    def do_POST(self):
        # Event panel (localhost 8765). Ack harus jujur (v1.0.101/T18):
        # kind yang tidak dikenal dibalas 400 ok:false, BUKAN jatuh ke
        # classify("Penonton","") lalu tetap ok:true seperti dulu --
        # itu sebabnya sakelar Bot Chat panel terlihat berhasil padahal
        # tidak pernah sampai ke Scene. Payload chat tes panel memang
        # tanpa kind ({name,text}) dan tetap lewat classify.
        status, body = 200, b'{"ok":true}'
        try:
            length = int(self.headers.get("Content-Length", 0) or 0)
            if length < 0:
                raise ValueError("Content-Length negatif")
            data = json.loads(self.rfile.read(length) or b"{}")
            if not isinstance(data, dict):
                raise ValueError("payload bukan objek JSON")
            kind = str(data.get("kind") or "").strip()
            if kind == "bot_config":
                # Teruskan ke Scene live lewat antrean event bersama:
                # Scene.handle -> bot_apply_config mengubah BOT modul
                # scene yang sedang tampil (termasuk sesudah hot-reload,
                # karena antrean diteruskan ke modul baru), jadi
                # nyala/mati berlaku tanpa restart game. Jangan
                # bot_apply_config langsung di sini: handler ini milik
                # modul lama sesudah hot-reload, BOT-nya bukan BOT scene.
                bot = data.get("bot")
                if not isinstance(bot, dict):
                    status = 400
                    body = b'{"ok":false,"error":"bot_config tanpa objek bot"}'
                elif not push("bot_config", "Panel", "", {},
                              extra={"bot": bot}):
                    status = 503
                    body = b'{"ok":false,"error":"antrean event penuh, bot_config tidak terkirim"}'
            elif kind == "tts":
                push("tts", "Panel", "", {},
                     extra={"voice": str(data.get("voice", ""))[:20],
                            "test": bool(data.get("test"))})
            elif kind == "price":
                push("price", "Panel", "", {}, extra={"price": int(data.get("price", 0) or 0)})
            elif kind == "prices":
                push("prices", "Panel", "", {},
                     extra={"prices": data.get("prices") if isinstance(data.get("prices"), dict) else {}})
            elif kind == "uji_ramai":
                push("uji_ramai", "Panel",
                     "uji ramai on" if data.get("on") else "uji ramai off",
                     {}, extra={"on": bool(data.get("on"))})
            elif kind == "saweria":
                push("saweria", str(data.get("name", "Anonim"))[:40],
                     str(data.get("message", ""))[:160],
                     {"username": str(data.get("name", ""))},
                     extra={"amount": int(data.get("amount", 0) or 0),
                            "donation_id": str(data.get("donation_id", ""))[:80]})
            elif kind == "":
                # Chat tes panel {name,text}: identitas dari payload
                # HTTP tidak dipercaya (T16) -- channel_id/username/
                # owner karangan pengirim tidak boleh memberi hak
                # perintah harga. Identitas asli hanya dari pembaca
                # chat YouTube/TikTok di proses ini.
                classify(str(data.get("name", "Penonton")),
                         str(data.get("text", "")), {})
            else:
                status = 400
                body = json.dumps(
                    {"ok": False,
                     "error": f"kind tidak dikenal: {kind[:40]}"}
                ).encode()
                print(f"event panel ditolak, kind tidak dikenal: "
                      f"{kind[:40]}", flush=True)
        except Exception:
            status, body = 400, b'{"ok":false}'
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body))); self.end_headers()
        try:
            self.wfile.write(body)
        except (BrokenPipeError, OSError):
            pass
    def log_message(self, *a): pass

class _ReuseHTTPServer(HTTPServer):
    allow_reuse_address = True
    daemon_threads = True

def http_server():
    for attempt in range(10):
        try:
            _ReuseHTTPServer(("127.0.0.1", 8765), Handler).serve_forever()
            return
        except OSError as e:
            print(f"Port event 8765 masih dipakai proses lama ({e}); "
                  f"coba lagi {attempt + 1}/10...", flush=True)
            time.sleep(2)
    print("Port event 8765 tetap bentrok; tombol Tes/Coba tidak aktif, "
          "live tetap jalan. Stop proses lama lalu Start lagi.", flush=True)

def parse_live_page(final_url, html):
    """Ambil video ID live dari URL akhir redirect / canonical / og:url."""
    vid = extract_video_id(final_url)
    if vid: return vid
    for pat in (r'rel="canonical" href="https://www\.youtube\.com/watch\?v=([A-Za-z0-9_-]{11})"',
                r'property="og:url" content="https://www\.youtube\.com/watch\?v=([A-Za-z0-9_-]{11})"',
                r'"canonicalBaseUrl":"/watch\?v=([A-Za-z0-9_-]{11})"'):
        m = re.search(pat, html or "")
        if m: return m.group(1)
    return ""

_YT_CTX = {"client": {"clientName": "WEB",
                      "clientVersion": "2.20261201.00.00",
                      "hl": "id", "gl": "ID"}}
def _yt_api(path, payload, timeout=15):
    body = json.dumps({"context": _YT_CTX, **payload}).encode()
    req = urllib.request.Request(
        f"https://www.youtube.com/youtubei/v1/{path}",
        data=body, headers={**_YT_HEADERS,
                            "Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read().decode("utf-8", "ignore"))
def _detect_live_api(handle):
    """Deteksi live tanpa halaman HTML: resolve_url @handle/live ->
    watchEndpoint.videoId. Dari IP datacenter sandbox halaman HTML
    bisa diblokir/consent, API ini jalur berbeda."""
    data = _yt_api("navigation/resolve_url",
                   {"url": f"https://www.youtube.com/@{handle}/live"},
                   timeout=8)
    vid = str(((data.get("endpoint") or {}).get("watchEndpoint") or {})
              .get("videoId", ""))
    return vid if re.fullmatch(r"[A-Za-z0-9_-]{11}", vid) else ""
_detect_html_at = [0.0]
# v1.0.134: dua live jalan bersamaan (Bakso + Hujan ASMR) membuat
# @handle/live ambigu -- terbukti 27 Des 20.28 chat Bakso
# tersinkron ke video "Hujan Asmr" dan komentar Bakso tidak
# terbaca. Live dikenali dari judulnya: judul mengandung
# hujan/asmr = live kedua, tidak pernah dibaca chat Bakso;
# judul mengandung bakso diprioritaskan.
_live_title_cache = {}
def _judul_live_hujan(title):
    t = str(title or "").lower()
    return "hujan" in t or "asmr" in t
def _judul_live_bakso(title):
    return "bakso" in str(title or "").lower()
def _live_title(vid):
    if not vid:
        return ""
    if vid in _live_title_cache:
        return _live_title_cache[vid]
    try:
        data = _yt_api("player", {"videoId": vid}, timeout=8)
        title = str((data.get("videoDetails") or {}).get("title") or "")
    except Exception:
        return ""
    if title:
        if len(_live_title_cache) > 64:
            _live_title_cache.clear()
        _live_title_cache[vid] = title
    return title
def _streams_video_ids(html):
    out = []
    for m in re.finditer(r'"videoId":"([A-Za-z0-9_-]{11})"', html or ""):
        if m.group(1) not in out:
            out.append(m.group(1))
        if len(out) >= 12:
            break
    return out
_streams_at = [0.0]
_streams_cache = [""]  # v1.0.136 hasil terakhir /streams; throttle mengembalikan ini, bukan ""
def _detect_bakso_streams(handle):
    """Cari live Bakso di tab /streams saat @handle/live menunjuk
    Hujan: verifikasi isLive + judul tiap kandidat teratas."""
    if time.monotonic() - _streams_at[0] < 5:  # v1.0.139: cari Bakso lebih cepat saat @handle/live menunjuk Hujan
        # v1.0.136: throttle DULU mengembalikan "" tiap 5 detik di
        # antara pencarian /streams 15 detik. Supervisor menganggap
        # "" = kandidat hilang dan mereset hitungan pending 2x,
        # jadi chat yang menempel di Hujan tidak PERNAH pindah ke
        # Bakso (pola bakso,"","",bakso tidak pernah 2x berturut).
        # Kembalikan hasil terakhir selama masa throttle.
        return _streams_cache[0]
    _streams_at[0] = time.monotonic()
    try:
        req = urllib.request.Request(
            f"https://www.youtube.com/@{handle}/streams",
            headers=_YT_HEADERS)
        with urllib.request.urlopen(req, timeout=10) as r:
            html = r.read(2_000_000).decode("utf-8", "ignore")
    except Exception as e:
        _chat_error("deteksi-streams", e)
        return _streams_cache[0]
    cadangan = ""
    for vid in _streams_video_ids(html)[:10]:
        live, _started = _live_info(vid)
        if not live:
            continue
        title = _live_title(vid)
        if _judul_live_bakso(title):
            _streams_cache[0] = vid
            return vid
        if not cadangan and not _judul_live_hujan(title):
            cadangan = vid
    _streams_cache[0] = cadangan
    return cadangan
def detect_live_id(handle):
    try:
        vid = _detect_live_api(handle)
        if vid:
            if not _judul_live_hujan(_live_title(vid)):
                return vid
            bakso = _detect_bakso_streams(handle)
            if bakso:
                return bakso
            # @handle/live menunjuk Hujan dan Bakso belum ketemu:
            # kosong (mencari) lebih benar daripada membaca chat
            # Hujan ke game Bakso.
            return ""
    except Exception as e:
        _chat_error("deteksi-api", e)
    # v1.0.139 deteksi jalan tiap 2 detik: fallback halaman HTML
    # (unduh s.d. 2 MB) dibatasi 10 detik sekali supaya jalur API
    # yang macet tidak membebani CPU/uplink sandbox.
    if time.monotonic() - _detect_html_at[0] < 10:
        return ""
    _detect_html_at[0] = time.monotonic()
    for url in (f"https://www.youtube.com/@{handle}/live",
                f"https://www.youtube.com/@{handle}/live?app=desktop"):
        try:
            vid = _detect_live_url(url)
            if vid and not _judul_live_hujan(_live_title(vid)):
                return vid
            if vid:
                return _detect_bakso_streams(handle)
        except Exception:
            continue
    return ""
def _detect_live_url(url):
    req = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/120 Safari/537.36",
                                               "Accept-Language": "id-ID,id;q=0.9",
                                               "Cache-Control": "no-cache",
                                               "Pragma": "no-cache"})
    with urllib.request.urlopen(req, timeout=5) as r:
        html = r.read(2_000_000).decode("utf-8", "ignore")
        return parse_live_page(r.geturl(), html)

# Dedupe pesan chat antar pembaca (pytchat + fallback Innertube):
# ID pesan yang sudah diproses disimpan persisten supaya restart tidak
# memutar ulang chat lama, tapi pesan yang terlewat pytchat (terbukti:
# "BAKSO NATAL" pemilik channel ada di halaman live_chat tapi tidak
# pernah sampai) tetap terbaca sekali oleh fallback.
_CHAT_SEEN_FILE = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                               "chat-seen.txt")
_chat_seen = []
_chat_seen_set = set()
_chat_lock = threading.Lock()
try:
    with open(_CHAT_SEEN_FILE) as _f:
        _chat_seen = [ln.strip() for ln in _f if ln.strip()][-800:]
    _chat_seen_set = set(_chat_seen)
except OSError:
    pass
_chat_seen_dirty = [False]
CHAT_STATUS = {"video_id": "", "source": "", "readers": {},
               "last_poll": 0, "last_msg": 0, "last_text": "",
               "count": 0, "error": "",
               # v1.0.103: jumlah penonton bersamaan (concurrent),
               # bukan total views. None = belum terbaca/tidak live.
               "viewers_youtube": None, "viewers_youtube_at": 0,
               "viewers_youtube_peak": 0,
               "viewers_tiktok": None, "viewers_tiktok_at": 0,
               "viewers_tiktok_peak": 0,
               # v1.0.135 jumlah resmi YouTube: like video live
               # ini + subscriber channel (deteksi subscribe/
               # like asli dari kenaikan jumlahnya).
               "likes_youtube": None, "likes_youtube_at": 0,
               "subs_youtube": None, "subs_youtube_at": 0,
               "subs_youtube_text": "",
               # v1.0.107 Penggemar Teratas versi panel: top 10
               # nama/@handle + poin SQLite (BUKAN XP resmi
               # YouTube, yang tidak terbaca tanpa login).
               "top_fans": [], "top_fans_at": 0,
               # Mahkota resmi YouTube #1-#3 yang terlihat dari
               # badge chat: [{rank, name, seen_at}], maks 3.
               "crowns": [],
               # v1.0.117 sinkron live terbaru: keadaan sinkron,
               # video hasil deteksi @handle/live terakhir, bukti
               # video sekarang masih live, waktu mulai live, dan
               # kapan sinkron terakhir dicek (epoch detik).
               "sync_state": "mencari", "detected_video_id": "",
               "is_live": None, "live_started_at": 0,
               "sync_checked_at": 0,
               # v1.0.139 status delay jujur: tunggu polling
               # terakhir yang diminta pembaca, umur event
               # terakhir/maksimum di antrean game, dan isi
               # antrean saat status dibaca panel.
               "chat_poll_wait_ms": None,
               "event_age_ms": None, "event_age_max_ms": 0,
               "event_queue": 0,
               "delay_target_detik": DELAY_TARGET_DETIK}
_chat_status_lock = threading.Lock()
def _chat_status(**kw):
    with _chat_status_lock:
        CHAT_STATUS.update(kw)
def _chat_reader_ok(name, wait=None):
    with _chat_status_lock:
        CHAT_STATUS["readers"][name] = int(time.time())
        CHAT_STATUS["last_poll"] = int(time.time())
        if wait is not None:
            CHAT_STATUS["chat_poll_wait_ms"] = int(round(wait * 1000))
def _chat_poll_wait(timeout_ms, cap):
    """Tunggu polling chat: hormati timeoutMs YouTube, tetapi
    jangan menambah delay panel di atas cap profil v1.0.139.
    Lantai 0,1 detik mencegah loop panas/rate-limit."""
    try:
        wait = int(timeout_ms) / 1000
    except (TypeError, ValueError):
        wait = cap
    return max(0.1, min(cap, wait))
def _chat_error(name, err):
    with _chat_status_lock:
        CHAT_STATUS["error"] = f"{name}: {err}"[:220]
def _record_crown(name, identity):
    """Catat mahkota resmi YouTube #1-#3 yang terlihat saat chat.

    Hanya pemegang terakhir tiap rank yang disimpan (maks 3
    baris: rank, nama/handle, waktu terakhir terlihat). Orang
    yang sama pindah rank = baris lamanya dibuang. Ini BUKAN
    daftar penggemar teratas resmi: badge hanya ikut saat
    orangnya chat, jadi baris bisa basi bila peringkat berubah
    dan pemegang barunya belum chat. Return True bila pemegang
    rank berubah (untuk log sekali, bukan tiap pesan)."""
    identity = identity or {}
    try:
        rank = int(identity.get("fan_rank") or 0)
    except (TypeError, ValueError):
        return False
    if rank not in (1, 2, 3) or not name:
        return False
    # Kunci orang di-hash: CHAT_STATUS diteruskan apa adanya ke
    # panel, channel_id mentah tidak perlu ikut tampil.
    who = hashlib.sha1((str(identity.get("channel_id") or "").strip()
                        or str(name).strip().lstrip("@").lower()
                        ).encode()).hexdigest()[:16]
    now = int(time.time())
    with _chat_status_lock:
        crowns = [c for c in (CHAT_STATUS.get("crowns") or [])
                  if isinstance(c, dict)]
        lama = next((c for c in crowns if c.get("rank") == rank),
                    None)
        berubah = not lama or lama.get("who") != who
        crowns = [c for c in crowns
                  if c.get("rank") != rank and c.get("who") != who]
        crowns.append({"rank": rank, "name": str(name)[:40],
                       "who": who, "seen_at": now})
        crowns.sort(key=lambda c: c["rank"])
        CHAT_STATUS["crowns"] = crowns[:3]
    if berubah:
        print(f"mahkota resmi YouTube #{rank} terlihat saat chat: "
              f"{name}", flush=True)
    return berubah
def _chat_seen_writer():
    # Menulis chat-seen.txt tiap pesan memblokir event chat di disk;
    # sekarang digabung: tulis maks 1x/detik di thread latar.
    while True:
        time.sleep(1)
        if not _chat_seen_dirty[0]:
            continue
        _chat_seen_dirty[0] = False
        with _chat_lock:
            data = "\n".join(_chat_seen)
        try:
            with open(_CHAT_SEEN_FILE, "w") as f:
                f.write(data)
        except OSError:
            pass
threading.Thread(target=_chat_seen_writer, daemon=True).start()
def _emit_chat(name, msg, identity=None, kind="", mid=""):
    # Mahkota dicatat SEBELUM dedupe: pembaca lain (pytchat,
    # tanpa badge) bisa memenangkan pesan yang sama lebih dulu,
    # dan salinan Innertube yang membawa badge tidak boleh
    # hilang hanya karena pesannya dobel.
    _record_crown(name, identity)
    key = mid or f"{name}|{msg}"
    with _chat_lock:
        if key in _chat_seen_set:
            return False
        _chat_seen.append(key); _chat_seen_set.add(key)
        if len(_chat_seen) > 800:
            _chat_seen[:] = _chat_seen[-800:]
            _chat_seen_set.intersection_update(_chat_seen)
        _chat_seen_dirty[0] = True  # ditulis thread latar (debounce)
    with _chat_status_lock:
        CHAT_STATUS["count"] += 1
        CHAT_STATUS["last_msg"] = int(time.time())
        CHAT_STATUS["last_text"] = f"{name}: {msg[:80]}"
    print(f"chat masuk: {name}: {msg[:80]}", flush=True)
    if kind == "superchat" and parse_owner_price_cmd(msg):
        push("comment", name, msg, identity)
    elif kind in ("superchat", "member"):
        push(kind, name, msg, identity)
    else:
        classify(name, msg, identity)
    return True

def _runs_text(obj):
    if isinstance(obj, dict):
        if "simpleText" in obj: return str(obj["simpleText"])
        parts = []
        for r in obj.get("runs", []):
            if not isinstance(r, dict):
                continue
            if r.get("text"):
                parts.append(str(r["text"]))
            elif isinstance(r.get("emoji"), dict):
                sc = r["emoji"].get("shortcuts") or []
                parts.append(str(sc[0]) if sc else "[stiker]")
        return "".join(parts)
    return ""
# Badge yang JELAS bukan mahkota penggemar teratas: jangan pernah
# salah tangkap jadi peringkat (per badge, bukan per orang --
# pemegang mahkota boleh juga punya badge member terpisah).
_BADGE_BUKAN_MAHKOTA = ("owner", "pemilik", "moderator", "member",
                        "anggota", "sponsor", "verified",
                        "terverifikasi", "artist", "official")
_BADGE_MAHKOTA_KATA = ("top fan", "top fans", "penggemar teratas",
                       "viewer leaderboard", "fan leaderboard",
                       "leaderboard rank", "peringkat penggemar",
                       "top viewer", "penonton teratas", "crown",
                       "mahkota", "\U0001f451")
def _fan_rank_badge(icon, tooltip, label):
    """Rank mahkota #1-#3 dari SATU badge authorBadges, atau 0.

    Bentuk payload Innertube tidak didokumentasikan resmi untuk
    badge ini (library YTLiveChat membuktikan peringkat
    ViewerLeaderboardRank ikut di authorBadges), jadi pola
    dilonggarkan di iconType/tooltip/label aksesibilitas --
    tetapi hanya diterima bila ada kata mahkota/penggemar
    teratas/leaderboard ATAU tooltip/label persis "#N", dan
    rank-nya 1-3. Badge member/moderator/owner/verified selalu
    ditolak lebih dulu, walau tooltipnya mengandung angka."""
    icon = str(icon or "").upper()
    teks = f"{tooltip or ''} {label or ''}".strip().lower()
    gabung = f"{icon.lower()} {teks}"
    if icon in ("OWNER", "MODERATOR", "VERIFIED", "MEMBER") \
            or any(k in gabung for k in _BADGE_BUKAN_MAHKOTA):
        return 0
    kata = any(k in gabung for k in _BADGE_MAHKOTA_KATA) \
        or "top_fan" in icon.lower() \
        or "leaderboard" in icon.lower() \
        or "crown" in icon.lower()
    m = re.search(r"#\s*([123])\b", teks)
    if not m and kata:
        m = re.search(r"(?:rank|peringkat|nomor|no\.?)\s*#?\s*([123])\b",
                      teks) \
            or re.search(r"[_\- ]([123])$", icon)
    if m and (kata or re.fullmatch(r"#\s*[123]", teks)):
        return int(m.group(1))
    return 0
def _fan_rank_from_badges(badges):
    """Rank mahkota resmi tertinggi (angka terkecil) dari
    authorBadges satu pesan, atau 0 bila tidak ada."""
    ranks = []
    for b in badges or []:
        if not isinstance(b, dict):
            continue
        br = b.get("liveChatAuthorBadgeRenderer") or {}
        if not isinstance(br, dict):
            continue
        label = (((br.get("accessibility") or {})
                  .get("accessibilityData") or {}).get("label", ""))
        rank = _fan_rank_badge(
            (br.get("icon") or {}).get("iconType", ""),
            br.get("tooltip", ""), label)
        if rank:
            ranks.append(rank)
    return min(ranks) if ranks else 0
def parse_chat_actions(data):
    """Ambil (id, nama, pesan, channel_id, jenis, pemilik,
    rank_mahkota) dari struktur
    liveChatTextMessageRenderer/liveChatPaidMessageRenderer di mana
    pun di JSON Innertube (halaman awal maupun polling)."""
    out = []
    def walk(o):
        if isinstance(o, dict):
            for k in ("liveChatTextMessageRenderer",
                      "liveChatPaidMessageRenderer",
                      "liveChatPaidStickerRenderer",
                      "liveChatMembershipItemRenderer"):
                r = o.get(k)
                if isinstance(r, dict):
                    name = _runs_text(r.get("authorName", {}))
                    msg = _runs_text(r.get("message", {}))
                    if k == "liveChatMembershipItemRenderer" and not msg:
                        # Member baru YouTube (PERCOBAAN: payload
                        # belum terbukti dari jalur Innertube ini).
                        msg = (_runs_text(r.get("headerPrimaryText", {}))
                               or "member baru")
                    if name and msg:
                        # Badge pemilik channel: iconType OWNER atau
                        # tooltip Owner/Pemilik di authorBadges.
                        owner = False
                        for b in r.get("authorBadges") or []:
                            br = (b or {}).get(
                                "liveChatAuthorBadgeRenderer") or {}
                            icon = str((br.get("icon") or {}).get(
                                "iconType", "")).upper()
                            tip = str(br.get("tooltip", "")).lower()
                            if icon == "OWNER" or "owner" in tip \
                                    or "pemilik" in tip:
                                owner = True
                        # v1.0.107: mahkota penggemar teratas
                        # resmi #1-#3 (0 = tidak ada/tidak
                        # terbaca; XP resmi tidak ikut payload).
                        fan_rank = _fan_rank_from_badges(
                            r.get("authorBadges"))
                        out.append((str(r.get("id", "")), name, msg,
                                    str(r.get("authorExternalChannelId", "")),
                                    ("superchat" if "Paid" in k else
                                     "member" if "Membership" in k else ""),
                                    owner, fan_rank))
            for v in o.values(): walk(v)
        elif isinstance(o, list):
            for v in o: walk(v)
    walk(data)
    return out
def _initial_data(html):
    i = (html or "").find("ytInitialData")
    if i < 0: return None
    j = html.find("{", i)
    if j < 0: return None
    try:
        data, _ = json.JSONDecoder().raw_decode(html[j:])
        return data
    except Exception:
        return None
_YT_HEADERS = {"User-Agent": "Mozilla/5.0 (X11; Linux x86_64) "
               "AppleWebKit/537.36 Chrome/120 Safari/537.36",
               "Accept-Language": "id-ID,id;q=0.9",
               "Cookie": "CONSENT=YES+cb; SOCS=CAI"}
def _find_continuation(data):
    """Continuation live chat dari ytInitialData (bukan regex pertama
    di HTML yang bisa menunjuk continuation lain sesudah restart)."""
    found = []
    def walk(o):
        if isinstance(o, dict):
            conts = o.get("continuations")
            if isinstance(conts, list):
                for c in conts:
                    if isinstance(c, dict):
                        for d in c.values():
                            if isinstance(d, dict) and d.get("continuation"):
                                found.append(str(d["continuation"]))
            for v in o.values(): walk(v)
        elif isinstance(o, list):
            for v in o: walk(v)
    walk(data)
    return found[0] if found else ""
def _chat_candidates(detected, stored):
    out = []
    for v in (detected, stored):
        if v and v not in out: out.append(v)
    return out
def _parse_live_info(data):
    """(is_live, started_at_epoch) dari respons Innertube player.

    is_live True hanya bila videoDetails.isLive benar; False bila
    video live-content tetapi sudah tidak live (berakhir/offline);
    None bila respons tidak membuktikan apa-apa (jangan hukum
    kandidat karena jaringan/YouTube diam). started_at dari
    liveBroadcastDetails.startTimestamp, 0 bila tidak ada."""
    vd = (data or {}).get("videoDetails") or {}
    mf = ((data or {}).get("microformat") or {}).get(
        "playerMicroformatRenderer") or {}
    lb = mf.get("liveBroadcastDetails") or {}
    started = 0
    raw = str(lb.get("startTimestamp") or "").strip()
    if raw:
        try:
            started = int(datetime.fromisoformat(
                raw.replace("Z", "+00:00")).timestamp())
        except (ValueError, OverflowError, OSError):
            started = 0
    if vd.get("isLive"):
        return True, started
    if vd.get("isLiveContent") or lb.get("endTimestamp"):
        return False, started
    return None, started
_live_info_cache = {}
def _live_info(vid):
    """Verifikasi satu video: (is_live, started_at). Gagal jaringan
    = (None, 0), bukan bukti live berakhir. Cache 2 detik
    (v1.0.139) menyelaraskan deteksi 2 detik tanpa request
    player dobel untuk kandidat yang sama."""
    if not vid:
        return None, 0
    now = time.monotonic()
    cached = _live_info_cache.get(vid)
    if cached and now - cached[0] < 2:
        return cached[1]
    try:
        result = _parse_live_info(_yt_api("player", {"videoId": vid},
                                          timeout=8))
    except Exception as e:
        _chat_error("verifikasi-live", e)
        result = (None, 0)
    if len(_live_info_cache) > 64:
        _live_info_cache.clear()
    _live_info_cache[vid] = (now, result)
    return result
def _pilih_live_terbaru(infos):
    """Pilih video dari [(vid, is_live, started_at), ...] urut
    prioritas asal (deteksi dulu, tersimpan kemudian).

    Live terverifikasi menang, yang waktu mulainya paling baru;
    seri/tidak diketahui -> urutan asal. Berikutnya kandidat yang
    statusnya tidak terbukti (None). Kandidat yang terbukti sudah
    berakhir hanya dipilih bila tidak ada pilihan lain sama
    sekali -- pemanggil yang memutuskan menunggu deteksi ulang."""
    for want in (True, None, False):
        grup = [(vid, started or 0) for vid, live, started in infos
                if vid and live is want]
        if grup:
            # max stabil: started terbesar, seri = yang pertama.
            return max(grup, key=lambda x: x[1])[0]
    return ""
def _chat_session_stale(now, started, inner_ok, pyt_ok, api_ok=0):
    """Sesi chat dianggap macet: 10 detik tanpa satu pun pembaca
    sukses, atau semuanya tidak sukses >15 detik (v1.0.139;
    dulu 20/45 detik membuat chat mati terasa lama). Chat sepi
    bukan macet: kesehatan dari polling sukses, bukan pesan."""
    last_ok = max(inner_ok or 0, pyt_ok or 0, api_ok or 0)
    if not last_ok:
        return now - started > 10
    return now - last_ok > 15
def _chat_backoff(fails):
    # v1.0.139: gagal pertama coba lagi 1 detik (dulu 5), lalu
    # naik bertahap supaya error menetap tidak membakar CPU/log.
    return (1, 2, 5, 10, 20, 40)[min(fails, 5)]

def innertube_chat(vid, stop, health=None):
    """Fallback ringan baca live chat langsung dari YouTube:
    halaman live_chat popout (pesan awal ikut terbaca) lalu polling
    youtubei get_live_chat dengan continuation. Jalan paralel dengan
    pytchat; dedupe ID mencegah dobel."""
    fails = 0
    while not stop.is_set():
        try:
            req = urllib.request.Request(
                f"https://www.youtube.com/live_chat?is_popout=1&v={vid}",
                headers=_YT_HEADERS)
            with urllib.request.urlopen(req, timeout=15) as r:
                html = r.read(3_000_000).decode("utf-8", "ignore")
            initial = _initial_data(html)
            cont0 = _find_continuation(initial)
            if not cont0:
                cont_m = re.search(r'"continuation":"([^"]+)"', html)
                cont0 = cont_m.group(1) if cont_m else ""
            if not cont0:
                title_m = re.search(r"<title>([^<]{0,80})", html)
                raise RuntimeError(
                    "continuation live chat tidak ditemukan "
                    f"(judul halaman: {title_m.group(1) if title_m else '?'})")
            awal = parse_chat_actions(initial)
            baru = sum(1 for mid, name, msg, cid, kind, owner,
                       fan_rank in awal
                       if _emit_chat(name, msg,
                                     {"channel_id": cid, "username": name,
                                      "owner": owner,
                                      "fan_rank": fan_rank},
                                     kind, mid))
            print(f"Pembaca chat fallback jalan untuk video {vid} "
                  f"({len(awal)} pesan awal, {baru} baru).", flush=True)
            if health is not None: health["inner_ok"] = time.monotonic()
            _chat_reader_ok("halaman"); fails = 0
            cont = cont0
            ctx_m = re.search(r'"INNERTUBE_CONTEXT":(\{.*?\}),"INNERTUBE_CONTEXT_CLIENT_NAME"',
                              html, re.S)
            yt_context = None
            if ctx_m:
                try:
                    yt_context = json.loads(ctx_m.group(1))
                except Exception:
                    yt_context = None
            if not isinstance(yt_context, dict) or "client" not in yt_context:
                yt_context = {"client": {
                    "clientName": "WEB",
                    "clientVersion": "2.20261201.00.00",
                    "hl": "id", "gl": "ID"}}
            while not stop.is_set():
                body = json.dumps({
                    "context": yt_context,
                    "continuation": cont}).encode()
                req = urllib.request.Request(
                    "https://www.youtube.com/youtubei/v1/live_chat/"
                    "get_live_chat", data=body,
                    headers={**_YT_HEADERS,
                             "Content-Type": "application/json"})
                with urllib.request.urlopen(req, timeout=20) as r:
                    resp = json.loads(r.read().decode("utf-8", "ignore"))
                if health is not None: health["inner_ok"] = time.monotonic()
                _chat_reader_ok("halaman")
                for mid, name, msg, cid, kind, owner, fan_rank \
                        in parse_chat_actions(resp):
                    _emit_chat(name, msg,
                               {"channel_id": cid, "username": name,
                                "owner": owner, "fan_rank": fan_rank},
                               kind, mid)
                conts = ((resp.get("continuationContents") or {})
                         .get("liveChatContinuation") or {}).get(
                             "continuations") or []
                nxt, wait = "", 1.0
                for c in conts:
                    for kk in ("invalidationContinuationData",
                               "timedContinuationData",
                               "reloadContinuationData"):
                        d = c.get(kk) or {}
                        if d.get("continuation"):
                            nxt = d["continuation"]
                            # v1.0.139: halaman cadangan pun maks
                            # tunggu 0,5 detik (dulu 2 detik).
                            wait = _chat_poll_wait(
                                d.get("timeoutMs", 1000),
                                CHAT_PAGE_POLL_MAX_DETIK)
                if not nxt:
                    raise RuntimeError("continuation habis")
                cont = nxt
                _chat_reader_ok("halaman", wait)
                stop.wait(wait)
        except Exception as e:
            _chat_error("halaman", e)
            if not stop.is_set():
                wait = _chat_backoff(fails); fails += 1
                print(f"Pembaca chat fallback terputus ({e}); "
                      f"coba lagi {wait} detik.", flush=True)
                stop.wait(wait)

def _parse_viewership(data):
    """(jumlah penonton bersamaan, is_live) dari updated_metadata.

    originalViewCount = angka persis yang YouTube tampilkan
    ("3 sedang menonton"); bukan total views video. Hanya
    diterima bila isLive, supaya VOD tidak terbaca penonton."""
    for act in (data or {}).get("actions") or []:
        if not isinstance(act, dict):
            continue
        r = ((act.get("updateViewershipAction") or {})
             .get("viewCount") or {}).get("videoViewCountRenderer") or {}
        if not r:
            continue
        if not r.get("isLive"):
            return None, False
        raw = str(r.get("originalViewCount", "")).strip()
        if raw.isdigit():
            return int(raw), True
        txt = _runs_text(r.get("viewCount", {}))
        # Fallback hanya digit utuh berkelompok ("1.234 sedang
        # menonton"); singkatan "1,5 rb" ditolak (None) daripada
        # terbaca 15 -- salah 100x lebih buruk dari belum terbaca.
        m = re.match(r"([0-9]{1,3}(?:[.,][0-9]{3})+|[0-9]+)\s", txt)
        if m:
            return int(m.group(1).replace(".", "").replace(",", "")), True
        return None, True
    # Renderer tidak ada sama sekali = respons kosong sesaat,
    # BUKAN bukti live berakhir: (None, None) -> angka lama
    # dipertahankan, timestamp menua.
    return None, None

_viewers_fetch_lock = threading.Lock()
_viewers_log_at = 0.0
def _fetch_viewers_youtube_sync(vid):
    """Polling ringan penonton YouTube: updated_metadata ~5 KB,
    tanpa API key/login, tiap 15 detik dari supervisor chat.
    Gagal = angka lama dipertahankan + timestamp menua (panel
    menandai basi), tidak pernah mengganggu chat/live."""
    try:
        data = _yt_api("updated_metadata", {"videoId": vid}, timeout=8)
        count, is_live = _parse_viewership(data)
        likes = _parse_like_count(data)
    except Exception as e:
        global _viewers_log_at
        if time.time() - _viewers_log_at > 300:
            _viewers_log_at = time.time()
            print(f"Deteksi penonton YouTube gagal ({e}); angka "
                  "terakhir dipertahankan.", flush=True)
        return
    with _chat_status_lock:
        if CHAT_STATUS.get("video_id") != vid:
            return  # live sudah pindah; jangan timpa video baru
        if is_live and count is not None:
            CHAT_STATUS["viewers_youtube"] = count
            CHAT_STATUS["viewers_youtube_at"] = int(time.time())
            CHAT_STATUS["viewers_youtube_peak"] = max(
                CHAT_STATUS.get("viewers_youtube_peak") or 0, count)
        elif not is_live:
            CHAT_STATUS["viewers_youtube"] = None
            CHAT_STATUS["viewers_youtube_at"] = int(time.time())
    # Like asli dari respons yang sama (tanpa request tambahan):
    # kenaikan jumlah resmi = ada yang menekan tombol like.
    if likes is not None and is_live:
        _chat_status(likes_youtube=likes,
                     likes_youtube_at=int(time.time()))
        _terapkan_delta_sosial("like", vid, likes)

def _fetch_viewers_youtube(vid):
    # Async + anti-tumpuk: supervisor chat tidak pernah tertahan
    # jaringan YouTube (timeout 8 dtk) dan polling tidak dobel.
    if not _viewers_fetch_lock.acquire(blocking=False):
        return
    def jalan():
        try:
            _fetch_viewers_youtube_sync(vid)
        finally:
            _viewers_fetch_lock.release()
    threading.Thread(target=jalan, daemon=True).start()

def _parse_like_count(data):
    """Jumlah like resmi video dari updated_metadata.

    likeCountEntity.likeCountIfIndifferentNumber = total like
    sekarang untuk penonton yang belum like (kita, tanpa login);
    likeCountIfLikedNumber = total+1 hipotetis, BUKAN total.
    Terbukti di live Kas 27 Des 2026: indifferent 0 / liked 1
    cocok tombol like "0" di respons next. None bila tidak ada."""
    found = []
    def walk(o):
        if found:
            return
        if isinstance(o, dict):
            e = o.get("likeCountEntity")
            if isinstance(e, dict) and e:
                found.append(e); return
            for v in o.values(): walk(v)
        elif isinstance(o, list):
            for v in o: walk(v)
    walk(data)
    if not found:
        return None
    e = found[0]
    for k in ("likeCountIfIndifferentNumber",
              "expandedLikeCountIfIndifferent"):
        raw = e.get(k)
        if isinstance(raw, dict):
            raw = raw.get("content")
        raw = str(raw or "").strip()
        if raw.isdigit():
            return int(raw)
    return None

def _parse_subs_text(raw):
    """(jumlah, persis, teks) dari subscriberCountText YouTube.

    "692 subscriber" = persis 692 (channel Kas 27 Des 2026).
    Singkatan "1,23 rb" / "12 rb" / "1,2 jt" hanya perkiraan:
    kenaikan 1 subscriber tidak mengubah teks sampai ambang
    berikutnya, jadi deteksi per-orang hanya persis di bawah
    1000 subscriber -- dinyatakan apa adanya, tidak dikarang."""
    teks = str(raw or "").strip()
    m = re.search(r"([0-9][0-9.,]*)\s*(rb|jt|k|m)?\b", teks.lower())
    if not m:
        return None, False, teks
    angka, satuan = m.group(1), m.group(2)
    if not satuan:
        digit = angka.replace(".", "").replace(",", "")
        return (int(digit), True, teks) if digit.isdigit() else (None, False, teks)
    try:
        nilai = float(angka.replace(".", "").replace(",", ".")
                      if angka.count(",") == 1 and angka.count(".") == 0
                      else angka.replace(",", ""))
    except ValueError:
        return None, False, teks
    kali = {"rb": 1000, "k": 1000, "jt": 1000000, "m": 1000000}[satuan]
    return int(round(nilai * kali)), False, teks

_sosial_baseline = {"vid": "", "like": None, "subscribe": None}
def _terapkan_delta_sosial(kind, vid, total):
    """Bandingkan jumlah resmi dengan baseline; selisih jadi
    event anon tertahan 10 detik. Bacaan pertama = baseline
    saja (like/subscriber lama tidak dirayakan ulang). Like
    per-video: ganti video = baseline like diulang. Subscriber
    per-channel: baseline tetap melewati ganti live."""
    now = time.monotonic()
    with _sosial_lock:
        if kind == "like" and _sosial_baseline["vid"] != vid:
            _sosial_baseline["vid"] = vid
            _sosial_baseline["like"] = None
            _sosial_pending[:] = [x for x in _sosial_pending
                                  if x["kind"] != "like"]
        lama = _sosial_baseline.get(kind)
        _sosial_baseline[kind] = total
        if lama is None or total == lama:
            if lama is None:
                print(f"Deteksi {kind} YouTube: baseline jumlah "
                      f"resmi {total} (kenaikan berikutnya "
                      "dirayakan).", flush=True)
            return
        delta = total - lama
        if delta > 0:
            # Klaim chat bernama yang baru lewat = orang yang
            # sama, jangan rayakan dobel.
            segar = [t for t in _sosial_bernama.get(kind, [])
                     if now - t < 180]
            cocok = min(delta, len(segar))
            _sosial_bernama[kind] = segar[cocok:]
            sisa = delta - cocok
            if sisa > 0:
                _sosial_pending.append(
                    {"due": now + 10, "kind": kind,
                     "count": sisa, "total": total})
                print(f"Deteksi {kind} YouTube: jumlah resmi "
                      f"{lama} -> {total} (+{delta}"
                      + (f", {cocok} cocok klaim chat" if cocok else "")
                      + ").", flush=True)
        else:
            turun = -delta
            lawan = {"like": "unlike",
                     "subscribe": "unsubscribe"}[kind]
            segar = [t for t in _sosial_bernama.get(lawan, [])
                     if now - t < 180]
            cocok = min(turun, len(segar))
            _sosial_bernama[lawan] = segar[cocok:]
            sisa = turun - cocok
            if sisa > 0:
                _sosial_pending.append(
                    {"due": now + 10, "kind": lawan,
                     "count": sisa, "total": total})
                print(f"Deteksi {lawan} YouTube: jumlah resmi "
                      f"{lama} -> {total} ({delta}).", flush=True)

def _sosial_flush_pending():
    """Kirim event jumlah yang masa tahannya habis (dipanggil
    supervisor chat tiap detik)."""
    now = time.monotonic()
    with _sosial_lock:
        due = [x for x in _sosial_pending
               if x["due"] <= now and x["count"] > 0]
        _sosial_pending[:] = [x for x in _sosial_pending
                              if x["due"] > now]
    for x in due:
        push(x["kind"], "Penonton", x["kind"],
             extra={"anon": True, "count": x["count"],
                    "total": x["total"]})

_subs_fetch_lock = threading.Lock()
def _fetch_subs_youtube_sync(vid):
    """Jumlah subscriber resmi channel dari respons next
    (subscriberCountText di videoOwnerRenderer). Responsnya
    besar (~400 KB) jadi hanya teksnya yang dicari regex,
    tanpa parse JSON penuh, dan pollingnya 30 detik sekali
    dari supervisor -- bukan tiap 15 detik seperti penonton."""
    body = json.dumps({"context": _YT_CTX, "videoId": vid}).encode()
    req = urllib.request.Request(
        "https://www.youtube.com/youtubei/v1/next", data=body,
        headers={**_YT_HEADERS, "Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=15) as r:
        teks = r.read(2_000_000).decode("utf-8", "ignore")
    # Objeknya bersarang (accessibility di dalam), jadi [^}]*
    # patah; batasi jarak supaya tidak menangkap simpleText lain.
    m = re.search(r'"subscriberCountText"\s*:\s*\{.{0,400}?'
                  r'"simpleText"\s*:\s*"([^"]+)"', teks, re.S)
    if not m:
        return
    total, _persis, raw = _parse_subs_text(m.group(1))
    if total is None:
        return
    with _chat_status_lock:
        if CHAT_STATUS.get("video_id") != vid:
            return
    _chat_status(subs_youtube=total,
                 subs_youtube_at=int(time.time()),
                 subs_youtube_text=raw)
    _terapkan_delta_sosial("subscribe", vid, total)

def _fetch_subs_youtube(vid):
    if not _subs_fetch_lock.acquire(blocking=False):
        return
    def jalan():
        try:
            _fetch_subs_youtube_sync(vid)
        except Exception as e:
            _chat_error("deteksi-subscriber", e)
        finally:
            _subs_fetch_lock.release()
    threading.Thread(target=jalan, daemon=True).start()

def _livechat_continuation(data):
    found = []
    def walk(o):
        if isinstance(o, dict):
            r = o.get("liveChatRenderer")
            if isinstance(r, dict):
                for c in r.get("continuations") or []:
                    if isinstance(c, dict):
                        for d in c.values():
                            if isinstance(d, dict) and d.get("continuation"):
                                found.append(str(d["continuation"]))
            for v in o.values(): walk(v)
        elif isinstance(o, list):
            for v in o: walk(v)
    walk(data)
    return found[0] if found else ""
def innertube_api_chat(vid, stop, health=None):
    """Pembaca chat API murni (tanpa HTML): next -> continuation
    liveChatRenderer -> get_live_chat. Jalur utama dari sandbox:
    halaman live_chat/pytchat dari IP datacenter bisa diblokir
    YouTube, API ini terbukti membaca pesan live Kas dari luar."""
    fails = 0
    while not stop.is_set():
        try:
            cont = _livechat_continuation(
                _yt_api("next", {"videoId": vid}))
            if not cont:
                raise RuntimeError("continuation liveChatRenderer kosong")
            print(f"Pembaca chat API jalan untuk video {vid}.", flush=True)
            while not stop.is_set():
                resp = _yt_api("live_chat/get_live_chat",
                               {"continuation": cont}, timeout=20)
                if health is not None:
                    health["api_ok"] = time.monotonic()
                _chat_reader_ok("api"); fails = 0
                for mid, name, msg, cid, kind, owner, fan_rank in \
                        parse_chat_actions(resp):
                    _emit_chat(name, msg,
                               {"channel_id": cid, "username": name,
                                "owner": owner, "fan_rank": fan_rank},
                               kind, mid)
                conts = ((resp.get("continuationContents") or {})
                         .get("liveChatContinuation") or {}).get(
                             "continuations") or []
                nxt, wait = "", 1.0
                for c in conts:
                    if not isinstance(c, dict): continue
                    for d in c.values():
                        if isinstance(d, dict) and d.get("continuation"):
                            nxt = str(d["continuation"])
                            # v1.0.139: jalur API utama maks tunggu
                            # 0,3 detik; timeoutMs YouTube tetap
                            # dihormati bila lebih kecil.
                            wait = _chat_poll_wait(
                                d.get("timeoutMs", 1000),
                                CHAT_API_POLL_MAX_DETIK)
                if not nxt:
                    raise RuntimeError("continuation API habis")
                cont = nxt
                _chat_reader_ok("api", wait)
                stop.wait(wait)
        except Exception as e:
            _chat_error("api", e)
            if not stop.is_set():
                wait = _chat_backoff(fails); fails += 1
                print(f"Pembaca chat API terputus ({e}); coba lagi "
                      f"{wait} detik.", flush=True)
                stop.wait(wait)
def _pytchat_invalid(err):
    e = str(err).lower()
    return any(k in e for k in ("invalid", "not live", "unavailable",
                                "private", "404", "does not exist",
                                "chat is disabled", "live stream recording"))

def _pytchat_reader(vid, stop, health, pytchat):
    """pytchat thread sendiri, hemat CPU: reconnect TIDAK tiap
    2 detik. Gagal cepat beruntun backoff 2->5->10->20->40->60
    detik; video invalid/tidak live atau 5x gagal cepat =
    pytchat dimatikan untuk video ini saja. Innertube API +
    halaman tetap membaca chat, live tidak pernah berhenti
    karena pytchat."""
    fails = 0
    while not stop.is_set():
        started = time.monotonic(); got_items = False
        try:
            try:
                chat = pytchat.create(video_id=vid, interruptable=False)
            except TypeError:
                chat = pytchat.create(video_id=vid)
            if fails == 0:
                print(f"pytchat jalan untuk video {vid}.", flush=True)
            while chat.is_alive() and not stop.is_set():
                items = chat.get().sync_items()
                health["pyt_ok"] = time.monotonic()
                _chat_reader_ok("pytchat")
                if items:
                    got_items = True
                for c in items:
                    author = c.author
                    identity = {
                        "channel_id": str(
                            getattr(author, "channelId", "")
                            or getattr(author, "channel_id", "")
                            or getattr(author, "id", "") or ""),
                        "username": str(getattr(author, "name", "") or ""),
                        "owner": bool(getattr(author, "isOwner", False)
                                      or getattr(author, "is_owner", False))}
                    _emit_chat(author.name,
                               str(getattr(c, "message", "") or ""),
                               identity,
                               "superchat" if getattr(c, "type", "")
                               == "superChat" else "",
                               str(getattr(c, "id", "") or ""))
            if stop.is_set():
                return
            err = "berakhir (video tidak live/chat ditutup)"
        except Exception as e:
            if stop.is_set():
                return
            _chat_error("pytchat", e)
            err = str(e)
            if _pytchat_invalid(e):
                print(f"pytchat dimatikan untuk video {vid} "
                      f"(invalid/tidak live: {e}); chat tetap dibaca "
                      "Innertube API + halaman, live lanjut.",
                      flush=True)
                return
        # Sesi panjang / sempat dapat pesan = sehat, reset backoff.
        if got_items or time.monotonic() - started > 60:
            fails = 0
        else:
            fails += 1
        if fails >= 5:
            print(f"pytchat dimatikan untuk video {vid} sesudah "
                  f"5x gagal cepat ({err}); chat tetap dibaca "
                  "Innertube API + halaman, live lanjut.", flush=True)
            return
        wait = (2, 5, 10, 20, 40, 60)[min(max(fails - 1, 0), 5)]
        print(f"pytchat terputus ({err}); reconnect {wait} detik.",
              flush=True)
        stop.wait(wait)

_chat_handover_failed = [""]
def _maybe_handover_chat(stop=None):
    """v1.0.136: supervisor chat memperbarui dirinya sendiri.

    Akar masalah terbukti log Kas 27 Des: panel v1.0.134/135
    terpasang tetapi sesi v35/v36 DITUNDA tanpa batas selama
    denyut segar, dan thread supervisor chat lama tidak ikut
    hot-reload scene -- perbaikan chat tidak pernah aktif di
    live yang sehat. Sekarang panel tetap menulis main.py baru
    walau sesi render ditunda; supervisor ini melihat
    SESSION_VERSION berkas berubah, memuat modul baru, membagikan
    antrean event/status/dedupe yang hidup, menghentikan
    pembaca lama, lalu menjalankan yt_chat() modul baru di
    thread yang sama. Render/ffmpeg/RTMP tidak disentuh sama
    sekali: live tidak putus, tidak restart game.
    Return True hanya bila handover benar-benar terjadi (fungsi
    ini tidak kembali selama supervisor baru jalan)."""
    try:
        with open(_CODE_PATH, "rb") as f:
            raw = f.read()
    except OSError:
        return False
    h = hashlib.sha256(raw).hexdigest()
    if h == _CODE_HASH or h == _chat_handover_failed[0]:
        return False
    m = re.search(rb"(?m)^SESSION_VERSION\s*=\s*(\d+)", raw)
    if not m or int(m.group(1)) == SESSION_VERSION:
        return False
    try:
        spec = importlib.util.spec_from_file_location(
            "warung_bakso_chat_baru", _CODE_PATH)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        if getattr(mod, "SESSION_VERSION", SESSION_VERSION) == SESSION_VERSION:
            _chat_handover_failed[0] = h
            return False
        # Infrastruktur hidup diteruskan: event chat baru masuk
        # antrean scene yang sedang tampil, status panel dan
        # dedupe persisten tidak reset (pesan lama tidak
        # terputar ulang, pesanan tidak dobel).
        mod.events = events
        mod.CHAT_STATUS = CHAT_STATUS
        mod._chat_status_lock = _chat_status_lock
        mod._chat_seen = _chat_seen
        mod._chat_seen_set = _chat_seen_set
        mod._chat_lock = _chat_lock
        mod._chat_seen_dirty = _chat_seen_dirty
        mod.BOT.update(BOT)
        mod.BOT["custom"] = dict(BOT.get("custom") or {})
        try:
            mod.apply_menu_prices(dict(MENU_PRICES))
            mod.restore_dynamic_menus(dict(DYNAMIC_MENUS))
        except Exception:
            pass
    except Exception as e:
        _chat_handover_failed[0] = h
        print(f"handover supervisor chat gagal ({e}); "
              "pembaca lama lanjut, live tidak disentuh.",
              flush=True)
        return False
    print(f"supervisor chat diperbarui tanpa restart live: "
          f"sesi v{SESSION_VERSION} -> v{mod.SESSION_VERSION} "
          "(render/RTMP tidak disentuh).", flush=True)
    if stop is not None:
        stop.set()
    mod.yt_chat()
    return True

def yt_chat():
    """Supervisor pembaca live chat YouTube + sinkron live terbaru.

    v1.0.117: chat/penonton/mahkota selalu mengikuti live yang
    benar-benar sedang live / paling baru di @HANDLE. Deteksi
    @handle/live tiap 2 detik (v1.0.139); kandidat (deteksi + tersimpan
    manual) diverifikasi isLive + waktu mulai lewat Innertube
    player, yang paling baru menang. Live sekarang berakhir =
    langsung lepas cari live terbaru; live lain lebih baru
    terlihat 2x berturut (~4 detik) = pindah; live lain lebih
    tua tidak menarik chat dari live utama. Pembaca macet tetap
    di-reconnect seperti dulu; dedupe persisten mencegah pesan
    lama terputar ulang sesudah reconnect/pindah."""
    try:
        import pytchat
    except ImportError:
        pytchat = None
        print("pytchat belum terpasang; pembaca chat fallback saja.",
              flush=True)
    failed_vid = ""
    while True:
        _maybe_handover_chat()
        detected = ""
        try:
            detected = detect_live_id(HANDLE)
        except Exception as e:
            print(f"Deteksi live @{HANDLE} gagal ({e}).", flush=True)
        candidates = _chat_candidates(detected, VIDEO_ID)
        _chat_status(detected_video_id=detected,
                     sync_checked_at=int(time.time()))
        if not candidates:
            _chat_status(sync_state="mencari", is_live=None)
            print(f"Belum ada live terdeteksi di @{HANDLE}; "
                  "sinkronisasi mencari live terbaru, coba lagi "
                  "2 detik.", flush=True)
            time.sleep(2); continue
        # Verifikasi tiap kandidat benar-benar live + waktu mulai:
        # video tersimpan/deteksi yang sudah berakhir tidak boleh
        # mengunci chat, penonton, dan mahkota ke live lama.
        infos = [(v, *_live_info(v)) for v in candidates]
        # v1.0.134: kandidat berjudul Hujan/ASMR (live kedua,
        # termasuk video tersimpan manual) tidak pernah jadi
        # sumber chat Bakso.
        infos = [i for i in infos
                 if not _judul_live_hujan(_live_title(i[0]))]
        if not infos:
            _chat_status(sync_state="mencari", is_live=None,
                         detected_video_id=detected,
                         sync_checked_at=int(time.time()))
            print("Live yang terdeteksi hanya Hujan ASMR (live "
                  "kedua); chat Bakso menunggu live Bakso, coba "
                  "lagi 2 detik.", flush=True)
            time.sleep(2); continue
        # Kandidat yang barusan gagal total digeser ke belakang
        # di dalam kelompok status yang sama.
        if failed_vid and len(infos) > 1 and infos[0][0] == failed_vid:
            infos = infos[1:] + infos[:1]
        vid = _pilih_live_terbaru(infos)
        info = {v: (live, started) for v, live, started in infos}
        vid_live, vid_started = info.get(vid, (None, 0))
        if vid_live is False:
            # Semua kandidat terbukti berakhir: jangan tempel chat
            # ke VOD/live lama, tunggu live terbaru muncul.
            _chat_status(sync_state="mencari", is_live=False,
                         detected_video_id=detected,
                         sync_checked_at=int(time.time()))
            print(f"Live @{HANDLE} yang terdeteksi/tersimpan sudah "
                  f"berakhir ({', '.join(candidates)}); sinkronisasi "
                  "menunggu live terbaru, coba lagi 2 detik.",
                  flush=True)
            time.sleep(2); continue
        sumber = (f"sinkron otomatis @{HANDLE}" if vid == detected
                  else "tersimpan di panel (deteksi kosong)")
        print(f"Pembaca live chat tersinkron ke video {vid} "
              f"judul {_live_title(vid)!r} ({sumber}"
              + (f", live sejak {datetime.fromtimestamp(vid_started).strftime('%H:%M:%S')}"
                 if vid_started else "")
              + ").", flush=True)
        stop = threading.Event()
        health = {"inner_ok": 0.0, "pyt_ok": 0.0, "api_ok": 0.0}
        # Mahkota resmi milik live/video tertentu: pindah video
        # = daftar lama dibuang, jangan tampil sebagai milik
        # live baru. Reconnect video yang sama mempertahankannya.
        if CHAT_STATUS.get("video_id") != vid:
            _chat_status(crowns=[], last_text="")
        _chat_status(video_id=vid, source=sumber, readers={},
                     viewers_youtube=None, viewers_youtube_at=0,
                     viewers_youtube_peak=0,
                     likes_youtube=None, likes_youtube_at=0,
                     sync_state="tersinkron",
                     detected_video_id=detected,
                     is_live=vid_live, live_started_at=vid_started,
                     sync_checked_at=int(time.time()))
        _fetch_viewers_youtube(vid)
        _fetch_subs_youtube(vid)
        threading.Thread(target=innertube_api_chat,
                         args=(vid, stop, health), daemon=True).start()
        threading.Thread(target=innertube_chat, args=(vid, stop, health),
                         daemon=True).start()
        if pytchat is not None:
            threading.Thread(target=_pytchat_reader,
                             args=(vid, stop, health, pytchat),
                             daemon=True).start()
        started = last_detect = last_viewers = last_verify = time.monotonic()
        last_subs = started
        reason = ""; pending_vid = ""; pending_n = 0
        while not stop.is_set():
            time.sleep(1)
            now = time.monotonic()
            _sosial_flush_pending()
            if now - last_viewers >= 15:
                last_viewers = now
                _fetch_viewers_youtube(vid)
            if now - last_subs >= 30:
                last_subs = now
                _fetch_subs_youtube(vid)
            if now - last_detect >= 2:  # v1.0.139 deteksi/handover lebih cepat
                last_detect = now
                # Sesi chat baru di main.py: serah terima di sini
                # juga, supaya sesi yang menempel di live salah
                # tidak menunggu reconnect alami untuk diperbaiki.
                _maybe_handover_chat(stop)
                try:
                    now_vid = detect_live_id(HANDLE)
                except Exception:
                    now_vid = ""
                _chat_status(detected_video_id=now_vid or detected,
                             sync_checked_at=int(time.time()))
                if now_vid and now_vid != vid:
                    if now_vid == pending_vid:
                        pending_n += 1
                    else:
                        pending_vid, pending_n = now_vid, 1
                    # Pindah hanya ke live yang terbukti live dan
                    # lebih baru dari live sekarang (atau live
                    # sekarang tidak terbukti live / sesi macet),
                    # sesudah terlihat 2x berturut (~4 detik)
                    # supaya deteksi berkedip tidak me-restart
                    # pembaca. Live lebih tua (mis. Hujan ASMR
                    # mulai duluan) tidak menarik chat pergi.
                    if pending_n >= 2:
                        baru_live, baru_started = _live_info(now_vid)
                        kini_live, kini_started = _live_info(vid)
                        _chat_status(is_live=kini_live,
                                     live_started_at=(kini_started
                                                      or vid_started))
                        lebih_baru = (
                            baru_live and (
                                kini_live is not True
                                or not kini_started
                                or baru_started > kini_started
                                # v1.0.136: sesi yang terlanjur
                                # menempel di live Hujan/ASMR harus
                                # pindah ke live Bakso yang terbukti
                                # live walau Bakso mulai lebih dulu.
                                or _judul_live_hujan(
                                    _live_title(vid))))
                        if lebih_baru or _chat_session_stale(
                                now, started, health["inner_ok"],
                                health["pyt_ok"], health["api_ok"]):
                            reason = (f"live terbaru pindah ke video "
                                      f"{now_vid}")
                            break
                        if baru_live:
                            print(f"Deteksi @{HANDLE} menunjuk video "
                                  f"{now_vid} yang lebih tua dari live "
                                  f"sekarang {vid}; tetap tersinkron "
                                  "ke live terbaru.", flush=True)
                            pending_vid, pending_n = "", 0
                elif now - last_verify >= 15:
                    # v1.0.136: deteksi kosong sesaat (throttle/
                    # jaringan) BUKAN bukti kandidat hilang; jangan
                    # reset pending di sini. Pending hanya reset
                    # bila deteksi menunjuk video lain/sama (di
                    # cabang atas) atau kandidat terbukti lebih tua.
                    if now_vid == vid:
                        pending_vid, pending_n = "", 0
                    last_verify = now
                    # Live sekarang masih yang terdeteksi: verifikasi
                    # berkala (15 dtk) ia belum berakhir. Berakhir =
                    # langsung lepas, cari live terbaru tanpa
                    # menunggu pembaca macet. Deteksi live baru di
                    # atas tetap tiap 2 detik.
                    kini_live, kini_started = _live_info(vid)
                    _chat_status(is_live=kini_live,
                                 live_started_at=(kini_started
                                                  or vid_started),
                                 sync_state=("tersinkron"
                                             if kini_live is not False
                                             else "mencari"))
                    if kini_live is False:
                        reason = (f"live {vid} sudah berakhir; "
                                  "sinkronisasi mencari live terbaru")
                        break
            if _chat_session_stale(now, started, health["inner_ok"],
                                   health["pyt_ok"], health["api_ok"]):
                reason = "kedua pembaca chat tidak sukses polling"
                break
        stop.set()
        if reason:
            print(f"Pembaca live chat reconnect: {reason}; "
                  "deteksi ulang 1 detik.", flush=True)
        # Sesi tanpa satu pun sukses = kandidat ini gagal; sesi yang
        # sempat sehat tidak dihukum (live pindah bukan kegagalan).
        failed_vid = vid if not (health["inner_ok"] or health["pyt_ok"]
                                 or health["api_ok"]) else ""
        time.sleep(1)  # v1.0.139 reconnect chat lebih cepat

# ---------- chat/gift TikTok (ringan, opsional) ----------
# TikTokLive (unofficial) membaca chat/gift/like/follow/share dari
# username publik tanpa login. Jalan di thread sendiri, event masuk
# antrean yang sama dengan YouTube: komentar jadi pelanggan/pesanan,
# gift jadi hujan bakso. Bila modul belum ada dipasang sekali di
# latar; live RTMP tidak pernah menunggu/mati karenanya.
_TIKTOK_INSTALLING = False
def _ensure_tiktoklive():
    global _TIKTOK_INSTALLING
    try:
        import TikTokLive  # noqa: F401
        return True
    except Exception:
        pass
    if _TIKTOK_INSTALLING:
        return False
    _TIKTOK_INSTALLING = True
    def pasang():
        global _TIKTOK_INSTALLING
        for cmd in ([sys.executable, "-m", "pip", "install", "-q",
                     "--break-system-packages", "TikTokLive"],
                    [sys.executable, "-m", "pip", "install", "-q",
                     "TikTokLive"]):
            try:
                if subprocess.run(cmd, capture_output=True,
                                  timeout=300).returncode == 0:
                    print("TikTokLive terpasang; pembaca chat/gift "
                          "TikTok aktif.", flush=True)
                    break
            except Exception:
                pass
        _TIKTOK_INSTALLING = False
    threading.Thread(target=pasang, daemon=True).start()
    print("TikTokLive belum terpasang; memasang di latar, live "
          "tetap jalan.", flush=True)
    return False

def _tt_user(event):
    u = getattr(event, "user", None)
    name = str(getattr(u, "nickname", "") or getattr(u, "display_id", "")
               or getattr(u, "unique_id", "") or "Penonton TikTok")
    uname = str(getattr(u, "display_id", "") or getattr(u, "unique_id", "")
                or name)
    uid = str(getattr(u, "id", "") or getattr(u, "user_id", "") or uname)
    # unique_id = display_id/unique_id TikTok (unik, tidak bisa
    # ditiru penonton lain); nickname hanya nama tampil dan tidak
    # pernah dipakai is_owner untuk hak perintah harga (T16).
    return name[:24], {"channel_id": f"tiktok:{uid}", "username": uname,
                       "unique_id": uname}

def tiktok_chat():
    if not TIKTOK_USER:
        return
    while True:
        if not _ensure_tiktoklive():
            time.sleep(20)
            continue
        try:
            from TikTokLive import TikTokLiveClient
            from TikTokLive.events import (CommentEvent, ConnectEvent,
                                           FollowEvent, GiftEvent,
                                           LikeEvent, ShareEvent)
            try:
                from TikTokLive.events import RoomUserSeqEvent
            except Exception:
                RoomUserSeqEvent = None
            try:
                from TikTokLive.events import JoinEvent
            except Exception:
                JoinEvent = None
        except Exception as e:
            print(f"TikTokLive gagal dimuat ({e}); coba lagi 30 detik.",
                  flush=True)
            time.sleep(30)
            continue
        try:
            client = TikTokLiveClient(unique_id=f"@{TIKTOK_USER}")
            if RoomUserSeqEvent is not None:
                @client.on(RoomUserSeqEvent)
                async def _tt_viewers(event):
                    # total = jumlah penonton yang TikTok tampilkan
                    # di room (berkala, bukan tiap join/leave).
                    try:
                        total = int(getattr(event, "total", 0) or 0)
                    except (TypeError, ValueError):
                        return
                    with _chat_status_lock:
                        CHAT_STATUS["viewers_tiktok"] = total
                        CHAT_STATUS["viewers_tiktok_at"] = int(time.time())
                        CHAT_STATUS["viewers_tiktok_peak"] = max(
                            CHAT_STATUS.get("viewers_tiktok_peak") or 0,
                            total)
            if JoinEvent is not None:
                @client.on(JoinEvent)
                async def _tt_join(event):
                    # Pendatang TikTok: nama disebut (banner+TTS
                    # ter-throttle di Scene). PERCOBAAN sampai
                    # terbukti di live Kas (library tidak resmi).
                    name, identity = _tt_user(event)
                    if name:
                        push("join", name, "join", identity)
            @client.on(ConnectEvent)
            async def _tt_connect(event):
                print(f"Pembaca chat/gift TikTok tersambung ke "
                      f"@{TIKTOK_USER}.", flush=True)
            @client.on(CommentEvent)
            async def _tt_comment(event):
                name, identity = _tt_user(event)
                msg = str(getattr(event, "comment", "")
                          or getattr(event, "content", "") or "")
                if msg:
                    print(f"chat TikTok masuk: {name}: {msg[:80]}",
                          flush=True)
                    classify(name, msg, identity)
            @client.on(GiftEvent)
            async def _tt_gift(event):
                # Gift streak: hanya event final yang dihitung supaya
                # tidak dobel (repeat_count final = total streak).
                if getattr(event, "streaking", False):
                    return
                name, identity = _tt_user(event)
                gift = getattr(event, "gift", None)
                gname = str(getattr(gift, "name", "") or "Gift")
                diamonds = int(getattr(gift, "diamond_count", 0) or 0)
                count = max(1, int(getattr(event, "repeat_count", 1) or 1))
                print(f"gift TikTok masuk: {name}: {gname} x{count} "
                      f"({diamonds} diamond)", flush=True)
                push("gift", name, gname, identity,
                     extra={"gift_name": gname, "gift_count": count,
                            "diamonds": diamonds})
            @client.on(LikeEvent)
            async def _tt_like(event):
                name, identity = _tt_user(event)
                push("like", name, "like", identity,
                     extra={"count": int(getattr(event, "count", 1) or 1)})
            @client.on(FollowEvent)
            async def _tt_follow(event):
                name, identity = _tt_user(event)
                push("follow", name, "follow", identity)
            @client.on(ShareEvent)
            async def _tt_share(event):
                name, identity = _tt_user(event)
                push("share", name, "share", identity)
            client.run()
            print("Pembaca TikTok berakhir (live selesai?); coba lagi "
                  "10 detik.", flush=True)
        except Exception as e:
            # Belum live / rate limit sign server / jaringan: jangan
            # spam log, jangan ganggu live YouTube/TikTok RTMP.
            print(f"Pembaca chat/gift TikTok belum tersambung ({e}); "
                  "coba lagi 15 detik.", flush=True)
            time.sleep(15)
            continue
        time.sleep(10)

# ---------- render ----------
try:
    from PIL import Image, ImageDraw, ImageFont, ImageFilter
    _FONT_FILE_CACHE = {}
    def font(size, bold=True):
        # v1.0.100: cache per (ukuran,bold); fit_font dulu membuka
        # file TTF berulang tiap label unik = spike render.
        key = (size, bold)
        f = _FONT_FILE_CACHE.get(key)
        if f is None:
            for p in ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf" if bold
                      else "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                      "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf"):
                if os.path.exists(p):
                    f = ImageFont.truetype(p, size)
                    break
            else:
                f = ImageFont.load_default()
            _FONT_FILE_CACHE[key] = f
        return f
    F_TITLE, F_SUB = font(50), font(24)
    F_MED, F_SMALL, F_TINY, F_MENU = font(32), font(25), font(21), font(18)
except ImportError:
    Image = None


# Anti-aliasing: aset/teks yang di-cache (latar, layer gerobak, papan,
# banner, meja, pelanggan, label nama) digambar 2x lalu di-downscale
# LANCZOS sekali saat masuk cache -> tepi mulus tidak bergerigi, biaya
# per frame nyaris nol (CPU/buffering aman). BAKSO_SS>1 = supersampling
# full-frame opsional bila CPU longgar.
S = max(1.0, min(2.0, float(os.environ.get("BAKSO_SS", "1"))))
CANVAS_W, CANVAS_H = int(W * S), int(H * S)
import contextlib
@contextlib.contextmanager
def _ssaa():
    """Naikkan skala gambar global 2x selama render sprite ter-cache."""
    global S, CANVAS_W, CANVAS_H
    old = (S, CANVAS_W, CANVAS_H)
    S = old[0] * 2; CANVAS_W, CANVAS_H = int(W * S), int(H * S)
    try: yield
    finally: S, CANVAS_W, CANVAS_H = old
def _down(img):
    # BOX = rata-rata 2x2 persis untuk downscale setengah; LANCZOS
    # jauh lebih mahal dan bedanya tidak terlihat pada sprite ini
    # (audit ramai: resize = biaya render terbesar).
    return img.resize((max(1, img.width // 2), max(1, img.height // 2)),
                      Image.BOX)
_FONT_CACHE = {}
def _scaled_font(f):
    key = (id(f), S)
    if key not in _FONT_CACHE:
        _FONT_CACHE[key] = font(max(8, int(f.size * S))) if hasattr(f, "size") else f
    return _FONT_CACHE[key]
_TEXT_SPRITE = ByteLRU(TEXT_BUDGET)
class ScaledDraw:
    """ImageDraw yang mengecilkan koordinat/font ke kanvas OUT_W x OUT_H.
    Metode di-cache per instance dan teks dirender sekali jadi sprite di
    RAM (RAM longgar, tukar untuk CPU): label nama/menu/papan yang sama
    tidak dirender ulang tiap frame. ox/oy = geser asal koordinat logis,
    untuk merender potongan layar (sign/banner/pelanggan) jadi sprite."""
    def __init__(self, img, ox=0, oy=0):
        self.img = img; self.ox = ox; self.oy = oy
        self.d = ImageDraw.Draw(img, "RGBA")
        self._fast = (S == 1.0 and ox == 0 and oy == 0)
    def _c(self, v):
        if isinstance(v, (list, tuple)):
            if v and isinstance(v[0], (list, tuple)):
                return [(round((a - self.ox) * S), round((b - self.oy) * S)) for a, b in v]
            if len(v) == 4:
                return [round((v[0] - self.ox) * S), round((v[1] - self.oy) * S),
                        round((v[2] - self.ox) * S), round((v[3] - self.oy) * S)]
            if len(v) == 2:
                return [round((v[0] - self.ox) * S), round((v[1] - self.oy) * S)]
            return [round(x * S) for x in v]
        return v
    def text(self, xy, txt, font=None, fill=None, anchor=None,
             stroke_width=0, stroke_fill=None, **kw):
        if kw:  # opsi jarang: jalur biasa
            return self.d.text(self._c(xy), txt, font=_scaled_font(font) if font else None,
                               fill=fill, anchor=anchor,
                               stroke_width=max(1, int(stroke_width * S)) if stroke_width else 0,
                               stroke_fill=stroke_fill, **kw)
        key = (txt, id(font), fill, stroke_width, stroke_fill, anchor, S)
        cached = _TEXT_SPRITE.get(key)
        if cached is None:
            sf = _scaled_font(font) if font else None
            sw = max(1, int(stroke_width * S)) if stroke_width else 0
            # bbox dengan anchor yang sama: posisi sprite persis seperti
            # teks langsung, tidak bergeser.
            bbox = self.d.textbbox((0, 0), txt, font=sf, anchor=anchor,
                                   stroke_width=sw)
            spr = Image.new("RGBA", (max(1, bbox[2] - bbox[0] + 2),
                                     max(1, bbox[3] - bbox[1] + 2)), (0, 0, 0, 0))
            ImageDraw.Draw(spr).text((-bbox[0] + 1, -bbox[1] + 1), txt, font=sf,
                                     fill=fill, anchor=anchor,
                                     stroke_width=sw, stroke_fill=stroke_fill)
            cached = (spr, bbox[0] - 1, bbox[1] - 1)
            _TEXT_SPRITE.put(key, cached, _img_bytes(spr))
        spr, ox, oy = cached
        pos = (int((xy[0] - self.ox) * S + ox),
               int((xy[1] - self.oy) * S + oy))
        if self.img.mode == "RGB":
            # v1.0.92: kanvas frame RGB opak; paste+mask alpha hasil
            # pikselnya sama persis dengan alpha_composite di latar
            # opak (teruji maxdiff 0) tetapi jauh lebih murah.
            self.img.paste(spr, pos, spr)
        else:
            # Sprite ter-cache di atas latar transparan: alpha
            # channel harus benar, tetap alpha_composite.
            self.img.alpha_composite(spr, pos)
    def __getattr__(self, name):
        fn = getattr(self.d, name)
        if name == "rounded_rectangle":
            # Guard crash Pillow: radius >= (tinggi-2)/2 membuat
            # draw_rectangle internal y1<y0 pada posisi pecahan
            # tertentu (label pembantu tinggi 26 radius 12 crash).
            def wrap_rr(xy, radius=0, **kw):
                try:
                    w = abs(xy[2] - xy[0]); h = abs(xy[3] - xy[1])
                    radius = max(0, min(radius, (min(w, h) - 2) / 2))
                except Exception:
                    pass
                if self._fast:
                    return fn(xy, radius, **kw)
                return fn(self._c(xy), max(0, round(radius * S)),
                          **{k: (max(1, int(v * S)) if k == "width" else v)
                             for k, v in kw.items()})
            self.__dict__[name] = wrap_rr
            return wrap_rr
        if self._fast and name != "textlength":
            self.__dict__[name] = fn
            return fn
        def wrap(*args, **kw):
            args = tuple(self._c(a) if i == 0 else (max(1, round(a * S)) if name == "rounded_rectangle" and i == 1 else a) for i, a in enumerate(args))
            if "width" in kw: kw["width"] = max(1, int(kw["width"] * S))
            if "font" in kw: kw["font"] = _scaled_font(kw["font"])
            if "stroke_width" in kw: kw["stroke_width"] = max(1, int(kw["stroke_width"] * S))
            if "radius" in kw: kw["radius"] = kw["radius"] * S
            r = fn(*args, **kw)
            return r / S if name == "textlength" else r
        self.__dict__[name] = wrap
        return wrap

def make_draw(img, ox=0, oy=0):
    return ScaledDraw(img, ox, oy)

_TEXT_W = {}
def text_w(d, txt, font):
    # v1.0.98: kunci bukan id(font) -- font sementara fit_font
    # dibebaskan lalu id-nya dipakai ulang font ukuran lain,
    # lebar lama terbaca untuk ukuran baru (subtitle Tahun Baru
    # sempat turun ke 12px). Ukuran+path font stabil.
    key = (txt, getattr(font, "size", None),
           getattr(font, "path", None) or id(font))
    w = _TEXT_W.get(key)
    if w is None:
        if len(_TEXT_W) > 4096: _TEXT_W.clear()
        w = _TEXT_W[key] = d.textlength(txt, font=font)
    return w

_FIT_FONT = {}
def fit_font(d, txt, size, max_w):
    """Font terbesar (<=size) yang lebar teksnya muat max_w.

    v1.0.98: subtitle Tahun Baru 568px di F_SUB 24px meluber
    keluar papan nama (548px) dan 592px di F_SMALL 25px kepotong
    pil hint bawah (540px). Teks yang sudah muat tidak berubah
    sama sekali; yang kepanjangan turun ukuran sampai muat.
    Hasil di-cache per teks supaya tidak ada biaya per frame."""
    key = (txt, size, max_w)
    f = _FIT_FONT.get(key)
    if f is None:
        if len(_FIT_FONT) > 256: _FIT_FONT.clear()
        f = font(size)
        while size > 12 and text_w(d, txt, f) > max_w:
            size -= 1
            f = font(size)
        _FIT_FONT[key] = f
    return f

_MEASURE = [None]
def banner_text_w(txt):
    """Lebar teks banner (F_SMALL) tanpa perlu draw frame."""
    if _MEASURE[0] is None:
        _MEASURE[0] = ImageDraw.Draw(Image.new("RGBA", (4, 4)))
    return text_w(_MEASURE[0], txt, F_SMALL)

SHIRTS = [(232, 90, 70), (66, 135, 245), (72, 199, 116), (245, 176, 65),
          (168, 102, 230), (245, 114, 182), (64, 201, 201), (250, 128, 64)]
SKINS = [(255, 219, 185), (245, 205, 170), (232, 183, 140), (198, 145, 105)]
HAIRS = [(38, 30, 28), (70, 45, 30), (20, 20, 24), (110, 72, 40), (60, 60, 70)]

def lerp(a, b, k): return a + (b - a) * k
def mix(c1, c2, k): return tuple(int(lerp(a, b, k)) for a, b in zip(c1, c2))
def clamp01(x): return max(0.0, min(1.0, x))
def ease(x): x = clamp01(x); return x * x * (3 - 2 * x)
def move_ease(x):
    # v1.0.95: easing jalan setengah linear. Smoothstep murni
    # kecepatan awal nol (karakter terasa delay berangkat) lalu
    # melonjak 1,5x di tengah; campuran ini mulai 50% dan
    # puncak 1,25x, langkah per frame lebih rata. ease()
    # global untuk popup/banner tidak diubah.
    x = clamp01(x); return 0.5 * x + 0.5 * ease(x)

def glow_sprite(r, color, peak=110):
    s = Image.new("RGBA", (r * 2, r * 2), (0, 0, 0, 0))
    d = ImageDraw.Draw(s)
    for i in range(r, 0, -4):
        a = int(peak * (1 - i / r) ** 2)
        d.ellipse([r - i, r - i, r + i, r + i], fill=color + (a,))
    return s

def puff_sprite(r=46):
    s = Image.new("RGBA", (r * 2, r * 2), (0, 0, 0, 0))
    d = ImageDraw.Draw(s)
    for (cx, cy, cr) in [(r, r, r * .62), (r * .62, r * 1.05, r * .42),
                         (r * 1.38, r * 1.02, r * .45), (r, r * .6, r * .4)]:
        d.ellipse([cx - cr, cy - cr, cx + cr, cy + cr], fill=(255, 255, 255, 125))
    return s.filter(ImageFilter.GaussianBlur(7))

GLOW_WARM = GLOW_PINK = PUFF = None
def sprites():
    global GLOW_WARM, GLOW_PINK, PUFF
    if GLOW_WARM is None:
        GLOW_WARM = glow_sprite(95, (255, 196, 92), 120)
        GLOW_PINK = glow_sprite(80, (255, 110, 170), 110)
        PUFF = puff_sprite()
    return GLOW_WARM, GLOW_PINK, PUFF

_SPRITE_CACHE = ByteLRU(SPRITE_BUDGET)
def paste_center(img, spr, x, y, scale=1.0, alpha=1.0):
    # Varian sprite di-cache LRU berbatas byte di RAM. Skala/alpha
    # dikuantisasi kasar (/4): varian sedikit, hampir tidak pernah
    # resize ulang (resize LANCZOS berulang = spike CPU), beda visual
    # tidak terlihat pada glow/uap.
    key = (id(spr), round(scale * S * 4), round(alpha * 4))
    var = _SPRITE_CACHE.get(key)
    if var is None:
        var = spr
        if key[1] != 4:
            var = var.resize((max(2, int(spr.width * key[1] / 4)),
                              max(2, int(spr.height * key[1] / 4))),
                             Image.LANCZOS)  # bukan NEAREST: tepi tidak bergerigi
        if key[2] < 4:
            var = var.copy()
            var.putalpha(var.getchannel("A").point(lambda a: int(a * key[2] / 4)))
        _SPRITE_CACHE.put(key, var, _img_bytes(var))
    # paste+mask 3x lebih cepat dari alpha_composite dan hasilnya sama
    # di atas latar opak (frame utama selalu opak).
    img.paste(var, (int(x * S - var.width / 2), int(y * S - var.height / 2)), var)

_HEART = _BAKSO_BALL = None
def heart_sprite():
    global _HEART
    if _HEART is None:
        s = Image.new("RGBA", (192, 192), (0, 0, 0, 0)); d = ImageDraw.Draw(s)
        d.ellipse([18, 30, 96, 108], fill=(245, 84, 128, 235))
        d.ellipse([96, 30, 174, 108], fill=(245, 84, 128, 235))
        d.polygon([(24, 90), (168, 90), (96, 180)], fill=(232, 62, 110, 235))
        _HEART = s.resize((64, 64), Image.LANCZOS)
    return _HEART
def bakso_ball_sprite():
    global _BAKSO_BALL
    if _BAKSO_BALL is None:
        s = Image.new("RGBA", (192, 192), (0, 0, 0, 0)); d = ImageDraw.Draw(s)
        d.ellipse([12, 12, 180, 180], fill=(165, 115, 75, 255))
        d.ellipse([48, 36, 114, 90], fill=(205, 160, 112, 255))
        d.ellipse([108, 108, 156, 156], fill=(140, 96, 62, 255))
        _BAKSO_BALL = s.resize((64, 64), Image.LANCZOS)
    return _BAKSO_BALL
def prewarm_sprites():
    """Isi cache varian glow/puff yang memang dipakai, sekali di awal,
    supaya frame live pertama tidak membayar resize/alpha."""
    glow, pink, puff = sprites()
    dummy = Image.new("RGBA", (8, 8))
    for spr, scales in ((glow, (0.45, 1.0, 2.3, 2.6)), (pink, (0.45,)),
                        (puff, (0.32, 0.6, 0.9, 1.2, 1.6))):
        for sc in scales:
            for al in (0.25, 0.5, 0.75, 0.9, 1.0):
                paste_center(dummy, spr, 0, 0, sc, al)

# kursi pelanggan: (x, y_lantai, skala, hadap)  hadap 1=kanan -1=kiri
_rng = random.Random(23)
TWINKLES = [(_rng.randint(0, W), _rng.randint(0, 300)) for _ in range(8)]
STRING_LIGHTS = []
for _y0, _sag in [(352, 40), (380, 30)]:
    _pts = [(x, _y0 + _sag * math.sin(math.pi * x / W)) for x in range(0, W + 1, 24)]
    _bulbs = [(x, _y0 + _sag * math.sin(math.pi * x / W)) for x in range(64, W - 80, 64)]
    STRING_LIGHTS.append((_pts, _bulbs))
SIGN_BULBS = [(x, 148) for x in range(104, W - 120, 64)] + [(x, 282) for x in range(104, W - 120, 64)]

# Meja warung: (x, y_meja, skala). Awalnya 3 meja terbuka; meja ke-4/5
# dibuka otomatis saat ramai atau level naik (lihat _upgrade_state).
TABLES = [(165, 1052, 0.92), (360, 1042, 0.90), (555, 1052, 0.92),
          (245, 1162, 1.05), (485, 1162, 1.05)]
# Kursi: dua per meja (kiri/kanan meja) -> 10 titik duduk berbeda.
# (x, y_lantai, skala, hadap, indeks_meja)
SEATS = []
for _ti, (_tx, _ty, _ts) in enumerate(TABLES):
    SEATS.append((_tx - 82 * _ts, _ty + 52 * _ts, _ts, 1, _ti))
    SEATS.append((_tx + 82 * _ts, _ty + 52 * _ts, _ts, -1, _ti))
# Antrean di depan gerobak: titik 0 = depan kasir/panci, sisanya
# berbaris ke kiri lalu membelok di ujung. (x, y_lantai, skala)
QUEUE_SPOTS = [(438, 958, 0.92), (348, 966, 0.94), (258, 974, 0.96),
               (168, 982, 0.98), (82, 996, 1.00), (82, 1078, 1.02)]
# Titik tunggu kursi (sudah dilayani, semua kursi penuh): di sisi kanan
# gerobak supaya antrean tetap bisa maju.
WAIT_SPOTS = [(622, 966, 0.94), (622, 1046, 1.00), (545, 1018, 0.96)]
MAX_CUSTOMERS = 14  # 10 kursi + antre 6 tumpang sebagian; sprite di-cache, sisanya daftar tunggu
MAX_QUEUE = 6
MAX_PENDING = 200  # daftar tunggu pesanan banjir: FIFO, naik saat antrean tampil kosong
# Stok bahan: pesanan mengurangi stok; stok menipis -> pembantu
# belanja ke pasar (pergi, menunggu, pulang membawa belanjaan).
STOCK_CAP = {"bakso": 40, "mie": 28, "minuman": 28}
STOCK_LOW = {"bakso": 8, "mie": 6, "minuman": 6}
STOCK_LABEL = {"bakso": "Bakso", "mie": "Mie", "minuman": "Minum"}
# Progresi properti warung: (nama, level minimal, uang minimal).
# Naik kelas permanen, visual gerobak/ruko berubah.
PROPERTY_STAGES = [
    ("Gerobak Kaki Lima", 1, 0),
    ("Gerobak Premium", 3, 300_000),
    ("Sewa Ruko", 6, 1_500_000),
    ("Ruko Sendiri", 9, 5_000_000),
    # v1.0.140: tahap 4..15 = bangunan level 14..25. Angka ketiga
    # tetap ambang uang kumulatif (tidak dikurangi saat upgrade).
    ("Ruko Neon", 14, 10_000_000),
    ("Dapur Terbuka", 15, 20_000_000),
    ("Teras Keluarga", 16, 35_000_000),
    ("Rumah Makan Mini", 17, 55_000_000),
    ("Sentra Kuliner", 18, 85_000_000),
    ("Dapur Produksi", 19, 130_000_000),
    ("Rumah Makan Hozin", 20, 200_000_000),
    ("Cabang Antar", 21, 300_000_000),
    ("Taman Bakso", 22, 450_000_000),
    ("Gedung Kuliner", 23, 675_000_000),
    ("Bakso Center", 24, 1_000_000_000),
    ("Istana Bakso", 25, 1_500_000_000),
]
# Progres pesanan penonton asli menuju level 14..25. Level 14 juga
# boleh memakai satu kredit catch-up save lama (lihat Scene).
UPGRADE_PROGRESS = {14: 30, 15: 50, 16: 75, 17: 110, 18: 160,
                    19: 230, 20: 330, 21: 470, 22: 670, 23: 950,
                    24: 1350, 25: 1900}
UPGRADE_MIN_VIEWERS = 5       # penonton platform Bakso bersamaan
UPGRADE_STABLE_S = 120        # harus stabil terakumulasi 120 detik
UPGRADE_DIP_GRACE_S = 20      # turun sesaat <=20 dtk: timer ditahan, bukan reset
UPGRADE_CHAT_WINDOW_S = 120   # jendela chat unik aktif untuk cadangan
UPGRADE_COOLDOWN_S = 900      # jeda 15 menit antar-upgrade
UPGRADE_RENOVASI_S = 12.0

def upgrade_requirement(next_level):
    """(progres pesanan asli, ambang uang kumulatif) level berikut.
    Sesudah 25 prestise tanpa batas: progres +35%/level dan uang
    +50%/level dari syarat level sebelumnya."""
    next_level = max(14, int(next_level))
    if next_level in UPGRADE_PROGRESS:
        return (UPGRADE_PROGRESS[next_level],
                PROPERTY_STAGES[next_level - 10][2])
    progress, money = UPGRADE_PROGRESS[25], PROPERTY_STAGES[15][2]
    for _ in range(26, next_level + 1):
        progress = int(math.ceil(progress * 1.35))
        money = int(math.ceil(money * 1.50))
    return progress, money

def building_name_for_level(level):
    level = int(level)
    if level <= 13:
        return "Ruko Sendiri" if level >= 9 else PROPERTY_STAGES[
            max(i for i, (_n, lv, _m) in enumerate(PROPERTY_STAGES[:4])
                if level >= lv)][0]
    if level <= 25:
        return PROPERTY_STAGES[level - 10][0]
    return f"Istana Bakso Prestise {level - 25}"

def property_name(stage):
    stage = int(stage)
    if stage < len(PROPERTY_STAGES):
        return PROPERTY_STAGES[max(0, stage)][0]
    return building_name_for_level(stage + 10)
# Pratinjau langsung untuk panel + halaman publik /live: frame
# terakhir disimpan di memori, JPEG kecil dibuat hanya saat diminta
# (dan di-cache 80ms untuk dibagi penonton), jadi tidak membebani
# live bila tidak ada yang menonton pratinjau.
_PREVIEW = {"frame": None, "frame_at": 0.0, "jpeg": b"", "jpeg_at": 0.0,
            "encoding": False, "lock": threading.Lock()}  # v1.0.100: single-flight encode
def _set_preview_frame(img):
    # Render TIDAK PERNAH menunggu pratinjau: bila lock sedang
    # dipakai encode JPEG, lewati update pratinjau frame ini.
    # Menunggu di sini membuat gerakan freeze padahal suara jalan.
    if not _PREVIEW["lock"].acquire(blocking=False):
        return
    try:
        _PREVIEW["frame"] = img
        _PREVIEW["frame_at"] = time.monotonic()
    finally:
        _PREVIEW["lock"].release()
def _preview_jpeg():
    now = time.monotonic()
    with _PREVIEW["lock"]:
        if _PREVIEW["jpeg"] and now - _PREVIEW["jpeg_at"] < 0.5:  # v1.0.153 preview 2fps
            return _PREVIEW["jpeg"]
        if _PREVIEW["encoding"]:
            # v1.0.100: satu encode saja; permintaan lain menerima
            # JPEG terakhir. Dulu semua request saat cache basi
            # meng-encode bersamaan dan mencuri CPU live.
            if _PREVIEW["jpeg"]:
                return _PREVIEW["jpeg"]
            _tunggu = True  # belum ada JPEG sama sekali: tunggu encode pertama (thread HTTP, bukan render)
        else:
            _tunggu = False
        if _tunggu:
            frame = None; frame_at = 0.0
        else:
            _PREVIEW["encoding"] = True
            frame = _PREVIEW["frame"]
            frame_at = _PREVIEW["frame_at"]
    if _tunggu:
        for _ in range(60):
            time.sleep(0.005)
            with _PREVIEW["lock"]:
                if not _PREVIEW["encoding"]:
                    return _PREVIEW["jpeg"]
        return b""
    # Frame basi >5 detik bukan bukti game hidup: panel memakai
    # pratinjau segar untuk memutuskan tidak me-restart live.
    if frame is None or now - frame_at > 5:
        with _PREVIEW["lock"]:
            _PREVIEW["encoding"] = False
        return b""
    try:
        buf = io.BytesIO()
        # Encode DI LUAR lock: resize+JPEG di sandbox lambat dan
        # dulu memblokir render yang mau menyimpan frame berikutnya
        # (gerakan freeze, suara tetap benar).
        frame.reduce(3).save(  # v1.0.96: 240x427 sama, ~4x lebih murah dari resize BILINEAR (CPU pratinjau mencuri kuota live)
            buf, "JPEG", quality=50, optimize=False)
        data = buf.getvalue()
    except Exception:
        with _PREVIEW["lock"]:
            _PREVIEW["encoding"] = False
        return b""
    with _PREVIEW["lock"]:
        _PREVIEW["jpeg"] = data
        _PREVIEW["jpeg_at"] = time.monotonic()
        _PREVIEW["encoding"] = False
    return data
# Nama NPC pelanggan: gabungan sapaan + nama dari kolam besar,
# diambil model kantong acak (shuffle-bag): semua kombinasi habis
# dulu sebelum ada yang berulang, jadi tidak itu-itu saja.
_NPC_MALE_TITLES = ["Pak", "Mas", "Bang", "Om", "Aa", "Uda", "Bli", "Mbah"]
_NPC_FEMALE_TITLES = ["Bu", "Ibu", "Mbak", "Tante", "Neng", "Uni", "Mbah"]
_NPC_NEUTRAL_TITLES = ["Kak", "Dek"]
_NPC_MALE = ["Dedi", "Joko", "Haji", "Udin", "Budi", "Agus", "Slamet",
             "Rudi", "Andi", "Bambang", "Hendra", "Eko", "Fajar", "Hadi",
             "Jaya", "Made", "Oki", "Rahmat", "Tono", "Wawan", "Zaki",
             "Asep", "Cecep", "Dede", "Feri", "Galih", "Iwan", "Jumadi",
             "Lukman", "Maman", "Oman", "Parman", "Rohman", "Saman",
             "Tatang", "Usman", "Wagiman", "Yusuf", "Zainal", "Barkah",
             "Darma", "Firman", "Gilang", "Hasan", "Jajang", "Mulyadi",
             "Nandang", "Oding", "Sugeng", "Ujang", "Wahyudi", "Arman",
             "Beni", "Candra", "Fandi", "Guntur", "Irfan", "Krisna", "Medi"]
_NPC_FEMALE = ["Ani", "Rina", "Sari", "Putri", "Tia", "Dewi", "Fitri",
               "Sri", "Wati", "Dian", "Gita", "Indah", "Kiki", "Lilis",
               "Nina", "Pipit", "Sinta", "Umi", "Vina", "Yani", "Beti",
               "Eni", "Heni", "Karti", "Neni", "Aminah", "Cici", "Erna",
               "Ika", "Kusuma", "Laras", "Purnama", "Ratna", "Tuti",
               "Vera", "Yuli", "Zahra", "Elis", "Lina"]
_npc_bag = []
def npc_name(active=()):
    """Nama NPC berikutnya: acak berganti-ganti, tidak mengulang
    sampai kolam habis, dan tidak sama dengan yang sedang tampil."""
    global _npc_bag
    active = set(active)
    for _ in range(60):
        if not _npc_bag:
            _npc_bag = ([f"{t} {n}" for t in _NPC_MALE_TITLES + _NPC_NEUTRAL_TITLES
                         for n in _NPC_MALE]
                        + [f"{t} {n}" for t in _NPC_FEMALE_TITLES + _NPC_NEUTRAL_TITLES
                           for n in _NPC_FEMALE])
            random.shuffle(_npc_bag)
        name = _npc_bag.pop()
        if name not in active:
            return name
    return name

# Trik salju Kas: SEMUA keping digabung jadi SATU layer, layer itu
# disalin jadi 3, tiap salinan digerakkan turun dengan kecepatan,
# fase, ayunan, dan skala berbeda (acak semu) supaya terasa lebat
# dan acak tapi ringan. Layer disimpan sebagai daftar keping
# (x, y, r, alpha), BUKAN gambar full-screen: menempel 3 gambar
# transparan 720x1280 tiap frame terukur ~11ms (lebih lambat dari
# menggambar kepingnya), sedangkan 3 salinan layer ini ~0,5ms.
_snow_rng = random.Random(20261225)
SNOW_LAYER = tuple(
    (_snow_rng.randrange(W), _snow_rng.randrange(H),
     _snow_rng.choice((2, 2, 3, 3, 4, 5)), _snow_rng.randrange(130, 256))
    for _ in range(54))
# (kecepatan px/detik, fase y, fase x, ayunan px, frekuensi ayunan,
#  fase ayunan, skala keping, faktor alpha, cermin x)
SNOW_COPIES = (
    (20, 0, 0, 13, 0.50, 0.0, 0.75, 0.72, False),    # latar jauh, lambat
    (30, 431, 197, 19, 0.70, 2.1, 1.00, 0.88, True),  # latar tengah
    (44, 173, 389, 25, 0.90, 4.2, 1.35, 1.00, False),  # depan, cepat besar
)

class ViewerStore:
    """Identitas penonton persisten di database SQLite lokal panel
    (panel-data/bakso-viewers.db, mode 600, disembunyikan panel dari
    file manager/agen/zip): channel id/username, nama, kunjungan,
    pesanan, poin, like/subscribe/share/Super Chat, pertama/terakhir
    datang. Bertahan restart panel/game dan update (panel hanya
    menulis ulang main.py, database tidak disentuh)."""
    def __init__(self, path=None):
        if path is None:
            path = os.environ.get("BAKSO_VIEWERS_DB", "").strip()
        if not path:
            here = os.path.dirname(os.path.abspath(__file__))
            if (os.path.basename(here) == "warung-bakso"
                    and os.path.basename(os.path.dirname(here)) == "apps"):
                path = os.path.join(os.path.dirname(os.path.dirname(here)),
                                    "bakso-viewers.db")
            else:
                path = os.path.join(here, "bakso-viewers.db")
        self.path = path
        self.db = sqlite3.connect(path, timeout=10)
        self.db.row_factory = sqlite3.Row
        self.db.execute("PRAGMA journal_mode=WAL")
        self.db.execute("PRAGMA synchronous=NORMAL")
        self.db.executescript("""
            CREATE TABLE IF NOT EXISTS viewers(
              key TEXT PRIMARY KEY, channel_id TEXT, username TEXT,
              name TEXT, visits INTEGER DEFAULT 0, orders INTEGER DEFAULT 0,
              points INTEGER DEFAULT 0, comments INTEGER DEFAULT 0,
              likes INTEGER DEFAULT 0, subscribes INTEGER DEFAULT 0,
              shares INTEGER DEFAULT 0, superchats INTEGER DEFAULT 0,
              unlikes INTEGER DEFAULT 0, unsubscribes INTEGER DEFAULT 0,
              donations INTEGER DEFAULT 0, donation_total INTEGER DEFAULT 0,
              first_seen INTEGER, last_seen INTEGER, last_order INTEGER);
            CREATE UNIQUE INDEX IF NOT EXISTS idx_viewers_channel
              ON viewers(channel_id) WHERE channel_id IS NOT NULL AND channel_id<>'';
            CREATE INDEX IF NOT EXISTS idx_viewers_points
              ON viewers(points DESC);
            CREATE TABLE IF NOT EXISTS viewer_menus(
              viewer_key TEXT, label TEXT, count INTEGER DEFAULT 0,
              PRIMARY KEY(viewer_key, label));
            CREATE TABLE IF NOT EXISTS game_state(
              key TEXT PRIMARY KEY, value TEXT, updated_at INTEGER);
            CREATE TABLE IF NOT EXISTS orders(
              id INTEGER PRIMARY KEY AUTOINCREMENT, viewer_key TEXT,
              label TEXT, price INTEGER, created_at INTEGER);
            CREATE TABLE IF NOT EXISTS donations(
              id TEXT PRIMARY KEY, viewer_key TEXT, amount INTEGER,
              message TEXT, created_at INTEGER);
            CREATE TABLE IF NOT EXISTS sub_popup_shown(
              key TEXT PRIMARY KEY, name TEXT, shown_at INTEGER);
            CREATE TABLE IF NOT EXISTS like_popup_shown(
              key TEXT PRIMARY KEY, name TEXT, shown_at INTEGER);
        """)
        cols = {r[1] for r in self.db.execute("PRAGMA table_info(viewers)")}
        for col in ("unlikes", "unsubscribes", "donations", "donation_total"):
            if col not in cols:
                self.db.execute(f"ALTER TABLE viewers ADD COLUMN {col} "
                                "INTEGER DEFAULT 0")
        if "last_orders" not in cols:
            self.db.execute("ALTER TABLE viewers ADD COLUMN last_orders TEXT")
        self.db.commit()
        self.retention_days = int(os.environ.get(
            "BAKSO_VIEWER_RETENTION_DAYS", "180"))
        self.max_viewers = int(os.environ.get("BAKSO_VIEWER_MAX", "5000"))
        self.max_db_bytes = int(os.environ.get(
            "BAKSO_VIEWER_MAX_DB_MB", "20")) * 1024 * 1024
        self._prune()
        try:
            os.chmod(path, 0o600)
        except OSError:
            pass
        self._session = set()
        self._greeted = set()  # v1.0.104: sudah disapa sesi ini (terpisah dari kunjungan: like/follow/gift pertama tidak menghanguskan sapaan komentar pertama)
        self._last_touch = {}

    def _merge_name_record(self, key, name, identity):
        """Rekaman lama berbasis nama digabung ke kunci channel id
        begitu pytchat menyediakan channel id, supaya pelanggan lama
        tetap dikenali walau dulu hanya tercatat namanya."""
        name_key = _identity_key(name, {"username": identity.get("username") or name})
        if name_key == key:
            return
        # Penanda popup subscriber sekali-per-orang ikut pindah ke
        # kunci channel id, supaya ganti kunci tidak menghidupkan
        # popup untuk orang yang sama.
        for tbl in ("sub_popup_shown", "like_popup_shown"):
            self.db.execute(
                f"INSERT OR IGNORE INTO {tbl}(key,name,shown_at) "
                f"SELECT ?,name,shown_at FROM {tbl} WHERE key=?",
                (key, name_key))
            self.db.execute(f"DELETE FROM {tbl} WHERE key=?",
                            (name_key,))
        old = self.db.execute("SELECT * FROM viewers WHERE key=?",
                              (name_key,)).fetchone()
        if old is None:
            return
        cur = self.db.execute("SELECT * FROM viewers WHERE key=?",
                              (key,)).fetchone()
        if cur is None:
            self.db.execute("UPDATE viewers SET key=? WHERE key=?",
                            (key, name_key))
            self.db.execute("UPDATE viewer_menus SET viewer_key=? "
                            "WHERE viewer_key=?", (key, name_key))
            self.db.execute("UPDATE orders SET viewer_key=? WHERE viewer_key=?",
                            (key, name_key))
        else:
            cols = ("visits", "orders", "points", "comments", "likes",
                    "subscribes", "shares", "superchats", "unlikes",
                    "unsubscribes", "donations", "donation_total")
            sets = ", ".join(f"{c}={c}+?" for c in cols)
            self.db.execute(f"UPDATE viewers SET {sets}, "
                            "first_seen=MIN(first_seen, ?), "
                            "last_seen=MAX(last_seen, ?) WHERE key=?",
                            [old[c] for c in cols]
                            + [old["first_seen"], old["last_seen"], key])
            for m in self.db.execute("SELECT label, count FROM viewer_menus "
                                     "WHERE viewer_key=?", (name_key,)):
                self.db.execute(
                    "INSERT INTO viewer_menus(viewer_key,label,count) "
                    "VALUES(?,?,?) ON CONFLICT(viewer_key,label) "
                    "DO UPDATE SET count=count+excluded.count",
                    (key, m["label"], m["count"]))
            self.db.execute("UPDATE orders SET viewer_key=? WHERE viewer_key=?",
                            (key, name_key))
            self.db.execute("DELETE FROM viewer_menus WHERE viewer_key=?",
                            (name_key,))
            self.db.execute("DELETE FROM viewers WHERE key=?", (name_key,))

    def touch(self, name, identity=None, greet=True):
        """Catat kehadiran; kunjungan dihitung sekali per sesi live.
        Kembali (key, rekaman, sapaan) sapaan None bila sudah disapa
        sesi ini, selain itu 'new'/'returning'/'regular'."""
        identity = identity or {}
        key = _identity_key(name, identity)
        now = int(time.time())
        with self.db:
            if identity.get("channel_id"):
                self._merge_name_record(key, name, identity)
            row = self.db.execute("SELECT * FROM viewers WHERE key=?",
                                  (key,)).fetchone()
            greeting = None
            if row is None:
                self.db.execute(
                    "INSERT INTO viewers(key,channel_id,username,name,visits,"
                    "first_seen,last_seen) VALUES(?,?,?,?,1,?,?)",
                    (key, identity.get("channel_id") or None,
                     identity.get("username") or name, name, now, now))
                if greet and key not in self._greeted:
                    greeting = "new"; self._greeted.add(key)
                self._session.add(key)
            else:
                if key not in self._session:
                    self._session.add(key)
                    sesi_baru = True
                else:
                    sesi_baru = False
                if sesi_baru or (greet and key not in self._greeted):
                    prior_visits, prior_orders, prior_points = (
                        row["visits"], row["orders"], row["points"])
                    if sesi_baru:
                        self.db.execute(
                            "UPDATE viewers SET visits=visits+1, last_seen=?, "
                            "name=?, username=COALESCE(NULLIF(?,''),username), "
                            "channel_id=COALESCE(NULLIF(?,''),channel_id) "
                            "WHERE key=?",
                            (now, name, identity.get("username") or "",
                             identity.get("channel_id") or "", key))
                    if greet and key not in self._greeted:
                        self._greeted.add(key)
                        greeting = ("regular" if prior_visits >= 4
                                    or prior_orders >= 5 or prior_points >= 50
                                    else "returning")
                elif now - self._last_touch.get(key, 0) >= 60:
                    self.db.execute("UPDATE viewers SET last_seen=?, name=? "
                                    "WHERE key=?", (now, name, key))
            self._last_touch[key] = now
            row = self.db.execute("SELECT * FROM viewers WHERE key=?",
                                  (key,)).fetchone()
        return key, dict(row), greeting

    def ungreet(self, key):
        """v1.0.182 sapaan yang gagal masuk antre/throttle join
        tidak hangus: komentar berikutnya boleh menyapa lagi."""
        self._greeted.discard(key)
    def record_event(self, key, kind, pts=0, count=1):
        col = {"comment": "comments", "order": "comments", "like": "likes",
               "subscribe": "subscribes", "follow": "subscribes",
               "share": "shares",
               "superchat": "superchats", "gift": "superchats",
               "unlike": "unlikes",
               "unsubscribe": "unsubscribes"}.get(kind)
        now = int(time.time())
        with self.db:
            if col:
                self.db.execute(f"UPDATE viewers SET {col}={col}+?, "
                                "points=MAX(0,points+?), last_seen=? WHERE key=?",
                                (count, pts, now, key))
            elif pts:
                self.db.execute("UPDATE viewers SET points=MAX(0,points+?), "
                                "last_seen=? WHERE key=?", (pts, now, key))

    def claim_popup(self, kind, key, name):
        """True hanya SEKALI per orang selamanya per jenis popup:
        klaim penanda persisten (like terpisah dari subscriber).
        Unlike/unsubscribe tidak pernah menghapus penanda, jadi
        unlike -> like lagi dan unsubscribe -> subscribe lagi
        tetap False (popup tidak tampil lagi). Tabel terpisah
        dari viewers supaya prune retensi tidak menghidupkan
        popup untuk orang yang sama."""
        tbl = {"like": "like_popup_shown"}.get(kind, "sub_popup_shown")
        if not key:
            return False
        with self.db:
            cur = self.db.execute(
                f"INSERT OR IGNORE INTO {tbl}(key,name,shown_at) "
                "VALUES(?,?,?)", (key, name, int(time.time())))
            return cur.rowcount == 1

    def claim_popups(self, kind, entries):
        """Nama-nama yang baru pertama kali popup dari daftar
        agregat like/subscribe/follow (sisanya dibuang)."""
        first = []
        for entry in entries:
            key = _identity_key(entry["name"], entry.get("identity") or {})
            if self.claim_popup(kind, key, entry["name"]):
                first.append(entry["name"])
        return first

    def record_orders(self, key, orders):
        """Catat semua item satu pesanan dalam SATU transaksi.
        Dulu record_order dipanggil per item (qty sampai 20 = 20
        transaksi SQLite di frame yang sama saat banjir order)."""
        if not key or not orders:
            return
        now = int(time.time())
        with self.db:
            for menu, qty in orders:
                if not menu:
                    continue
                label, price, _kind = menu
                qty = max(1, int(qty))
                self.db.execute(
                    "UPDATE viewers SET orders=orders+?, last_order=?, "
                    "last_seen=? WHERE key=?", (qty, now, now, key))
                self.db.execute(
                    "INSERT INTO viewer_menus(viewer_key,label,count) "
                    "VALUES(?,?,?) ON CONFLICT(viewer_key,label) "
                    "DO UPDATE SET count=count+excluded.count",
                    (key, label, qty))
                self.db.executemany(
                    "INSERT INTO orders(viewer_key,label,price,created_at) "
                    "VALUES(?,?,?,?)",
                    [(key, label, price, now)] * qty)

    def aggregate_points(self, kind, entries):
        """Poin like/share/subscribe massal dalam SATU transaksi.
        Dulu touch()+record_event() per penonton (ratusan transaksi
        SQLite dalam satu frame saat banjir like). Kunjungan tetap
        dihitung sekali per sesi, sama seperti touch()."""
        col = {"like": "likes", "subscribe": "subscribes",
               "follow": "subscribes", "share": "shares",
               "unlike": "unlikes",
               "unsubscribe": "unsubscribes"}.get(kind)
        now = int(time.time())
        with self.db:
            for entry in entries:
                name = entry["name"]; identity = entry.get("identity") or {}
                key = _identity_key(name, identity)
                if identity.get("channel_id"):
                    self._merge_name_record(key, name, identity)
                row = self.db.execute(
                    "SELECT key FROM viewers WHERE key=?", (key,)).fetchone()
                if row is None:
                    self.db.execute(
                        "INSERT INTO viewers(key,channel_id,username,name,"
                        "visits,first_seen,last_seen) VALUES(?,?,?,?,1,?,?)",
                        (key, identity.get("channel_id") or None,
                         identity.get("username") or name, name, now, now))
                    self._session.add(key)
                elif key not in self._session:
                    self._session.add(key)
                    self.db.execute(
                        "UPDATE viewers SET visits=visits+1, last_seen=?, "
                        "name=? WHERE key=?", (now, name, key))
                self._last_touch[key] = now
                if col:
                    self.db.execute(
                        f"UPDATE viewers SET {col}={col}+?, "
                        "points=MAX(0,points+?), last_seen=? WHERE key=?",
                        (entry["count"], entry["pts"], now, key))

    def record_donation(self, key, donation_id, amount, message):
        """Catat donasi Saweria sekali saja (id unik = anti dobel saat
        webhook di-retry). True bila baru, False bila sudah tercatat."""
        now = int(time.time())
        with self.db:
            cur = self.db.execute(
                "INSERT OR IGNORE INTO donations(id,viewer_key,amount,"
                "message,created_at) VALUES(?,?,?,?,?)",
                (donation_id or f"tanpa-id-{now}-{key}", key,
                 int(amount), (message or "")[:160], now))
            if cur.rowcount == 0:
                return False
            self.db.execute(
                "UPDATE viewers SET donations=donations+1, "
                "donation_total=donation_total+?, last_seen=? WHERE key=?",
                (int(amount), now, key))
        return True
    def record_order(self, key, menu):
        if not key or not menu:
            return
        label, price, _kind = menu
        now = int(time.time())
        with self.db:
            self.db.execute("UPDATE viewers SET orders=orders+1, "
                            "last_order=?, last_seen=? WHERE key=?",
                            (now, now, key))
            self.db.execute(
                "INSERT INTO viewer_menus(viewer_key,label,count) VALUES(?,?,1) "
                "ON CONFLICT(viewer_key,label) DO UPDATE SET count=count+1",
                (key, label))
            self.db.execute("INSERT INTO orders(viewer_key,label,price,"
                            "created_at) VALUES(?,?,?,?)",
                            (key, label, price, now))

    def set_last_orders(self, key, orders):
        if not key or not orders: return
        data = json.dumps([[m[0], int(q)] for m, q in orders])
        with self.db:
            self.db.execute("UPDATE viewers SET last_orders=?, last_seen=? WHERE key=?",
                            (data, int(time.time()), key))
    def last_orders(self, key):
        if not key: return []
        row = self.db.execute("SELECT last_orders FROM viewers WHERE key=?",
                              (key,)).fetchone()
        if row and row["last_orders"]:
            try:
                return [(menu_by_label(label), max(1, min(99, int(qty))))
                        for label, qty in json.loads(row["last_orders"])]
            except (ValueError, TypeError):
                pass
        # Cadangan database lama: item pesanan terakhir yang tercatat.
        row = self.db.execute(
            "SELECT label FROM orders WHERE viewer_key=? ORDER BY id DESC LIMIT 1",
            (key,)).fetchone()
        return [(menu_by_label(row["label"]), 1)] if row else []
    def top(self, limit=3):
        # (nama, poin, username) -- username untuk @handle di
        # daftar Penggemar Teratas panel (v1.0.107); papan live
        # tetap memakai nama+poin top3 apa adanya.
        return [(r["name"], r["points"], r["username"] or "")
                for r in self.db.execute(
                    "SELECT name, points, username FROM viewers "
                    "WHERE points>0 ORDER BY points DESC, "
                    "last_seen DESC LIMIT ?", (limit,))]

    def _prune(self):
        """Bersihkan pelanggan lama tidak aktif >retention_days dan
        batasi ukuran database. Pelanggan setia (kunjungan>=5 atau
        pesanan>=5 atau poin>=50) tidak pernah dihapus otomatis."""
        now = int(time.time())
        cutoff = now - self.retention_days * 86400
        loyal = "(visits>=5 OR orders>=5 OR points>=50)"
        with self.db:
            old = [r[0] for r in self.db.execute(
                f"SELECT key FROM viewers WHERE last_seen<? AND NOT {loyal}",
                (cutoff,))]
            for key in old:
                self.db.execute("DELETE FROM viewer_menus WHERE viewer_key=?",
                                (key,))
                self.db.execute("DELETE FROM orders WHERE viewer_key=?", (key,))
                self.db.execute("DELETE FROM viewers WHERE key=?", (key,))
            # Detail pesanan dibatasi; ringkasannya tetap di viewers/menus.
            self.db.execute(
                "DELETE FROM orders WHERE id NOT IN "
                "(SELECT id FROM orders ORDER BY id DESC LIMIT 20000)")
            count = self.db.execute("SELECT COUNT(*) FROM viewers").fetchone()[0]
            excess = count - self.max_viewers
            if excess > 0:
                victims = [r[0] for r in self.db.execute(
                    f"SELECT key FROM viewers WHERE NOT {loyal} "
                    "ORDER BY last_seen ASC LIMIT ?", (excess,))]
                for key in victims:
                    self.db.execute("DELETE FROM viewer_menus WHERE viewer_key=?",
                                    (key,))
                    self.db.execute("DELETE FROM orders WHERE viewer_key=?",
                                    (key,))
                    self.db.execute("DELETE FROM viewers WHERE key=?", (key,))
        try:
            size = os.path.getsize(self.path)
        except OSError:
            size = 0
        if size > self.max_db_bytes:
            # Masih kegedean: buang non-setia tertua bertahap + VACUUM.
            with self.db:
                victims = [r[0] for r in self.db.execute(
                    f"SELECT key FROM viewers WHERE NOT {loyal} "
                    "ORDER BY last_seen ASC LIMIT 500")]
                for key in victims:
                    self.db.execute("DELETE FROM viewer_menus WHERE viewer_key=?",
                                    (key,))
                    self.db.execute("DELETE FROM orders WHERE viewer_key=?",
                                    (key,))
                    self.db.execute("DELETE FROM viewers WHERE key=?", (key,))
            self.db.execute("VACUUM")
        if old:
            print(f"database pelanggan: {len(old)} data tidak aktif "
                  f">{self.retention_days} hari dibersihkan "
                  "(pelanggan setia dipertahankan)", flush=True)

    def save_game_state_async(self, state):
        """v1.0.100: simpan periodik 1 detik di thread latar
        (latest-only). Dulu json+SQLite commit sinkron di dalam
        draw() tiap 1 detik: checkpoint WAL/disk lambat = frame
        molor berkala, gerakan lag lalu lompat mengejar jam
        dinding. Snapshot dict tetap dibangun di render (murah);
        yang dipindah hanya json.dumps+commit. Simpan paksa
        (force) tetap sinkron lewat save_game_state."""
        if not hasattr(self, "_gs_lock"):
            self._gs_lock = threading.Lock()
            self._gs_latest = None
            self._gs_thread = None
        with self._gs_lock:
            self._gs_latest = state
            if self._gs_thread is not None and self._gs_thread.is_alive():
                return
            self._gs_thread = threading.Thread(
                target=self._gs_writer, daemon=True)
            self._gs_thread.start()
    def _gs_writer(self):
        # Koneksi SQLite sendiri (WAL sama); koneksi utama milik
        # thread render/event tidak dipakai lintas thread.
        try:
            db = sqlite3.connect(self.path, timeout=10)
        except Exception:
            return
        try:
            while True:
                with self._gs_lock:
                    state = self._gs_latest
                    self._gs_latest = None
                    if state is None:
                        self._gs_thread = None
                        return
                try:
                    db.execute(
                        "INSERT INTO game_state(key,value,updated_at) "
                        "VALUES('scene',?,?) ON CONFLICT(key) DO UPDATE "
                        "SET value=excluded.value,"
                        "updated_at=excluded.updated_at",
                        (json.dumps(state), int(time.time())))
                    db.commit()
                except Exception:
                    pass
        finally:
            try: db.close()
            except Exception: pass
    def save_game_state(self, state):
        try:
            self.db.execute(
                "INSERT INTO game_state(key,value,updated_at) VALUES('scene',?,?) "
                "ON CONFLICT(key) DO UPDATE SET value=excluded.value,"
                "updated_at=excluded.updated_at",
                (json.dumps(state), int(time.time())))
            self.db.commit()
        except Exception:
            pass
    def load_game_state(self):
        try:
            row = self.db.execute(
                "SELECT value FROM game_state WHERE key='scene'").fetchone()
            return json.loads(row[0]) if row else None
        except Exception:
            return None
    def close(self):
        self.db.close()

class Scene:
    def __init__(self):
        self.customers = []
        self.queue = []          # pelanggan antre, urut kedatangan
        self.pending_orders = [] # pesanan banjir menunggu tempat (FIFO)
        self.uji_ramai = False   # mode Uji Ramai panel (sementara)
        self._uji_until = 0      # mati otomatis pada t ini
        self._uji_next_at = 0    # jadwal pelanggan uji berikutnya
        self._uji_fx_at = 0      # jadwal efek visual uji berikutnya
        self._uji_seq = 0        # nomor pelanggan uji (nama unik)
        self.last_seat = -1      # kursi terakhir, dihindari berikutnya
        self.last_real_at = -999 # komentar/pesanan penonton terakhir
        self.next_npc_at = 14    # sepi: NPC datang sesekali
        self.npc_enabled = True  # v1.0.85: mati saat penonton asli ramai
        self._real_active = {}   # viewer_key -> t aktivitas asli terakhir
        self._comment_active = {}  # kunci akun -> t komentar/order terakhir (cadangan upgrade)
        self._bot_last_at = -999      # jawaban bot terakhir (global)
        self._bot_user_at = {}        # viewer -> jawaban bot terakhir
        self._bot_spam_hist = {}      # viewer -> [(t, teks ternormalisasi)]
        self._bot_muted_until = {}    # viewer -> t spam diabaikan s.d.
        self._bot_timer_at = None     # pengingat berkala berikutnya
        self._npc_quiet_since = None  # mulai sepi (untuk hidup lagi)
        self.crowd_ema = 0.0
        self.upgrade_tier = 0    # 0..4 dari level + keramaian
        self.helper_active = False
        self.helper_task = None  # tugas pembantu: antar pesanan / belanja pasar / bereskan meja
        self.dirty_dishes = []   # piring/mangkuk/gelas kotor yang ditinggal pelanggan di meja
        self._dirty_banner_at = -999
        self.stock = dict(self._stock_cap())  # stok bahan bakso/mie/minuman
        self.property_stage = 0       # indeks PROPERTY_STAGES/prestise
        self.property_transition = None  # renovasi bertahap {from,to,start,dur}
        # v1.0.140 auto-upgrade bangunan. Timer penonton sengaja
        # tidak disimpan: restart/hot-reload harus membuktikan lagi
        # 5 penonton stabil 120 detik.
        self.upgrade_progress_real = 0
        self.upgrade_legacy_credit = 0
        self.upgrade_last_completed_at = 0
        self._upgrade_viewers = 0
        self._upgrade_stable_since = None
        self._upgrade_stable_accum = 0.0
        self._upgrade_dip_since = None
        self._upgrade_last_check_t = None
        self._upgrade_source = "platform"
        self._upgrade_chat_unique = 0
        self._upgrade_platform_viewers = 0
        self._upgrade_platform_fresh = False
        self._upgrade_yt_age = -1
        self._upgrade_tt_age = -1
        self._upgrade_check_at = 0
        self._upgrade_status_text = ""
        self._upgrade_status_key = None
        self._renov_cache = None
        self._market_cooldown_until = 0
        self.offer_until = 0; self.offer_text = ""; self.offer_menu = None
        self.votes = {}          # vote menu penonton: viewer -> label
        self.quiz_until = 0; self.quiz_next_at = 75; self.quiz_done = False
        # v1.0.181 event live interaktif (skill live_game_interaktif):
        # SATU event aktif sekali waktu, bergilir kilat->VIP->misteri,
        # hujan pesanan hanya saat chat sepi. Semua tampil di elemen
        # existing: banner, pil CTA, papan Penggemar/Peringkat Sesi.
        self._ev = None            # {kind, until, ...} event aktif
        self._ev_next_at = 90      # event pertama sesudah live stabil
        self._ev_rot = 0           # rotasi kilat/VIP/misteri
        self._ev_last_count = {}   # anti-spam: key -> t hitung terakhir
        self._sesi = {}            # peringkat sesi: key -> [nama, poin]
        # v1.0.104 hook penonton >=2 (lihat _hook_tick)
        self._hook_check_at = 0; self._hook_since = None
        self._hook_last_at = -999; self._hook_tts_at = -999
        self._hook_baseline = 0; self._hook_no_resp = 0
        self._hook_bag = []; self._hook_chat_mark = -999
        self._hook_cat_i = 0
        self.open_tables = 3
        self._last_update_t = 0
        self.steam_until = self.lamp_until = self.rain_until = self.hearts_until = self.share_until = 0
        self.money_until = 0  # hujan uang donasi Saweria
        self.dim_until = 0       # lampu redup karena unlike/unsubscribe
        self.seen = {}  # dict berurutan, dipangkas supaya tidak membengkak
        self.banner = ""; self.banner_kind = ""; self.banner_at = -9; self.banner_until = 0
        self.banner_queue = []  # maks 8, bergilir tiap 2,2 detik
        self._lb_top = []; self._lb_dirty = True; self._lb_at = 0
        self._last_tts = -9; self._last_audio = -9
        self.served = 0; self.likes = 0; self.subs = 0; self.shares = 0
        self.money = 0; self.level = 1; self.levelup_until = 0
        self.viewers = ViewerStore()
        self._lb_dirty = True
        self._state_save_at = 0
        self._restore_state()
        self.rain = [(random.randint(0, W), random.uniform(0, H), random.randint(10, 21),
                      random.uniform(230, 380)) for _ in range(16)]
        self.coins = [(random.randint(40, W - 40), random.uniform(0, H),
                       random.randint(11, 19), random.uniform(210, 360))
                      for _ in range(18)]
        self.hearts = [(random.randint(70, 610), random.uniform(0, 1),
                        random.uniform(11, 20)) for _ in range(5)]
        self.confetti = [(random.randint(0, W), random.uniform(0, 1),
                          random.choice(SHIRTS), random.uniform(0, 6.28)) for _ in range(16)]
        self.papers = [(random.randint(60, 620), random.uniform(0, 1),
                        random.choice(SHIRTS), random.uniform(0, 6.28)) for _ in range(10)]
        self.bg = None
        self.event = seasonal_event()
        self._event_check_at = 0
        self._event_announced = False
        self._event_banner_at = 35
        self.event_prev = None; self._event_fade_at = -99
        self._event_bg_swapped = True; self._event_prewarmed = None
        if self.event:
            print(f"event musiman WIB: {self.event['title']} "
                  f"({datetime.now(WIB):%Y-%m-%d %H:%M} WIB)", flush=True)
        self.seed = random.randint(0, 999)
        # Layer STATIS saja yang di-cache (latar+lampu tali+meja).
        # Animasi (lampu gantung, penjual, uap, dekorasi musiman)
        # digambar tiap frame 60fps dengan waktu nyata: tidak ada
        # siklus cache 30fps yang melompat di titik putar, tidak ada
        # pengisian bertahap yang memakai frame terdekat (tersendat).
        self._static_img = None
        self._static_key = None
        self._layer_bytes = 0
        self._mem_check_at = 0
        self._cache_trim_at = 3600  # v1.0.153 pangkas pertama menit 60
        print(f"cache RAM: budget {CACHE_BUDGET // 1048576}MB "
              f"(layer statis 1 frame, sprite {SPRITE_BUDGET // 1048576}MB, "
              f"teks {TEXT_BUDGET // 1048576}MB, TTS {TTS_BUDGET // 1048576}MB) "
              "target total <=70% kuota", flush=True)

    def _restore_state(self):
        """Lanjutkan state game dari database: level, uang, terlayani,
        like/sub/share, dan pelanggan yang sedang antre/duduk."""
        st = self.viewers.load_game_state()
        if not st:
            return
        restore_dynamic_menus(st.get("dynamic_menus") or {})
        MENU_PRICE_LOCKS.update(k for k in (st.get("menu_price_locks") or []) if k in MENU_PRICES)
        if not os.environ.get("BAKSO_MENU_PRICES") and st.get("menu_prices"):
            apply_menu_prices(st["menu_prices"])
        elif not os.environ.get("BAKSO_PRICE") and st.get("price"):
            apply_menu_prices({"bakso-biasa": st["price"]})
        self.served = int(st.get("served", 0)); self.money = int(st.get("money", 0))
        self.level = max(1, int(st.get("level", 1)))
        self.likes = int(st.get("likes", 0)); self.subs = int(st.get("subs", 0))
        self.shares = int(st.get("shares", 0))
        self.upgrade_progress_real = max(0, int(st.get("upgrade_progress_real", 0) or 0)) if str(st.get("upgrade_progress_real", 0)).lstrip("-").isdigit() else 0
        # Save lama level 13 belum punya field kredit: beri tepat
        # satu catch-up ke level 14, tetapi tetap ditahan penonton.
        # Save baru yang eksplisit 0 tidak diberi lagi.
        if "upgrade_legacy_credit" in st:
            try: self.upgrade_legacy_credit = 1 if int(st.get("upgrade_legacy_credit") or 0) else 0
            except (TypeError, ValueError): self.upgrade_legacy_credit = 0
        else:
            self.upgrade_legacy_credit = 1 if self.level == 13 else 0
        try: self.upgrade_last_completed_at = max(0, int(st.get("upgrade_last_completed_at", 0) or 0))
        except (TypeError, ValueError): self.upgrade_last_completed_at = 0
        saved_stock = st.get("stock") or {}
        for k, cap in self._stock_cap().items():
            try:
                self.stock[k] = max(0, min(cap, int(saved_stock.get(k, cap))))
            except (TypeError, ValueError):
                self.stock[k] = cap
        try:
            _stage_cap = max(len(PROPERTY_STAGES) - 1,
                             self.level - 10 if self.level > 25 else 0)
            self.property_stage = max(0, min(_stage_cap,
                                             int(st.get("property_stage", 0))))
            if self.level >= 14:
                self.property_stage = max(self.property_stage,
                                          self.level - 10)
        except (TypeError, ValueError):
            self.property_stage = 0
        tr = st.get("property_transition") or {}
        if isinstance(tr, dict) and isinstance(tr.get("to"), int) \
                and self.property_stage < tr["to"] <= max(
                    len(PROPERTY_STAGES) - 1, self.level - 9):
            # Lanjutkan renovasi dari fraksi tersimpan (start dihitung
            # ulang pada frame pertama, t sesi baru mulai dari nol).
            self.property_transition = {
                "from": self.property_stage, "to": tr["to"],
                "target_level": tr.get("target_level"),
                "start": None, "dur": UPGRADE_RENOVASI_S,
                "frac0": max(0.0, min(0.95, float(tr.get("frac", 0))))}
        for cd in sorted(st.get("customers", []), key=lambda c: c.get("state") != "seated")[:MAX_CUSTOMERS]:
            if cd.get("uji"):
                continue  # pelanggan uji tidak pernah dilanjutkan
            menu = menu_by_label((cd.get("menu") or ["Bakso Biasa"])[0])
            saved_orders = [(tuple(m), q) for m, q in cd.get("orders", []) if m]
            if self._spawn(cd.get("name", "Penonton"), 0, menu,
                           orders=saved_orders or None,
                           npc=bool(cd.get("npc")),
                           viewer_key=cd.get("viewer_key"),
                           regular=bool(cd.get("regular")),
                           takeaway=bool(cd.get("takeaway")),
                           owner=bool(cd.get("owner"))):
                c = self.customers[-1]
                if cd.get("costume"): c["costume"] = cd["costume"]
                seat = cd.get("seat")
                if cd.get("state") == "seated" and isinstance(seat, int) \
                        and 0 <= seat < len(SEATS) \
                        and all(o.get("seat") != seat for o in self.customers[:-1]):
                    if c in self.queue: self.queue.remove(c)
                    c["seat"] = seat; c["state"] = "seated"; c["state_at"] = 0
                    c["moving"] = False
                    c["pos"] = (SEATS[seat][0], SEATS[seat][1])
                    c["scale"] = SEATS[seat][2]
        self.dirty_dishes = []
        for dd in (st.get("dirty_dishes") or [])[:12]:
            try:
                table = int(dd.get("table", -1)); seat = int(dd.get("seat", -1))
                items = [str(x) for x in (dd.get("items") or [])
                         if x in ("bowl", "plate", "glass")][:12]
            except Exception:
                continue
            if 0 <= table < len(TABLES) and items:
                self.dirty_dishes.append({
                    "table": table, "seat": seat if 0 <= seat < len(SEATS) else table * 2,
                    "items": items, "left_at": 0, "seed": random.uniform(0, 6.28)})
        self.pending_orders = []
        for pd in (st.get("pending_orders") or [])[:MAX_PENDING]:
            if not isinstance(pd, dict) or not pd.get("name") or pd.get("uji"):
                continue
            saved_orders = [(tuple(m), q) for m, q in pd.get("orders", []) if m]
            self.pending_orders.append({
                "name": str(pd["name"])[:24],
                "viewer_key": pd.get("viewer_key"),
                "regular": bool(pd.get("regular")),
                "orders": saved_orders or None,
                "takeaway": bool(pd.get("takeaway")),
                "npc": bool(pd.get("npc")), "owner": bool(pd.get("owner")),
                "at": 0})
        if self.served or self.money or self.customers:
            print(f"state game dilanjutkan dari database: level {self.level}, "
                  f"terlayani {self.served}, uang Rp{self.money}, "
                  f"{len(self.customers)} pelanggan", flush=True)
    def _save_state(self, t, force=False):
        """Simpan state tiap 1 detik ke database supaya restart/crash
        tidak mengulang game dari nol."""
        if not force and t < self._state_save_at:
            return
        self._state_save_at = t + 1
        _simpan = (self.viewers.save_game_state if force
                   else self.viewers.save_game_state_async)
        _simpan({
            "served": self.served, "money": self.money, "level": self.level,
            "price": BAKSO_PRICE, "menu_prices": dict(MENU_PRICES), "menu_price_locks": sorted(MENU_PRICE_LOCKS),
            "dynamic_menus": dict(DYNAMIC_MENUS),
            "likes": self.likes, "subs": self.subs, "shares": self.shares,
            "stock": dict(getattr(self, "stock", STOCK_CAP)),
            "property_stage": getattr(self, "property_stage", 0),
            "upgrade_progress_real": int(getattr(self, "upgrade_progress_real", 0) or 0),
            "upgrade_legacy_credit": 1 if getattr(self, "upgrade_legacy_credit", 0) else 0,
            "upgrade_last_completed_at": int(getattr(self, "upgrade_last_completed_at", 0) or 0),
            "property_transition": (
                {"to": self.property_transition["to"],
                 "target_level": self.property_transition.get("target_level"),
                 "frac": self._renov_frac(t)}
                if getattr(self, "property_transition", None) else None),
            "dirty_dishes": [{
                "table": dd.get("table"), "seat": dd.get("seat"),
                "items": list(dd.get("items") or [])[:12],
            } for dd in getattr(self, "dirty_dishes", [])[:12]
              if not dd.get("uji")],
            "pending_orders": [{
                "name": pd["name"], "viewer_key": pd.get("viewer_key"),
                "regular": pd.get("regular"),
                "orders": [[list(m), q] for m, q in (pd.get("orders") or [])],
                "takeaway": bool(pd.get("takeaway")),
                "npc": bool(pd.get("npc")), "owner": bool(pd.get("owner")),
            } for pd in getattr(self, "pending_orders", [])
              if not pd.get("uji")][:MAX_PENDING],
            "customers": [{
                "name": c["name"], "menu": list(c["menu"]) if c.get("menu") else None,
                "orders": [[list(m), q] for m, q in c.get("orders", [])],
                "state": "seated" if c["state"] in ("seated", "to_seat") else "queue",
                "seat": c.get("seat"), "npc": c.get("npc"),
                "viewer_key": c.get("viewer_key"), "regular": c.get("regular"),
                "costume": c.get("costume"),
                "takeaway": bool(c.get("takeaway")) and c["state"] != "seated",
                "owner": bool(c.get("owner")),
            } for c in self.customers
              if c["state"] != "leaving" and not c.get("uji")],
        })
    def cache_mb(self):
        # v1.0.160: siklus base RAM ikut dihitung (dulu tidak,
        # log cache 53->365MB tidak menjelaskan RSS).
        base = len(getattr(self, "_base_cache", {}) or {}) * OUT_W * OUT_H * 3
        return (self._layer_bytes + base + _SPRITE_CACHE.bytes
                + _TEXT_SPRITE.bytes + _TTS_CACHE.bytes) // 1048576

    def _memory_guard(self, t):
        """Anti-OOM + anti-penumpukan berjam-jam (v1.0.74):
        - tiap 30 menit cache sprite/teks dipangkas ke 75% (LRU tertua
          dibuang) lalu RAM bebas dikembalikan ke OS, supaya RSS tidak
          merayap naik sampai proses dibunuh setelah berjam-jam;
        - pemakaian container melewati 70% kuota -> buang cache
          sprite/teks seluruhnya (layer statis 1 frame dipertahankan)."""
        if t >= getattr(self, "_cache_trim_at", 3600):
            self._cache_trim_at = t + 3600
            before = (_SPRITE_CACHE.bytes + _TEXT_SPRITE.bytes) // 1048576
            _SPRITE_CACHE.trim(0.90); _TEXT_SPRITE.trim(0.90)  # v1.0.153 pangkas lembut  # v1.0.90: pangkas 50% membuat sprite dibangun ulang beruntun (spike CPU/duplikat tiap 30 menit); 75% cukup menahan RSS
            _release_ram()
            after = (_SPRITE_CACHE.bytes + _TEXT_SPRITE.bytes) // 1048576
            print(f"cache RAM: pangkas berkala 30 menit sprite/teks "
                  f"{before}MB -> {after}MB, rss={_rss_mb()}MB "
                  f"kontainer={_container_pct()}%", flush=True)
        if t < self._mem_check_at:
            return
        self._mem_check_at = t + 5
        quota, current = _cgroup_mem()
        if not quota:
            return
        frac = current / quota
        if frac > 0.70 and (_SPRITE_CACHE.bytes or _TEXT_SPRITE.bytes) \
                and t >= getattr(self, "_mem_clear_at", 0):
            # v1.0.100: cooldown 60 dtk. Container bisa tetap >70%
            # karena tetangga (panel/WordPress/MariaDB); clear tiap
            # cek 5 dtk = badai bangun ulang sprite = lag berkala.
            self._mem_clear_at = t + 300
            _SPRITE_CACHE.trim(0.5); _TEXT_SPRITE.trim(0.5)  # v1.0.153 jangan buang semua cache
            _release_ram()
            print(f"cache RAM: pemakaian {frac:.0%} kuota, cache sprite/teks "
                  "dipangkas separuh (anti-OOM)", flush=True)

    def _static_layer(self, t, salin=True):
        """Satu frame statis ter-cache: latar + lampu tali + meja.
        Kunci berubah (event/meja/level/harga) -> gambar ulang sekali."""
        fade_bucket = int(t - self._event_fade_at) \
            if self.event_prev is not None else -1
        # v1.0.160 dirty-layer: halaman papan menu + harga menu
        # BUKAN kunci layer statis lagi. Dulu tiap 8 detik bg=None
        # -> latar SSAA dibangun ulang + siklus base RAM dibuang
        # (spike render_max 390-994ms log Kas). Papan kini sprite
        # overlay ter-cache per halaman/harga (menu_board_draw).
        key = (self.event["key"] if self.event else "",
               self.event_prev["key"] if self.event_prev else "",
               fade_bucket, self.open_tables, self.level, BAKSO_PRICE,
               self.upgrade_tier, getattr(self, "property_stage", 0))
        if getattr(self, "_static_img", None) is None or \
                getattr(self, "_static_key", None) != key:
            self._static_key = key
            img = self.background().copy()
            d = make_draw(img)
            for pts, bulbs in STRING_LIGHTS:
                d.line(pts, fill=(30, 30, 44), width=3)
                for i, (x, y) in enumerate(bulbs):
                    col = SHIRTS[i % len(SHIRTS)]
                    d.line([(x, y), (x, y + 12)], fill=(30, 30, 44), width=3)
                    d.ellipse([x - 9, y + 10, x + 9, y + 30], fill=col)
                    d.ellipse([x - 4, y + 14, x + 2, y + 21],
                              fill=(255, 255, 255, 170))
            self.tables(img, d, t, open_only=True)
            self.upgrades_draw(img, d, t, static=True)
            # v1.0.92: layer statis disimpan RGB opak. Salinan per
            # frame + overlay di atas RGB, tanpa convert RGBA->RGB
            # full-frame di akhir draw() tiap frame.
            self._static_img = img.convert("RGB") if img.mode != "RGB" else img
            self._layer_bytes = _img_bytes(img)
        return self._static_img.copy() if salin else self._static_img

    def _base_layer(self, t):
        """v1.0.154: latar statis+animasi latar di-cache siklus RAM.

        Audit frame Kas 28 Des 14:11 (lag+burik sesudah v1.0.153):
        draw lokal rata-rata ~6,8ms/frame; _animated_layer
        (bintang/stall/penjual/uap/dekorasi musiman) ~2,0ms dan
        seasonal ~0,7ms digambar ulang tiap frame padahal hanya
        fungsi fase waktu + kunci statis. Fase dikuantisasi
        100ms, siklus 10 detik = maks 100 frame RGB di RAM
        (~276MB, di dalam anggaran cache 70% RAM), dibangun
        bertahap satu fase per frame (tanpa spike pengisian),
        sesudah hangat tiap frame tinggal copy + overlay dinamis
        (pelanggan/HUD/banner/QR tetap 20fps waktu nyata).
        Kunci statis berubah (event/level/menu/harga) = siklus
        dibuang dan dibangun ulang bertahap. PERCOBAAN: animasi
        latar bergerak 10fps berputar 10 detik; pelanggan/HUD
        tetap 20fps. Bila Kas melihat latar patah/berputar,
        naikkan fase atau matikan lewat BAKSO_BASE_CACHE=0.
        """
        if os.environ.get("BAKSO_BASE_CACHE", "1") == "0":
            img = self._static_layer(t)
            d = make_draw(img)
            self._animated_layer(img, d, t)
            return img
        # Pastikan kunci statis mutakhir sebelum memakai siklus.
        self._static_layer(t, salin=False)
        key = getattr(self, "_static_key", None)
        cache = getattr(self, "_base_cache", None)
        if cache is None or getattr(self, "_base_cache_key", None) != key:
            cache = {}
            self._base_cache = cache
            self._base_cache_key = key
        phase = int(t * 5) % 50  # v1.0.160 200ms, maks 50 frame (~138MB) bukan 100
        img = cache.get(phase)
        if img is None:
            img = self._static_layer(t)
            d = make_draw(img)
            # Fase deterministik 0..9,9 detik: siklus mulus,
            # tidak bergantung jam absolut sesi.
            self._animated_layer(img, d, phase / 5.0)
            if len(cache) < 50:
                cache[phase] = img
            return img.copy()
        return img.copy()

    def _animated_layer(self, img, d, t):
        """Semua animasi latar digambar tiap frame 30fps waktu nyata:
        bintang berkelip, lampu gantung berayun, penjual mengaduk,
        uap, dekorasi upgrade/musiman. Tanpa siklus cache = tanpa
        lompatan putaran dan tanpa tersendat pengisian cache."""
        for x, y in TWINKLES:
            a = int(120 + 110 * math.sin(t * 1.8 + x))
            d.line([(x - 7, y), (x + 7, y)], fill=(255, 250, 220, a), width=2)
            d.line([(x, y - 7), (x, y + 7)], fill=(255, 250, 220, a), width=2)
        self.stall(img, d, t, neutral=True)
        self.upgrades_draw(img, d, t)
        self.seasonal_draw(img, d, t, anim_t=t)

    def _active_overlay(self, img, d, t):
        """Lampu menyala + uap besar di atas layer netral yang di-cache."""
        glow, _, puff = sprites()
        if t < self.dim_until:  # unlike/unsubscribe: warung meredup
            d.rectangle([0, 330, W, H], fill=(5, 8, 26, 96))
        if t < self.lamp_until and t >= self.dim_until:
            for i, x in enumerate((128, 288, 448, 600)):
                sway = 10 * math.sin(t * 1.1 + i * 1.3)
                paste_center(img, glow, x + sway, 596, 1.0, .9)
                d.ellipse([x + sway - 13, 588, x + sway + 13, 614],
                          fill=(255, 226, 150))
        if self.event and self.event["key"] == "natal":
            # napas dingin penjual (layer penjual di-cache, uapnya overlay)
            self._cold_breath(img, 356, 632 + 3 * math.sin(t * 1.5),
                              1.0, t, 0.7)
        if t < self.steam_until:
            px, py = 428, 706
            for i in range(4):
                ph = (t * 0.28 + i / 4) % 1
                x = px + 58 * math.sin(i * 2.4) + 26 * math.sin(ph * 8 + i)
                paste_center(img, puff, x, py - 46 - ph * 215,
                             .6 + ph * 1.0, .55 * (1 - ph))

    # ---------- latar statis ----------
    def background(self):
        if self.bg: return self.bg
        with _ssaa():
            img = Image.new("RGBA", (CANVAS_W, CANVAS_H))
            d = make_draw(img)
            # langit gradasi malam
            for y in range(0, 820, 4):
                d.rectangle([0, y, W, y + 4], fill=mix((13, 18, 48), (86, 58, 96), min(1, y / 620)))
            rng = random.Random(7)
            for _ in range(110):  # bintang
                x, y, r = rng.randint(0, W), rng.randint(0, 330), rng.choice([1, 1, 2, 2, 3])
                d.ellipse([x - r, y - r, x + r, y + r], fill=(255, 250, 220, rng.randint(90, 230)))
            # bulan sabit + halo
            paste_center(img, glow_sprite(80, (240, 235, 200), 60), 596, 196)
            d.ellipse([560, 160, 632, 232], fill=(248, 240, 205))
            d.ellipse([582, 152, 650, 224], fill=(20, 24, 58))
            # gedung jauh
            rng = random.Random(11)
            x = -10
            while x < W:
                bw, bh = rng.randint(56, 110), rng.randint(120, 250)
                d.rectangle([x, 470 - bh, x + bw, 470], fill=(24, 26, 52))
                for wy in range(470 - bh + 16, 452, 26):
                    for wx in range(x + 10, x + bw - 12, 22):
                        if rng.random() < .42:
                            d.rectangle([wx, wy, wx + 10, wy + 13], fill=(255, 205, 110, 190))
                x += bw + rng.randint(4, 18)
            # tanah / trotoar / jalan
            d.rectangle([0, 800, W, H], fill=(58, 50, 58))
            for i in range(9):  # paving perspektif
                y = 812 + i * i * 4 + i * 22
                d.line([(0, y), (W, y)], fill=(72, 63, 70), width=3)
            for i in range(-4, 9):
                d.line([(W // 2 + i * 46, 800), (W // 2 + i * 150, H)], fill=(70, 61, 68), width=3)
            d.rectangle([0, 1196, W, H], fill=(40, 40, 48))          # aspal
            for x in range(16, W, 118):                                # marka jalan
                d.rounded_rectangle([x, 1232, x + 62, 1244], 6, fill=(240, 205, 90, 220))
            # genangan memantulkan cahaya
            for (gx, gy, gw) in [(150, 1168, 150), (540, 1146, 180), (350, 1206, 120)]:
                d.ellipse([gx - gw // 2, gy - 12, gx + gw // 2, gy + 12], fill=(96, 110, 150, 90))
                d.ellipse([gx - gw // 3, gy - 6, gx + gw // 3, gy + 6], fill=(255, 190, 100, 60))
            self._sign_board(img, d)
            self._stall_static(d)
            # meja/kursi digambar dinamis di draw(): jumlah meja terbuka
            # berubah mengikuti keramaian/level, tidak bisa di-cache latar.
        self.bg = _down(img)
        return self.bg

    def _points(self, key, kind, pts, count=1):
        self.viewers.record_event(key, kind, pts, count)
        self._lb_dirty = True
    def _spawn(self, name, t, menu=None, npc=False, viewer_key=None, regular=False, orders=None, takeaway=False, uji=False, owner=False):
        """Pelanggan datang -> masuk antrean depan gerobak (bukan
        langsung duduk). Alur: antre -> pesan -> dilayani bergilir ->
        duduk acak -> selesai pergi, antrean maju. Meja/kursi penuh
        (atau minta dibungkus) -> terima kantong bungkus lalu pulang."""
        if len(self.customers) >= MAX_CUSTOMERS: return False
        if len(self.queue) >= MAX_QUEUE: return False
        if any(c["name"] == name for c in self.customers): return False
        if orders:
            orders = [(menu_by_label(m[0]), max(1, min(99, int(q)))) for m, q in orders]
            menu = orders[0][0]
        elif menu is not None:
            menu = menu_by_label(menu[0])  # harga selalu mengikuti panel
            orders = [(menu, 1)]
        if menu is None:
            menu = (menu_by_label(self.event["menu"][0]) if getattr(self,"event",None) and random.random() < .3
                    else ("Bakso Biasa", BAKSO_PRICE, "bakso"))
            orders = [(menu, 1)]
        side = random.choice((-1, 1))          # masuk dari kiri/kanan acak
        spot = QUEUE_SPOTS[min(len(self.queue), len(QUEUE_SPOTS) - 1)]
        c = {"name": name, "seat": None, "born": t, "npc": npc,
             "viewer_key": viewer_key, "regular": regular,
             "shirt": random.choice(self.event["shirts"]) if getattr(self,"event",None) and random.random() < .75 else random.choice(SHIRTS),
             "costume": self.event["key"] if getattr(self,"event",None) and (self.event["key"] == "natal" or random.random() < .8) else None,
             "skin": random.choice(SKINS),
             "hair": random.choice(HAIRS), "style": random.randrange(4),
             "menu": menu, "phase": random.uniform(0, 6.28),
             "state": "to_queue", "state_at": t, "server": None,
             "pos": (-90 if side < 0 else W + 90,
                     spot[1] + random.uniform(-46, 78)),
             "scale": spot[2], "moving": False, "target_key": None,
             "order_dur": 0, "serve_dur": 0, "eat_dur": random.uniform(6, 10), "orders": orders,
             "delivered": True, "takeaway": bool(takeaway), "uji": bool(uji),
             "owner": bool(owner),
             "takeaway_reason": "diminta" if takeaway else None,
             "bag": False}
        self.customers.append(c)
        self.queue.append(c)
        self._move_to(c, t, spot, next_state="queue",
                      waypoint=(random.uniform(120, 600),
                                spot[1] + random.uniform(26, 86)))
        return True

    def _waiting_count(self):
        return len(self.queue) + len(getattr(self, "pending_orders", []))

    def _cpu_emergency(self, t=None):
        """v1.0.155: satu-satunya tujuan mode ini speed/unik/write
        sehat berkelanjutan. Speed<0,9 atau unik<17 atau write>160
        atau antre Uji Ramai besar = beban contoh mengalah. Keluar
        hanya sesudah sehat 30 detik (histeresis anti kedip)."""
        h=globals().get("_EGRESS_HEALTH",{})
        speed=h.get("speed",-1); unik=h.get("unik_per_detik",-1); write=h.get("write_max_ms",0)
        bad=((0 <= speed < 0.9) or (0 <= unik < 17) or write > 160
             or (getattr(self,"uji_ramai",False) and self._waiting_count() >= 40))
        now=time.monotonic() if t is None else t
        if bad:
            self._cpu_emergency_until=now+30
            if not getattr(self,"_cpu_emergency_on",False):
                self._cpu_emergency_on=True
                print(f"mode darurat CPU anti-lag HIDUP: speed={speed:.2f}x unik={unik:.1f}/dtk write={write:.0f}ms antre={self._waiting_count()}; Uji Ramai/NPC/label/Hujan mengalah, YouTube+QR/menu prioritas",flush=True)
            return True
        if getattr(self,"_cpu_emergency_on",False) and now < getattr(self,"_cpu_emergency_until",0):
            return True
        if getattr(self,"_cpu_emergency_on",False):
            self._cpu_emergency_on=False
            print("mode darurat CPU anti-lag MATI: speed/unik/write sehat 30 detik",flush=True)
        return False

    def _enqueue_pending(self, name, t, orders=None, viewer_key=None,
                         regular=False, takeaway=False, npc=False, uji=False,
                         owner=False):
        """Pesanan belum muat tampil: masuk daftar tunggu FIFO.
        Penonton yang sama memesan lagi -> pesanannya diperbarui,
        bukan antre dua kali. Kembali nomor tunggu (1-based) atau
        0 bila daftar tunggu pun penuh."""
        if not hasattr(self, "pending_orders"):
            self.pending_orders = []
        for i, pd in enumerate(self.pending_orders):
            if (viewer_key and pd.get("viewer_key") == viewer_key) \
                    or pd["name"] == name:
                if orders:
                    pd["orders"] = orders
                pd["takeaway"] = bool(takeaway) or pd.get("takeaway", False)
                pd["owner"] = bool(owner) or bool(pd.get("owner"))
                return i + 1
        if len(self.pending_orders) >= MAX_PENDING:
            return 0
        self.pending_orders.append({
            "name": name, "viewer_key": viewer_key, "regular": regular,
            "orders": orders, "takeaway": bool(takeaway), "npc": npc,
            "uji": bool(uji), "owner": bool(owner), "at": t})
        return len(self.pending_orders)

    def _spawn_or_pending(self, name, t, menu=None, orders=None,
                          viewer_key=None, regular=False,
                          takeaway=False, npc=False, uji=False, owner=False):
        """Tampilkan pelanggan sekarang, atau daftar tunggu bila
        antrean tampil penuh. Kembali (status, nomor_tunggu)."""
        if any(c["name"] == name or (viewer_key and c.get("viewer_key") == viewer_key)
               for c in self.customers):
            return "sudah", 0
        if self._spawn(name, t, menu, npc=npc, viewer_key=viewer_key,
                       regular=regular, orders=orders, takeaway=takeaway,
                       uji=uji, owner=owner):
            return "tampil", 0
        pos = self._enqueue_pending(name, t, orders=orders,
                                    viewer_key=viewer_key,
                                    regular=regular,
                                    takeaway=takeaway, npc=npc, uji=uji,
                                    owner=owner)
        return ("tunggu", pos) if pos else ("penuh", 0)

    def _promote_pending(self, t):
        """Naikkan daftar tunggu ke antrean tampil begitu ada tempat.
        Dipanggil tiap frame; berhenti di kegagalan pertama yang
        bukan duplikat supaya urutan FIFO tidak dilompati."""
        pending = getattr(self, "pending_orders", None)
        if not pending:
            return
        promoted=0
        while pending and len(self.queue) < MAX_QUEUE \
                and len(self.customers) < MAX_CUSTOMERS and promoted < 2:
            # Penonton asli selalu didahulukan dari pelanggan uji:
            # mode Uji Ramai tidak boleh menahan pesanan sungguhan.
            idx = next((i for i, x in enumerate(pending)
                        if not x.get("uji")), 0)
            pd = pending[idx]
            if pd.get("uji") and self._cpu_emergency(t):
                break  # antre contoh tetap di RAM, tidak diproses visual
            if any(c["name"] == pd["name"] or
                   (pd.get("viewer_key") and c.get("viewer_key") == pd["viewer_key"])
                   for c in self.customers):
                pending.pop(idx)  # sudah tampil lewat jalur lain
                continue
            menu = pd["orders"][0][0] if pd.get("orders") else None
            if self._spawn(pd["name"], t, menu, npc=pd.get("npc", False),
                           viewer_key=pd.get("viewer_key"),
                           regular=pd.get("regular", False),
                           orders=pd.get("orders"),
                           takeaway=pd.get("takeaway", False),
                           uji=pd.get("uji", False),
                           owner=pd.get("owner", False)):
                pending.pop(idx); promoted += 1
            else:
                break

    def _move_to(self, c, t, target, next_state, waypoint=None, dur=None):
        """Jalan melengkung (Bezier) ke target; jalur bervariasi."""
        tx, ty, ts = target
        dist = math.hypot(tx - c["pos"][0], ty - c["pos"][1])
        if dur is None:
            dur = max(0.9, min(5.5, dist / random.uniform(82, 108)))  # jalan wajar ~90px/dtk, bukan lari
        if waypoint is None:
            mx, my = (c["pos"][0] + tx) / 2, (c["pos"][1] + ty) / 2
            # v1.0.95: waypoint sebanding jarak. Offset tetap +-70px
            # membuat gerak pendek (antrean maju) melangkah mundur
            # dulu; gerak <=120px lurus lewat titik tengah.
            if dist <= 120:
                waypoint = (mx, my)
            else:
                waypoint = (mx + random.uniform(-1, 1) * min(35, dist * 0.2),
                            my + random.uniform(-8, min(32, dist * 0.15)))
        c.update({"from_pos": c["pos"], "to_pos": (tx, ty),
                  "from_scale": c["scale"], "to_scale": ts,
                  "waypoint": waypoint, "move_start": t, "move_dur": dur,
                  "next_state": next_state, "moving": True})

    def _pos_at(self, c, t):
        if not c["moving"]:
            return
        k = move_ease((t - c["move_start"]) / max(0.01, c["move_dur"]))
        (x0, y0), (wx, wy), (x1, y1) = c["from_pos"], c["waypoint"], c["to_pos"]
        c["pos"] = ((1 - k) ** 2 * x0 + 2 * (1 - k) * k * wx + k * k * x1,
                    (1 - k) ** 2 * y0 + 2 * (1 - k) * k * wy + k * k * y1)
        c["scale"] = lerp(c["from_scale"], c["to_scale"], k)
        if k >= 1:
            c["pos"] = c["to_pos"]; c["scale"] = c["to_scale"]
            c["moving"] = False; c["state"] = c["next_state"]
            c["state_at"] = t

    def _free_seat_count(self):
        """Kursi kosong di meja yang terbuka (kursi menuju/diduduki
        pelanggan dihitung terisi)."""
        taken = {c["seat"] for c in self.customers
                 if c.get("seat") is not None
                 and c["state"] in ("to_seat", "seated")}
        return sum(1 for i, st in enumerate(SEATS)
                   if i not in taken and st[4] < self.open_tables)

    def _choose_seat(self):
        """Kursi acak dari meja terbuka, tersebar: hindari kursi
        terakhir dan yang menempel pelanggan lain."""
        taken = {c["seat"] for c in self.customers
                 if c["seat"] is not None and c["state"] in ("to_seat", "seated")}
        free = [i for i, st in enumerate(SEATS)
                if i not in taken and st[4] < self.open_tables]
        if not free:
            return None
        dirty_tables = {dd.get("table") for dd in getattr(self, "dirty_dishes", [])}
        clean = [i for i in free if SEATS[i][4] not in dirty_tables]
        if clean:
            free = clean  # pelanggan baru tidak didudukkan di meja kotor
        if len(free) > 1 and self.last_seat in free:
            free.remove(self.last_seat)
        seated = [SEATS[c["seat"]] for c in self.customers
                  if c["seat"] is not None and c["state"] in ("to_seat", "seated")]
        def spread(i):
            if not seated:
                return 999
            return min(math.hypot(SEATS[i][0] - o[0], SEATS[i][1] - o[1])
                       for o in seated)
        roomy = [i for i in free if spread(i) >= 118]
        pool = roomy or free
        pool.sort(key=spread, reverse=True)
        seat = random.choice(pool[:max(1, (len(pool) + 1) // 2)])
        self.last_seat = seat
        return seat

    def _stock_key(self, menu):
        kind = menu[2]
        if kind in ("esteh", "estehjumbo", "esjeruk", "esboba", "jusnaga", "jusmangga", "takjil", "escampur"):
            return "minuman"
        if kind == "mie":
            return "mie"
        return "bakso"
    def _consume_stock(self, menu):
        if not hasattr(self, "stock"):
            self.stock = dict(self._stock_cap())
        keys = [self._stock_key(menu)]
        if menu[2] in ("miebakso", "pangsit", "campur",
                       "miebaksopangsit", "miebaksourat"):
            keys = ["bakso", "mie"]  # menu gabungan: dua bahan berkurang
        elif menu[2] == "beranak":
            keys = ["bakso", "bakso"]  # bakso besar berisi bakso kecil
        elif menu[2] == "bola":
            keys = ["bakso"] * 5  # satu bakso bola sangat besar
        ok = True
        for key in keys:
            if self.stock.get(key, 0) > 0:
                self.stock[key] -= 1
            else:
                ok = False
        return ok  # stok habis: tetap dilayani, tapi lebih lambat
    def _stock_cap(self):
        """Kapasitas stok naik kecil per level bangunan; meja tetap
        maksimal lima seperti sebelumnya."""
        extra = max(0, int(getattr(self, "level", 1)) - 13)
        return {"bakso": min(64, STOCK_CAP["bakso"] + extra * 2),
                "mie": min(44, STOCK_CAP["mie"] + extra),
                "minuman": min(44, STOCK_CAP["minuman"] + extra)}
    def _ensure_upgrade_state(self):
        """Field v1.0.140 aman untuk save lama dan hot-reload yang
        menimpa __dict__ scene lama. Timer penonton tidak disimpan."""
        if not hasattr(self, "property_stage"):
            self.property_stage = 3 if getattr(self, "level", 1) >= 13 else 0
        if not hasattr(self, "property_transition"):
            self.property_transition = None
        if not hasattr(self, "upgrade_progress_real"):
            self.upgrade_progress_real = 0
        if not hasattr(self, "upgrade_legacy_credit"):
            # Scene lama level 13 yang di-hot-reload belum punya
            # field ini: satu kredit catch-up, bukan lompat level.
            self.upgrade_legacy_credit = 1 if getattr(self, "level", 1) == 13 else 0
        if not hasattr(self, "upgrade_last_completed_at"):
            self.upgrade_last_completed_at = 0
        for attr, default in (("_upgrade_viewers", 0),
                              ("_upgrade_stable_since", None),
                              ("_upgrade_stable_accum", 0.0),
                              ("_upgrade_dip_since", None),
                              ("_upgrade_last_check_t", None),
                              ("_upgrade_source", "platform"),
                              ("_upgrade_chat_unique", 0),
                              ("_upgrade_platform_viewers", 0),
                              ("_upgrade_platform_fresh", False),
                              ("_upgrade_yt_age", -1),
                              ("_upgrade_tt_age", -1),
                              ("_upgrade_check_at", 0),
                              ("_upgrade_status_text", ""),
                              ("_upgrade_status_key", None)):
            if not hasattr(self, attr):
                setattr(self, attr, default)
        try:
            self.upgrade_progress_real = max(0, int(self.upgrade_progress_real or 0))
        except (TypeError, ValueError):
            self.upgrade_progress_real = 0
        self.upgrade_legacy_credit = 1 if self.upgrade_legacy_credit else 0
        try:
            self.upgrade_last_completed_at = max(0, int(self.upgrade_last_completed_at or 0))
        except (TypeError, ValueError):
            self.upgrade_last_completed_at = 0
    def _property_eligible(self):
        # Tahap awal lama saja; level 14+ tidak boleh melompat dari
        # level/uang karena wajib progres asli + penonton stabil.
        stage = 0
        for i, (_name, lv, money) in enumerate(PROPERTY_STAGES[:4]):
            if self.level >= lv and self.money >= money:
                stage = i
        return stage
    def _next_upgrade(self):
        """Target renovasi berikut atau None. Satu tahap sekali jalan."""
        self._ensure_upgrade_state()
        if self.property_stage < 3:
            to = self.property_stage + 1
            name, lv, money = PROPERTY_STAGES[to]
            return {"to": to, "name": name, "target_level": None,
                    "progress_need": 0, "money_need": money,
                    "level_need": lv, "credit": False}
        if self.level < 13:
            return None
        next_level = self.level + 1
        progress, money = upgrade_requirement(next_level)
        return {"to": next_level - 10,
                "name": building_name_for_level(next_level),
                "target_level": next_level,
                "progress_need": progress, "money_need": money,
                "level_need": self.level,
                "credit": bool(next_level == 14 and self.upgrade_legacy_credit)}
    def _upgrade_status(self, t):
        """Status/alasan ditahan yang sama untuk HUD, !level, !ruko."""
        self._ensure_upgrade_state()
        tr = self.property_transition
        if tr:
            name = property_name(tr["to"])
            return (f"Renovasi {name} {int(self._renov_frac(t) * 100)}% • "
                    "warung tetap buka")
        nxt = self._next_upgrade()
        if not nxt:
            return f"{property_name(self.property_stage)} • Lv{self.level}"
        viewers = int(getattr(self, "_upgrade_viewers", 0) or 0)
        stable = int(getattr(self, "_upgrade_stable_accum", 0.0) or 0.0)
        if nxt["target_level"] is None:
            if self.level < nxt["level_need"]:
                return (f"Berikutnya {nxt['name']}: Lv{self.level}/"
                        f"{nxt['level_need']}")
            if self.money < nxt["money_need"]:
                return (f"Berikutnya {nxt['name']}: uang "
                        f"{fmt_uang(self.money)}/{fmt_uang(nxt['money_need'])}")
        else:
            if not nxt["credit"] and self.upgrade_progress_real < nxt["progress_need"]:
                return (f"Target bareng: {self.upgrade_progress_real}/"
                        f"{nxt['progress_need']} pesanan asli "
                        f"\u2192 Lv{nxt['target_level']} {nxt['name']}")
            if self.money < nxt["money_need"]:
                return (f"Berikutnya Lv{nxt['target_level']} {nxt['name']}: "
                        f"uang {fmt_uang(self.money)}/"
                        f"{fmt_uang(nxt['money_need'])}")
        cooldown = int(self.upgrade_last_completed_at + UPGRADE_COOLDOWN_S
                       - time.time())
        if cooldown > 0:
            return (f"Siap upgrade {nxt['name']}, jeda renovasi "
                    f"{cooldown // 60}:{cooldown % 60:02d}")
        if getattr(self, "uji_ramai", False):
            return f"Siap upgrade {nxt['name']}, tunggu Uji Ramai selesai"
        if viewers < UPGRADE_MIN_VIEWERS:
            return (f"Siap upgrade, tunggu {UPGRADE_MIN_VIEWERS} penonton "
                    f"aktif ({viewers}/{UPGRADE_MIN_VIEWERS})")
        if stable < UPGRADE_STABLE_S:
            return (f"Siap upgrade, penonton stabil "
                    f"{stable}/{UPGRADE_STABLE_S} detik")
        return f"Siap upgrade {nxt['name']} sekarang"
    def _upgrade_status_live(self, t):
        """Status untuk tampilan live (HUD papan ruko, banner
        !level/!ruko). Kas 28 Des: syarat menunggu penonton aktif
        tidak usah dikasih tahu penonton, jadi status gerbang
        penonton diganti netral nama bangunan berikutnya. Logika
        auto-upgrade dan log panel tetap memakai _upgrade_status
        utuh (termasuk angka penonton) untuk diagnosis Kas."""
        status = self._upgrade_status(t)
        if ("penonton aktif" in status or "penonton stabil" in status):
            # v1.0.179 target bareng tetap tampil (angka pesanan
            # menuju bangunan berikut) tanpa menyebut syarat
            # penonton; progres penuh = target tercapai.
            nxt = self._next_upgrade()
            if nxt and nxt["progress_need"]:
                prog = min(self.upgrade_progress_real,
                           nxt["progress_need"])
                if prog >= nxt["progress_need"]:
                    return f"Target tercapai \u2192 {nxt['name']} segera!"
                return (f"Target bareng: {prog}/{nxt['progress_need']} "
                        f"pesanan asli \u2192 {nxt['name']}")
            if nxt:
                return f"Berikutnya: {nxt['name']}"
            return f"Lv{self.level}"
        return status
    def _renov_frac(self, t):
        tr = getattr(self, "property_transition", None)
        if not tr or tr.get("start") is None:
            return float((tr or {}).get("frac0", 0.0))
        return max(0.0, min(1.0, (t - tr["start"]) / tr["dur"]))
    def _update_property(self, t):
        """Auto-upgrade bangunan bertahap. Renovasi hanya MULAI bila
        progres/uang cukup dan >=5 penonton platform Bakso segar
        stabil 120 detik; sesudah mulai tetap selesai walau penonton
        turun. Warung tetap melayani selama renovasi."""
        self._ensure_upgrade_state()
        tr = self.property_transition
        if tr is not None:
            if tr.get("start") is None:
                tr["start"] = t - tr.get("frac0", 0.0) * tr["dur"]
            if self._renov_frac(t) < 1.0:
                self._upgrade_status_text = self._upgrade_status(t)
                return
            self.property_stage = tr["to"]
            if tr.get("target_level"):
                self.level = max(self.level, int(tr["target_level"]))
            self.property_transition = None
            self._renov_cache = None
            self.upgrade_last_completed_at = int(time.time())
            self._upgrade_stable_since = None
            self._upgrade_stable_accum = 0.0
            self._upgrade_dip_since = None
            name = property_name(self.property_stage)
            self.bg = None; self._static_img = None; self._static_key = None
            self.levelup_until = t + 6
            self.lamp_until = max(self.lamp_until, t + 6)
            self.set_banner("level", f"PERESMIAN LV{self.level}: {name.upper()}!", t)
            speak_text(f"Selamat! Warung naik level {self.level} menjadi {name}.")
            if audio: audio.trigger("subscribe")
            print(f"renovasi selesai, bangunan warung: {name} "
                  f"(level {self.level}, uang Rp{self.money})", flush=True)
            self._upgrade_status_text = self._upgrade_status(t)
            self._upgrade_status_key = None
            self._save_state(t, force=True)
            return
        # Cek penonton Bakso 2x/detik cukup. Sumber utama count
        # platform segar (YouTube <=45d/TikTok <=90d). Bila count
        # platform basi/hilang (polling gagal/parse kosong), metode
        # cadangan = penonton chat unik aktif 120 detik terakhir
        # (_real_count: pelanggan asli + aktivitas chat asli per
        # orang; NPC/pelanggan uji/penonton Hujan tidak masuk).
        # Cadangan TIDAK melonggarkan syarat: tetap >=5 dan timer
        # stabil terakumulasi 120 detik; turun sesaat <=20 detik
        # timer ditahan (anti kedip polling), lebih lama reset.
        # Uji Ramai tetap memblokir dan mereset timer.
        if t >= self._upgrade_check_at:
            self._upgrade_check_at = t + 0.5
            det = self._hook_viewers_detail()
            chat_unique = self._chat_unique_active(t)
            if det["fresh"]:
                viewers, source = det["platform"], "platform"
            else:
                viewers, source = chat_unique, "cadangan-chat"
            self._upgrade_viewers = int(viewers)
            self._upgrade_source = source
            self._upgrade_chat_unique = int(chat_unique)
            self._upgrade_platform_viewers = int(det["platform"])
            self._upgrade_platform_fresh = bool(det["fresh"])
            self._upgrade_yt_age = int(det["yt_age"])
            self._upgrade_tt_age = int(det["tt_age"])
            last = self._upgrade_last_check_t
            dt = 0.0 if last is None else max(0.0, min(1.0, t - last))
            self._upgrade_last_check_t = t
            if viewers >= UPGRADE_MIN_VIEWERS and not getattr(self, "uji_ramai", False):
                if self._upgrade_stable_since is None:
                    self._upgrade_stable_since = t
                self._upgrade_stable_accum = min(
                    float(UPGRADE_STABLE_S),
                    float(self._upgrade_stable_accum or 0.0) + dt)
                self._upgrade_dip_since = None
            elif (not getattr(self, "uji_ramai", False)
                  and float(self._upgrade_stable_accum or 0.0) > 0):
                if self._upgrade_dip_since is None:
                    self._upgrade_dip_since = t
                elif t - self._upgrade_dip_since > UPGRADE_DIP_GRACE_S:
                    self._upgrade_stable_since = None
                    self._upgrade_stable_accum = 0.0
                    self._upgrade_dip_since = None
            else:
                self._upgrade_stable_since = None
                self._upgrade_stable_accum = 0.0
                self._upgrade_dip_since = None
        nxt = self._next_upgrade()
        status = self._upgrade_status(t)
        self._upgrade_status_text = status
        # Log hanya saat keadaan berubah, bukan tiap detik timer.
        stable_bucket = min(UPGRADE_STABLE_S,
                            int(self._upgrade_stable_accum or 0.0) // 30)
        status_key = (status.split(" stabil ")[0], self._upgrade_viewers,
                      stable_bucket, bool(getattr(self, "uji_ramai", False)),
                      self._upgrade_source, self._upgrade_chat_unique,
                      self._upgrade_platform_viewers,
                      self._upgrade_platform_fresh)
        if nxt and status_key != self._upgrade_status_key:
            self._upgrade_status_key = status_key
            cooldown = max(0, int(self.upgrade_last_completed_at
                                  + UPGRADE_COOLDOWN_S - time.time()))
            print(f"auto-upgrade bangunan: {status} | sebab: "
                  f"sumber={self._upgrade_source} "
                  f"efektif={self._upgrade_viewers}/{UPGRADE_MIN_VIEWERS} "
                  f"platform={self._upgrade_platform_viewers} "
                  f"segar={self._upgrade_platform_fresh} "
                  f"umur_yt={self._upgrade_yt_age}s "
                  f"umur_tt={self._upgrade_tt_age}s "
                  f"chat_unik_aktif={self._upgrade_chat_unique} "
                  f"stabil={int(self._upgrade_stable_accum or 0.0)}/"
                  f"{UPGRADE_STABLE_S}s "
                  f"uji_ramai={bool(getattr(self, 'uji_ramai', False))} "
                  f"progres={self.upgrade_progress_real}/"
                  f"{nxt['progress_need']} kredit={nxt['credit']} "
                  f"uang={self.money}/{nxt['money_need']} "
                  f"cooldown={cooldown}s", flush=True)
        if not nxt:
            return
        if nxt["target_level"] is None:
            if self.level < nxt["level_need"] or self.money < nxt["money_need"]:
                return
        else:
            if not nxt["credit"] and self.upgrade_progress_real < nxt["progress_need"]:
                return
            if self.money < nxt["money_need"]:
                return
        if getattr(self, "uji_ramai", False):
            return
        if time.time() < self.upgrade_last_completed_at + UPGRADE_COOLDOWN_S:
            return
        if self._upgrade_viewers < UPGRADE_MIN_VIEWERS:
            return
        if float(self._upgrade_stable_accum or 0.0) < UPGRADE_STABLE_S:
            return
        # Konsumsi syarat tepat saat renovasi mulai dan simpan bersama
        # transisi: restart tengah renovasi tidak mengulang/dobel.
        if nxt["target_level"] is not None:
            if nxt["credit"]:
                self.upgrade_legacy_credit = 0
            else:
                self.upgrade_progress_real = max(
                    0, self.upgrade_progress_real - nxt["progress_need"])
        self.property_transition = {
            "from": self.property_stage, "to": nxt["to"],
            "target_level": nxt["target_level"], "start": t,
            "dur": UPGRADE_RENOVASI_S, "frac0": 0.0}
        self._renov_cache = None
        self._upgrade_stable_since = None
        self._upgrade_stable_accum = 0.0
        self._upgrade_dip_since = None
        name = nxt["name"]
        self.set_banner("level", f"RENOVASI DIMULAI: Lv{nxt['target_level'] or self.level} {name}", t)
        speak_text(f"Renovasi dimulai. Warung akan naik menjadi {name}.")
        print(f"renovasi warung dimulai: "
              f"{property_name(self.property_stage)} -> {name} "
              f"(penonton efektif {self._upgrade_viewers} "
              f"sumber {self._upgrade_source}, "
              f"{int(UPGRADE_RENOVASI_S)} detik bertahap)", flush=True)
        self._upgrade_status_text = self._upgrade_status(t)
        self._upgrade_status_key = None
        self._save_state(t, force=True)
    def _renovation_overlay(self, img, d, t):
        """Animasi renovasi: fasad/meja tahap baru naik bertahap dari
        bawah (gambar tahap baru di-cache sekali, tiap frame tinggal
        tempel potongannya), perancah, debu, papan progres."""
        tr = getattr(self, "property_transition", None)
        if not tr:
            return
        frac = self._renov_frac(t)
        if frac < 0.15:
            phase, build = "Persiapan", 0.0
        elif frac < 0.85:
            phase = "Membangun"
            build = ease((frac - 0.15) / 0.70)
        elif frac < 0.97:
            phase, build = "Finishing", 1.0
        else:
            phase, build = "Peresmian", 1.0
        key = (tr["from"], tr["to"], BAKSO_PRICE, img.size)
        if getattr(self, "_renov_cache", None) is None or \
                self._renov_cache[0] != key:
            ov = Image.new("RGBA", img.size, (0, 0, 0, 0))
            od = make_draw(ov)
            old_stage = self.property_stage
            self.property_stage = tr["to"]
            try:
                self._stall_static(od)
            finally:
                self.property_stage = old_stage
            self._renov_cache = (key, ov)
        if build > 0:
            ov = self._renov_cache[1]
            top = int(lerp(940, 360, build) * S)
            box = (int(24 * S), top, int(696 * S), int(946 * S))
            img.paste(ov.crop(box), (box[0], box[1]), ov.crop(box))
        # Perancah: tiang + papan melintang + diagonal, muncul di awal,
        # dibongkar saat finishing.
        if frac < 0.92:
            sway = 2 * math.sin(t * 2.0)
            for x in (40, W - 40):
                d.line([(x, 380), (x, 940)], fill=(120, 90, 60), width=7)
                d.line([(x, 380), (x, 940)], fill=(160, 124, 84), width=3)
            for i, y in enumerate((470, 620, 770)):
                yy = y + sway * (1 if i % 2 else -1)
                d.line([(40, yy), (W - 40, yy)], fill=(140, 104, 70), width=6)
            d.line([(40, 940), (W - 40, 470)], fill=(120, 90, 60, 160), width=4)
            d.line([(W - 40, 940), (40, 470)], fill=(120, 90, 60, 160), width=4)
            # Debu pembangunan melayang di garis kerja.
            work_y = lerp(940, 360, build) if build > 0 else 900
            for i in range(16):
                ph = (t * 0.35 + i / 16) % 1
                x = 70 + (i * 97) % 580 + 18 * math.sin(t * 1.7 + i)
                y = work_y - ph * 90
                r = 4 + ph * 13
                d.ellipse([x - r, y - r * 0.6, x + r, y + r * 0.6],
                          fill=(226, 214, 196, int(120 * (1 - ph))))
        # Papan progres renovasi di tengah atas area warung.
        name = property_name(tr["to"])
        txt = f"RENOVASI {name.upper()} • {phase} {int(frac * 100)}%"
        d.rounded_rectangle([140, 306, 580, 356], 16,
                            fill=(14, 16, 34, 215),
                            outline=(255, 205, 90), width=3)
        d.text((360, 324), txt, font=F_MENU,
               fill=(255, 235, 200), anchor="mm")
        d.rounded_rectangle([170, 338, 550, 348], 5, fill=(52, 56, 76))
        if frac > 0.02:
            d.rounded_rectangle([170, 338, 170 + max(12, 380 * frac), 348], 5,
                                fill=(255, 205, 90))
    def _dish_kind(self, menu):
        """Wadah kotor yang ditinggal menu ini: mangkuk, piring, gelas."""
        label = (menu[0] if menu else "").lower()
        kind = menu[2] if menu and len(menu) > 2 else "bakso"
        if kind in ("esteh", "estehjumbo", "esjeruk", "esboba", "jusnaga", "jusmangga", "escampur") or any(
                w in label for w in ("kopi", "teh", "susu", "jus", "soda",
                                     "boba", "matcha", "air mineral")):
            return "glass"
        if kind in ("tusuk", "bakar", "kerupuk") or any(
                w in label for w in ("sate", "gorengan", "martabak",
                                     "donat", "roti", "kue", "kerupuk")):
            return "plate"
        return "bowl"
    def _leave_dirty_dishes(self, c, t):
        """Pelanggan selesai dan pergi: pesanannya menjadi piring/
        mangkuk/gelas kotor di meja, menunggu dibereskan pembantu."""
        if c.get("dirty_left") or c.get("seat") is None:
            return
        if not c.get("delivered", True):
            return
        seat = c["seat"]
        if not isinstance(seat, int) or not (0 <= seat < len(SEATS)):
            return
        orders = c.get("orders") or [(c.get("menu"), 1)]
        items = []
        for menu, qty in orders:
            try:
                qty = max(1, min(6, int(qty)))
            except (TypeError, ValueError):
                qty = 1
            items.extend([self._dish_kind(menu)] * qty)
        if not items:
            items = ["bowl"]
        if not hasattr(self, "dirty_dishes"):
            self.dirty_dishes = []
        table = SEATS[seat][4]
        for dd in self.dirty_dishes:
            if dd.get("table") == table and dd.get("seat") == seat:
                dd["items"] = (list(dd.get("items") or []) + items)[:12]
                if not c.get("uji"):
                    dd["uji"] = False  # campuran asli: jangan dibuang
                dd["left_at"] = t
                c["dirty_left"] = True
                return
        self.dirty_dishes.append({
            "table": table, "seat": seat, "items": items[:12],
            "uji": bool(c.get("uji")),
            "left_at": t, "seed": random.uniform(0, 6.28)})
        self.dirty_dishes = self.dirty_dishes[-12:]
        c["dirty_left"] = True
    def _maybe_clear_dirty(self, t):
        """Pembantu membereskan meja kotor saat tidak sedang membuat
        pesanan, mengantar, atau belanja. Antrean sangat panjang
        didahulukan sebentar, tetapi meja kotor lama tetap dibereskan."""
        if getattr(self, "helper_task", None):
            return
        dirty = getattr(self, "dirty_dishes", [])
        if not dirty:
            return
        if not (self.helper_active or self.level >= 2
                or t - min(dd.get("left_at", t) for dd in dirty) > 20):
            return
        if any(c["server"] == "helper" and c["state"] in ("ordering", "serving")
               for c in self.queue):
            return
        occupied_tables = {SEATS[c["seat"]][4] for c in self.customers
                           if c.get("seat") is not None
                           and c["state"] in ("to_seat", "seated")}
        ready = [dd for dd in dirty if dd.get("table") not in occupied_tables]
        if not ready:
            return
        ready.sort(key=lambda dd: dd.get("left_at", 0))
        oldest_age = t - ready[0].get("left_at", t)
        if len(self.queue) >= 4 and oldest_age < 15:
            return  # ramai: buat pesanan dulu, bereskan sesudah antrean reda
        dd = ready[0]
        tx, ty, ts = TABLES[dd["table"]]
        side = -1 if dd.get("seat", 0) % 2 == 0 else 1
        target = (tx + side * 52 * ts, ty + 66 * ts)
        dist = math.hypot(target[0] - 462, target[1] - 756)
        self.helper_task = {
            "kind": "clear", "phase": "clear_to_table", "start": t,
            "from": (462, 756), "to": target,
            "dur": max(1.2, dist / 105), "dirty": dd,
            "items": list(dd.get("items") or [])}
        self.helper_active = True
        if t - getattr(self, "_dirty_banner_at", -999) > 30:
            self._dirty_banner_at = t
            self.set_banner("order", "Pembantu membereskan piring kotor di meja", t)
    def _maybe_market(self, t):
        """Stok menipis -> pembantu belanja ke pasar. Tidak berangkat
        bila sedang mengantar/membuat pesanan; stok kritis tetap
        berangkat walau antrean panjang (sesudah pesanan berjalan)."""
        if getattr(self, "helper_task", None):
            return
        if t < getattr(self, "_market_cooldown_until", 0):
            return
        if not (self.helper_active or self.level >= 2):
            return
        if not hasattr(self, "stock"):
            self.stock = dict(self._stock_cap())
        low = [k for k in STOCK_CAP if self.stock.get(k, 0) <= STOCK_LOW[k]]
        if not low:
            return
        critical = any(self.stock.get(k, 0) <= 3 for k in low)
        if not critical and len(self.queue) > 3:
            return  # ramai: tunggu antrean reda dulu
        if any(c["server"] == "helper" and c["state"] in ("ordering", "serving")
               for c in self.queue):
            return  # selesaikan pesanan yang sedang dibuat
        names = ", ".join(STOCK_LABEL[k].lower() for k in low)
        self.helper_task = {
            "kind": "market", "phase": "market_out", "start": t,
            "from": (462, 756), "to": (806, 918),
            "dur": 2.6 if self._waiting_count() >= 7 else 4.2,
            "low": low}
        self.set_banner("order",
                        f"Stok {names} menipis, pembantu belanja ke pasar", t)
        print(f"pembantu belanja ke pasar: stok {self.stock}", flush=True)
    def _start_order(self, c, t, server):
        c["state"] = "ordering"; c["state_at"] = t; c["server"] = server
        speed = 0.68 if server == "helper" else 1.0
        if getattr(self, "level", 1) > 13:
            speed *= max(0.82, 1.0 - min(0.18, (self.level - 13) * 0.015))
        # Ramai banget: tangan penjual/pembantu bergerak lebih cepat
        # supaya daftar tunggu tidak mengular tanpa akhir. Kecepatan
        # jalan pelanggan tidak berubah (tidak terlihat berlari).
        waiting = self._waiting_count()
        if waiting >= 20:
            speed *= 0.38
        elif waiting >= 12:
            speed *= 0.48
        elif waiting >= 7:
            speed *= 0.62
        elif waiting >= 4:
            speed *= 0.85
        c["order_dur"] = random.uniform(1.5, 2.3) * speed
        c["serve_dur"] = random.uniform(1.8, 2.8) * speed
        orders = c.get("orders") or [(c["menu"], 1)]
        orders = [(menu_by_label(m[0]), max(1, min(99, int(q)))) for m, q in orders]
        c["orders"] = orders; c["menu"] = orders[0][0]
        # Meja & kursi sudah penuh saat pesan/bayar: langsung dibungkus,
        # tidak menunggu kursi kosong sambil berdiri.
        if not c.get("takeaway") and self._free_seat_count() == 0:
            c["takeaway"] = True; c["takeaway_reason"] = "penuh"
        stock_ok = True
        if not c.get("uji"):
            for menu_item, qty in orders:
                for _ in range(qty):
                    stock_ok = self._consume_stock(menu_item) and stock_ok
        if not stock_ok:
            c["serve_dur"] *= 1.8  # stok habis, pembantu sedang belanja
        total = sum(m[1] * q for m, q in orders)
        if not c.get("uji"):
            self.money += total
        if c.get("viewer_key") and not c.get("uji"):
            self.viewers.record_orders(c["viewer_key"], orders)
            self._lb_dirty = True
        label = " + ".join(m[0] + (f" x{q}" if q > 1 else "") for m, q in orders)
        suffix = (" (bungkus, meja penuh)" if c.get("takeaway_reason") == "penuh"
                  else " (dibungkus)" if c.get("takeaway") else "")
        if not c.get("uji"):  # banner uji tidak menimpa chat asli
            self.set_banner("order", f"{c['name']} pesan {label} {fmt_rb(total)}{suffix}", t)
        if audio and t - self._last_audio >= 0.4:
            self._last_audio = t; audio.trigger("comment")

    def _leave_takeaway(self, c, t):
        """Terima kantong bungkus lalu pulang: tidak duduk, tidak
        diantar pembantu ke meja, tidak meninggalkan piring kotor."""
        orders = c.get("orders") or [(c.get("menu"), 1)]
        label = " + ".join(m[0] + (f" x{q}" if q > 1 else "")
                           for m, q in orders if m)
        c["takeaway"] = True; c["bag"] = True; c["seat"] = None
        c["delivered"] = True; c["dirty_left"] = True; c["server"] = None
        if c in self.queue:
            self.queue.remove(c)
        if c.get("uji"):
            pass  # banner bungkus uji tidak menimpa chat asli
        elif c.get("takeaway_reason") == "penuh":
            self.set_banner("order",
                            f"Meja & kursi penuh, {short_name(c['name'])} "
                            f"beli bungkus {label}", t)
        else:
            self.set_banner("order",
                            f"{short_name(c['name'])} bawa pulang {label}", t)
        print(f"bungkus: {short_name(c['name'])} -> {label} "
              f"({c.get('takeaway_reason') or 'diminta'})", flush=True)
        side = -1 if c["pos"][0] < W / 2 else 1  # pulang ke sisi terdekat
        c["state"] = "leaving"; c["state_at"] = t
        self._move_to(c, t, (-90 if side < 0 else W + 90,
                             max(946, min(1230, c["pos"][1]
                                          + random.uniform(-24, 60))),
                             c["scale"]),
                      next_state="gone",
                      waypoint=(random.uniform(90, 630),
                                c["pos"][1] + random.uniform(16, 76)))

    def _finish_serving(self, c, t):
        """Selesai dilayani: hitung terlayani/level, keluar antrean
        (antrean maju), lalu duduk acak. Meja/kursi penuh atau minta
        dibungkus -> beli bungkus dan pulang membawa kantong."""
        if not c.get("uji"):
            self.served += 1
        self._ensure_upgrade_state()
        # Sesudah level 13 progres bangunan hanya dari pesanan
        # penonton asli yang selesai: NPC, Uji Ramai, dan owner
        # tidak mengisi progres (served/uang lama tetap berjalan).
        if self.level >= 13 and c.get("viewer_key") and not c.get("npc") \
                and not c.get("uji") and not c.get("owner"):
            self.upgrade_progress_real += 1
        targets = [2, 5, 9, 14, 20, 28, 38, 50, 65, 85, 110, 140]
        new_level = 1 + sum(1 for tg in targets if self.served >= tg)
        if self.level < 13 and not c.get("uji") and new_level > self.level:
            self.level = new_level; self.levelup_until = t + 6
            self.lamp_until = max(self.lamp_until, t + 6)
            self.set_banner("level", f"WARUNG NAIK LEVEL {self.level}!", t)
            if audio: audio.trigger("subscribe")
        if c in self.queue:
            self.queue.remove(c)
        c["server"] = None
        if self._waiting_count() >= 7 and not c.get("full"):
            c["eat_dur"] = min(c.get("eat_dur", 8), 5.0)
        if c.get("takeaway"):
            self._leave_takeaway(c, t)
            return
        seat = self._choose_seat()
        # Pembagian tugas adaptif: antrean panjang -> pembantu fokus
        # membuat pesanan, pelanggan bawa sendiri. Antrean pendek tapi
        # warung ramai -> pembantu mengantar pesanan ke meja.
        c["delivered"] = True
        if seat is not None and self.helper_active \
                and not getattr(self, "helper_task", None) \
                and len(self.queue) <= 3 and len(self.customers) >= 4:
            sx, sy, ss, _f, _ti = SEATS[seat]
            self.helper_task = {
                "customer": c, "phase": "to_table", "start": t,
                "from": (462, 756), "to": (sx + 52 * ss, sy + 6),
                "menu": c["menu"]}
            dist = math.hypot(sx + 52 * ss - 462, sy + 6 - 756)
            self.helper_task["dur"] = max(1.2, dist / 105)
            c["delivered"] = False
            self.set_banner("order",
                            f"Pembantu antar {c['menu'][0]} ke {c['name']}", t)
        if seat is None:
            # Kursi terakhir baru saja terisi selama pesanan dibuat.
            c["takeaway_reason"] = "penuh"
            self._leave_takeaway(c, t)
        else:
            c["seat"] = seat
            sx, sy, ss, _f, _ti = SEATS[seat]
            c["state"] = "to_seat"
            self._move_to(c, t, (sx, sy, ss), next_state="seated",
                          waypoint=(random.uniform(90, 630),
                                    max(sy, c["pos"][1]) + random.uniform(10, 70)))

    def _upgrade_state(self, t):
        """Upgrade otomatis dari level (permanen) + keramaian (sementara):
        meja tambahan dibuka, karyawan pembantu datang, dekorasi naik."""
        n = len(self.customers) + min(4, len(getattr(self, "pending_orders", [])))
        dt = max(0.0, min(1.0, t - self._last_update_t))
        self._last_update_t = t
        self.crowd_ema += (n - self.crowd_ema) * min(1.0, dt * 0.25)
        tier = 0
        for lv, tr in ((2, 1), (3, 2), (5, 3), (7, 4)):
            if self.level >= lv:
                tier = tr
        if n >= 7 or len(self.queue) >= 4:
            tier = min(4, tier + 1)
        elif n >= 5:
            tier = max(tier, 2)
        self.upgrade_tier = tier
        self.open_tables = (3 + (1 if self.level >= 2 or n >= 4 else 0)
                            + (1 if self.level >= 4 or n >= 6 else 0))
        dirty = getattr(self, "dirty_dishes", [])
        if dirty:
            self.open_tables = max(
                self.open_tables,
                min(len(TABLES), max(dd.get("table", 0) for dd in dirty) + 1))
        self.helper_active = (self.level >= 3 or self._waiting_count() >= 3
                              or n >= 6
                              or bool(getattr(self, "helper_task", None))
                              or (self.level >= 2 and bool(dirty)))

    def _npc_maybe(self, t):
        if self._cpu_emergency(t):
            return
        if not getattr(self, "npc_enabled", True):
            return  # penonton asli ramai: NPC dimatikan (v1.0.85)
        if getattr(self, "uji_ramai", False):
            return  # sudah ramai oleh pelanggan uji
        """Sepi tetap hidup: penonton lama tidak komentar -> pelanggan
        NPC sesekali datang antre seperti biasa (maks 1, tanpa poin)."""
        if t < self.next_npc_at:
            return
        if (t - self.last_real_at > 18 and not self.queue
                and len(self.customers) <= 1
                and not any(c["npc"] for c in self.customers)):
            menu = self.event["menu"] if self.event and random.random() < .45 else menu_by_label(random.choice(["Bakso Biasa", "Bakso Urat", "Mie Ayam", "Mie Ayam Bakso", "Bakso Tusuk", "Es Teh"]))
            if self._spawn(npc_name([c["name"] for c in self.customers]),
                           t, menu, npc=True):
                self.next_npc_at = t + random.uniform(26, 42)
                return
        self.next_npc_at = t + 8

    def _refresh_event(self, t):
        """Cek pergantian event tiap detik supaya tepat tengah malam
        WIB; dekorasi crossfade 10 detik, backsound tetap lagu Kas,
        live tidak restart."""
        if t < self._event_check_at:
            return
        self._event_check_at = t + 1
        ev = seasonal_event()
        old = self.event["key"] if self.event else None
        new = ev["key"] if ev else None
        if new != old:
            self.event_prev = self.event
            self.event = ev
            self._event_fade_at = t; self._event_bg_swapped = False
            self._event_announced = False
            print(f"event musiman WIB berganti bertahap: "
                  f"{old or 'biasa'} -> {new or 'biasa'}", flush=True)
        if self.event_prev is not None or not self._event_bg_swapped:
            k = (t - self._event_fade_at) / 10
            if k >= .5 and not self._event_bg_swapped:
                self._event_bg_swapped = True
                self.bg = None
                self._static_img = None; self.bg = None
            if k >= 1:
                self.event_prev = None
        if self.event and not self._event_announced:
            self._event_announced = True
            self.set_banner("event", self.event["banner"], t)
        elif self.event and t >= self._event_banner_at and t >= self.banner_until:
            self._event_banner_at = t + 50
            self.set_banner("event", self.event["banner"], t)
    def _update_helper(self, t):
        task = getattr(self, "helper_task", None)
        if not task:
            return
        if t - task["start"] < task["dur"]:
            return
        phase = task["phase"]
        if phase == "market_out":
            # Sampai pasar (di luar layar kanan): belanja sebentar.
            task.update({"phase": "market_buy", "start": t,
                         "from": task["to"], "to": task["to"],
                         "dur": 2.0 if self._waiting_count() >= 7 else 3.5})
            return
        if phase == "market_buy":
            task.update({"phase": "market_return", "start": t,
                         "from": (806, 918), "to": (462, 756),
                         "dur": 2.6 if self._waiting_count() >= 7 else 4.2})
            return
        if phase == "market_return":
            # Pulang membawa belanjaan: stok penuh lagi.
            if not hasattr(self, "stock"):
                self.stock = dict(self._stock_cap())
            for k, cap in self._stock_cap().items():
                self.stock[k] = cap
            self._market_cooldown_until = t + 20
            self.helper_task = None
            self.set_banner("order",
                            "Pembantu pulang belanja, stok penuh lagi!", t)
            print(f"pembantu pulang belanja: stok {self.stock}", flush=True)
            self._save_state(t, force=True)
            return
        if phase == "clear_to_table":
            task.update({"phase": "clear_collect", "start": t,
                         "from": task["to"], "to": task["to"], "dur": 1.5})
            return
        if phase == "clear_collect":
            dd = task.get("dirty")
            if dd in getattr(self, "dirty_dishes", []):
                self.dirty_dishes.remove(dd)
            task.update({"phase": "clear_return", "start": t,
                         "from": task["to"], "to": (462, 756),
                         "dur": max(1.1, math.hypot(task["to"][0] - 462,
                                                    task["to"][1] - 756) / 110)})
            return
        if phase == "clear_return":
            self.helper_task = None
            print("pembantu selesai membereskan meja kotor", flush=True)
            self._save_state(t, force=True)
            return
        c = task["customer"]
        if phase == "to_table" and c not in self.customers:
            task.update({"phase": "return", "start": t,
                         "from": task["to"], "to": (462, 756),
                         "dur": max(1.0, math.hypot(task["to"][0] - 462,
                                                    task["to"][1] - 756) / 115)})
            return
        if phase == "to_table":
            c["delivered"] = True
            if c["state"] == "seated":
                c["state_at"] = t  # mulai makan saat pesanan tiba
            task.update({"phase": "return", "start": t,
                         "from": task["to"], "to": (462, 756),
                         "dur": max(1.0, math.hypot(task["to"][0] - 462,
                                                    task["to"][1] - 756) / 115)})
        else:
            self.helper_task = None

    # ---------- mode Uji Ramai (panel) ----------
    UJI_DURASI = 600  # detik; mati otomatis, panel memakai angka sama
    _UJI_NAMA = ("Rina", "Budi", "Sari", "Andi", "Dewi", "Rizky",
                 "Putri", "Dimas", "Ayu", "Fajar", "Nadia", "Yoga",
                 "Intan", "Bayu", "Citra", "Eko", "Maya", "Rian",
                 "Lestari", "Gilang", "Tari", "Hadi", "Sinta", "Wahyu",
                 "Rani", "Dedi", "Fitri", "Arief", "Nia", "Joko")
    _UJI_MENU = ("Bakso Urat", "Mie Ayam Bakso", "Bakso Mercon",
                 "Mie Ayam", "Bakso Jumbo", "Bakso Tusuk", "Es Teh",
                 "Kopi Susu", "Bakso Beranak", "Es Jeruk", "Bakso Telur",
                 "Mie Bakso")

    # ---------- NPC adaptif: asli ramai -> contoh mundur ----------
    NPC_OFF_REAL = 6    # penonton asli aktif sebanyak ini: NPC mati
    NPC_ON_REAL = 2     # sepi sampai sebanyak ini: NPC hidup lagi
    NPC_QUIET_S = 45    # sepi harus bertahan selama ini (anti kedip)
    REAL_ACTIVE_S = 120  # jendela aktivitas chat penonton asli

    def _real_count(self, t):
        """Penonton asli aktif, dihitung per orang: tampil di warung
        + daftar tunggu + yang aktif chat dalam 2 menit terakhir.
        Pelanggan uji/NPC tidak pernah dihitung."""
        keys = set()
        for c in self.customers:
            if c.get("npc") or c.get("uji") or c["state"] in ("leaving", "gone"):
                continue
            keys.add(c.get("viewer_key") or c["name"])
        for pd in getattr(self, "pending_orders", []):
            if pd.get("npc") or pd.get("uji"):
                continue
            keys.add(pd.get("viewer_key") or pd["name"])
        aktif = getattr(self, "_real_active", {})
        for k, at in list(aktif.items()):
            if t - at <= self.REAL_ACTIVE_S:
                keys.add(k)
            elif len(aktif) > 500:
                del aktif[k]  # pangkas supaya tidak membengkak
        return len(keys)

    def _catat_komentar_aktif(self, key, name, identity, t):
        """Catat komentar/order per AKUN untuk cadangan upgrade.
        Kunci = channel_id (yt:<id>/tiktok:<id>) bila ada, else
        name:<username ternormalisasi>. Satu akun komentar 5x
        tetap satu kunci; akun yang dulu tercatat nama lalu
        channel_id-nya terbaca digabung (kunci nama dibuang)
        supaya tidak dobel. Bot chat tidak dicatat."""
        n = str(name or "").lower()
        if "nightbot" in n or n in ("bot", "streamelements",
                                    "streamlabs"):
            return
        if not hasattr(self, "_comment_active"):
            self._comment_active = {}
        identity = identity or {}
        name_key = _identity_key(
            name, {"username": identity.get("username") or name})
        if key and key != name_key:
            self._comment_active.pop(name_key, None)
        self._comment_active[key or name_key] = t

    def _chat_unique_active(self, t):
        """Jumlah AKUN BERBEDA yang komentar/order dalam jendela
        UPGRADE_CHAT_WINDOW_S. Dedupe per channel/akun: 1 akun
        komentar 5 kali = 1, bukan 5. Hanya komentar/order asli
        (bukan like/join/NPC/uji) yang masuk _comment_active."""
        keys = set()
        for k, at in list(getattr(self, "_comment_active", {}).items()):
            if t - at > UPGRADE_CHAT_WINDOW_S:
                continue
            n = str(k).lower()
            if "nightbot" in n or n in ("bot", "streamelements",
                                        "streamlabs",
                                        "name:nightbot",
                                        "name:streamelements",
                                        "name:streamlabs"):
                continue
            keys.add(k)
        return len(keys)

    def _send_home(self, c, t):
        """Satu pelanggan contoh/NPC pulang jalan keluar (tidak lenyap
        mendadak, kursi/antrean dilepas untuk penonton asli)."""
        if c in self.queue:
            self.queue.remove(c)
        c["server"] = None; c["seat"] = None
        c["dirty_left"] = True; c["delivered"] = True
        side = -1 if c["pos"][0] < W / 2 else 1
        c["state"] = "leaving"; c["state_at"] = t
        self._move_to(c, t, (-90 if side < 0 else W + 90,
                             max(946, min(1230, c["pos"][1]
                                          + random.uniform(-24, 60))),
                             c["scale"]),
                      next_state="gone",
                      waypoint=(random.uniform(90, 630),
                                c["pos"][1] + random.uniform(16, 76)))

    def _npc_set_enabled(self, on, t, real):
        if on == getattr(self, "npc_enabled", True):
            return
        self.npc_enabled = on
        self._npc_quiet_since = None
        if not on:
            # Asli ramai: contoh mundur semua, tempat untuk orang asli.
            self.pending_orders = [pd for pd in
                                   getattr(self, "pending_orders", [])
                                   if not pd.get("uji") and not pd.get("npc")]
            self.dirty_dishes = [dd for dd in
                                 getattr(self, "dirty_dishes", [])
                                 if not dd.get("uji")]
            task = getattr(self, "helper_task", None)
            if task and ((task.get("customer") or {}).get("uji")
                         or (task.get("customer") or {}).get("npc")):
                task["customer"]["delivered"] = True
                task.update({"phase": "return", "start": t,
                             "from": task.get("to", (462, 756)),
                             "to": (462, 756), "dur": 1.2})
            pulang = 0
            for c in list(self.customers):
                if (c.get("uji") or c.get("npc")) \
                        and c["state"] not in ("leaving", "gone"):
                    self._send_home(c, t); pulang += 1
            self.banner_queue = [b for b in self.banner_queue
                                 if "(uji)" not in b[1]]
            self.set_banner(
                "level",
                "Penonton asli ramai, pelanggan contoh mundur dulu", t)
            print(f"NPC adaptif MATI: penonton asli aktif {real} "
                  f">= {self.NPC_OFF_REAL}; {pulang} pelanggan "
                  "contoh/NPC pulang, daftar tunggu contoh dibuang"
                  + ("; mode Uji Ramai jeda" if self.uji_ramai else ""),
                  flush=True)
        else:
            # Sepi lagi: NPC boleh datang, Uji Ramai yang jeda lanjut.
            self.next_npc_at = min(getattr(self, "next_npc_at", t + 5),
                                   t + 5)
            if getattr(self, "uji_ramai", False):
                self._uji_next_at = t
                self._uji_fx_at = t + 3
            self.set_banner(
                "level",
                "Warung sepi, pelanggan contoh datang lagi", t)
            print(f"NPC adaptif HIDUP lagi: penonton asli aktif {real} "
                  f"<= {self.NPC_ON_REAL} selama {self.NPC_QUIET_S} "
                  "detik; NPC/Uji Ramai boleh mengisi lagi",
                  flush=True)

    def _npc_adapt_tick(self, t):
        real = self._real_count(t)
        if getattr(self, "npc_enabled", True):
            if real >= self.NPC_OFF_REAL:
                self._npc_set_enabled(False, t, real)
            return
        # NPC sedang mati: hidup lagi hanya bila benar-benar sepi
        # dan bertahan, bukan sesaat (histeresis 6 mati / 2 hidup).
        if real <= self.NPC_ON_REAL:
            if self._npc_quiet_since is None:
                self._npc_quiet_since = t
            elif t - self._npc_quiet_since >= self.NPC_QUIET_S:
                self._npc_set_enabled(True, t, real)
        else:
            self._npc_quiet_since = None

    def _uji_orders(self):
        labels = list(self._UJI_MENU)
        if self.event:
            labels.insert(0, self.event["menu"][0])
        orders = [(menu_by_label(random.choice(labels)), 1)]
        if random.random() < .45:  # pesanan gabungan + minuman
            orders.append((menu_by_label(random.choice(
                ("Es Teh", "Es Jeruk", "Es Boba", "Jus Buah Naga", "Jus Mangga", "Kopi Susu"))), 1))
        return orders

    def _uji_add_one(self, t):
        """Satu pelanggan uji masuk antrean tampil / daftar tunggu.
        Tanpa viewer_key: tidak ada baris database, poin, atau
        catatan pesanan yang bisa tercemar."""
        self._uji_seq = getattr(self, "_uji_seq", 0) + 1
        nama = (f"{self._UJI_NAMA[self._uji_seq % len(self._UJI_NAMA)]} "
                f"{self._uji_seq:02d}")
        orders = self._uji_orders()
        return self._spawn_or_pending(
            nama, t, orders[0][0], orders=orders, uji=True,
            takeaway=random.random() < .18)

    def _uji_start(self, t):
        if getattr(self, "uji_ramai", False):
            self._uji_until = t + self.UJI_DURASI  # perpanjang saja
            self.set_banner("level", "MODE UJI RAMAI diperpanjang 10 menit", t)
            return
        self.uji_ramai = True
        self._uji_until = t + self.UJI_DURASI
        self._uji_next_at = t
        self._uji_fx_at = t + 3
        # Langsung penuh: pelanggan uji duduk di kursi kosong dulu
        # (jalan masuk ke meja), lalu antrean tampil, lalu daftar
        # tunggu besar supaya HUD Antre terlihat sangat ramai.
        for _ in range(10):
            seat = self._choose_seat()
            if seat is None or len(self.customers) >= MAX_CUSTOMERS:
                break
            self._uji_seq = getattr(self, "_uji_seq", 0) + 1
            nama = (f"{self._UJI_NAMA[self._uji_seq % len(self._UJI_NAMA)]} "
                    f"{self._uji_seq:02d}")
            orders = self._uji_orders()
            if not self._spawn(nama, t, orders[0][0], orders=orders,
                               uji=True):
                break
            c = self.customers[-1]
            if c in self.queue:
                self.queue.remove(c)
            sx, sy, ss, _f, _ti = SEATS[seat]
            c["seat"] = seat; c["state"] = "to_seat"
            c["delivered"] = True
            c["eat_dur"] = random.uniform(14, 30)
            self._move_to(c, t, (sx, sy, ss), next_state="seated",
                          waypoint=(random.uniform(90, 630),
                                    max(sy, c["pos"][1])
                                    + random.uniform(10, 70)))
        for _ in range(76):
            self._uji_add_one(t)
        self.set_banner(
            "level",
            "MODE UJI RAMAI: pelanggan contoh, data asli aman", t)
        speak_text("Mode uji ramai dimulai. Ini pelanggan contoh untuk "
                   "melihat warung saat sangat ramai. Uang, poin, dan "
                   "data penonton asli tidak berubah.")
        if audio:
            audio.trigger("subscribe")
        print(f"mode Uji Ramai HIDUP 10 menit: {len(self.customers)} "
              f"pelanggan tampil, antre {self._waiting_count()} "
              "(data asli tidak disentuh)", flush=True)

    def _uji_stop(self, t, otomatis=False):
        if not getattr(self, "uji_ramai", False):
            return
        self.uji_ramai = False
        self._uji_until = 0
        # Daftar tunggu uji dibuang; pelanggan uji tampil pulang
        # berjalan keluar (tidak lenyap mendadak, tidak duduk lagi).
        self.pending_orders = [pd for pd in
                               getattr(self, "pending_orders", [])
                               if not pd.get("uji")]
        self.dirty_dishes = [dd for dd in
                             getattr(self, "dirty_dishes", [])
                             if not dd.get("uji")]
        task = getattr(self, "helper_task", None)
        if task and (task.get("customer") or {}).get("uji"):
            task["customer"]["delivered"] = True
            task.update({"phase": "return", "start": t,
                         "from": task.get("to", (462, 756)),
                         "to": (462, 756), "dur": 1.2})
        for c in list(self.customers):
            if c.get("uji") and c["state"] not in ("leaving", "gone"):
                self._send_home(c, t)
        self.banner_queue = [b for b in self.banner_queue
                             if "(uji)" not in b[1]]
        self.set_banner(
            "level",
            "MODE UJI RAMAI selesai (otomatis), warung kembali normal"
            if otomatis else
            "MODE UJI RAMAI dimatikan, warung kembali normal", t)
        speak_text("Mode uji ramai selesai. Warung kembali normal.")
        print("mode Uji Ramai MATI"
              + (" (otomatis 10 menit)" if otomatis else " (dari panel)")
              + "; pelanggan uji pulang, data asli utuh", flush=True)

    def _uji_tick(self, t):
        if not getattr(self, "uji_ramai", False):
            return
        if self._cpu_emergency(t):
            self._uji_until = getattr(self, "_uji_until", t) + 1 / FPS
            return  # tidak tambah pelanggan/efek/TTS saat darurat
        if not getattr(self, "npc_enabled", True):
            # Jeda karena penonton asli ramai: durasi uji tidak
            # hangus, lanjut mengisi lagi saat warung sepi.
            self._uji_until = getattr(self, "_uji_until", t) + 1 / FPS
            return
        if t >= getattr(self, "_uji_until", 0):
            self._uji_stop(t, otomatis=True)
            return
        if t >= getattr(self, "_uji_next_at", 0):
            self._uji_next_at = t + 0.45
            uji_tunggu = sum(1 for pd in
                             getattr(self, "pending_orders", [])
                             if pd.get("uji"))
            if uji_tunggu < 70:  # jaga daftar tunggu tetap sangat ramai
                self._uji_add_one(t)
                self._uji_add_one(t)
        if t >= getattr(self, "_uji_fx_at", 0):
            # Efek like/subscribe/share hanya visual: penghitung
            # like/sub/share dan poin penonton TIDAK berubah.
            self._uji_fx_at = t + random.uniform(3.5, 6)
            fx = random.choice(("steam", "hearts", "lamp", "share"))
            if fx == "steam":
                self.steam_until = t + 5
            elif fx == "hearts":
                self.hearts_until = t + 4
            elif fx == "lamp":
                self.lamp_until = max(self.lamp_until, t + 6)
            else:
                self.share_until = t + 5

    def _uji_draw(self, d, t):
        """Pil penanda jelas di layar selama mode uji hidup."""
        if not getattr(self, "uji_ramai", False):
            return
        sisa = max(0, int(getattr(self, "_uji_until", t) - t))
        if not getattr(self, "npc_enabled", True):
            txt = "MODE UJI RAMAI \u2022 jeda, penonton asli ramai"
        else:
            txt = (f"MODE UJI RAMAI \u2022 pelanggan contoh \u2022 "
                   f"{sisa // 60}:{sisa % 60:02d}")
        tw = text_w(d, txt, F_SMALL)
        x0, x1 = 360 - tw / 2 - 22, 360 + tw / 2 + 22
        d.rounded_rectangle([x0, 1062, x1, 1114], 26,
                            fill=(120, 30, 90, 232),
                            outline=(255, 220, 120), width=3)
        d.text((360, 1088), txt, font=F_SMALL,
               fill=(255, 244, 214), anchor="mm")


    def _update_customers(self, t):
        self._hook_tick(t)
        self._ev_tick(t)
        self._bot_timer_tick(t)
        self._npc_adapt_tick(t)
        self._uji_tick(t)
        if t >= getattr(self, "quiz_next_at", 75) and t >= self.banner_until \
                and not getattr(self, "_ev", None):
            self.quiz_next_at = t + 120
            self.quiz_until = t + 30; self.quiz_done = False
            self.set_banner("level",
                            "KUIS: berapa ribu harga Bakso Biasa? Ketik angkanya!", t)
        self._update_helper(t)
        self._update_property(t)
        self._save_state(t)
        self._refresh_event(t)
        self._upgrade_state(t)
        self._maybe_market(t)
        self._maybe_clear_dirty(t)
        self._npc_maybe(t)
        self._promote_pending(t)
        for c in list(self.customers):
            self._pos_at(c, t)
        # Antrean maju: target tiap orang = titik sesuai urutannya.
        for i, c in enumerate(self.queue):
            c["queue_i"] = i
            if c["state"] in ("to_queue", "queue"):
                spot = QUEUE_SPOTS[min(i, len(QUEUE_SPOTS) - 1)]
                if c["target_key"] != i or (not c["moving"]
                        and math.hypot(c["pos"][0] - spot[0],
                                       c["pos"][1] - spot[1]) > 5):
                    c["target_key"] = i
                    self._move_to(c, t, spot, next_state="queue")
        # Dilayani bergilir: kepala antrean ke penjual; bila karyawan
        # pembantu aktif, orang kedua dilayani pembantu bersamaan.
        busy = {c["server"] for c in self.queue
                if c["state"] in ("ordering", "serving")}
        if getattr(self, "helper_task", None):
            busy.add("helper")  # pembantu sedang mengantar
        for i, c in enumerate(self.queue):
            if c["state"] != "queue" or c["moving"]:
                continue
            drink = c["menu"][2] in ("esteh", "estehjumbo", "esjeruk", "esboba", "jusnaga", "jusmangga", "takjil", "escampur")
            # Adaptif: minuman dibuat pembantu (cepat), bakso penjual;
            # antrean panjang semua tangan membuat pesanan bergilir.
            if drink and self.helper_active and "helper" not in busy and i <= 2:
                self._start_order(c, t, "helper"); busy.add("helper")
            elif i == 0 and "main" not in busy:
                self._start_order(c, t, "main"); busy.add("main")
            elif i <= 1 and self.helper_active and "helper" not in busy:
                self._start_order(c, t, "helper"); busy.add("helper")
        for c in list(self.customers):
            if c.get("full") and not c.get("vomit_done") and t >= c.get("vomit_at", 0):
                c["vomit_done"] = True; c["vomit_until"] = t + 3
                self.set_banner("order", f"{short_name(c['name'])} kekenyangan sampai muntah, pesanannya tidak habis! Jeda pesan 1 menit", t)
                speak_text(f"Aduh, {short_name(c['name'])} kekenyangan. Istirahat dulu satu menit ya.")
            st = c["state"]
            if st == "ordering" and t - c["state_at"] >= c["order_dur"]:
                c["state"] = "serving"; c["state_at"] = t
                self.steam_until = max(self.steam_until, t + 2)
            elif st == "serving" and t - c["state_at"] >= c["serve_dur"]:
                self._finish_serving(c, t)
            elif st == "wait_seat" and not c["moving"]:
                # Sisa state versi lama yang menunggu kursi: kursi ada
                # -> duduk, masih penuh -> beli bungkus, tidak menunggu.
                seat = self._choose_seat()
                if seat is not None:
                    c["seat"] = seat
                    sx, sy, ss, _f, _ti = SEATS[seat]
                    c["state"] = "to_seat"
                    self._move_to(c, t, (sx, sy, ss), next_state="seated")
                else:
                    c["takeaway_reason"] = "penuh"
                    self._leave_takeaway(c, t)
            elif st == "seated" and c.get("delivered", True) and t - c["state_at"] >= c["eat_dur"]:
                self._leave_dirty_dishes(c, t)
                side = random.choice((-1, 1))   # pergi ke sisi acak
                c["state"] = "leaving"; c["state_at"] = t
                self._move_to(c, t, (-90 if side < 0 else W + 90,
                                     max(946, min(1230, c["pos"][1]
                                                  + random.uniform(-36, 72))),
                                     c["scale"]),
                              next_state="gone",
                              waypoint=(random.uniform(90, 630),
                                        c["pos"][1] + random.uniform(16, 76)))
            elif st == "gone":
                self.customers.remove(c)
        self.queue = [c for c in self.queue if c in self.customers]
    def _sad_leave(self, name, key, t):
        """Pelanggan yang unlike/unsubscribe jadi sedih dan pergi;
        antrean/seat-nya dilepas supaya yang lain maju."""
        for c in self.customers:
            if c.get("viewer_key") == key or c["name"] == name:
                if c["state"] == "leaving":
                    return
                if c in self.queue:
                    self.queue.remove(c)
                if c["state"] in ("seated", "to_seat"):
                    self._leave_dirty_dishes(c, t)
                c["sad"] = True
                c["state"] = "leaving"; c["state_at"] = t
                side = random.choice((-1, 1))
                self._move_to(c, t, (-90 if side < 0 else W + 90,
                                     max(946, min(1230, c["pos"][1]
                                                  + random.uniform(-20, 50))),
                                     c["scale"]),
                              next_state="gone")
                return

    def _order_gate(self, key, name, orders, t):
        """Jeda pesan 1 menit sesudah kekenyangan. Pesanan kebanyakan
        (>=5 item sekali pesan, atau >=8 item dalam 1 menit) tetap
        dilayani, tapi pelanggan kekenyangan/muntah, tidak habis,
        lalu tidak bisa pesan lagi selama 60 detik."""
        if not hasattr(self, "order_cooldown"): self.order_cooldown = {}
        if not hasattr(self, "recent_order_qty"): self.recent_order_qty = {}
        until = self.order_cooldown.get(key or name, 0)
        if t < until:
            sisa = max(1, int(until - t + .999))
            self.set_banner("order", f"{short_name(name)} masih kekenyangan, jeda pesan {sisa} detik lagi", t)
            print(f"pesanan ditahan jeda kekenyangan: {short_name(name)} sisa {sisa} detik", flush=True)
            return None
        qty = sum(q for _m, q in orders)
        recent = [(at, q) for at, q in self.recent_order_qty.get(key or name, []) if t - at < 60]
        recent.append((t, qty)); self.recent_order_qty[key or name] = recent
        over = qty >= 5 or sum(q for _at, q in recent) >= 8
        if over:
            self.order_cooldown[key or name] = t + 60
        return over
    def _mark_full(self, c, t):
        if c is None: return
        c["full"] = True; c["unfinished"] = True
        c["vomit_at"] = t + 7; c["vomit_done"] = False
        c["eat_dur"] = max(c.get("eat_dur", 8), 13)
    def _bot_say(self, text, t, key=None, force=False):
        """Jawaban bot: banner live + log. Cooldown global 2 dtk dan
        per penonton 5 dtk supaya bot sendiri tidak spam. Posting
        ke chat YouTube belum tersambung (butuh OAuth akun bot)."""
        if not BOT["enabled"]:
            return False
        if not force and t - getattr(self, "_bot_last_at", -999) < 2:
            return False
        if key and not force and t - self._bot_user_at.get(key, -999) < 5:
            return False
        text = " ".join(str(text or "").split())[:220]
        if not text:
            return False
        self._bot_last_at = t
        if key:
            self._bot_user_at[key] = t
        self.set_banner("comment", f"BOT: {text}", t)
        print(f"bot chat: {text}", flush=True)
        return True

    def _bot_spam_check(self, name, text, key, t, identity=None):
        """True bila pesan harus diabaikan sebagai spam (hanya saat
        bot aktif + filter spam hidup). Pemilik tidak pernah kena.
        Spam: pesan sama 3x/10 dtk, link, kapital berlebihan.
        Pelanggar diabaikan 60 dtk, diperingatkan sekali."""
        if not (BOT["enabled"] and BOT["spam"]):
            return False
        if is_owner(name, identity):
            return False
        who = key or name
        if t < self._bot_muted_until.get(who, 0):
            return True
        norm = _norm_chat(text).strip()
        hist = [(tt, tx) for tt, tx in self._bot_spam_hist.get(who, [])
                if t - tt <= 10]
        hist.append((t, norm))
        self._bot_spam_hist[who] = hist[-6:]
        letters = [c for c in str(text or "") if c.isalpha()]
        caps = (len(letters) >= 12
                and sum(c.isupper() for c in letters) / len(letters) > 0.8)
        link = bool(re.search(r"https?://|www\.|\b[a-z0-9-]+\.(com|net|id|xyz|top)\b",
                              str(text or "").lower()))
        repeated = sum(1 for _tt, tx in hist if tx == norm and norm) >= 3
        if repeated or link or caps:
            self._bot_muted_until[who] = t + 60
            self._bot_say(f"{short_name(name)}, pelan-pelan ya, jangan spam. "
                          "Pesanmu kuabaikan sebentar.", t, key=who, force=True)
            print(f"bot chat: spam diabaikan dari {name}: {str(text)[:60]}",
                  flush=True)
            return True
        return False

    def _bot_command(self, name, text, key, t, rec=None):
        """Perintah bot !help/!pesan/!poin + custom panel. True bila
        ditangani bot. !menu/!harga/!antre/!level tetap jalur lama."""
        if not (BOT["enabled"] and BOT["commands"]):
            return False
        m = str(text or "").strip().lower()
        if not m.startswith("!"):
            return False
        cmd = re.sub(r"[^0-9a-z_]", "", m[1:].split()[0]) if m[1:].split() else ""
        if cmd in ("help", "perintah", "bot", "commands"):
            custom = "".join(f" !{c}" for c in list(BOT["custom"])[:6])
            self._bot_say(
                f"{short_name(name)}: !menu !harga !pesan !poin !antre !level{custom}",
                t, key=key or name)
            return True
        if cmd in ("pesan", "cara", "order"):
            self._bot_say(
                f"{short_name(name)}, ketik nama menunya saja, contoh: bakso urat esteh",
                t, key=key or name)
            return True
        if cmd in ("poin", "point", "points"):
            pts = int((rec or {}).get("points", 0) or 0)
            self._bot_say(f"{short_name(name)}, poinmu {pts}.",
                          t, key=key or name)
            return True
        if cmd in BOT["custom"]:
            ans = BOT["custom"][cmd].replace("{nama}", short_name(name))
            self._bot_say(ans, t, key=key or name)
            return True
        return False


    _HOOK_TEKS = {
        "komen": ("Tim Bakso Urat atau Bakso Mercon? Ketik pilihanmu!",
                  "Yang baru gabung, halo! Ketik menu favoritmu ya",
                  "Bakso Jumbo atau Mie Ayam Bakso? Vote di komen!",
                  "Ketik BAKSO, pelangganmu langsung antre di warung"),
        "share": ("Bantu share live ini ke temanmu, warung makin ramai!",
                  "Share ke grupmu ya, biar antreannya makin panjang"),
        "retensi": ("Jangan ke mana-mana, warung lagi jalan terus",
                    "Tetap di sini ya, kuis poin sebentar lagi dimulai"),
    }
    def _hook_viewers_detail(self):
        """Detail count platform untuk log sebab upgrade: angka
        segar per platform, umur data, dan apakah ada sumber
        segar sama sekali. Data basi (>45 dtk YouTube / >90 dtk
        TikTok) dianggap 0; fresh=False berarti count platform
        basi/hilang sehingga cadangan chat boleh dipakai."""
        now = time.time()
        with _chat_status_lock:
            st = dict(CHAT_STATUS)
        yt_raw, tt_raw = st.get("viewers_youtube"), st.get("viewers_tiktok")
        yt_age = int(now - (st.get("viewers_youtube_at") or 0)) \
            if st.get("viewers_youtube_at") else -1
        tt_age = int(now - (st.get("viewers_tiktok_at") or 0)) \
            if st.get("viewers_tiktok_at") else -1
        yt_fresh = isinstance(yt_raw, int) and 0 <= yt_age <= 45
        tt_fresh = isinstance(tt_raw, int) and 0 <= tt_age <= 90
        yt = yt_raw if yt_fresh else 0
        tt = tt_raw if tt_fresh else 0
        return {"platform": yt + tt, "yt": yt, "tt": tt,
                "yt_age": yt_age, "tt_age": tt_age,
                "fresh": bool(yt_fresh or tt_fresh)}

    def _hook_viewers(self):
        """(total segar, youtube_segar, tiktok_segar). Data basi
        dianggap 0: angka lama yang dipertahankan saat polling
        gagal tidak boleh memicu hook untuk penonton yang sudah
        pergi."""
        det = self._hook_viewers_detail()
        return det["platform"], det["yt"], det["tt"]


    # ---------- v1.0.181 event live interaktif ----------
    _EV_MISTERI = ("Bakso Pelangi", "Bakso Lava Keju", "Bakso Awan",
                   "Bakso Bintang", "Bakso Naga Api", "Bakso Pelangi Susu")
    def _sesi_add(self, key, name, pts):
        if not key or pts <= 0:
            return
        rec = self._sesi.setdefault(key, [short_name(name), 0])
        rec[0] = short_name(name); rec[1] += pts
        if len(self._sesi) > 300:  # pangkas terbawah, RAM tetap kecil
            for k, _v in sorted(self._sesi.items(),
                                key=lambda kv: kv[1][1])[:50]:
                del self._sesi[k]
    def _sesi_top(self):
        return [(v[0], v[1]) for _k, v in sorted(
            self._sesi.items(), key=lambda kv: -kv[1][1])[:3] if v[1] > 0]
    def _ev_order(self, key, name, orders, t):
        """Pesanan asli masuk hitungan event aktif. Anti-spam:
        per akun maks 1 hitungan/10 dtk, qty dihitung maks 3,
        jadi spam '1' beruntun tidak memenangkan ronde/target."""
        ev = getattr(self, "_ev", None)
        if not ev or ev["kind"] not in ("kilat", "misteri"):
            return
        who = key or name
        if t - self._ev_last_count.get(who, -999) < 10:
            return
        self._ev_last_count[who] = t
        qty = max(1, min(3, sum(q for _m, q in orders)))
        if ev["kind"] == "kilat":
            rec = ev["skor"].setdefault(who, [short_name(name), 0])
            rec[0] = short_name(name); rec[1] += qty
        else:
            ev["prog"] += qty
            if ev["prog"] >= ev["target"] and not ev.get("terbuka"):
                ev["terbuka"] = True
                menu = None
                for label in self._EV_MISTERI:
                    if label not in DYNAMIC_MENUS:
                        menu = register_dynamic_menu(label)
                        break
                menu = menu or register_dynamic_menu(self._EV_MISTERI[0])
                self._save_state(t, force=True)
                self.hearts_until = t + 5; self.steam_until = t + 5
                self.set_banner("event",
                                f"MENU MISTERI TERBUKA: {menu[0]} "
                                f"{fmt_rb(menu[1])}! Ketik namanya!", t)
                speak_text(f"Menu misteri terbuka: {menu[0]}. "
                           "Silakan pesan.")
                print(f"event misteri terbuka: {menu[0]} "
                      f"target {ev['target']} tercapai", flush=True)
                ev["until"] = min(ev["until"], t + 20)
    def _ev_start(self, kind, t):
        if kind == "kilat":
            self._ev = {"kind": kind, "until": t + 180, "skor": {}}
            txt = "RONDE KILAT 3 MENIT! Pesan terbanyak jadi juara, ketik 1!"
        elif kind == "vip":
            self._ev = {"kind": kind, "until": t + 90, "spawned": False,
                        "nama": None, "mulai": t}
            txt = "PELANGGAN VIP DATANG! Sambut tamu istimewa warung!"
        elif kind == "misteri":
            self._ev = {"kind": kind, "until": t + 300, "prog": 0,
                        "target": 15, "terbuka": False}
            txt = "TARGET BARENG: 15 pesanan membuka MENU MISTERI!"
        else:  # hujan pesanan saat sepi
            self._ev = {"kind": kind, "until": t + 60, "next_spawn": t,
                        "spawned": 0}
            txt = "HUJAN PESANAN! Warung ramai lagi, yuk ikut pesan, ketik 1!"
            self.rain_until = t + 8
        self.set_banner("event", txt, t)
        print(f"event live mulai: {kind}", flush=True)
    def _ev_end(self, t, alasan="selesai"):
        ev = self._ev; self._ev = None
        self._ev_next_at = t + 120  # jeda antar event, layar tidak ramai
        if not ev:
            return
        if ev["kind"] == "kilat" and ev["skor"]:
            who, (nama, skor) = max(ev["skor"].items(),
                                    key=lambda kv: kv[1][1])
            self._sesi_add(who, nama, 10)
            self._points(who, "superchat", 10)
            self.hearts_until = t + 5
            self.set_banner("event",
                            f"JUARA RONDE KILAT: {nama} ({skor} pesanan) "
                            "+10 poin!", t)
            speak_text(f"Juara ronde kilat {nama}. Selamat!")
        elif ev["kind"] == "misteri" and not ev.get("terbuka"):
            self.set_banner("event",
                            f"Menu misteri belum terbuka "
                            f"({ev['prog']}/{ev['target']}), coba lagi "
                            "event berikutnya!", t)
        print(f"event live selesai: {ev['kind']} ({alasan})", flush=True)
    def _ev_tick(self, t):
        """Satu event aktif; tidak mulai saat Uji Ramai/darurat CPU/
        kuis/banner sibuk. Hujan pesanan hanya saat chat sepi
        >=120 dtk dan penonton asli <=2."""
        ev = getattr(self, "_ev", None)
        if getattr(self, "uji_ramai", False):
            if ev:
                self._ev = None; self._ev_next_at = t + 120
            return
        if ev:
            if ev["kind"] == "vip" and not ev["spawned"]:
                nama = "Tamu VIP"
                menu = menu_by_label(random.choice(
                    ("Bakso Jumbo", "Bakso Beranak", "Bakso Sapi")))
                if self._spawn(nama, t, menu, npc=True,
                               orders=[(menu, 1)]):
                    ev["spawned"] = True; ev["nama"] = nama
                    c = next((c for c in self.customers
                              if c["name"] == nama), None)
                    if c is not None:
                        c["vip"] = True
                    self.lamp_until = t + 6
            elif ev["kind"] == "vip" and ev["spawned"] and \
                    t - ev["mulai"] > 15 and not any(
                        c["name"] == ev["nama"] for c in self.customers):
                self.set_banner("event",
                                "Tamu VIP puas! Terima kasih sudah mampir!",
                                t)
                self._ev_end(t, "vip pulang")
                return
            elif ev["kind"] == "hujan" and t >= ev["next_spawn"] and \
                    ev["spawned"] < 5 and not self._cpu_emergency(t):
                ev["next_spawn"] = t + 8
                menu = menu_by_label(random.choice(
                    ("Bakso Biasa", "Bakso Urat", "Mie Ayam", "Es Teh")))
                if self._spawn(npc_name([c["name"]
                                         for c in self.customers]),
                               t, menu, npc=True, orders=[(menu, 1)]):
                    ev["spawned"] += 1
            if t >= ev["until"]:
                self._ev_end(t)
            return
        if t < getattr(self, "_ev_next_at", 90) or t < 60:
            return
        if self._cpu_emergency(t) or t < self.quiz_until:
            return
        if t < self.banner_until or self.banner_queue:
            return  # layar sibuk: tunda, jangan antre basi
        sepi = (t - self.last_real_at >= 120
                and self._real_count(t) <= 2)
        if sepi:
            self._ev_start("hujan", t)
            return
        kind = ("kilat", "vip", "misteri")[self._ev_rot % 3]
        self._ev_rot += 1
        self._ev_start(kind, t)
    def _ev_pill_text(self, t):
        """Teks pil CTA saat event aktif (menggantikan hint Ketik 1
        di zona yang sama, tidak ada kotak baru)."""
        ev = getattr(self, "_ev", None)
        if not ev:
            return None
        sisa = max(0, int(ev["until"] - t))
        mm = f"{sisa // 60}:{sisa % 60:02d}"
        if ev["kind"] == "kilat":
            if ev["skor"]:
                nama, skor = max(ev["skor"].values(), key=lambda v: v[1])
                return (f"RONDE KILAT {mm} \u2022 pemimpin {nama} {skor}"
                        " \u2022 ketik 1!")
            return f"RONDE KILAT {mm} \u2022 pesan terbanyak juara \u2022 ketik 1!"
        if ev["kind"] == "misteri":
            if ev.get("terbuka"):
                return "MENU MISTERI TERBUKA \u2022 ketik namanya!"
            return (f"MENU MISTERI {ev['prog']}/{ev['target']} pesanan"
                    f" \u2022 {mm} \u2022 ketik 1!")
        if ev["kind"] == "vip":
            return "PELANGGAN VIP di warung \u2022 sambut dengan pesananmu!"
        return "HUJAN PESANAN \u2022 yuk ikut pesan \u2022 ketik 1!"

    def _hook_tick(self, t):
        """Hook penonton (v1.0.104, minta Kas): minimal 2 orang
        menonton -> pancing komen/subscribe/share/nonton terus.
        Banner kind hook 4 dtk maks 1x/5 menit (backoff 10-12 menit
        bila 2x tanpa respons chat), TTS maks 1x/15 menit. Selalu
        mengalah pada popup 3 dtk, kuis, banner antre, chat aktif,
        dan timer Bot Chat; Bot Chat default mati tidak disentuh
        (hook pengumuman warung, bukan bot, tidak posting chat)."""
        if t < getattr(self, "_hook_check_at", 0):
            return
        self._hook_check_at = t + 1
        if getattr(self, "uji_ramai", False) or t < 60:
            return
        total, yt, tt = self._hook_viewers()
        if total < 2:
            self._hook_since = None
            return
        if self._hook_since is None:
            self._hook_since = t
            return
        if t - self._hook_since < 20:
            return  # anti kedip satu polling
        base = getattr(self, "_hook_baseline", 0)
        naik = total >= base + 2 and total >= base * 1.5
        milestone = any(base < m <= total for m in (5, 10, 20, 50))
        sepi = t - self.last_real_at >= 90
        if not (naik or milestone or sepi):
            return
        # Respons hook sebelumnya?
        if self.last_real_at > getattr(self, "_hook_chat_mark", -999):
            self._hook_no_resp = 0
        jeda = 300 if self._hook_no_resp < 2 else min(
            720, 300 * (self._hook_no_resp - 1))
        if milestone:
            jeda = min(jeda, 180)
        if t - getattr(self, "_hook_last_at", -999) < jeda:
            return
        if t - self.last_real_at < 45 and not milestone:
            return  # chat aktif: penonton sudah terlibat
        if t < self.banner_until or self.banner_queue:
            return  # layar sibuk/popup: tunda, jangan antre basi
        if getattr(self, "quiz_next_at", 9999) - t < 30:
            return  # kuis menang
        if BOT["enabled"] and self._bot_timer_at and \
                self._bot_timer_at - t < 60:
            return
        # Rotasi kategori komen->komen->subs->share->retensi.
        cats = ("komen", "komen", "subs", "share", "retensi")
        cat = cats[self._hook_cat_i % len(cats)]
        self._hook_cat_i += 1
        if cat == "subs":
            kata = ("subscribe" if yt and not tt else
                    "follow" if tt and not yt else "subscribe/follow")
            text = (f"Sudah {total} yang nonton! Yang belum {kata}, "
                    "yuk gabung" if total >= 10 else
                    f"Suka warungnya? {kata.capitalize()} biar tidak "
                    "ketinggalan live berikutnya")
        else:
            bag = [x for x in self._hook_bag if x[0] == cat]
            if not bag:
                bag = [(cat, x) for x in self._HOOK_TEKS[cat]]
                random.shuffle(bag)
                self._hook_bag.extend(bag)
            text = bag[0][1]
            self._hook_bag.remove(bag[0])
            if "kuis poin" in text and \
                    getattr(self, "quiz_next_at", 9999) - t > 90:
                text = "Jangan ke mana-mana, warung lagi jalan terus"
        if not self.set_banner("hook", text, t):
            return
        self.quiz_next_at = max(getattr(self, "quiz_next_at", 0), t + 60)
        if self.last_real_at <= getattr(self, "_hook_chat_mark", -999) \
                and self._hook_last_at > -900:
            self._hook_no_resp += 1
        self._hook_chat_mark = self.last_real_at
        self._hook_last_at = t
        self._hook_baseline = total
        print(f"hook penonton ({total} menonton, {cat}): {text}",
              flush=True)
        # TTS pelengkap langka: maks 1x/15 menit, hanya milestone/
        # sepi lama, antrean TTS kosong (tidak memicu overflow).
        if (milestone or t - self.last_real_at >= 180) and \
                t - getattr(self, "_hook_tts_at", -999) >= 900 and \
                tts_idle():
            self._hook_tts_at = t
            speak_text("Yang baru gabung, halo! Ketik menu "
                       "favoritmu di komentar ya.")

    def _bot_timer_tick(self, t):
        """Pengingat berkala bot (hanya saat bot aktif)."""
        if not BOT["enabled"] or not BOT["timer_mins"]:
            self._bot_timer_at = None
            return
        if self._bot_timer_at is None:
            self._bot_timer_at = t + BOT["timer_mins"] * 60
            return
        if t >= self._bot_timer_at and t >= self.banner_until:
            self._bot_timer_at = t + BOT["timer_mins"] * 60
            self._bot_say(BOT["timer_text"], t, force=True)

    def _interactive(self, name, text, key, t, identity=None):
        """Perintah/reaksi chat penonton. True bila ditangani (bukan
        pesanan biasa). Pelanggan milik penonton ikut beraksi."""
        m = _norm_chat(text).strip()
        cmd = m[1:].strip() if m.startswith("!") else m
        mine = next((c for c in self.customers if c.get("viewer_key") == key
                     or c["name"] == name), None)
        owner = is_owner(name, identity)
        if mine is not None and owner:
            mine["owner"] = True
        def banner(txt):
            self.set_banner("order", txt, t)  # interaktif langsung tampil
        # Perintah harga pemilik: "harga naik 1rb" / "harga turun 1rb"
        # di live chat langsung mengubah harga. Hanya pemilik terbukti
        # (badge OWNER / channel_id terkonfigurasi / TikTok unique_id,
        # lihat is_owner); nama tampil mirip handle tanpa badge dan
        # penonton biasa tidak bisa mengubah harga.
        price_cmd = parse_owner_price_cmd(text)
        if not price_cmd and is_owner(name, identity) and \
                owner_price_hint_needed(text):
            # Pemilik mengetik "harga 1rb" tanpa naik/turun: itu
            # tambahan atau harga jadi? Jangan ditebak; ajari
            # sintaksnya langsung di live.
            banner("Naik harga: ketik harga naik 1rb "
                   "(tambah 1rb, bukan jadi 1rb)")
            return True
        if price_cmd:
            delta, targets = price_cmd
            if not is_owner(name, identity):
                # Banner+log penolakan maks 1x/30 dtk: banjir penonton
                # mengetik perintah harga tidak menenggelamkan live.
                if t - getattr(self, "_price_reject_at", -999) >= 30:
                    self._price_reject_at = t
                    banner(f"{short_name(name)}, harga hanya bisa diubah pemilik warung ya")
                    print(f"perintah harga ditolak (bukan pemilik): "
                          f"{name} owner={bool((identity or {}).get('owner'))} "
                          f"channel_id={(identity or {}).get('channel_id') or '-'} "
                          f"handle_panel=@{HANDLE}: {text[:60]}", flush=True)
                return True
            labels = ([lab for _slug, lab, _p in MENU_ITEMS]
                      if targets == "semua" else targets)
            sebelum = dict(MENU_PRICES)
            ditahan = []
            for lab in labels:
                slug = MENU_LABEL_SLUG[lab]
                if slug in MENU_MIN_PRICES and sebelum[slug] + delta < MENU_MIN_PRICES[slug]:
                    ditahan.append((lab, MENU_MIN_PRICES[slug]))
                MENU_PRICES[slug] = _clamp_price(MENU_PRICES[slug] + delta,
                                                 MENU_PRICES[slug], slug)
            MENU_PRICE_LOCKS.update(MENU_LABEL_SLUG[lab] for lab in labels)  # manual pemilik mengunci, algoritma tidak menimpa
            apply_menu_prices({})  # segarkan BAKSO_PRICE dari menu utama
            if MENU_PRICES == sebelum:
                banner(" • ".join(
                           f"Harga {lab} ditahan di {fmt_rb(minimum)}, batas minimum resmi"
                           for lab, minimum in ditahan)
                       if ditahan else
                       "Harga sudah di batas " +
                       ("maksimum" if delta > 0 else "minimum"))
                return True
            self._static_img = None; self.bg = None
            for c in self.customers:
                if c.get("menu"): c["menu"] = menu_by_label(c["menu"][0])
                if c.get("orders"):
                    c["orders"] = [(menu_by_label(m[0]), q)
                                   for m, q in c["orders"]]
            self._save_state(t, force=True)
            sync_prices_to_panel()
            arah = "naik" if delta > 0 else "turun"
            # Banner menunjukkan tambahan DAN lama->baru, supaya
            # jelas "naik 1rb" itu ditambah, bukan harga jadi 1rb.
            if targets == "semua":
                banner(f"Harga semua menu {arah} {fmt_rb(abs(delta))} • "
                       f"Bakso {fmt_rb(sebelum['bakso-biasa'])}"
                       f"→{fmt_rb(BAKSO_PRICE)}" +
                       "".join(
                           f" • Harga {lab} ditahan di {fmt_rb(minimum)}, batas minimum resmi"
                           for lab, minimum in ditahan))
                speak_text(f"Harga semua menu {arah} "
                           f"{abs(delta) // 1000} ribu rupiah")
            else:
                banner(" • ".join(
                    f"Harga {lab} {arah} {fmt_rb(abs(delta))}: "
                    f"{fmt_rb(sebelum[MENU_LABEL_SLUG[lab]])}"
                    f"→{fmt_rb(menu_price(lab))}"
                    for lab in labels) +
                    "".join(
                        f" • Harga {lab} ditahan di {fmt_rb(minimum)}, batas minimum resmi"
                        for lab, minimum in ditahan))
                speak_text(" dan ".join(
                    f"Harga {lab} {arah} {abs(delta) // 1000} ribu, "
                    f"jadi {menu_price(lab) // 1000} ribu rupiah"
                    for lab in labels))
            print(f"harga diubah pemilik dari chat: {arah} "
                  f"Rp{abs(delta)} -> {targets}", flush=True)
            return True
        if cmd in ("menu", "daftar menu", "menu apa", "ada menu apa"):
            labels = []
            if self.event:
                labels.append(self.event["menu"][0])
            labels += list(DYNAMIC_MENUS)[:2]
            labels += ["Bakso Biasa", "Bakso Urat", "Mie Ayam",
                       "Mie Ayam Bakso", "Bakso Tusuk", "Es Teh"]
            banner("Menu: " + " • ".join(
                f"{lab} {fmt_rb(menu_by_label(lab)[1])}" for lab in labels))
            return True
        if cmd in ("harga", "harga bakso"):
            banner(" • ".join(f"{lab} {fmt_rb(menu_price(lab))}" for lab in ("Bakso Biasa", "Mie Ayam", "Es Teh")))
            return True
        if cmd in ("level", "warung"):
            banner(f"Warung Lv{self.level} {property_name(getattr(self, 'property_stage', 0))} • {self._upgrade_status_live(t)}")
            return True
        if cmd in ("stok", "stock", "bahan"):
            st = getattr(self, "stock", STOCK_CAP)
            banner("Stok: " + " • ".join(
                f"{STOCK_LABEL[k]} {st.get(k, 0)}" for k in STOCK_CAP))
            return True
        if cmd in ("ruko", "properti", "warungku"):
            banner(f"{property_name(getattr(self, 'property_stage', 0))} • "
                   f"{self._upgrade_status_live(t)}")
            return True
        if cmd in ("antre", "antrian", "queue"):
            tunggu = len(getattr(self, "pending_orders", []))
            banner(f"Antrean sekarang {len(self.queue)} orang" +
                   (f" + {tunggu} daftar tunggu" if tunggu else "") +
                   (" • pembantu aktif!" if self.helper_active else ""))
            return True
        if cmd.startswith("vote"):
            menu = find_menu(cmd[4:])
            if menu:
                self.votes[key or name] = menu[0]
                tally = {}
                for v in self.votes.values():
                    tally[v] = tally.get(v, 0) + 1
                top = sorted(tally.items(), key=lambda kv: -kv[1])[:3]
                banner("Vote menu: " + " • ".join(f"{k} {v}" for k, v in top))
                self._points(key, "comment", 1)
                return True
            banner("Vote: ketik vote bakso / vote mie / vote es teh")
            return True
        if cmd in ("traktir", "traktir dong"):
            status, pos = self._spawn_or_pending(
                f"Traktiran {short_name(name)}", t,
                menu=("Bakso Biasa", BAKSO_PRICE, "bakso"),
                orders=[(("Bakso Biasa", BAKSO_PRICE, "bakso"), 1)],
                npc=True)
            if status in ("tampil", "tunggu"):
                self.money += BAKSO_PRICE
                self._points(key, "superchat", 5)
                banner(f"{short_name(name)} traktir bakso! Terima kasih!" +
                       (f" (daftar tunggu #{pos})" if status == "tunggu" else ""))
                speak_text(f"Terima kasih {short_name(name)} sudah traktir bakso")
            else:
                banner("Warung lagi penuh banget, traktirnya menyusul ya")
            return True
        # "aku mau bekerja angkat piring": interaksi pembantu,
        # bukan pesanan. Penonton bantu -> pembantu langsung
        # membereskan meja kotor tertua (abaikan jeda antrean),
        # poin sesi +2. Meja bersih/pembantu sibuk tetap dibalas.
        if re.search(r"\b(?:kerja|bekerja|bantu|angkat|bereskan|"
                     r"bersihkan|cuci)\b[^.]{0,30}\b(?:piring|meja)\b",
                     cmd):
            self._points(key, "comment", 2)
            self._sesi_add(key, name, 2)
            dirty = getattr(self, "dirty_dishes", [])
            if dirty and not getattr(self, "helper_task", None):
                dd = sorted(dirty, key=lambda d: d.get("left_at", 0))[0]
                tx, ty, ts = TABLES[dd["table"]]
                side = -1 if dd.get("seat", 0) % 2 == 0 else 1
                target = (tx + side * 52 * ts, ty + 66 * ts)
                dist = math.hypot(target[0] - 462, target[1] - 756)
                self.helper_task = {
                    "kind": "clear", "phase": "clear_to_table",
                    "start": t, "from": (462, 756), "to": target,
                    "dur": max(1.2, dist / 105), "dirty": dd,
                    "items": list(dd.get("items") or [])}
                self.helper_active = True
                banner(f"{short_name(name)} bantu angkat piring! "
                       "Pembantu membereskan meja")
            elif dirty:
                banner(f"{short_name(name)} siap bantu angkat piring, "
                       "pembantu sedang bekerja")
            else:
                self.steam_until = max(self.steam_until, t + 3)
                banner(f"{short_name(name)} mau bantu angkat piring, "
                       "meja sudah bersih. Terima kasih!")
            print(f"interaksi angkat piring: {short_name(name)} "
                  f"dirty={len(dirty)}", flush=True)
            return True
        # Kuis tebak harga aktif: jawaban angka ribu / rupiah penuh.
        if t < self.quiz_until and not self.quiz_done:
            nums = re.findall(r"\d+", m.replace(".", ""))
            if nums and int(nums[0]) in (BAKSO_PRICE, BAKSO_PRICE // 1000):
                self.quiz_done = True
                self._points(key, "superchat", 10)
                banner(f"Benar! {short_name(name)} dapat 10 poin kuis")
                speak_text(f"Selamat {short_name(name)}, jawaban kuisnya benar")
                return True
        # "Pesan lagi satu" = ulangi pesanan terakhir penonton ini.
        if re.search(r"\b(?:pesan|order|mau|tambah)?\s*lagi\b|\bulangi\b|\bsama\s+(?:kayak|seperti)\s+tadi\b|\byang\s+tadi\b|\brepeat\b", cmd):
            last = self.viewers.last_orders(key)
            if not last:
                banner(f"{short_name(name)}, belum ada pesanan terakhir. Ketik nama menunya dulu ya")
                return True
            mult = _order_qty(cmd)
            orders = [(menu_by_label(m[0]), min(99, q * mult)) for m, q in last]
            over = self._order_gate(key, name, orders, t)
            if over is None: return True
            if mine is not None and mine["state"] in ("to_queue", "queue"):
                mine["menu"] = orders[0][0]; mine["orders"] = orders
                if wants_takeaway(text):
                    mine["takeaway"] = True; mine["takeaway_reason"] = "diminta"
            else:
                self._spawn_or_pending(name, t, orders[0][0], orders=orders,
                                       viewer_key=key, owner=owner,
                                       takeaway=wants_takeaway(text))
            self.viewers.set_last_orders(key, orders)
            self._points(key, "order", 3)
            if over:
                self._mark_full(mine or next((c for c in self.customers if c.get("viewer_key") == key or c["name"] == name), None), t)
            total = sum(m[1] * q for m, q in orders)
            label = " + ".join(m[0] + (f" x{q}" if q > 1 else "") for m, q in orders)
            banner(f"Pesanan lagi {short_name(name)}: {label} {fmt_rb(total)}" + (" • kebanyakan, kekenyangan!" if over else ""))
            print(f"pesanan ulang chat: {short_name(name)} -> {label}", flush=True)
            return True
        # Menu yang diminta belum ada: otomatis ditambahkan sebagai
        # menu baru berharga wajar, tersimpan, lalu langsung dilayani.
        new_label = requested_new_menu(text)
        if new_label:
            menu = register_dynamic_menu(new_label)
            qty = _order_qty(text)
            orders = [(menu, qty)]
            over = self._order_gate(key, name, orders, t)
            if over is None: return True
            if mine is not None and mine["state"] in ("to_queue", "queue"):
                mine["menu"] = menu; mine["orders"] = orders
                if wants_takeaway(text):
                    mine["takeaway"] = True; mine["takeaway_reason"] = "diminta"
            else:
                self._spawn_or_pending(name, t, menu, orders=orders,
                                       viewer_key=key, owner=owner,
                                       takeaway=wants_takeaway(text))
            self._points(key, "order", 3)
            self.viewers.set_last_orders(key, orders)
            if over:
                self._mark_full(mine or next((c for c in self.customers if c.get("viewer_key") == key or c["name"] == name), None), t)
            self._save_state(t, force=True)
            total = menu[1] * qty
            banner(f"Menu baru: {menu[0]} {fmt_rb(menu[1])} • pesanan {short_name(name)}"
                   + (f" x{qty}" if qty > 1 else "") + f" {fmt_rb(total)}")
            speak_text(f"Menu baru {menu[0]} ditambahkan. Pesanan {short_name(name)} siap dibuat.")
            print(f"menu baru otomatis: {menu[0]} Rp{menu[1]} untuk {short_name(name)} x{qty}", flush=True)
            return True
        return False

    def handle(self, ev, t):
        name = ev["name"] or "Penonton"
        kind = ev["kind"]
        if kind == "bot_config":
            bot_apply_config(ev.get("bot") or {})
            self._bot_timer_at = None
            return
        if kind == "tts":
            set_tts_voice(str(ev.get("voice", "")))
            if ev.get("test"):
                speak_text("Halo, selamat datang di Warung Bakso. "
                           "Baksonya masih hangat, silakan pesan.")
            return
        if kind == "uji_ramai" or (
                name == "Panel"
                and str(ev.get("text", "")).strip().lower()
                in ("uji ramai on", "uji ramai off")
                and not (ev.get("identity") or {}).get("channel_id")
                and not (ev.get("identity") or {}).get("username")):
            # Jalur teks Panel juga dikenali handler lama sebelum
            # hot-reload, jadi tombol langsung bekerja sesudah update.
            on = ev.get("on")
            if on is None:
                on = str(ev.get("text", "")).strip().lower().endswith(" on")
            if on:
                self._uji_start(t)
            else:
                self._uji_stop(t)
            return
        if kind in ("price", "prices"):
            sebelum = dict(MENU_PRICES)
            if kind == "prices":
                MENU_PRICE_LOCKS.update(k for k in (ev.get("prices") or {}) if k in MENU_PRICES)
                apply_menu_prices(ev.get("prices") or {})
            else:
                apply_menu_prices({"bakso-biasa": ev.get("price", BAKSO_PRICE)})
            if MENU_PRICES != sebelum:
                # Papan/menu ada di layer cache: buang supaya harga baru
                # langsung tampil; pesanan berikutnya memakai harga baru.
                self._static_img = None; self.bg = None
                for c in self.customers:
                    if c.get("menu"): c["menu"] = menu_by_label(c["menu"][0])
                self._save_state(t, force=True)
                self.set_banner("order", f"Harga menu diperbarui • Bakso {fmt_rb(BAKSO_PRICE)}", t)
                print("harga menu diubah dari panel", flush=True)
            return
        key, rec, greeting = self.viewers.touch(
            name, ev.get("identity"),
            greet=kind not in ("saweria", "gift"))
        if kind in ("comment", "order", "like", "subscribe", "share",
                    "follow", "superchat", "gift", "saweria", "join",
                    "member"):
            # Penonton asli aktif (v1.0.85 NPC adaptif): dihitung
            # per orang selama 2 menit sejak aktivitas terakhir.
            if not hasattr(self, "_real_active"):
                self._real_active = {}
            self._real_active[key or name] = t
            if kind in ("comment", "order"):
                self._catat_komentar_aktif(key, name,
                                            ev.get("identity"), t)
        regular = greeting == "regular" or rec["visits"] >= 5 or rec["orders"] >= 5
        if greeting and kind not in ("saweria", "gift"):
            # Tiap penonton masuk/komentar pertama: klunting + TTS
            # "Selamat datang {maks 2 kata}" lewat antrean terbatas.
            # Join TikTok banjir: suara sapaan maks 1x/8 dtk, banner
            # nama tetap tampil untuk tiap pendatang baru sesi ini.
            if kind != "join" or \
                    t - getattr(self, "_join_speak_at", -999) >= 8:
                if kind == "join":
                    self._join_speak_at = t
                hasil_sapa = speak_welcome(name, greeting)
                if hasil_sapa is False:
                    self.viewers.ungreet(key)
                    print(f"TTS nama gagal antre, sapaan tidak hangus: "
                          f"{short_name(name)}", flush=True)
            elif kind == "join":
                self.viewers.ungreet(key)
        elif kind not in ("saweria", "gift") and audio and t - self._last_audio >= 0.4:
            self._last_audio = t
            audio.trigger(kind if kind != "comment" else "comment")
        greet_text = {"new": f"Selamat datang {short_name(name)}!",
                      "returning": f"Balik lagi {name}! Kunjungan ke-{rec['visits']}",
                      "regular": f"Langganan setia {name}! Kunjungan ke-{rec['visits']}"}
        if kind in ("comment", "order") and BOT["enabled"]:
            if self._bot_spam_check(name, ev["text"], key, t,
                                    ev.get("identity")):
                return
            if self._bot_command(name, ev["text"], key, t, rec):
                return
            if BOT["welcome"] and greeting:
                self._bot_say(BOT["welcome_text"].replace(
                    "{nama}", short_name(name)), t, key=key or name)
        if kind == "join":
            # Pendatang TikTok disebut namanya sekali per sesi.
            # YouTube tidak mengirim nama penonton pasif; di sana
            # sapaan terjadi saat komentar pertama (greeting di atas).
            if not greeting:
                return
            self._points(key, "comment", 1)
            if len(self.queue) < 3 and len(self.customers) < 8 and \
                    not any(c.get("viewer_key") == key
                            for c in self.customers):
                self._spawn(name, t, None, viewer_key=key,
                            regular=regular)
            self.set_banner("welcome",
                            f"Selamat datang {short_name(name)}! "
                            "Ketik menu favoritmu ya", t)
            print(f"pendatang TikTok disapa: {short_name(name)}",
                  flush=True)
            return
        if kind == "member":
            self._points(key, "subscribe", 5)
            self.set_banner("welcome",
                            f"MEMBER BARU: {short_name(name)}! "
                            "Terima kasih!", t)
            return
        if kind in ("comment", "order"):
            self.last_real_at = t
            owner = is_owner(name, ev.get("identity"))
            if _is_bot_or_example(name, ev["text"]):
                print(f"bot/contoh bukan order: {short_name(name)}: {str(ev['text'])[:60]}", flush=True)
                return
            orders = parse_orders(ev["text"])
            if not orders and not any(c.get("viewer_key") == key or c["name"] == name
                                      for c in self.customers):
                # Komentar tanpa pesanan hanya jadi pelanggan bila
                # warung tidak ramai: saat banjir, tempat antre
                # disimpan untuk yang benar-benar memesan (audit
                # ramai: komentar merebut antrean, order hilang).
                if len(self.queue) < 3 and len(self.customers) < 8 \
                        and not getattr(self, "pending_orders", []):
                    self._spawn(name, t, None, viewer_key=key,
                                regular=regular, owner=owner)
            if self._interactive(name, ev["text"], key, t,
                                 ev.get("identity")):
                return
            menu = orders[0][0] if orders else None
            over = self._order_gate(key, name, orders, t) if orders else False
            if orders and over is None: return
            if orders: self.viewers.set_last_orders(key, orders)
            if orders:
                for c in self.customers:
                    if (c.get("viewer_key") == key or c["name"] == name) \
                            and c["state"] in ("to_queue", "queue"):
                        c["menu"] = menu; c["orders"] = orders
                        if owner: c["owner"] = True
                        if wants_takeaway(ev["text"]):
                            c["takeaway"] = True
                            c["takeaway_reason"] = "diminta"
            # v1.0.179 reaksi cepat tiap komentar valid: kuah
            # ngebul 3 detik + banner nama + suara (audio trigger
            # di atas) + pelanggan datang; pesanan menimpa banner
            # seketika lewat set_banner order.
            self.steam_until = max(self.steam_until, t + 3)
            self._points(key, kind, 3 if menu else 1)
            self._sesi_add(key, name, 3 if menu else 1)
            if orders:
                self._ev_order(key, name, orders, t)
            # Pelanggan antre dulu; uang + catatan pesanan di database
            # muncul saat gilirannya pesan. Antrean tampil penuh ->
            # daftar tunggu FIFO, bukan hilang diam-diam.
            spawn_status, spawn_pos = ("sudah", 0)
            if orders:
                spawn_status, spawn_pos = self._spawn_or_pending(
                    name, t, menu, orders=orders, viewer_key=key,
                    regular=regular, owner=owner,
                    takeaway=wants_takeaway(ev["text"]))
            if over:
                self._mark_full(next((c for c in self.customers if c.get("viewer_key") == key or c["name"] == name), None), t)
            if orders:
                total = sum(m[1] * q for m, q in orders)
                label = " + ".join(m[0] + (f" x{q}" if q > 1 else "")
                                    for m, q in orders)
                self.set_banner("order",
                                f"Pesanan {short_name(name)}: {label} "
                                f"{fmt_rb(total)}"
                                + (" • dibungkus" if wants_takeaway(ev["text"]) else "")
                                + (f" • daftar tunggu #{spawn_pos}"
                                   if spawn_status == "tunggu" else "")
                                + (" • warung penuh banget, coba lagi sebentar"
                                   if spawn_status == "penuh" else "")
                                + (" • kebanyakan, kekenyangan!" if over else ""), t)
                print(f"pesanan chat: {short_name(name)} -> {label}", flush=True)
            else:
                self.set_banner("welcome" if greeting else "comment",
                                greet_text[greeting] if greeting
                                else f"{name}: {ev['text']}", t)
            # v1.0.104: chat dibacakan/direspons suara maks ~3 dtk
            # HANYA saat antrean TTS kosong + cooldown 8 dtk, supaya
            # tidak ada antrean suara basi saat ramai. Banner di atas
            # selalu respons visual seketika; sapaan pertama sudah
            # dibacakan lewat greeting, tidak dobel.
            if not greeting and \
                    t - getattr(self, "_ack_tts_at", -999) >= 8:
                teks = " ".join(str(ev["text"]).split())[:60]
                if teks and "http" not in teks.lower():
                    self._ack_tts_at = t
                    if orders:
                        speak_text(f"Pesanan {short_name(name)}: "
                                   f"{label} siap dibuat.", kind="pesanan")
                    else:
                        speak_text(f"{short_name(name)}: {teks}",
                                   kind="pesanan")
        elif kind == "like":
            self._points(key, kind, 1); self.likes += 1
            self.steam_until = t + 5; self.hearts_until = t + 4
            # Popup like hanya sekali per orang selamanya; unlike
            # lalu like lagi tidak ditampilkan lagi.
            if self.viewers.claim_popup("like", key, name):
                self.set_banner("like", f"LIKE DARI {short_name(name)}!", t)
        elif kind == "subscribe":
            self._points(key, kind, 5); self.subs += 1; self.lamp_until = t + 9
            # Popup hanya sekali per orang selamanya; unsubscribe
            # lalu subscribe lagi tidak ditampilkan lagi.
            if self.viewers.claim_popup("subscribe", key, name):
                self.set_banner("subscribe",
                                f"SUBSCRIBER BARU: {short_name(name)}!", t)
        elif kind == "share":
            self._points(key, kind, 3); self.shares += 1; self.share_until = t + 5
            self.set_banner("share", greet_text[greeting] if greeting
                            else f"{name} SHARE! Terima kasih!", t)
        elif kind == "unlike":
            self._points(key, kind, -1)
            self.steam_until = self.hearts_until = 0
            self.dim_until = t + 4
            self._sad_leave(name, key, t)
            self.set_banner("comment", f"{name} UNLIKE... lampu redup", t)
        elif kind == "unsubscribe":
            self._points(key, kind, -5)
            self.lamp_until = 0
            self.dim_until = t + 8
            self._sad_leave(name, key, t)
            self.set_banner("comment", f"{name} UNSUBSCRIBE... lampu padam", t)
        elif kind == "superchat":
            self._points(key, kind, 10); self.money += 20000
            self.rain_until = t + 6; self.lamp_until = max(self.lamp_until, t + 6)
            self.set_banner("superchat", f"SUPER CHAT {name}! Hujan bakso!", t)
        elif kind == "gift":
            # Gift TikTok: hujan bakso + uang, banner nama/gift, TTS
            # terima kasih, pengirim jadi pelanggan. Diamond tidak
            # dikonversi jadi rupiah karangan; poin mengikuti diamond.
            gname = str(ev.get("gift_name") or ev.get("text") or "Gift")[:24]
            count = max(1, int(ev.get("gift_count", 1) or 1))
            diamonds = max(0, int(ev.get("diamonds", 0) or 0))
            total_d = diamonds * count
            pts = 10 + min(90, total_d // 10)
            self._points(key, "gift", pts)
            dur = min(15, 6 + total_d // 100)
            self.rain_until = t + dur; self.money_until = t + dur
            self.lamp_until = max(self.lamp_until, t + dur)
            self._spawn_or_pending(name, t, viewer_key=key,
                                   regular=regular)
            speak_text(f"Terima kasih {short_name(name)} sudah kirim "
                       f"{gname} {count} kali!")
            self.set_banner("gift",
                            f"GIFT {short_name(name)}: {gname} x{count} "
                            f"Hujan bakso!", t)
            print(f"gift TikTok tercatat: {short_name(name)} "
                  f"{gname} x{count} ({total_d} diamond)", flush=True)
        elif kind == "saweria":
            amount = max(0, int(ev.get("amount", 0) or 0))
            msg = (ev.get("text") or "").strip()
            baru = self.viewers.record_donation(
                key, ev.get("donation_id", ""), amount, msg)
            if not baru:
                return  # webhook retry: sudah tercatat, jangan dobel
            pts = 10 + min(90, amount // 10000)
            self._points(key, "superchat", pts)
            self.money += amount
            dur = min(15, 6 + amount // 20000)
            self.rain_until = t + dur; self.money_until = t + dur
            self.lamp_until = max(self.lamp_until, t + dur)
            self._spawn_or_pending(name, t, viewer_key=key,
                                   regular=regular)
            speak_donation(name, amount)
            nominal = f"Rp{amount:,}".replace(",", ".")
            banner = f"SAWERIA {short_name(name)} {nominal}"
            if msg:
                ruang = max(0, 44 - len(banner) - 2)
                banner += ": " + (msg if len(msg) <= ruang
                                   else msg[:max(0, ruang - 1)].rstrip() + "…")
            self.set_banner("saweria", banner, t)
            print(f"donasi Saweria tercatat: {short_name(name)} {nominal}",
                  flush=True)

    def handle_aggregate(self, kind, agg, t):
        """Satu efek besar untuk like/share/subscribe massal."""
        n = agg["count"]
        # Satu transaksi untuk semua penonton agregat ini.
        self.viewers.aggregate_points(kind, list(agg["points"].values()))
        self._lb_dirty = True
        who = agg["names"][0] if agg["names"] else "Penonton"
        big = min(15, 5 + n // 10)
        if kind in ("unlike", "unsubscribe"):
            self.steam_until = self.hearts_until = 0
            if kind == "unsubscribe":
                self.lamp_until = 0
            self.dim_until = t + big
            for entry in agg["points"].values():
                self._sad_leave(entry["name"],
                                _identity_key(entry["name"], entry["identity"]), t)
            text = (f"{n} UNLIKE... lampu redup" if kind == "unlike"
                    else f"{n} UNSUBSCRIBE... lampu padam")
        elif kind in POPUP_KINDS:
            if kind == "like":
                self.likes += n
                self.steam_until = t + big; self.hearts_until = t + big
            else:
                self.subs += n; self.lamp_until = t + max(9, big)
            # Popup hanya sekali per orang selamanya: dari gabungan
            # massal hanya yang belum pernah popup yang ditampilkan;
            # unlike/unsubscribe lalu like/subscribe lagi tidak
            # tampil lagi. Bila semua sudah pernah, tanpa popup.
            first = self.viewers.claim_popups(
                kind, list(agg["points"].values()))
            label = {"like": "LIKE", "subscribe": "SUBSCRIBER",
                     "follow": "FOLLOWER"}[kind]
            anon = int(agg.get("anon") or 0)
            if not first and anon:
                # v1.0.135: tombol like/subscribe asli terdeteksi
                # dari jumlah resmi, tapi YouTube tidak memberi
                # tahu siapa orangnya -- popup generik + total,
                # bukan nama karangan.
                total = agg.get("total")
                satuan = "like" if kind == "like" else "subscriber"
                text = ((f"{anon} {label} BARU sekaligus!"
                         if anon > 1 else f"{label} BARU!")
                        + (f" Total {total} {satuan}"
                           if total is not None else ""))
            elif not first:
                text = None
            elif len(first) > 1:
                text = f"{len(first)} {label} BARU sekaligus!"
            elif kind == "like":
                text = f"LIKE DARI {short_name(first[0])}!"
            else:
                text = f"{label} BARU: {short_name(first[0])}!"
        else:
            self.shares += n; self.share_until = t + big
            text = f"{n} SHARE sekaligus! Terima kasih semua!" if n > 1 else f"{who} SHARE! Terima kasih!"
        if text is None:
            return  # semua sudah pernah popup: tanpa popup/jingle
        if audio and t - self._last_audio >= 0.4:
            self._last_audio = t; audio.trigger(kind)
        self.set_banner(kind, text, t)

    # Banner penting yang boleh antre ulang sesudah terpotong popup/
    # prioritas. Banner ringan (comment/welcome/event/hook) yang
    # terpotong DIBUANG: CTA/komentar basi yang muncul lagi belasan
    # detik kemudian terasa spam dan menunda respons chat baru.
    _BANNER_PENTING = ("level", "superchat", "saweria", "gift", "order")
    _BANNER_RINGAN = ("comment", "welcome", "event", "hook")

    @staticmethod
    def _banner_dur(kind, text=""):
        # Popup subscriber/follower: total tepat 3,0 detik termasuk
        # animasi muncul+menghilang. Hook 4,0 (pertanyaan perlu
        # dibaca), prioritas 3,2, biasa 2,2.
        if kind in POPUP_KINDS:
            return SUB_POPUP_TOTAL
        if kind == "hook":
            return 4.0
        base = 3.2 if kind in Scene._BANNER_PENTING else 2.2
        # v1.0.98: teks pesanan yang lebih lebar dari jendela
        # banner (500px) digulir marquee, bukan dipotong; beri
        # waktu cukup untuk membaca sampai ujung (maks 9 detik
        # supaya antrean banner tidak tertahan terlalu lama).
        tw = banner_text_w(text) if text else 0
        if tw > 500:
            base = max(base, min(9.0, 1.0 + (tw - 500 + 70) / 110))
        return base

    def set_banner(self, kind, text, t):
        # Popup baru (like/subscriber/follower) LANGSUNG menimpa
        # popup sebelumnya (minta Kas): popup lama dibuang, tidak
        # antre dan tidak diputar ulang; timer 3,0 detik mulai lagi
        # untuk nama terbaru. Popup yang sempat antre juga dibuang.
        if kind in POPUP_KINDS:
            self.banner_queue = [b for b in self.banner_queue
                                 if b[0] not in POPUP_KINDS]
            if t < self.banner_until and self.banner and \
                    self.banner_kind in self._BANNER_PENTING:
                self.banner_queue.insert(0, (self.banner_kind, self.banner))
                del self.banner_queue[8:]
            self.banner_kind, self.banner = kind, text
            self.banner_at = t
            self.banner_until = t + SUB_POPUP_TOTAL
            return True
        if t < self.banner_until and self.banner:
            if kind == "hook":
                return False  # hook tidak pernah antre basi
            if kind in self._BANNER_PENTING:
                # Donasi/pesanan langsung tampil; banner penting lama
                # antre sesudahnya, banner ringan lama dibuang.
                if self.banner_kind in self._BANNER_PENTING:
                    self.banner_queue.insert(
                        0, (self.banner_kind, self.banner))
                    del self.banner_queue[8:]
                self.banner_kind, self.banner = kind, text
                self.banner_at = t
                self.banner_until = t + self._banner_dur(kind, text)
                return True
            # v1.0.104 respons chat <=3 dtk: komentar/sapaan terbaru
            # menimpa banner ringan yang sudah tampil >=0,8 dtk,
            # tidak antre di belakangnya. Popup/prioritas tidak
            # ditimpa; komentar antre maks 2 (terlama dibuang).
            if kind in ("comment", "welcome") and \
                    self.banner_kind in self._BANNER_RINGAN and \
                    t - self.banner_at >= 0.8:
                self.banner_kind, self.banner = kind, text
                self.banner_at = t
                self.banner_until = t + self._banner_dur(kind, text)
                return True
            if any(b[1] == text for b in self.banner_queue):
                return False
            ringan = [b for b in self.banner_queue
                      if b[0] in self._BANNER_RINGAN]
            while len(ringan) >= 2:
                self.banner_queue.remove(ringan.pop(0))
            if len(self.banner_queue) < 8:
                self.banner_queue.append((kind, text))
                return True
            return False
        self.banner_kind, self.banner = kind, text
        self.banner_at = t
        self.banner_until = t + self._banner_dur(kind, text)
        return True

    def _rotate_banner(self, t):
        if t >= self.banner_until and self.banner_queue:
            kind, text = self.banner_queue.pop(0)
            self.banner_kind, self.banner = kind, text
            self.banner_at = t
            self.banner_until = t + self._banner_dur(kind, text)

    # ---------- komponen ----------
    def _sign_board(self, img, d):
        glow, _, _ = sprites()
        paste_center(img, glow, W // 2, 214, 2.3, .55)
        # papan nama
        d.rounded_rectangle([76, 148, W - 96, 282], 26, fill=(94, 34, 28),
                            outline=(255, 196, 92), width=5)
        d.rounded_rectangle([88, 160, W - 108, 270], 20, outline=(255, 150, 90, 160), width=2)
        d.text((W // 2 - 10, 204), "WARUNG BAKSO", font=F_TITLE, fill=(255, 222, 130),
               anchor="mm", stroke_width=3, stroke_fill=(90, 30, 8))
        sub = self.event["subtitle"] if self.event else "Komentar = pelanggan datang!"
        # v1.0.98: subtitle panjang (Tahun Baru 568px) meluber
        # keluar papan 76..624; turunkan font sampai muat 500px.
        d.text((W // 2 - 10, 250), sub, font=fit_font(d, sub, 24, 500),
               fill=(255, 238, 214), anchor="mm")

    def _refresh_leaderboard(self, t):
        """Refresh leaderboard ter-throttle yang sudah ada
        (perubahan event via _lb_dirty, berkala maks 5 dtk --
        bukan query per frame). v1.0.107: query yang sama
        diperlebar top(10) sekali; papan live tetap top3,
        sisanya diterbitkan ke CHAT_STATUS["top_fans"] untuk
        daftar Penggemar Teratas versi panel (poin SQLite,
        bukan XP resmi YouTube)."""
        if not (self._lb_dirty or t - self._lb_at >= 5):
            return
        top10 = self.viewers.top(10)
        self._lb_top = [(nm, pts) for nm, pts, _u in top10[:3]]
        self._lb_dirty = False; self._lb_at = t
        with _chat_status_lock:
            CHAT_STATUS["top_fans"] = [
                {"name": nm, "username": uname, "points": pts}
                for nm, pts, uname in top10]
            CHAT_STATUS["top_fans_at"] = int(time.time())

    def sign(self, img, d, t):
        # bohlam keliling papan berkedip bergantian
        for i, (x, y) in enumerate(SIGN_BULBS):
            on = (int(t * 1.6) + i) % 2 == 0
            d.ellipse([x - 7, y - 7, x + 7, y + 7],
                      fill=(255, 224, 140) if on else (170, 110, 70))
        # Pil skor + leaderboard di-cache jadi sprite: hanya dirender
        # ulang bila angkanya benar-benar berubah.
        self._refresh_leaderboard(t)
        antre_total = self._waiting_count()
        key = ("sign", self.served, antre_total, self.level,
               fmt_uang(self.money), tuple(self._lb_top),
               int(t // 20) % 2, tuple(self._sesi_top())
               if hasattr(self, "_sesi") else ())
        spr = _SPRITE_CACHE.get(key)
        if spr is None:
            with _ssaa():
                spr = Image.new("RGBA", (int(640 * S), int(218 * S)), (0, 0, 0, 0))
                sd = make_draw(spr, ox=40, oy=292)
                # Tiga pil diukur lebar aslinya lalu disusun sebaris
                # 44..676 dengan celah >=8px; angka membesar (Terlayani
                # ratusan, uang jt/M, antre belasan) -> font turun
                # satu tingkat, pil tidak pernah saling menimpa.
                labels = [(f"Terlayani {self.served}", (46, 160, 90)),
                          (f"Lv{self.level}  {fmt_uang(self.money)}",
                           (255, 210, 70)),
                          (f"Antre {antre_total}", (210, 120, 40))]
                font = F_SMALL
                widths = [33 + text_w(sd, tx, font) + 14 for tx, _ in labels]
                if sum(widths) + 16 > 632:
                    font = F_MENU
                    widths = [33 + text_w(sd, tx, font) + 14
                              for tx, _ in labels]
                xs = [44, 360 - widths[1] / 2, 676 - widths[2]]
                xs[1] = max(xs[0] + widths[0] + 8,
                            min(xs[1], xs[2] - widths[1] - 8))
                for (tx, col), x in zip(labels, xs):
                    self.pill(sd, x, 300, tx, col, font)
                self.leaderboard_draw(sd, t)
            spr = _down(spr)
            _SPRITE_CACHE.put(key, spr, _img_bytes(spr))
        img.paste(spr, (int(40 * S), int(292 * S)), spr)

    def leaderboard_draw(self, d, t=0):
        # Papan live tetap top3 apa adanya (v1.0.107 hanya
        # labelnya jadi Penggemar Teratas, bukan top5).
        self._refresh_leaderboard(t)
        # v1.0.181 papan yang sama bergilir 20 dtk: Penggemar
        # Teratas (poin total) / Peringkat Sesi (poin live ini,
        # reset tiap sesi). Tanpa papan baru.
        sesi = self._sesi_top() if hasattr(self, "_sesi") else []
        pakai_sesi = bool(sesi) and int(t // 20) % 2 == 1
        top = sesi if pakai_sesi else self._lb_top
        if not top: return
        # Zona kiri bawah pill, kompak: tidak menimpa pill/spanduk.
        d.rounded_rectangle([40, 350, 258, 350 + 30 + 24 * len(top)], 14,
                            fill=(14, 16, 34, 200), outline=(255, 210, 70), width=2)
        judul_papan = "Peringkat Sesi" if pakai_sesi else "Penggemar Teratas"
        d.text((54, 365), judul_papan,
               font=fit_font(d, judul_papan, 18, 190),
               fill=(255, 220, 130), anchor="lm")
        medals = [(255, 210, 70), (210, 215, 225), (220, 150, 90)]
        for i, (nm, pts) in enumerate(top):
            y = 392 + i * 24
            d.ellipse([54, y - 9, 72, y + 9], fill=medals[i])
            d.text((63, y), str(i + 1), font=F_MENU, fill=(40, 30, 10), anchor="mm")
            pts_txt = f"{pts}pt" if pts < 10000 else f"{pts / 1000:.0f}rbpt"
            # Nama dipotong menurut LEBAR teks terukur (bukan jumlah
            # karakter): "Penonton" + "135pt" dulu bertabrakan.
            avail = 246 - text_w(d, pts_txt, F_MENU) - 8 - 80
            name = nm
            if text_w(d, name, F_MENU) > avail:
                while name and text_w(d, name + "\u2026", F_MENU) > avail:
                    name = name[:-1]
                name += "\u2026"
            d.text((80, y), name, font=F_MENU, fill=(255, 255, 255), anchor="lm")
            d.text((246, y), pts_txt, font=F_MENU, fill=(255, 230, 170), anchor="rm")
    def pill(self, d, x, y, txt, color, font=None):
        font = font or F_SMALL
        tw = text_w(d, txt, font)
        d.rounded_rectangle([x, y, x + 33 + tw + 14, y + 42], 21,
                            fill=(16, 18, 34, 205), outline=color, width=3)
        d.ellipse([x + 11, y + 14, x + 25, y + 28], fill=color)
        d.text((x + 33, y + 21), txt, font=font, fill=(255, 255, 255),
               anchor="lm")
        return 33 + tw + 14

    def _property_facade(self, d):
        """Fasad mengikuti progresi: gerobak (tanpa fasad) ->
        premium (lis emas) -> sewa ruko (dinding + rolling door) ->
        ruko sendiri (bata + pilar + papan permanen). Digambar di
        latar statis, di belakang gerobak/penjual/pembantu/menu."""
        stage = getattr(self, "property_stage", 0)
        if stage < 2:
            return
        own = stage >= 3
        palettes = [(196, 120, 92), (188, 112, 104), (176, 128, 96),
                    (164, 148, 104), (146, 164, 150), (132, 166, 176),
                    (126, 150, 196), (154, 132, 198), (184, 126, 176),
                    (112, 176, 132), (104, 156, 196), (132, 132, 204),
                    (214, 176, 104)]
        wall = palettes[min(max(stage - 3, 0), len(palettes) - 1)] if own else (172, 176, 188)
        if stage >= 16:  # prestise: tema warna berputar tiap level
            wall = palettes[(stage - 3) % len(palettes)]
        d.rectangle([30, 372, W - 30, 930], fill=wall)
        if own:  # bata
            for y in range(386, 930, 34):
                d.line([(30, y), (W - 30, y)], fill=(168, 96, 72), width=3)
                off = 34 if (y // 34) % 2 else 0
                for x in range(30 + off, W - 30, 68):
                    d.line([(x, y), (x, y + 34)], fill=(168, 96, 72), width=3)
        else:  # dinding ruko sewa polos + garis panel
            for x in range(90, W - 30, 90):
                d.line([(x, 372), (x, 930)], fill=(150, 156, 170), width=3)
        # jendela lantai atas kiri/kanan (tidak menutup papan nama)
        for x in (58, W - 118):
            d.rounded_rectangle([x, 392, x + 60, 462], 8,
                                fill=(150, 205, 230), outline=(90, 70, 60),
                                width=5)
            d.line([(x + 30, 392), (x + 30, 462)], fill=(90, 70, 60), width=4)
            d.line([(x, 427), (x + 60, 427)], fill=(90, 70, 60), width=4)
        # pilar depan
        for x in (30, W - 58):
            d.rectangle([x, 372, x + 28, 930],
                        fill=(150, 84, 62) if own else (128, 134, 150))
            d.rectangle([x, 372, x + 28, 398],
                        fill=(255, 205, 90) if own else (190, 196, 210))
        if not own:  # rolling door setengah terbuka di sisi kiri
            for y in range(560, 730, 18):
                d.line([(58, y), (92, y)], fill=(120, 128, 144), width=5)
    def _building_assets(self, d, stage):
        """Asset bangunan prosedural kumulatif per level 14-25.
        Digambar di layer statis fasad/sisi/atap, sebelum etalase,
        menu, penjual, antrean, dan chat overlay; tidak memakai
        file gambar besar dan tidak menambah meja."""
        if stage < 4:
            return
        accent = [(255, 90, 170), (255, 176, 65), (110, 220, 140),
                  (110, 200, 255), (190, 130, 255), (255, 220, 90)][stage % 6]
        if stage >= 4:  # Ruko Neon: neon sisi + awning + LED menu
            for x in (38, W - 38):
                d.rounded_rectangle([x - 13, 500, x + 13, 690], 12,
                                    fill=(24, 18, 48), outline=accent, width=3)
                for y in range(526, 672, 36):
                    d.ellipse([x - 6, y - 6, x + 6, y + 6], fill=accent)
            for i, x in enumerate(range(72, W - 72, 48)):
                d.polygon([(x, 486), (x + 24, 486), (x + 18, 512), (x + 6, 512)],
                          fill=accent if i % 2 else (250, 240, 224))
            d.rounded_rectangle([196, 552, 524, 578], 8, fill=(12, 14, 30),
                                outline=accent, width=2)
            d.text((360, 565), "MENU LED • BAKSO HANGAT", font=F_MENU,
                   fill=accent, anchor="mm")
        if stage >= 5:  # Dapur Terbuka: exhaust + rak dapur kiri
            d.rectangle([44, 548, 86, 596], fill=(150, 160, 172),
                        outline=(90, 100, 112), width=3)
            for y in (562, 578):
                d.line([(50, y), (80, y)], fill=(90, 100, 112), width=3)
            d.polygon([(48, 548), (82, 548), (74, 522), (56, 522)],
                      fill=(120, 132, 146))
            for y in (626, 664, 702):
                d.line([(42, y), (90, y)], fill=(120, 82, 52), width=5)
                for x in (52, 70, 86):
                    d.ellipse([x - 8, y - 18, x + 8, y - 2],
                              fill=(220, 228, 236), outline=(150, 160, 172))
        if stage >= 6:  # Teras Keluarga: pergola + lampu + tanaman
            for x in (52, W - 52):
                d.line([(x, 452), (x, 560)], fill=(104, 72, 48), width=8)
                d.line([(x - 28, 452), (x + 28, 452)], fill=(104, 72, 48), width=7)
                for dx in (-18, 0, 18):
                    d.ellipse([x + dx - 13, 866, x + dx + 13, 892],
                              fill=(62, 150, 84))
                d.polygon([(x - 20, 892), (x + 20, 892), (x + 14, 924),
                           (x - 14, 924)], fill=(178, 92, 58))
            for x in range(92, W - 80, 64):
                y = 462 + 12 * math.sin(math.pi * x / W)
                d.line([(x, 452), (x, y)], fill=(60, 48, 40), width=2)
                d.ellipse([x - 8, y, x + 8, y + 16], fill=(255, 224, 140))
        if stage >= 7:  # Rumah Makan Mini: kaca + AC
            for x in (44, W - 92):
                d.rounded_rectangle([x, 596, x + 48, 716], 8,
                                    fill=(150, 205, 230, 150),
                                    outline=(240, 248, 255), width=3)
                d.line([(x + 8, 706), (x + 38, 608)], fill=(255, 255, 255, 90), width=5)
            d.rounded_rectangle([W - 104, 500, W - 44, 544], 7,
                                fill=(232, 238, 244), outline=(150, 160, 172), width=3)
            for y in (514, 528):
                d.line([(W - 94, y), (W - 54, y)], fill=(150, 160, 172), width=3)
            d.ellipse([W - 84, 522, W - 64, 542], outline=(120, 132, 146), width=3)
        if stage >= 8:  # Sentra Kuliner: kios minuman + etalase sisi
            d.rounded_rectangle([W - 54, 724, W - 14, 850], 8,
                                fill=(64, 150, 170), outline=(255, 220, 120), width=3)
            d.polygon([(W - 60, 724), (W - 8, 724), (W - 18, 696), (W - 50, 696)],
                      fill=(240, 90, 120))
            for y in (756, 792):
                for x in (W - 42, W - 26):
                    d.polygon([(x - 6, y - 16), (x + 6, y - 16),
                               (x + 4, y + 8), (x - 4, y + 8)],
                              fill=(245, 166, 66), outline=(255, 240, 210))
            d.rounded_rectangle([14, 724, 54, 850], 8, fill=(250, 240, 224),
                                outline=(190, 120, 70), width=3)
            for y in (756, 792, 824):
                d.line([(20, y), (48, y)], fill=(190, 120, 70), width=4)
                d.ellipse([26, y - 18, 44, y - 2], fill=(190, 130, 84))
        if stage >= 9:  # Dapur Produksi: cerobong + rak stok + cuci
            d.rectangle([W - 96, 330, W - 66, 430], fill=(150, 96, 76),
                        outline=(110, 68, 52), width=3)
            d.rectangle([W - 104, 318, W - 58, 338], fill=(110, 68, 52))
            for i in range(3):
                d.ellipse([W - 92 + i * 8, 292 - i * 18, W - 62 + i * 8, 318 - i * 18],
                          fill=(235, 240, 246, 120))
            for y in (862, 892):
                d.line([(18, y), (70, y)], fill=(120, 82, 52), width=5)
                for x in (28, 48, 64):
                    d.rectangle([x - 8, y - 22, x + 8, y - 2],
                                fill=(220, 190, 140), outline=(160, 120, 80))
            d.rounded_rectangle([W - 76, 862, W - 18, 910], 8,
                                fill=(170, 190, 205), outline=(110, 140, 165), width=3)
            d.arc([W - 62, 838, W - 32, 876], 180, 360, fill=(90, 120, 150), width=5)
        if stage >= 10:  # Rumah Makan Hozin: fasad + papan 3D + karpet
            d.rounded_rectangle([150, 338, 570, 386], 16, fill=(74, 34, 70),
                                outline=(255, 205, 90), width=4)
            d.text((360, 362), "RUMAH MAKAN HOZIN", font=F_SMALL,
                   fill=(255, 230, 170), anchor="mm")
            for x in (66, W - 66):
                d.rectangle([x - 10, 430, x + 10, 930], fill=(255, 205, 90))
            d.polygon([(300, 930), (420, 930), (468, 976), (252, 976)],
                      fill=(178, 36, 52))
            d.line([(360, 930), (360, 976)], fill=(255, 205, 90), width=4)
        if stage >= 11:  # Cabang Antar: motor + box + helm kanan bawah
            x, y = 632, 956
            d.ellipse([x - 42, y - 18, x - 8, y + 16], outline=(40, 40, 48), width=7)
            d.ellipse([x + 22, y - 18, x + 56, y + 16], outline=(40, 40, 48), width=7)
            d.line([(x - 25, y), (x + 8, y - 34), (x + 39, y)], fill=(214, 64, 52), width=10)
            d.rounded_rectangle([x - 58, y - 78, x - 8, y - 34], 8,
                                fill=(255, 176, 65), outline=(160, 90, 30), width=3)
            d.text((x - 33, y - 56), "ANTAR", font=F_MENU, fill=(90, 44, 20), anchor="mm")
            d.arc([x + 18, y - 66, x + 58, y - 28], 180, 360, fill=(64, 150, 170), width=9)
        if stage >= 12:  # Taman Bakso: payung + air mancur + bunga
            for x in (70, W - 70):
                d.polygon([(x - 48, 842), (x + 48, 842), (x, 790)],
                          fill=(110, 220, 140) if x < W // 2 else (255, 176, 65))
                d.line([(x, 842), (x, 914)], fill=(104, 72, 48), width=6)
                for dx in (-30, -12, 8, 28):
                    d.ellipse([x + dx - 7, 928, x + dx + 7, 942],
                              fill=accent)
            d.ellipse([318, 946, 402, 976], fill=(110, 190, 230),
                      outline=(70, 140, 190), width=3)
            d.line([(360, 946), (360, 918)], fill=(150, 160, 172), width=6)
            for dx in (-28, 0, 28):
                d.arc([360 + dx - 24, 902, 360 + dx + 24, 950], 180, 360,
                      fill=(150, 220, 250), width=4)
        if stage >= 13:  # Gedung Kuliner: lantai dua + balkon sisi
            for x0 in (34, W - 154):
                d.rounded_rectangle([x0, 330, x0 + 120, 430], 10,
                                    fill=(150, 205, 230, 170),
                                    outline=(240, 248, 255), width=3)
                for x in range(x0 + 16, x0 + 112, 24):
                    d.line([(x, 330), (x, 430)], fill=(90, 110, 130), width=3)
                d.rectangle([x0 - 6, 430, x0 + 126, 446], fill=(104, 72, 48))
                for x in range(x0, x0 + 121, 20):
                    d.line([(x, 446), (x, 472)], fill=(104, 72, 48), width=4)
        if stage >= 14:  # Bakso Center: kanopi + parkir + pikap kiri
            d.polygon([(44, 470), (676, 470), (636, 426), (84, 426)],
                      fill=(64, 90, 170, 190), outline=(255, 220, 120))
            for x in (84, 636):
                d.line([(x, 470), (x, 560)], fill=(90, 100, 130), width=7)
            x, y = 86, 934
            d.rounded_rectangle([x - 58, y - 54, x + 34, y - 14], 8,
                                fill=(110, 170, 220), outline=(60, 100, 150), width=3)
            d.polygon([(x + 34, y - 42), (x + 66, y - 42), (x + 78, y - 14),
                       (x + 34, y - 14)], fill=(150, 205, 240))
            for wx in (x - 34, x + 48):
                d.ellipse([wx - 15, y - 22, wx + 15, y + 8], fill=(40, 40, 48),
                          outline=(220, 228, 236), width=4)
            for x in range(520, 690, 42):
                d.line([(x, 966), (x - 18, 996)], fill=(255, 255, 255, 150), width=5)
        if stage >= 15:  # Istana Bakso: pilar emas + mahkota + kristal
            for x in (48, W - 48):
                d.rectangle([x - 16, 386, x + 16, 930], fill=(255, 205, 90))
                d.rectangle([x - 24, 386, x + 24, 420], fill=(214, 150, 40))
                d.rectangle([x - 24, 896, x + 24, 930], fill=(214, 150, 40))
            d.polygon([(300, 326), (326, 292), (360, 322), (394, 292),
                       (420, 326), (420, 340), (300, 340)],
                      fill=(255, 205, 90), outline=(190, 130, 30))
            for x in (326, 360, 394):
                d.ellipse([x - 9, 278, x + 9, 296], fill=(255, 90, 170))
            for x in (180, 540):
                d.line([(x, 430), (x, 474)], fill=(255, 220, 140), width=3)
                for dx, dy in ((-24, 0), (0, 14), (24, 0)):
                    d.polygon([(x + dx, 474 + dy), (x + dx + 10, 492 + dy),
                               (x + dx, 512 + dy), (x + dx - 10, 492 + dy)],
                              fill=(190, 240, 255), outline=(255, 255, 255))
        if stage >= 16:  # Prestise: permata/tema bertambah tiap level
            gems = min(12, stage - 13)
            for i in range(gems):
                x = 120 + i * 44
                y = 318 + (10 if i % 2 else 0)
                d.polygon([(x, y - 14), (x + 12, y), (x, y + 16), (x - 12, y)],
                          fill=accent, outline=(255, 255, 255))
    def _stall_static(self, d):
        self._property_facade(d)
        # tiang + atap tenda bergaris scallop
        for x in (64, W - 64):
            d.rectangle([x - 7, 486, x + 7, 900], fill=(96, 66, 44))
            d.rectangle([x - 7, 486, x - 1, 900], fill=(130, 94, 62))
        roof_y = 390
        for i in range(11):  # garis tenda miring mengikuti trapesium
            k0, k1 = i / 11, (i + 1) / 11
            col = (214, 64, 52) if i % 2 == 0 else (250, 240, 224)
            top0, top1 = lerp(118, W - 118, k0), lerp(118, W - 118, k1)
            bot0, bot1 = lerp(44, W - 64, k0), lerp(44, W - 64, k1)
            d.polygon([(top0, roof_y), (top1, roof_y), (bot1, roof_y + 96), (bot0, roof_y + 96)], fill=col)
            cx = (bot0 + bot1) / 2  # scallop tepi bawah
            d.pieslice([cx - 31, roof_y + 72, cx + 31, roof_y + 128], 0, 180, fill=col)
        d.line([(118, roof_y), (W - 118, roof_y)], fill=(150, 44, 38), width=7)
        d.line([(44, roof_y + 96), (W - 64, roof_y + 96)], fill=(150, 44, 38), width=4)
        d.polygon([(W // 2 - 34, roof_y), (W // 2 + 34, roof_y), (W // 2, roof_y - 34)],
                  fill=(214, 64, 52))
        d.ellipse([W // 2 - 11, roof_y - 50, W // 2 + 11, roof_y - 28], fill=(255, 205, 90))
        # spanduk kain di bawah atap
        d.rounded_rectangle([170, 500, W - 170, 544], 10, fill=(250, 244, 226),
                            outline=(190, 60, 48), width=3)
        d.text((W // 2, 522), f"BAKSO ASLI • {BAKSO_PRICE // 1000} RIBU" if BAKSO_PRICE % 1000 == 0 else f"BAKSO SAPI ASLI • {fmt_rb(BAKSO_PRICE)}", font=F_SMALL,
               fill=(178, 44, 36), anchor="mm")
        # badan gerobak / meja kasir ruko mengikuti progresi
        stage = getattr(self, "property_stage", 0)
        if stage >= 3:      # ruko sendiri: meja kasir kayu gelap + lis emas
            body, plank, top, bottom = (122, 74, 44), (96, 54, 32), (160, 104, 58), (84, 48, 28)
        elif stage == 2:    # sewa ruko: meja kasir abu-biru
            body, plank, top, bottom = (92, 112, 132), (72, 90, 110), (124, 144, 164), (64, 80, 100)
        elif stage == 1:    # gerobak premium: hijau tosca + emas
            body, plank, top, bottom = (46, 128, 118), (34, 102, 94), (72, 160, 148), (30, 88, 80)
        else:               # gerobak kaki lima: kayu biasa
            body, plank, top, bottom = (146, 96, 58), (122, 78, 46), (176, 122, 74), (110, 72, 42)
        d.rounded_rectangle([78, 734, W - 78, 922], 14, fill=body)
        for x in range(104, W - 90, 52):
            d.line([(x, 742), (x, 914)], fill=plank, width=4)
        d.rectangle([78, 734, W - 78, 762], fill=top)
        d.rectangle([78, 886, W - 78, 922], fill=bottom)
        if stage == 1:  # lis emas gerobak premium
            d.rectangle([78, 762, W - 78, 770], fill=(255, 205, 90))
        if stage < 2:
            # roda gerobak (ruko tidak beroda)
            for x in (150, W - 150):
                d.ellipse([x - 34, 894, x + 34, 962], fill=(52, 42, 40),
                          outline=(255, 205, 90) if stage == 1 else (150, 110, 70),
                          width=6)
                d.ellipse([x - 9, 919, x + 9, 937], fill=(190, 150, 100))
        else:
            # lantai ruko + keset depan kasir
            d.rectangle([58, 922, W - 58, 940], fill=(96, 88, 92))
            d.rounded_rectangle([286, 924, 434, 938], 7, fill=(178, 44, 36))
        self._building_assets(d, stage)
        # etalase kaca kiri: tumpukan bakso + mangkok
        d.rounded_rectangle([96, 594, 300, 740], 10, fill=(196, 226, 238, 120),
                            outline=(120, 90, 60), width=6)
        for r in range(3):
            for c in range(4):
                bx, by = 132 + c * 46, 706 - r * 34 + (8 if c % 2 else 0)
                d.ellipse([bx - 19, by - 19, bx + 19, by + 19], fill=(158, 112, 76))
                d.ellipse([bx - 8, by - 13, bx + 4, by - 4], fill=(196, 152, 108))
        d.line([(112, 734), (196, 606)], fill=(255, 255, 255, 70), width=7)
        d.line([(196, 734), (262, 634)], fill=(255, 255, 255, 45), width=5)
    def menu_board_draw(self, img, t):
        """Papan menu sprite overlay ter-cache (dirty layer).

        Halaman berganti tiap 8 detik / harga berubah hanya
        membangun sprite 176x150 sekali, bukan latar SSAA +
        siklus base RAM. Harga dibaca dari dict RAM.
        """
        halaman = [
            [("Urat", "Bakso Urat"), ("Pedas", "Bakso Pedas"),
             ("Mercon", "Bakso Mercon"), ("Beranak", "Bakso Beranak"),
             ("Bola", "Bakso Bola"), ("Sapi", "Bakso Sapi")],
            [("Bakar", "Bakso Bakar"), ("MiePangsit", "Mie Ayam Bakso Pangsit"),
             ("MieUrat", "Mie Ayam Bakso Urat"), ("MieAyam", "Mie Ayam"),
             ("EsTeh", "Es Teh"), ("Jumbo", "Bakso Jumbo")],
            [("EsJeruk", "Es Jeruk"), ("EsBoba", "Es Boba"),
             ("JusNaga", "Jus Buah Naga"), ("JusMangga", "Jus Mangga"),
             ("EsBuah", "Es Buah"), ("Soda", "Soda Gembira")],
            [("EsTehJumbo", "Es Teh Jumbo"), ("AyamBakar", "Ayam Bakar"),
             ("SopBuah", "Sop Buah"), ("EsKrim", "Es Krim")],
        ]
        page = int(t // 8) % len(halaman)
        prices = tuple(menu_price(label) for _nm, label in halaman[page])
        key = ("menuboard", page, prices)
        spr = _SPRITE_CACHE.get(key)
        if spr is None:
            spr = Image.new("RGBA", (176, 150), (0, 0, 0, 0))
            d = ImageDraw.Draw(spr)
            d.rounded_rectangle([0, 0, 176, 150], 10, fill=(38, 44, 52),
                                outline=(150, 110, 70), width=5)
            d.text((88, 20), "MENU", font=F_SMALL, fill=(255, 214, 120), anchor="mm")
            for i, (nm, label) in enumerate(halaman[page]):
                pr = fmt_k(prices[i])
                mf = fit_font(d, nm + " " + pr, 17, 152)
                d.text((12, 42 + i * 19), nm, font=mf, fill=(235, 240, 245), anchor="lm")
                d.text((164, 42 + i * 19), pr, font=mf, fill=(255, 214, 120), anchor="rm")
            _SPRITE_CACHE.put(key, spr, _img_bytes(spr))
        img.paste(spr, (512, 600), spr)
    def stall(self, img, d, t, neutral=False):
        glow, _, puff = sprites()
        # neutral=True untuk frame layer yang di-cache: lampu mati + uap
        # normal; keadaan aktif ditambah overlay murah di draw().
        lamp_on = (t < self.lamp_until) and not neutral
        # lampu gantung
        for i, x in enumerate((128, 288, 448, 515)):
            sway = 10 * math.sin(t * 1.1 + i * 1.3)
            d.line([(x, 492), (x + sway, 572)], fill=(40, 36, 40), width=3)
            if lamp_on:
                paste_center(img, glow, x + sway, 596, 1.0, .9)
            d.polygon([(x + sway - 30, 594), (x + sway + 30, 594), (x + sway + 14, 566),
                       (x + sway - 14, 566)], fill=(52, 110, 96))
            d.ellipse([x + sway - 13, 588, x + sway + 13, 614],
                      fill=(255, 226, 150) if lamp_on else (196, 188, 170))
        # penjual di belakang gerobak, mengaduk panci
        self.seller(d, t)
        # panci besar + kuah + bakso mengapung
        px, py = 428, 706
        d.ellipse([px - 108, py + 52, px + 108, py + 84], fill=(0, 0, 0, 70))  # bayangan
        d.rounded_rectangle([px - 104, py - 8, px + 104, py + 66], 18, fill=(168, 176, 188))
        d.rounded_rectangle([px - 104, py - 8, px - 58, py + 66], 18, fill=(205, 212, 222))
        d.ellipse([px - 112, py - 38, px + 112, py + 16], fill=(222, 228, 236))
        d.ellipse([px - 98, py - 30, px + 98, py + 8], fill=(226, 146, 58))
        d.ellipse([px - 98, py - 30, px + 98, py - 12], fill=(242, 172, 84))
        for i in range(8):
            bx = px - 72 + (i * 41) % 145
            by = py - 16 + (i * 13) % 16 + 3 * math.sin(t * 2 + i * 1.7)
            d.ellipse([bx - 16, by - 13, bx + 16, by + 13], fill=(154, 108, 72))
            d.ellipse([bx - 7, by - 10, bx + 3, by - 3], fill=(198, 154, 110))
        for i in range(6):  # daun bawang
            gx = px - 70 + (i * 53) % 140
            gy = py - 22 + (i * 17) % 22
            d.ellipse([gx - 5, gy - 3, gx + 5, gy + 3], fill=(92, 190, 92))
        # uap animasi
        steam = 0.45 if neutral else (1.0 if t < self.steam_until else 0.45)
        for i in range(4):
            ph = (t * 0.28 + i / 4) % 1
            x = px + 58 * math.sin(i * 2.4) + 26 * math.sin(ph * 8 + i)
            y = py - 46 - ph * 215
            paste_center(img, puff, x, y, .6 + ph * 1.0, steam * (1 - ph))
        # mangkok siap saji di meja gerobak
        for i, bx in enumerate((150, 222)):
            self.bowl(d, bx, 726, .8, steam=False)


    def seller(self, d, t):
        x, y = 340, 654
        bob = 3 * math.sin(t * 1.5)
        natal = bool(self.event and self.event["key"] == "natal")
        # badan + celemek; Natal = jaket puffer tebal di balik celemek
        if natal:
            jacket = (214, 64, 52)
            d.rounded_rectangle([x - 54, y + 2 + bob, x + 54, y + 100], 22, fill=jacket)
            for i in range(3):
                qy = y + 30 + i * 24 + bob
                d.arc([x - 54, qy - 15, x + 54, qy + 15], 15, 165,
                      fill=mix(jacket, (0, 0, 0), .22), width=4)
            d.rounded_rectangle([x - 42, y - 8 + bob, x + 42, y + 16 + bob], 12,
                                fill=(250, 246, 238))  # kerah bulu
        else:
            d.rounded_rectangle([x - 42, y + 6 + bob, x + 42, y + 96], 16, fill=(64, 150, 170))
        d.polygon([(x - 30, y + 34 + bob), (x + 30, y + 34 + bob), (x + 38, y + 96),
                   (x - 38, y + 96)], fill=(250, 246, 236))
        # lengan mengaduk ke panci
        stir = 14 * math.sin(t * 2.2)
        sleeve = (214, 64, 52) if natal else (245, 205, 170)
        lw = 25 if natal else 17
        d.line([(x + 36, y + 34 + bob), (x + 86, y + 52 + stir * .4)], fill=sleeve, width=lw)
        d.line([(x + 86, y + 52 + stir * .4), (x + 104 + stir, y + 16)], fill=(150, 110, 70), width=7)
        if t < getattr(self, "offer_until", 0):
            # Lengan kiri terulur menyodorkan menu yang tersedia.
            reach = 18 * math.sin(min(1.0, (getattr(self, "offer_until", 0) - t) / 6) * math.pi)
            d.line([(x - 36, y + 34 + bob), (x - 104 - reach, y + 66 + bob)],
                   fill=sleeve, width=lw)
            if getattr(self, "offer_menu", None):
                self.menu_item(d, x - 122 - reach, y + 78 + bob, .72,
                               self.offer_menu)
        else:
            d.line([(x - 36, y + 34 + bob), (x - 62, y + 74)], fill=sleeve, width=lw)
        if natal:  # sarung tangan
            for hx, hy2 in ((x + 86, y + 52 + stir * .4), (x - 62, y + 74)):
                d.ellipse([hx - 15, hy2 - 15, hx + 15, hy2 + 15], fill=(46, 160, 90))
                d.ellipse([hx - 15, hy2 - 17, hx + 15, hy2 - 5], fill=(250, 246, 238))
        # kepala + topi koki
        d.ellipse([x - 34, y - 62 + bob, x + 34, y + 8 + bob], fill=(245, 205, 170))
        d.ellipse([x - 30, y - 88 + bob, x + 30, y - 48 + bob], fill=(252, 252, 250))
        d.rectangle([x - 34, y - 62 + bob, x + 34, y - 44 + bob], fill=(240, 240, 238))
        self.face(d, x, y - 26 + bob, 1, happy=True)
        d.arc([x - 20, y - 6 + bob, x + 20, y + 18 + bob], 10, 170, fill=(90, 60, 40), width=5)
        if natal:  # syal hijau + penutup telinga
            d.rounded_rectangle([x - 40, y - 2 + bob, x + 40, y + 20 + bob], 11,
                                fill=(46, 160, 90))
            for sx2 in range(-30, 34, 14):
                d.line([(x + sx2, y + bob), (x + sx2, y + 18 + bob)],
                       fill=(150, 220, 170), width=4)
            d.rounded_rectangle([x + 16, y + 16 + bob, x + 42, y + 62 + bob], 9,
                                fill=(46, 160, 90))
            for ex in (-36, 36):
                d.ellipse([x + ex - 11, y - 44 + bob, x + ex + 11, y - 14 + bob],
                          fill=(46, 160, 90))
        if self.event: self.costume_draw(d, self.event["key"], x, y - 34 + bob, .9)

    def face(self, d, x, y, s, happy=True):
        for ex in (-13, 13):
            d.ellipse([x + (ex - 4) * s, y - 6 * s, x + (ex + 4) * s, y + 5 * s], fill=(34, 28, 30))
            d.ellipse([x + (ex - 1) * s, y - 5 * s, x + (ex + 2) * s, y - 1 * s], fill=(255, 255, 255))
        for cx in (-24, 24):  # pipi
            d.ellipse([x + (cx - 8) * s, y + 4 * s, x + (cx + 8) * s, y + 14 * s],
                      fill=(248, 150, 140, 130))
        if happy:
            d.arc([x - 13 * s, y + 2 * s, x + 13 * s, y + 24 * s], 15, 165,
                  fill=(120, 60, 50), width=max(2, int(4 * s)))
        else:  # mulut sedih + alis turun
            d.arc([x - 13 * s, y + 12 * s, x + 13 * s, y + 34 * s], 195, 345,
                  fill=(120, 60, 50), width=max(2, int(4 * s)))
            d.line([(x - 20 * s, y - 14 * s), (x - 6 * s, y - 9 * s)],
                   fill=(60, 44, 40), width=max(2, int(3 * s)))
            d.line([(x + 20 * s, y - 14 * s), (x + 6 * s, y - 9 * s)],
                   fill=(60, 44, 40), width=max(2, int(3 * s)))

    def bowl(self, d, x, y, s=1.0, steam=True, t=0):
        w = 46 * s
        d.pieslice([x - w, y - 26 * s, x + w, y + 34 * s], 0, 180, fill=(248, 248, 252))
        d.pieslice([x - w, y - 26 * s, x + w, y + 34 * s], 0, 180, outline=(200, 90, 70), width=max(2, int(4 * s)))
        d.ellipse([x - w, y - 34 * s, x + w, y - 12 * s], fill=(232, 152, 66))
        for (bx, by, r) in [(-20, -30, 15), (8, -36, 17), (28, -26, 12)]:
            d.ellipse([x + (bx - r) * s, y + (by - r) * s, x + (bx + r) * s, y + (by + r) * s],
                      fill=(154, 108, 72))
            d.ellipse([x + (bx - r // 2) * s, y + (by - r + 3) * s,
                       x + (bx + 2) * s, y + (by - 2) * s], fill=(200, 156, 112))
        # mie + sumpit
        for i in range(3):
            d.arc([x - 30 * s + i * 14 * s, y - 40 * s, x - 2 * s + i * 14 * s, y - 16 * s],
                  180, 360, fill=(250, 214, 120), width=max(2, int(4 * s)))
        d.line([(x + 16 * s, y - 34 * s), (x + 58 * s, y - 78 * s)], fill=(150, 105, 62),
               width=max(2, int(5 * s)))
        d.line([(x + 26 * s, y - 30 * s), (x + 66 * s, y - 66 * s)], fill=(170, 122, 72),
               width=max(2, int(5 * s)))

    def menu_item(self, d, x, y, s, menu, label=True):
        kind = menu[2] if menu else "bakso"
        if kind in ("esteh", "estehjumbo", "esjeruk", "esboba", "jusnaga", "jusmangga"):
            if kind == "estehjumbo":  # gelas Es Teh Jumbo lebih besar
                s = s * 1.35
            col = {"esteh": (245, 166, 66), "estehjumbo": (245, 166, 66),
                   "esjeruk": (250, 140, 40),
                   "esboba": (238, 205, 165), "jusnaga": (232, 62, 120),
                   "jusmangga": (252, 176, 44)}[kind]
            d.polygon([(x - 26 * s, y - 58 * s), (x + 26 * s, y - 58 * s),
                       (x + 19 * s, y + 8 * s), (x - 19 * s, y + 8 * s)], fill=col + (235,))
            d.rectangle([x - 22 * s, y - 44 * s, x + 22 * s, y - 34 * s], fill=(255, 255, 255, 120))
            d.line([(x + 8 * s, y - 58 * s), (x + 30 * s, y - 96 * s)], fill=(240, 90, 120), width=max(3, int(6 * s)))
            d.ellipse([x - 14 * s, y - 66 * s, x + 14 * s, y - 50 * s], fill=(255, 240, 200))
            if kind == "esboba":  # mutiara boba gelap di dasar gelas
                for ox, oy in ((-13, -4), (0, -1), (13, -4), (-7, -14), (8, -13)):
                    d.ellipse([x + (ox - 6) * s, y + (oy - 6) * s,
                               x + (ox + 6) * s, y + (oy + 6) * s],
                              fill=(52, 34, 28))
            elif kind == "jusnaga":  # biji buah naga + potongan pink
                for ox, oy in ((-12, -42), (4, -34), (-5, -20), (12, -14), (-14, -10)):
                    d.ellipse([x + (ox - 2) * s, y + (oy - 2) * s,
                               x + (ox + 2) * s, y + (oy + 2) * s],
                              fill=(40, 24, 34))
                d.polygon([(x - 30 * s, y - 62 * s), (x - 12 * s, y - 78 * s),
                           (x - 8 * s, y - 54 * s)], fill=(232, 62, 120),
                          outline=(255, 240, 245))
            elif kind == "jusmangga":  # irisan mangga kuning di bibir gelas
                d.pieslice([x - 34 * s, y - 84 * s, x - 2 * s, y - 52 * s],
                           90, 270, fill=(252, 196, 52),
                           outline=(240, 140, 30), width=max(2, int(3 * s)))
            elif kind == "esjeruk":  # irisan jeruk
                d.pieslice([x - 34 * s, y - 84 * s, x - 2 * s, y - 52 * s],
                           90, 270, fill=(255, 170, 60),
                           outline=(240, 120, 20), width=max(2, int(3 * s)))
        elif kind == "kerupuk":
            d.ellipse([x - 44 * s, y - 18 * s, x + 44 * s, y + 14 * s], fill=(248, 248, 252))
            for (ox, oy) in [(-18, -22), (8, -30), (24, -14)]:
                d.ellipse([x + (ox - 20) * s, y + (oy - 14) * s, x + (ox + 20) * s, y + (oy + 14) * s],
                          fill=(250, 226, 180), outline=(220, 180, 120), width=2)
        elif kind == "takjil":  # mangkok kolak manis
            d.pieslice([x - 44*s, y - 24*s, x + 44*s, y + 32*s], 0, 180, fill=(72,199,180))
            d.ellipse([x - 44*s, y - 34*s, x + 44*s, y - 12*s], fill=(250,226,180))
            for ox,oy,col in ((-20,-28,(245,150,60)),(4,-34,(120,200,110)),(24,-24,(250,190,80))):
                d.ellipse([x+(ox-13)*s,y+(oy-10)*s,x+(ox+13)*s,y+(oy+10)*s],fill=col)
            d.line([(x+14*s,y-34*s),(x+52*s,y-76*s)],fill=(150,105,62),width=max(2,int(5*s)))
        elif kind == "ketupat":
            self.bowl(d, x, y, s)
            d.polygon([(x,y-92*s),(x+30*s,y-58*s),(x,y-24*s),(x-30*s,y-58*s)],fill=(92,180,92),outline=(46,120,60))
            d.line([(x-30*s,y-58*s),(x+30*s,y-58*s)],fill=(46,120,60),width=max(2,int(4*s)))
            d.line([(x,y-92*s),(x,y-24*s)],fill=(46,120,60),width=max(2,int(4*s)))
        elif kind == "mie":
            self.bowl(d, x, y, s)
            for i in range(4):  # mie menjuntai
                d.arc([x - 34 * s + i * 16 * s, y - 62 * s, x - 4 * s + i * 16 * s, y - 24 * s],
                      180, 360, fill=(252, 220, 130), width=max(3, int(5 * s)))
        elif kind in ("miebakso", "miebaksopangsit", "miebaksourat"):  # mie ayam + bakso (+pangsit/urat)
            self.bowl(d, x, y, s)
            for i in range(4):
                d.arc([x - 36 * s + i * 16 * s, y - 64 * s, x - 6 * s + i * 16 * s, y - 26 * s],
                      180, 360, fill=(252, 220, 130), width=max(3, int(5 * s)))
            d.ellipse([x + 2 * s, y - 66 * s, x + 42 * s, y - 26 * s],
                      fill=(154, 108, 72))
            d.ellipse([x + 12 * s, y - 58 * s, x + 30 * s, y - 42 * s],
                      fill=(198, 154, 110))
            for ox in (-30, -16):  # potongan ayam
                d.rounded_rectangle([x + ox * s, y - 52 * s,
                                     x + (ox + 16) * s, y - 38 * s],
                                    4, fill=(226, 190, 140))
            if kind == "miebaksopangsit":
                for ox in (-38, -14, 12):
                    d.polygon([(x + ox * s, y - 78 * s),
                               (x + (ox + 20) * s, y - 52 * s),
                               (x + (ox + 4) * s, y - 40 * s),
                               (x + (ox - 12) * s, y - 54 * s)],
                              fill=(250, 224, 170),
                              outline=(214, 170, 100))
            elif kind == "miebaksourat":
                for ox, oy in ((8, -58), (24, -44), (14, -34)):
                    d.arc([x + (ox - 10) * s, y + (oy - 8) * s,
                           x + (ox + 12) * s, y + (oy + 8) * s],
                          20, 300, fill=(238, 214, 178),
                          width=max(2, int(3 * s)))
        elif kind in ("tusuk", "bakar"):  # bakso ditusuk / dibakar
            d.line([(x - 8 * s, y + 26 * s), (x + 34 * s, y - 104 * s)],
                   fill=(196, 150, 92), width=max(3, int(6 * s)))
            for i in range(4):
                bx = x + (2 + i * 9) * s; by = y + (-18 - i * 24) * s
                r = 19 * s
                col = (140, 82, 52) if kind == "bakar" else (166, 118, 80)
                d.ellipse([bx - r, by - r, bx + r, by + r], fill=col)
                d.ellipse([bx - r * .45, by - r * .6, bx + r * .2, by - r * .1],
                          fill=(214, 164, 112))
                if kind == "bakar":  # gosong + saus
                    d.arc([bx - r, by - r, bx + r, by + r], 200, 330,
                          fill=(70, 42, 30), width=max(2, int(4 * s)))
                    d.line([(bx - r * .7, by), (bx + r * .7, by - r * .3)],
                           fill=(220, 60, 40), width=max(2, int(4 * s)))
            d.ellipse([x - 44 * s, y + 8 * s, x + 30 * s, y + 30 * s],
                      fill=(248, 248, 252), outline=(200, 90, 70),
                      width=max(2, int(3 * s)))
        elif kind == "pangsit":  # pangsit kuah + bakso
            self.bowl(d, x, y, s)
            for ox in (-30, -4, 22):
                d.polygon([(x + ox * s, y - 62 * s),
                           (x + (ox + 18) * s, y - 40 * s),
                           (x + (ox + 4) * s, y - 28 * s),
                           (x + (ox - 12) * s, y - 42 * s)],
                          fill=(250, 224, 170), outline=(214, 170, 100))
            d.ellipse([x - 4 * s, y - 58 * s, x + 30 * s, y - 26 * s],
                      fill=(154, 108, 72))
        elif kind == "escampur":  # gelas es campur warna-warni
            d.polygon([(x - 28 * s, y - 62 * s), (x + 28 * s, y - 62 * s),
                       (x + 20 * s, y + 10 * s), (x - 20 * s, y + 10 * s)],
                      fill=(250, 240, 230, 235))
            for ox, oy, col in ((-14, -46, (240, 90, 120)),
                                (8, -50, (90, 200, 120)),
                                (-4, -30, (250, 190, 70)),
                                (14, -26, (120, 170, 250)),
                                (-16, -22, (250, 140, 90))):
                d.ellipse([x + (ox - 10) * s, y + (oy - 10) * s,
                           x + (ox + 10) * s, y + (oy + 10) * s], fill=col)
            d.line([(x + 10 * s, y - 62 * s), (x + 34 * s, y - 100 * s)],
                   fill=(240, 90, 120), width=max(3, int(6 * s)))
        else:
            self.bowl(d, x, y, s)
            if kind == "bola":
                # Satu bakso bola sangat besar memenuhi mangkok.
                d.ellipse([x - 46 * s, y - 104 * s, x + 46 * s, y - 12 * s],
                          fill=(146, 100, 66))
                d.ellipse([x - 28 * s, y - 92 * s, x + 6 * s, y - 58 * s],
                          fill=(206, 162, 116))
                for ox, oy in ((-24, -42), (16, -70), (28, -34)):
                    d.ellipse([x + (ox - 7) * s, y + (oy - 5) * s,
                               x + (ox + 7) * s, y + (oy + 5) * s],
                              fill=(120, 82, 54))
            elif kind == "sapi":
                d.ellipse([x - 28 * s, y - 76 * s, x + 28 * s, y - 20 * s],
                          fill=(154, 108, 72))
                d.ellipse([x - 16 * s, y - 68 * s, x + 8 * s, y - 44 * s],
                          fill=(214, 164, 112))
                for ox in (-34, 34):  # tanduk kecil penanda sapi
                    d.arc([x + (ox - 14) * s, y - 92 * s,
                           x + (ox + 14) * s, y - 62 * s],
                          200 if ox < 0 else 290, 340 if ox < 0 else 70,
                          fill=(238, 220, 190), width=max(2, int(5 * s)))
            elif kind in ("pedas", "mercon"):  # cabai merah; mercon lebih banyak
                for ox in ((-16, 14) if kind == "pedas" else (-22, 0, 22)):
                    d.polygon([(x + ox * s, y - 52 * s), (x + (ox + 10) * s, y - 34 * s),
                               (x + (ox - 6) * s, y - 32 * s)], fill=(220, 40, 40))
            elif kind == "telur":
                d.ellipse([x - 18 * s, y - 58 * s, x + 18 * s, y - 30 * s], fill=(255, 252, 240))
                d.ellipse([x - 8 * s, y - 50 * s, x + 8 * s, y - 36 * s], fill=(250, 180, 40))
            elif kind == "beranak":
                # Bakso besar dibelah: kulit luar gelap, belahan
                # terang di tengah, bakso-bakso kecil terlihat di
                # dalamnya dan sebagian menyembul keluar belahan.
                d.ellipse([x - 34 * s, y - 86 * s, x + 34 * s, y - 18 * s],
                          fill=(140, 94, 60))
                d.ellipse([x - 20 * s, y - 78 * s, x + 8 * s, y - 52 * s],
                          fill=(190, 142, 98))
                d.polygon([(x - 4 * s, y - 84 * s), (x + 30 * s, y - 62 * s),
                           (x + 24 * s, y - 30 * s), (x - 10 * s, y - 38 * s)],
                          fill=(238, 214, 178))
                for ox, oy, r in ((4, -66, 11), (20, -52, 10), (2, -44, 9)):
                    d.ellipse([x + (ox - r) * s, y + (oy - r) * s,
                               x + (ox + r) * s, y + (oy + r) * s],
                              fill=(166, 118, 80),
                              outline=(120, 82, 54), width=max(1, int(2 * s)))
                    d.ellipse([x + (ox - r * .4) * s, y + (oy - r * .55) * s,
                               x + (ox + r * .25) * s, y + (oy - r * .1) * s],
                              fill=(214, 164, 112))
            elif kind == "urat":
                r = 19
                d.ellipse([x - r * s, y + (-40 - r) * s, x + r * s, y + (-40 + r) * s], fill=(140, 94, 60))
                d.ellipse([x - r * .4 * s, y - 58 * s, x + r * .3 * s, y - 42 * s], fill=(190, 142, 98))
            elif kind == "jumbo":  # satu bakso raksasa
                d.ellipse([x - 34 * s, y - 84 * s, x + 34 * s, y - 16 * s],
                          fill=(146, 100, 66))
                d.ellipse([x - 18 * s, y - 74 * s, x + 8 * s, y - 48 * s],
                          fill=(200, 156, 112))
            elif kind == "keju":  # lelehan keju di atas bakso
                d.ellipse([x - 24 * s, y - 64 * s, x + 24 * s, y - 18 * s],
                          fill=(154, 108, 72))
                d.polygon([(x - 26 * s, y - 56 * s), (x + 26 * s, y - 56 * s),
                           (x + 18 * s, y - 34 * s), (x + 8 * s, y - 46 * s),
                           (x - 2 * s, y - 30 * s), (x - 12 * s, y - 44 * s),
                           (x - 20 * s, y - 36 * s)], fill=(255, 205, 70))
            elif kind in ("campur", "tetelan"):
                for ox, oy, r in ((-24, -42, 16), (8, -52, 19), (30, -34, 14)):
                    d.ellipse([x + (ox - r) * s, y + (oy - r) * s,
                               x + (ox + r) * s, y + (oy + r) * s],
                              fill=(154, 108, 72))
                if kind == "tetelan":  # potongan tetelan berlemak
                    for ox in (-34, -8, 20):
                        d.rounded_rectangle([x + ox * s, y - 44 * s,
                                             x + (ox + 20) * s, y - 28 * s],
                                            5, fill=(226, 180, 150))
                else:  # siomay + pangsit campur
                    d.polygon([(x - 44 * s, y - 58 * s), (x - 22 * s, y - 38 * s),
                               (x - 38 * s, y - 26 * s)],
                              fill=(250, 224, 170))
                    d.ellipse([x + 18 * s, y - 66 * s, x + 46 * s, y - 42 * s],
                              fill=(240, 214, 170))
        if kind == "natal":
            d.polygon([(x,y-104*s),(x+34*s,y-58*s),(x-34*s,y-58*s)],fill=(46,160,90))
            d.polygon([(x,y-84*s),(x+42*s,y-34*s),(x-42*s,y-34*s)],fill=(38,140,78))
            d.ellipse([x-8*s,y-112*s,x+8*s,y-96*s],fill=(255,220,90))
            for ox in (-18,0,18): d.ellipse([x+(ox-6)*s,y-52*s,x+(ox+6)*s,y-40*s],fill=(240,70,60))
        elif kind == "tahunbaru":
            for i,col in enumerate(SHIRTS[:5]):
                a=i*1.256; d.line([(x,y-72*s),(x+44*s*math.cos(a),y-72*s+44*s*math.sin(a))],fill=col,width=max(2,int(4*s)))
                d.ellipse([x+44*s*math.cos(a)-6*s,y-72*s+44*s*math.sin(a)-6*s,x+44*s*math.cos(a)+6*s,y-72*s+44*s*math.sin(a)+6*s],fill=col)
        elif kind == "merahputih":
            d.rectangle([x-38*s,y-92*s,x+38*s,y-68*s],fill=(214,64,52))
            d.rectangle([x-38*s,y-68*s,x+38*s,y-44*s],fill=(250,250,250))
            d.line([(x-38*s,y-96*s),(x-38*s,y-30*s)],fill=(120,80,55),width=max(2,int(4*s)))
        elif kind == "labu":
            d.ellipse([x-42*s,y-84*s,x+42*s,y-20*s],fill=(245,140,40))
            d.rectangle([x-7*s,y-98*s,x+7*s,y-80*s],fill=(70,140,70))
            for ex in (-16,16): d.polygon([(x+(ex-10)*s,y-62*s),(x+(ex+10)*s,y-62*s),(x+ex*s,y-44*s)],fill=(50,30,20))
            d.arc([x-24*s,y-58*s,x+24*s,y-24*s],15,165,fill=(50,30,20),width=max(2,int(5*s)))
        elif kind == "hoki":
            d.rounded_rectangle([x-26*s,y-96*s,x+26*s,y-36*s],6,fill=(214,40,40),outline=(255,200,80),width=max(2,int(3*s)))
            d.ellipse([x-15*s,y-84*s,x+15*s,y-54*s],fill=(255,210,90))
            d.text((x,y-69*s),"Rp",font=F_MENU,fill=(160,30,30),anchor="mm")
        if menu and label:  # label pesanan kecil
            label = menu[0]
            tw = text_w(d, label, F_MENU)
            d.rounded_rectangle([x - tw / 2 - 9, y - 128 * s, x + tw / 2 + 9, y - 128 * s + 26],
                                12, fill=(14, 16, 34, 205), outline=(255, 150, 60), width=2)
            d.text((x, y - 128 * s + 13), label, font=F_MENU, fill=(255, 235, 200), anchor="mm")
    def tables(self, img, d, t, open_only=False):
        """Meja+kursi yang terbuka (upgrade ramai/level) sebagai sprite
        cache per kombinasi meja; meja yang sedang diduduki tetap
        digambar walau keramaian turun."""
        occupied = set() if open_only else {SEATS[c["seat"]][4]
                    for c in self.customers
                    if c["seat"] is not None
                    and c["state"] in ("to_seat", "seated")}
        open_set = tuple(sorted(set(range(self.open_tables)) | occupied))
        key = ("tables", open_set)
        spr = _SPRITE_CACHE.get(key)
        if spr is None:
            with _ssaa():
                spr = Image.new("RGBA", (CANVAS_W, CANVAS_H), (0, 0, 0, 0))
                td = make_draw(spr)
                stool_cols = [(214, 84, 64), (64, 150, 170), (245, 176, 65),
                              (120, 190, 110), (168, 102, 230)]
                for ti in open_set:
                    tx, ty, s = TABLES[ti]
                    for (sx, sy, ss, _f, sti) in SEATS:
                        if sti != ti:
                            continue
                        td.ellipse([sx - 40 * ss, sy - 6, sx + 40 * ss, sy + 12],
                                   fill=(0, 0, 0, 70))
                        td.rounded_rectangle([sx - 27 * ss, sy - 56 * ss,
                                              sx + 27 * ss, sy - 38 * ss], 8,
                                             fill=stool_cols[ti % len(stool_cols)])
                        for lx in (-28, 22):
                            td.rectangle([sx + lx * ss, sy - 40 * ss,
                                          sx + (lx + 8) * ss, sy],
                                         fill=(120, 80, 55))
                    td.ellipse([tx - 54 * s, ty + 52 * s, tx + 54 * s, ty + 70 * s],
                               fill=(0, 0, 0, 70))
                    td.rectangle([tx - 6 * s, ty + 4 * s, tx + 6 * s, ty + 58 * s],
                                 fill=(90, 64, 48))
                    td.ellipse([tx - 58 * s, ty - 16 * s, tx + 58 * s, ty + 14 * s],
                               fill=(172, 116, 72))
                    td.ellipse([tx - 58 * s, ty - 19 * s, tx + 58 * s, ty + 9 * s],
                               fill=(202, 144, 90))
                    td.rounded_rectangle([tx + 26 * s, ty - 46 * s, tx + 40 * s,
                                          ty - 12 * s], 5, fill=(214, 60, 48))
                    td.rectangle([tx + 29 * s, ty - 55 * s, tx + 37 * s,
                                  ty - 46 * s], fill=(250, 220, 90))
                    td.polygon([(tx - 40 * s, ty - 38 * s), (tx - 18 * s, ty - 38 * s),
                                (tx - 21 * s, ty - 12 * s), (tx - 37 * s, ty - 12 * s)],
                               fill=(245, 166, 66, 225))
                    td.line([(tx - 27 * s, ty - 38 * s), (tx - 17 * s, ty - 58 * s)],
                            fill=(240, 90, 120), width=4)
            spr = _down(spr)
            _SPRITE_CACHE.put(key, spr, _img_bytes(spr))
        img.paste(spr, (0, 0), spr)

    def upgrades_draw(self, img, d, t, static=False):
        """Dekorasi/lampu/gerobak makin bagus mengikuti tier upgrade."""
        tier = self.upgrade_tier
        if not static and t is not None and getattr(self, "_upg_static_done", False):
            pass  # bagian statis sudah di layer statis
        if tier >= 1 and static:  # lampu tali ekstra + glow
            glow, _, _ = sprites()
            paste_center(img, glow, 360, 430, 2.6, .30 + .06 * tier)
            for row, y0 in enumerate((452, 472) if tier >= 3 else (452,)):
                for i, x in enumerate(range(90, 640, 55)):
                    y = y0 + 18 * math.sin(math.pi * x / W)
                    col = SHIRTS[(i + row + self.level) % len(SHIRTS)]
                    d.ellipse([x - 8, y - 8, x + 8, y + 8], fill=col)
                    d.ellipse([x - 3, y - 4, x + 2, y + 2],
                              fill=(255, 255, 255, 180))
        if static and tier >= 2:  # tanaman + peti di sisi gerobak
            for x in (52, W - 52):
                d.polygon([(x - 24, 922), (x + 24, 922), (x + 17, 968),
                           (x - 17, 968)], fill=(178, 92, 58))
                for dx, dy, r in ((-16, -22, 20), (0, -38, 24), (16, -22, 20)):
                    d.ellipse([x + dx - r, 922 + dy - r, x + dx + r,
                               922 + dy + r], fill=(62, 150, 84))
            d.rounded_rectangle([596, 862, 652, 922], 6, fill=(146, 96, 58),
                                outline=(110, 72, 42), width=4)
            d.line([(596, 892), (652, 892)], fill=(110, 72, 42), width=4)
        if static and tier >= 2:  # lis emas + taplak gerobak makin rapi
            d.rounded_rectangle([78, 734, W - 78, 748], 7,
                                fill=(255, 205, 90) if tier >= 4 else (214, 150, 70))
            for x in range(96, W - 90, 44):
                d.polygon([(x, 748), (x + 22, 748), (x + 11, 772)],
                          fill=(214, 64, 52) if tier >= 3 else (250, 240, 224))
        if static and tier >= 3:  # papan level + roda berhias
            d.rounded_rectangle([286, 884, 434, 918], 12, fill=(90, 44, 24),
                                outline=(255, 205, 90), width=3)
            d.text((360, 901), f"WARUNG LV{self.level}", font=F_MENU,
                   fill=(255, 230, 170), anchor="mm")
            for x in (150, W - 150):
                d.ellipse([x - 13, 915, x + 13, 941], fill=(255, 205, 90))
        if tier >= 4 and not static:  # bintang hias di atap (animasi)
            for i, x in enumerate(range(120, 640, 104)):
                y = 366 + 10 * math.sin(t * 1.4 + i)
                d.polygon([(x, y - 15), (x + 4, y - 4), (x + 15, y),
                           (x + 4, y + 4), (x, y + 15), (x - 4, y + 4),
                           (x - 15, y), (x - 4, y - 4)],
                          fill=(255, 220, 90, 235))

    def _dirty_item_draw(self, d, kind, x, y, s, seed=0):
        """Satu wadah kotor: sisa kuah/saus/remah, bukan makanan utuh."""
        if kind == "glass":
            d.polygon([(x - 15 * s, y - 34 * s), (x + 15 * s, y - 34 * s),
                       (x + 11 * s, y + 8 * s), (x - 11 * s, y + 8 * s)],
                      fill=(235, 245, 248, 205), outline=(170, 190, 200))
            d.polygon([(x - 12 * s, y - 8 * s), (x + 12 * s, y - 8 * s),
                       (x + 11 * s, y + 7 * s), (x - 11 * s, y + 7 * s)],
                      fill=(190, 120, 55, 220))
            d.line([(x + 5 * s, y - 34 * s), (x + 22 * s, y - 58 * s)],
                   fill=(240, 90, 120), width=max(2, int(4 * s)))
            d.ellipse([x - 13 * s, y - 38 * s, x + 13 * s, y - 30 * s],
                      fill=(250, 252, 252, 220))
        elif kind == "plate":
            d.ellipse([x - 30 * s, y - 10 * s, x + 30 * s, y + 12 * s],
                      fill=(248, 248, 252), outline=(205, 120, 95),
                      width=max(2, int(3 * s)))
            d.ellipse([x - 20 * s, y - 6 * s, x + 20 * s, y + 8 * s],
                      fill=(238, 232, 222))
            d.arc([x - 18 * s, y - 8 * s, x + 16 * s, y + 8 * s],
                  20, 300, fill=(190, 90, 55), width=max(2, int(4 * s)))
            d.line([(x - 18 * s, y + 4 * s), (x + 24 * s, y - 22 * s)],
                   fill=(196, 150, 92), width=max(2, int(4 * s)))
            for ox, oy in ((-12, 2), (4, -2), (14, 4)):
                d.ellipse([x + (ox - 4) * s, y + (oy - 3) * s,
                           x + (ox + 4) * s, y + (oy + 3) * s],
                          fill=(170, 120, 75))
        else:  # mangkuk kotor
            d.pieslice([x - 30 * s, y - 20 * s, x + 30 * s, y + 24 * s],
                       0, 180, fill=(72, 150, 170))
            d.ellipse([x - 30 * s, y - 25 * s, x + 30 * s, y - 9 * s],
                      fill=(250, 252, 252))
            d.ellipse([x - 23 * s, y - 22 * s, x + 23 * s, y - 12 * s],
                      fill=(196, 132, 78))
            d.ellipse([x - 10 * s, y - 20 * s, x + 8 * s, y - 14 * s],
                      fill=(226, 180, 110))
            d.line([(x + 10 * s, y - 18 * s), (x + 34 * s, y - 42 * s)],
                   fill=(150, 105, 62), width=max(2, int(4 * s)))
            for ox, oy in ((-18, -8), (16, -6)):
                d.ellipse([x + (ox - 4) * s, y + (oy - 3) * s,
                           x + (ox + 4) * s, y + (oy + 3) * s],
                          fill=(150, 100, 60))
    def dirty_dishes_draw(self, d, t):
        """Set kotor di meja sesudah pelanggan pergi. Saat pembantu
        mengambilnya, jumlah di meja berkurang satu per satu."""
        task = getattr(self, "helper_task", None)
        for dd in sorted(getattr(self, "dirty_dishes", []),
                         key=lambda z: TABLES[z.get("table", 0)][1]):
            table = dd.get("table", 0)
            if not (0 <= table < len(TABLES)):
                continue
            tx, ty, ts = TABLES[table]
            side = -1 if dd.get("seat", 0) % 2 == 0 else 1
            cx = tx + side * 24 * ts
            cy = ty - 14 * ts
            items = list(dd.get("items") or [])
            if task and task.get("dirty") is dd and task.get("phase") == "clear_collect":
                frac = clamp01((t - task["start"]) / max(0.01, task["dur"]))
                items = items[int(frac * len(items)):]
            offsets = [(-24, 0), (20, -3), (-2, 8), (34, 7), (-38, 8), (8, -12)]
            for i, kind in enumerate(items[:6]):
                ox, oy = offsets[i]
                self._dirty_item_draw(
                    d, kind, cx + ox * ts, cy + oy * ts,
                    .86 * ts, dd.get("seed", 0) + i)
            if len(items) > 6:
                d.text((cx + 42 * ts, cy - 18 * ts), f"+{len(items) - 6}",
                       font=F_MENU, fill=(255, 235, 200), anchor="mm")
    def _dirty_tray_draw(self, d, x, y, items, count=None):
        """Nampan pembantu berisi tumpukan wadah kotor."""
        items = list(items or [])
        if count is not None:
            items = items[:count]
        d.ellipse([x - 52, y + 8, x + 52, y + 28], fill=(105, 78, 58))
        d.ellipse([x - 56, y, x + 56, y + 22], fill=(150, 108, 72),
                  outline=(105, 74, 48), width=3)
        offsets = [(-30, -4), (0, -10), (30, -4), (-16, -22), (16, -22), (0, -34)]
        for i, kind in enumerate(items[:6]):
            ox, oy = offsets[i]
            self._dirty_item_draw(d, kind, x + ox, y + oy, .58, i)
    def helper_draw(self, d, t):
        """Karyawan pembantu di belakang gerobak sisi kanan: muncul
        saat ramai/level cukup, ikut melayani antrean kedua."""
        if not self.helper_active and not getattr(self, "helper_task", None):
            return
        task = getattr(self, "helper_task", None)
        if task:
            k = move_ease((t - task["start"]) / max(0.01, task["dur"]))
            gx = lerp(task["from"][0], task["to"][0], k)
            gy = lerp(task["from"][1], task["to"][1], k)
            x, y = gx, gy - 96
            bob = abs(math.sin(t * 5.6)) * 5
            # kaki saat berjalan mengantar (di depan gerobak)
            step = 24 * math.sin(t * 5.6)
            d.line([(x - 14, y + 78), (x - 18 + step, gy - 4)],
                   fill=(52, 56, 84), width=16)
            d.line([(x + 14, y + 78), (x + 18 - step, gy - 4)],
                   fill=(62, 66, 96), width=16)
        else:
            x, y = 462, 660  # kiri papan menu: menu terbaca penuh
            bob = 3 * math.sin(t * 1.7 + 1.2)
        making = next((c for c in self.queue if c["server"] == "helper"
                       and c["state"] in ("ordering", "serving")), None)
        busy = making is not None
        natal = bool(self.event and self.event["key"] == "natal")
        if natal:  # jaket puffer kuning tebal + kerah bulu
            d.rounded_rectangle([x - 46, y + bob, x + 46, y + 96], 20,
                                fill=(245, 176, 65))
            for i in range(3):
                qy = y + 26 + i * 24 + bob
                d.arc([x - 46, qy - 14, x + 46, qy + 14], 15, 165,
                      fill=(196, 132, 40), width=4)
            d.rounded_rectangle([x - 38, y - 10 + bob, x + 38, y + 12 + bob], 11,
                                fill=(250, 246, 238))
        else:
            d.rounded_rectangle([x - 36, y + 4 + bob, x + 36, y + 92], 15,
                                fill=(245, 176, 65))
        d.polygon([(x - 26, y + 30 + bob), (x + 26, y + 30 + bob),
                   (x + 32, y + 92), (x - 32, y + 92)], fill=(64, 150, 170))
        stir = 12 * math.sin(t * (2.7 if busy else 1.2))
        sleeve = (245, 176, 65) if natal else (245, 205, 170)
        lw = 23 if natal else 15
        d.line([(x - 32, y + 30 + bob), (x - 66, y + 58 + stir * .4)],
               fill=sleeve, width=lw)
        d.line([(x + 32, y + 30 + bob), (x + 58, y + 62 - stir * .4)],
               fill=sleeve, width=lw)
        if natal:
            for hx, hy2 in ((x - 66, y + 58 + stir * .4),
                            (x + 58, y + 62 - stir * .4)):
                d.ellipse([hx - 14, hy2 - 14, hx + 14, hy2 + 14], fill=(214, 64, 52))
                d.ellipse([hx - 14, hy2 - 16, hx + 14, hy2 - 5], fill=(250, 246, 238))
        if task and task["phase"] == "market_out":
            # keranjang kosong berangkat belanja
            d.polygon([(x + 48, y + 62 + bob), (x + 92, y + 62 + bob),
                       (x + 84, y + 104 + bob), (x + 56, y + 104 + bob)],
                      fill=(196, 150, 92), outline=(150, 110, 70))
            d.arc([x + 52, y + 34 + bob, x + 88, y + 74 + bob], 180, 360,
                  fill=(150, 110, 70), width=5)
        elif task and task["phase"] in ("market_buy", "market_return"):
            # kantong belanjaan penuh: sayur + daging/bakso mencuat
            for dx, col in ((-72, (240, 200, 90)), (52, (120, 200, 220))):
                d.polygon([(x + dx, y + 58 + bob), (x + dx + 44, y + 58 + bob),
                           (x + dx + 38, y + 112 + bob),
                           (x + dx + 6, y + 112 + bob)], fill=col,
                          outline=(120, 90, 60))
                for gx in (10, 22, 34):
                    d.ellipse([x + dx + gx - 9, y + 38 + bob,
                               x + dx + gx + 9, y + 62 + bob],
                              fill=(72, 180, 92))
                d.ellipse([x + dx + 12, y + 44 + bob, x + dx + 34, y + 64 + bob],
                          fill=(196, 110, 92))
        if task and task["phase"] in ("clear_collect", "clear_return"):
            items = task.get("items") or []
            if task["phase"] == "clear_collect":
                frac = clamp01((t - task["start"]) / max(0.01, task["dur"]))
                count = int(frac * len(items)) + (1 if frac > 0 else 0)
            else:
                count = len(items)
            tray_x = x - 62 if x > 520 else x + 62
            self._dirty_tray_draw(d, tray_x, y + 78 + bob, items, count)
        elif task and task["phase"] == "to_table":
            self.menu_item(d, x + 62, y + 78 + bob, .62, task["menu"])
        elif busy:  # yang sedang dibuat pembantu: bakso / minuman
            self.menu_item(d, x - 74, y + 92 + stir * .4, .62,
                           making["menu"])
        d.ellipse([x - 30, y - 56 + bob, x + 30, y + 6 + bob],
                  fill=(245, 205, 170))
        d.pieslice([x - 34, y - 66 + bob, x + 34, y + 2 + bob], 180, 360,
                   fill=(214, 64, 52))
        d.rectangle([x - 34, y - 34 + bob, x + 34, y - 24 + bob],
                    fill=(178, 44, 36))
        self.face(d, x, y - 22 + bob, .92, happy=True)
        if natal:  # syal merah + napas dingin
            d.rounded_rectangle([x - 36, y + 2 + bob, x + 36, y + 22 + bob], 10,
                                fill=(214, 64, 52))
            d.rounded_rectangle([x - 40, y + 18 + bob, x - 16, y + 58 + bob], 8,
                                fill=(214, 64, 52))
            ph = (t * 0.30 + 2.1) % 1
            if ph <= 0.55:
                k = ph / 0.55
                r = 8 + 20 * k
                d.ellipse([x + 18 + 40 * k - r, y - 12 + bob - r * .6,
                           x + 18 + 40 * k + r, y - 12 + bob + r * .6],
                          fill=(255, 255, 255, int(150 * (1 - k))))
        if self.event: self.costume_draw(d, self.event["key"], x, y - 30 + bob, .82)
        label = None
        if task and task["phase"] == "market_out":
            label = "Belanja ke pasar"
        elif task and task["phase"] == "market_buy":
            label = "Belanja di pasar"
        elif task and task["phase"] == "market_return":
            label = "Pulang belanja"
        elif task and task["phase"] == "to_table":
            label = f"Antar {task['menu'][0]}"
        elif task and task["phase"] == "clear_to_table":
            label = "Bereskan meja"
        elif task and task["phase"] == "clear_collect":
            label = "Ambil piring kotor"
        elif task and task["phase"] == "clear_return":
            label = "Bawa piring kotor"
        elif making is not None:
            label = f"Buat {making['menu'][0]}"
        if label:
            tw = text_w(d, label, F_MENU)
            lx = max(tw / 2 + 12, min(W - tw / 2 - 12, x))
            ly = y - 95 + bob
            # v1.0.180 papan target tidak boleh tertimpa label
            # pembantu (screenshot Kas: "Bawa piring kotor" di
            # atas papan Ruko Sendiri). Bila kotak label menabrak
            # papan stok/ruko (y768-852) atau LED (y858-888),
            # label digeser ke bawah LED y904, tetap dekat
            # pembantu, papan terbaca utuh. Tanpa kotak baru.
            for bx0, by0, bx1, by1 in ((92, 768, 330, 852),
                                       (390, 768, 628, 852),
                                       (390, 858, 628, 888)):
                if (lx - tw / 2 - 9 < bx1 and lx + tw / 2 + 9 > bx0
                        and ly - 13 < by1 and ly + 13 > by0):
                    ly = 904
                    break
            d.rounded_rectangle([lx - tw / 2 - 9, ly - 13,
                                 lx + tw / 2 + 9, ly + 13], 12,
                                fill=(14, 16, 34, 205),
                                outline=(255, 176, 65), width=2)
            d.text((lx, ly), label, font=F_MENU,
                   fill=(255, 235, 200), anchor="mm")

    def _text_label(self, img, d, text, color, x, y):
        key = ("label", text, color)
        spr = _TEXT_SPRITE.get(key)
        if spr is None:
            # v1.0.98: label panjang dulu melebar tanpa batas
            # (kotak s.d. ~304px) menutupi papan di belakangnya;
            # font di-fit maks 200px, teks tetap utuh.
            lf = fit_font(d, text, 21, 200)
            tw = text_w(d, text, lf)
            with _ssaa():
                spr = Image.new("RGBA", (int((tw + 26) * S), int(36 * S)),
                                (0, 0, 0, 0))
                ld = make_draw(spr)
                ld.rounded_rectangle([1, 1, tw + 25, 35], 16,
                                     fill=(14, 16, 32, 200), outline=color, width=2)
                ld.text(((tw + 26) / 2, 18), text, font=lf,
                        fill=(255, 255, 255), anchor="mm")
            spr = _down(spr)
            _TEXT_SPRITE.put(key, spr, _img_bytes(spr))
        half = spr.width / (2 * S)
        lx = max(half + 6, min(W - half - 6, x))
        ly = max(24, min(H - 24, y))
        # v1.0.183 label pelanggan tidak menimpa papan
        # stok/ruko (y768-852) atau LED (y858-888): geser ke
        # y904 di bawah LED, sama seperti label pembantu.
        # Badan karakter tetap di depan papan secara alami.
        for bx0, by0, bx1, by1 in ((92, 768, 330, 852),
                                   (390, 768, 628, 852),
                                   (390, 858, 628, 888)):
            if (lx - half < bx1 and lx + half > bx0
                    and ly - 18 < by1 and ly + 18 > by0):
                ly = 904
                break
        img.paste(spr, (int(lx * S - spr.width / 2),
                        int(ly * S - spr.height / 2)), spr)

    def _cold_breath(self, img, x, y, s, t, phase, puffs=3):
        """Uap napas dingin: hembusan berkala dari mulut, membesar dan
        memudar sambil melayang menyamping (event Natal)."""
        ph = (t * 0.30 + phase) % 1
        if ph > 0.55:
            return
        k = ph / 0.55
        _, _, puff = sprites()
        for i in range(puffs):
            kk = max(0.0, k - i * 0.16)
            if kk <= 0:
                continue
            paste_center(img, puff,
                         x + (10 + 46 * kk) * s,
                         y - 6 * kk * s + 3 * math.sin(kk * 6 + phase),
                         (0.16 + 0.34 * kk) * s,
                         0.75 * (1 - kk))

    def customer(self, img, d, c, t):
        x, ground = c["pos"]
        s = c["scale"]
        age = t - c["born"]
        seated = c["state"] == "seated"
        walking = c["moving"]
        carrying = c["state"] in ("wait_seat", "to_seat", "seated") and c.get("delivered", True)
        bag = bool(c.get("bag"))  # kantong bungkus dibawa pulang
        if walking:
            # v1.0.95: 12 pose (dulu 6): kaki melompat ~21px lalu
            # diam 3-4 frame; sekarang ~12px tiap ~2 frame.
            pose_q = int(((t * 5.6 + c["phase"]) % 6.2832) / 6.2832 * 12) % 12
            ang = pose_q / 12 * 6.2832
            step = math.sin(ang); bob = abs(math.sin(ang)) * 5; lift = 0
        else:
            pose_q = int(((t * 1.5 + c["phase"]) % 6.2832) / 6.2832 * 12) % 12
            ang = pose_q / 12 * 6.2832
            step = 0; bob = 2.5 * math.sin(ang)
            lift = 6 * s * max(0, math.sin(ang * 1.7 / 1.5)) if seated else 0
        menu = c.get("menu")
        # Event Natal: semua pelanggan berjaket tebal, termasuk yang
        # sudah ada sebelum hot-reload (kostum tersimpan bisa kosong).
        costume = "natal" if (self.event and self.event["key"] == "natal") \
            else c.get("costume")
        # Skala dikuantisasi 0,05: skala jalan kontinu dulu membuat
        # sprite baru + resize SSAA hampir tiap frame (spike CPU).
        s = round(s * 20) / 20
        key = ("cust", s, c["shirt"], c["skin"], c["hair"],
               c["style"], costume, walking, seated, carrying, bag, bool(c.get("sad")), pose_q,
               menu[2] if menu and carrying else "")
        spr = _SPRITE_CACHE.get(key)
        if spr is None and getattr(self, "_cust_sprite_builds", 0) >= 1:
            # Anggaran frame ini habis: pose terdekat yang sudah
            # ter-cache (kunci sama, pose_q beda) untuk frame ini.
            for _dq in (1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6):
                _k2 = key[:-2] + ((pose_q + _dq) % 12, key[-1])
                spr = _SPRITE_CACHE.get(_k2)
                if spr is not None:
                    break
        if spr is None:
            self._cust_sprite_builds = getattr(self, "_cust_sprite_builds", 0) + 1
            with _ssaa():
                spr = Image.new("RGBA", (int(220 * S), int(350 * S)), (0, 0, 0, 0))
                self._customer_body(spr, make_draw(spr), c, 110, 110, 330, s,
                                    walking, step, bob, lift, age,
                                    seated=seated, carrying=carrying,
                                    costume=costume, bag=bag)
            spr = _down(spr)
            _SPRITE_CACHE.put(key, spr, _img_bytes(spr))
        dx = dy = 0
        if t < c.get("dance_until", 0):
            dx = 14 * math.sin(t * 7 + c["phase"])
            dy = -abs(math.sin(t * 7 + c["phase"])) * 12
        if t < c.get("jump_until", 0):
            dy = -abs(math.sin(t * 5 + c["phase"])) * 34
        img.paste(spr, (int((x - 110 + dx) * S), int((ground - 330 + dy) * S)), spr)
        top_y = ground - 330 + dy
        if t < c.get("dance_until", 0):
            for i in range(3):
                nx = x + dx + 44 * math.sin(t * 3 + i * 2.1)
                ny = top_y + 40 - ((t * 42 + i * 26) % 78)
                d.text((nx, ny), "\u266a", font=F_MED,
                       fill=(255, 220, 90), anchor="mm")
        if t < c.get("wave_until", 0):
            wx = x + dx + 52 * s
            wy = top_y + 128 + 12 * math.sin(t * 9)
            d.line([(x + dx + 34 * s, top_y + 168), (wx, wy)],
                   fill=c["skin"], width=max(4, int(11 * s)))
            d.ellipse([wx - 11, wy - 11, wx + 11, wy + 11], fill=c["skin"])
        if t < c.get("spicy_until", 0):
            for i in range(3):
                fx = x + dx - 24 + i * 24
                fy = top_y + 96 - ((t * 55 + i * 18) % 54)
                d.polygon([(fx, fy - 18), (fx + 10, fy + 8), (fx - 10, fy + 8)],
                          fill=(255, 110, 40, 220))
        if t < c.get("love_until", 0):
            for i in range(3):
                hx = x + dx - 34 + i * 34
                hy = top_y + 70 - ((t * 36 + i * 22) % 66)
                d.polygon([(hx, hy + 12), (hx - 13, hy - 4), (hx - 6, hy - 14),
                           (hx, hy - 6), (hx + 6, hy - 14), (hx + 13, hy - 4)],
                          fill=(245, 90, 130, 235))
        if costume == "natal":
            self._cold_breath(img, x + 16 * s,
                              ground - 74 * s - bob - 96 * s - 34 * s,
                              s, t, c["phase"],
                              puffs=2 if len(self.customers) > 8 else 3)
        if carrying:
            _, _, puff = sprites()
            top = ground - 74 * s - bob - 96 * s
            ph = (t * .45 + c["phase"]) % 1
            paste_center(img, puff, x + 6 * s + 10 * math.sin(ph * 7),
                         top + 52 * s - ph * 46 * s, .32 + ph * .3,
                         (1 - ph) * .7)
        ly = ground - 74 * s - bob - 96 * s - 40 * s - 78 * s
        name_label = c["name"][:12] + (" \u2605" if c.get("regular") else "")
        if c in self.queue and c["state"] in ("to_queue", "queue"):
            qi = c.get("queue_i", self.queue.index(c))
            name_label = f"{qi + 1}. {name_label}"
            # Label antre berselang-seling naik: saat ramai label
            # tetangga tidak lagi bertumpuk jadi satu baris rusak.
            ly -= (qi % 2) * 40
        self._text_label(img, d, name_label, c["shirt"], x, ly)
        if carrying and menu and not (self._cpu_emergency(t) and (c.get("uji") or c.get("npc"))):
            self._text_label(img, d, menu[0], (255, 150, 60),
                             x + 6 * s, ground - 187 * s - bob + 13)
        # Penanda alur antre: nomor antre / status layanan.
        status = None
        if c in self.queue:
            idx = self.queue.index(c)
            if c["state"] == "ordering":
                status = "Pesan bungkus..." if c.get("takeaway") else "Pesan..."
            elif c["state"] == "serving":
                status = "Dibungkus..." if c.get("takeaway") else "Dibuatkan..."
            else:
                status = None  # nomor antre sudah menyatu di label nama
        elif c["state"] == "wait_seat":
            status = "Cari kursi"
        elif bag and t >= c.get("vomit_until", 0):
            status = ("Beli bungkus" if c.get("takeaway_reason") == "penuh"
                      else "Bawa pulang")
        elif t < c.get("vomit_until", 0):
            status = "Muntah! Tidak habis"
            for i in range(7):
                vx = x + dx + 34 * s + i * 7
                vy = top_y + 150 + ((t * 90 + i * 13) % 58)
                d.ellipse([vx - 6, vy - 4, vx + 6, vy + 4], fill=(120, 190, 70, 225))
            d.ellipse([x + 18 * s, ground - 4, x + 92 * s, ground + 12], fill=(105, 175, 65, 180))
        elif c.get("full"):
            status = "Kekenyangan..."
        elif c.get("sad"):
            status = "Sedih..."
        if status and not (self._cpu_emergency(t) and (c.get("uji") or c.get("npc"))):
            self._text_label(img, d, status, (255, 176, 65), x, ly - 40)

    def _customer_body(self, img, d, c, x, sx, ground, s, walking, step, bob, lift, age, seated=False, carrying=False, costume=None, bag=False):
        natal = costume == "natal"
        hip = ground - 74 * s - bob
        # bayangan + bangku (bangku hanya saat benar-benar duduk;
        # antre/berdiri tidak digambar bangku)
        d.ellipse([x - 52 * s, ground - 8, x + 52 * s, ground + 14], fill=(0, 0, 0, 90))
        if seated:
            d.rounded_rectangle([sx - 40 * s, ground - 58 * s, sx + 40 * s, ground - 40 * s],
                                8, fill=(214, 84, 64))
            for lx in (-30, 24):
                d.rectangle([sx + lx * s, ground - 42 * s, sx + (lx + 8) * s, ground],
                            fill=(120, 80, 55))
        # kaki
        leg = 26 * s * step
        d.line([(x - 14 * s, hip), (x - 18 * s + leg, ground - 4)], fill=(52, 56, 84),
               width=int(17 * s))
        d.line([(x + 14 * s, hip), (x + 18 * s - leg, ground - 4)], fill=(62, 66, 96),
               width=int(17 * s))
        for fx in (x - 18 * s + leg, x + 18 * s - leg):  # sepatu / bot salju
            if natal:
                d.rounded_rectangle([fx - 16 * s, ground - 22 * s, fx + 18 * s, ground - 1],
                                    int(7 * s), fill=(74, 52, 44))
                d.rectangle([fx - 16 * s, ground - 24 * s, fx + 18 * s, ground - 17 * s],
                            fill=(250, 250, 250))
            else:
                d.ellipse([fx - 15 * s, ground - 13 * s, fx + 17 * s, ground - 1], fill=(248, 248, 250))
        # badan baju + kerah + kantong; Natal = jaket puffer tebal
        top = hip - 96 * s
        if natal:
            jacket = c["shirt"]
            dark = mix(jacket, (0, 0, 0), .22)
            light = mix(jacket, (255, 255, 255), .30)
            d.rounded_rectangle([x - 52 * s, top - 4 * s, x + 52 * s, hip + 22 * s],
                                int(26 * s), fill=jacket)
            for i in range(4):  # jahitan quilt horizontal jaket puffer
                qy = top + (24 + i * 24) * s
                d.arc([x - 52 * s, qy - 16 * s, x + 52 * s, qy + 16 * s],
                      15, 165, fill=dark, width=max(2, int(4 * s)))
                d.arc([x - 52 * s, qy - 20 * s, x + 52 * s, qy + 12 * s],
                      15, 165, fill=light, width=max(2, int(3 * s)))
            d.line([(x, top + 8 * s), (x, hip + 18 * s)], fill=dark,
                   width=max(2, int(5 * s)))  # ritsleting
            for px in (-34, 16):  # kantong jaket
                d.rounded_rectangle([x + px * s, hip - 16 * s,
                                     x + (px + 18) * s, hip + 6 * s], 5, fill=dark)
            # kerah bulu tebal
            d.rounded_rectangle([x - 40 * s, top - 16 * s, x + 40 * s, top + 12 * s],
                                int(14 * s), fill=(250, 246, 238))
            for fx2 in range(-34, 40, 12):
                d.ellipse([x + (fx2 - 8) * s, top - 20 * s,
                           x + (fx2 + 8) * s, top - 2 * s], fill=(252, 250, 244))
        else:
            d.rounded_rectangle([x - 42 * s, top, x + 42 * s, hip + 16 * s], int(20 * s),
                                fill=c["shirt"])
            d.polygon([(x - 16 * s, top), (x + 16 * s, top), (x, top + 22 * s)],
                      fill=mix(c["shirt"], (255, 255, 255), .45))
            d.rounded_rectangle([x + 12 * s, top + 52 * s, x + 34 * s, top + 76 * s], 5,
                                fill=mix(c["shirt"], (0, 0, 0), .18))
        # lengan: jalan berayun / duduk pegang mangkok
        if walking:
            swing = 30 * s * step
            hands = [(x - 52 * s - swing, top + 78 * s),
                     (x + 52 * s + swing, top + 78 * s)]
        else:
            hands = [(x - 30 * s, top + 74 * s),
                     (x + 34 * s, top + 66 * s - lift)]
        sleeve = mix(c["shirt"], (0, 0, 0), .12) if natal else c["skin"]
        for (hx, hy2), sgn in zip(hands, (-1, 1)):
            d.line([(x + sgn * (44 if natal else 38) * s, top + 18 * s), (hx, hy2)],
                   fill=sleeve, width=int((24 if natal else 15) * s))
            if natal:  # sarung tangan tebal + manset bulu
                d.ellipse([hx - 15 * s, hy2 - 15 * s, hx + 15 * s, hy2 + 15 * s],
                          fill=(214, 64, 52))
                d.ellipse([hx - 15 * s, hy2 - 17 * s, hx + 15 * s, hy2 - 5 * s],
                          fill=(250, 246, 238))
        # kepala
        hy = top - 40 * s
        d.ellipse([x - 38 * s, hy - 38 * s, x + 38 * s, hy + 38 * s], fill=c["skin"])
        # rambut beragam gaya
        st = c["style"]
        if st == 0:      # poni
            d.pieslice([x - 40 * s, hy - 44 * s, x + 40 * s, hy + 22 * s], 180, 360, fill=c["hair"])
            d.rectangle([x - 40 * s, hy - 22 * s, x + 40 * s, hy - 8 * s], fill=c["hair"])
        elif st == 1:    # jambul
            d.pieslice([x - 40 * s, hy - 46 * s, x + 40 * s, hy + 18 * s], 180, 360, fill=c["hair"])
            d.ellipse([x - 12 * s, hy - 62 * s, x + 26 * s, hy - 30 * s], fill=c["hair"])
        elif st == 2:    # kerudung/topi lebar
            d.pieslice([x - 46 * s, hy - 50 * s, x + 46 * s, hy + 40 * s], 180, 360,
                       fill=mix(c["shirt"], (255, 255, 255), .35))
            d.ellipse([x - 30 * s, hy - 30 * s, x + 30 * s, hy + 34 * s], fill=c["skin"])
        else:            # kuncir
            d.pieslice([x - 40 * s, hy - 44 * s, x + 40 * s, hy + 20 * s], 180, 360, fill=c["hair"])
            d.ellipse([x + 30 * s, hy - 34 * s, x + 54 * s, hy + 26 * s], fill=c["hair"])
            d.ellipse([x + 32 * s, hy - 38 * s, x + 46 * s, hy - 24 * s], fill=(245, 114, 182))
        self.face(d, x, hy + 6 * s, s, happy=not c.get("sad"))
        if natal:  # syal tebal melilit leher + ujung menjuntai
            scarf = (214, 64, 52) if c["shirt"] != (214, 64, 52) else (46, 160, 90)
            d.rounded_rectangle([x - 38 * s, hy + 26 * s, x + 38 * s, hy + 50 * s],
                                int(12 * s), fill=scarf)
            for sx2 in range(-30, 34, 14):
                d.line([(x + sx2 * s, hy + 28 * s), (x + sx2 * s, hy + 48 * s)],
                       fill=mix(scarf, (255, 255, 255), .45), width=max(2, int(4 * s)))
            d.rounded_rectangle([x + 14 * s, hy + 44 * s, x + 40 * s, hy + 96 * s],
                                int(9 * s), fill=scarf)
            for fy in range(0, 3):
                d.line([(x + (18 + fy * 7) * s, hy + 96 * s),
                        (x + (18 + fy * 7) * s, hy + 108 * s)],
                       fill=scarf, width=max(2, int(4 * s)))
            # penutup telinga
            for ex in (-40, 40):
                d.ellipse([x + (ex - 11) * s, hy - 14 * s,
                           x + (ex + 11) * s, hy + 16 * s], fill=scarf)
        self.costume_draw(d, costume, x, hy, s)
        # mangkok dibawa setelah dilayani: jalan ke kursi + saat duduk
        if carrying:
            # Label menu digambar terpisah di customer() dari cache
            # teks bersama: label di dalam sprite badan membuat tiap
            # menu jadi varian sprite baru (spike CPU saat ramai).
            self.menu_item(d, x + 6 * s, top + 88 * s, .82 * s,
                           c.get("menu"), label=False)
        if bag:
            # Kantong plastik bungkus tergantung di tangan kanan,
            # berayun mengikuti langkah; isi bakso/minuman terlihat.
            hx, hy2 = hands[1]
            sway = 7 * s * step
            bx, by = hx + 10 * s + sway, hy2 + 16 * s
            d.line([(hx, hy2), (bx - 12 * s, by)], fill=(235, 240, 245),
                   width=max(2, int(4 * s)))
            d.line([(hx, hy2), (bx + 14 * s, by)], fill=(235, 240, 245),
                   width=max(2, int(4 * s)))
            d.ellipse([hx - 7 * s, hy2 - 6 * s, hx + 7 * s, hy2 + 8 * s],
                      fill=(250, 252, 255))  # simpul pegangan kantong
            d.polygon([(bx - 24 * s, by), (bx + 26 * s, by),
                       (bx + 31 * s, by + 58 * s), (bx + 18 * s, by + 72 * s),
                       (bx - 18 * s, by + 72 * s), (bx - 30 * s, by + 56 * s)],
                      fill=(238, 246, 252, 215),
                      outline=(190, 205, 220), width=max(2, int(3 * s)))
            # wadah bakso + gelas minuman di dalam kantong
            d.rounded_rectangle([bx - 18 * s, by + 26 * s, bx + 8 * s,
                                 by + 58 * s], int(7 * s),
                                fill=(255, 176, 65))
            d.ellipse([bx - 16 * s, by + 20 * s, bx + 6 * s, by + 34 * s],
                      fill=(146, 92, 52))
            d.polygon([(bx + 10 * s, by + 18 * s), (bx + 24 * s, by + 18 * s),
                       (bx + 21 * s, by + 58 * s), (bx + 13 * s, by + 58 * s)],
                      fill=(120, 200, 235, 230))
            d.line([(bx + 20 * s, by + 18 * s), (bx + 27 * s, by + 2 * s)],
                   fill=(230, 80, 90), width=max(2, int(4 * s)))

    def costume_draw(self, d, costume, x, hy, s):
        """Aksesori kostum pelanggan sesuai event musiman."""
        if not costume: return
        if costume == "natal":  # topi Santa
            d.polygon([(x-40*s,hy-30*s),(x+34*s,hy-34*s),(x+58*s,hy-78*s),(x+8*s,hy-66*s)],fill=(214,64,52))
            d.rounded_rectangle([x-42*s,hy-40*s,x+42*s,hy-22*s],8,fill=(250,250,250))
            d.ellipse([x+46*s,hy-90*s,x+72*s,hy-64*s],fill=(250,250,250))
        elif costume == "tahunbaru":  # topi pesta
            d.polygon([(x-34*s,hy-28*s),(x+34*s,hy-28*s),(x,hy-96*s)],fill=(168,102,230))
            for ox,oy in ((-14,-48),(10,-62),(0,-36)):
                d.ellipse([x+(ox-6)*s,hy+(oy-6)*s,x+(ox+6)*s,hy+(oy+6)*s],fill=(255,220,90))
            d.ellipse([x-10*s,hy-108*s,x+10*s,hy-88*s],fill=(255,210,70))
        elif costume in ("ramadan","idulfitri"):  # peci
            d.rounded_rectangle([x-38*s,hy-58*s,x+38*s,hy-24*s],10,fill=(40,44,52) if costume=="ramadan" else (46,120,80))
            d.rectangle([x-38*s,hy-32*s,x+38*s,hy-24*s],fill=(255,210,90))
        elif costume == "hutri":  # ikat kepala merah putih + bendera kecil
            d.rectangle([x-42*s,hy-38*s,x+42*s,hy-24*s],fill=(214,64,52))
            d.rectangle([x-42*s,hy-24*s,x+42*s,hy-12*s],fill=(250,250,250))
        elif costume == "halloween":  # topi penyihir
            d.polygon([(x-30*s,hy-30*s),(x+30*s,hy-30*s),(x+12*s,hy-104*s)],fill=(52,40,80))
            d.ellipse([x-54*s,hy-40*s,x+54*s,hy-20*s],fill=(52,40,80))
            d.rectangle([x-30*s,hy-42*s,x+30*s,hy-30*s],fill=(245,140,40))
        elif costume == "imlek":  # topi merah emas
            d.pieslice([x-42*s,hy-62*s,x+42*s,hy+8*s],180,360,fill=(214,40,40))
            d.rectangle([x-42*s,hy-30*s,x+42*s,hy-18*s],fill=(255,200,80))
            d.ellipse([x-10*s,hy-66*s,x+10*s,hy-46*s],fill=(255,210,90))
    def seasonal_draw(self, img, d, t, ev=None, alpha=1.0, anim_t=None):
        """Dekorasi + efek event musiman (bounded, ringan). Saat
        pergantian tanggal, event lama memudar keluar dan yang baru
        memudar masuk selama 10 detik."""
        if ev is None and alpha == 1.0 and self.event_prev is not None:
            k = clamp01((t - self._event_fade_at) / 10)
            self.seasonal_draw(img, d, t, ev=self.event_prev, alpha=1 - k,
                               anim_t=anim_t)
            if self.event:
                self.seasonal_draw(img, d, t, ev=self.event, alpha=k,
                                   anim_t=anim_t)
            return
        if ev is None:
            ev = self.event
        if not ev or alpha <= 0: return
        if alpha < 1.0:
            overlay = Image.new("RGBA", (CANVAS_W, CANVAS_H), (0, 0, 0, 0))
            self.seasonal_draw(overlay, make_draw(overlay), t, ev=ev, alpha=1.0,
                               anim_t=anim_t)
            a = overlay.split()[3].point(lambda v: int(v * alpha))
            overlay.putalpha(a)
            img.paste(overlay, (0, 0), overlay)
            return
        k=ev["key"]; glow,_,_=sprites()
        at = t if anim_t is None else anim_t  # waktu animasi (fase siklus)
        # pita judul event di bawah papan nama
        tw=text_w(d,ev["title"],F_SMALL)
        d.rounded_rectangle([360-tw/2-26,104,360+tw/2+26,144],20,fill=(14,16,34,215),outline=ev["color"],width=3)
        d.text((360,124),ev["title"],font=F_SMALL,fill=(255,244,214),anchor="mm")
        if k=="natal":
            for tx in (44,W-44):  # pohon natal dua sisi
                d.rectangle([tx-10,884,tx+10,936],fill=(120,80,55))
                for i,(ww,yy) in enumerate(((86,884),(68,812),(48,742))):
                    d.polygon([(tx,yy-92),(tx+ww//2,yy),(tx-ww//2,yy)],fill=(38,140,78) if i%2 else (46,160,90))
                d.ellipse([tx-10,628,tx+10,648],fill=(255,220,90))
                for i in range(8):
                    ox=((i*37)%61)-30; oy=700+i*24
                    d.ellipse([tx+ox-6,oy-6,tx+ox+6,oy+6],fill=SHIRTS[i%len(SHIRTS)])
            for i,x in enumerate(range(70,660,42)):  # garland lampu di atap
                y=404+16*math.sin(math.pi*x/W)
                d.ellipse([x-8,y-8,x+8,y+8],fill=SHIRTS[i%len(SHIRTS)])
                d.ellipse([x-3,y-4,x+2,y+2],fill=(255,255,255,190))
            d.ellipse([326,418,394,486],outline=(46,160,90),width=12)  # karangan daun di atas spanduk harga
            for i in range(8):
                a=i*.785; d.ellipse([360+30*math.cos(a)-6,452+30*math.sin(a)-6,360+30*math.cos(a)+6,452+30*math.sin(a)+6],fill=(240,70,60))
            # salju menumpuk: atap tenda, papan nama, gerobak, tanah
            for i in range(14):
                x = 36 + i * 50
                y = 412 - 24 * math.sin(math.pi * x / W)
                d.ellipse([x - 30, y - 10, x + 30, y + 6], fill=(248, 250, 255, 235))
            d.rounded_rectangle([76, 142, 644, 158], 8, fill=(248, 250, 255, 235))
            d.rounded_rectangle([90, 728, 630, 742], 7, fill=(244, 248, 255, 220))
            for tx in (44, W - 44):  # salju di dahan pohon
                for yy in (700, 772, 844):
                    d.ellipse([tx - 24, yy - 10, tx + 24, yy + 8],
                              fill=(248, 250, 255, 235))
            for gx, gw, gy in ((90, 220, 986), (590, 230, 986),
                               (180, 240, 1136), (540, 260, 1146)):
                d.ellipse([gx - gw // 2, gy - 14, gx + gw // 2, gy + 14],
                          fill=(242, 247, 255, 175))
                d.ellipse([gx - gw // 3, gy - 20, gx + gw // 3, gy + 4],
                          fill=(252, 253, 255, 200))
            # Salju jatuh TIDAK di layer cache (lihat snowfall): di
            # cache siklus kecepatannya terlipat & meloncat tiap putaran.
        elif k=="tahunbaru":
            now=_now_wib()
            if now.month==12 and now.day==31:
                sisa=datetime(now.year+1,1,1,tzinfo=WIB)-now
                hh,rem=divmod(int(sisa.total_seconds()),3600); mm,ss=divmod(rem,60)
                txt=f"Hitung mundur {hh:02d}:{mm:02d}:{ss:02d} WIB"
            elif now.month==1 and now.day<=2:
                txt=f"SELAMAT TAHUN BARU {now.year}!"
            else:
                txt=f"Menuju Tahun Baru {now.year+1}"
            # v1.0.98: banner terpusat x112..608 tertutup kotak
            # Pelanggan Setia (x40..258, y350..452) di kiri. Geser
            # ke ruang bebas kanan kotak itu (x272..670, di bawah
            # pil skor y<=342) dan fit font-nya supaya utuh.
            bf=fit_font(d,txt,32,350)
            tw=text_w(d,txt,bf)
            d.rounded_rectangle([471-tw/2-24,346,471+tw/2+24,394],20,fill=(14,16,34,220),outline=(255,210,70),width=3)
            d.text((471,370),txt,font=bf,fill=(255,230,160),anchor="mm")
            for mx in (70,W-70):  # mercon di tanah (v1.0.98: percikan tidak keluar frame)
                for i in range(7):
                    ph=(at*1.5+i/7)%1; a=-2.6+i*.42
                    x=mx+math.cos(a)*ph*56; y=936+math.sin(a)*ph*86
                    d.ellipse([x-5,y-5,x+5,y+5],fill=SHIRTS[i%len(SHIRTS)]+(int(235*(1-ph)),))
                d.rectangle([mx-10,920,mx+10,952],fill=(214,64,52))
            for i in range(5):  # kembang api bergilir
                # v1.0.98: cx digeser masuk, sinar tepi tidak menempel frame
                ph=(at*.32+i/5)%1; cx=108+i*126; cy=170+((i*67)%150)
                if ph<.75:
                    r=18+ph*74; a=int(235*(1-ph))
                    for j in range(10):
                        ang=j*.628+i; col=SHIRTS[(i+j)%len(SHIRTS)]+(a,)
                        d.line([(cx+math.cos(ang)*r*.55,cy+math.sin(ang)*r*.55),(cx+math.cos(ang)*r,cy+math.sin(ang)*r)],fill=col,width=4)
        elif k in ("ramadan","idulfitri"):
            for i,x in enumerate((92,196,524,628)):  # lentera gantung
                sway=8*math.sin(at*1.1+i*1.4); y=520+18*math.sin(at*1.4+i)
                d.line([(x,486),(x+sway,y-34)],fill=(40,36,40),width=3)
                paste_center(img,glow,x+sway,y,0.75,.75)
                d.rounded_rectangle([x+sway-24,y-34,x+sway+24,y+34],12,fill=(46,160,140) if k=="ramadan" else (46,180,110),outline=(255,210,90),width=3)
                d.ellipse([x+sway-10,y-16,x+sway+10,y+16],fill=(255,232,150))
            # bulan sabit besar + ketupat gantung
            d.ellipse([586,86,654,154],fill=(255,236,170)); d.ellipse([606,78,668,146],fill=(18,22,54))
            for x in (52,W-52):
                d.line([(x,486),(x,548)],fill=(70,140,70),width=4)
                d.polygon([(x,548),(x+28,584),(x,620),(x-28,584)],fill=(92,180,92),outline=(46,120,60))
                d.line([(x-28,584),(x+28,584)],fill=(46,120,60),width=3)
        elif k=="hutri":
            for row,y0 in enumerate((438,466)):  # bunting merah putih
                for i,x in enumerate(range(70,660,46)):
                    y=y0+14*math.sin(math.pi*x/W)
                    d.polygon([(x,y),(x+34,y),(x+17,y+34)],fill=(214,64,52) if (i+row)%2==0 else (250,250,250))
            for x in (48,W-48):  # bendera tiang
                d.line([(x,560),(x,920)],fill=(180,180,190),width=6)
                wave=8*math.sin(at*3.2+x)
                d.polygon([(x,560),(x+(64 if x<W//2 else -64),572+wave),(x,596)],fill=(214,64,52))
                d.polygon([(x,596),(x+(64 if x<W//2 else -64),608+wave),(x,632)],fill=(250,250,250))
        elif k=="halloween":
            d.ellipse([560,84,648,172],fill=(250,220,160))
            for i in range(6):  # kelelawar
                x=(i*131+int(at*24))%(W+80)-40; y=150+((i*53)%170)+10*math.sin(at*4+i)
                flap=10*abs(math.sin(at*6+i))
                d.polygon([(x-26,y-flap),(x,y+6),(x+26,y-flap),(x+10,y+14),(x,y+8),(x-10,y+14)],fill=(30,26,44))
            for x in (56,W-56):  # labu
                d.ellipse([x-44,856,x+44,936],fill=(245,140,40))
                d.rectangle([x-7,838,x+7,860],fill=(70,140,70))
                for ex in (-16,16): d.polygon([(x+ex-10,884),(x+ex+10,884),(x+ex,902)],fill=(50,30,20))
                d.arc([x-26,888,x+26,928],15,165,fill=(50,30,20),width=6)
        elif k=="imlek":
            for i,x in enumerate((84,180,540,636)):  # lampion
                sway=8*math.sin(at*1.2+i); y=540+14*math.sin(at*1.5+i)
                d.line([(x,486),(x+sway,y-42)],fill=(120,40,40),width=3)
                paste_center(img,glow,x+sway,y,0.8,.7)
                d.ellipse([x+sway-34,y-42,x+sway+34,y+42],fill=(214,40,40),outline=(255,200,80),width=3)
                d.rectangle([x+sway-16,y-50,x+sway+16,y-40],fill=(255,200,80))
                d.line([(x+sway,y+42),(x+sway,y+78)],fill=(255,200,80),width=5)
            for i in range(12):  # koin emas jatuh pelan
                x=(i*61+30)%W; y=(i*113+int(at*24))%620+120
                d.ellipse([x-11,y-11,x+11,y+11],fill=(255,210,90),outline=(210,150,40),width=3)
                d.rectangle([x-4,y-4,x+4,y+4],outline=(210,150,40),width=2)

    def _snow_copy(self, d, t, copy):
        """Satu salinan layer salju gabungan (SNOW_LAYER), digerakkan
        turun berbasis waktu nyata dengan kecepatan/fase/ayunan
        salinan ini. Wrap modulo layar: tidak meloncat, tidak
        terlipat cache siklus."""
        speed, phase_y, phase_x, sway, sway_f, sway_ph, scale, af, mirror = copy
        dy = (t * speed + phase_y) % H
        dx = phase_x + sway * math.sin(t * sway_f + sway_ph)
        for x, y, r, a in SNOW_LAYER:
            xx = ((W - x if mirror else x) + dx) % W
            yy = (y + dy) % H
            rr = r * scale
            d.ellipse([xx - rr, yy - rr, xx + rr, yy + rr],
                      fill=(255, 255, 255, int(a * af)))

    def snowfall(self, d, t):
        """Salju latar: salinan layer ke-1 dan ke-2 (lambat/sedang,
        kecil) di belakang pelanggan."""
        if not (self.event and self.event["key"] == "natal"):
            return
        self._snow_copy(d, t, SNOW_COPIES[0])
        self._snow_copy(d, t, SNOW_COPIES[1])

    def snow_foreground(self, d, t):
        """Salju depan: salinan layer ke-3 (cepat, besar) di depan
        pelanggan + gundukan di meja/tanah depan."""
        if not (self.event and self.event["key"] == "natal"):
            return
        for tx, ty, s in TABLES[:self.open_tables]:
            d.ellipse([tx - 50 * s, ty - 22 * s, tx + 50 * s, ty - 8 * s],
                      fill=(250, 252, 255, 215))
        for gx, gw, gy in ((60, 240, 1264), (660, 240, 1264)):
            d.ellipse([gx - gw // 2, gy - 18, gx + gw // 2, gy + 18],
                      fill=(246, 250, 255, 210))
        self._snow_copy(d, t, SNOW_COPIES[2])

    _qr_sprite = None
    _qr_url_done = ""
    _qr_installing = False
    # Posisi QR (kanvas 720x1280): SATU kartu permanen kanan atas
    # x512..688, y396..596. Di bawah pil skor (y300..342) dan pil
    # hitung mundur event (y346..394), di kanan
    # Penggemar Teratas (x40..258), dan di atas papan menu
    # (x520..668, y600..742); jauh dari stok/LED (y768..888),
    # antrean/meja/pelanggan (y>=884), banner/petunjuk bawah
    # (y>=1138), chat kiri bawah, serta tombol/overlay YouTube
    # kanan bawah. Kartu besar berkala lama dihapus karena
    # menutup menu/stok/pelanggan. QR 148x148 (37 modul x 4px
    # untuk URL Kas) + quiet zone border=4 di dalam matriks.
    _QR_X, _QR_Y = 512, 396
    @staticmethod
    def _qr_card(m, url):
        """Kartu QR putih opak satu-satunya: label atas, QR modul
        piksel BULAT 4px, dan alamat publik di bawah. Digambar 2x
        lalu downscale BOX persis supaya tepi modul tetap tajam
        sesudah kompresi live."""
        module_px = 4
        qr_px = len(m) * module_px
        pad_x = 14
        header_h = 28
        footer_h = 24
        w = qr_px + pad_x * 2
        h = header_h + qr_px + footer_h
        display = (url.replace("https://", "").replace("http://", "")
                   .rstrip("/") or "saweria.co/hozinking")
        with _ssaa():
            spr = Image.new("RGBA", (int(w * S), int(h * S)), (0, 0, 0, 0))
            sd = make_draw(spr)
            # Bayangan tipis + kartu putih: terbaca di fasad terang
            # maupun gelap, tanpa panel hitam besar yang mendominasi.
            sd.rounded_rectangle([3, 4, w - 1, h - 1], 16,
                                 fill=(10, 14, 24, 105))
            sd.rounded_rectangle([0, 0, w - 3, h - 4], 16,
                                 fill=(255, 255, 255, 255),
                                 outline=(22, 163, 74), width=3)
            cx = (w - 3) / 2
            sd.text((cx, header_h / 2), "DONASI SAWERIA",
                    font=fit_font(sd, "DONASI SAWERIA", 17, w - 24),
                    fill=(18, 128, 66), anchor="mm")
            qx = cx - qr_px / 2
            qy = header_h
            for yy, row in enumerate(m):
                for xx, v in enumerate(row):
                    if v:
                        sd.rectangle([qx + xx * module_px,
                                      qy + yy * module_px,
                                      qx + (xx + 1) * module_px,
                                      qy + (yy + 1) * module_px],
                                     fill=(10, 14, 20))
            sd.text((cx, header_h + qr_px + footer_h / 2 - 3), display,
                    font=fit_font(sd, display, 15, w - 20),
                    fill=(54, 68, 80), anchor="mm")
        return _down(spr)
    def saweria_qr_draw(self, img, d, t):
        """QR donasi Saweria permanen kanan atas. Sprite dibuat
        sekali dari link publik; bila modul qrcode belum ada
        dipasang di latar (pengguna lama auto-update). Digambar
        paling akhir di draw() supaya tidak tertutup pelanggan,
        efek, papan, atau banner."""
        url = SAWERIA_QR_URL or SAWERIA_QR_DEFAULT_URL
        if Scene._qr_url_done != url:
            try:
                import qrcode
            except Exception:
                if not Scene._qr_installing:
                    Scene._qr_installing = True
                    def pasang():
                        for cmd in ([sys.executable, "-m", "pip", "install",
                                     "-q", "--break-system-packages",
                                     "qrcode"],
                                    [sys.executable, "-m", "pip", "install",
                                     "-q", "qrcode"]):
                            try:
                                if subprocess.run(cmd, capture_output=True,
                                                  timeout=180).returncode == 0:
                                    break
                            except Exception:
                                pass
                        Scene._qr_installing = False
                    threading.Thread(target=pasang, daemon=True).start()
                return
            qr = qrcode.QRCode(border=4,
                               error_correction=qrcode.ERROR_CORRECT_M)
            qr.add_data(url)
            qr.make(fit=True)
            Scene._qr_sprite = self._qr_card(qr.get_matrix(), url)
            Scene._qr_url_done = url
            print("QR Saweria tampil permanen rapi kanan atas "
                  f"({url}).", flush=True)
        spr = Scene._qr_sprite
        if spr is not None:
            img.paste(spr, (int(self._QR_X * S), int(self._QR_Y * S)), spr)

    def effects(self, img, d, t):
        glow, pink, _ = sprites()
        if t < self.hearts_until:  # hati beterbangan saat LIKE
            for (x, off, r) in self.hearts:
                ph = (t * .30 + off) % 1
                hx = x + 26 * math.sin(ph * 9 + off * 20)
                hy = 900 - ph * 620
                paste_center(img, pink, hx, hy, .45, .5 * math.sin(math.pi * ph))
                s = r * (0.7 + .3 * math.sin(t * 4 + off * 30))
                paste_center(img, heart_sprite(), hx, hy, s / 26,
                             math.sin(math.pi * ph))
        if t < self.lamp_until:  # confetti saat SUBSCRIBE
            for (x, off, col, rot) in self.confetti:
                ph = (t * .22 + off) % 1
                cx = x + 34 * math.sin(ph * 10 + rot)
                cy = 210 + ph * 780
                wob = abs(math.cos(t * 4.5 + rot)) * 9 + 2
                d.rectangle([cx - wob, cy - 5, cx + wob, cy + 5], fill=col + (235,))
        if t < self.share_until:  # kertas/roket beterbangan saat SHARE
            for (x, off, col, rot) in self.papers:
                ph = (t * .34 + off) % 1
                cx = x + 60 * math.sin(ph * 7 + rot); cy = 980 - ph * 700
                wob = abs(math.cos(t * 5.5 + rot)) * 16 + 4
                d.polygon([(cx - wob, cy), (cx, cy - 22), (cx + wob, cy), (cx, cy + 14)],
                          fill=col + (240,))
                d.line([(cx, cy + 14), (cx - 8 * math.sin(rot), cy + 40)],
                       fill=(255, 220, 150, 200), width=4)
        if t < self.rain_until:  # hujan bakso SUPER CHAT / Saweria
            for (x, y0, r, spd) in self.rain:
                y = (y0 + t * spd) % (H + 90) - 45
                paste_center(img, bakso_ball_sprite(), x, y, r / 30)
        if t < self.money_until:  # hujan uang donasi Saweria
            for (x, y0, r, spd) in self.coins:
                y = (y0 + t * spd) % (H + 90) - 45
                wob = abs(math.cos(t * 4 + x)) * r + 3
                d.ellipse([x - wob, y - r, x + wob, y + r],
                          fill=(255, 210, 90, 240), outline=(210, 150, 40), width=3)
                if wob > r * .55:
                    d.text((x, y), "Rp", font=F_TINY, fill=(146, 96, 16),
                           anchor="mm")

    def offer_draw(self, d, t):
        """Gelembung kata penjual saat menawarkan menu pengganti."""
        if t >= getattr(self, "offer_until", 0) or not getattr(self, "offer_text", ""):
            return
        txt = self.offer_text
        tw = text_w(d, txt, F_MENU)
        x1 = min(W - 24, 108 + tw + 36)
        d.polygon([(300, 612), (336, 612), (322, 646)],
                  fill=(255, 252, 244))
        d.rounded_rectangle([64, 540, x1, 614], 20,
                            fill=(255, 252, 244),
                            outline=(255, 176, 65), width=3)
        d.text(((64 + x1) / 2, 577), txt, font=F_MENU,
               fill=(70, 44, 28), anchor="mm")
    def stock_property_hud(self, img, d, t):
        """Panel stok + progresi properti, di-cache jadi sprite RAM:
        hanya dirender ulang bila stok/uang/level/progres berubah,
        bukan digambar vektor+teks tiap frame (tukar RAM untuk CPU)."""
        stock = getattr(self, "stock", STOCK_CAP)
        tr = getattr(self, "property_transition", None)
        status = self._upgrade_status_live(t)
        key = ("hud", tuple(stock.get(k, 0) for k in STOCK_CAP),
               getattr(self, "property_stage", 0),
               (tr["to"], int(self._renov_frac(t) * 20)) if tr else None,
               self.level, fmt_uang(self.money), status,
               getattr(self, "upgrade_progress_real", 0))
        spr = _SPRITE_CACHE.get(key)
        if spr is None:
            with _ssaa():
                spr = Image.new("RGBA", (int(560 * S), int(98 * S)), (0, 0, 0, 0))
                self._hud_draw(make_draw(spr, ox=84, oy=760), t)
            spr = _down(spr)
            _SPRITE_CACHE.put(key, spr, _img_bytes(spr))
        img.paste(spr, (int(84 * S), int(760 * S)), spr)

    def _hud_draw(self, d, t):
        """Papan stok + progresi di fasad gerobak/meja kasir (y768-852).
        Digambar SEBELUM pelanggan/pembantu (lihat draw): papan
        menempel di gerobak, pelanggan yang berdiri/duduk di
        depannya yang menutupi papan -- bukan sebaliknya."""
        stock = getattr(self, "stock", STOCK_CAP)
        d.rounded_rectangle([92, 768, 330, 852], 14,
                            fill=(14, 16, 34, 205),
                            outline=(255, 205, 90), width=2)
        d.text((106, 780), "STOK BAHAN", font=F_MENU,
               fill=(255, 220, 130), anchor="lm")
        cols = {"bakso": (255, 176, 65), "mie": (255, 220, 120),
                "minuman": (110, 210, 240)}
        for i, k in enumerate(STOCK_CAP):
            y = 804 + i * 17
            val, cap = stock.get(k, 0), self._stock_cap()[k]
            d.text((106, y), STOCK_LABEL[k], font=F_MENU,
                   fill=(255, 255, 255), anchor="lm")
            d.rounded_rectangle([176, y - 6, 282, y + 6], 6,
                                fill=(52, 56, 76))
            frac = max(0.0, min(1.0, val / cap)) if cap else 0
            if frac > 0:
                col = (240, 84, 84) if val <= STOCK_LOW[k] else cols[k]
                d.rounded_rectangle([176, y - 6, 176 + 106 * frac, y + 6],
                                    6, fill=col)
            d.text((318, y), str(val), font=F_MENU,
                   fill=(255, 235, 200), anchor="rm")
        stage = getattr(self, "property_stage", 0)
        tr = getattr(self, "property_transition", None)
        name = (f"Renovasi {property_name(tr['to'])}"
                if tr else property_name(stage))
        d.rounded_rectangle([390, 768, 628, 852], 14,
                            fill=(14, 16, 34, 205),
                            outline=(120, 220, 160), width=2)
        title = name.upper()
        d.text((509, 778), title, font=fit_font(d, title, 18, 226),
               fill=(170, 245, 200), anchor="mm")
        if tr:
            frac = self._renov_frac(t)
            d.text((509, 801), f"Lv{self.level} • membangun {int(frac * 100)}%",
                   font=F_MENU, fill=(255, 255, 255), anchor="mm")
            d.rounded_rectangle([414, 816, 604, 828], 6, fill=(52, 56, 76))
            if frac > 0.03:
                d.rounded_rectangle([414, 816, 414 + max(12, 190 * frac), 828], 6,
                                    fill=(255, 205, 90))
            d.text((509, 842), "warung tetap buka!",
                   font=F_MENU, fill=(255, 235, 200), anchor="mm")
        else:
            status = self._upgrade_status_live(t)
            # Bungkus status persis ke dua baris, font mengecil bila
            # perlu; alasan ditahan tidak dipotong jadi fragmen.
            words, lines, cur = status.split(), [], ""
            for word in words:
                trial = f"{cur} {word}".strip()
                if cur and text_w(d, trial, F_MENU) > 226 and len(lines) < 1:
                    lines.append(cur); cur = word
                else:
                    cur = trial
            if cur: lines.append(cur)
            for i, line in enumerate(lines[:2]):
                d.text((509, 803 + i * 22), line,
                       font=fit_font(d, line, 18, 226),
                       fill=(255, 255, 255) if i == 0 else (255, 235, 200),
                       anchor="mm")
            nxt = self._next_upgrade()
            if nxt and nxt["target_level"] is not None:
                frac = 1.0 if nxt["credit"] else min(
                    1.0, self.upgrade_progress_real / max(1, nxt["progress_need"]))
                d.rounded_rectangle([414, 838, 604, 846], 4, fill=(52, 56, 76))
                if frac > 0:
                    d.rounded_rectangle([414, 838, 414 + max(8, 190 * frac), 846], 4,
                                        fill=(120, 220, 160))

    def led_draw(self, img, d, t):
        """Running LED nama channel di bawah papan Ruko Sendiri
        (x390-628, y858-888): teks @handle berjalan terus dengan
        lampu kelap-kelip di tepinya. Sprite teks di-cache di RAM,
        per frame hanya crop+paste (CPU kecil). Digambar sebelum
        pelanggan, sama seperti papan stok/ruko."""
        x0, y0, x1, y1 = 390, 858, 628, 888
        d.rounded_rectangle([x0, y0, x1, y1], 9, fill=(10, 8, 18, 235),
                            outline=(255, 120, 60), width=2)
        txt = f"@{HANDLE} \u2605 WARUNG BAKSO \u2605 "
        key = ("led", txt)
        spr = _SPRITE_CACHE.get(key)
        if spr is None:
            # Render kecil lalu perbesar NEAREST: titik-titik LED.
            # v1.0.98: dulu tw diukur F_MENU 18 tapi digambar
            # F_TINY 21 di kanvas kecil -- "WARUNG BAKSO" tidak
            # pernah masuk sprite, handle selalu kepotong.
            tw = int(text_w(d, txt, F_TINY)) + 8
            small = Image.new("RGBA", (max(2, tw // 2), 12), (0, 0, 0, 0))
            sd = ImageDraw.Draw(small)
            sd.text((2, 6), txt, font=font(10), fill=(255, 176, 65, 255),
                    anchor="lm")
            spr = small.resize((tw, 24), Image.NEAREST)
            if S > 1.0:
                spr = spr.resize((int(tw * S), int(24 * S)), Image.NEAREST)
            _SPRITE_CACHE.put(key, spr, _img_bytes(spr))
        # Gulir kiri 55 px/detik, dua salinan supaya tidak ada celah:
        # potong hanya irisan salinan dengan jendela LED.
        period = spr.width / S
        off = (t * 55) % period
        for k in range(2):
            cx = x0 + 6 - off + k * period
            ix0, ix1 = max(cx, x0 + 6), min(cx + period, x1 - 6)
            if ix1 <= ix0:
                continue
            seg = spr.crop((int((ix0 - cx) * S), 0,
                            int((ix1 - cx) * S), spr.height))
            if seg.width > 0:
                img.paste(seg, (int(ix0 * S), int((y0 + 3) * S)), seg)
        # Lampu kelap-kelip tepi atas/bawah, bergantian dua warna.
        phase = int(t * 2.5) % 2
        for i in range(12):
            bx = x0 + 12 + i * 19
            on = (i % 2 == phase)
            col = (255, 220, 90) if on else (120, 70, 30)
            d.ellipse([bx - 3, y0 + 1, bx + 3, y0 + 7], fill=col)
            col2 = (255, 120, 160) if not on else (110, 50, 70)
            d.ellipse([bx - 3, y1 - 7, bx + 3, y1 - 1], fill=col2)

    def banner_draw(self, img, d, t):
        if t >= self.banner_until or not self.banner:
            return
        if self.banner_kind in POPUP_KINDS:
            # Total 3,0 dtk: 0,4 masuk + 2,2 diam + 0,4 keluar.
            umur = t - self.banner_at
            if umur < SUB_POPUP_IN:
                slide = ease(umur / SUB_POPUP_IN)
            elif umur > SUB_POPUP_TOTAL - SUB_POPUP_OUT:
                slide = ease((SUB_POPUP_TOTAL - umur) / SUB_POPUP_OUT)
            else:
                slide = 1.0
        else:
            slide = ease((t - self.banner_at) / .5)
        dy = lerp(H + 40, 1180, slide) - 1180
        # Kotak+ikon sprite per jenis; teks sprite terpisah supaya
        # teks panjang bisa digulir (v1.0.98 marquee pesanan).
        key = ("bannerbox", self.banner_kind)
        spr = _SPRITE_CACHE.get(key)
        if spr is None:
            colors = {"hook": (245, 166, 35), "comment": (66, 135, 245), "like": (245, 84, 128),
                      "subscribe": (245, 176, 65), "superchat": (168, 102, 230),
                      "share": (64, 201, 201), "welcome": (72, 199, 116), "order": (255, 150, 60), "level": (255, 210, 70), "event": (255, 190, 60), "saweria": (46, 204, 113), "gift": (254, 44, 85), "follow": (37, 244, 238)}
            col = colors.get(self.banner_kind, (66, 135, 245))
            with _ssaa():
                spr = Image.new("RGBA", (int(610 * S), int(84 * S)), (0, 0, 0, 0))
                # v1.0.178 banner di atas dagu bawah: kotak
                # y1102-1170, dagu bawah mulai y1184 (margin
                # 14px). Dulu y1146-1214, strip dagu yang
                # ditempel terakhir menimpa 30px bawah banner
                # (screenshot Kas: "Bereskan piring kotor"
                # terpotong). Semua jenis banner/event/popup
                # lewat sini, jadi semua ikut naik.
                bd = make_draw(spr, ox=40, oy=1094)
                bd.rounded_rectangle([48, 1102, 640, 1170], 22, fill=(14, 16, 34, 228),
                                     outline=col, width=4)
                bd.ellipse([64, 1117, 102, 1155], fill=col)
                bd.text((83, 1136), "!", font=F_MED, fill=(255, 255, 255), anchor="mm")
            spr = _down(spr)
            _SPRITE_CACHE.put(key, spr, _img_bytes(spr))
        img.paste(spr, (int(40 * S), int((1094 + dy) * S)), spr)
        # Teks utuh (tidak dipotong lagi): muat jendela 500px =
        # diam seperti dulu; lebih lebar = scrolling marquee
        # 110px/detik sesudah jeda 0,6 detik, dua salinan berjarak
        # 70px supaya guliran tidak putus, dipotong hanya di tepi
        # jendela x116..624 (cara yang sama seperti LED nama).
        tw = banner_text_w(self.banner)
        tkey = ("bannertext", self.banner)
        tspr = _SPRITE_CACHE.get(tkey)
        if tspr is None:
            with _ssaa():
                tspr = Image.new("RGBA", (int((tw + 4) * S), int(40 * S)),
                                 (0, 0, 0, 0))
                td = make_draw(tspr)
                td.text((2, 20), self.banner, font=F_SMALL,
                        fill=(255, 244, 214), anchor="lm")
            tspr = _down(tspr)
            _SPRITE_CACHE.put(tkey, tspr, _img_bytes(tspr))
        if tw <= 500:
            img.paste(tspr, (int(114 * S), int((1116 + dy) * S)), tspr)
        else:
            period = tw + 74
            off = (max(0.0, t - self.banner_at - 0.6) * 110) % period
            for k in range(2):
                cx = 114 - off + k * period
                ix0, ix1 = max(cx, 116), min(cx + tw + 4, 624)
                if ix1 <= ix0:
                    continue
                seg = tspr.crop((int((ix0 - cx) * S), 0,
                                 int((ix1 - cx) * S), tspr.height))
                if seg.width > 0:
                    img.paste(seg, (int(ix0 * S),
                                    int((1116 + dy) * S)), seg)

    def draw(self, t):
        # v1.0.96: anggaran bangun sprite pelanggan per frame.
        # Cache-miss sprite (SSAA 440x700 + downscale) adalah
        # penyebab spike render 40-73ms di log Kas; beberapa miss
        # dalam satu frame membuat frame itu molor jauh dan
        # gerakan freeze lalu lompat. Maks 1 sprite baru/frame,
        # sisanya memakai pose terdekat yang sudah ter-cache
        # untuk frame ini saja (pose benar dibangun frame berikut).
        self._cust_sprite_builds = 0
        maybe_refresh_market()  # 1 banding waktu/frame; hitung maks 1x/10mnt
        self._memory_guard(t)
        self._update_customers(t)
        # Layer animasi dari cache siklus RAM (latar/bintang/lampu tali/
        # gerobak/penjual/panci/uap): tinggal salin + overlay aktif.
        img = self._base_layer(t)
        d = make_draw(img)
        self._renovation_overlay(img, d, t)
        emergency=self._cpu_emergency(t)
        if not emergency:
            self.snowfall(d, t)
        self._active_overlay(img, d, t)
        # Papan stok/ruko di fasad gerobak: digambar sebelum
        # pelanggan & pembantu supaya tidak pernah menutupi mereka.
        self.stock_property_hud(img, d, t)
        self.menu_board_draw(img, t)
        self.led_draw(img, d, t)
        self.dirty_dishes_draw(d, t)
        if not getattr(self, "helper_task", None):
            self.helper_draw(d, t)
        # pelanggan (yang di belakang dulu menurut posisi lantainya)
        shown_uji=0
        for c in sorted(self.customers, key=lambda c: c["pos"][1]):
            if emergency and (c.get("uji") or c.get("npc")):
                shown_uji += 1
                if shown_uji > 8:
                    continue  # sisanya tetap antre di RAM, tanpa sprite/label
            self.customer(img, d, c, t)
        if getattr(self, "helper_task", None):
            self.helper_draw(d, t)  # pembantu mengantar: di depan meja
        # v1.0.183 papan stok/ruko TIDAK digambar ulang di
        # akhir (gambar-ulang v1.0.180 dihapus): papan sudah
        # digambar sebelum pelanggan/pembantu di atas, jadi
        # orang yang lewat di depannya yang menutupi papan --
        # bukan papan menutupi karakter (screenshot Kas
        # 29 Des: papan Ruko Neon menutupi karakter). Label
        # pembantu/pelanggan digeser ke y904 bila menabrak
        # papan/LED, jadi label tetap tidak menimpa papan.
        if not emergency:
            self.snow_foreground(d, t)
        if t < self.levelup_until:  # bintang level up
            for i in range(14):
                x = 80 + (i * 43) % 560; y = 320 + (i * 67 + int(t * 36)) % 260
                d.polygon([(x, y - 14), (x + 4, y - 4), (x + 14, y), (x + 4, y + 4),
                           (x, y + 14), (x - 4, y + 4), (x - 14, y), (x - 4, y - 4)],
                          fill=(255, 220, 90, 235))
        if not emergency:
            self.effects(img, d, t)
        self.sign(img, d, t)
        self.offer_draw(d, t)
        self._rotate_banner(t)
        self.banner_draw(img, d, t)
        self._uji_draw(d, t)
        # v1.0.179 CTA permanen bila banner tidak tampil: pil
        # "Ketik 1 = Bakso Biasa" di zona banner y1114-1170 di
        # atas dagu bawah (dulu pil petunjuk y1188-1244 tertimpa
        # strip dagu, tidak pernah terlihat). Sprite statis
        # di-cache; banner aktif menimpa zona yang sama.
        if t >= self.banner_until:
            hint = self._ev_pill_text(t) or \
                "Ketik 1 = Bakso Biasa \u2022 atau nama menu!"
            hint_key = ("cta181", hint)
            spr = _SPRITE_CACHE.get(hint_key)
            if spr is None:
                with _ssaa():
                    spr = Image.new("RGBA", (int(560 * S), int(56 * S)), (0, 0, 0, 0))
                    hd = make_draw(spr, ox=80, oy=1114)
                    hd.rounded_rectangle([80, 1114, 640, 1170], 24,
                                         fill=(14, 16, 34, 205),
                                         outline=(255, 205, 90), width=3)
                    hd.text((360, 1142), hint, font=fit_font(hd, hint, 26, 520),
                            fill=(255, 238, 200), anchor="mm")
                spr = _down(spr)
                _SPRITE_CACHE.put(hint_key, spr, _img_bytes(spr))
            img.paste(spr, (int(80 * S), int(1114 * S)), spr)
        # QR Saweria paling akhir: selalu terlihat, tidak tertutup
        # pelanggan/efek/papan/banner.
        self.saweria_qr_draw(img, d, t)
        if S > 1.0:  # downscale supersampling -> anti-aliasing final
            img = img.convert("RGB").resize((W, H), Image.BOX)
        elif img.mode != "RGB":
            img = img.convert("RGB")
        # v1.0.177 dagu dikomposit strip RAM di PIL: paste
        # strip atas 80px + bawah 96px ter-cache (~1ms) ke
        # frame game native 720x1280 full lebar. Jalur lama
        # pipe RGBA 720x1280 1x/dtk + overlay+fade+format
        # yuva420p di ffmpeg memakan ~31% throughput unik
        # terukur lokal (32,7 -> 51,5 fps 1 core); log Kas
        # unik 7-9/dtk + write 300-1000ms adalah pipe
        # terblokir konsumsi filter/encode itu.
        self._chin_overlay_update(t)
        strips = getattr(Scene, "_chin_strips", None)
        if strips is not None:
            img.paste(strips[0], (0, 0), strips[0])
            img.paste(strips[1], (0, 1184), strips[1])
        return img

    # ---------- dagu overlay portrait full ----------
    _CHIN_MENU = ("bakso-biasa", "bakso-urat", "bakso-pedas",
                "bakso-mercon", "bakso-beranak", "bakso-jumbo",
                "bakso-keju", "bakso-sapi", "bakso-bakar",
                "mie-ayam", "mie-ayam-bakso-pangsit",
                "mie-ayam-bakso-urat", "es-teh", "es-teh-jumbo",
                "es-jeruk", "es-boba", "jus-buah-naga",
                "jus-mangga", "ayam-bakar", "sop-buah",
                "bakso-bola", "es-krim", "kopi", "air-putih")
    def _harga_tampil(self, now):
        tw = getattr(self, "_harga_tween", None)
        if not tw: return dict(MENU_PRICES)
        k = min(1.0, max(0.0, (now - tw["mulai"]) / 1.2)) if tw["mulai"] else 1.0
        k = k * k * (3 - 2 * k)  # smoothstep
        return {sg: int(round((tw["dari"].get(sg, v) + (v - tw["dari"].get(sg, v)) * k) / 100.0)) * 100
                for sg, v in tw["ke"].items()}
    def _chin_overlay_update(self, t):
        """Dagu overlay 720x1280 RGBA transparan tengah.
        Game native 720x1280 full lebar tanpa scale/crop/
        stretch/pad. Dagu atas 80px menu semua bergilir + QR;
        dagu bawah 96px cara pesan/fans/info. Cache RAM maks
        1x/2 detik; komposisi filter ffmpeg."""
        # Semua menu (60) bergilir di dagu atas: 8/hal, 8 hal.
        pages = (len(MENU_ITEMS) + 7) // 8
        page = int(t // 8) % pages
        # Full RAM: panel 4 sisi pre-render sekali, frame live
        # tinggal overlay ffmpeg dari bytes RAM. Jalur cepat:
        # halaman sama + cache <2 dtk = langsung kembali, tanpa
        # bangun menu/fans/key sama sekali (0 render ulang).
        cache = getattr(self, "_chin_cache", None)
        now = time.monotonic()
        tween_aktif = getattr(self, '_harga_tween', None) and now - self._harga_tween['mulai'] < 1.2
        if cache and now - cache[1] < (0.16 if tween_aktif else 2.0) and cache[0][0] == page and not tween_aktif:
            return cache[2]
        # v1.0.173: hanya angka harga bergerak. Harga tampil
        # di-tween halus 1,2 dtk dari lama ke baru saat berubah;
        # dagu/halaman tidak fade. Tween aktif = cache 0,16 dtk.
        tw = getattr(self, "_harga_tween", None)
        target = {sg: MENU_PRICES.get(sg, 0) for sg, _l, _p in MENU_ITEMS}
        if tw is None:
            tw = self._harga_tween = {"dari": dict(target), "ke": dict(target), "mulai": 0.0}
        elif tw["ke"] != target:
            tw = self._harga_tween = {"dari": self._harga_tampil(now), "ke": dict(target), "mulai": now}
        tampil = self._harga_tampil(now)
        slugs = [sg for sg, _lab, _p in MENU_ITEMS][page * 8:(page + 1) * 8]
        labels = {slug: lab for slug, lab, _p in MENU_ITEMS}
        pendek = {"Mie Ayam Bakso Pangsit": "Mie Pangsit",
                  "Mie Ayam Bakso Urat": "Mie Urat",
                  "Jus Buah Naga": "Jus Naga", "Bakso Beranak": "Beranak", "Bakso Mercon": "Mercon",
                  "Bakso Biasa": "Biasa", "Bakso Urat": "Urat",
                  "Bakso Pedas": "Pedas", "Bakso Jumbo": "Jumbo",
                  "Bakso Keju": "Keju", "Bakso Sapi": "Sapi",
                  "Pop Ice Strawberry Leci": "Pop Ice",
                  "Bakso Bakar": "Bakar", "Bakso Bola": "Bola"}
        menu = tuple((pendek.get(labels.get(sg, sg), labels.get(sg, sg)),
                      tampil.get(sg, 0)) for sg in slugs)
        with _chat_status_lock:
            fans = tuple((str(f.get("username") or f.get("name") or "")[:12],
                          int(f.get("points") or 0))
                         for f in (CHAT_STATUS.get("top_fans") or [])[:3])
        antre = self._waiting_count()
        all_menu = tuple((lab, tampil.get(sg, 0))
                           for sg, lab, _p in MENU_ITEMS)
        key = (page, menu, all_menu, fans, self.level,
               self.served, antre, Scene._qr_sprite is not None)
        if cache and cache[0] == key:
            # Isi tidak berubah: segarkan cap waktu saja, panel
            # RAM lama dipakai terus, tidak render ulang.
            self._chin_cache = (key, now, cache[2])
            return cache[2]
        # Latar dagu statis pre-render RAM sekali seumur proses;
        # render ulang panel hanya menyalinnya (copy), bukan
        # menggambar 320 kotak gradasi lagi.
        bg = getattr(Scene, "_chin_bg", None)
        if bg is None:
            bg = Image.new("RGBA", (720, 1280), (0, 0, 0, 0))
            bd = ImageDraw.Draw(bg)
            for y in range(0, 1280, 4):
                if y >= 80 and y < 1184:
                    continue  # tengah transparan: game full lebar
                c = mix((20, 22, 52), (52, 30, 58), min(1, y / 900))
                bd.rectangle([0, y, 720, y + 4], fill=c)
            Scene._chin_bg = bg
        img = bg.copy()
        d = ImageDraw.Draw(img)
        d.rectangle([0, 0, 720, 80], outline=(245, 176, 65), width=3)
        d.rectangle([0, 1184, 720, 1280], outline=(245, 176, 65), width=3)
        def teks(x, y, txt, size, fill, anchor="la", max_w=300):
            d.text((x, y), txt, font=fit_font(d, txt, size, max_w),
                   fill=fill, anchor=anchor)
        # Dagu atas: judul + menu 8 (2 baris x 4) + QR kanan
        teks(16, 4, f"WARUNG BAKSO — MENU & HARGA  hal {page + 1}/{pages}", 19, (255, 222, 130), max_w=610)
        for i, (lab, harga) in enumerate(menu):
            x = 16 + (i % 4) * 154; y = 30 + (i // 4) * 24
            teks(x, y, lab, 15, (245, 240, 225), max_w=102)
            teks(x + 148, y, fmt_k(harga), 15, (140, 230, 160), "ra", max_w=46)
        spr = Scene._qr_sprite
        if spr is not None:
            qr = spr.resize((72, 72))
            img.paste(qr, (640, 4), qr)
        else:
            teks(676, 14, "SAWERIA", 15, (140, 230, 160), "ma", max_w=84)
            teks(676, 40, "saweria.co/", 11, (235, 232, 220), "ma", max_w=84)
            teks(676, 56, "hozinking", 11, (235, 232, 220), "ma", max_w=84)
        # Dagu bawah: cara pesan | fans | info
        teks(16, 1190, "CARA PESAN", 19, (255, 176, 65), max_w=220)
        teks(16, 1218, 'Ketik 1 = Bakso Biasa', 16, (255, 238, 200), max_w=250)
        teks(16, 1244, 'atau "bakso mercon 2" langsung!', 16, (235, 232, 220), max_w=250)
        teks(388, 1190, "PENGGEMAR TERATAS", 17, (255, 176, 65), "ma", max_w=180)
        if fans:
            for i, (nama, poin) in enumerate(fans):
                teks(388, 1216 + i * 26, f"{i+1}. {nama} {poin}pt", 15,
                     (255, 222, 130) if i == 0 else (245, 240, 225), "ma", max_w=180)
        else:
            teks(388, 1224, "Chat & pesan jadi nomor 1!", 15, (235, 232, 220), "ma", max_w=180)
        teks(704, 1190, f"Level {self.level} • Buka 24 jam", 17, (255, 222, 130), "ra", max_w=220)
        teks(704, 1218, f"Terlayani {self.served:,}".replace(",", "."), 16, (245, 240, 225), "ra", max_w=220)
        teks(704, 1244, f"Antre {antre} • Like & Subscribe!", 16, (255, 150, 170), "ra", max_w=240)
        # v1.0.170 transisi panel: halaman menu/info berubah
        # dianimasikan fade-slide oleh writer dari panel RAM
        # lama->baru. Angka terlayani/antre saja tidak memicu
        # animasi (berubah tiap ~2 dtk, akan animasi terus dan
        # membakar CPU); halaman/harga/fans/level memicu.
        animate = False  # v1.0.173 dagu statis, tanpa fade seluruh dagu
        self._chin_cache = (key, now, img)
        # Strip RAM ter-cache: komposit per frame tinggal paste
        # 720x80 + 720x96, bukan crop/copy 720x1280 tiap frame.
        Scene._chin_strips = (img.crop((0, 0, 720, 80)),
                              img.crop((0, 1184, 720, 1280)))
        _CHIN_STATE[0] = (img, _CHIN_STATE[0][1] + 1, animate)
        return img


# ---------- anti black screen ----------
# Satu exception render/event tidak boleh mematikan proses: proses
# mati = ffmpeg putus = penonton melihat hitam/buffering selama
# supervisor menghidupkan lagi. Frame bagus terakhir dipakai ulang,
# cache yang mungkin rusak dibuang, error dicatat terbatas.
_LAST_GOOD_FRAME = None
_LAST_GOOD_BYTES = None
_BLACK_CHECK_AT = [0.0]  # v1.0.84: cek hitam maks 1x/detik, bukan tiap frame
_LAST_BLACK = [0]  # v1.0.100: hasil cek hitam terakhir, dipakai status (tidak scan ulang)
_RENDER_ERROR_AT = 0.0
_EVENT_ERROR_AT = 0.0
_LAST_UNIQUE_AT = [time.monotonic()]  # frame unik terakhir berhasil dirender
_EGRESS_HEALTH = {"speed": -1.0, "write_max_ms": 0.0, "unik_per_detik": -1.0, "slave_fails_60": 0, "bitrate_kbps": 0}
_RENDER_FAIL_STREAK = [0]
_PACER_REF = [None]
def _emergency_frame(t=0.0):
    img = Image.new("RGB", (OUT_W, OUT_H), (24, 32, 72))
    d = ImageDraw.Draw(img)
    cy = OUT_H // 2
    d.rounded_rectangle([60, cy - 170, OUT_W - 60, cy + 170], 36,
                        fill=(255, 176, 65), outline=(255, 240, 200), width=6)
    d.text((OUT_W // 2, cy - 50), "WARUNG BAKSO", font=F_TITLE,
           fill=(70, 36, 16), anchor="mm")
    d.text((OUT_W // 2, cy + 30), "Live tetap jalan,", font=F_MED,
           fill=(70, 36, 16), anchor="mm")
    d.text((OUT_W // 2, cy + 80), "gambar sedang dipulihkan…", font=F_MED,
           fill=(70, 36, 16), anchor="mm")
    # Titik bergerak: frame darurat tidak boleh terlihat freeze.
    for i in range(3):
        cx = OUT_W // 2 + (i - 1) * 56
        r = 14 + int(8 * (0.5 + 0.5 * math.sin(t * 6 - i * 1.1)))
        d.ellipse([cx - r, cy + 130 - r, cx + r, cy + 130 + r], fill=(70, 36, 16))
    return img
def _frame_is_black(img):
    try:
        # reduce() = rata-rata kotak di C, jauh lebih murah daripada
        # resize BICUBIC penuh + getdata tiap frame (terukur ~7ms
        # per frame di audit ramai, seperlima anggaran 30fps).
        small = (img if img.mode == "RGB" else img.convert("RGB")).reduce(20)
        hist = small.histogram()
        total = small.width * small.height
        mean = sum(i % 256 * n for i, n in enumerate(hist)) / (total * 3)
        return mean < 8
    except Exception:
        return True
def _write_bakso_status(img, ffmpeg_frame):
    # Denyut keluaran untuk pengaman panel v1.0.81: supervisor
    # membacanya tiap ~5 detik; basi/hitam/frame ffmpeg macet =
    # Warung Bakso direstart bersih, layar hitam tidak menetap.
    try:
        path = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                            ".bakso-status.json")
        tmp = path + ".tmp"
        with open(tmp, "w") as f:
            json.dump({"ts": time.time(),
                       "black": _LAST_BLACK[0],  # v1.0.100: pakai hasil cek _safe_draw, bukan scan full-frame lagi
                       "ffmpeg_frame": int(ffmpeg_frame),
                       "session_version": SESSION_VERSION, "kanvas": "portrait-full-720x1280",
                       "pid": os.getpid(),
                       "unique_age_ms": int((time.monotonic()
                                             - _LAST_UNIQUE_AT[0]) * 1000),
                       "render_fail_streak": _RENDER_FAIL_STREAK[0],
                       "pacer_sent": (_PACER_REF[0].sent
                                      if _PACER_REF[0] else -1),
                       "pacer_duplicated": (_PACER_REF[0].duplicated
                                            if _PACER_REF[0] else -1),
                       "pacer_skipped": (_PACER_REF[0].skipped
                                         if _PACER_REF[0] else -1),
                       "egress_speed": _EGRESS_HEALTH["speed"],
                       "egress_write_max_ms": _EGRESS_HEALTH["write_max_ms"],
                       "egress_unik_per_detik": _EGRESS_HEALTH["unik_per_detik"],
                       "egress_slave_fails_60": _EGRESS_HEALTH["slave_fails_60"],
                       "egress_bitrate_kbps": _EGRESS_HEALTH["bitrate_kbps"],
                       "pasar_bahan": {"basis":"Jakarta internal","sumber":HARGA_STATE["sumber"],"versi":HARGA_STATE["version"],"at":PASAR_CACHE["at"],"bahan":PASAR_CACHE["bahan"],"margin":PASAR_CACHE["margin"],"kunci_manual":sorted(MENU_PRICE_LOCKS)},
                       "viewers_youtube": (CHAT_STATUS.get("viewers_youtube")
                                           if time.time() - (CHAT_STATUS.get("viewers_youtube_at") or 0) <= 45 else -1),
                       "viewers_tiktok": (CHAT_STATUS.get("viewers_tiktok")
                                          if time.time() - (CHAT_STATUS.get("viewers_tiktok_at") or 0) <= 45 else -1)}, f)
        os.replace(tmp, path)
    except Exception:
        pass
def _safe_draw(scene, t):
    global _LAST_GOOD_FRAME, _LAST_GOOD_BYTES, _RENDER_ERROR_AT
    try:
        img = scene.draw(t)
        if img.size != (OUT_W, OUT_H):
            img = img.convert("RGB").resize((OUT_W, OUT_H))
        elif img.mode != "RGB":
            img = img.convert("RGB")
        _now_bc = time.monotonic()
        if _now_bc - _BLACK_CHECK_AT[0] >= 1.0:
            _BLACK_CHECK_AT[0] = _now_bc
            _LAST_BLACK[0] = 1 if _frame_is_black(img) else 0
            if _LAST_BLACK[0]:
                raise RuntimeError("frame render hitam")
        img = _apply_update_transition(img, t)
        _LAST_UNIQUE_AT[0] = time.monotonic()
        _RENDER_FAIL_STREAK[0] = 0
        _LAST_GOOD_FRAME = img
        _LAST_GOOD_BYTES = img.tobytes()
        return img
    except Exception as e:
        _RENDER_FAIL_STREAK[0] += 1
        now = time.monotonic()
        if now - _RENDER_ERROR_AT > 10:
            _RENDER_ERROR_AT = now
            print(f"anti-black: render gagal ({type(e).__name__}: {e}); "
                  "frame bagus terakhir tetap dikirim, live tidak mati.",
                  flush=True)
        try:
            scene._static_img = None; scene.bg = None
        except Exception:
            pass
        # Gagal sesaat: frame bagus terakhir. Gagal beruntun >1
        # detik: frame darurat BERANIMASI, bukan freeze diam.
        if _LAST_GOOD_FRAME is not None and _RENDER_FAIL_STREAK[0] <= FPS:
            return _LAST_GOOD_FRAME
        img = _emergency_frame(t)
        _LAST_GOOD_FRAME = img; _LAST_GOOD_BYTES = img.tobytes()
        return img
_EVENT_AGE_LOG_AT = 0.0
def _safe_handle(scene, ev, t):
    global _EVENT_ERROR_AT, _EVENT_AGE_LOG_AT
    # v1.0.139: umur event dari pembaca chat/panel sampai
    # benar-benar ditangani Scene. Dicatat ke status; log
    # hanya bila >1 detik dan maks sekali/10 detik.
    try:
        queued_at = float((ev or {}).get("_queued_at") or 0)
    except (TypeError, ValueError, AttributeError):
        queued_at = 0
    if queued_at:
        age_ms = max(0, int(round((time.monotonic() - queued_at) * 1000)))
        with _chat_status_lock:
            CHAT_STATUS["event_age_ms"] = age_ms
            CHAT_STATUS["event_age_max_ms"] = max(
                int(CHAT_STATUS.get("event_age_max_ms") or 0), age_ms)
            CHAT_STATUS["event_queue"] = events.qsize()
        now = time.monotonic()
        if age_ms > 1000 and now - _EVENT_AGE_LOG_AT > 10:
            _EVENT_AGE_LOG_AT = now
            print(f"delay event {(ev or {}).get('kind', '?')} "
                  f"{age_ms}ms di antrean game "
                  f"(isi antrean {events.qsize()}); target total "
                  f"{DELAY_TARGET_DETIK:.0f} detik.", flush=True)
    try:
        scene.handle(ev, t)
    except Exception as e:
        now = time.monotonic()
        if now - _EVENT_ERROR_AT > 10:
            _EVENT_ERROR_AT = now
            print(f"anti-black: event chat gagal ({type(e).__name__}: {e}); "
                  "event dilewati, live tetap jalan.", flush=True)


# ---------- transisi animasi saat update game ----------
# Hot-reload mengganti scene di antara dua frame: tanpa transisi
# penonton melihat gambar lompat mendadak. Frame bagus terakhir
# (scene lama) di-crossfade ke scene baru selama 1,4 detik dengan
# sapuan cahaya + pil "Warung diperbarui", state/pelanggan lanjut.
_UPDATE_TRANSITION = None  # (frame_lama, t_mulai)
def _apply_update_transition(img, t):
    global _UPDATE_TRANSITION
    if _UPDATE_TRANSITION is None:
        return img
    old, t0 = _UPDATE_TRANSITION
    frac = (t - t0) / 1.4
    if frac >= 1.0 or old is None or old.size != img.size:
        _UPDATE_TRANSITION = None
        return img
    k = ease(frac)
    out = Image.blend(old, img, k)
    d = ImageDraw.Draw(out, "RGBA")
    # Sapuan cahaya emas melintasi layar mengikuti progres.
    sx = lerp(-160, OUT_W + 160, k)
    for i in range(5):
        a = int(45 * (1 - i / 5) * math.sin(math.pi * clamp01(frac)))
        d.polygon([(sx - i * 26, 0), (sx + 60 - i * 26, 0),
                   (sx - 140 - i * 26, OUT_H), (sx - 200 - i * 26, OUT_H)],
                  fill=(255, 220, 120, a))
    # Pil pemberitahuan meluncur turun lalu memudar di akhir.
    slide = ease(min(1.0, frac / 0.25))
    fade = 1.0 - ease(max(0.0, (frac - 0.75) / 0.25))
    py = lerp(556, 600, slide)
    alpha = int(235 * fade)
    if alpha > 8:
        d.rounded_rectangle([OUT_W // 2 - 190, py - 30,
                             OUT_W // 2 + 190, py + 30], 30,
                            fill=(14, 16, 34, alpha),
                            outline=(255, 205, 90, alpha), width=3)
        d.text((OUT_W // 2, py), "\u2605 Warung diperbarui \u2605",
               font=F_MED, fill=(255, 238, 200, alpha), anchor="mm")
    return out

# ---------- hot-reload kode game (full auto sesudah update panel) ----------
# Panel auto-update menulis main.py baru atomik. Game yang sedang live
# mendeteksinya, memuat kode baru di proses yang sama, memindahkan state
# (pelanggan/uang/level/antrean/TTS/audio) dan mengganti scene di antara
# dua frame. ffmpeg/RTMP tidak disentuh: penonton tidak melihat putus.
# Gagal muat/render uji -> kode lama lanjut, panel restart sebagai cadangan.
_CODE_PATH = os.path.abspath(__file__)
def _code_hash(path=_CODE_PATH):
    try:
        with open(path, "rb") as f: return hashlib.sha256(f.read()).hexdigest()
    except OSError:
        return ""
_CODE_HASH = _code_hash()
_CODE_FAILED = ""
_CODE_STAT = None
try:
    _st0 = os.stat(_CODE_PATH); _CODE_STAT = (_st0.st_mtime_ns, _st0.st_size)
except OSError:
    pass
def _write_code_ack(h):
    try:
        with open(os.path.join(os.path.dirname(_CODE_PATH), ".bakso-code-ack"), "w") as f:
            f.write(h)
    except OSError:
        pass
def _try_hot_reload(scene, t):
    """Return scene baru bila main.py berubah dan lulus render uji."""
    global _CODE_HASH, _CODE_FAILED, _UPDATE_TRANSITION, _CODE_STAT
    # v1.0.93: jangan baca+hash 400KB tiap detik di tengah live;
    # mtime_ns+ukuran berubah dulu baru hash dihitung.
    try:
        _st = os.stat(_CODE_PATH); _stat = (_st.st_mtime_ns, _st.st_size)
    except OSError:
        return scene
    if _stat == _CODE_STAT:
        return scene
    _CODE_STAT = _stat
    h = _code_hash()
    if not h or h == _CODE_HASH or h == _CODE_FAILED:
        return scene
    try:
        if audio is not None and not hasattr(audio, "duck_gain"):
            raise RuntimeError("mixer audio lama tanpa ducking; "
                               "restart game sekali supaya mixer baru aktif")
        spec = importlib.util.spec_from_file_location("warung_bakso_baru", _CODE_PATH)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        if getattr(mod, "SESSION_VERSION", 1) != SESSION_VERSION:
            raise RuntimeError("kode sesi/pacing berubah; restart game sekali supaya sesi baru benar-benar aktif")
        if SAWERIA_QR_URL and not mod.SAWERIA_QR_URL:
            mod.SAWERIA_QR_URL = SAWERIA_QR_URL
        mod._resolve_saweria_qr()
        # Infrastruktur hidup diteruskan: audio/ffmpeg, antrean event dari
        # thread chat+HTTP lama, agregat, dan worker TTS tunggal.
        mod.audio = audio; mod.events = events
        # Harga terkini (panel/chat pemilik) + menu dinamis diteruskan:
        # modul baru membaca env lama, tanpa ini hot-reload mengembalikan
        # harga ke nilai saat game start.
        mod.apply_menu_prices(dict(MENU_PRICES))
        mod.restore_dynamic_menus(dict(DYNAMIC_MENUS))
        # Status Bot Chat live diteruskan apa adanya (v1.0.101/T18):
        # modul baru membaca env saat game start, jadi tanpa ini bot
        # yang dinyalakan/dimatikan dari panel sesudah start akan
        # balik ke env lama sesudah hot-reload. Default mati tetap
        # mati -- ini hanya meneruskan keadaan sekarang, tidak pernah
        # menghidupkan bot sendiri. custom disalin supaya modul lama
        # dan baru tidak berbagi dict yang sama.
        mod.BOT.update(BOT)
        mod.BOT["custom"] = dict(BOT.get("custom") or {})
        mod._PREVIEW = _PREVIEW  # handler pratinjau lama tetap dapat frame baru
        mod._agg = _agg; mod._agg_lock = _agg_lock
        mod._TTS_QUEUE = _TTS_QUEUE; mod._TTS_PENDING = _TTS_PENDING
        mod._TTS_READY = _TTS_READY; mod._TTS_BELL_AT = _TTS_BELL_AT
        # v1.0.104: status chat/penonton diteruskan ke modul baru;
        # tanpa ini hook penonton membaca dict kosong sesudah
        # hot-reload sementara thread lama mengupdate dict lama.
        mod.CHAT_STATUS = CHAT_STATUS
        mod._chat_status_lock = _chat_status_lock
        mod._TTS_LOCK = _TTS_LOCK; mod._TTS_OVERFLOW = _TTS_OVERFLOW
        mod._TTS_WORKER_STARTED = _TTS_WORKER_STARTED
        mod._TTS_CACHE = _TTS_CACHE
        new = mod.Scene()            # atribut baru versi ini terisi default
        state = dict(scene.__dict__) # state hidup menang atas default
        new.__dict__.update(state)
        # Cache layer/latar dipertahankan bila ukuran kanvas sama: tidak
        # ada stutter render ulang sesudah hot-reload. Beda ukuran -> buang.
        if new.bg is not None and new.bg.size != (CANVAS_W, CANVAS_H):
            new.bg = None; new._static_img = None; new._layer_bytes = 0
        new._event_prewarmed = None
        frame = new.draw(t)          # render uji sebelum tukar
        assert frame.size == (OUT_W, OUT_H), frame.size
        assert not _frame_is_black(frame), "frame uji hot-reload hitam"
    except Exception as e:
        _CODE_FAILED = h
        # Ack gagal eksplisit: panel tahu kode lama sengaja dipertahankan
        # dan TIDAK me-restart game/live hanya karena update gagal muat.
        _write_code_ack(f"gagal:{h}")
        print(f"hot-reload game gagal ({e}); kode lama lanjut, "
              "live tidak direstart.", flush=True)
        return scene
    _CODE_HASH = h; _CODE_FAILED = ""
    _write_code_ack(h)
    if _LAST_GOOD_FRAME is not None:
        _UPDATE_TRANSITION = (_LAST_GOOD_FRAME.copy(), t)
    print("hot-reload: game versi baru tampil di live tanpa restart, "
          "state dilanjutkan.", flush=True)
    return new

# ---------- ffmpeg ----------
_FPS_MODE = None
def _fps_mode_opt():
    # ffmpeg >= 7 membuang -vsync (diganti -fps_mode); ffmpeg lama sebaliknya.
    global _FPS_MODE
    if _FPS_MODE is None:
        try:
            out = subprocess.run(["ffmpeg", "-version"], capture_output=True,
                                 text=True, timeout=10).stdout
            major = int(out.split("version")[1].strip().split(".")[0].split("-")[0])
        except Exception:
            major = 0
        _FPS_MODE = "-fps_mode" if major >= 7 else "-vsync"
    return _FPS_MODE

# ---------- satu instance + bersih-bersih yatim ----------
_LOCK_FD = None
def acquire_single_instance():
    """Kunci file eksklusif: instance kedua langsung keluar, tidak berebut
    port event/stream key dengan instance yang sedang live."""
    global _LOCK_FD
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), ".warung-bakso.lock")
    try:
        _LOCK_FD = open(path, "a+")
        fcntl.flock(_LOCK_FD, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except (BlockingIOError, OSError):
        print("Warung Bakso sudah jalan (kunci satu instance dipegang proses lain); "
              "instance ini keluar.", flush=True)
        return False
    _LOCK_FD.seek(0); _LOCK_FD.truncate(); _LOCK_FD.write(str(os.getpid())); _LOCK_FD.flush()
    return True

def cleanup_orphans():
    """Bersihkan sisa proses lama sebelum start: ffmpeg yatim ke RTMP
    YouTube dan python main.py folder ini dari instance lama (sebelum ada
    kunci file). Cmdline ffmpeg mengandung stream key: hanya dicocokkan,
    tidak pernah dicatat."""
    here = os.path.dirname(os.path.abspath(__file__))
    me = os.getpid()
    # Leluhur sendiri (sh induk dari panel) cmdline-nya mengandung
    # "python3 main.py" dan cwd folder ini: jangan pernah dibunuh,
    # panel akan mengira aplikasi berhenti.
    ancestors = set()
    pid = me
    for _ in range(10):
        try:
            with open(f"/proc/{pid}/stat") as f:
                pid = int(f.read().rsplit(") ", 1)[1].split()[1])
        except Exception:
            break
        if pid <= 1:
            break
        ancestors.add(pid)
    targets = []
    try:
        names = os.listdir("/proc")
    except OSError:
        return
    for name in names:
        if not name.isdigit():
            continue
        pid = int(name)
        if pid == me or pid in ancestors:
            continue
        try:
            with open(f"/proc/{pid}/cmdline", "rb") as f:
                cmd = f.read().decode("utf-8", "ignore").replace("\0", " ")
        except OSError:
            continue
        if not cmd:
            continue
        # ffmpeg Hujan ASMR (live kedua) sah bersamaan; jangan
        # dibersihkan sebagai yatim bakso. Penanda bukan cuma loop
        # bawaan: playlist unggahan memakai daftar-sumber-hujan.txt
        # + sumber-<id>.mp4 (v1.0.131) dan sumber tunggal lama
        # sumber-live.mp4. Dulu hanya hujan-loop.mp4 yang
        # dikecualikan, jadi start Bakso membunuh Hujan playlist
        # (log Kas 27 Des 2026 20.27: pid 64 dibersihkan, live
        # Hujan putus/buffering dan audio terbaca 0).
        hujan = any(x in cmd for x in ("hujan-loop.mp4",
                    "daftar-sumber-hujan.txt", "sumber-live.mp4",
                    "sumber-"))
        is_ffmpeg = not hujan and "ffmpeg" in cmd and (
            "a.rtmp.youtube.com" in cmd or "tiktokcdn" in cmd
            or ("tee" in cmd and "flv" in cmd))
        is_bakso_py = "main.py" in cmd and "python" in cmd
        if is_bakso_py:
            try:
                is_bakso_py = os.readlink(f"/proc/{pid}/cwd") == here
            except OSError:
                is_bakso_py = here in cmd
        if is_ffmpeg:
            try:
                with open(f"/proc/{pid}/stat") as f:
                    ppid = int(f.read().rsplit(") ", 1)[1].split()[1])
            except Exception:
                ppid = 0
            is_ffmpeg = ppid <= 1 or not os.path.exists(f"/proc/{ppid}")
        if is_ffmpeg or is_bakso_py:
            targets.append(pid)
    if not targets:
        return
    print(f"Membersihkan {len(targets)} proses yatim lama (pid {targets}) sebelum start.",
          flush=True)
    for pid in targets:
        try: os.kill(pid, signal.SIGTERM)
        except OSError: pass
    time.sleep(0.8)
    for pid in targets:
        if os.path.exists(f"/proc/{pid}"):
            try: os.kill(pid, signal.SIGKILL)
            except OSError: pass

class AdaptiveBitrate:
    """Bitrate adaptif anti-buffering, prioritas STABIL di atas tajam.

    Audit buffering: mulai 3500k lalu dicatat naik ke 4500k untuk sesi
    berikutnya membuat uplink sandbox (teramati ~3,3Mbps keluar) jenuh;
    VBV 0,25 dtk + keyframe 1 dtk + rtmp_buffer 100ms membuat ledakan
    paket; dan tiap penurunan me-restart ffmpeg = celah ingest =
    buffering di penonton. Sekarang: mulai & maksimal 2800k, tetapi
    bitrate web diturunkan 850k -> 550k supaya total RTMP+web+audio
    tetap ~3,49Mbps seperti sebelumnya, TIDAK pernah naik, turun
    hanya bila speed benar-benar tidak berkelanjutan: <0,8x sepuluh
    statistik berturut (10 dtk) atau <0,6x tiga berturut. Audit
    v1.0.57: restart ffmpeg untuk speed rendah sesaat justru membuat
    celah hitam di penonton, jadi ambangnya diperketat; jeda 30 dtk
    antar penurunan supaya restart tidak beruntun."""
    # v1.0.118: 1600k untuk 720x1280/20fps itu ujung bawah
    # rekomendasi YouTube (720p: 1500-4000k) dan terlihat lunak/
    # berblok saat ramai. Satu tujuan naik ke 2200k (total keluar
    # ~2,63Mbps termasuk audio 128k + web 298k, di bawah uplink
    # sandbox teramati ~3,3Mbps). Tiap tujuan tee MENGGANDAKAN
    # egress, jadi bitrate awal turun mengikuti jumlah tujuan
    # supaya multi-key/Telegram tidak menjenuhkan uplink dan
    # membuat semua live buffering: 2 tujuan 1300k (~3,15Mbps),
    # 3+ tujuan 700k. FPS TETAP 20: frame unik terukur Kas
    # ~15/dtk, menaikkan ke 24/30 menambah beban render+encode
    # 20-50% dan gerakan justru makin patah, bukan makin mulus.
    LEVELS = [400, 500, 600, 700, 800, 900, 1000, 1100, 1300, 1600, 1900, 2200, 2500]
    def __init__(self, start_kbps=2200):
        # v1.0.149 egress adaptif: start dari planner panel adalah
        # langit sesi ini. Turun cepat bila write/frame/reconnect
        # memburuk; naik lagi hanya sesudah sehat berkelanjutan
        # dan tidak pernah melewati alokasi awal planner.
        self.cap_idx = min(range(len(self.LEVELS)),
                           key=lambda i: abs(self.LEVELS[i] - start_kbps))
        self.idx = self.cap_idx
        self.low_streak = 0
        self.severe_streak = 0
        self.bad_streak = 0
        self.healthy_since = None
        # v1.0.177 masa tenang dihitung sejak sesi dibuat:
        # dulu -1e18 membuat penurunan pertama langsung
        # restart ffmpeg ~20 dtk sesudah start (log Kas).
        self.last_change = time.monotonic()
        self.pending_reason = ""
        self.preset_idx = 0
        self.cpu_bad_streak = 0
        self.poison_streak = 0
        self.last_preset_change = -1e18
    @property
    def preset(self):
        return ENCODER_PRESETS[self.preset_idx]
    @property
    def kbps(self):
        return self.LEVELS[self.idx]
    MIN_IDX = 3  # lantai 700k: di bawah ini 720x1280 pecah; gangguan nyata ditangani restart/backoff, bukan bitrate 400k
    def force_min(self):
        self.idx = self.MIN_IDX; self.low_streak = 0; self.severe_streak = 0
        self.bad_streak = 0; self.healthy_since = None
    def on_stats(self, speed, now=None, write_max_ms=0.0,
                 unik_per_detik=None, slave_fails_60=0):
        now = time.monotonic() if now is None else now
        # v1.0.151 regresi Kas: unik terbaca 5,7-6,0/dtk padahal
        # statistik sehat 19-20/dtk (delta 2 dtk dibagi 10) lalu
        # bitrate diturunkan berulang. Unik rendah SENDIRI tidak
        # pernah cukup: harus dikuatkan speed/write buruk. Speed
        # >=0,98 + write <=160 + kaki 0 = sehat, tidak diturunkan.
        # v1.0.152 sesi racun log Kas: speed 0,67x, unik 3,4-4,8,
        # fifo recovery gagal/extract_extradata spam, target sudah
        # lantai 700k. Sesi seperti ini tidak dipertahankan:
        # karantina kaki sekunder 30 menit + restart bersih sekali
        # hanya tujuan sehat pertama.
        racun = (speed < 0.9 and unik_per_detik is not None
                 and unik_per_detik < 12 and slave_fails_60 >= 3)
        self.poison_streak = self.poison_streak + 1 if racun else 0
        if self.poison_streak >= 3:
            self.poison_streak = 0
            _KAKI_KARANTINA_SAMPAI[0] = now + 1800
            self.pending_reason = (
                f"sesi racun kaki tee mati (speed {speed:.2f}x unik "
                f"{unik_per_detik:.1f}/dtk kaki_gagal {slave_fails_60}/menit); "
                "pulihkan sesi bersih hanya tujuan sehat, kaki sekunder "
                "dikarantina 30 menit")
            return self.kbps
        # v1.0.177 koreksi diagnosis: write_max adalah write
        # pacer ke pipe stdin ffmpeg (2,76MB/frame), terblokir
        # konsumsi filter/encode CPU -- BUKAN bukti uplink
        # RTMP jenuh. Kaki RTMP macet ditangani fifo drop +
        # recovery dan terbaca sebagai slave_fails, encoder
        # tetap mengonsumsi stdin. Log Kas 28 Des: write
        # 300-1000ms + unik 7-9 + kaki_gagal 0 tetap memicu
        # turun 800k->700k + restart ffmpeg, lalu preset
        # turun + restart lagi; tiap restart = celah ingest
        # = buffering/latency penonton, padahal bitrate
        # 700 vs 800 tidak mengubah biaya encode berarti.
        # Bitrate hanya turun dari bukti egress nyata:
        # kaki gagal berulang, atau speed parah berkelanjutan
        # (severe_streak di bawah). CPU ditangani preset +
        # pangkas kerja filter (komposit dagu RAM v1.0.177).
        buruk = slave_fails_60 >= 3
        sehat = (speed >= 0.98 and write_max_ms <= 160
                 and (unik_per_detik is None or unik_per_detik >= 17)
                 and slave_fails_60 == 0)
        if sehat:
            if self.healthy_since is None:
                self.healthy_since = now
        else:
            self.healthy_since = None
        self.bad_streak = self.bad_streak + 1 if buruk else 0
        self.low_streak = self.low_streak + 1 if speed < 0.85 else 0
        self.severe_streak = self.severe_streak + 1 if speed < 0.6 else 0
        # v1.0.150 pengaman CPU encoder kualitas: hanya sinyal
        # CPU (speed rendah + write/frame unik buruk, tanpa kaki
        # RTMP gagal) yang menurunkan preset. Gangguan jaringan
        # tetap ditangani penurunan bitrate di bawah, bukan
        # mengorbankan ketajaman encoder. Preset tidak naik lagi
        # dalam proses yang sama supaya tidak osilasi/restart.
        # Preset hanya sesudah bitrate di lantai, KECUALI speed
        # parah <0,75x berkelanjutan (log sesi baru Kas 28 Des
        # 12:38: speed 0,49-0,53x di 1000k; menunggu lantai 700k
        # + masa tenang 120 dtk membiarkan buffering berlarut).
        # Koreksi metric 12:41: kuota Altare 1,25 core terpakai
        # +-0,49 core, angka panel lama 0,35/102,7% salah level
        # cgroup. Preset TIDAK diturunkan berdasar metric panel;
        # hanya bukti sesi sendiri (speed/write/unik, kaki sehat).
        cpu_buruk = (speed < 0.9 and slave_fails_60 == 0
                     and write_max_ms > 250
                     and unik_per_detik is not None
                     and unik_per_detik < 10
                     and (self.idx <= self.MIN_IDX or speed < 0.75))
        self.cpu_bad_streak = self.cpu_bad_streak + 1 if cpu_buruk else 0
        # v1.0.177 streak 5 (~10 dtk) bukan 3: restart preset
        # adalah celah ingest, hanya untuk CPU terbukti menetap.
        if (self.preset_idx < len(ENCODER_PRESETS) - 1
                and self.cpu_bad_streak >= 5
                and now - self.last_preset_change >= 60):
            self.preset_idx += 1
            self.last_preset_change = now
            self.last_change = now
            self.cpu_bad_streak = 0; self.bad_streak = 0
            self.low_streak = 0; self.severe_streak = 0
            self.pending_reason = (
                f"kualitas gambar: preset encoder turun ke {self.preset} "
                f"karena CPU tidak kuat (speed {speed:.2f}x "
                f"write_max {write_max_ms:.0f}ms unik "
                f"{unik_per_detik if unik_per_detik is not None else '-'}/dtk), "
                f"bitrate tetap {self.kbps}k")
            return self.kbps
        # Turun satu tingkat hanya gangguan nyata berkelanjutan:
        # 5 statistik buruk berturut (~10 detik) atau speed parah
        # 5 berturut. Masa tenang 120 detik antar penurunan dan
        # lantai 700k supaya restart ffmpeg tidak beruntun.
        if (self.idx > self.MIN_IDX and now - self.last_change >= 120
                and (self.bad_streak >= 5 or self.severe_streak >= 5)):
            self.idx -= 1
            self.last_change = now; self.bad_streak = 0
            self.low_streak = 0; self.severe_streak = 0
            self.pending_reason = (
                f"egress adaptif turun ke {self.kbps}k "
                f"(speed {speed:.2f}x write_max {write_max_ms:.0f}ms "
                f"unik {(f'{unik_per_detik:.1f}' if unik_per_detik is not None else '-')}"
                f"/dtk kaki_gagal {slave_fails_60}/menit)")
            return self.kbps
        # Naik pelan: sehat penuh >=5 menit, satu tingkat,
        # maks alokasi planner awal. Restart sesi oleh pemanggil
        # lewat pending_reason yang sama.
        if (self.idx < self.cap_idx and self.healthy_since is not None
                and now - self.healthy_since >= 300
                and now - self.last_change >= 300):
            self.idx += 1
            self.last_change = now; self.healthy_since = now
            self.pending_reason = (
                f"egress adaptif naik ke {self.kbps}k "
                f"(sehat 5 menit: speed {speed:.2f}x "
                f"write_max {write_max_ms:.0f}ms)")
            return self.kbps
        return None

def restart_delay(consecutive, recent_restarts):
    """Jeda restart ffmpeg maks 2 dtk (0,5/1/2): live tidak boleh
    mati lebih dari 5 detik termasuk waktu start ffmpeg."""
    return min(2.0, 0.5 * (1 << min(consecutive, 2)))

WEB_LIVE_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                            "web-live")
def web_live_kbps(bitrate_kbps):
    """Bitrate video halaman publik 540x960 30fps veryfast: maks
    550k + audio 48k per penonton web. Audit v1.0.64: main naik
    2500k -> 2800k untuk ketajaman YouTube, jadi web turun
    850k -> 550k; total RTMP+web+audio tetap ~3,49Mbps, tidak
    menaikkan beban uplink sandbox. Ikut turun saat adaptif
    anti-buffering menurunkan sesi RTMP."""
    return 250  # v1.0.92: web sekunder 270x480 6fps ultrafast 250k (CPU untuk live utama)

def _prepare_web_live():
    """Siapkan folder HLS publik. Gagal menyiapkan folder hanya
    mematikan live web, tidak boleh menggagalkan RTMP utama."""
    if os.environ.get("BAKSO_WEB_LIVE", "1") == "0":
        return False
    try:
        os.makedirs(WEB_LIVE_DIR, exist_ok=True)
        # Playlist/segmen sesi lama dibuang supaya penonton tidak
        # menerima potongan basi sesudah ffmpeg restart.
        for name in os.listdir(WEB_LIVE_DIR):
            if name == "stream.m3u8" or name == "init.mp4" or (
                    name.startswith("seg_") and name.endswith(".m4s")):
                try: os.remove(os.path.join(WEB_LIVE_DIR, name))
                except OSError: pass
        probe = os.path.join(WEB_LIVE_DIR, ".tulis")
        with open(probe, "wb") as f:
            f.write(b"ok")
        os.remove(probe)
        return True
    except OSError as e:
        print(f"live web publik nonaktif (folder HLS tidak bisa ditulis: {e}); "
              "RTMP utama tetap jalan.", flush=True)
        return False

# ---------- v1.0.161 prototipe pre-render segmen (seperti Hujan) ----------
# BAKSO_PRERENDER=1 + BAKSO_SEGMENT_DIR berisi manifest.json +
# segmen .ts hasil tools/prerender/buat_segmen.py (GitHub Actions/
# manual). Sandbox stream-copy video (-c:v copy), audio mixer
# tetap dinamis (backsound Kas/TTS) di-encode AAC 96k saja.
# Reaksi chat memilih segmen berikutnya di batas segmen (2 dtk,
# jadi reaksi 0-4 dtk termasuk delay platform), BUKAN overlay
# teks bebas. Manifest rusak/segmen hilang = fallback mode lama.
PRERENDER_REAKSI = queue.Queue(maxsize=8)
def prerender_manifest():
    if os.environ.get("BAKSO_PRERENDER", "0") != "1":
        return None
    d = os.environ.get("BAKSO_SEGMENT_DIR", "segmen-bakso").strip()
    try:
        m = json.load(open(os.path.join(d, "manifest.json")))
        if (m.get("lebar"), m.get("tinggi"), m.get("fps")) != (OUT_W, OUT_H, FPS):
            raise ValueError("format segmen tidak cocok 720x1280/20")
        seg = m["segmen"]
        for nama in ("idle", "order", "like", "subscribe"):
            f = os.path.join(d, seg[nama]["file"])
            if os.path.getsize(f) < 10000:
                raise ValueError(f"segmen {nama} kosong")
            seg[nama]["_path"] = f
            seg[nama]["_bytes"] = open(f, "rb").read()  # cache RAM
        m["_dir"] = d
        return m
    except Exception as e:
        print(f"pre-render segmen nonaktif ({e}); fallback render lama.",
              flush=True)
        return None

# v1.0.177: state dagu RAM (img, seq, animate) tetap untuk
# cache; komposit strip dikerjakan PIL di draw(), tidak ada
# writer thread/pipe/transisi ffmpeg lagi (dagu statis
# v1.0.173, harga bergerak tetap lewat tween cache).
_CHIN_STATE = [(None, 0, False)]
def portrait_full_filter(vpts):
    """Kunci portrait full: game native 720x1280 TANPA
    scale/pad/crop/stretch, dagu atas-bawah sudah
    dikomposit strip RAM di PIL (v1.0.177), output selalu
    720x1280 setsar=1. Input: 0=game+dagu, 1=audio.
    scale hanya konversi range/matrix pc->tv bt709 ukuran
    sama; flags=fast_bilinear terukur lokal 62,1 vs 52,8
    fps 1 core (PSNR vs default 34,5dB, beda subsampling
    chroma saja), tanpa overlay/fade/format yuva420p."""
    return (
        f"[0:v]{vpts}"
        "scale=in_range=pc:out_range=tv:out_color_matrix=bt709"
        ":flags=fast_bilinear,format=yuv420p,setsar=1[vout]")

def ffmpeg_cmd_prerender(audio_fd):
    """ffmpeg stream-copy: video segmen TS dari pipe feeder,
    audio mixer PCM dinamis, tee tujuan + HLS copy."""
    cmd = [os.environ.get("FFMPEG_BIN", "ffmpeg"), "-y", "-nostdin",
           "-fflags", "+genpts", "-f", "mpegts", "-i", "pipe:0",  # feeder yang pacing, bukan -re (dobel pacing teruji lambat)
           "-probesize", "32768", "-analyzeduration", "0",
           "-f", "s16le", "-ar", str(SR), "-ac", "1", "-i", f"/dev/fd/{audio_fd}",
           "-nostats", "-progress", "pipe:1", "-stats_period", "1",
           "-map", "0:v", "-map", "1:a", "-c:v", "copy",
           "-c:a", "aac", "-b:a", "96k", "-ar", "44100", "-ac", "2",
           "-af", "aresample=async=1:first_pts=0",
           "-avoid_negative_ts", "make_zero"]
    dests = live_destinations()
    def _esc(u):
        return (u.replace("\\", "\\\\").replace(":", "\\:")
                 .replace("|", "\\|").replace("[", "\\[")
                 .replace("]", "\\]"))
    slaves = [f"[f=flv:rtmp_buffer={RTMP_BUFFER_MS}:tcp_nodelay=1:flush_packets=1:onfail=ignore]{_esc(url)}"
              for _n, url in dests]
    if _prepare_web_live():
        _h = _esc(WEB_LIVE_DIR)
        slaves.append("[f=hls:hls_time=2:hls_list_size=10:hls_delete_threshold=2:"
                      "hls_flags=delete_segments+independent_segments:"
                      "hls_segment_type=fmp4:hls_fmp4_init_filename=init.mp4:"
                      f"hls_segment_filename={_h}/seg_%05d.m4s:onfail=ignore]"
                      f"{_h}/stream.m3u8")
    cmd += ["-flush_packets", "1", "-muxdelay", "0", "-muxpreload", "0",
            "-use_fifo", "1", "-fifo_options",
            f"queue_size={FIFO_QUEUE_PACKETS}:drop_pkts_on_overflow=1:"
            "attempt_recovery=1:recover_any_error=1:"
            "max_recovery_attempts=100:recovery_wait_time=30:"
            "restart_with_keyframe=1", "-f", "tee", "|".join(slaves)]
    return cmd

class SegmentFeeder:
    """Tulis segmen TS dari RAM ke ffmpeg, pacing durasi segmen.
    Pilihan segmen berikutnya dari antrean reaksi chat."""
    def __init__(self, stream, manifest):
        self.stream, self.m = stream, manifest
        self.stop = False
        self.segmen_terkirim = 0
        self.terakhir = "idle"
    def run(self):
        while not self.stop:
            try:
                nama = PRERENDER_REAKSI.get_nowait()
            except queue.Empty:
                nama = "idle"
            if nama not in self.m["segmen"]:
                nama = "idle"
            seg = self.m["segmen"][nama]
            data, dur = seg["_bytes"], float(seg.get("durasi_detik", 2.0))
            self.terakhir = nama
            t0 = time.monotonic()
            try:
                # Chunked pacing: jangan burst 300KB seketika.
                n = max(1, len(data) // 65536)
                for i in range(n + 1):
                    if self.stop:
                        return
                    self.stream.write(data[i * 65536:(i + 1) * 65536])
                    self.stream.flush()
                    sisa = t0 + dur * (i + 1) / (n + 1) - time.monotonic()
                    if sisa > 0:
                        time.sleep(min(sisa, 0.25))
            except (BrokenPipeError, OSError):
                return
            self.segmen_terkirim += 1
            sisa = t0 + dur - time.monotonic()
            if sisa > 0:
                time.sleep(sisa)


def ffmpeg_cmd(live, audio_fd, bitrate_kbps=1600, sync_start=None,
               encoder_preset="superfast", chin_fd=None):
    # v1.0.177 dagu wajib ada di frame PIL (komposit strip
    # RAM); chin_fd lama diabaikan, tidak ada pipe overlay.
    _ = chin_fd
    # v1.0.92 pacing mulus 20fps: pacer mengirim TIAP slot absolut
    # 1/20 detik (frame unik, atau duplikat frame terakhir bila render
    # belum menghasilkan unik) sehingga gerakan terkuantisasi merata
    # di grid 20fps. PTS video = RTCTIME dikuantisasi ke slot
    # terdekat (offset 20ms mengompensasi jitter tiba pipe/filter):
    # jitter sub-slot tidak lagi membuat fps filter menduplikat/
    # membuang frame tidak merata, tetapi bila pacer benar-benar
    # tertinggal (write terblokir encode), PTS melompat mengikuti
    # jam dinding dan fps mengisi slot kosong -- media time selalu
    # = waktu nyata, speed 1,00x, live tidak tertinggal/putus.
    # Audio TANPA asetpts RTCTIME: PTS dari jumlah sampel kontinu
    # (mixer sudah pacing wallclock); timestamp waktu-tiba lama
    # membuat celah/tumpuk sampel = suara patah-patah.
    if sync_start is None:
        sync_start = time.time()
    # v1.0.94: ekspresi lama floor(...)/20/TB turun 1 slot pada
    # ~1/3 frame (float k/20/0.05 = k-epsilon lalu tertruncasi),
    # fps filter membuang frame unik + menduplikat frame lain.
    # PTS mengikuti hitungan CFR mulus PREV_OUTPTS+1, hanya
    # melompat ke slot jam dinding bila tertinggal >=1 slot
    # (v1.0.96: ambang lama >=2 membuat rentetan ngebut lalu
    # freeze 150-200ms; ambang 1 = freeze lebih pendek, lag
    # A/V <=1 slot, drift nol), +0,5 tick anti-truncasi.
    # TB input = 1/FPS.
    # v1.0.100: slot dari T (timestamp input wallclock, dicap
    # demux saat frame dibaca dari pacer), BUKAN RTCTIME yang
    # dicap saat filter memproses frame. Bila encode/filter
    # stall, frame unik mengantre di dalam ffmpeg; sesudah
    # stall mereka diproses burst dan RTCTIME memberi cap
    # waktu burst yang sama -> PREV_OUTPTS+1 berurutan ->
    # isi gerakan beberapa detik terkompresi jadi cepat
    # sendiri ~1 detik (Kas 27 Des 2026, v1.0.96 masih parah).
    # T mempertahankan jarak slot asli antar frame unik;
    # kekosongan tetap diisi CFR, A/V tetap sinkron karena
    # frame pertama (seed pacer) dan sampel audio pertama
    # sama-sama mulai di titik sync sesi.
    _wall = f"floor((T+0.02)*{FPS})"
    vpts = (f"setpts='(if(isnan(PREV_OUTPTS),{_wall},"
            f"if(gte({_wall}-(PREV_OUTPTS+1),1),"
            f"min({_wall},PREV_OUTPTS+3),PREV_OUTPTS+1))"
            f"+0.5)/{FPS}/TB',") if live else ""
    # v1.0.100 clamp lompatan maks 3 slot (150ms) per unik:
    # pacer terblokir 1 dtk tidak lagi melahirkan ~19 duplikat
    # CFR seketika yang tiba di penonton sebagai 1 dtk media
    # dalam <100ms (freeze lalu cepat sendiri). PTS mengejar
    # jam dinding bertahap; lag A/V sesaat menyusut, bukan
    # burst. Teruji harness FLV: maks 3 tag/20ms sesudah stall
    # 1 dtk, sebelumnya 13 tag/20ms (20 tag/100ms).
    apts = ""
    # v1.0.94: input raw parameternya sudah diketahui; probing
    # lama menunda frame pertama dan menggeser offset A/V tiap
    # start sesi. probesize kecil + analyzeduration 0.
    cmd = [os.environ.get("FFMPEG_BIN", "ffmpeg"), "-y", "-nostdin",
           "-probesize", "32768", "-analyzeduration", "0"]
    if live:
        # Cap timestamp video saat demux membaca frame (lihat
        # vpts di atas). Hanya input video; audio tetap PTS
        # jumlah sampel kontinu. Demo pratinjau tidak memakai
        # ini (frame ditulis langsung, PTS hitungan frame).
        # WAJIB -framerate, bukan -r: dengan -r input rawvideo
        # memberi PTS hitungan frame dan wallclock diabaikan
        # (teruji lokal: stall 1 dtk terkompresi, durasi video
        # 2 dtk; dengan -framerate durasi 3 dtk benar).
        cmd += ["-use_wallclock_as_timestamps", "1"]
    cmd += ["-f", "rawvideo", "-pix_fmt", "rgb24",
            "-s", f"{OUT_W}x{OUT_H}",
            "-framerate" if live else "-r", str(FPS), "-i", "-"]
    # Musik + efek + TTS sudah dicampur mixer Python dengan ducking;
    # ffmpeg cukup satu input PCM, dipakai RTMP dan live web.
    cmd += ["-probesize", "32768", "-analyzeduration", "0",
            "-f", "s16le", "-ar", str(SR), "-ac", "1", "-i", f"/dev/fd/{audio_fd}"]
    # v1.0.177 tidak ada input dagu kedua: menu/QR/fans
    # sudah terkomposit di frame game oleh PIL.
    web = live and _prepare_web_live()
    # v1.0.154 SATU encode utama: HLS web publik bukan encode
    # kedua lagi (dulu split + scale 270x480/6fps + libx264
    # ultrafast + AAC 48k selalu jalan walau tidak ada penonton
    # web, mencuri CPU kuota efektif 0,35 core dari live utama).
    # Sekarang paket H.264/AAC hasil encode utama disalin tee
    # ke slave HLS fMP4 (teruji lokal ffmpeg: playlist+init+
    # segmen jadi dari tee yang sama). setsar=1 tetap eksplisit.
    main_video = "0:v"
    # Statistik lewat -progress pipe:1 (key=value, newline, flush
    # berkala). Statistik stderr lama (-stats) memakai \r tanpa
    # newline, jadi iterasi baris Python tidak pernah membacanya
    # sampai ffmpeg mati -> watchdog mengira stall.
    cmd += ["-nostats", "-progress", "pipe:1", "-stats_period", "1"]
    # Keluaran utama RTMP v1.0.139 profil delay maks 3 detik,
    # v1.0.150 preset veryfast (fallback superfast/ultrafast)
    # + tune animation + AQ2 + profile High, bframes=0,
    # rc-lookahead=0, sync-lookahead=0 (tidak ada reorder/
    # lookahead encoder), keyframe/GOP 1 detik, VBV 1,0 detik.
    # GOP 1 detik memberi YouTube titik potong segmen lebih
    # rapat untuk Ultra-low latency; VBV lebih pendek membatasi
    # antrean rate-control, maxrate tetap = bitrate total
    # egress v1.0.137 sehingga puncak jaringan tidak naik.
    cmd += ["-filter_threads", "1", "-filter_complex",
            portrait_full_filter(vpts)]
    main_video = "[vout]"
    cmd += ["-map", main_video, "-map", "1:a",
            "-c:v", "libx264", "-preset", encoder_preset, "-tune", "animation",  # v1.0.150: veryfast/AQ2 jauh lebih tajam pada bitrate sama; fallback CPU adaptif
            "-pix_fmt", "yuv420p", "-profile:v", "high",
            "-color_primaries", "bt709", "-color_trc", "bt709",
            "-colorspace", "bt709", "-color_range", "tv",
            "-b:v", f"{bitrate_kbps}k",
            "-maxrate", f"{bitrate_kbps}k",
            # v1.0.139 VBV 1,0 detik + GOP 1 detik. Tradeoff:
            # keyframe lebih sering memakai bitrate, tetapi
            # bitrate total tidak dinaikkan; render/fps tetap.
            "-bufsize", f"{int(bitrate_kbps * VBV_DETIK)}k", "-threads", "1",  # v1.0.92: 1 thread lebih cepat di 1,25 core (tanpa overhead frame-threading)
            "-g", str(KEYFRAME_DETIK * FPS),
            "-keyint_min", str(KEYFRAME_DETIK * FPS),
            "-sc_threshold", "0",
            "-x264-params",
            f"force-cfr=1:keyint={KEYFRAME_DETIK * FPS}"
            f":min-keyint={KEYFRAME_DETIK * FPS}"
            ":bframes=0:rc-lookahead=0:sync-lookahead=0:"
            + ENCODER_X264_PARAMS,
            _fps_mode_opt(), "cfr", "-r", str(FPS),
            "-c:a", "aac", "-b:a", "96k", "-ar", "44100", "-ac", "2",  # v1.0.156: audio Bakso 96k (Hujan tetap 128k)
            "-af", f"{apts}aresample=async=1:first_pts=0"]
    if not live:
        cmd += ["-shortest", "pratinjau.mp4"]
        return cmd
    dests = live_destinations()
    # v1.0.122 live tahan putus sesaat: SEMUA tujuan, termasuk
    # tunggal (YouTube saja), lewat tee + fifo recovery. Dulu
    # tujuan tunggal FLV langsung: RTMP putus = ffmpeg mati =
    # sesi restart. Sekarang kaki yang putus menyambung ulang
    # sendiri tiap 1 detik ke server+key YANG SAMA (recover
    # semua error, percobaan besar) tanpa membunuh render/game;
    # dipasangkan setting YouTube auto-stop MATI supaya siaran
    # yang sama tetap terbuka dan lanjut, bukan live baru.
    # Satu encode utama, tee menyalin ke semua tujuan aktif;
    # onfail=ignore + fifo drop: satu tujuan menolak/macet
    # tidak menjatuhkan tujuan lain.
    def _esc(u):
        return (u.replace("\\", "\\\\").replace(":", "\\:")
                 .replace("|", "\\|").replace("[", "\\[")
                 .replace("]", "\\]"))
    slave_list = [
        f"[f=flv:rtmp_buffer={RTMP_BUFFER_MS}:tcp_nodelay=1:flush_packets=1:"  # muxdelay/muxpreload BUKAN opsi slave tee (ffmpeg menolak, teruji lokal)
        f"onfail=ignore]"
        f"{_esc(url)}" for name, url in dests]
    if web:
        # Slave HLS dari paket encode utama yang sama (copy,
        # tanpa libx264 kedua). onfail=ignore: folder/segmen
        # HLS gagal tidak menjatuhkan RTMP utama.
        _hls_dir = _esc(WEB_LIVE_DIR)
        slave_list.append(
            "[f=hls:hls_time=2:hls_list_size=10:"
            "hls_delete_threshold=2:"
            "hls_flags=delete_segments+independent_segments:"
            "hls_segment_type=fmp4:"
            "hls_fmp4_init_filename=init.mp4:"
            f"hls_segment_filename={_hls_dir}/seg_%05d.m4s:"
            "onfail=ignore]"
            f"{_hls_dir}/stream.m3u8")
        print("live web publik: HLS fMP4 dari encode utama "
              "(tee-copy, tanpa encode kedua) di /live.",
              flush=True)
    slaves = "|".join(slave_list)
    # v1.0.139: fifo 30 paket. Pada 20 video + ~43 audio
    # paket/detik, antrean penuh mewakili maks ~0,48 detik
    # media (dulu 90 paket ~1,43 detik). Overflow tetap drop
    # paket, bukan memblokir encoder/render; recovery 0,5
    # detik dan restart menunggu keyframe berikutnya (<=1 dtk).
    cmd += ["-flush_packets", "1", "-muxdelay", "0",
            "-muxpreload", "0", "-use_fifo", "1",
            "-fifo_options",
            f"queue_size={FIFO_QUEUE_PACKETS}:drop_pkts_on_overflow=1:"
            "attempt_recovery=1:recover_any_error=1:"
            "max_recovery_attempts=100:recovery_wait_time=30:"
            "restart_with_keyframe=1",
            "-f", "tee", slaves]
    return cmd

class FramePacer:
    """Penulis frame tiap slot absolut 20fps, tersinkron jam dinding.

    v1.0.96 (log Kas v1.0.95: pacer hanya terkirim 74% slot,
    duplikat + slot_terlewat naik terus, gerakan delay lalu
    ngebut): duplikat TIDAK lagi dikirim lewat pipe. Dulu slot
    berisi duplikat frame terakhir memakan write 2,76MB + scale
    + encode yang sama mahalnya dengan frame unik, menunda unik
    berikutnya; padahal CFR ffmpeg mengisi kekosongan sesudah
    filter jauh lebih murah. Sekarang pacer hanya mengirim frame
    unik; kekosongan diisi CFR dari lompatan PTS ke slot jam
    dinding (ambang 1). Keepalive duplikat maks tiap 200ms bila
    tidak ada unik terkirim (render stall): input ffmpeg tidak
    kelaparan dan watchdog pacer tidak false-restart. Slot yang
    terlewat karena write terblokir tetap dilewati, bukan burst:
    media time = waktu nyata, speed 1,00x, tanpa drift.
    Counter log: duplikat = duplikat yang DITAHAN (tidak dikirim),
    unik = frame unik terkirim; hakim kesehatan gerakan adalah
    unik/detik + slot_terlewat, bukan speed.
    """
    KEEPALIVE = 0.25  # v1.0.177: duplikat keepalive maks 4/dtk saat render stall (dulu 10/dtk ikut di-encode); CFR mengisi slot, watchdog pacer 8 dtk tetap aman
    def __init__(self, stream, epoch=None):
        self.stream = stream
        self.epoch = epoch if epoch is not None else time.monotonic()
        self.latest = None
        self.latest_seq = 0
        self.sent_seq = 0      # seq unik terakhir yang tuntas ditulis
        self.lock = threading.Lock()
        self.stop = False
        self.sent = 0
        self.unique_sent = 0
        self.duplicated = 0  # duplikat ditahan (tidak dikirim, CFR mengisi)
        self.skipped = 0     # slot terlewat karena write terblokir
        self.last_sent_at = self.epoch
        self.write_ms_max = 0.0  # v1.0.100: write terlama, bukti stall pipe/encode di log
    def update(self, frame_bytes, seq=None):
        with self.lock:
            self.latest = frame_bytes
            if seq is not None:
                self.latest_seq = seq
    def _write_all(self, frame):
        # Tulis sampai tuntas: partial write pada rawvideo
        # menggeser batas frame permanen sampai restart sesi.
        view = memoryview(frame)
        while view:
            n = self.stream.write(view)
            if not n:
                raise OSError("write pipe video 0 byte")
            view = view[n:]
    def run(self):
        last_sent = None
        slot = -1
        try:
            while not self.stop:
                now = time.monotonic()
                cur = int((now - self.epoch) * FPS)
                if cur <= slot:
                    deadline = self.epoch + (slot + 1) / FPS
                    time.sleep(max(0.001, min(deadline - now, 1.0 / FPS)))
                    continue
                if slot >= 0 and cur > slot + 1:
                    self.skipped += cur - slot - 1
                slot = cur
                with self.lock:
                    frame = self.latest
                    seq = self.latest_seq
                if frame is None:
                    continue
                if frame is last_sent and now - self.last_sent_at < self.KEEPALIVE:
                    # Duplikat ditahan: CFR mengisi slot ini dari
                    # PTS frame unik berikutnya, tanpa biaya pipe/
                    # scale/encode duplikat.
                    self.duplicated += 1
                    continue
                is_unique = frame is not last_sent
                _wt0 = time.monotonic()
                self._write_all(frame)
                _wms = (time.monotonic() - _wt0) * 1000
                if _wms > self.write_ms_max: self.write_ms_max = _wms
                last_sent = frame
                self.sent += 1
                if is_unique:
                    self.unique_sent += 1
                    if seq > self.sent_seq:
                        self.sent_seq = seq
                self.last_sent_at = time.monotonic()
        except (BrokenPipeError, OSError, ValueError):
            pass

class FfmpegWatchdog:
    """Deteksi ffmpeg mati/stall dari progress frame yang maju.

    Restart HANYA bila benar-benar tidak ada frame baru > timeout
    (default 20 dtk) DAN speed terakhir rendah (<0,9x) atau tidak ada
    blok progress sama sekali selama itu. Speed sehat (>=0,9x) berarti
    pengiriman realtime; frame yang sesaat tidak terbaca bukan alasan
    restart. Pengaman terakhir: >60 dtk tanpa frame baru tetap restart
    walau speed terakhir terlihat sehat (data basi)."""
    HARD_TIMEOUT = 60
    def __init__(self, timeout=STALL_TIMEOUT):
        self.timeout = timeout
        self.started = time.monotonic()
        self.last_progress = self.started   # terakhir frame bertambah
        self.last_stats_at = self.started   # terakhir blok progress tiba
        self.last_frame = -1
        self.last_speed = None
        self.stats = {}
    def note_stats(self, stats, now=None):
        now = time.monotonic() if now is None else now
        self.stats = stats
        self.last_stats_at = now
        if stats.get("speed") is not None:
            self.last_speed = stats["speed"]
        frame = stats.get("frame", -1)
        if frame > self.last_frame:
            self.last_frame = frame
            self.last_progress = now
            return True
        return False
    def stall_reason(self, proc_alive, now=None):
        now = time.monotonic() if now is None else now
        if not proc_alive:
            return "ffmpeg mati"
        idle = now - self.last_progress
        if idle <= self.timeout:
            return ""
        speed_low = self.last_speed is None or self.last_speed < 0.9
        stats_silent = now - self.last_stats_at > self.timeout
        if speed_low or stats_silent or idle > self.HARD_TIMEOUT:
            spd = f"{self.last_speed:.2f}x" if self.last_speed is not None else "?"
            return (f"ffmpeg stall {idle:.0f} detik tanpa frame maju "
                    f"(speed terakhir {spd})")
        return ""

_STAT_RE = re.compile(r"frame=\s*(\d+).*?fps=\s*([0-9.]+).*?bitrate=\s*([0-9.]+)kbits/s.*?speed=\s*([0-9.]+)x")
def parse_ffmpeg_stats(line):
    m = _STAT_RE.search(line)
    if not m: return None
    return {"frame": int(m.group(1)), "fps": float(m.group(2)),
            "bitrate_kbps": float(m.group(3)), "speed": float(m.group(4))}

def parse_progress_block(block):
    """Blok -progress ffmpeg (dict key=value) -> statistik watchdog.
    Nilai bisa 'N/A' di awal sesi; yang tidak terbaca jadi None/0."""
    def _num(key, cast=float):
        v = str(block.get(key, "")).strip()
        for suf in ("kbits/s", "x"):
            if v.endswith(suf):
                v = v[:-len(suf)]
        try:
            return cast(v)
        except (TypeError, ValueError):
            return None
    frame = _num("frame", int)
    if frame is None:
        return None
    return {"frame": frame, "fps": _num("fps") or 0.0,
            "bitrate_kbps": _num("bitrate") or 0.0,
            "speed": _num("speed")}

DEMO_SCRIPT = [(0.6, "order", "Budi", "bakso urat satu bang!"), (2.0, "order", "Sari", "es teh dong"),
               (3.4, "like", "Andi", "like"), (4.6, "order", "Rina", "mie ayam ya"),
               (6.0, "order", "Budi", "kerupuk juga"), (7.4, "order", "Joko", "bakso mercon"),
               (9.0, "subscribe", "Dodi", "subscribe"), (10.4, "superchat", "Maya", "superchat"),
               (11.8, "share", "Eko", "share"), (13.0, "order", "Sari", "bakso telur")]


def _freeze_restart_allowed():
    """Restart bersih karena render freeze, maks 2x/10 menit."""
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                        ".bakso-freeze-restart")
    now = time.time()
    try:
        times = [float(x) for x in open(path).read().split()
                 if now - float(x) < 600]
    except Exception:
        times = []
    if len(times) >= 2:
        return False
    try:
        with open(path, "w") as f:
            f.write(" ".join(str(x) for x in times + [now]))
    except OSError:
        pass
    return True

def _run_session(live, scene, start, fired, restart_count, adaptive=None):
    """Satu sesi ffmpeg. Live: kembali dengan alasan restart bila mati/stall."""
    global audio
    # v1.0.92: mixer dibuat DULU (decode backsound + sintesis SFX
    # bisa detik-an di sesi pertama), baru titik awal wallclock
    # bersama untuk epoch pacer video dan PTS sampel audio. Titik
    # awal sebelum mixer membuat PTS video mendahului audio,
    # ffmpeg memblokir pipe video demi interleave, dan frame unik
    # terbuang (gerakan patah) -- teruji di harness integrasi.
    audio = AudioMixer(music=True)
    sync_start = time.time()
    sync_epoch = time.monotonic()
    threading.Thread(target=audio.run, daemon=True).start()
    kbps = adaptive.kbps if adaptive else 1600
    if live:
        print(f"anti-buffering: sesi ffmpeg bitrate {kbps}k preset "
              f"{adaptive.preset if adaptive else 'veryfast'} "
              f"restart={restart_count}", flush=True)
        print(f"delay maks {DELAY_TARGET_DETIK:.0f} detik: render "
              f"720x1280/{FPS}fps, keyframe {KEYFRAME_DETIK} detik, "
              f"VBV {VBV_DETIK:.1f} detik, fifo {FIFO_QUEUE_PACKETS} paket, "
              f"rtmp_buffer {RTMP_BUFFER_MS}ms, chat API poll maks "
              f"{CHAT_API_POLL_MAX_DETIK:.1f} detik; total <=3 detik "
              "butuh YouTube Studio Ultra-low latency + RTMP.", flush=True)
    if adaptive: adaptive.pending_reason = ""
    # Portrait full + dagu overlay terkunci: segmen pre-render
    # stream-copy tidak dipakai karena akan melewati dagu.
    _prerender = None
    proc = subprocess.Popen(
        ffmpeg_cmd_prerender(audio.rfd) if _prerender else
        ffmpeg_cmd(live, audio.rfd, kbps, sync_start,
                   adaptive.preset if adaptive else "superfast"),
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, bufsize=0, pass_fds=(audio.rfd,))
    try:
        # v1.0.95: pipe video 1MB (< 1 frame 2,76MB, tidak bisa
        # mengantre frame basi): serah-terima pacer->ffmpeg lebih
        # halus, write terblokir lebih jarang = slot terlewat turun.
        # v1.0.177 pipe 256KB (dulu 1MB): frame basi yang
        # mengantre di pipe lebih sedikit, write pacer
        # terblokir lebih awal = frame segar menimpa latest.
        fcntl.fcntl(proc.stdin.fileno(), 1031, 262144)  # F_SETPIPE_SZ
    except Exception:
        pass
    try: os.close(audio.rfd)  # ujung baca milik ffmpeg sekarang
    except OSError: pass
    audio.rfd = -1
    watchdog = FfmpegWatchdog()
    epoch = sync_epoch  # v1.0.92: epoch pacer = sync_start audio/video
    pacer = FramePacer(proc.stdin, epoch) if live and not _prerender else None
    feeder = SegmentFeeder(proc.stdin, _prerender) if _prerender else None
    _PACER_REF[0] = pacer
    if pacer:
        # Semai frame pertama SEBELUM tick pertama: sesi baru tidak
        # pernah mengirim kekosongan/hitam sambil render pertama jalan.
        seed = _LAST_GOOD_BYTES
        if not seed:
            seed_img = _safe_draw(scene, time.time() - start)
            _set_preview_frame(seed_img)
            seed = seed_img.tobytes()
        pacer.update(seed)
    _last_stats_print = [0.0]
    _prev_unique = [None]  # unik/dtk log 10 dtk
    _prev_unique_at = [0.0]
    _decision_unique = [None]  # unik/dtk keputusan tiap progress (~2 dtk)
    _decision_unique_at = [0.0]
    _render_ms = [0.0]  # EMA waktu render unik, untuk log anti-buffering
    _render_max = [0.0]  # v1.0.100: spike render terburuk antar log (EMA menyembunyikan stall 1 dtk)
    _inst = {"frame": None, "at": 0.0}
    _slave_fails = []
    def _on_stats(stats):
        watchdog.note_stats(stats)
        # Speed sesaat dari delta frame: speed -progress kumulatif
        # sejak sesi mulai, sesudah berjam-jam tidak pernah turun
        # di bawah ambang adaptif walau throughput jatuh.
        _now = time.monotonic(); _inst_speed = None
        if _inst["frame"] is not None and _now > _inst["at"]:
            _inst_speed = max(0.0, (stats["frame"] - _inst["frame"]) / FPS / (_now - _inst["at"]))
        _inst["frame"] = stats["frame"]; _inst["at"] = _now
        # Abaikan statistik awal sesi (startup) untuk adaptif.
        # v1.0.151: bagi delta unik dengan dt NYATA antar progress.
        # Bug lama: _prev_unique hanya diperbarui saat log 10 dtk,
        # tetapi keputusan tiap ~2 dtk membagi delta 2-8 dtk dengan
        # 10 sehingga sehat 19-20/dtk terbaca 5,7-6,0/dtk.
        _uniq_now = None
        if pacer:
            if _decision_unique[0] is not None and _now > _decision_unique_at[0]:
                _uniq_now = max(0.0, (pacer.unique_sent - _decision_unique[0])
                                / (_now - _decision_unique_at[0]))
            _decision_unique[0] = pacer.unique_sent
            _decision_unique_at[0] = _now
        _wmax_now = pacer.write_ms_max if pacer else 0.0
        if pacer: pacer.write_ms_max = 0.0  # jendela keputusan, bukan sisa spike lama
        _fails_now = len([x for x in _slave_fails
                          if time.monotonic() - x < 60])
        _EGRESS_HEALTH.update({
            "speed": round(_inst_speed, 3) if _inst_speed is not None else -1.0,
            "write_max_ms": round(_wmax_now, 1),
            "unik_per_detik": round(_uniq_now, 1) if _uniq_now is not None else -1.0,
            "slave_fails_60": _fails_now,
            "bitrate_kbps": kbps})
        if (live and adaptive and _inst_speed is not None
                and time.monotonic() - watchdog.started > 6):
            if adaptive.on_stats(_inst_speed, write_max_ms=_wmax_now,
                                 unik_per_detik=_uniq_now,
                                 slave_fails_60=_fails_now):
                print(f"anti-buffering: {adaptive.pending_reason}", flush=True)
        # Progress tiba tiap 2 dtk untuk watchdog; log diringkas 10 dtk.
        now = time.monotonic()
        if now - _last_stats_print[0] >= 10:
            _last_stats_print[0] = now
            _rmax = _render_max[0]; _render_max[0] = 0.0
            _uniq_rate = "-"
            if pacer and _prev_unique[0] is not None and now > _prev_unique_at[0]:
                _uniq_rate = f"{(pacer.unique_sent - _prev_unique[0]) / (now - _prev_unique_at[0]):.1f}"
            if pacer:
                _prev_unique[0] = pacer.unique_sent
                _prev_unique_at[0] = now
            _wmax = _wmax_now
            spd = f"{stats['speed']:.2f}" if stats["speed"] is not None else "?"
            print(f"anti-buffering: frame={stats['frame']} fps={stats['fps']:.0f} "
                  f"bitrate={stats['bitrate_kbps']:.0f}kbps speed={spd}x "
                  f"pacer_sent={pacer.sent if pacer else '-'} unik={pacer.unique_sent if pacer else '-'} "
                  f"duplikat={pacer.duplicated if pacer else '-'} slot_terlewat={pacer.skipped if pacer else '-'} "
                  f"keepalive={(pacer.sent - pacer.unique_sent) if pacer else '-'} unik_per_detik={_uniq_rate} target={kbps}k write_max={_wmax:.0f}ms restart={restart_count} "
                  f"cache_ram={scene.cache_mb()}MB/{CACHE_BUDGET // 1048576}MB "
                  f"rss={_rss_mb()}MB kontainer={_container_pct()}% render={_render_ms[0]:.0f}ms render_max={_rmax:.0f}ms",
                  flush=True)
    def _ffmpeg_progress():
        # -progress pipe:1 -> blok key=value diakhiri progress=continue/end,
        # newline asli dan ter-flush berkala (beda dengan -stats stderr \r).
        block = {}
        try:
            for raw in proc.stdout:
                line = raw.decode("utf-8", "ignore").strip()
                if "=" not in line:
                    continue
                k, v = line.split("=", 1)
                block[k.strip()] = v.strip()
                if k.strip() == "progress":
                    stats = parse_progress_block(block)
                    block = {}
                    if stats:
                        _on_stats(stats)
        except (OSError, ValueError):
            pass
    def _ffmpeg_log():
        # stderr ffmpeg ke log panel, stream key disensor. Dibaca per chunk
        # dan dipecah di \r maupun \n: baris statistik lama memakai \r
        # tanpa newline dan menggantung di iterasi baris biasa.
        buf = b""
        try:
            while True:
                chunk = proc.stderr.read(4096)
                if not chunk:
                    break
                buf += chunk
                while True:
                    idx = min([i for i in (buf.find(b"\n"), buf.find(b"\r")) if i >= 0],
                              default=-1)
                    if idx < 0:
                        break
                    raw, buf = buf[:idx], buf[idx + 1:]
                    line = raw.decode("utf-8", "ignore").strip()
                    if not line:
                        continue
                    # Sensor SEMUA stream key + URL tujuan utuh:
                    # log tee/fifo ffmpeg mencetak URL slave.
                    _dest_keys = []
                    try:
                        _dest_keys = [d.get("key") or "" for d in
                                      json.loads(os.environ.get(
                                          "BAKSO_LIVE_DESTINATIONS", "[]"))]
                    except Exception:
                        pass
                    for secret in (KEY, TIKTOK_KEY, *_dest_keys,
                                   *[u for _n, u in live_destinations()]):
                        if secret:
                            line = line.replace(secret, "***")
                    stats = parse_ffmpeg_stats(line)
                    if stats:
                        _on_stats(stats)
                    # v1.0.82: slave tee mati diam (onfail=ignore)
                    # tidak terlihat watchdog frame. Kegagalan
                    # slave/koneksi berulang = restart sesi.
                    _low = line.lower()
                    if live and adaptive and ("failed to open slave" in _low
                            or "slave muxer" in _low
                            or ("error opening" in _low and "rtmp" in _low)
                            or "connection refused" in _low
                            or "connection timed out" in _low
                            or "extract_extradata" in _low
                            or "recovery failed" in _low):
                        _t = time.monotonic()
                        _slave_fails[:] = [x for x in _slave_fails if _t - x < 60]
                        _slave_fails.append(_t)
                        # v1.0.152: kaki sekunder mati TIDAK me-restart
                        # sesi (YouTube sehat tidak boleh putus/buffering
                        # karena Telegram); fifo recovery 30 dtk di
                        # latar, panel watchdog hanya restart bila
                        # SEMUA kaki mati menetap.
                    elif ("error" in line.lower() or "failed" in line.lower()
                          or "invalid" in line.lower() or "connection" in line.lower()):
                        # Dedupe spam ffmpeg: baris sama maks 1x/60dtk.
                        _sig = line[:120]
                        _nowl = time.monotonic()
                        if _FFMPEG_LOG_LAST.get(_sig, 0) < _nowl - 60:
                            _FFMPEG_LOG_LAST[_sig] = _nowl
                            print("ffmpeg:", line, flush=True)
        except (OSError, ValueError):
            pass
    threading.Thread(target=_ffmpeg_progress, daemon=True).start()
    threading.Thread(target=_ffmpeg_log, daemon=True).start()
    if pacer:
        threading.Thread(target=pacer.run, daemon=True).start()
    if feeder:
        threading.Thread(target=feeder.run, daemon=True).start()
    frame = 0
    _last_status_at = [0.0]
    reason = ""
    render_deadline = epoch - 0.9 / FPS  # v1.0.94: render mulai ~epoch+5ms, anggaran ~45ms sebelum slot pacer
    _prev_frame_bytes = [None]  # v1.0.96: identitas frame untuk backpressure render
    last_agg_flush = time.monotonic() if live else 0
    try:
        while True:
            t = time.time() - start
            if not live:
                t = frame / FPS
                if t >= DEMO_SECONDS: break
                for i, (at, kind, name, msg) in enumerate(DEMO_SCRIPT):
                    if t >= at and i not in fired:
                        fired.add(i); push(kind, name, msg)
            if live and adaptive and adaptive.pending_reason and feeder:
                print(f"pre-render: abaikan adaptif ({adaptive.pending_reason}); "
                      "bitrate segmen tetap, stream-copy tidak restart.", flush=True)
                adaptive.pending_reason = ""
            if live and adaptive and adaptive.pending_reason:
                reason = adaptive.pending_reason
                adaptive.pending_reason = ""
                print(f"Watchdog: {reason}; restart sesi ffmpeg.", flush=True)
                break
            if live:
                reason = watchdog.stall_reason(proc.poll() is None)
                if reason:
                    print(f"Watchdog: {reason}; restart ffmpeg otomatis.", flush=True)
                    break
            elif proc.poll() is not None:
                print(f"ffmpeg berhenti (kode {proc.returncode}), lihat log di atas.", flush=True)
                break
            if live and _RENDER_FAIL_STREAK[0] >= FPS * 5:
                # Render gagal 5 detik beruntun = gerakan freeze
                # padahal suara benar. Restart bersih proses (state
                # lanjut dari database), terbatas anti-loop.
                if _freeze_restart_allowed():
                    print("Watchdog: render freeze 5 detik beruntun; "
                          "restart bersih Warung Bakso supaya gerakan "
                          "jalan lagi.", flush=True)
                    os._exit(3)
                _RENDER_FAIL_STREAK[0] = FPS  # frame darurat beranimasi lanjut
                print("Watchdog: render masih gagal tetapi batas "
                      "restart freeze tercapai; frame darurat "
                      "beranimasi tetap dikirim.", flush=True)
            if (live and pacer and time.monotonic() - epoch > 10
                    and time.monotonic() - pacer.last_sent_at > 8):
                reason = ("pacer video terblokir >8 detik (gerakan "
                          "freeze, suara jalan); restart sesi ffmpeg")
                print(f"Watchdog: {reason}.", flush=True)
                break
            # v1.0.160 maks 3 event/frame + anggaran 5ms: banjir
            # chat/menu baru tidak memblokir frame (spike log Kas).
            _ev_t0 = time.perf_counter()
            for _ in range(3):
                try:
                    _ev = events.get_nowait()
                    if feeder and isinstance(_ev, dict):
                        _k = str(_ev.get("kind", ""))
                        _reaksi = ("order" if _k in ("order", "superchat", "gift")
                                   else "like" if _k == "like"
                                   else "subscribe" if _k in ("subscribe", "follow")
                                   else None)
                        if _reaksi:
                            try: PRERENDER_REAKSI.put_nowait(_reaksi)
                            except queue.Full: pass
                    _safe_handle(scene, _ev, t)
                except queue.Empty:
                    break
                if time.perf_counter() - _ev_t0 > 0.005:
                    break
            if (live and time.monotonic() - last_agg_flush >= 0.5) or \
                    (not live and t - last_agg_flush >= 0.5):
                last_agg_flush = time.monotonic() if live else 0 if live else t
                for agg_kind, agg in drain_aggregates().items():
                    try:
                        scene.handle_aggregate(agg_kind, agg, t)
                    except Exception as e:
                        print(f"anti-black: agregat gagal ({e}); live lanjut.",
                              flush=True)
            if live and frame % FPS == 0:
                scene = _try_hot_reload(scene, t)
            if feeder:
                # Tanpa render per frame: CPU sandbox hanya feeder
                # RAM + audio AAC + chat. Status/pratinjau dari
                # poster segmen idle, diperbarui 2 detik.
                if time.monotonic() - _last_status_at[0] >= 2:
                    _last_status_at[0] = time.monotonic()
                    try:
                        _poster = Image.open(os.path.join(
                            _prerender["_dir"],
                            _prerender["segmen"]["idle"]["poster"])).convert("RGB")
                    except Exception:
                        _poster = _emergency_frame()
                    _set_preview_frame(_poster)
                    _write_bakso_status(_poster, watchdog.last_frame)
                frame += 1
                time.sleep(0.25)
                continue
            _rd_t0 = time.perf_counter()
            _frame_img = _safe_draw(scene, t)
            _rd_ms = (time.perf_counter() - _rd_t0) * 1000
            _render_ms[0] = _rd_ms if not _render_ms[0] else _render_ms[0] * 0.9 + _rd_ms * 0.1
            if _rd_ms > _render_max[0]: _render_max[0] = _rd_ms
            # v1.0.84: _safe_draw sudah membuat bytes frame bagus;
            # jangan salin 2,7MB lagi tiap frame.
            frame_bytes = (_LAST_GOOD_BYTES
                           if _frame_img is _LAST_GOOD_FRAME
                           and _LAST_GOOD_BYTES else _frame_img.tobytes())
            frame += 1
            if pacer:
                pacer.update(frame_bytes, seq=frame)
            # v1.0.95: pratinjau + status SESUDAH pacer.update:
            # keduanya tidak lagi memakan anggaran 45ms sebelum
            # slot (penyebab duplikat periodik tiap 2 detik).
            _set_preview_frame(_frame_img)
            if live and time.monotonic() - _last_status_at[0] >= 2:
                _last_status_at[0] = time.monotonic()
                _write_bakso_status(_frame_img, watchdog.last_frame)
            if pacer:
                # Pacing render berbasis deadline: periode frame tepat
                # 1/FPS termasuk waktu render (bukan render + sleep,
                # yang membuat frame unik cuma ~15fps dan gerakan patah).
                # Bila render molor, deadline digeser, tidak burst.
                # Slot render absolut: molor = lewati slot terlewat,
                # epoch tidak digeser dan tidak burst mengejar.
                render_deadline += 1.0 / FPS
                now_m = time.monotonic()
                if render_deadline <= now_m:
                    missed = int((now_m - render_deadline) * FPS) + 1
                    render_deadline += missed / FPS
                delay = render_deadline - time.monotonic()
                if delay > 0:
                    time.sleep(delay)
                # v1.0.100: backpressure render v1.0.96 (tunggu
                # write pacer tuntas maks 120ms sesudah deadline)
                # DIHAPUS. Tunggu itu menunda render unik berikut
                # sampai 120ms di atas periode 50ms, lalu konten
                # frame berikut melompat mengejar jam dinding =
                # lag lalu cepat. Render lanjut tepat deadline;
                # bila pacer masih menulis, frame segar menimpa
                # latest dan yang dikirim berikutnya tetap yang
                # paling baru, bukan antrean basi.
                _prev_frame_bytes[0] = frame_bytes
            else:
                proc.stdin.write(frame_bytes)
                delay = start + frame / FPS - time.time()
                if delay > 0:
                    time.sleep(delay)
    except (BrokenPipeError, KeyboardInterrupt):
        reason = "pipa ffmpeg putus" if live else ""
    finally:
        if pacer: pacer.stop = True
        try: audio.close()
        except Exception: pass
        try: proc.stdin.close()
        except Exception: pass
        if live and reason:
            proc.terminate()
        try:
            proc.wait(timeout=2 if live else 10)
        except subprocess.TimeoutExpired:
            proc.terminate()
            try: proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                try: proc.wait(timeout=5)
                except Exception: pass
    return reason

def main():
    if Image is None:
        print("Pillow belum terpasang: pip install Pillow", file=sys.stderr); return 1
    dests = live_destinations()
    live = bool(dests)
    _ensure_edge_tts()
    _resolve_saweria_qr()
    tujuan = "+".join(n for n, _u in dests)
    print(f"Mode LIVE {tujuan} portrait full terkunci 720x1280 game full lebar + dagu overlay (menu/QR/cara/fans/info) 20fps audio AAC 96k (v1.0.180 target bebas label + penonton cadangan akun unik; dagu komposit RAM; bitrate mengikuti jumlah tujuan)" if live
          else f"Mode DEMO anti-buffering -> pratinjau.mp4 ({DEMO_SECONDS} dtk)", flush=True)
    if live:
        if not acquire_single_instance():
            return 0
        _write_code_ack(_CODE_HASH)
        cleanup_orphans()
        readers = [file_watcher, http_server]
        # Pembaca chat YouTube selalu start saat live (handle selalu
        # ada): sesudah restart, chat tidak boleh bergantung pada
        # tujuan RTMP mana yang aktif.
        _write_bakso_status(_emergency_frame(), -1)
        readers.append(yt_chat)
        if TIKTOK_USER:
            readers.append(tiktok_chat)
        for fn in readers:
            threading.Thread(target=fn, daemon=True).start()
    if live:
        # v1.0.118: proses live (render + ffmpeg anaknya) prioritas
        # di atas WordPress/MariaDB/panel di 1,25 core sandbox;
        # frame unik terukur ~15/dtk dari target 20, sebagian
        # karena berebut CPU. nice -5 ringan, tidak mengunci panel.
        for _n in (-10, -5):
            try:
                os.nice(_n)
                print(f"optimal live: prioritas Bakso terbesar (nice {_n}), "
                      "panel/Hujan/WP/backup mengalah", flush=True)
                break
            except OSError:
                continue
    prewarm_sprites()
    scene, start, fired = Scene(), time.time(), set()
    if not live:
        _run_session(False, scene, start, fired, 0)
        print("Selesai. pratinjau.mp4 jadi.", flush=True)
        return 0
    restarts = 0
    consecutive = 0
    restart_times = []
    _ndest = max(1, len(live_destinations()))
    _start_kbps = 2500 if _ndest == 1 else 1300 if _ndest == 2 else 900
    try:
        _env_kbps = int(os.environ.get("BAKSO_BITRATE_KBPS", "0"))
        if _env_kbps in AdaptiveBitrate.LEVELS:
            _start_kbps = _env_kbps
    except ValueError:
        pass
    print(f"egress adaptif v1.0.154 satu encode utama superfast/AQ2:  {_ndest} tujuan Bakso, bitrate awal "
          f"{_start_kbps}k, 720x1280/20fps, audio 96k", flush=True)
    adaptive = AdaptiveBitrate(_start_kbps)
    while True:
        session_start = time.monotonic()
        try:
            reason = _run_session(True, scene, start, fired, restarts, adaptive)
        except KeyboardInterrupt:
            raise
        except Exception as e:
            # Satu exception sesi tidak boleh membunuh live permanen.
            print(f"Watchdog: sesi ffmpeg gagal ({e}); restart otomatis.", flush=True)
            reason = f"sesi gagal: {e}"
        lasted = time.monotonic() - session_start
        restarts += 1
        if lasted > 120:
            consecutive = 0  # sesi stabil lama: backoff mulai dari awal
        else:
            consecutive += 1
        now_m = time.monotonic()
        restart_times = [t for t in restart_times if now_m - t < 600] + [now_m]
        if len(restart_times) > 5:
            adaptive.force_min()
            print("anti-buffering: restart terlalu sering, bitrate diturunkan "
                  "ke lantai 700k.", flush=True)
        delay = restart_delay(consecutive, len(restart_times))
        print(f"Watchdog: ffmpeg direstart ke-{restarts} ({reason or 'berhenti'}), "
              f"jeda {delay} detik (backoff, tidak beruntun), live lanjut "
              "tanpa Stop manual.", flush=True)
        time.sleep(delay)

if __name__ == "__main__":
    sys.exit(main())
