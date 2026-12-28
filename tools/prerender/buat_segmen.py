#!/usr/bin/env python3
"""Generator segmen Bakso pre-render (v1.0.161 prototipe).

Dijalankan di GitHub Actions/manual, BUKAN di sandbox live.
Membuat segmen MPEG-TS 720x1280/20fps H.264 (idle/order/like/
subscribe) dari Scene warung_bakso.py yang sama, preset lambat
(medium) supaya bitrate egress yang sama terlihat lebih tajam
daripada encode realtime superfast/ultrafast di CPU 0,35 core.
Sandbox tinggal stream-copy (-c:v copy) seperti Hujan.

Kompromi jujur: teks dinamis (nama pemesan, antre, uang) yang
terbakar di segmen adalah contoh saat generate; reaksi chat
memilih segmen berikutnya (batas segmen 2 detik), bukan overlay
teks bebas per frame. Mode lama tetap fallback.
"""
import argparse, hashlib, importlib.util, json, os, subprocess, sys, time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
sys.path.insert(0, os.path.join(ROOT, "src"))
os.environ.setdefault("BAKSO_WEB_LIVE", "0")

spec = importlib.util.spec_from_file_location(
    "warung_bakso", os.path.join(ROOT, "src", "warung_bakso.py"))
wb = importlib.util.module_from_spec(spec)
spec.loader.exec_module(wb)

VARIANTS = {
    "idle": [],
    "order": [(0.1, "order", "Penonton", "bakso mercon esteh jumbo")],
    "like": [(0.1, "like", "Penonton", "like")],
    "subscribe": [(0.1, "subscribe", "Penonton", "subscribe")],
}

def buat_segmen(nama, events, outdir, durasi, kbps, preset):
    scene = wb.Scene()
    fired = set()
    out = os.path.join(outdir, f"{nama}.ts")
    cmd = ["ffmpeg", "-y", "-v", "error", "-f", "rawvideo",
           "-pix_fmt", "rgb24", "-s", f"{wb.OUT_W}x{wb.OUT_H}",
           "-r", str(wb.FPS), "-i", "-",
           "-vf", "scale=in_range=pc:out_range=tv:out_color_matrix=bt709,format=yuv420p,setsar=1",
           "-c:v", "libx264", "-preset", preset, "-tune", "animation",
           "-profile:v", "high", "-pix_fmt", "yuv420p",
           "-b:v", f"{kbps}k", "-maxrate", f"{kbps}k",
           "-bufsize", f"{kbps}k", "-g", str(wb.FPS),
           "-keyint_min", str(wb.FPS), "-sc_threshold", "0",
           "-bf", "0", "-x264-params",
           "aq-mode=2:aq-strength=0.8:psy-rd=0.6:deblock=-1,-1",
           "-r", str(wb.FPS), "-f", "mpegts", out]
    proc = subprocess.Popen(cmd, stdin=subprocess.PIPE)
    poster = None
    frames = int(durasi * wb.FPS)
    for i in range(frames):
        t = i / wb.FPS
        for j, (at, kind, name, msg) in enumerate(events):
            if t >= at and j not in fired:
                fired.add(j)
                wb.push(kind, name, msg)
        # Proses event seperti loop live (maks 3/frame).
        for _ in range(3):
            try:
                wb._safe_handle(scene, wb.events.get_nowait(), t)
            except Exception:
                break
        img = wb._safe_draw(scene, t)
        if poster is None:
            poster = img.copy()
        proc.stdin.write(img.tobytes())
    proc.stdin.close()
    rc = proc.wait()
    if rc != 0:
        raise SystemExit(f"ffmpeg segmen {nama} gagal rc={rc}")
    poster.save(os.path.join(outdir, f"{nama}.png"))
    data = open(out, "rb").read()
    return {"file": f"{nama}.ts", "poster": f"{nama}.png",
            "durasi_detik": durasi, "bytes": len(data),
            "sha256": hashlib.sha256(data).hexdigest()}

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("outdir")
    ap.add_argument("--durasi", type=float, default=2.0)
    ap.add_argument("--kbps", type=int, default=1200)
    ap.add_argument("--preset", default="medium")
    a = ap.parse_args()
    os.makedirs(a.outdir, exist_ok=True)
    wb.prewarm_sprites()
    segmen = {n: buat_segmen(n, ev, a.outdir, a.durasi, a.kbps, a.preset)
              for n, ev in VARIANTS.items()}
    manifest = {
        "skema": 1, "dibuat_at": int(time.time()),
        "lebar": wb.OUT_W, "tinggi": wb.OUT_H, "fps": wb.FPS,
        "video_kbps": a.kbps, "preset_generate": a.preset,
        "segmen": segmen,
        "catatan": "prototipe stream-copy; teks dinamis terbakar contoh, reaksi chat memilih segmen berikutnya",
    }
    with open(os.path.join(a.outdir, "manifest.json"), "w") as f:
        json.dump(manifest, f, indent=2, ensure_ascii=False)
    print(json.dumps(manifest, indent=2, ensure_ascii=False))

if __name__ == "__main__":
    main()
