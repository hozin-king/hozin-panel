#!/usr/bin/env python3
"""Scene live interaktif ringan Hozin Panel (buatan sendiri).

Satu mesin untuk enam aplikasi katalog: toko, akuarium, klinik,
gerbang, avatar, kutipan. Pola anti-buffering Warung Bakso: render
540x960 (di-upscale encoder ke 720x1280), 20fps unik, latar/teks
di-cache, animasi berbasis waktu nyata, encoder superfast bitrate
tetap tidak naik sendiri, satu render disalin tee ke semua tujuan
live aktif (onfail=ignore: satu tujuan gagal tidak menjatuhkan lain).

Sumber event: chat YouTube (pytchat, bila video ID ada), chat/gift
TikTok (TikTokLive, bila username ada), atau penonton simulasi
(LIVE_DEMO=1) untuk mode uji tanpa live sungguhan.
Stream key hanya dari env panel, tidak pernah masuk log.
"""
import json, math, os, queue, random, re, subprocess, sys, threading, time

W, H, FPS = 540, 960, 20
SCENE = os.environ.get("LIVE_SCENE", "toko").strip() or "toko"
DEMO = os.environ.get("LIVE_DEMO", "") == "1"
DEMO_SECONDS = float(os.environ.get("LIVE_DEMO_SECONDS", "0") or 0)
OUT_FILE = os.environ.get("LIVE_OUT_FILE", "").strip()
VIDEO_ID = os.environ.get("YT_VIDEO_ID", "").strip()
TIKTOK_USER = os.environ.get("TIKTOK_USERNAME", "").strip().lstrip("@")

TITLES = {
    "toko": ("TOKO KELONTONG LIVE", "Ketik nama barang untuk belanja"),
    "akuarium": ("AKUARIUM PENONTON", "Ketik apa saja, kamu jadi ikan. LIKE = makanan"),
    "klinik": ("KLINIK CURHAT LIVE", "Ketik curhatmu, antre dipanggil dokter"),
    "gerbang": ("GERBANG UJI NYALI", "Ketik klaimmu dalam tanda kutip, gift = VIP"),
    "avatar": ("AVATAR AI LIVE", "Ketik komentar, avatar bereaksi"),
    "kutipan": ("PANGGUNG KUTIPAN", "Ketik kutipanmu, tampil bergantian"),
}
BG = {"toko": (43, 32, 24), "akuarium": (8, 47, 73), "klinik": (23, 54, 48),
      "gerbang": (32, 26, 48), "avatar": (38, 28, 58), "kutipan": (24, 24, 38)}
ACCENT = {"toko": (245, 176, 65), "akuarium": (56, 189, 248), "klinik": (74, 222, 128),
          "gerbang": (192, 132, 252), "avatar": (244, 114, 182), "kutipan": (250, 204, 21)}
BARANG = [("beras", 12000), ("gula", 15000), ("kopi", 8000), ("mie instan", 3500),
          ("telur", 2500), ("susu", 9000), ("roti", 6000), ("sabun", 5000),
          ("minyak", 18000), ("teh", 7000), ("kerupuk", 3000), ("cokelat", 10000)]
DOKTER = [
    "Diagnosis: kurang tidur, kebanyakan mikir. Resep: tidur, bukan scroll.",
    "Itu bukan penyakit, itu Senin. Obatnya kopi dan pasrah.",
    "Gejalanya jelas: dompet tipis. Terapi: jangan buka aplikasi belanja.",
    "Saya periksa: hatimu baik-baik saja, yang sakit cuma gengsimu.",
    "Resep dokter: makan teratur, chat dibalas seperlunya, mantan diblokir.",
    "Kondisimu stabil. Yang tidak stabil cuma sinyal dan perasaanmu.",
    "Ini kasus langka: kamu butuh liburan, bukan obat. Surat izin saya buat.",
    "Tekanan darah normal, tekanan hidup tinggi. Kurangi baca komentar.",
]
PENJAGA = [
    "Hmm. Klaimmu kedengaran seperti cerita jam 2 pagi. Buktikan.",
    "Pintu ini sudah dengar yang lebih hebat. Masih belum cukup.",
    "Kamu yakin? Tatapanmu bilang sebaliknya.",
    "Lolos uji pertama. Uji kedua: jangan kedip.",
    "Baik, keberanianmu diakui. Tapi antre di belakang dulu.",
    "Itu bukan nyali, itu nekat. Untungnya kami menerima nekat.",
]
AVATAR_JAWAB = [
    "Halo {n}! Komentarmu kubaca keras-keras.",
    "{n}, menarik. Ceritakan lagi, aku mendengarkan.",
    "Setuju, {n}. Hari ini memang hari yang aneh.",
    "{n} datang! Suasana langsung naik.",
    "Pertanyaan bagus, {n}. Jawabanku: gas terus.",
    "{n}, kamu penonton favoritku jam ini.",
]
DEMO_NAMES = ["Rina", "Budi", "Sari", "Andi", "Dewi", "Joko", "Putri", "Rudi", "Maya", "Fajar"]
DEMO_CHAT = {
    "toko": ["beli kopi", "beras satu", "mie instan 2", "gula", "roti dong", "telur"],
    "akuarium": ["halo", "aku ikan baru", "renang bareng yuk", "blub blub", "hadir"],
    "klinik": ["dok, saya susah tidur", "kepala pusing mikirin cicilan",
               "dok hati saya berdebar lihat dia", "badan pegal semua dok"],
    "gerbang": ['"aku berani masuk"', '"aku tidak takut gelap"', '"aku yang paling kuat"',
                '"buka pintunya, aku siap"'],
    "avatar": ["halo avatar", "kamu keren", "cerita dong", "semangat ya", "hadir dari Jambi"],
    "kutipan": ["Hidup itu seperti kopi, pahit tapi nagih.",
                "Jangan menyerah, besok masih ada diskon.",
                "Sabar itu kunci, tapi kunci sering hilang.",
                "Rezeki tidak tertukar, cuma kadang nyasar."],
}

events = queue.Queue(maxsize=500)

def push(kind, name, text=""):
    try:
        events.put_nowait((kind, (name or "Penonton")[:24], (text or "")[:140]))
    except queue.Full:
        pass

def destinations():
    """[(nama, url)] dari env JSON panel; URL berisi key, jangan dilog."""
    out = []
    try:
        for d in json.loads(os.environ.get("BAKSO_LIVE_DESTINATIONS", "[]")):
            server = (d.get("server") or "").strip().rstrip("/")
            key = (d.get("key") or "").strip().lstrip("/")
            if re.match(r"rtmps?://[^\s]+$", server) and key:
                out.append(((d.get("name") or "Tujuan")[:32], f"{server}/{key}"))
    except Exception:
        pass
    return out

def demo_thread():
    rnd = random.Random(7)
    chats = DEMO_CHAT.get(SCENE, DEMO_CHAT["toko"])
    t = 0.6
    while True:
        time.sleep(t)
        t = rnd.uniform(1.2, 2.6)
        name = rnd.choice(DEMO_NAMES)
        r = rnd.random()
        if r < 0.62:
            push("chat", name, rnd.choice(chats))
        elif r < 0.82:
            push("like", name)
        elif r < 0.93:
            push("gift", name)
        else:
            push("follow", name)

def youtube_thread():
    if not VIDEO_ID:
        return
    try:
        import pytchat
    except Exception:
        print("pytchat tidak ada; chat YouTube dilewati.", flush=True)
        return
    while True:
        try:
            chat = pytchat.create(video_id=VIDEO_ID)
            while chat.is_alive():
                for c in chat.get().sync_items():
                    push("chat", c.author.name, c.message)
                time.sleep(0.5)
        except Exception as e:
            print(f"chat YouTube terputus ({type(e).__name__}); coba lagi 15 detik.", flush=True)
        time.sleep(15)

def tiktok_thread():
    if not TIKTOK_USER:
        return
    try:
        from TikTokLive import TikTokLiveClient
        from TikTokLive.events import CommentEvent, LikeEvent, GiftEvent, FollowEvent
    except Exception:
        print("TikTokLive tidak ada; chat TikTok dilewati.", flush=True)
        return
    while True:
        try:
            client = TikTokLiveClient(unique_id="@" + TIKTOK_USER)

            @client.on(CommentEvent)
            async def _c(ev):
                push("chat", ev.user.nickname, ev.comment)

            @client.on(LikeEvent)
            async def _l(ev):
                push("like", ev.user.nickname)

            @client.on(GiftEvent)
            async def _g(ev):
                push("gift", ev.user.nickname)

            @client.on(FollowEvent)
            async def _f(ev):
                push("follow", ev.user.nickname)

            client.run()
        except Exception as e:
            print(f"chat TikTok terputus ({type(e).__name__}); coba lagi 20 detik.", flush=True)
        time.sleep(20)

# ---------- State scene ----------
class State:
    def __init__(self):
        self.feed = []          # (teks, warna, lahir)
        self.likes = self.gifts = self.follows = 0
        self.level = 1
        self.sales = 0
        self.fish = {}          # nama -> [x,y,fase,warna]
        self.food = []          # [x,y,lahir]
        self.queue = []         # antrean klinik/gerbang/kutipan
        self.current = None     # (nama, teks, jawaban, lahir)
        self.vip = []
        self.mood = "senang"
        self.mood_until = 0
        self.quote = None
        self.quote_until = 0
        self.flash_until = 0

    def say(self, text, color=(255, 255, 255)):
        self.feed.append((text[:64], color, time.time()))
        self.feed = self.feed[-6:]

    def handle(self, kind, name, text):
        now = time.time()
        acc = ACCENT[SCENE]
        if kind == "like":
            self.likes += 1
            if SCENE == "akuarium":
                self.food.append([random.uniform(60, W - 60), 90, now])
            if SCENE == "toko" and self.likes % 25 == 0:
                self.level += 1
                self.say(f"Level toko naik ke {self.level}!", acc)
            return
        if kind == "follow":
            self.follows += 1
            self.say(f"{name} mengikuti live ini.", acc)
            return
        if kind == "gift":
            self.gifts += 1
            self.flash_until = now + 1.2
            if SCENE == "toko":
                self.level += 1
                self.say(f"Gift dari {name}! Level toko {self.level}.", acc)
            elif SCENE == "gerbang":
                if name not in self.vip:
                    self.vip.append(name)
                self.say(f"{name} masuk VIP lewat gift!", acc)
            elif SCENE == "avatar":
                self.mood, self.mood_until = "kaget", now + 4
                self.say(f"Gift dari {name}! Terima kasih!", acc)
            else:
                self.say(f"Gift dari {name}! Terima kasih!", acc)
            return
        # chat
        low = text.lower()
        if SCENE == "toko":
            for barang, harga in BARANG:
                if barang in low:
                    self.sales += harga
                    self.say(f"{name} beli {barang} Rp{harga:,}".replace(",", "."), (255, 255, 255))
                    return
            self.say(f"{name}: {text}")
        elif SCENE == "akuarium":
            if name not in self.fish:
                self.fish[name] = [random.uniform(70, W - 70), random.uniform(300, 760),
                                   random.uniform(0, 6.28),
                                   random.choice([(251, 146, 60), (56, 189, 248),
                                                  (244, 114, 182), (74, 222, 128),
                                                  (250, 204, 21)])]
                self.say(f"{name} jadi ikan!", acc)
            else:
                self.say(f"{name}: {text}")
            if len(self.fish) > 24:
                self.fish.pop(next(iter(self.fish)))
        elif SCENE == "klinik":
            self.queue.append((name, text))
            self.say(f"{name} masuk antrean ({len(self.queue)}).")
        elif SCENE == "gerbang":
            self.queue.append((name, text))
            self.say(f"{name} mengajukan klaim.")
        elif SCENE == "avatar":
            self.mood = "kaget" if "?" in text else "senang"
            self.mood_until = now + 4
            self.current = (name, text, random.choice(AVATAR_JAWAB).format(n=name), now)
        elif SCENE == "kutipan":
            if len(text) >= 8:
                self.queue.append((name, text))
                self.say(f"Kutipan {name} masuk panggung.")

    def tick(self):
        now = time.time()
        if SCENE in ("klinik", "gerbang"):
            if self.current and now - self.current[3] > 9:
                self.current = None
            if not self.current and self.queue:
                name, text = self.queue.pop(0)
                jawab = random.choice(DOKTER if SCENE == "klinik" else PENJAGA)
                self.current = (name, text, jawab, now)
        if SCENE == "kutipan":
            if self.quote and now > self.quote_until:
                self.quote = None
            if not self.quote and self.queue:
                self.quote = self.queue.pop(0)
                self.quote_until = now + 8
        if SCENE == "akuarium":
            self.food = [f for f in self.food if now - f[2] < 6]

# ---------- Render (cache latar + teks) ----------
from PIL import Image, ImageDraw, ImageFont

def font(size, bold=False):
    for p in ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf" if bold
              else "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
              "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf" if bold
              else "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf"):
        try:
            return ImageFont.truetype(p, size)
        except Exception:
            continue
    return ImageFont.load_default()

F_TITLE, F_SUB, F_BODY, F_SMALL = font(34, True), font(19), font(22), font(18)
_text_cache = {}

def text_img(text, fnt, color):
    key = (text, fnt.size, color)
    img = _text_cache.get(key)
    if img is None:
        if len(_text_cache) > 300:
            _text_cache.clear()
        d = ImageDraw.Draw(Image.new("RGBA", (1, 1)))
        box = d.textbbox((0, 0), text, font=fnt)
        img = Image.new("RGBA", (max(1, box[2] - box[0] + 4), max(1, box[3] - box[1] + 4)), (0, 0, 0, 0))
        ImageDraw.Draw(img).text((-box[0] + 2, -box[1] + 2), text, font=fnt, fill=color + (255,))
        _text_cache[key] = img
    return img

def wrap(text, fnt, width):
    words, lines, cur = text.split(), [], ""
    d = ImageDraw.Draw(Image.new("RGB", (1, 1)))
    for w in words:
        trial = (cur + " " + w).strip()
        if d.textlength(trial, font=fnt) <= width or not cur:
            cur = trial
        else:
            lines.append(cur)
            cur = w
    if cur:
        lines.append(cur)
    return lines[:5]

_bg_cache = None

def background():
    global _bg_cache
    if _bg_cache is None:
        img = Image.new("RGB", (W, H), BG[SCENE])
        d = ImageDraw.Draw(img)
        title, sub = TITLES[SCENE]
        d.rectangle([0, 0, W, 118], fill=(0, 0, 0))
        img.paste(text_img(title, F_TITLE, ACCENT[SCENE]), (24, 16), text_img(title, F_TITLE, ACCENT[SCENE]))
        img.paste(text_img(sub, F_SUB, (210, 215, 225)), (24, 66), text_img(sub, F_SUB, (210, 215, 225)))
        if SCENE == "toko":
            for i, (barang, harga) in enumerate(BARANG):
                x, y = 28 + (i % 3) * 168, 160 + (i // 3) * 108
                d.rounded_rectangle([x, y, x + 152, y + 88], 12, fill=(62, 45, 32),
                                    outline=ACCENT[SCENE], width=2)
                for j, line in enumerate(wrap(barang.title(), F_SMALL, 140)):
                    img.paste(text_img(line, F_SMALL, (255, 255, 255)),
                              (x + 10, y + 10 + j * 22), text_img(line, F_SMALL, (255, 255, 255)))
                rp = f"Rp{harga:,}".replace(",", ".")
                img.paste(text_img(rp, F_SMALL, ACCENT[SCENE]), (x + 10, y + 58),
                          text_img(rp, F_SMALL, ACCENT[SCENE]))
        elif SCENE == "akuarium":
            for x in range(30, W, 64):
                d.ellipse([x, H - 210, x + 44, H - 178], fill=(21, 101, 92))
            d.rectangle([0, H - 190, W, H], fill=(12, 74, 110))
        elif SCENE == "gerbang":
            d.rectangle([W // 2 - 110, 190, W // 2 + 110, 640], fill=(52, 40, 84),
                        outline=ACCENT[SCENE], width=5)
            d.line([W // 2, 190, W // 2, 640], fill=ACCENT[SCENE], width=4)
            for i in range(5):
                d.ellipse([W // 2 - 130, 210 + i * 95, W // 2 - 112, 228 + i * 95], fill=ACCENT[SCENE])
                d.ellipse([W // 2 + 112, 210 + i * 95, W // 2 + 130, 228 + i * 95], fill=ACCENT[SCENE])
        _bg_cache = img
    return _bg_cache.copy()

def draw_scene(st, t):
    img = background()
    d = ImageDraw.Draw(img)
    acc = ACCENT[SCENE]
    now = time.time()
    if SCENE == "toko":
        info = f"Level toko {st.level}   Penjualan Rp{st.sales:,}".replace(",", ".")
        img.paste(text_img(info, F_BODY, acc), (24, 612), text_img(info, F_BODY, acc))
    elif SCENE == "akuarium":
        for x, y, lahir in st.food:
            yy = y + (now - lahir) * 55
            if yy < H - 200:
                d.ellipse([x - 5, yy - 5, x + 5, yy + 5], fill=(250, 204, 21))
        for name, (x, y, fase, warna) in list(st.fish.items()):
            xx = x + math.sin(t * 0.7 + fase) * 46
            yy = y + math.sin(t * 1.6 + fase) * 14
            arah = 1 if math.cos(t * 0.7 + fase) >= 0 else -1
            d.polygon([(xx - 34 * arah, yy), (xx - 58 * arah, yy - 18), (xx - 58 * arah, yy + 18)], fill=warna)
            d.ellipse([xx - 36, yy - 20, xx + 36, yy + 20], fill=warna)
            d.ellipse([xx + 16 * arah - 4, yy - 8, xx + 16 * arah + 4, yy], fill=(10, 10, 10))
            nm = text_img(name, F_SMALL, (255, 255, 255))
            img.paste(nm, (int(xx - nm.width // 2), int(yy - 48)), nm)
        info = f"{len(st.fish)} ikan   {st.likes} makanan"
        img.paste(text_img(info, F_BODY, acc), (24, 132), text_img(info, F_BODY, acc))
    elif SCENE in ("klinik", "gerbang"):
        cy = 250 if SCENE == "klinik" else 668
        if SCENE == "klinik":
            d.ellipse([W // 2 - 62, 160, W // 2 + 62, 284], fill=(252, 211, 166))
            d.rectangle([W // 2 - 78, 284, W // 2 + 78, 430], fill=(240, 249, 255))
            d.rectangle([W // 2 - 8, 300, W // 2 + 8, 348], fill=(220, 38, 38))
            d.rectangle([W // 2 - 24, 316, W // 2 + 24, 332], fill=(220, 38, 38))
            cy = 452
        if st.current:
            name, text, jawab, _ = st.current
            y = cy
            for line in wrap(f"{name}: {text}", F_BODY, W - 64):
                img.paste(text_img(line, F_BODY, (255, 255, 255)), (32, y),
                          text_img(line, F_BODY, (255, 255, 255)))
                y += 30
            for line in wrap(jawab, F_BODY, W - 64):
                img.paste(text_img(line, F_BODY, acc), (32, y), text_img(line, F_BODY, acc))
                y += 30
        else:
            msg = "Menunggu pasien berikutnya..." if SCENE == "klinik" else "Penjaga menunggu klaim..."
            img.paste(text_img(msg, F_BODY, (210, 215, 225)), (32, cy),
                      text_img(msg, F_BODY, (210, 215, 225)))
        info = f"Antrean {len(st.queue)}" + (f"   VIP {len(st.vip)}" if SCENE == "gerbang" else "")
        img.paste(text_img(info, F_SMALL, acc), (24, 132), text_img(info, F_SMALL, acc))
    elif SCENE == "avatar":
        bob = math.sin(t * 2.2) * 8
        cx, cy = W // 2, 360 + bob
        d.ellipse([cx - 118, cy - 118, cx + 118, cy + 118], fill=(124, 58, 237))
        d.ellipse([cx - 92, cy - 92, cx + 92, cy + 92], fill=(252, 211, 166))
        kaget = st.mood == "kaget" and now < st.mood_until
        for dx in (-36, 36):
            r = 13 if kaget else 9
            d.ellipse([cx + dx - r, cy - 28 - r, cx + dx + r, cy - 28 + r], fill=(20, 20, 20))
        if kaget:
            d.ellipse([cx - 17, cy + 30, cx + 17, cy + 66], fill=(120, 53, 15))
        else:
            d.arc([cx - 42, cy + 8, cx + 42, cy + 72], 15, 165, fill=(120, 53, 15), width=6)
        d.rectangle([cx - 84, cy + 128, cx + 84, cy + 300], fill=(76, 29, 149))
        if st.current:
            y = 700
            for line in wrap(st.current[2], F_BODY, W - 64):
                img.paste(text_img(line, F_BODY, (255, 255, 255)), (32, y),
                          text_img(line, F_BODY, (255, 255, 255)))
                y += 30
    elif SCENE == "kutipan":
        d.ellipse([W // 2 - 150, 190, W // 2 + 150, 490], outline=acc, width=3)
        if st.quote:
            name, text = st.quote
            y = 268
            for line in wrap(f'"{text}"', F_BODY, W - 110):
                li = text_img(line, F_BODY, (255, 255, 255))
                img.paste(li, ((W - li.width) // 2, y), li)
                y += 32
            nm = text_img(f"— {name}", F_SMALL, acc)
            img.paste(nm, ((W - nm.width) // 2, y + 8), nm)
        else:
            msg = "Menunggu kutipan penonton..."
            li = text_img(msg, F_BODY, (210, 215, 225))
            img.paste(li, ((W - li.width) // 2, 320), li)
        info = f"Antrean kutipan {len(st.queue)}"
        img.paste(text_img(info, F_SMALL, acc), (24, 132), text_img(info, F_SMALL, acc))
    # Umpan event bawah + statistik
    y = H - 196
    for text, color, lahir in st.feed[-5:]:
        li = text_img(text, F_SMALL, color)
        img.paste(li, (24, y), li)
        y += 26
    stats = f"LIKE {st.likes}   GIFT {st.gifts}   FOLLOW {st.follows}"
    img.paste(text_img(stats, F_SMALL, acc), (24, H - 52), text_img(stats, F_SMALL, acc))
    if now < st.flash_until:
        d.rectangle([0, 0, W, 10], fill=acc)
    return img

def ffmpeg_cmd(dests):
    cmd = ["ffmpeg", "-hide_banner", "-loglevel", "error",
           "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{W}x{H}", "-r", str(FPS),
           "-i", "-", "-f", "lavfi", "-i", "anullsrc=channel_layout=stereo:sample_rate=44100",
           "-map", "0:v", "-map", "1:a",
           "-vf", "scale=720:1280:flags=bilinear", "-c:v", "libx264", "-preset", "superfast",
           "-tune", "animation", "-pix_fmt", "yuv420p", "-profile:v", "high",
           "-b:v", "1200k", "-maxrate", "1200k", "-bufsize", "1200k",
           "-threads", "2", "-g", str(2 * FPS), "-keyint_min", str(2 * FPS),
           "-sc_threshold", "0", "-x264-params",
           f"force-cfr=1:keyint={2 * FPS}:min-keyint={2 * FPS}:bframes=0:rc-lookahead=0",
           "-r", str(FPS), "-c:a", "aac", "-b:a", "64k", "-ar", "44100", "-ac", "2",
           "-shortest"]
    if OUT_FILE:
        return cmd + ["-y", OUT_FILE]
    if len(dests) == 1:
        return cmd + ["-rtmp_buffer", "1000", "-tcp_nodelay", "1", "-f", "flv", dests[0][1]]
    def esc(u):
        return (u.replace("\\", "\\\\").replace(":", "\\:").replace("|", "\\|")
                 .replace("[", "\\[").replace("]", "\\]"))
    slaves = "|".join(
        f"[f=flv:rtmp_buffer=1000:tcp_nodelay=1:onfail=ignore]{esc(url)}"
        for _name, url in dests)
    return cmd + ["-use_fifo", "1", "-fifo_options",
                  "queue_size=60:drop_pkts_on_overflow=1:attempt_recovery=1:"
                  "recovery_wait_time=2:restart_with_keyframe=1",
                  "-f", "tee", slaves]

def main():
    if SCENE not in TITLES:
        print(f"scene tidak dikenal: {SCENE}", flush=True)
        return 2
    dests = destinations()
    if not OUT_FILE and not dests:
        print("tidak ada tujuan live aktif; isi tujuan live di panel dulu.", flush=True)
        return 2
    print(f"scene {SCENE} mulai; tujuan: {', '.join(n for n, _ in dests) or 'berkas uji'}"
          f"{' (mode uji simulasi)' if DEMO else ''}", flush=True)
    if DEMO:
        threading.Thread(target=demo_thread, daemon=True).start()
    threading.Thread(target=youtube_thread, daemon=True).start()
    threading.Thread(target=tiktok_thread, daemon=True).start()
    proc = subprocess.Popen(ffmpeg_cmd(dests), stdin=subprocess.PIPE,
                            stderr=subprocess.PIPE)
    secrets = [u for _n, u in dests]
    try:
        secrets += [d.get("key") or "" for d in
                    json.loads(os.environ.get("BAKSO_LIVE_DESTINATIONS", "[]"))]
    except Exception:
        pass
    def _censor():
        # Log ffmpeg mencetak URL tujuan utuh; sensor semua key/URL.
        try:
            for raw in proc.stderr:
                line = raw.decode("utf-8", "ignore").strip()
                for secret in secrets:
                    if secret:
                        line = line.replace(secret, "***")
                if line and ("error" in line.lower() or "failed" in line.lower()
                             or "connection" in line.lower()):
                    print("ffmpeg:", line[:220], flush=True)
        except Exception:
            pass
    threading.Thread(target=_censor, daemon=True).start()
    st = State()
    start = time.monotonic()
    frame = 0
    try:
        while True:
            if DEMO_SECONDS and time.monotonic() - start >= DEMO_SECONDS:
                break
            while True:
                try:
                    kind, name, text = events.get_nowait()
                except queue.Empty:
                    break
                st.handle(kind, name, text)
            st.tick()
            img = draw_scene(st, time.monotonic() - start)
            proc.stdin.write(img.tobytes())
            frame += 1
            # Pacing waktu nyata: frame berikutnya pada jadwal tetap,
            # keterlambatan tidak menumpuk jadi ledakan frame.
            deadline = start + frame / FPS
            wait = deadline - time.monotonic()
            if wait > 0:
                time.sleep(wait)
            elif wait < -0.5:
                start = time.monotonic() - frame / FPS
    except (BrokenPipeError, KeyboardInterrupt):
        pass
    finally:
        try:
            proc.stdin.close()
        except Exception:
            pass
        try:
            proc.wait(timeout=10)
        except Exception:
            proc.kill()
    print(f"scene {SCENE} selesai; {frame} frame.", flush=True)
    return 0

if __name__ == "__main__":
    sys.exit(main())
