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
import json, math, os, queue, random, re, subprocess, sys, threading, time, urllib.request

W, H, FPS = 540, 960, 20
# v1.0.164 kanvas persegi isi: broadcast existing persegi, scene
# vertikal 540x960 utuh di tengah kanvas 960x960, sisi kiri/kanan
# diisi judul/cara/stats (bukan dagu hitam/crop). Piksel keluaran
# 960x960 = sama dengan upscale lama 720x1280, encode tidak naik.
# Sakelar panel sama dengan Bakso (satu broadcast/key yang sama).
KANVAS_PERSEGI = os.environ.get("BAKSO_KANVAS_PERSEGI", "1").strip() not in ("0", "false", "off", "")
SCENE = os.environ.get("LIVE_SCENE", "toko").strip() or "toko"
DEMO = os.environ.get("LIVE_DEMO", "") == "1"
DEMO_SECONDS = float(os.environ.get("LIVE_DEMO_SECONDS", "0") or 0)
OUT_FILE = os.environ.get("LIVE_OUT_FILE", "").strip()
VIDEO_ID = os.environ.get("YT_VIDEO_ID", "").strip()
YT_HANDLE = os.environ.get("YT_HANDLE", "").strip().lstrip("@")
# Area aman vertikal (koordinat render 540x960, upscale 720x1280):
# UI live YouTube/TikTok menutup kira-kira 150px atas dan 390px bawah
# pada 1280, jadi semua elemen penting di antara dua garis ini.
SAFE_TOP, SAFE_BOTTOM = 118, 668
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
_chat_ok = [time.time() if DEMO else 0]
_msgs = [0]
def _write_status():
    if DEMO: _chat_ok[0] = time.time()
    try:
        _dir = os.path.dirname(os.path.abspath(__file__))
        with open(os.path.join(_dir, ".scene-status.tmp"), "w") as f:
            json.dump({"scene": SCENE, "demo": DEMO,
                       "chat_ok": _chat_ok[0], "msgs": _msgs[0],
                       "ts": time.time()}, f)
        os.replace(os.path.join(_dir, ".scene-status.tmp"), os.path.join(_dir, "scene-status.json"))
    except Exception:
        pass
def _status_thread():
    # Denyut untuk watchdog panel: proses hidup + pembaca chat sehat.
    while True:
        _write_status()
        time.sleep(5)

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
            url = f"{server}/{key}"
            # Dedupe URL persis: key sama dua koneksi = live hitam.
            if re.match(r"rtmps?://[^\s]+$", server) and key \
                    and all(url != u for _n, u in out):
                out.append(((d.get("name") or "Tujuan")[:32], url))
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

_YT_HEADERS = {"User-Agent": "Mozilla/5.0 (X11; Linux x86_64) "
               "AppleWebKit/537.36 Chrome/120 Safari/537.36",
               "Accept-Language": "id-ID,id;q=0.9",
               "Cookie": "CONSENT=YES+cb; SOCS=CAI"}
_YT_CTX = {"client": {"clientName": "WEB",
                      "clientVersion": "2.20261201.00.00",
                      "hl": "id", "gl": "ID"}}
_seen_ids, _seen_lock = set(), threading.Lock()

def _emit(name, msg, mid=""):
    key = mid or f"{name}|{msg}"
    with _seen_lock:
        if key in _seen_ids:
            return
        _seen_ids.add(key)
        if len(_seen_ids) > 800:
            _seen_ids.clear(); _seen_ids.add(key)
    _msgs[0] += 1
    print(f"chat masuk: {name}: {msg[:80]}", flush=True)
    push("chat", name, msg)

def _yt_api(path, payload, timeout=15):
    body = json.dumps({"context": _YT_CTX, **payload}).encode()
    req = urllib.request.Request(
        f"https://www.youtube.com/youtubei/v1/{path}", data=body,
        headers={**_YT_HEADERS, "Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read().decode("utf-8", "ignore"))

def _detect_live_id(handle):
    """Video ID live terkini dari handle (broadcast berganti tiap
    restart, video ID tersimpan bisa basi). Jalur sama Warung Bakso."""
    try:
        data = _yt_api("navigation/resolve_url",
                       {"url": f"https://www.youtube.com/@{handle}/live"},
                       timeout=8)
        vid = str(((data.get("endpoint") or {}).get("watchEndpoint") or {})
                  .get("videoId", ""))
        if re.fullmatch(r"[A-Za-z0-9_-]{11}", vid):
            return vid
    except Exception:
        pass
    return ""

def _runs_text(obj):
    if isinstance(obj, dict):
        if "simpleText" in obj: return str(obj["simpleText"])
        parts = []
        for r in obj.get("runs", []):
            if isinstance(r, dict) and r.get("text"):
                parts.append(str(r["text"]))
        return "".join(parts)
    return ""

def _parse_chat(data):
    out = []
    def walk(o):
        if isinstance(o, dict):
            for k in ("liveChatTextMessageRenderer",
                      "liveChatPaidMessageRenderer"):
                r = o.get(k)
                if isinstance(r, dict):
                    name = _runs_text(r.get("authorName", {}))
                    msg = _runs_text(r.get("message", {}))
                    if name and msg:
                        out.append((str(r.get("id", "")), name, msg))
            for v in o.values(): walk(v)
        elif isinstance(o, list):
            for v in o: walk(v)
    walk(data)
    return out

def _continuation(data):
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

def _innertube_chat(vid):
    """Pembaca chat API murni Warung Bakso: next -> continuation ->
    get_live_chat. pytchat saja terbukti gagal dari IP datacenter."""
    cont = _continuation(_yt_api("next", {"videoId": vid}))
    if not cont:
        raise RuntimeError("continuation liveChatRenderer kosong")
    print(f"pembaca chat YouTube jalan untuk video {vid}.", flush=True)
    while True:
        resp = _yt_api("live_chat/get_live_chat",
                       {"continuation": cont}, timeout=20)
        _chat_ok[0] = time.time()
        for mid, name, msg in _parse_chat(resp):
            _emit(name, msg, mid)
        conts = ((resp.get("continuationContents") or {})
                 .get("liveChatContinuation") or {}).get("continuations") or []
        nxt, wait = "", 1.0
        for c in conts:
            for kk in ("invalidationContinuationData",
                       "timedContinuationData", "reloadContinuationData"):
                d = c.get(kk) or {}
                if d.get("continuation"):
                    nxt = d["continuation"]
                    wait = max(0.3, min(2.0,
                               int(d.get("timeoutMs", 1000)) / 1000))
        if not nxt:
            raise RuntimeError("continuation habis")
        cont = nxt
        time.sleep(wait)

def youtube_thread():
    while True:
        vid = (_detect_live_id(YT_HANDLE) if YT_HANDLE else "") or VIDEO_ID
        if not vid:
            print("chat YouTube: video ID live belum ketemu; "
                  "coba lagi 20 detik.", flush=True)
            time.sleep(20)
            continue
        try:
            _innertube_chat(vid)
        except Exception as e:
            print(f"chat YouTube terputus ({type(e).__name__}); "
                  "deteksi ulang 10 detik.", flush=True)
            time.sleep(10)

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
                self.food.append([random.uniform(60, W - 60), 230, now])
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
                self.fish[name] = [random.uniform(70, W - 70), random.uniform(290, 500),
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
            if text.strip():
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

F_TITLE, F_SUB, F_BODY, F_SMALL = font(30, True), font(18), font(21), font(17)

def fit_text(text, size, bold, max_w, color):
    """Teks yang pasti muat lebar area aman; font mengecil bila perlu."""
    while size > 12:
        img = text_img(text, font(size, bold), color)
        if img.width <= max_w:
            return img
        size -= 2
    return text_img(text, font(size, bold), color)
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
        d.rectangle([0, SAFE_TOP, W, SAFE_TOP + 92], fill=(0, 0, 0))
        ti = fit_text(title, 30, True, W - 168 if DEMO else W - 48, ACCENT[SCENE])
        img.paste(ti, (24, SAFE_TOP + 10), ti)
        si = fit_text(sub, 18, False, W - 48, (210, 215, 225))
        img.paste(si, (24, SAFE_TOP + 56), si)
        if SCENE == "toko":
            for i, (barang, harga) in enumerate(BARANG):
                x, y = 28 + (i % 3) * 168, 224 + (i // 3) * 76
                d.rounded_rectangle([x, y, x + 152, y + 64], 12, fill=(62, 45, 32),
                                    outline=ACCENT[SCENE], width=2)
                for j, line in enumerate(wrap(barang.title(), F_SMALL, 140)):
                    img.paste(text_img(line, F_SMALL, (255, 255, 255)),
                              (x + 10, y + 10 + j * 22), text_img(line, F_SMALL, (255, 255, 255)))
                rp = f"Rp{harga:,}".replace(",", ".")
                img.paste(text_img(rp, F_SMALL, ACCENT[SCENE]), (x + 10, y + 38),
                          text_img(rp, F_SMALL, ACCENT[SCENE]))
        elif SCENE == "akuarium":
            for x in range(30, W, 64):
                d.ellipse([x, 512, x + 44, 540], fill=(21, 101, 92))
            d.rectangle([0, 528, W, SAFE_BOTTOM], fill=(12, 74, 110))
        elif SCENE == "gerbang":
            d.rectangle([W // 2 - 110, 238, W // 2 + 110, 466], fill=(52, 40, 84),
                        outline=ACCENT[SCENE], width=5)
            d.line([W // 2, 238, W // 2, 466], fill=ACCENT[SCENE], width=4)
            for i in range(5):
                d.ellipse([W // 2 - 130, 252 + i * 46, W // 2 - 112, 270 + i * 46], fill=ACCENT[SCENE])
                d.ellipse([W // 2 + 112, 256 + i * 58, W // 2 + 130, 274 + i * 58], fill=ACCENT[SCENE])
        _bg_cache = img
    return _bg_cache.copy()

def draw_scene(st, t):
    img = background()
    d = ImageDraw.Draw(img)
    acc = ACCENT[SCENE]
    now = time.time()
    if SCENE == "toko":
        info = f"Level toko {st.level}   Penjualan Rp{st.sales:,}".replace(",", ".")
        img.paste(text_img(info, F_BODY, acc), (24, 532), text_img(info, F_BODY, acc))
    elif SCENE == "akuarium":
        for x, y, lahir in st.food:
            yy = y + (now - lahir) * 55
            if yy < 520:
                d.ellipse([x - 5, yy - 5, x + 5, yy + 5], fill=(250, 204, 21))
        for name, (x, y, fase, warna) in list(st.fish.items()):
            xx = max(72, min(W - 72, x + math.sin(t * 0.7 + fase) * 46))
            yy = y + math.sin(t * 1.6 + fase) * 14
            arah = 1 if math.cos(t * 0.7 + fase) >= 0 else -1
            d.polygon([(xx - 34 * arah, yy), (xx - 58 * arah, yy - 18), (xx - 58 * arah, yy + 18)], fill=warna)
            d.ellipse([xx - 36, yy - 20, xx + 36, yy + 20], fill=warna)
            d.ellipse([xx + 16 * arah - 4, yy - 8, xx + 16 * arah + 4, yy], fill=(10, 10, 10))
            nm = text_img(name, F_SMALL, (255, 255, 255))
            img.paste(nm, (int(xx - nm.width // 2), int(yy - 48)), nm)
        info = f"{len(st.fish)} ikan   {st.likes} makanan"
        img.paste(text_img(info, F_BODY, acc), (24, 216), text_img(info, F_BODY, acc))
    elif SCENE in ("klinik", "gerbang"):
        cy = 250 if SCENE == "klinik" else 474
        if SCENE == "klinik":
            d.ellipse([W // 2 - 52, 226, W // 2 + 52, 330], fill=(252, 211, 166))
            d.rectangle([W // 2 - 66, 330, W // 2 + 66, 438], fill=(240, 249, 255))
            d.rectangle([W // 2 - 8, 344, W // 2 + 8, 386], fill=(220, 38, 38))
            d.rectangle([W // 2 - 24, 358, W // 2 + 24, 372], fill=(220, 38, 38))
            cy = 448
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
        img.paste(text_img(info, F_SMALL, acc), (24, 216), text_img(info, F_SMALL, acc))
    elif SCENE == "avatar":
        bob = math.sin(t * 2.2) * 8
        cx, cy = W // 2, 332 + bob
        d.ellipse([cx - 96, cy - 96, cx + 96, cy + 96], fill=(124, 58, 237))
        d.ellipse([cx - 74, cy - 74, cx + 74, cy + 74], fill=(252, 211, 166))
        kaget = st.mood == "kaget" and now < st.mood_until
        for dx in (-36, 36):
            r = 13 if kaget else 9
            d.ellipse([cx + dx - r, cy - 28 - r, cx + dx + r, cy - 28 + r], fill=(20, 20, 20))
        if kaget:
            d.ellipse([cx - 17, cy + 30, cx + 17, cy + 66], fill=(120, 53, 15))
        else:
            d.arc([cx - 42, cy + 8, cx + 42, cy + 72], 15, 165, fill=(120, 53, 15), width=6)
        d.rectangle([cx - 70, cy + 104, cx + 70, cy + 196], fill=(76, 29, 149))
        if st.current:
            y = 532
            for line in wrap(st.current[2], F_BODY, W - 64):
                img.paste(text_img(line, F_BODY, (255, 255, 255)), (32, y),
                          text_img(line, F_BODY, (255, 255, 255)))
                y += 30
    elif SCENE == "kutipan":
        d.ellipse([W // 2 - 132, 248, W // 2 + 132, 512], outline=acc, width=3)
        if st.quote:
            name, text = st.quote
            y = 318
            for line in wrap(f'"{text}"', F_BODY, W - 110):
                li = text_img(line, F_BODY, (255, 255, 255))
                img.paste(li, ((W - li.width) // 2, y), li)
                y += 32
            nm = text_img(f"— {name}", F_SMALL, acc)
            img.paste(nm, ((W - nm.width) // 2, y + 8), nm)
        else:
            msg = "Menunggu kutipan penonton..."
            li = text_img(msg, F_BODY, (210, 215, 225))
            img.paste(li, ((W - li.width) // 2, 366), li)
        info = f"Antrean kutipan {len(st.queue)}"
        img.paste(text_img(info, F_SMALL, acc), (24, 216), text_img(info, F_SMALL, acc))
    # Umpan event bawah + statistik
    y = 584
    for text, color, lahir in st.feed[-2:]:
        li = text_img(text, F_SMALL, color)
        img.paste(li, (24, y), li)
        y += 26
    stats = f"LIKE {st.likes}   GIFT {st.gifts}   FOLLOW {st.follows}"
    img.paste(text_img(stats, F_SMALL, acc), (24, 638), text_img(stats, F_SMALL, acc))
    if DEMO:
        li = text_img("UJI DEMO", F_SMALL, (0, 0, 0))
        d.rounded_rectangle([W - li.width - 40, SAFE_TOP + 10,
                             W - 16, SAFE_TOP + 40], 8, fill=(250, 204, 21))
        img.paste(li, (W - li.width - 28, SAFE_TOP + 15), li)
    if now < st.flash_until:
        d.rectangle([0, 0, W, 10], fill=acc)
    if KANVAS_PERSEGI:
        update_square_side(st)
    return img

_sq_base_cache = [None]
_SQ_SIDE_BYTES = [None]
def update_square_side(st):
    """Panel samping 960x960 RGBA transparan tengah (kiri judul/cara,
    kanan stats) untuk overlay ffmpeg; cache RAM, bangun ulang
    maks 1x/2 dtk bila stats berubah. Komposisi persegi +
    transisi zoom-out/fade dikerjakan filter ffmpeg."""
    import time as _time
    acc = ACCENT[SCENE]
    judul, sub = TITLES[SCENE]
    key = (SCENE, st.likes, st.gifts, st.follows)
    now = _time.monotonic()
    cache = _sq_base_cache[0]
    if cache and (cache[0] == key or now - cache[1] < 2.0):
        return
    base = Image.new("RGBA", (960, 960), (0, 0, 0, 0))
    d = ImageDraw.Draw(base)
    for x0 in (0, 750):
        d.rectangle([x0, 0, x0 + 210, 960], fill=BG[SCENE] + (255,), outline=acc, width=3)
    def teks(cx, y, txt, size, color, bold=False):
        li = fit_text(txt, size, bold, 190, color)
        base.paste(li, (cx - li.width // 2, y), li)
    y = 40
    for k in judul.split():
        teks(105, y, k, 26, (255, 255, 255), True); y += 36
    y += 16
    for baris in wrap(sub, F_SMALL, 186):
        teks(105, y, baris, 17, acc); y += 26
    teks(855, 60, "LIVE", 30, acc, True)
    teks(855, 110, "INTERAKTIF", 20, (255, 255, 255), True)
    for i, baris in enumerate((f"LIKE {st.likes}", f"GIFT {st.gifts}",
                               f"FOLLOW {st.follows}")):
        teks(855, 190 + i * 40, baris, 19, (255, 255, 255))
    teks(855, 420, "Chat kamu", 18, acc)
    teks(855, 450, "menggerakkan", 18, acc)
    teks(855, 480, "live ini!", 18, acc)
    teks(105, 880, "Hozin Panel", 16, (200, 205, 220))
    teks(855, 880, "Buka 24 jam", 16, (200, 205, 220))
    _sq_base_cache[0] = (key, now, base)
    _SQ_SIDE_BYTES[0] = base.tobytes()

class SquareSideWriter:
    """Kirim strip samping 1x/detik; overlay ffmpeg menunggu
    frame input kedua, menulis kontinu menjaga framesync."""
    def __init__(self, wfd):
        self.wfd = wfd; self.stop = False
    def run(self):
        blank = None
        while not self.stop:
            data = _SQ_SIDE_BYTES[0]
            if data is None:
                if blank is None:
                    blank = Image.new("RGBA", (960, 960),
                                      (0, 0, 0, 0)).tobytes()
                data = blank
            try:
                view = memoryview(data)
                while view and not self.stop:
                    n = os.write(self.wfd, view)
                    view = view[n:]
            except OSError:
                return
            time.sleep(1.0)

def ffmpeg_cmd(dests, side_fd=None):
    cmd = ["ffmpeg", "-hide_banner", "-loglevel", "error",
           "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{W}x{H}", "-r", str(FPS),
           "-i", "-", "-f", "lavfi", "-i", "anullsrc=channel_layout=stereo:sample_rate=44100"]
    persegi = bool(KANVAS_PERSEGI and side_fd is not None)
    if persegi:
        cmd += ["-f", "rawvideo", "-pix_fmt", "rgba", "-s", "960x960",
                "-framerate", "1", "-i", f"/dev/fd/{side_fd}"]
        # Kanvas persegi isi + transisi zoom-out/fade 24 frame:
        # scene 540x960 utuh tengah, sisi judul/stats, latar
        # selalu terisi (tanpa frame hitam).
        fc = ("[0:v]scale=w='540+180*pow(1-min(n/24,1),3)':"
              "h='960+320*pow(1-min(n/24,1),3)':eval=frame:flags=bilinear,"
              "pad=960:1280:x='(960-iw)/2':y='(1280-ih)/2':eval=frame:"
              "color=0x101228,crop=960:960[b];"
              "[2:v]format=yuva420p,fade=t=in:st=0:d=1.2:alpha=1[s];"
              "[b][s]overlay=0:0:repeatlast=1,format=yuv420p,setsar=1[vout]")
        cmd += ["-filter_complex", fc, "-map", "[vout]", "-map", "1:a"]
    else:
        cmd += ["-map", "0:v", "-map", "1:a",
                "-vf", "scale=720:1280:flags=bilinear"]
    cmd += ["-c:v", "libx264", "-preset", "superfast",
           "-tune", "animation", "-pix_fmt", "yuv420p", "-profile:v", "high",
           "-b:v", "1200k", "-maxrate", "1200k", "-bufsize", "1200k",
           "-threads", "2", "-g", str(2 * FPS), "-keyint_min", str(2 * FPS),
           "-sc_threshold", "0", "-x264-params",
           f"force-cfr=1:keyint={2 * FPS}:min-keyint={2 * FPS}:bframes=0:rc-lookahead=0",
           "-r", str(FPS), "-c:a", "aac", "-b:a", "128k", "-ar", "44100", "-ac", "2",  # v1.0.99: 128k rekomendasi YouTube
           "-shortest"]
    if OUT_FILE:
        return cmd + ["-y", OUT_FILE]
    # v1.0.122: tujuan tunggal juga tee+fifo recovery (lihat
    # warung_bakso.py) supaya putus sesaat menyambung ulang
    # key sama, bukan membunuh ffmpeg scene.
    def esc(u):
        return (u.replace("\\", "\\\\").replace(":", "\\:").replace("|", "\\|")
                 .replace("[", "\\[").replace("]", "\\]"))
    slaves = "|".join(
        f"[f=flv:rtmp_buffer=1000:tcp_nodelay=1:onfail=ignore]{esc(url)}"
        for _name, url in dests)
    return cmd + ["-use_fifo", "1", "-fifo_options",
                  "queue_size=60:drop_pkts_on_overflow=1:attempt_recovery=1:"
                  "recover_any_error=1:max_recovery_attempts=1000:"
                  "recovery_wait_time=1:restart_with_keyframe=1",
                  "-f", "tee", slaves]

def main():
    if SCENE not in TITLES:
        print(f"scene tidak dikenal: {SCENE}", flush=True)
        return 2
    _write_status()
    threading.Thread(target=_status_thread, daemon=True).start()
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
    side_rfd = side_wfd = None
    if KANVAS_PERSEGI:
        side_rfd, side_wfd = os.pipe()
    proc = subprocess.Popen(ffmpeg_cmd(dests, side_rfd),
                            stdin=subprocess.PIPE,
                            stderr=subprocess.PIPE,
                            pass_fds=(side_rfd,) if side_rfd is not None else ())
    side_writer = None
    if side_wfd is not None:
        os.close(side_rfd)
        side_writer = SquareSideWriter(side_wfd)
        threading.Thread(target=side_writer.run, daemon=True).start()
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
            if proc.poll() is not None:
                print(f"ffmpeg scene berhenti (kode {proc.returncode}); supervisor panel menghidupkan lagi.", flush=True)
                break
            for _ in range(30):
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
        if side_writer:
            side_writer.stop = True
            try: os.close(side_wfd)
            except OSError: pass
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
