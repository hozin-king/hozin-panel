#!/usr/bin/env python3
"""Warung Bakso Live — live interaktif YouTube Shorts.

Render vertikal 720x1280 di server (Pillow), frame dipipe ke ffmpeg.
- Ada YT_STREAM_KEY  -> live RTMP ke YouTube.
- Tanpa key          -> mode demo, menghasilkan pratinjau.mp4 (15 detik).
Stream key hanya dari env, tidak pernah ditulis ke log.
"""
import array, json, math, os, queue, random, struct, subprocess, sys, threading, time
from http.server import BaseHTTPRequestHandler, HTTPServer

W, H, FPS = 720, 1280, 24
KEY = os.environ.get("YT_STREAM_KEY", "").strip()
VIDEO_ID = os.environ.get("YT_VIDEO_ID", "").strip()
AUDIO = os.environ.get("BACKSOUND", "backsound.mp3")
DEMO_SECONDS = int(os.environ.get("DEMO_SECONDS", "15"))

events = queue.Queue()

def push(kind, name="", text=""):
    events.put({"kind": kind, "name": name[:24], "text": text[:80]})

# ---------- audio: musik sintesis sendiri + efek (tanpa copyright) ----------
SR = 44100
def _note(freq, dur, vol, kind="tri"):
    n = int(SR * dur); out = array.array("f", bytes(4 * n))
    for i in range(n):
        t = i / SR; ph = freq * t
        v = (2 * abs(2 * (ph - math.floor(ph + .5))) - 1) if kind == "tri" else math.sin(2 * math.pi * ph)
        env = min(1, i / (SR * .01)) * (1 - i / n) ** 1.4
        out[i] = v * vol * env
    return out

def _music_loop():
    # melodi pentatonik ceria + bass, progresi C-G-Am-F, 112 bpm, 8 bar
    beat = 60 / 112; bar = beat * 4
    chords = [(261.63, 329.63, 392.00), (196.00, 246.94, 293.66),
              (220.00, 261.63, 329.63), (174.61, 220.00, 261.63)] * 2
    mel = [523.25, 587.33, 659.25, 783.99, 659.25, 587.33, 523.25, 587.33,
           493.88, 587.33, 783.99, 659.25, 587.33, 493.88, 440.00, 493.88,
           523.25, 659.25, 880.00, 783.99, 659.25, 587.33, 659.25, 523.25,
           587.33, 698.46, 880.00, 783.99, 659.25, 587.33, 523.25, 0]
    total = int(SR * bar * 8); buf = array.array("f", bytes(4 * total))
    def add(samples, at):
        s = int(at * SR)
        for i, v in enumerate(samples):
            if s + i < total: buf[s + i] += v
    for b, chord in enumerate(chords):
        for beat_i in range(4):  # bass + akor petik
            add(_note(chord[0] / 2, beat * .95, .30, "sine"), b * bar + beat_i * beat)
            add(_note(chord[beat_i % 3], beat * .5, .10), b * bar + beat_i * beat + beat / 2)
    step = bar * 8 / len(mel)
    for i, f in enumerate(mel):
        if f: add(_note(f, step * 1.15, .20), i * step)
    return buf

def _sfx(kind):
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

class AudioMixer:
    """Menulis PCM s16le stereo ke pipe ffmpeg: musik loop + efek event."""
    def __init__(self, music=True):
        self.music = _music_loop() if music else None
        self.pos = 0; self.voices = []; self.lock = threading.Lock()
        self.rfd, self.wfd = os.pipe()
    def trigger(self, kind):
        with self.lock:
            self.voices.append([_sfx(kind), 0])
    def run(self):
        chunk = 2048
        try:
            while True:
                mix = array.array("f", bytes(4 * chunk))
                if self.music:
                    for i in range(chunk):
                        mix[i] += self.music[(self.pos + i) % len(self.music)] * .8
                    self.pos = (self.pos + chunk) % len(self.music)
                with self.lock:
                    alive = []
                    for samples, at in self.voices:
                        for i in range(chunk):
                            if at + i < len(samples): mix[i] += samples[at + i]
                        if at + chunk < len(samples): alive.append([samples, at + chunk])
                    self.voices = alive
                pcm = array.array("h", bytes(4 * chunk))
                for i, v in enumerate(mix):
                    s = int(max(-1, min(1, v)) * 26000)
                    pcm[2 * i] = s; pcm[2 * i + 1] = s
                os.write(self.wfd, pcm.tobytes())
        except (BrokenPipeError, OSError):
            pass
audio = None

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

def classify(name, msg):
    m = msg.lower()
    if "superchat" in m or "super chat" in m: push("superchat", name, msg)
    elif "subscribe" in m or "subs" in m:      push("subscribe", name, msg)
    elif "share" in m or "bagikan" in m:       push("share", name, msg)
    elif "like" in m:                          push("like", name, msg)
    else:                                      push("comment", name, msg)

class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        try:
            data = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}")
            classify(str(data.get("name", "Penonton")), str(data.get("text", "")))
            body = b'{"ok":true}'
        except Exception:
            body = b'{"ok":false}'
        self.send_response(200); self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body))); self.end_headers()
        self.wfile.write(body)
    def log_message(self, *a): pass

def http_server():
    HTTPServer(("127.0.0.1", 8765), Handler).serve_forever()

def yt_chat():
    if not VIDEO_ID:
        return
    try:
        import pytchat
    except ImportError:
        print("pytchat belum terpasang, live chat nonaktif (pip install pytchat)", flush=True)
        return
    chat = pytchat.create(video_id=VIDEO_ID)
    while chat.is_alive():
        for c in chat.get().sync_items():
            if getattr(c, "type", "") == "superChat":
                push("superchat", c.author.name, c.message)
            else:
                classify(c.author.name, c.message)

# ---------- render ----------
try:
    from PIL import Image, ImageDraw, ImageFont, ImageFilter
    def font(size, bold=True):
        for p in ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf" if bold
                  else "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                  "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf"):
            if os.path.exists(p):
                return ImageFont.truetype(p, size)
        return ImageFont.load_default()
    F_TITLE, F_SUB = font(50), font(24)
    F_MED, F_SMALL, F_TINY, F_MENU = font(32), font(25), font(21), font(18)
except ImportError:
    Image = None

SHIRTS = [(232, 90, 70), (66, 135, 245), (72, 199, 116), (245, 176, 65),
          (168, 102, 230), (245, 114, 182), (64, 201, 201), (250, 128, 64)]
SKINS = [(255, 219, 185), (245, 205, 170), (232, 183, 140), (198, 145, 105)]
HAIRS = [(38, 30, 28), (70, 45, 30), (20, 20, 24), (110, 72, 40), (60, 60, 70)]

def lerp(a, b, k): return a + (b - a) * k
def mix(c1, c2, k): return tuple(int(lerp(a, b, k)) for a, b in zip(c1, c2))
def clamp01(x): return max(0.0, min(1.0, x))
def ease(x): x = clamp01(x); return x * x * (3 - 2 * x)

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

_SPRITE_CACHE = {}
def paste_center(img, spr, x, y, scale=1.0, alpha=1.0):
    # varian sprite di-cache (skala/alpha dikuantisasi) agar ringan 30 fps
    key = (id(spr), round(scale * 8), round(alpha * 8))
    var = _SPRITE_CACHE.get(key)
    if var is None:
        var = spr
        if key[1] != 8:
            var = var.resize((max(2, int(spr.width * key[1] / 8)),
                              max(2, int(spr.height * key[1] / 8))))
        if key[2] < 8:
            var = var.copy()
            var.putalpha(var.getchannel("A").point(lambda a: int(a * key[2] / 8)))
        if len(_SPRITE_CACHE) > 400: _SPRITE_CACHE.clear()
        _SPRITE_CACHE[key] = var
    img.alpha_composite(var, (int(x - var.width / 2), int(y - var.height / 2)))

# kursi pelanggan: (x, y_lantai, skala, hadap)  hadap 1=kanan -1=kiri
SEATS = [(110, 1028, 1.0, 1), (268, 1054, 1.07, -1), (426, 1028, 1.0, -1),
         (556, 1054, 1.07, -1), (190, 1136, 1.13, 1), (470, 1136, 1.13, 1)]

class Scene:
    def __init__(self):
        self.customers = []
        self.steam_until = self.lamp_until = self.rain_until = self.hearts_until = self.share_until = 0
        self.seen = set()
        self.banner = ""; self.banner_kind = ""; self.banner_at = -9; self.banner_until = 0
        self.served = 0; self.likes = 0; self.subs = 0
        self.rain = [(random.randint(0, W), random.uniform(0, H), random.randint(10, 21),
                      random.uniform(330, 560)) for _ in range(42)]
        self.hearts = [(random.randint(70, 610), random.uniform(0, 1),
                        random.uniform(11, 20)) for _ in range(18)]
        self.confetti = [(random.randint(0, W), random.uniform(0, 1),
                          random.choice(SHIRTS), random.uniform(0, 6.28)) for _ in range(70)]
        self.papers = [(random.randint(60, 620), random.uniform(0, 1),
                        random.choice(SHIRTS), random.uniform(0, 6.28)) for _ in range(46)]
        self.bg = None
        self.seed = random.randint(0, 999)

    # ---------- latar statis ----------
    def background(self):
        if self.bg: return self.bg
        img = Image.new("RGBA", (W, H))
        d = ImageDraw.Draw(img, "RGBA")
        # langit gradasi malam
        for y in range(0, 820):
            d.line([(0, y), (W, y)], fill=mix((13, 18, 48), (86, 58, 96), min(1, y / 620)))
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
        self.tables(d, 0)
        self.bg = img
        return img

    def handle(self, ev, t):
        name = ev["name"] or "Penonton"
        kind = ev["kind"]
        if audio: audio.trigger("welcome" if kind == "comment" and name not in self.seen else kind)
        if kind == "comment":
            first = name not in self.seen; self.seen.add(name)
            taken = {c["seat"] for c in self.customers}
            free = [i for i in range(len(SEATS)) if i not in taken]
            if free:
                self.customers.append({
                    "name": name, "seat": free[0], "born": t,
                    "shirt": SHIRTS[(free[0] + self.seed) % len(SHIRTS)], "skin": random.choice(SKINS),
                    "hair": HAIRS[(free[0] + self.seed) % len(HAIRS)], "style": (free[0] + self.seed) % 4,
                    "bowl": "bakso" in ev["text"].lower(), "phase": random.uniform(0, 6.28)})
            self.set_banner("welcome" if first else "comment",
                            f"Selamat datang {name}!" if first else f"{name}: {ev['text']}", t)
        elif kind == "like":
            self.likes += 1; self.steam_until = t + 5; self.hearts_until = t + 4
            self.set_banner("like", f"{name} kasih LIKE! Kuah ngebul!", t)
        elif kind == "subscribe":
            self.subs += 1; self.lamp_until = t + 9
            self.set_banner("subscribe", f"{name} SUBSCRIBE! Lampu menyala!", t)
        elif kind == "share":
            self.share_until = t + 5
            self.set_banner("share", f"{name} SHARE live ini! Terima kasih!", t)
        elif kind == "superchat":
            self.rain_until = t + 6; self.lamp_until = max(self.lamp_until, t + 6)
            self.set_banner("superchat", f"SUPER CHAT dari {name}! Hujan bakso!", t)

    def set_banner(self, kind, text, t):
        self.banner_kind, self.banner = kind, text
        self.banner_at, self.banner_until = t, t + 4.2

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
        d.text((W // 2 - 10, 250), "Komentar = pelanggan datang!", font=F_SUB,
               fill=(255, 238, 214), anchor="mm")

    def sign(self, img, d, t):
        # bohlam keliling papan berkedip bergantian
        pts = [(x, 148) for x in range(104, W - 120, 42)] + [(x, 282) for x in range(104, W - 120, 42)]
        for i, (x, y) in enumerate(pts):
            on = (int(t * 2.4) + i) % 2 == 0
            d.ellipse([x - 7, y - 7, x + 7, y + 7],
                      fill=(255, 224, 140) if on else (170, 110, 70))
        # skor pil kiri/kanan
        self.pill(d, 48, 300, f"Terlayani {self.served}", (46, 160, 90))
        txt = f"Antre {len(self.customers)}"
        tw = d.textlength(txt, font=F_SMALL)
        self.pill(d, 640 - 30 - tw, 300, txt, (210, 120, 40))

    def pill(self, d, x, y, txt, color):
        tw = d.textlength(txt, font=F_SMALL)
        d.rounded_rectangle([x, y, x + tw + 30, y + 42], 21, fill=(16, 18, 34, 205),
                            outline=color, width=3)
        d.ellipse([x + 11, y + 14, x + 25, y + 28], fill=color)
        d.text((x + 33, y + 21), txt, font=F_SMALL, fill=(255, 255, 255), anchor="lm")

    def _stall_static(self, d):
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
        d.rounded_rectangle([150, 498, W - 150, 546], 10, fill=(250, 244, 226),
                            outline=(190, 60, 48), width=3)
        d.text((W // 2, 522), "BAKSO SAPI ASLI • 10 RIBU", font=F_SMALL,
               fill=(178, 44, 36), anchor="mm")
        # badan gerobak kayu
        d.rounded_rectangle([78, 734, W - 78, 922], 14, fill=(146, 96, 58))
        for x in range(104, W - 90, 52):
            d.line([(x, 742), (x, 914)], fill=(122, 78, 46), width=4)
        d.rectangle([78, 734, W - 78, 762], fill=(176, 122, 74))
        d.rectangle([78, 886, W - 78, 922], fill=(110, 72, 42))
        # roda gerobak
        for x in (150, W - 150):
            d.ellipse([x - 34, 894, x + 34, 962], fill=(52, 42, 40), outline=(150, 110, 70), width=6)
            d.ellipse([x - 9, 919, x + 9, 937], fill=(190, 150, 100))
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
        # papan menu kanan
        d.rounded_rectangle([506, 586, 636, 740], 10, fill=(38, 44, 52),
                            outline=(150, 110, 70), width=5)
        d.text((571, 612), "MENU", font=F_SMALL, fill=(255, 214, 120), anchor="mm")
        for i, (nm, pr) in enumerate([("Bakso", "10k"), ("Mie", "8k"), ("EsTeh", "5k")]):
            d.text((516, 646 + i * 32), nm, font=F_MENU, fill=(235, 240, 245), anchor="lm")
            d.text((626, 646 + i * 32), pr, font=F_MENU, fill=(255, 214, 120), anchor="rm")
    def stall(self, img, d, t):
        glow, _, puff = sprites()
        lamp_on = t < self.lamp_until
        # lampu gantung
        for i, x in enumerate((128, 288, 448, 600)):
            sway = 10 * math.sin(t * 1.7 + i * 1.3)
            d.line([(x, 492), (x + sway, 572)], fill=(40, 36, 40), width=3)
            if lamp_on:
                paste_center(img, glow, x + sway, 596, 1.7, 1.0)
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
            by = py - 16 + (i * 13) % 16 + 3 * math.sin(t * 3 + i * 1.7)
            d.ellipse([bx - 16, by - 13, bx + 16, by + 13], fill=(154, 108, 72))
            d.ellipse([bx - 7, by - 10, bx + 3, by - 3], fill=(198, 154, 110))
        for i in range(6):  # daun bawang
            gx = px - 70 + (i * 53) % 140
            gy = py - 22 + (i * 17) % 22
            d.ellipse([gx - 5, gy - 3, gx + 5, gy + 3], fill=(92, 190, 92))
        # uap animasi
        steam = 1.0 if t < self.steam_until else 0.45
        for i in range(11):
            ph = (t * 0.42 + i / 11) % 1
            x = px + 58 * math.sin(i * 2.4) + 26 * math.sin(ph * 8 + i)
            y = py - 46 - ph * 215
            paste_center(img, puff, x, y, .75 + ph * 1.6, steam * (1 - ph))
        # mangkok siap saji di meja gerobak
        for i, bx in enumerate((150, 222)):
            self.bowl(d, bx, 726, .8, steam=False)


    def seller(self, d, t):
        x, y = 340, 654
        bob = 3 * math.sin(t * 2.2)
        # badan + celemek
        d.rounded_rectangle([x - 42, y + 6 + bob, x + 42, y + 96], 16, fill=(64, 150, 170))
        d.polygon([(x - 30, y + 34 + bob), (x + 30, y + 34 + bob), (x + 38, y + 96),
                   (x - 38, y + 96)], fill=(250, 246, 236))
        # lengan mengaduk ke panci
        stir = 14 * math.sin(t * 3.4)
        d.line([(x + 36, y + 34 + bob), (x + 86, y + 52 + stir * .4)], fill=(245, 205, 170), width=17)
        d.line([(x + 86, y + 52 + stir * .4), (x + 104 + stir, y + 16)], fill=(150, 110, 70), width=7)
        d.line([(x - 36, y + 34 + bob), (x - 62, y + 74)], fill=(245, 205, 170), width=17)
        # kepala + topi koki
        d.ellipse([x - 34, y - 62 + bob, x + 34, y + 8 + bob], fill=(245, 205, 170))
        d.ellipse([x - 30, y - 88 + bob, x + 30, y - 48 + bob], fill=(252, 252, 250))
        d.rectangle([x - 34, y - 62 + bob, x + 34, y - 44 + bob], fill=(240, 240, 238))
        self.face(d, x, y - 26 + bob, 1, happy=True)
        d.arc([x - 20, y - 6 + bob, x + 20, y + 18 + bob], 10, 170, fill=(90, 60, 40), width=5)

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

    def tables(self, d, t):
        for (sx, sy, s, _f) in SEATS:
            tx, ty = sx + 76 * s, sy - 66 * s
            if tx > 592: tx = sx - 76 * s
            d.ellipse([tx - 54 * s, ty + 52 * s, tx + 54 * s, ty + 70 * s], fill=(0, 0, 0, 70))
            d.rectangle([tx - 6 * s, ty + 4 * s, tx + 6 * s, ty + 58 * s], fill=(90, 64, 48))
            d.ellipse([tx - 58 * s, ty - 16 * s, tx + 58 * s, ty + 14 * s], fill=(172, 116, 72))
            d.ellipse([tx - 58 * s, ty - 19 * s, tx + 58 * s, ty + 9 * s], fill=(202, 144, 90))
            d.rounded_rectangle([tx + 26 * s, ty - 46 * s, tx + 40 * s, ty - 12 * s], 5,
                                fill=(214, 60, 48))
            d.rectangle([tx + 29 * s, ty - 55 * s, tx + 37 * s, ty - 46 * s], fill=(250, 220, 90))
            d.polygon([(tx - 40 * s, ty - 38 * s), (tx - 18 * s, ty - 38 * s),
                       (tx - 21 * s, ty - 12 * s), (tx - 37 * s, ty - 12 * s)],
                      fill=(245, 166, 66, 225))
            d.line([(tx - 27 * s, ty - 38 * s), (tx - 17 * s, ty - 58 * s)],
                   fill=(240, 90, 120), width=4)

    def customer(self, img, d, c, t):
        sx, sy, s, face_dir = SEATS[c["seat"]]
        age = t - c["born"]
        walk = ease(age / 1.6)                       # berjalan masuk
        leave = ease((age - 12.4) / 1.4)             # pergi
        start_x = -70 if c["seat"] % 2 == 0 else W + 70
        x = lerp(start_x, sx, walk)
        if leave > 0:
            x = lerp(sx, start_x, leave)
        walking = walk < 1 or leave > 0
        step = math.sin(t * 11 + c["phase"]) if walking else 0
        bob = abs(math.sin(t * 11 + c["phase"])) * 7 if walking else 2.5 * math.sin(t * 2.4 + c["phase"])
        ground = sy
        hip = ground - 74 * s - bob
        # bayangan + bangku
        d.ellipse([x - 52 * s, ground - 8, x + 52 * s, ground + 14], fill=(0, 0, 0, 90))
        if not walking:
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
        for fx in (x - 18 * s + leg, x + 18 * s - leg):  # sepatu
            d.ellipse([fx - 15 * s, ground - 13 * s, fx + 17 * s, ground - 1], fill=(248, 248, 250))
        # badan baju + kerah + kantong
        top = hip - 96 * s
        d.rounded_rectangle([x - 42 * s, top, x + 42 * s, hip + 16 * s], int(20 * s),
                            fill=c["shirt"])
        d.polygon([(x - 16 * s, top), (x + 16 * s, top), (x, top + 22 * s)],
                  fill=mix(c["shirt"], (255, 255, 255), .45))
        d.rounded_rectangle([x + 12 * s, top + 52 * s, x + 34 * s, top + 76 * s], 5,
                            fill=mix(c["shirt"], (0, 0, 0), .18))
        # lengan: jalan berayun / duduk pegang mangkok
        if walking:
            swing = 30 * s * step
            d.line([(x - 38 * s, top + 18 * s), (x - 52 * s - swing, top + 78 * s)],
                   fill=c["skin"], width=int(15 * s))
            d.line([(x + 38 * s, top + 18 * s), (x + 52 * s + swing, top + 78 * s)],
                   fill=c["skin"], width=int(15 * s))
        else:
            d.line([(x - 38 * s, top + 18 * s), (x - 30 * s, top + 74 * s)],
                   fill=c["skin"], width=int(15 * s))
            lift = 6 * s * max(0, math.sin(t * 2.6 + c["phase"]))  # menyuap
            d.line([(x + 38 * s, top + 18 * s), (x + 34 * s, top + 66 * s - lift)],
                   fill=c["skin"], width=int(15 * s))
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
        self.face(d, x, hy + 6 * s, s, happy=not walking)
        # mangkok di depan saat duduk
        if not walking and (c["bowl"] or age > 2.6):
            self.bowl(d, x + 6 * s, top + 88 * s, .82 * s)
            _, _, puff = sprites()
            for i in range(2):
                ph = (t * .7 + i * .5 + c["phase"]) % 1
                paste_center(img, puff, x + 6 * s + 10 * math.sin(ph * 7 + i),
                             top + 52 * s - ph * 46 * s, .32 + ph * .3, (1 - ph) * .7)
        # label nama
        label = c["name"][:12]
        tw = d.textlength(label, font=F_TINY)
        ly = hy - 78 * s
        x = max(76, min(612, x))
        d.rounded_rectangle([x - tw / 2 - 12, ly - 17, x + tw / 2 + 12, ly + 17], 16,
                            fill=(14, 16, 32, 200), outline=c["shirt"], width=2)
        d.text((x, ly), label, font=F_TINY, fill=(255, 255, 255), anchor="mm")
        return age > 13.9

    def effects(self, img, d, t):
        glow, pink, _ = sprites()
        if t < self.hearts_until:  # hati beterbangan saat LIKE
            for (x, off, r) in self.hearts:
                ph = (t * .45 + off) % 1
                hx = x + 26 * math.sin(ph * 9 + off * 20)
                hy = 900 - ph * 620
                a = int(235 * math.sin(math.pi * ph))
                paste_center(img, pink, hx, hy, .8, .5 * math.sin(math.pi * ph))
                s = r * (0.7 + .3 * math.sin(t * 6 + off * 30))
                d.ellipse([hx - s, hy - s * .8, hx - s * .05, hy + s * .25], fill=(245, 84, 128, a))
                d.ellipse([hx + s * .05, hy - s * .8, hx + s, hy + s * .25], fill=(245, 84, 128, a))
                d.polygon([(hx - s * .92, hy), (hx + s * .92, hy), (hx, hy + s * 1.25)],
                          fill=(232, 62, 110, a))
        if t < self.lamp_until:  # confetti saat SUBSCRIBE
            for (x, off, col, rot) in self.confetti:
                ph = (t * .32 + off) % 1
                cx = x + 34 * math.sin(ph * 10 + rot)
                cy = 210 + ph * 780
                wob = abs(math.cos(t * 7 + rot)) * 9 + 2
                d.rectangle([cx - wob, cy - 5, cx + wob, cy + 5], fill=col + (235,))
        if t < self.share_until:  # kertas/roket beterbangan saat SHARE
            for (x, off, col, rot) in self.papers:
                ph = (t * .5 + off) % 1
                cx = x + 60 * math.sin(ph * 7 + rot); cy = 980 - ph * 700
                wob = abs(math.cos(t * 9 + rot)) * 16 + 4
                d.polygon([(cx - wob, cy), (cx, cy - 22), (cx + wob, cy), (cx, cy + 14)],
                          fill=col + (240,))
                d.line([(cx, cy + 14), (cx - 8 * math.sin(rot), cy + 40)],
                       fill=(255, 220, 150, 200), width=4)
        if t < self.rain_until:  # hujan bakso SUPER CHAT
            for (x, y0, r, spd) in self.rain:
                y = (y0 + t * spd) % (H + 90) - 45
                d.ellipse([x - r, y - r, x + r, y + r], fill=(165, 115, 75))
                d.ellipse([x - r * .4, y - r * .55, x + r * .25, y - r * .1],
                          fill=(205, 160, 112))
                d.ellipse([x + r * .1, y + r * .15, x + r * .45, y + r * .5],
                          fill=(140, 96, 62))

    def banner_draw(self, d, t):
        if t >= self.banner_until or not self.banner:
            return
        slide = ease((t - self.banner_at) / .35)
        y = lerp(H + 40, 972, slide)
        colors = {"comment": (66, 135, 245), "like": (245, 84, 128),
                  "subscribe": (245, 176, 65), "superchat": (168, 102, 230),
                  "share": (64, 201, 201), "welcome": (72, 199, 116)}
        col = colors.get(self.banner_kind, (66, 135, 245))
        d.rounded_rectangle([48, y - 34, 640, y + 34], 22, fill=(14, 16, 34, 228),
                            outline=col, width=4)
        d.ellipse([64, y - 19, 102, y + 19], fill=col)
        d.text((83, y), "!", font=F_MED, fill=(255, 255, 255), anchor="mm")
        txt = self.banner
        while d.textlength(txt, font=F_SMALL) > 500 and len(txt) > 4:
            txt = txt[:-2]
        d.text((116, y), txt, font=F_SMALL, fill=(255, 244, 214), anchor="lm")

    def draw(self, t):
        img = self.background().copy()
        d = ImageDraw.Draw(img, "RGBA")
        # bintang berkelip
        rng = random.Random(23)
        for _ in range(26):
            x, y = rng.randint(0, W), rng.randint(0, 300)
            a = int(120 + 110 * math.sin(t * 3 + x))
            d.line([(x - 7, y), (x + 7, y)], fill=(255, 250, 220, a), width=2)
            d.line([(x, y - 7), (x, y + 7)], fill=(255, 250, 220, a), width=2)
        # lampu tali melengkung di atas warung
        for (y0, sag) in [(352, 40), (380, 30)]:
            pts = [(x, y0 + sag * math.sin(math.pi * x / W)) for x in range(0, W + 1, 24)]
            d.line(pts, fill=(30, 30, 44), width=3)
            for i, x in enumerate(range(64, W - 80, 64)):
                y = y0 + sag * math.sin(math.pi * x / W)
                col = SHIRTS[i % len(SHIRTS)]
                d.line([(x, y), (x, y + 12)], fill=(30, 30, 44), width=3)
                d.ellipse([x - 9, y + 10, x + 9, y + 30], fill=col)
                d.ellipse([x - 4, y + 14, x + 2, y + 21], fill=(255, 255, 255, 170))
        self.stall(img, d, t)
        # pelanggan (yang di belakang dulu)
        alive = []
        for c in sorted(self.customers, key=lambda c: SEATS[c["seat"]][1]):
            if self.customer(img, d, c, t):
                self.served += 1
            else:
                alive.append(c)
        self.customers = alive
        self.effects(img, d, t)
        self.sign(img, d, t)
        self.banner_draw(d, t)
        # petunjuk bawah bila banner tidak tampil
        if t >= self.banner_until:
            d.rounded_rectangle([90, 946, 630, 1002], 24, fill=(14, 16, 34, 190))
            d.text((360, 974), "Ketik BAKSO • LIKE • SHARE", font=F_SMALL,
                   fill=(255, 238, 200), anchor="mm")
        return img.convert("RGB")

# ---------- ffmpeg ----------
def ffmpeg_cmd(live, audio_fd):
    cmd = ["ffmpeg", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24",
           "-s", f"{W}x{H}", "-r", str(FPS), "-i", "-"]
    has_mp3 = os.path.exists(AUDIO)
    if has_mp3:  # backsound.mp3 tetap dipakai, efek dicampur di atasnya
        cmd += ["-stream_loop", "-1", "-i", AUDIO]
    cmd += ["-f", "s16le", "-ar", str(SR), "-ac", "2", "-i", f"/dev/fd/{audio_fd}"]
    cmd += ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-b:v", "1500k", "-maxrate", "1500k", "-bufsize", "1500k",
            "-g", str(FPS * 2), "-keyint_min", str(FPS * 2), "-sc_threshold", "0",
            "-x264-params", "nal-hrd=cbr:force-cfr=1", "-c:a", "aac", "-b:a", "96k", "-ar", "44100",
            "-shortest"]
    if has_mp3:
        cmd += ["-filter_complex",
                "[1:a]volume=0.55[bg];[2:a]volume=1.0[fx];[bg][fx]amix=inputs=2:duration=first:dropout_transition=0[a]",
                "-map", "0:v", "-map", "[a]"]
    else:
        cmd += ["-map", "0:v", "-map", "1:a"]
    if live:
        cmd += ["-f", "flv", f"rtmp://a.rtmp.youtube.com/live2/{KEY}"]
    else:
        cmd += ["pratinjau.mp4"]
    return cmd

DEMO_SCRIPT = [(0.6, "comment", "Budi", "bakso satu bang!"), (2.2, "comment", "Sari", "aku juga bakso"),
               (4.0, "like", "Andi", "like"), (5.6, "comment", "Rina", "bakso pedas ya"),
               (7.4, "comment", "Joko", "bakso urat dong"), (9.0, "subscribe", "Dodi", "subscribe"),
               (10.8, "superchat", "Maya", "superchat"), (12.4, "share", "Eko", "share"),
               (13.6, "comment", "Eko", "bakso!")]

def main():
    if Image is None:
        print("Pillow belum terpasang: pip install Pillow", file=sys.stderr); return 1
    live = bool(KEY)
    print("Mode LIVE YouTube" if live else f"Mode DEMO -> pratinjau.mp4 ({DEMO_SECONDS} dtk)",
          flush=True)
    if live:
        for fn in (file_watcher, http_server, yt_chat):
            threading.Thread(target=fn, daemon=True).start()
    global audio
    audio = AudioMixer(music=not os.path.exists(AUDIO))
    threading.Thread(target=audio.run, daemon=True).start()
    proc = subprocess.Popen(ffmpeg_cmd(live, audio.rfd), stdin=subprocess.PIPE,
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, bufsize=0,
                            pass_fds=(audio.rfd,))
    scene, start, frame, fired = Scene(), time.time(), 0, set()
    try:
        while True:
            t = time.time() - start
            if not live:
                t = frame / FPS
                if t >= DEMO_SECONDS: break
                for i, (at, kind, name, msg) in enumerate(DEMO_SCRIPT):
                    if t >= at and i not in fired:
                        fired.add(i); push(kind, name, msg)
            while not events.empty():
                scene.handle(events.get(), t)
            proc.stdin.write(scene.draw(t).tobytes())
            frame += 1
            if live:
                delay = start + frame / FPS - time.time()
                if delay > 0:
                    time.sleep(delay)
                elif delay < -0.25:
                    # render tertinggal: geser jadwal, jangan kirim burst mengejar
                    start = time.time() - frame / FPS
    except (BrokenPipeError, KeyboardInterrupt):
        pass
    finally:
        try: proc.stdin.close()
        except Exception: pass
        proc.wait(timeout=30)
    print("Selesai.", "Live berhenti." if live else "pratinjau.mp4 jadi.", flush=True)
    return 0

if __name__ == "__main__":
    sys.exit(main())
