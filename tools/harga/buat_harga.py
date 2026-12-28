#!/usr/bin/env python3
"""Generator harga bahan Jakarta internal untuk GitHub Actions.

Algoritma SAMA dengan v1.0.157 (basis + faktor deterministik).
JUJUR: basis internal, BUKAN data pasar live eksternal.
Private key dibaca dari env HARGA_ED25519_PRIVATE_KEY_PEM (GitHub
Secrets) ke file sementara 0600, dihapus sesudah tanda tangan.
Nilai secret tidak pernah dicetak.
"""
import hashlib, json, math, os, secrets, subprocess, sys, tempfile, time

BAHAN = {  # harus sama dengan BAHAN_JAKARTA di src/warung_bakso.py
 "daging_sapi": (135000, .045), "tepung": (12000, .02), "mie": (18000, .025),
 "telur": (28000, .05), "cabai": (45000, .09), "teh": (60000, .02),
 "gula": (17500, .025), "es": (3000, .03), "susu": (22000, .03),
 "buah": (30000, .06), "minyak": (19000, .03), "gas_listrik": (15000, .015),
 "kemasan": (8000, .02), "ayam": (38000, .05), "kopi": (90000, .03),
 "keju": (110000, .03), "air": (4000, .01), "soda": (12000, .02),
 "tapioka": (14000, .025), "pangsit": (25000, .03)}

def faktor(key, now):
    amp = BAHAN[key][1]; hari = int(now // 86400)
    h = int(hashlib.sha256(f"{key}:{hari}".encode()).hexdigest()[:8], 16) / 0xffffffff
    fase = (int(hashlib.sha256(key.encode()).hexdigest()[:6], 16) % 628) / 100.0
    return 1.0 + amp * (0.6 * math.sin(now / 21600.0 + fase) + 0.8 * (h - 0.5))

def buat_payload(now=None):
    now = int(time.time() if now is None else now)
    return {"skema": 1, "basis": "Jakarta internal",
            "version": now // 21600,  # monotonic: slot 6 jam epoch
            "issued_at": now, "expires_at": now + 43200,  # 12 jam
            "nonce": secrets.token_hex(16),
            "bahan": {k: round(v[0] * faktor(k, now)) for k, v in BAHAN.items()}}

def canonical(payload):
    return json.dumps(payload, sort_keys=True, separators=(",", ":"),
                      ensure_ascii=False).encode()

def tanda_tangani(payload, pem):
    with tempfile.NamedTemporaryFile("w", delete=False) as f:
        f.write(pem); path = f.name
    os.chmod(path, 0o600)
    with tempfile.NamedTemporaryFile("wb", delete=False) as f:
        f.write(canonical(payload)); msg = f.name
    try:  # openssl Ed25519 oneshot butuh file, bukan stdin
        sig = subprocess.run(["openssl", "pkeyutl", "-sign", "-inkey", path,
                              "-rawin", "-in", msg],
                             capture_output=True, check=True).stdout
    finally:
        os.unlink(path); os.unlink(msg)
    return {"payload": payload, "sig": sig.hex()}

if __name__ == "__main__":
    pem = os.environ.get("HARGA_ED25519_PRIVATE_KEY_PEM", "")
    if not pem:
        sys.exit("HARGA_ED25519_PRIVATE_KEY_PEM kosong (GitHub Secrets belum diisi)")
    env = tanda_tangani(buat_payload(), pem)
    out = sys.argv[1] if len(sys.argv) > 1 else "harga.json"
    with open(out, "w") as f:
        json.dump(env, f, sort_keys=True)
    print(f"harga.json v{env['payload']['version']} tertulis (bertanda tangan)")
