#!/usr/bin/env python3
"""Buat keypair Ed25519 harga. Private key HANYA ke file argumen
(0600), tidak pernah ke stdout/chat/log. Stdout hanya public key hex
(aman dibagikan, dipasang di panel BAKSO_HARGA_PUBKEY_HEX).
Pakai: python3 buat_kunci.py /tmp/harga-private.pem
Lalu isi isi file itu ke GitHub Secrets HARGA_ED25519_PRIVATE_KEY_PEM
lewat browser login penuh, hapus file lokal sesudahnya."""
import subprocess, sys, os
out = sys.argv[1] if len(sys.argv) > 1 else "/tmp/harga-private.pem"
subprocess.run(["openssl", "genpkey", "-algorithm", "ED25519", "-out", out],
               check=True, capture_output=True)
os.chmod(out, 0o600)
der = subprocess.run(["openssl", "pkey", "-in", out, "-pubout", "-outform", "DER"],
                     check=True, capture_output=True).stdout
print("PUBLIC_KEY_HEX=" + der[-32:].hex())
print(f"private key tersimpan di {out} (0600) - jangan tampilkan isinya")
