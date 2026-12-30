#!/usr/bin/env python3
"""Pendamping Hujan ASMR v1.0.194: sapa penonton baru, bacakan
nama+komentar (TTS), popup like/subscribe, volume hujan ducking.

Jalur audio: proses ini menulis PCM s16le 44100 stereo ke FIFO
yang dibaca ffmpeg Hujan sebagai input tambahan. Saat tidak ada
TTS, yang ditulis sunyi terus-menerus (dipacing waktu nyata)
supaya ffmpeg tidak kelaparan. Di filter ffmpeg, suara hujan
di-sidechaincompress oleh TTS (ducking seperti Warung Bakso:
backsound turun saat suara bicara, naik mulus sesudahnya).

Popup: teks ditulis ke berkas popup yang dibaca drawtext ffmpeg
(reload=1); popup tampil 3,0 detik, event baru menimpa yang lama.

Aturan like/subscribe (koreksi Kas 30 Des 2026): hanya SEKALI
per orang per kunjungan/sesi penonton. Keluar lalu membuka lagi
boleh disebut lagi; unsubscribe lalu subscribe lagi dalam
kunjungan yang sama TIDAK disebut lagi. YouTube tidak mengirim
event keluar/masuk penonton, jadi kunjungan didekati dengan:
sesi broadcast Hujan (video ID berganti = sesi baru) dan
ketidakaktifan chat >30 menit (kembali sesudah itu = kunjungan
baru). Penanda tidak disimpan selamanya.

Deteksi: chat broadcast Hujan via Innertube (judul hujan/asmr,
bukan Bakso), jumlah like resmi video Hujan (updated_metadata),
jumlah subscriber resmi channel (next), dan klaim chat bernama
("udah subscribe"/"udah like"). Kenaikan jumlah resmi tanpa
klaim = popup generik; klaim bernama yang berdekatan tidak
dirayakan dobel. Subscriber adalah angka channel: bila Bakso
juga live, kenaikan yang sama bisa dirayakan di kedua live;
klaim bernama tetap per chat masing-masing.

Stream key tidak pernah masuk proses ini/log.
"""
import json, os, queue, re, shutil, subprocess, sys, threading
import time, urllib.request

HANDLE = os.environ.get("YT_HANDLE", "").strip().lstrip("@")
BAKSO_VID = os.environ.get("BAKSO_VIDEO_ID", "").strip()
FIFO = os.environ.get("HUJAN_TTS_FIFO", "tts-hujan.pcm")
POPUP_FILE = os.environ.get("HUJAN_POPUP_FILE", "popup-hujan.txt")
STATE_FILE = os.environ.get("HUJAN_SAPA_STATE", "sapa-hujan.json")
TTS_VOICE = os.environ.get("HUJAN_TTS_VOICE", "ardi").strip().lower()
SR = 44100
POPUP_SECONDS = 3.0
VISIT_GAP = 1800.0          # 30 menit tidak aktif = kunjungan baru
CHAT_TTS_MIN_GAP = 2.0      # jeda antar TTS komentar biasa
BOTS = {"nightbot", "streamelements", "streamlabs", "moobot"}

_YT_HEADERS = {"User-Agent": "Mozilla/5.0 (X11; Linux x86_64) "
               "AppleWebKit/537.36 Chrome/120 Safari/537.36",
               "Accept-Language": "id-ID,id;q=0.9",
               "Cookie": "CONSENT=YES+cb; SOCS=CAI"}
_YT_CTX = {"client": {"clientName": "WEB",
                      "clientVersion": "2.20261201.00.00",
                      "hl": "id", "gl": "ID"}}

def log(msg):
    print(f"[hujan-sapa] {msg}", flush=True)

# ---------- teks ----------
def short_name(name):
    raw = (name or "").strip().lstrip("@")
    raw = re.sub(r"(?<=[a-z0-9])(?=[A-Z])", " ", raw)
    words = re.findall(r"[^\W_]+", raw, flags=re.UNICODE)
    words = [re.sub(r"\d+", "", w)[:16] for w in words]
    words = [w for w in words if len(w) > 1 or w.isalpha()]
    return " ".join(words[:2]) or "penonton"

def clean_comment(msg, maks=120):
    t = re.sub(r"https?://\S+|www\.\S+", "tautan", msg or "")
    t = re.sub(r"\s+", " ", t).strip()
    return t[:maks].strip()

_CLAIM_SUB = re.compile(
    r"\b(?:udah|sudah|baru|done|telah)\s+(?:subscribe|subs|subrek)\b"
    r"|\b(?:subscribe|subs|subrek)\s+(?:done|bang|kak|ya|nih)\b", re.I)
_CLAIM_LIKE = re.compile(
    r"\b(?:udah|sudah|baru|done|telah)\s+like\b"
    r"|\blike\s+(?:done|bang|kak|ya|nih)\b", re.I)
_NEG = re.compile(r"\b(?:jangan|belum|tidak|nggak|gak|unsubscribe|unsub)\b", re.I)

def claim_kind(msg):
    """'subscribe'/'like' bila komentar mengklaim sudah melakukannya."""
    m = (msg or "").lower()
    if _NEG.search(m):
        return ""
    if _CLAIM_SUB.search(m):
        return "subscribe"
    if _CLAIM_LIKE.search(m):
        return "like"
    return ""

# ---------- kunjungan/sesi penonton ----------
class VisitTracker:
    """Sekali per orang per kunjungan. Sesi = video ID broadcast;
    orang yang tidak aktif >VISIT_GAP lalu kembali = kunjungan
    baru (boleh disapa/disebut lagi). Unsubscribe/resubscribe
    dalam kunjungan sama tidak mengulang penanda."""
    def __init__(self, vid=""):
        self.vid = vid
        self.people = {}   # key -> {last, greeted, like, subscribe}
        self.lock = threading.Lock()
    def set_vid(self, vid):
        with self.lock:
            if vid and vid != self.vid:
                self.vid = vid
                self.people.clear()
                log(f"sesi Hujan baru {vid}: penanda sapaan/like/"
                    "subscribe direset (kunjungan baru)")
    def _person(self, key, now):
        p = self.people.get(key)
        if p is None:
            p = {"last": now, "greeted": False,
                 "like": False, "subscribe": False}
            self.people[key] = p
            return p, True
        baru = now - p["last"] > VISIT_GAP
        if baru:  # keluar lama lalu membuka lagi = kunjungan baru
            p.update(greeted=False, like=False, subscribe=False)
        p["last"] = now
        return p, baru
    def greet(self, key, now=None):
        """True hanya sapaan pertama kunjungan ini."""
        now = time.monotonic() if now is None else now
        with self.lock:
            p, _ = self._person(key, now)
            if p["greeted"]:
                return False
            p["greeted"] = True
            return True
    def claim(self, kind, key, now=None):
        """True hanya klaim like/subscribe pertama kunjungan ini."""
        now = time.monotonic() if now is None else now
        with self.lock:
            p, _ = self._person(key, now)
            if p.get(kind):
                return False
            p[kind] = True
            return True
    def touch(self, key, now=None):
        now = time.monotonic() if now is None else now
        with self.lock:
            self._person(key, now)

# ---------- popup 3,0 detik, menimpa ----------
class Popup:
    def __init__(self, path=POPUP_FILE, seconds=POPUP_SECONDS):
        self.path, self.seconds = path, seconds
        self.until, self.text = 0.0, ""
        self.lock = threading.Lock()
    def show(self, text, now=None):
        now = time.monotonic() if now is None else now
        with self.lock:
            self.text, self.until = text, now + self.seconds
            self._write(text)
    def tick(self, now=None):
        now = time.monotonic() if now is None else now
        with self.lock:
            if self.text and now >= self.until:
                self.text = ""
                self._write("")
    def _write(self, text):
        try:
            tmp = self.path + ".tmp"
            with open(tmp, "w", encoding="utf-8") as f:
                f.write(text)
            os.replace(tmp, self.path)
        except OSError as e:
            log(f"popup gagal ditulis ({e})")

# ---------- TTS -> PCM ----------
_VOICES = {"ardi": "id-ID-ArdiNeural", "gadis": "id-ID-GadisNeural",
           "ardi-pelan": "id-ID-ArdiNeural",
           "gadis-pelan": "id-ID-GadisNeural"}
def _edge_pcm(text):
    """edge-tts -> mp3 -> PCM s16le stereo 44100 via ffmpeg."""
    exe = shutil.which("edge-tts")
    if not exe:
        try:
            import edge_tts  # noqa: F401
            exe = [sys.executable, "-m", "edge_tts"]
        except Exception:
            return None
    cmd = (exe if isinstance(exe, list) else [exe]) + [
        "--voice", _VOICES.get(TTS_VOICE, "id-ID-ArdiNeural"),
        "--rate=-8%", "--text", text]
    mp3 = subprocess.run(cmd, capture_output=True, timeout=20).stdout
    if len(mp3) < 512:
        return None
    pcm = subprocess.run(
        ["ffmpeg", "-hide_banner", "-loglevel", "error", "-i", "pipe:0",
         "-f", "s16le", "-ar", str(SR), "-ac", "2", "pipe:1"],
        input=mp3, capture_output=True, timeout=20).stdout
    return pcm or None

def _espeak_pcm(text):
    exe = shutil.which("espeak-ng") or shutil.which("espeak")
    if not exe:
        return None
    wav = subprocess.run([exe, "-v", "id", "-s", "145", "-p", "40",
                          "--stdout", text],
                         capture_output=True, timeout=10).stdout
    if len(wav) < 512:
        return None
    pcm = subprocess.run(
        ["ffmpeg", "-hide_banner", "-loglevel", "error", "-i", "pipe:0",
         "-f", "s16le", "-ar", str(SR), "-ac", "2", "pipe:1"],
        input=wav, capture_output=True, timeout=10).stdout
    return pcm or None

def synth_pcm(text):
    for fn in (_edge_pcm, _espeak_pcm):
        try:
            pcm = fn(text)
        except Exception as e:
            log(f"TTS {fn.__name__} gagal ({e})")
            pcm = None
        if pcm:
            return pcm
    return None

# ---------- penulis FIFO: sunyi + TTS, pacing waktu nyata ----------
class FifoPlayer:
    """Satu penulis FIFO. Antrean (prioritas, teks); sintesis di
    thread ini juga supaya urutan bunyi = urutan antre. Sunyi
    ditulis terus dengan pacing supaya ffmpeg Hujan tidak
    kelaparan dan ducking sidechain hanya aktif saat TTS bunyi."""
    def __init__(self, fifo=FIFO):
        self.fifo = fifo
        self.q = queue.PriorityQueue(maxsize=16)
        self.seq = 0
        self.lock = threading.Lock()
        self.pending = set()
    def speak(self, text, prio=2):
        text = clean_comment(text, 220)
        if not text:
            return False
        with self.lock:
            if text in self.pending:
                return False
            self.seq += 1
            try:
                self.q.put_nowait((prio, self.seq, text))
            except queue.Full:
                log(f"antrean TTS Hujan penuh, dilewati: {text[:60]}")
                return False
            self.pending.add(text)
        return True
    def _open(self):
        if not os.path.exists(self.fifo):
            os.mkfifo(self.fifo)
        # O_WRONLY memblokir sampai ffmpeg membaca; itu memang
        # diinginkan (ffmpeg Hujan membuka FIFO sebagai input).
        return os.open(self.fifo, os.O_WRONLY)
    def run(self):
        chunk = SR // 10 * 4          # 0,1 detik stereo s16le
        silence = b"\0" * chunk
        while True:
            try:
                fd = self._open()
            except OSError as e:
                log(f"FIFO TTS gagal dibuka ({e}); coba lagi 5 detik")
                time.sleep(5)
                continue
            log("FIFO TTS Hujan tersambung ke ffmpeg")
            try:
                self._pump(fd, chunk, silence)
            except (BrokenPipeError, OSError) as e:
                log(f"FIFO TTS putus ({e}); menunggu ffmpeg Hujan lagi")
            finally:
                try:
                    os.close(fd)
                except OSError:
                    pass
    def _pump(self, fd, chunk, silence):
        next_at = time.monotonic()
        pcm, pos = b"", 0
        while True:
            if pos >= len(pcm):
                pcm, pos = b"", 0
                try:
                    _prio, _seq, text = self.q.get_nowait()
                except queue.Empty:
                    text = ""
                if text:
                    with self.lock:
                        self.pending.discard(text)
                    got = synth_pcm(text)
                    if got:
                        log(f"TTS Hujan bicara: {text[:80]}")
                        pcm = got
                    else:
                        log(f"TTS Hujan gagal sintesis: {text[:60]}")
            if pcm:
                data = pcm[pos:pos + chunk]
                if len(data) < chunk:
                    data = data + b"\0" * (chunk - len(data))
                pos += chunk
            else:
                data = silence
            os.write(fd, data)
            next_at += 0.1
            wait = next_at - time.monotonic()
            if wait > 0:
                time.sleep(wait)
            elif wait < -1.0:
                next_at = time.monotonic()  # jangan mengejar ledakan

# ---------- YouTube Innertube ----------
def _yt_api(path, payload, timeout=15):
    body = json.dumps({"context": _YT_CTX, **payload}).encode()
    req = urllib.request.Request(
        f"https://www.youtube.com/youtubei/v1/{path}", data=body,
        headers={**_YT_HEADERS, "Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read().decode("utf-8", "ignore"))

def _runs_text(obj):
    if isinstance(obj, dict):
        if "simpleText" in obj:
            return str(obj["simpleText"])
        return "".join(str(r.get("text", "")) for r in obj.get("runs", [])
                       if isinstance(r, dict))
    return ""

def _judul_hujan(t):
    t = str(t or "").lower()
    return "hujan" in t or "asmr" in t

def _live_title(vid):
    try:
        data = _yt_api("player", {"videoId": vid}, timeout=8)
        return str((data.get("videoDetails") or {}).get("title") or "")
    except Exception:
        return ""

def _is_live(vid):
    try:
        data = _yt_api("updated_metadata", {"videoId": vid}, timeout=8)
    except Exception:
        return False
    found = []
    def walk(o):
        if isinstance(o, dict):
            if "isLive" in o:
                found.append(bool(o["isLive"]))
            for v in o.values():
                walk(v)
        elif isinstance(o, list):
            for v in o:
                walk(v)
    walk(data)
    return any(found)

def detect_rain_vid(handle):
    """Broadcast Hujan: judul hujan/asmr di /streams, atau
    @handle/live bila judulnya hujan. Live Bakso tidak pernah
    dibaca di sini."""
    try:
        data = _yt_api("navigation/resolve_url",
                       {"url": f"https://www.youtube.com/@{handle}/live"},
                       timeout=8)
        vid = str(((data.get("endpoint") or {}).get("watchEndpoint")
                   or {}).get("videoId", ""))
        if re.fullmatch(r"[A-Za-z0-9_-]{11}", vid) \
                and _judul_hujan(_live_title(vid)):
            return vid
    except Exception:
        pass
    try:
        req = urllib.request.Request(
            f"https://www.youtube.com/@{handle}/streams",
            headers=_YT_HEADERS)
        with urllib.request.urlopen(req, timeout=10) as r:
            html = r.read(2_000_000).decode("utf-8", "ignore")
    except Exception:
        return ""
    seen = []
    for m in re.finditer(r'"videoId":"([A-Za-z0-9_-]{11})"', html):
        if m.group(1) not in seen:
            seen.append(m.group(1))
        if len(seen) >= 12:
            break
    for vid in seen[:10]:
        if vid == BAKSO_VID:
            continue
        if _is_live(vid) and _judul_hujan(_live_title(vid)):
            return vid
    return ""

def parse_chat(data):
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
                        out.append((str(r.get("id", "")), name, msg,
                                    str(r.get(
                                        "authorExternalChannelId", ""))))
            for v in o.values():
                walk(v)
        elif isinstance(o, list):
            for v in o:
                walk(v)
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
            for v in o.values():
                walk(v)
        elif isinstance(o, list):
            for v in o:
                walk(v)
    walk(data)
    return found[0] if found else ""

def parse_like_count(data):
    found = []
    def walk(o):
        if found:
            return
        if isinstance(o, dict):
            e = o.get("likeCountEntity")
            if isinstance(e, dict) and e:
                found.append(e)
                return
            for v in o.values():
                walk(v)
        elif isinstance(o, list):
            for v in o:
                walk(v)
    walk(data)
    if not found:
        return None
    for k in ("likeCountIfIndifferentNumber",
              "expandedLikeCountIfIndifferent"):
        raw = found[0].get(k)
        if isinstance(raw, dict):
            raw = raw.get("content")
        raw = str(raw or "").strip()
        if raw.isdigit():
            return int(raw)
    return None

def parse_subs_text(raw):
    teks = str(raw or "").strip()
    m = re.search(r"([0-9][0-9.,]*)\s*(rb|jt|k|m)?\b", teks.lower())
    if not m:
        return None
    angka, satuan = m.group(1), m.group(2)
    if not satuan:
        digit = angka.replace(".", "").replace(",", "")
        return int(digit) if digit.isdigit() else None
    try:
        nilai = float(angka.replace(".", "").replace(",", ".")
                      if angka.count(",") == 1 and angka.count(".") == 0
                      else angka.replace(",", ""))
    except ValueError:
        return None
    return int(round(nilai * {"rb": 1000, "k": 1000,
                               "jt": 1000000, "m": 1000000}[satuan]))

# ---------- mesin event ----------
class RainSapa:
    def __init__(self, player, popup):
        self.player, self.popup = player, popup
        self.visits = VisitTracker()
        self.seen_ids = set()
        self.baseline = {"like": None, "subscribe": None}
        self.named_at = {"like": [], "subscribe": []}
        self.pending = []      # {due, kind, count}
        self.last_chat_tts = 0.0
        self.lock = threading.Lock()
    def _celebrate(self, kind, name=""):
        nama = short_name(name) if name else ""
        if kind == "subscribe":
            teks_popup = (f"Terima kasih {nama} sudah subscribe!"
                          if nama else "Ada subscriber baru! Terima kasih!")
            teks_tts = (f"Terima kasih {nama} sudah subscribe."
                        if nama else "Ada subscriber baru. Terima kasih!")
        else:
            teks_popup = (f"Terima kasih {nama} sudah like!"
                          if nama else "Ada yang like! Terima kasih!")
            teks_tts = (f"Terima kasih {nama} sudah like."
                        if nama else "Ada yang like. Terima kasih!")
        self.popup.show(teks_popup)
        self.player.speak(teks_tts, prio=1)
        log(f"popup/TTS {kind} Hujan: {teks_popup}")
    def on_chat(self, mid, name, msg, channel_id=""):
        key = channel_id or name.strip().lower()
        if not key or name.strip().lower().lstrip("@") in BOTS:
            return
        with self.lock:
            if mid:
                if mid in self.seen_ids:
                    return
                self.seen_ids.add(mid)
                if len(self.seen_ids) > 800:
                    self.seen_ids = set(list(self.seen_ids)[-400:])
        self.visits.touch(key)
        kind = claim_kind(msg)
        if kind and self.visits.claim(kind, key):
            with self.lock:
                self.named_at[kind].append(time.monotonic())
            self._celebrate(kind, name)
            return
        if kind:
            log(f"klaim {kind} {short_name(name)} sudah disebut "
                "kunjungan ini; tidak diulang")
            return
        bersih = clean_comment(msg)
        if not bersih or bersih.startswith("!"):
            return
        if self.visits.greet(key):
            self.popup.show(f"Selamat datang {short_name(name)}!")
            self.player.speak(
                f"Selamat datang {short_name(name)}. {bersih}", prio=0)
            log(f"sapa penonton baru Hujan: {short_name(name)}: "
                f"{bersih[:60]}")
            return
        now = time.monotonic()
        if now - self.last_chat_tts < CHAT_TTS_MIN_GAP:
            return
        self.last_chat_tts = now
        self.player.speak(f"{short_name(name)} berkata: {bersih}", prio=2)
    def on_total(self, kind, total, now=None):
        """Kenaikan jumlah resmi. Bacaan pertama = baseline saja.
        Klaim bernama segar tidak dirayakan dobel; sisa generik
        ditahan 10 detik seperti Bakso. Turun (unlike/unsubscribe)
        tidak dirayakan dan tidak mereset penanda kunjungan."""
        now = time.monotonic() if now is None else now
        with self.lock:
            lama = self.baseline[kind]
            self.baseline[kind] = total
            if lama is None:
                log(f"baseline {kind} Hujan: {total}")
                return
            delta = total - lama
            if delta <= 0:
                return
            segar = [t for t in self.named_at[kind] if now - t < 180]
            cocok = min(delta, len(segar))
            self.named_at[kind] = segar[cocok:]
            sisa = delta - cocok
            if sisa > 0:
                self.pending.append({"due": now + 10, "kind": kind,
                                     "count": sisa})
                log(f"{kind} Hujan naik {lama} -> {total} "
                    f"(+{delta}, {cocok} cocok klaim chat)")
    def flush_pending(self, now=None):
        now = time.monotonic() if now is None else now
        with self.lock:
            due = [x for x in self.pending if x["due"] <= now]
            self.pending = [x for x in self.pending if x["due"] > now]
        for x in due:
            for _ in range(min(x["count"], 3)):
                self._celebrate(x["kind"])

# ---------- thread jaringan ----------
def chat_thread(sapa, state):
    while True:
        vid = state.get("vid", "")
        if not vid:
            time.sleep(5)
            continue
        try:
            cont = _continuation(_yt_api("next", {"videoId": vid}))
            if not cont:
                raise RuntimeError("continuation kosong")
            log(f"pembaca chat Hujan jalan untuk video {vid}")
            while state.get("vid") == vid:
                resp = _yt_api("live_chat/get_live_chat",
                               {"continuation": cont}, timeout=20)
                for mid, name, msg, cid in parse_chat(resp):
                    sapa.on_chat(mid, name, msg, cid)
                conts = ((resp.get("continuationContents") or {})
                         .get("liveChatContinuation") or {}
                         ).get("continuations") or []
                nxt, wait = "", 1.0
                for c in conts:
                    for kk in ("invalidationContinuationData",
                               "timedContinuationData",
                               "reloadContinuationData"):
                        d = c.get(kk) or {}
                        if d.get("continuation"):
                            nxt = d["continuation"]
                            wait = max(0.3, min(2.0, int(
                                d.get("timeoutMs", 1000)) / 1000))
                if not nxt:
                    raise RuntimeError("continuation habis")
                cont = nxt
                time.sleep(wait)
        except Exception as e:
            log(f"chat Hujan terputus ({type(e).__name__}); "
                "deteksi ulang 10 detik")
            time.sleep(10)

def social_thread(sapa, state):
    tick = 0
    while True:
        time.sleep(5)
        tick += 1
        sapa.flush_pending()
        sapa.popup.tick()
        vid = state.get("vid", "")
        if not vid:
            continue
        if tick % 3 == 0:      # like tiap ~15 detik
            try:
                data = _yt_api("updated_metadata", {"videoId": vid},
                               timeout=8)
                likes = parse_like_count(data)
                if likes is not None:
                    sapa.on_total("like", likes)
            except Exception:
                pass
        if tick % 6 == 0:      # subscriber tiap ~30 detik
            try:
                body = json.dumps({"context": _YT_CTX,
                                   "videoId": vid}).encode()
                req = urllib.request.Request(
                    "https://www.youtube.com/youtubei/v1/next",
                    data=body,
                    headers={**_YT_HEADERS,
                             "Content-Type": "application/json"})
                with urllib.request.urlopen(req, timeout=15) as r:
                    teks = r.read(2_000_000).decode("utf-8", "ignore")
                m = re.search(r'"subscriberCountText"\s*:\s*\{.{0,400}?'
                              r'"simpleText"\s*:\s*"([^"]+)"', teks, re.S)
                if m:
                    total = parse_subs_text(m.group(1))
                    if total is not None:
                        sapa.on_total("subscribe", total)
            except Exception:
                pass

def main():
    if not HANDLE:
        log("YT_HANDLE kosong; sapaan Hujan menunggu handle panel")
    player = FifoPlayer()
    popup = Popup()
    popup._write("")
    sapa = RainSapa(player, popup)
    state = {"vid": ""}
    threading.Thread(target=player.run, daemon=True).start()
    threading.Thread(target=chat_thread, args=(sapa, state),
                     daemon=True).start()
    threading.Thread(target=social_thread, args=(sapa, state),
                     daemon=True).start()
    while True:
        vid = detect_rain_vid(HANDLE) if HANDLE else ""
        if vid != state["vid"]:
            state["vid"] = vid
            sapa.visits.set_vid(vid)
            with sapa.lock:
                sapa.baseline = {"like": None, "subscribe": None}
                sapa.pending = []
            log(f"broadcast Hujan terdeteksi: {vid or 'belum ketemu'}")
        time.sleep(20)

if __name__ == "__main__":
    main()
