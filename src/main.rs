// Panel Server Ringan ala Pterodactyl — satu binary, tanpa dependensi eksternal.
// Fitur: login, file manager, terminal, installer aplikasi, hosting statis/PHP/proxy,
// manajer proses, status CPU/RAM/disk. UI bahasa Indonesia tertanam.
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ---------- SHA-256 (untuk hash password) ----------
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
        0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
        0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
        0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
        0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
        0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
        0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
        0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2];
    let mut h: [u32; 8] = [0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19];
    let mut msg = data.to_vec();
    let bitlen = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bitlen.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 { w[i] = u32::from_be_bytes([chunk[i*4],chunk[i*4+1],chunk[i*4+2],chunk[i*4+3]]); }
        for i in 16..64 {
            let s0 = w[i-15].rotate_right(7) ^ w[i-15].rotate_right(18) ^ (w[i-15] >> 3);
            let s1 = w[i-2].rotate_right(17) ^ w[i-2].rotate_right(19) ^ (w[i-2] >> 10);
            w[i] = w[i-16].wrapping_add(s0).wrapping_add(w[i-7]).wrapping_add(s1);
        }
        let (mut a,mut b,mut c,mut d,mut e,mut f,mut g,mut hh) = (h[0],h[1],h[2],h[3],h[4],h[5],h[6],h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh=g; g=f; f=e; e=d.wrapping_add(t1); d=c; c=b; b=a; a=t1.wrapping_add(t2);
        }
        h[0]=h[0].wrapping_add(a); h[1]=h[1].wrapping_add(b); h[2]=h[2].wrapping_add(c); h[3]=h[3].wrapping_add(d);
        h[4]=h[4].wrapping_add(e); h[5]=h[5].wrapping_add(f); h[6]=h[6].wrapping_add(g); h[7]=h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for i in 0..8 { out[i*4..i*4+4].copy_from_slice(&h[i].to_be_bytes()); }
    out
}
fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{:02x}", x)).collect() }
/// Isi buf dari /dev/urandom. Gagal = Err (fail-closed): pemanggil
/// wajib menggagalkan operasi, tidak pernah memakai byte nol/lemah
/// sebagai token, salt, password, atau OTP.
fn fill_random(buf: &mut [u8]) -> Result<(), String> {
    File::open("/dev/urandom").and_then(|mut f| f.read_exact(buf))
        .map_err(|e| format!("tidak bisa membaca /dev/urandom: {}", e))
}
fn rand_token() -> Result<String, String> {
    let mut buf = [0u8; 24];
    fill_random(&mut buf)?;
    Ok(hex(&buf))
}
fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        out.push(T[(b[0] >> 2) as usize] as char);
        out.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 { T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(b[2] & 63) as usize] as char } else { '=' });
    }
    out
}
/// WP_SECRETS_KEY baru: base64 dari 32 byte acak kriptografis (format
/// resmi WordPress AI Key Encryption). Gagal baca /dev/urandom = error,
/// tidak pernah memakai nilai lemah/nol.
fn wp_secrets_key_new() -> Result<String, String> {
    let mut buf = [0u8; 32];
    File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf))
        .map_err(|e| format!("tidak bisa membuat WP_SECRETS_KEY acak aman: {}", e))?;
    Ok(base64_encode(&buf))
}


// ---------- Enkripsi rahasia panel (v1.0.165) ----------
// Stream key/token TIDAK lagi plaintext di bakso.conf/telegram.conf.
// At-rest: XChaCha20-Poly1305, kunci perangkat panel-secret.key
// (32 byte acak, mode 600, TIDAK ikut backup/zip). Backup: rahasia
// diekspor ulang dengan KEK turunan password admin (lihat
// secrets_export_text) sehingga arsip yang didapat orang tidak bisa
// didekripsi di VPS lain tanpa password admin; restore meminta
// password itu. AAD = nama field, ciphertext tidak bisa ditukar
// antar field. Format baru v1.0.166: enc:v2:!<nonce b64url>@<ct b64url>#
// (simbol ASCII umum hanya encoding, TIDAK menambah keamanan; keamanan
// dari XChaCha20-Poly1305+kunci). Format lama enc:v1 hex dan enc:v2
// simbol lama (§¶†) tetap dibaca/migrasi saat ditulis ulang.
fn unhex(t: &str) -> Option<Vec<u8>> {
    if t.len() % 2 != 0 { return None; }
    (0..t.len()).step_by(2).map(|i| u8::from_str_radix(&t[i..i+2], 16).ok()).collect()
}

fn b64url(b:&[u8])->String{const T:&[u8]=b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";let mut o=String::new();for c in b.chunks(3){let n=c.len();let v=((c[0]as u32)<<16)|((*c.get(1).unwrap_or(&0)as u32)<<8)|(*c.get(2).unwrap_or(&0)as u32);o.push(T[(v>>18)as usize&63]as char);o.push(T[(v>>12)as usize&63]as char);if n>1{o.push(T[(v>>6)as usize&63]as char);}if n>2{o.push(T[v as usize&63]as char);}}o}
fn unb64url(t:&str)->Option<Vec<u8>>{let mut v=0u32;let mut bits=0;let mut o=Vec::new();for ch in t.bytes(){let d=match ch{b'A'..=b'Z'=>(ch-b'A')as u32,b'a'..=b'z'=>(ch-b'a'+26)as u32,b'0'..=b'9'=>(ch-b'0'+52)as u32,b'-'=>62,b'_'=>63,_=>return None};v=(v<<6)|d;bits+=6;if bits>=8{bits-=8;o.push((v>>bits)as u8);}}Some(o)}
fn secret_encrypt_with(key: &[u8; 32], field: &str, plain: &str) -> Result<String, String> {
    if plain.is_empty() { return Ok(String::new()); }
    use chacha20poly1305::{aead::{Aead, KeyInit, Payload}, XChaCha20Poly1305, XNonce};
    let mut nonce = [0u8; 24];
    fill_random(&mut nonce)?;
    let cipher = XChaCha20Poly1305::new(key.into());
    let ct = cipher.encrypt(XNonce::from_slice(&nonce),
        Payload { msg: plain.as_bytes(), aad: field.as_bytes() })
        .map_err(|_| "enkripsi rahasia gagal".to_string())?;
    Ok(format!("enc:v2:!{}@{}#", b64url(&nonce), b64url(&ct)))
}
/// Ok((nilai, terenkripsi?)). Nilai lama plaintext dikembalikan apa
/// adanya dengan terenkripsi=false supaya pemanggil memigrasi.
fn secret_decrypt_with(key: &[u8; 32], field: &str, stored: &str) -> Result<(String, bool), String> {
    if !stored.starts_with("enc:v1:") && !stored.starts_with("enc:v2:") {
        return Ok((stored.to_string(), false));
    }
    use chacha20poly1305::{aead::{Aead, KeyInit, Payload}, XChaCha20Poly1305, XNonce};
    let (nonce, ct) = if let Some(rest) = stored.strip_prefix("enc:v2:!") {
        let (n, c) = rest.split_once('@').ok_or("format rahasia terenkripsi rusak")?;
        let c = c.strip_suffix('#').ok_or("format rahasia terenkripsi rusak")?;
        (unb64url(n).filter(|n| n.len() == 24).ok_or("nonce rahasia rusak")?,
         unb64url(c).ok_or("ciphertext rahasia rusak")?)
    } else if let Some(rest) = stored.strip_prefix("enc:v2:§") {
        let (n, c) = rest.split_once('¶').ok_or("format rahasia terenkripsi rusak")?;
        let c = c.strip_suffix('†').ok_or("format rahasia terenkripsi rusak")?;
        (unb64url(n).filter(|n| n.len() == 24).ok_or("nonce rahasia rusak")?,
         unb64url(c).ok_or("ciphertext rahasia rusak")?)
    } else {
        let rest = stored.strip_prefix("enc:v1:").unwrap();
        let (nonce_hex, ct_hex) = rest.split_once(':').ok_or("format rahasia terenkripsi rusak")?;
        (unhex(nonce_hex).filter(|n| n.len() == 24).ok_or("nonce rahasia rusak")?,
         unhex(ct_hex).ok_or("ciphertext rahasia rusak")?)
    };
    let cipher = XChaCha20Poly1305::new(key.into());
    let pt = cipher.decrypt(XNonce::from_slice(&nonce),
        Payload { msg: &ct, aad: field.as_bytes() })
        .map_err(|_| "dekripsi rahasia gagal (kunci/password tidak cocok atau data diubah)".to_string())?;
    Ok((String::from_utf8(pt).map_err(|_| "rahasia bukan UTF-8".to_string())?, true))
}
fn panel_secret_key_path(st: &Arc<State>) -> PathBuf { st.home.join("panel-secret.key") }
fn read_device_key(path: &Path) -> Option<[u8; 32]> {
    let t = fs::read_to_string(path).ok()?;
    let b = unhex(t.trim())?;
    if b.len() != 32 { return None; }
    let mut k = [0u8; 32]; k.copy_from_slice(&b); Some(k)
}
/// Kunci perangkat: dibuat sekali (fail-closed, tidak pernah nol),
/// mode 600. Hilang/berubah = rahasia at-rest tidak terbaca dan
/// harus diisi ulang / restore backup dengan password admin.
fn panel_device_key(st: &Arc<State>) -> Result<[u8; 32], String> {
    let path = panel_secret_key_path(st);
    if let Some(k) = read_device_key(&path) { return Ok(k); }
    if path.exists() { return Err("panel-secret.key rusak; rahasia tidak bisa didekripsi, isi ulang stream key atau restore backup".into()); }
    let mut k = [0u8; 32];
    fill_random(&mut k)?;
    let mut f = OpenOptions::new().write(true).create_new(true).open(&path)
        .map_err(|e| format!("tidak bisa membuat panel-secret.key: {}", e))?;
    f.write_all(hex(&k).as_bytes()).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)); }
    elog(st, "kunci perangkat panel dibuat (panel-secret.key, mode 600, tidak ikut backup)");
    Ok(k)
}
fn secret_encrypt(st: &Arc<State>, field: &str, plain: &str) -> Result<String, String> {
    secret_encrypt_with(&panel_device_key(st)?, field, plain)
}
/// Dekripsi at-rest; mencoba kunci sekarang lalu kunci lama hasil
/// rotasi yang belum dibersihkan (pemulihan crash di tengah rotasi).
fn secret_decrypt(st: &Arc<State>, field: &str, stored: &str) -> Result<(String, bool), String> {
    let key = panel_device_key(st)?;
    match secret_decrypt_with(&key, field, stored) {
        Ok(v) => Ok(v),
        Err(e) => {
            let old = st.home.join("panel-secret.key.old");
            if let Some(ok) = read_device_key(&old) {
                if let Ok(v) = secret_decrypt_with(&ok, field, stored) { return Ok(v); }
            }
            Err(e)
        }
    }
}
/// Rotasi kunci perangkat: kunci lama disimpan .old sampai semua
/// conf tertulis ulang dengan kunci baru, lalu .old dihapus.
fn secret_rotate(st: &Arc<State>) -> Result<(), String> {
    let path = panel_secret_key_path(st);
    let _ = panel_device_key(st)?; // pastikan kunci lama ada
    let mut k = [0u8; 32];
    fill_random(&mut k)?;
    let tmp = st.home.join("panel-secret.key.new");
    fs::write(&tmp, hex(&k)).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)); }
    let old = st.home.join("panel-secret.key.old");
    let _ = fs::remove_file(&old);
    fs::rename(&path, &old).map_err(|e| e.to_string())?;
    if let Err(e) = fs::rename(&tmp, &path) {
        let _ = fs::rename(&old, &path);
        return Err(e.to_string());
    }
    bakso_save(st);
    tg_save(st);
    gpu_save(st);
    // Verifikasi conf terbaca dengan kunci baru sebelum .old dibuang.
    let t = fs::read_to_string(bakso_conf_path(st)).unwrap_or_default();
    let mut ok = true;
    for line in t.lines() {
        if let Some((kk, v)) = line.split_once('=') {
            if ["key", "tiktok_key", "rain_key", "saweria_token"].contains(&kk)
                && v.starts_with("enc:") && secret_decrypt_with(&k, kk, v).is_err() { ok = false; }
        }
    }
    if !ok { return Err("rotasi kunci gagal verifikasi; kunci lama dipertahankan di panel-secret.key.old".into()); }
    let _ = fs::remove_file(&old);
    elog(st, "kunci perangkat panel dirotasi; semua stream key/token dienkripsi ulang");
    security_alert_internal(st, "password/token/stream key",
        "Rotasi kunci perangkat selesai",
        "Semua stream key/token/password GPU dienkripsi ulang dengan kunci baru.");
    Ok(())
}

const VERSION: &str = env!("CARGO_PKG_VERSION");
fn panel_started() -> Instant {
    use std::sync::OnceLock;
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}
const UPDATE_REPO: &str = "hozin-king/hozin-panel";

// ---------- State ----------
#[derive(Clone)]
struct Site { name: String, folder: String, kind: String, port: u16, domain: String, primary: bool }
struct App { name: String, command: String, cwd: String, autostart: bool }
struct State {
    home: PathBuf,
    pass_hash: Mutex<String>, // argon2id:... atau legacy salt:iter:hash
    sessions: Mutex<HashMap<String, (u64, String)>>, // hash token -> (kedaluwarsa unix, cwd terminal); persisten di sessions.conf
    sites: Mutex<Vec<Site>>,
    apps: Mutex<Vec<App>>,
    procs: Mutex<HashMap<String, Child>>, // "app:<name>" / "php:<site>"
    adopted: Mutex<HashMap<String, u32>>, // proses lama diambil alih panel baru: update TIDAK mematikan aplikasi
    proc_last_exit: Mutex<HashMap<String, String>>, // v1.0.160 sebab keluar terakhir (tidak hilang saat entri child dibuang)
    install_state: Mutex<HashMap<String, String>>, // recipe -> running/done/error
    install_lock: Mutex<()>, // antrean pasang: apt tidak boleh paralel (lock dpkg)
    login_fails: Mutex<HashMap<String, (u32, Instant)>>, // ip -> (gagal, kunci sampai)
    telegram: Mutex<Telegram>,
    gpu: Mutex<Gpu>, // v1.0.184 GPU sewaan SSH + Ollama + Telegram AI
    agent: Mutex<Agent>,
    port: u16,
    update: Mutex<UpdateInfo>,
    wp: Mutex<Wp>,
    wp_show_pass: Mutex<bool>,
    otp: Mutex<Otp>,
    otp_pending: Mutex<HashMap<String, OtpPending>>,
    bakso: Mutex<Bakso>,
    rain_action: Mutex<RainActionState>, // v1.0.144: job Start/Restart/Stop Hujan async, satu instance
    rain_health: Mutex<RainHealth>, // v1.0.151: crash-loop/backoff/alasan terakhir Hujan
    bakso_uji_until: Mutex<u64>, // mode Uji Ramai hidup sampai unix ini (0 = mati); tidak persisten
    preview_viewers: Mutex<usize>, // penonton pratinjau MJPEG aktif (panel+publik)
    web_viewers: Mutex<HashMap<String, Instant>>, // penonton HLS publik aktif (id -> terakhir minta playlist)
    web_downloads: Mutex<usize>, // unduhan segmen HLS bersamaan
    stats_cache: Mutex<Option<(Instant, SysStats)>>,
    supervisor_off: Mutex<HashSet<String>>, // dihentikan internal/manual sesi ini: supervisor umum tidak menghidupkan lagi
    manual_off: Mutex<HashSet<String>>, // v1.0.119: Stop MANUAL persisten (manual-off.txt); supervisor/brutal/auto-start menghormati sampai Start manual
    net: Mutex<NetState>,
    github_webhook_last: Mutex<u64>, // terakhir webhook GitHub valid diterima (unix)
    github_deliveries: Mutex<Vec<String>>, // id pengiriman webhook terakhir (anti dobel)
    last_updated: Mutex<(String, u64)>, // (versi, unix) panel terakhir diupdate; persisten di last-update.conf
}
#[derive(Clone, Default)]
struct UpdateInfo { checked: u64, latest: String, notes: String, url: String, checksum_url: String, available: bool, state: String, error: String, progress: u32, stage: String, etag: String }
#[derive(Clone)]
struct Wp { site: String, db: String, user: String, pass: String,
            db_mode: String, db_host: String, db_port: u16,
            db_ssl: bool, db_ssl_ca: bool,
            // konfigurasi eksternal terakhir, dipertahankan walau mode lokal
            ext_host: String, ext_port: u16, ext_db: String, ext_user: String,
            ext_pass: String, ext_ssl: bool } // db_mode: local|external
impl Default for Wp {
    fn default() -> Self { Wp { site: String::new(), db: String::new(), user: String::new(),
        pass: String::new(), db_mode: "local".into(), db_host: "127.0.0.1".into(), db_port: 3306,
        db_ssl: false, db_ssl_ca: false,
        ext_host: String::new(), ext_port: 3306, ext_db: String::new(), ext_user: String::new(),
        ext_pass: String::new(), ext_ssl: true } }
}
impl Wp { fn external(&self) -> bool { self.db_mode == "external" } }
#[derive(Clone)]
struct Otp { email: String, enabled: bool, devices: Vec<(String, u64, String)>, // hash, kedaluwarsa, ip terakhir
             smtp_host: String, smtp_port: u16, smtp_user: String, smtp_pass: String, smtp_from: String }
impl Default for Otp { fn default() -> Self { Otp { email: String::new(), enabled: false, devices: Vec::new(),
    smtp_host: String::new(), smtp_port: 587, smtp_user: String::new(), smtp_pass: String::new(), smtp_from: String::new() } } }
#[derive(Clone, Default)]
struct RainActionState { id: u64, generation: u64, action: String, state: String, message: String,
    stage: String, started_at: u64, stage_started_at: u64, deadline_at: u64,
    timeout_secs: u64, finished_at: u64 }
#[derive(Clone, Default)]
struct RainHealth { fails: u32, next_attempt_at: u64, last_reason: String,
    last_exit: String, last_started_at: u64, last_died_at: u64 }
#[derive(Clone, Default)]
struct RainSource { id: u64, name: String, info: String, enabled: bool }
#[derive(Clone, Default)]
struct LiveDest { id: String, name: String, server: String, key: String, enabled: bool }
#[derive(Clone, Default)]
struct Bakso { key: String, video_id: String, handle: String, installed: bool, saweria_token: String, saweria_qr: String, price: i64, menu_prices: std::collections::BTreeMap<String, i64>, tiktok_server: String, tiktok_key: String, tiktok_user: String, tts_voice: String, destinations: Vec<LiveDest>, active_live: String, scene_until: u64, bot_enabled: bool, bot_welcome: bool, bot_commands: bool, bot_spam: bool, bot_timer_mins: u64, bot_welcome_text: String, bot_timer_text: String, bot_custom: String, rain_enabled: bool, rain_server: String, rain_key: String, rain_started: u64, rain_name: String, rain_source_name: String, rain_source_info: String, rain_sources: Vec<RainSource>, rain_audio_chain_applied: u64, telegram_source: String, egress_budget_kbps: u32, egress_cadangan_kbps: u32 }
struct OtpPending { code_hash: String, expiry: Instant, attempts: u32, ip: String }
#[derive(Clone)]
struct Agent { mode: String, token_hash: String } // mode: off|read|write
impl Default for Agent { fn default() -> Self { Agent { mode: "off".into(), token_hash: String::new() } } }
#[derive(Clone, Default)]
struct Telegram { token: String, chat_id: String, interval_hours: u64, enabled: bool, last_backup: u64, last_result: String,
    // Identitas bot dari getMe (v1.0.187): cache memori saja,
    // tidak disimpan ke conf, token tidak pernah ditampilkan.
    bot_username: String, bot_name: String, bot_checked_at: u64 }
#[derive(Clone)]
struct Gpu { host: String, port: u16, user: String, password: String, auth: String,
    private_key: String, model: String,
    mode: String, endpoint_url: String, endpoint_key: String, endpoint_model: String,
    telegram_ai: bool, status: String, busy: bool, chat_busy: bool,
    // Job chat async (v1.0.189): POST /api/gpu/chat langsung
    // kembali, generate jalan di thread latar, UI polling
    // status. Dulu request menunggu generate dan UI abort
    // 15 detik padahal model bisa memuat >15 detik.
    chat_job: u64, chat_state: String, chat_answer: String,
    chat_error: String, chat_started: u64, chat_took: u64,
    log: Vec<String>, tg_offset: i64,
    // Sesi chat Telegram (v1.0.187): riwayat tanya-jawab di
    // memori saja, /newchat atau /start mengosongkannya.
    tg_history: Vec<(String, String)> }
impl Default for Gpu {
    fn default() -> Self { Gpu { host: String::new(), port: 22, user: "root".into(),
        password: String::new(), auth: String::new(), private_key: String::new(),
        model: "qwen2.5-coder:14b".into(),
        mode: String::new(), endpoint_url: String::new(),
        endpoint_key: String::new(), endpoint_model: String::new(),
        telegram_ai: false,
        status: "belum diatur".into(), busy: false, chat_busy: false,
        chat_job: 0, chat_state: String::new(), chat_answer: String::new(),
        chat_error: String::new(), chat_started: 0, chat_took: 0,
        log: Vec::new(), tg_offset: 0, tg_history: Vec::new() } }
}
impl State {
    fn conf(&self, name: &str) -> PathBuf { self.home.join(name) }
    fn save_sites(&self) {
        let s = self.sites.lock().unwrap();
        let txt: Vec<String> = s.iter().map(|x| format!("{}\t{}\t{}\t{}\t{}\t{}", x.name, x.folder, x.kind, x.port, x.domain, if x.primary {"utama"} else {""})).collect();
        let _ = fs::write(self.conf("sites.tsv"), txt.join("\n"));
    }
    fn save_apps(&self) {
        let s = self.apps.lock().unwrap();
        let txt: Vec<String> = s.iter().map(|x| format!("{}\t{}\t{}\t{}", x.name, x.command, x.cwd, if x.autostart {"auto"} else {""})).collect();
        let _ = fs::write(self.conf("apps.tsv"), txt.join("\n"));
    }
}

// ---------- Util ----------
fn jesc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""), '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"), '\r' => o.push_str("\\r"), '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}
fn urldecode(s: &str) -> String {
    let b = s.as_bytes(); let mut o = Vec::new(); let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => { o.push(b' '); i += 1; }
            b'%' if i + 2 < b.len() => {
                let h = std::str::from_utf8(&b[i+1..i+3]).unwrap_or("");
                o.push(u8::from_str_radix(h, 16).unwrap_or(b'%')); i += 3;
            }
            c => { o.push(c); i += 1; }
        }
    }
    String::from_utf8_lossy(&o).into_owned()
}
fn form(body: &[u8]) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for pair in String::from_utf8_lossy(body).split('&') {
        if let Some((k, v)) = pair.split_once('=') { m.insert(urldecode(k), urldecode(v)); }
    }
    m
}
fn query(qs: &str) -> HashMap<String, String> { form(qs.as_bytes()) }
fn mime(p: &str) -> &'static str {
    match p.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "html"|"htm" => "text/html; charset=utf-8", "css" => "text/css",
        "js" => "text/javascript", "json" => "application/json",
        "png" => "image/png", "jpg"|"jpeg" => "image/jpeg", "gif" => "image/gif",
        "svg" => "image/svg+xml", "ico" => "image/x-icon", "webp" => "image/webp",
        "txt"|"md"|"log" => "text/plain; charset=utf-8", "pdf" => "application/pdf",
        "zip" => "application/zip", "mp4" => "video/mp4", "mp3" => "audio/mpeg",
        "woff2" => "font/woff2", "xml" => "application/xml",
        _ => "application/octet-stream",
    }
}
fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

// ---------- HTTP ----------
struct Req { method: String, path: String, qs: String, headers: HashMap<String, String>, body: Vec<u8>, ip: String }
fn read_req(stream: &mut TcpStream) -> Option<Req> {
    stream.set_read_timeout(Some(Duration::from_secs(30))).ok()?;
    let mut buf = Vec::new(); let mut tmp = [0u8; 8192];
    let head_end;
    loop {
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") { head_end = p + 4; break; }
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 { return None; }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() > 1_000_000 { return None; }
    }
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.lines();
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let full = parts.next()?.to_string();
    let (path, qs) = match full.split_once('?') {
        Some((p, q)) => (urldecode(p), q.to_string()),
        None => (urldecode(&full), String::new()),
    };
    let mut headers = HashMap::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') { headers.insert(k.trim().to_lowercase(), v.trim().to_string()); }
    }
    let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut body = buf[head_end..].to_vec();
    while body.len() < len {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 { break; }
        body.extend_from_slice(&tmp[..n]);
        if body.len() > 200_000_000 { break; }
    }
    body.truncate(len);
    let ip = stream.peer_addr().map(|a| a.ip().to_string()).unwrap_or_default();
    Some(Req { method, path, qs, headers, body, ip })
}
fn respond(stream: &mut TcpStream, code: u16, ctype: &str, body: &[u8], extra: &str) {
    respond_parts(stream, code, ctype, &[body], extra);
}
/// Sama seperti respond(), tetapi badan ditulis dari beberapa potong
/// tanpa menyalin/menggabung dulu (dipakai HTML /admin 151 KB yang
/// status loginnya disuntik di tengah: v1.0.127).
fn respond_parts(stream: &mut TcpStream, code: u16, ctype: &str, parts: &[&[u8]], extra: &str) {
    let status = match code { 200=>"OK",201=>"Created",206=>"Partial Content",302=>"Found",303=>"See Other",400=>"Bad Request",401=>"Unauthorized",404=>"Not Found",416=>"Range Not Satisfiable",500=>"Internal Server Error",502=>"Bad Gateway",503=>"Service Unavailable",_=>"OK" };
    let len: usize = parts.iter().map(|p| p.len()).sum();
    let head = format!("HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: SAMEORIGIN\r\nReferrer-Policy: no-referrer\r\n{}\r\n", code, status, ctype, len, extra);
    let _ = stream.write_all(head.as_bytes());
    for p in parts { let _ = stream.write_all(p); }
}
fn json(stream: &mut TcpStream, code: u16, body: String) { respond(stream, code, "application/json", body.as_bytes(), "X-Robots-Tag: noindex, nofollow\r\nCache-Control: no-store\r\n"); }
fn err(stream: &mut TcpStream, code: u16, msg: &str) { json(stream, code, format!("{{\"ok\":false,\"error\":\"{}\"}}", jesc(msg))); }

// ---------- Resep pasang aplikasi ----------
struct Recipe { id: &'static str, name: &'static str, check: &'static [&'static str], install: &'static str, note: &'static str }
const RECIPES: &[Recipe] = &[
    Recipe { id:"python", name:"Python 3 + pip", check:&["python3","python"], install:"apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y python3 python3-pip python3-venv", note:"Untuk bot & script Python" },
    Recipe { id:"node", name:"Node.js 20", check:&["node","nodejs"], install:"apt-get update && apt-get install -y curl ca-certificates && curl -fsSL https://deb.nodesource.com/setup_20.x | bash - && DEBIAN_FRONTEND=noninteractive apt-get install -y nodejs", note:"Untuk app JavaScript/TypeScript" },
    Recipe { id:"php", name:"PHP + PHP-FPM", check:&["php"], install:"apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y php php-fpm php-cli php-mysql php-curl php-gd php-mbstring php-xml php-zip", note:"Untuk situs PHP (panel memakai php built-in server per situs)" },
    Recipe { id:"nginx", name:"Nginx", check:&["nginx"], install:"apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y nginx", note:"Web server (tanpa systemd, jalankan manual: nginx)" },
    Recipe { id:"ffmpeg", name:"FFmpeg", check:&["ffmpeg"], install:"apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y ffmpeg", note:"Untuk streaming/konversi video" },
    Recipe { id:"git", name:"Git", check:&["git"], install:"apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y git", note:"Clone repo" },
    Recipe { id:"mariadb", name:"MariaDB (MySQL)", check:&["mariadb","mysql","mariadbd","mysqld"], install:"apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y mariadb-server && mkdir -p /run/mysqld && chown mysql:mysql /run/mysqld && (mysqld_safe --skip-grant-tables=0 >/var/log/mariadb.log 2>&1 &) && sleep 5 && echo 'MariaDB jalan di 127.0.0.1:3306'", note:"Database MySQL-compatible, jalan manual tanpa systemd" },
    Recipe { id:"postgres", name:"PostgreSQL", check:&["psql","postgres"], install:"apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y postgresql && su postgres -c '/usr/lib/postgresql/*/bin/pg_ctl -D /etc/postgresql/*/main start' || service postgresql start || echo 'cek manual: pg_lsclusters'", note:"Database PostgreSQL" },
    Recipe { id:"wordpress", name:"WordPress (sekali klik)", check:&["wordpress-panel"], install:"", note:"PHP + WordPress resmi, database MariaDB lokal atau MySQL eksternal (mis. Altare), wp-config otomatis. Buka lewat HTTPS." },
    Recipe { id:"bakso", name:"Warung Bakso Live (YouTube+TikTok)", check:&["warung-bakso-panel"], install:"", note:"Live interaktif YouTube Shorts + TikTok: komentar/gift jadi pelanggan. Isi stream key, Pasang & Start." },
    Recipe { id:"redis", name:"Redis", check:&["redis-server","redis-cli"], install:"apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y redis-server && (redis-server --daemonize yes --protected-mode no --bind 127.0.0.1) && echo 'Redis jalan di 127.0.0.1:6379'", note:"Cache/database in-memory" },
];
/// PATH lengkap untuk deteksi & proses anak. Proses panel yang start dari
/// start.sh/nohup sering hanya punya PATH sempit (tanpa /usr/sbin, tempat
/// nginx/mariadbd tinggal) — itu yang membuat status "Belum terpasang"
/// tidak berubah walau apt berhasil.
const COMMON_BIN_DIRS: &[&str] = &[
    "/usr/local/sbin", "/usr/local/bin", "/usr/sbin", "/usr/bin", "/sbin", "/bin",
    "/opt/bin", "/root/.local/bin",
];
fn full_path() -> String {
    let mut dirs: Vec<String> = std::env::var("PATH").unwrap_or_default()
        .split(':').filter(|d| !d.is_empty()).map(|d| d.to_string()).collect();
    for d in COMMON_BIN_DIRS { if !dirs.iter().any(|x| x == d) { dirs.push(d.to_string()); } }
    dirs.join(":")
}
fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    { p.is_file() }
}
/// Cari binary di PATH proses + lokasi umum. PANEL_EXTRA_BIN_DIRS (dipisah ':')
/// untuk lokasi tidak standar / pengujian deteksi.
fn which_path(cmd: &str) -> Option<PathBuf> {
    if cmd.contains('/') {
        let p = PathBuf::from(cmd);
        return if is_executable(&p) { Some(p) } else { None };
    }
    let mut dirs: Vec<PathBuf> = full_path().split(':').filter(|d| !d.is_empty()).map(PathBuf::from).collect();
    if let Ok(extra) = std::env::var("PANEL_EXTRA_BIN_DIRS") {
        for d in extra.split(':').filter(|d| !d.is_empty()) { dirs.push(PathBuf::from(d)); }
    }
    dirs.iter().map(|d| d.join(cmd)).find(|p| is_executable(p))
}
fn which(cmd: &str) -> bool { which_path(cmd).is_some() }
fn recipe_binary(r: &Recipe) -> Option<PathBuf> {
    r.check.iter().find_map(|c| which_path(c))
}

// ---------- Status ----------
fn read_u64(p: &Path) -> Option<u64> {
    fs::read_to_string(p).ok()?.trim().parse().ok()
}
/// Folder cgroup proses ini lalu leluhurnya sampai /sys/fs/cgroup (v2),
/// supaya limit yang dipasang di cgroup induk tetap terbaca.
fn cgroup_dirs() -> Vec<PathBuf> {
    // PANEL_CGROUP_DIR: override untuk setup cgroup tidak standar / pengujian
    if let Ok(d) = std::env::var("PANEL_CGROUP_DIR") {
        if !d.is_empty() { return vec![PathBuf::from(d)]; }
    }
    let mut dirs = Vec::new();
    if let Ok(t) = fs::read_to_string("/proc/self/cgroup") {
        for l in t.lines() {
            if let Some(rest) = l.strip_prefix("0::") {
                let mut d = PathBuf::from("/sys/fs/cgroup").join(rest.trim_start_matches('/'));
                loop {
                    dirs.push(d.clone());
                    if d == Path::new("/sys/fs/cgroup") { break; }
                    match d.parent() { Some(p) => d = p.to_path_buf(), None => break }
                }
            }
        }
    }
    if dirs.is_empty() { dirs.push(PathBuf::from("/sys/fs/cgroup")); }
    dirs
}
/// (limit RAM container, RAM terpakai container) dari cgroup v2/v1, bila ada.
fn cgroup_mem() -> Option<(u64, u64)> {
    let dirs = cgroup_dirs();
    let mut limit: Option<u64> = None;
    for d in &dirs {
        if let Ok(t) = fs::read_to_string(d.join("memory.max")) {
            let t = t.trim();
            if t != "max" {
                if let Ok(v) = t.parse::<u64>() { limit = Some(limit.map_or(v, |l: u64| l.min(v))); }
            }
        }
    }
    if let Some(lim) = limit {
        let cur = dirs.iter().find_map(|d| read_u64(&d.join("memory.current"))).unwrap_or(0);
        // inactive_file = cache yang bisa dibuang, bukan RAM yang benar-benar dipakai
        let inactive = dirs.iter().find_map(|d| {
            fs::read_to_string(d.join("memory.stat")).ok().and_then(|t| {
                t.lines().find(|l| l.starts_with("inactive_file "))
                    .and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<u64>().ok())
            })
        }).unwrap_or(0);
        return Some((lim, cur.saturating_sub(inactive)));
    }
    // cgroup v1
    let lim = read_u64(Path::new("/sys/fs/cgroup/memory/memory.limit_in_bytes"))?;
    if lim >= (1u64 << 60) { return None; } // nilai "tanpa limit" v1 sangat besar
    let used = read_u64(Path::new("/sys/fs/cgroup/memory/memory.usage_in_bytes")).unwrap_or(0);
    Some((lim, used))
}
/// Kuota CPU container dalam core (mis. 1.25) dari cpu.max cgroup, bila ada.
fn cgroup_cpu_cores() -> Option<f64> {
    let mut cores: Option<f64> = None;
    for d in cgroup_dirs() {
        if let Ok(t) = fs::read_to_string(d.join("cpu.max")) {
            let mut it = t.split_whitespace();
            if let (Some(q), Some(p)) = (it.next(), it.next()) {
                if q != "max" {
                    if let (Ok(q), Ok(p)) = (q.parse::<f64>(), p.parse::<f64>()) {
                        if p > 0.0 { let c = q / p; cores = Some(cores.map_or(c, |x: f64| x.min(c))); }
                    }
                }
            }
        }
    }
    if cores.is_some() { return cores; }
    let q = read_u64(Path::new("/sys/fs/cgroup/cpu/cpu.cfs_quota_us"))? as f64;
    let p = read_u64(Path::new("/sys/fs/cgroup/cpu/cpu.cfs_period_us"))? as f64;
    if q > 0.0 && p > 0.0 { Some(q / p) } else { None }
}
fn cgroup_cpu_usage_usec() -> Option<u64> {
    for d in cgroup_dirs() {
        if let Ok(t) = fs::read_to_string(d.join("cpu.stat")) {
            for l in t.lines() {
                if let Some(v) = l.strip_prefix("usage_usec ") { return v.trim().parse().ok(); }
            }
        }
    }
    read_u64(Path::new("/sys/fs/cgroup/cpu/cpuacct.usage")).map(|ns| ns / 1000)
}
// v1.0.152 metric CPU jujur (koreksi Kas 28 Des 12:41 WIB): konsol
// Altare menunjukkan 38,95% dari kuota 125% (1,25 core, terpakai
// +-0,49 core) sedangkan panel lama menampilkan 0,35 core/102,7%.
// Sebab: panel mengambil kuota cpu.max TERKECIL dari semua level
// cgroup leluhur (level sub-cgroup proses panel) lalu menyebutnya
// kuota container, dan usage level terdalam dibagi kuota itu.
// Sekarang dibedakan tegas: kuota sandbox = level finite terluar
// (angka yang sama dengan konsol Altare), kuota efektif = level
// finite terkecil yang benar-benar membatasi proses panel, usage
// dalam core untuk keduanya, dan throttling cpu.stat
// (nr_throttled/throttled_usec) sebagai bukti apakah batas efektif
// benar-benar menggigit. Tanpa bukti throttling, kualitas live
// tidak diturunkan hanya karena angka sub-cgroup.
#[derive(Clone, Default)]
struct CpuLevel {
    quota: Option<f64>, usage_usec: u64,
    nr_throttled: u64, throttled_usec: u64,
}
fn cpu_max_parse(t: &str) -> Option<f64> {
    let mut it = t.split_whitespace();
    let (q, p) = (it.next()?, it.next()?);
    if q == "max" { return None; }
    let (q, p) = (q.parse::<f64>().ok()?, p.parse::<f64>().ok()?);
    if p > 0.0 && q > 0.0 { Some(q / p) } else { None }
}
fn cpu_stat_parse(t: &str) -> (u64, u64, u64) {
    let (mut usage, mut nr, mut thr) = (0u64, 0u64, 0u64);
    for l in t.lines() {
        let mut it = l.split_whitespace();
        if let (Some(k), Some(v)) = (it.next(), it.next()) {
            let v: u64 = v.parse().unwrap_or(0);
            match k {
                "usage_usec" => usage = v,
                "nr_throttled" => nr = v,
                "throttled_usec" => thr = v,
                _ => {}
            }
        }
    }
    (usage, nr, thr)
}
/// Level cgroup terdalam -> terluar, hanya yang cpu.stat terbaca.
fn cgroup_cpu_levels() -> Vec<CpuLevel> {
    let mut out = Vec::new();
    for d in cgroup_dirs() {
        if let Ok(t) = fs::read_to_string(d.join("cpu.stat")) {
            let (usage_usec, nr_throttled, throttled_usec) = cpu_stat_parse(&t);
            let quota = fs::read_to_string(d.join("cpu.max")).ok()
                .and_then(|m| cpu_max_parse(&m));
            out.push(CpuLevel { quota, usage_usec, nr_throttled, throttled_usec });
        }
    }
    out
}
#[derive(Clone, Default)]
struct CpuMetric {
    pct_sandbox: f64, pct_efektif: f64,
    used_cores_sandbox: f64, used_cores_efektif: f64,
    quota_sandbox: f64, quota_efektif: f64,
    throttled_ms_per_s: f64, nr_throttled_per_s: f64,
    levels: Vec<f64>,
}
fn cpu_metric() -> CpuMetric {
    use std::sync::Mutex;
    // (waktu, usage terdalam, usage level kuota terluar, throttled, nr, hasil terakhir)
    static LAST: Mutex<Option<(Instant, u64, u64, u64, u64, CpuMetric)>> = Mutex::new(None);
    let levels = cgroup_cpu_levels();
    let finite: Vec<f64> = levels.iter().filter_map(|l| l.quota).collect();
    let quota_efektif = finite.iter().cloned().fold(f64::INFINITY, f64::min);
    // Level terluar berkuota finite = kuota sandbox ala konsol Altare.
    let sandbox_level = levels.iter().rev().find(|l| l.quota.is_some());
    let quota_sandbox = sandbox_level.and_then(|l| l.quota).unwrap_or(0.0);
    let usage_deep = levels.first().map(|l| l.usage_usec).unwrap_or(0);
    let usage_sandbox = sandbox_level.map(|l| l.usage_usec).unwrap_or(usage_deep);
    // Throttling dibaca di level berkuota terkecil (batas yang menggigit).
    let thr_level = levels.iter().filter(|l| l.quota.is_some())
        .min_by(|a, b| a.quota.partial_cmp(&b.quota).unwrap_or(std::cmp::Ordering::Equal));
    let (throttled, nr) = thr_level.map(|l| (l.throttled_usec, l.nr_throttled)).unwrap_or((0, 0));
    let mut last = LAST.lock().unwrap();
    let now_i = Instant::now();
    let mut m = CpuMetric {
        quota_sandbox,
        quota_efektif: if quota_efektif.is_finite() { quota_efektif } else { 0.0 },
        levels: finite,
        ..Default::default()
    };
    match &*last {
        Some(prev) if now_i.duration_since(prev.0) >= Duration::from_millis(200) => {
            let dt = now_i.duration_since(prev.0).as_secs_f64();
            if dt > 0.0 {
                m.used_cores_efektif = usage_deep.saturating_sub(prev.1) as f64 / 1e6 / dt;
                m.used_cores_sandbox = usage_sandbox.saturating_sub(prev.2) as f64 / 1e6 / dt;
                m.throttled_ms_per_s = throttled.saturating_sub(prev.3) as f64 / 1000.0 / dt;
                m.nr_throttled_per_s = nr.saturating_sub(prev.4) as f64 / dt;
            }
            if m.quota_sandbox > 0.0 {
                m.pct_sandbox = (m.used_cores_sandbox / m.quota_sandbox * 100.0).min(999.0);
            }
            if m.quota_efektif > 0.0 {
                m.pct_efektif = (m.used_cores_efektif / m.quota_efektif * 100.0).min(999.0);
            }
            *last = Some((now_i, usage_deep, usage_sandbox, throttled, nr, m.clone()));
            m
        }
        Some(prev) => {
            let mut m2 = prev.5.clone();
            m2.quota_sandbox = m.quota_sandbox;
            m2.quota_efektif = m.quota_efektif;
            m2.levels = m.levels;
            m2
        }
        None => {
            *last = Some((now_i, usage_deep, usage_sandbox, throttled, nr, m.clone()));
            m
        }
    }
}
/// CPU per proses (core terpakai) dari delta utime+stime /proc.
/// Cmdline hanya untuk klasifikasi label, TIDAK pernah dikeluarkan
/// (bisa mengandung stream key). v1.0.153 CPU->RAM: sampel maks
/// tiap 5 detik, label pid+starttime di-cache RAM (cmdline tidak
/// dibaca ulang; panel 0,13 core, kuota efektif 0,35 throttling).
fn cpu_procs_sample() -> Vec<(String, u32, f64)> {
    use std::sync::Mutex;
    static LAST: Mutex<Option<(Instant, HashMap<u32, (u64, String)>, Vec<(String, u32, f64)>)>> =
        Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    let now_i = Instant::now();
    if let Some(prev) = &*last {
        if now_i.duration_since(prev.0) < Duration::from_millis(5000) {
            return prev.2.clone();
        }
    }
    let mut cur: HashMap<u32, (u64, String)> = HashMap::new();
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
            let Ok(stat) = fs::read_to_string(format!("/proc/{}/stat", pid)) else { continue };
            let Some(rest) = stat.rsplit(") ").next() else { continue };
            let f: Vec<&str> = rest.split_whitespace().collect();
            // rest mulai field 3 (state): utime field 14 -> indeks 11, stime 15 -> 12.
            if f.len() < 13 { continue; }
            let ticks: u64 = f[11].parse::<u64>().unwrap_or(0)
                + f[12].parse::<u64>().unwrap_or(0);
            static LABELS: Mutex<Option<HashMap<u32, (u64, String)>>> = Mutex::new(None);
            let starttime: u64 = f.get(19).and_then(|x| x.parse().ok()).unwrap_or(0);
            let cached_label = {
                let mut g = LABELS.lock().unwrap();
                let m = g.get_or_insert_with(HashMap::new);
                if m.len() > 512 { m.retain(|p, _| Path::new(&format!("/proc/{}", p)).exists()); }
                m.get(&pid).filter(|(st, _)| *st == starttime).map(|(_, l)| l.clone())
            };
            if let Some(label) = cached_label {
                if !label.is_empty() { cur.insert(pid, (ticks, label)); }
                continue;
            }
            let cmd = fs::read(format!("/proc/{}/cmdline", pid))
                .map(|b| String::from_utf8_lossy(&b).replace('\0', " "))
                .unwrap_or_default();
            let label = if pid == std::process::id() || cmd.contains("hozin-panel") {
                "Panel"
            } else if cmd.contains("ffmpeg") && (cmd.contains("hujan-loop")
                || cmd.contains("sumber-live") || cmd.contains("daftar-sumber-hujan")
                || cmd.contains("sumber-")) {
                "Hujan ASMR (ffmpeg)"
            } else if cmd.contains("ffmpeg") {
                "Bakso encode/HLS (ffmpeg)"
            } else if cmd.contains("main.py") && cmd.contains("python") {
                "Warung Bakso (render/chat/TTS)"
            } else if cmd.contains("live_scenes.py") {
                "Live scene lain (python)"
            } else if cmd.contains("mariadbd") || cmd.contains("mysqld") {
                "MariaDB"
            } else if cmd.contains("php") {
                "WordPress (PHP)"
            } else if cmd.contains("tar ") || cmd.contains("gzip") || cmd.contains("curl") {
                "Backup/unduh (tar/curl)"
            } else {
                let mut g = LABELS.lock().unwrap();
                if let Some(m) = g.as_mut() { m.insert(pid, (starttime, String::new())); }
                continue;
            };
            {
                let mut g = LABELS.lock().unwrap();
                if let Some(m) = g.as_mut() { m.insert(pid, (starttime, label.to_string())); }
            }
            cur.insert(pid, (ticks, label.to_string()));
        }
    }
    let mut out: Vec<(String, u32, f64)> = Vec::new();
    if let Some(prev) = &*last {
        let dt = now_i.duration_since(prev.0).as_secs_f64();
        if dt > 0.0 {
            // CLK_TCK Linux = 100 pada x86_64/arm64 sandbox.
            let mut agg: HashMap<String, (u32, f64)> = HashMap::new();
            for (pid, (ticks, label)) in &cur {
                if let Some((pticks, _)) = prev.1.get(pid) {
                    let cores = ticks.saturating_sub(*pticks) as f64 / 100.0 / dt;
                    let ent = agg.entry(label.clone()).or_insert((*pid, 0.0));
                    ent.1 += cores;
                }
            }
            for (label, (pid, cores)) in agg {
                if cores >= 0.003 { out.push((label, pid, cores)); }
            }
            out.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
            out.truncate(8);
        }
    }
    *last = Some((now_i, cur, out.clone()));
    out
}
fn host_cpu_counters() -> (u64, u64) {
    let t = fs::read_to_string("/proc/stat").unwrap_or_default();
    let l = t.lines().next().unwrap_or("");
    let v: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
    if v.len() >= 4 { (v[3] + v.get(4).copied().unwrap_or(0), v.iter().sum()) } else { (0, 0) }
}
/// Persen CPU dari selisih dua sampel; sampler latar memanggil ini tiap
/// 250 ms. TIDAK pernah tidur: sampel pertama/kurang dari 50 ms
/// mengembalikan nilai terakhir (refresh data maks 100 ms).
fn cpu_pct(cores_quota: Option<f64>) -> f64 {
    use std::sync::Mutex;
    static LAST: Mutex<Option<(Instant, u64, u64, u64, f64)>> = Mutex::new(None);
    let sample = || { let (idle, total) = host_cpu_counters();
        (Instant::now(), cgroup_cpu_usage_usec().unwrap_or(0), idle, total) };
    let mut last = LAST.lock().unwrap();
    let cur = sample();
    match *last {
        Some(prev) if cur.0.duration_since(prev.0) >= Duration::from_millis(50) => {
            let v = cpu_pct_calc((prev.0, prev.1, prev.2, prev.3), cur, cores_quota);
            *last = Some((cur.0, cur.1, cur.2, cur.3, v));
            v
        }
        Some(prev) => prev.4,
        None => { *last = Some((cur.0, cur.1, cur.2, cur.3, 0.0)); 0.0 }
    }
}
fn cpu_pct_calc(prev: (Instant, u64, u64, u64), cur: (Instant, u64, u64, u64), cores_quota: Option<f64>) -> f64 {
    if let Some(cores) = cores_quota {
        if cur.1 > prev.1 && cores > 0.0 {
            let dt = cur.0.duration_since(prev.0).as_micros() as f64;
            if dt > 0.0 { return ((cur.1 - prev.1) as f64 / (dt * cores) * 100.0).min(999.0); }
        }
        return 0.0;
    }
    if cur.3 > prev.3 {
        return 100.0 * (1.0 - (cur.2 - prev.2) as f64 / (cur.3 - prev.3) as f64);
    }
    0.0
}
fn mem_info() -> (u64, u64) {
    let t = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let get = |k: &str| -> u64 {
        t.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse().ok()).unwrap_or(0) * 1024
    };
    (get("MemTotal:"), get("MemAvailable:"))
}
fn disk_info(path: &Path) -> (u64, u64) {
    use std::sync::Mutex;
    static CACHE: Mutex<Option<(Instant, String, u64, u64)>> = Mutex::new(None);
    let key = path.to_string_lossy().into_owned();
    {
        let c = CACHE.lock().unwrap();
        if let Some((t, p, total, avail)) = &*c {
            if *p == key && t.elapsed() < Duration::from_secs(5) { return (*total, *avail); }
        }
    }
    let mut result = (0u64, 0u64);
    if let Ok(o) = Command::new("df").arg("-k").arg(path).output() {
        let t = String::from_utf8_lossy(&o.stdout).into_owned();
        if let Some(l) = t.lines().nth(1) {
            let v: Vec<&str> = l.split_whitespace().collect();
            if v.len() >= 4 {
                result = (v[1].parse::<u64>().unwrap_or(0) * 1024,
                          v[3].parse::<u64>().unwrap_or(0) * 1024);
            }
        }
    }
    *CACHE.lock().unwrap() = Some((Instant::now(), key, result.0, result.1));
    result
}
fn du_compute(path: &str) -> u64 {
    let mut v = Command::new("du").args(["-sb", path]).output().ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next().and_then(|x| x.parse::<u64>().ok()))
        .unwrap_or(0);
    if v == 0 {
        // du tidak ada / gagal (mis. path kosong dari env): hitung sendiri
        fn walk(p: &Path, total: &mut u64, depth: u32) {
            if depth > 40 { return; }
            if let Ok(rd) = fs::read_dir(p) {
                for e in rd.flatten() {
                    let path = e.path();
                    if let Ok(md) = e.metadata() {
                        if md.is_dir() && !md.file_type().is_symlink() { walk(&path, total, depth + 1); }
                        else { *total += md.len(); }
                    }
                }
            }
        }
        let mut total = 0u64;
        walk(Path::new(path), &mut total, 0);
        v = total;
    }
    v
}
/// Ukuran folder (du) cache 60 detik, stale-while-revalidate: refresh
/// yang menemukan cache basi langsung memakai nilai lama dan du jalan
/// di thread latar, tidak pernah memblokir respons status.
fn du_cached(path: &str) -> u64 {
    use std::sync::Mutex;
    static CACHE: Mutex<Option<(Instant, String, u64, bool)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap();
    if let Some((t, p, v, refreshing)) = &mut *c {
        if p == path {
            if t.elapsed() < Duration::from_secs(60) { return *v; }
            let stale = *v;
            if !*refreshing {
                *refreshing = true;
                let path2 = path.to_string();
                std::thread::spawn(move || {
                    let v2 = du_compute(&path2);
                    *CACHE.lock().unwrap() = Some((Instant::now(), path2, v2, false));
                });
            }
            return stale;
        }
    }
    drop(c);
    let v = du_compute(path);
    *CACHE.lock().unwrap() = Some((Instant::now(), path.to_string(), v, false));
    v
}
#[derive(Clone)]
pub struct SysStats {
    pub cpu: f64, pub cpu_cores: f64, pub cpu_scope: &'static str,
    pub cpu_metric: CpuMetric, pub cpu_procs: Vec<(String, u32, f64)>,
    pub mem_total: u64, pub mem_used: u64, pub mem_scope: &'static str,
    pub disk_total: u64, pub disk_used: u64, pub disk_scope: &'static str,
    pub net_rx_kbps: f64, pub net_tx_kbps: f64,
    pub net_rx_total: u64, pub net_tx_total: u64,
    pub net_rx_hist: Vec<f64>, pub net_tx_hist: Vec<f64>,
}
/// Statistik jujur: kuota container (cgroup) bila terbaca; kalau tidak,
/// angka host node ditandai scope "host" supaya UI tidak menampilkannya
/// seolah kuota milik pengguna.
fn sys_stats(home: &Path) -> SysStats {
    let metric = cpu_metric();
    // cpu/cpu_cores = angka sandbox (cocok konsol Altare: persen
    // dari kuota terluar). Kuota efektif sub-cgroup + throttling +
    // CPU per proses ikut di cpu_metric/cpu_procs, tidak disembunyikan.
    let (cpu_cores, cpu_scope) = if metric.quota_sandbox > 0.0 {
        (metric.quota_sandbox, "container")
    } else {
        (std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64, "host")
    };
    let cpu = if metric.quota_sandbox > 0.0 {
        metric.pct_sandbox
    } else {
        cpu_pct(None)
    };
    let (host_mt, host_ma) = mem_info();
    let (mem_total, mem_used, mem_scope) = match cgroup_mem() {
        Some((lim, used)) if lim > 0 && (host_mt == 0 || lim < host_mt) => (lim, used.min(lim), "container"),
        _ => (host_mt, host_mt.saturating_sub(host_ma), "host"),
    };
    let conf = panel_conf(home);
    let quota_gb: f64 = std::env::var("PANEL_DISK_QUOTA_GB").ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| conf.get("disk_quota_gb").cloned())
        .and_then(|v| v.trim().parse().ok()).unwrap_or(0.0);
    let (disk_total, disk_used, disk_scope) = if quota_gb > 0.0 {
        // PANEL_DISK_PATH bisa terpasang tapi kosong (install.sh meneruskannya
        // apa adanya) - itu yang membuat du gagal dan terpakai tampil 0 B.
        let path = std::env::var("PANEL_DISK_PATH").ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| conf.get("disk_path").cloned().filter(|v| !v.trim().is_empty()))
            .unwrap_or_else(|| "/root".into());
        ((quota_gb * 1_073_741_824.0) as u64, du_cached(&path), "container")
    } else {
        let (dt, da) = disk_info(home);
        (dt, dt.saturating_sub(da), "host")
    };
    SysStats {
        cpu, cpu_cores, cpu_scope,
        cpu_metric: metric, cpu_procs: cpu_procs_sample(),
        mem_total, mem_used, mem_scope, disk_total, disk_used, disk_scope,
        net_rx_kbps: 0.0, net_tx_kbps: 0.0, net_rx_total: 0, net_tx_total: 0,
        net_rx_hist: Vec::new(), net_tx_hist: Vec::new(),
    }
}

// ---------- Jaringan: laju KB/s + total persisten ----------
// Sumber /proc/net/dev (netns container/sandbox). Total masuk/keluar
// disimpan di network-totals.conf dan TIDAK reset saat panel/sandbox
// restart: counter kernel yang reset terdeteksi (cur < last) lalu
// hitungan dilanjutkan dari counter baru, total lama dipertahankan.
#[derive(Clone, Default)]
struct NetState {
    total_rx: u64, total_tx: u64,       // total tercatat panel (persisten)
    last_rx: u64, last_tx: u64,         // counter kernel terakhir terbaca
    last_at: Option<Instant>,
    rx_kbps: f64, tx_kbps: f64,
    hist_rx: Vec<f64>, hist_tx: Vec<f64>, // KB/s, maks 240 sampel (60 dtk)
    last_save: Option<Instant>,
    loaded: bool,
}
fn net_conf_path(home: &Path) -> PathBuf { home.join("network-totals.conf") }
fn net_load(home: &Path) -> NetState {
    let mut n = NetState::default();
    for line in fs::read_to_string(net_conf_path(home)).unwrap_or_default().lines() {
        if let Some((k, v)) = line.split_once('=') {
            let val: u64 = v.trim().parse().unwrap_or(0);
            match k.trim() {
                "total_rx" => n.total_rx = val,
                "total_tx" => n.total_tx = val,
                "last_rx" => n.last_rx = val,
                "last_tx" => n.last_tx = val,
                _ => {}
            }
        }
    }
    n.loaded = net_conf_path(home).exists();
    n
}
fn net_save(home: &Path, n: &NetState) {
    let txt = format!("total_rx={}\ntotal_tx={}\nlast_rx={}\nlast_tx={}\n",
        n.total_rx, n.total_tx, n.last_rx, n.last_tx);
    let tmp = home.join("network-totals.conf.tmp");
    if fs::write(&tmp, txt).is_ok() {
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)); }
        let _ = fs::rename(&tmp, net_conf_path(home));
    }
}
/// Baca counter byte masuk/keluar dari /proc/net/dev. Loopback dilewati;
/// interface virtual (docker/veth/bridge) dilewati bila ada interface
/// nyata, supaya tidak dobel hitung di host. PANEL_NET_DEV_FILE untuk tes.
fn net_counters() -> Option<(u64, u64)> {
    let path = std::env::var("PANEL_NET_DEV_FILE").ok()
        .filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "/proc/net/dev".into());
    let t = fs::read_to_string(&path).ok()?;
    net_parse(&t)
}
fn net_parse(t: &str) -> Option<(u64, u64)> {
    let mut real = (0u64, 0u64); let mut any = (0u64, 0u64); let mut found = false;
    for line in t.lines() {
        let Some((iface, rest)) = line.split_once(':') else { continue };
        let iface = iface.trim();
        if iface.is_empty() || iface == "lo" { continue; }
        let v: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if v.len() < 16 { continue; }
        found = true;
        any.0 += v[0]; any.1 += v[8];
        let virtual_iface = ["docker", "veth", "br-", "virbr", "cni", "flannel"]
            .iter().any(|p| iface.starts_with(p));
        if !virtual_iface { real.0 += v[0]; real.1 += v[8]; }
    }
    if !found { None } else if real != (0, 0) { Some(real) } else { Some(any) }
}
/// Delta counter: normal cur-last; counter reset (restart sandbox/
/// interface) -> seluruh counter baru dihitung, total tidak mundur.
fn net_delta(cur: u64, last: u64) -> u64 { if cur >= last { cur - last } else { cur } }
/// Sampel jaringan: perbarui laju, riwayat grafik, total persisten.
/// Dipanggil sampler latar tiap 250 ms; simpan ke disk maks 1x/detik.
fn net_sample(st: &Arc<State>) -> (f64, f64, u64, u64, Vec<f64>, Vec<f64>) {
    let mut n = st.net.lock().unwrap();
    if let Some((cur_rx, cur_tx)) = net_counters() {
        let now_i = Instant::now();
        if !n.loaded {
            // Pertama kali v1.0.33 jalan: total mulai dari counter
            // container saat ini (full sejak sandbox menyala), lalu
            // diakumulasi terus dan disimpan.
            n.total_rx = cur_rx; n.total_tx = cur_tx;
            n.last_rx = cur_rx; n.last_tx = cur_tx;
            n.loaded = true;
            net_save(&st.home, &n);
            n.last_save = Some(now_i);
        } else if let Some(prev) = n.last_at {
            let dt = now_i.duration_since(prev).as_secs_f64();
            if dt >= 0.05 {
                let drx = net_delta(cur_rx, n.last_rx);
                let dtx = net_delta(cur_tx, n.last_tx);
                n.total_rx = n.total_rx.saturating_add(drx);
                n.total_tx = n.total_tx.saturating_add(dtx);
                n.rx_kbps = drx as f64 / dt / 1024.0;
                n.tx_kbps = dtx as f64 / dt / 1024.0;
                let hrx = (n.rx_kbps * 10.0).round() / 10.0;
                let htx = (n.tx_kbps * 10.0).round() / 10.0;
                n.hist_rx.push(hrx);
                n.hist_tx.push(htx);
                if n.hist_rx.len() > 240 { let ex = n.hist_rx.len() - 240; n.hist_rx.drain(..ex); }
                if n.hist_tx.len() > 240 { let ex = n.hist_tx.len() - 240; n.hist_tx.drain(..ex); }
                n.last_rx = cur_rx; n.last_tx = cur_tx;
                // v1.0.153: simpan total jaringan maks 30 detik sekali.
                    if n.last_save.map(|t| now_i.duration_since(t) >= Duration::from_secs(30)).unwrap_or(true) {
                    net_save(&st.home, &n);
                    n.last_save = Some(now_i);
                }
            }
        } else {
            // Sampel pertama setelah panel restart: selisih sejak panel
            // mati tetap masuk total (counter kernel terus jalan),
            // laju belum diketahui -> 0 sampai sampel berikutnya.
            n.total_rx = n.total_rx.saturating_add(net_delta(cur_rx, n.last_rx));
            n.total_tx = n.total_tx.saturating_add(net_delta(cur_tx, n.last_tx));
            n.last_rx = cur_rx; n.last_tx = cur_tx;
            net_save(&st.home, &n);
            n.last_save = Some(now_i);
        }
        n.last_at = Some(now_i);
    }
    (n.rx_kbps, n.tx_kbps, n.total_rx, n.total_tx, n.hist_rx.clone(), n.hist_tx.clone())
}
fn net_apply(st: &Arc<State>, ss: &mut SysStats) {
    let (rx, tx, trx, ttx, hrx, htx) = net_sample(st);
    ss.net_rx_kbps = rx; ss.net_tx_kbps = tx;
    ss.net_rx_total = trx; ss.net_tx_total = ttx;
    ss.net_rx_hist = hrx; ss.net_tx_hist = htx;
}
/// Statistik dari cache sampler latar (diperbarui tiap 1 detik;
/// v1.0.85: 250 ms membuang CPU sandbox 1,25 core yang dibutuhkan
/// live, grafik jaringan tetap cukup halus di 1 detik):
/// /api/status menjawab dari RAM dalam <1 ms, polling cepat UI tidak
/// membebani CPU (tidak ada df/du/tidur di jalur request).
fn stats_cached(st: &Arc<State>) -> SysStats {
    {
        let c = st.stats_cache.lock().unwrap();
        if let Some((t, ss)) = &*c {
            if t.elapsed() < Duration::from_secs(4) { return ss.clone(); }
        }
    }
    let mut ss = sys_stats(&st.home);
    net_apply(st, &mut ss);
    *st.stats_cache.lock().unwrap() = Some((Instant::now(), ss.clone()));
    ss
}
fn stats_sampler(st: Arc<State>) {
    loop {
        let mut ss = sys_stats(&st.home);
        net_apply(&st, &mut ss);
        *st.stats_cache.lock().unwrap() = Some((Instant::now(), ss));
        // v1.0.153: sampler 2 detik, UI polling 2 detik dari RAM.
        std::thread::sleep(Duration::from_secs(10)); // v1.0.155 panel idle mendekati nol saat live
    }
}
fn stats_json(s: &SysStats) -> String {
    let hist = |v: &Vec<f64>| v.iter().map(|x| format!("{:.1}", x)).collect::<Vec<_>>().join(",");
    let m = &s.cpu_metric;
    let levels = m.levels.iter().map(|x| format!("{:.2}", x)).collect::<Vec<_>>().join(",");
    let procs = s.cpu_procs.iter().map(|(label, pid, cores)| format!(
        "{{\"label\":\"{}\",\"pid\":{},\"cores\":{:.3}}}", jesc(label), pid, cores))
        .collect::<Vec<_>>().join(",");
    format!("\"cpu\":{:.1},\"cpu_cores\":{:.2},\"cpu_scope\":\"{}\",\"cpu_quota_sandbox\":{:.2},\"cpu_quota_efektif\":{:.2},\"cpu_used_cores\":{:.3},\"cpu_used_cores_efektif\":{:.3},\"cpu_pct_efektif\":{:.1},\"cpu_throttled_ms_per_s\":{:.1},\"cpu_nr_throttled_per_s\":{:.2},\"cpu_quota_levels\":[{}],\"cpu_procs\":[{}],\"mem_total\":{},\"mem_used\":{},\"mem_scope\":\"{}\",\"disk_total\":{},\"disk_used\":{},\"disk_scope\":\"{}\",\"net_rx_kbps\":{:.1},\"net_tx_kbps\":{:.1},\"net_rx_total\":{},\"net_tx_total\":{},\"net_rx_hist\":[{}],\"net_tx_hist\":[{}]",
        s.cpu, s.cpu_cores, s.cpu_scope,
        m.quota_sandbox, m.quota_efektif, m.used_cores_sandbox,
        m.used_cores_efektif, m.pct_efektif, m.throttled_ms_per_s,
        m.nr_throttled_per_s, levels, procs,
        s.mem_total, s.mem_used, s.mem_scope, s.disk_total, s.disk_used, s.disk_scope,
        s.net_rx_kbps, s.net_tx_kbps, s.net_rx_total, s.net_tx_total, hist(&s.net_rx_hist), hist(&s.net_tx_hist))
}
/// Uptime VPS/sandbox SENDIRI, bukan host node.
///
/// Dua angka dilacak dan disimpan persisten di sandbox-uptime.conf
/// (mode 600, tersembunyi dari file manager/agen/zip):
/// 1. `first_started_at` — sejak VPS/sandbox pertama dibuat/dinyalakan
///    sejauh yang bisa diketahui panel. Saat pertama kali dicatat,
///    waktunya diperkirakan mundur dari umur proses init (PID 1)
///    sandbox, lalu TIDAK PERNAH direset: panel restart/update dan
///    sandbox restart tidak mengubahnya. Ini angka utama kartu
///    "Uptime VPS/sandbox" (termasuk waktu mati saat restart).
///    Batas jujur: bila sandbox sudah pernah restart sebelum panel
///    pertama mencatat, tanggal pembuatan aslinya tidak bisa diketahui
///    dari dalam sandbox; yang tersimpan adalah awal sesi yang pertama
///    tercatat panel, dan sejak itu persisten selamanya.
/// 2. `session_started_at` — awal sesi sandbox yang sedang berjalan.
///    Restart sandbox dideteksi dari identitas yang hanya berubah
///    saat container dibuat ulang: inode namespace pid/mnt/net,
///    boot_id host, cgroup, dan start-time PID 1. Panel restart/
///    update tidak mengubah identitas itu, jadi tidak terhitung
///    restart sandbox. Setiap restart terdeteksi menaikkan
///    `restart_count` dan mereset uptime sesi (bukan angka utama).
/// Di VPS asli (bukan container) /proc/uptime memang uptime VPS itu
/// sendiri; first_started_at tetap dicatat persisten dari sana.
#[derive(Clone, Default)]
struct SandboxUptime {
    first_started_at: u64,
    session_started_at: u64,
    restart_count: u64,
    identity: String,
    last_seen: u64,
    scope: &'static str, // "sandbox" | "server"
    loaded: bool,
    last_save: Option<Instant>,
}
fn host_uptime_secs() -> u64 {
    // PANEL_UPTIME_FILE: override untuk pengujian
    let path = std::env::var("PANEL_UPTIME_FILE").ok()
        .filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "/proc/uptime".into());
    fs::read_to_string(&path).ok()
        .and_then(|t| t.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()))
        .map(|v| v as u64).unwrap_or(0)
}
fn in_container() -> bool {
    // PANEL_FORCE_CONTAINER=1: pengujian jalur sandbox di VM biasa
    std::env::var("PANEL_FORCE_CONTAINER").map(|v| v == "1").unwrap_or(false)
        || Path::new("/.dockerenv").exists()
        || Path::new("/run/.containerenv").exists()
        || std::env::var("container").map(|v| !v.is_empty()).unwrap_or(false)
        || cgroup_mem().is_some() || cgroup_cpu_cores().is_some()
        || fs::read_to_string("/proc/self/cgroup").map(|t| t.lines().any(|l| {
            l.strip_prefix("0::").map(|r| r.trim() != "/").unwrap_or(false)
        })).unwrap_or(false)
}
/// Start-time PID 1 (field 22 /proc/1/stat, dalam tick sejak boot host).
/// Umur PID 1 = uptime host - start/CLK_TCK. Di sandbox, PID 1 lahir
/// saat sandbox dinyalakan, jadi umurnya = uptime sesi sandbox.
/// PANEL_PID1_STAT_FILE untuk pengujian.
fn pid1_start_ticks() -> Option<u64> {
    let path = std::env::var("PANEL_PID1_STAT_FILE").ok()
        .filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "/proc/1/stat".into());
    let t = fs::read_to_string(&path).ok()?;
    // comm di dalam kurung bisa mengandung spasi/kurung: ambil sesudah
    // ')' terakhir; field berikutnya adalah field 3, starttime field 22.
    let rest = t.rsplit(')').next()?;
    let f: Vec<&str> = rest.split_whitespace().collect();
    f.get(19).and_then(|v| v.parse::<u64>().ok())
}
fn pid1_age_secs(host_up: u64) -> Option<u64> {
    let ticks = pid1_start_ticks()?;
    // CLK_TCK Linux praktis selalu 100; PANEL_CLK_TCK untuk pengujian.
    let hz: u64 = std::env::var("PANEL_CLK_TCK").ok()
        .and_then(|v| v.parse().ok()).filter(|v| *v > 0).unwrap_or(100);
    let started_after_boot = ticks / hz;
    if started_after_boot > host_up { return None; }
    Some(host_up - started_after_boot)
}
/// Identitas sesi sandbox: berubah hanya bila container dibuat ulang
/// (restart sandbox), tetap sama melewati panel restart/update.
/// PANEL_SANDBOX_IDENTITY untuk pengujian (mensimulasikan restart).
fn sandbox_identity() -> String {
    if let Ok(v) = std::env::var("PANEL_SANDBOX_IDENTITY") {
        if !v.trim().is_empty() { return v.trim().to_string(); }
    }
    let mut parts: Vec<String> = Vec::new();
    for ns in ["pid", "mnt", "net"] {
        if let Ok(t) = fs::read_link(format!("/proc/self/ns/{}", ns)) {
            parts.push(format!("{}={}", ns, t.to_string_lossy()));
        }
    }
    if let Ok(b) = fs::read_to_string("/proc/sys/kernel/random/boot_id") {
        parts.push(format!("boot={}", b.trim()));
    }
    if let Ok(c) = fs::read_to_string("/proc/self/cgroup") {
        let c = c.trim().replace('\n', ";");
        if !c.is_empty() && c != "0::/" { parts.push(format!("cg={}", c)); }
    }
    if let Some(t) = pid1_start_ticks() { parts.push(format!("pid1={}", t)); }
    parts.join("|")
}
fn sandbox_uptime_path(home: &Path) -> PathBuf { home.join("sandbox-uptime.conf") }
fn sandbox_uptime_load(home: &Path) -> SandboxUptime {
    let mut u = SandboxUptime::default();
    for line in fs::read_to_string(sandbox_uptime_path(home)).unwrap_or_default().lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "first_started_at" => u.first_started_at = v.trim().parse().unwrap_or(0),
                "session_started_at" => u.session_started_at = v.trim().parse().unwrap_or(0),
                "restart_count" => u.restart_count = v.trim().parse().unwrap_or(0),
                "identity" => u.identity = v.trim().to_string(),
                "last_seen" => u.last_seen = v.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    u.loaded = u.first_started_at > 0;
    u
}
fn sandbox_uptime_save(home: &Path, u: &SandboxUptime) {
    let txt = format!("first_started_at={}\nsession_started_at={}\nrestart_count={}\nidentity={}\nlast_seen={}\n",
        u.first_started_at, u.session_started_at, u.restart_count, u.identity, u.last_seen);
    let tmp = home.join("sandbox-uptime.conf.tmp");
    if fs::write(&tmp, txt).is_ok() {
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)); }
        let _ = fs::rename(&tmp, sandbox_uptime_path(home));
    }
}
/// Perbarui catatan uptime sandbox; dipanggil dari uptime_json.
/// Cache di memori per proses, simpan ke disk maks 1x/5 detik
/// (dan segera saat pertama dicatat / restart terdeteksi).
fn sandbox_uptime(home: &Path) -> SandboxUptime {
    use std::sync::OnceLock;
    static CACHE: OnceLock<Mutex<Option<SandboxUptime>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cache.lock().unwrap();
    let now_s = now();
    let host_up = host_uptime_secs();
    let container = in_container();
    let scope: &'static str = if container { "sandbox" } else { "server" };
    if guard.is_none() {
        *guard = Some(sandbox_uptime_load(home));
    }
    let u = guard.as_mut().unwrap();
    u.scope = scope;
    // Awal sesi saat ini: dari umur PID 1 sandbox; di VPS asli dari
    // /proc/uptime; bila keduanya tidak terbaca, dari sekarang.
    let session_age = if container {
        pid1_age_secs(host_up).unwrap_or(0)
    } else { host_up };
    let est_session_start = now_s.saturating_sub(session_age);
    let identity = sandbox_identity();
    let mut dirty = false;
    if !u.loaded {
        // Pertama kali dicatat: mundur sejauh umur sesi sandbox saat
        // ini (perkiraan awal dinyalakan), lalu persisten selamanya.
        u.first_started_at = est_session_start;
        u.session_started_at = est_session_start;
        u.identity = identity;
        u.loaded = true;
        dirty = true;
    } else if !identity.is_empty() && !u.identity.is_empty() && identity != u.identity {
        // Identitas container berubah = sandbox restart. Angka utama
        // (first_started_at) TIDAK direset; sesi baru dimulai.
        u.restart_count += 1;
        u.session_started_at = est_session_start;
        u.identity = identity;
        dirty = true;
    } else if u.session_started_at == 0 {
        u.session_started_at = est_session_start;
        if u.identity.is_empty() { u.identity = identity; }
        dirty = true;
    }
    // Jam dinding bisa mundur (NTP): jangan sampai uptime negatif.
    if u.first_started_at > now_s { u.first_started_at = now_s; dirty = true; }
    if u.session_started_at > now_s { u.session_started_at = now_s; dirty = true; }
    u.last_seen = now_s;
    let due = u.last_save.map(|t| t.elapsed() >= Duration::from_secs(5)).unwrap_or(true);
    if dirty || due {
        sandbox_uptime_save(home, u);
        u.last_save = Some(Instant::now());
    }
    u.clone()
}
fn uptime_json(home: &Path) -> String {
    let u = sandbox_uptime(home);
    let now_s = now();
    let total = now_s.saturating_sub(u.first_started_at);
    let session = now_s.saturating_sub(u.session_started_at);
    let panel = panel_started().elapsed().as_secs();
    // "server_uptime" = angka utama: sejak VPS/sandbox pertama
    // dibuat/dinyalakan (persisten). "sandbox_uptime" = sesi berjalan.
    // "uptime" lama dipertahankan sebagai alias uptime panel.
    format!("\"uptime\":{},\"panel_uptime\":{},\"server_uptime\":{},\"server_uptime_scope\":\"{}\",\"sandbox_uptime\":{},\"sandbox_first_started_at\":{},\"sandbox_session_started_at\":{},\"sandbox_restart_count\":{}",
        panel, panel, total, u.scope, session,
        u.first_started_at, u.session_started_at, u.restart_count)
}

// ---------- Konfigurasi panel & auto-start ----------
/// panel.conf (mode 600): port + kuota disk tersimpan, supaya restart/
/// update/hook autostart tidak perlu env ulang.
fn panel_conf(home: &Path) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for line in fs::read_to_string(home.join("panel.conf")).unwrap_or_default().lines() {
        if let Some((k, v)) = line.split_once('=') { m.insert(k.trim().into(), v.trim().into()); }
    }
    m
}
fn panel_conf_save(home: &Path, port: u16) {
    let old = panel_conf(home);
    let pick = |env: &str, key: &str| std::env::var(env).ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| old.get(key).cloned()).unwrap_or_default();
    let quota = pick("PANEL_DISK_QUOTA_GB", "disk_quota_gb");
    let dpath = pick("PANEL_DISK_PATH", "disk_path");
    // auto_update dipertahankan; belum pernah diset = AKTIF (default v1.0.28)
    let auto = old.get("auto_update").cloned().unwrap_or_else(|| "1".into());
    let txt = format!("port={}\ndisk_quota_gb={}\ndisk_path={}\nauto_update={}\n", port, quota, dpath, auto);
    let path = home.join("panel.conf");
    let _ = fs::write(&path, txt);
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)); }
}
/// Auto-update panel: default AKTIF, bisa dimatikan di menu Sistem
/// (tersimpan di panel.conf). Env PANEL_AUTO_UPDATE=0/1 menimpa untuk tes.
fn auto_update_enabled(home: &Path) -> bool {
    if let Ok(v) = std::env::var("PANEL_AUTO_UPDATE") {
        if v == "0" { return false; }
        if v == "1" { return true; }
    }
    panel_conf(home).get("auto_update").map(|v| v != "0").unwrap_or(true)
}
fn auto_update_set(home: &Path, on: bool) {
    let path = home.join("panel.conf");
    let old = fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = old.lines()
        .filter(|l| !l.starts_with("auto_update=")).map(|l| l.to_string()).collect();
    lines.push(format!("auto_update={}", if on { 1 } else { 0 }));
    let _ = fs::write(&path, lines.join("\n") + "\n");
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)); }
}
fn sandbox_dir() -> PathBuf {
    sandbox_dirs().into_iter().next().unwrap_or_else(|| PathBuf::from("/root/.sandbox"))
}
/// Semua lokasi `.sandbox` yang mungkin dipakai startup Altare.
/// Startup command Altare adalah `./.sandbox/start.sh` (relatif), jadi
/// berkas yang benar-benar dijalankan tergantung direktori kerja dan
/// HOME proses startup — bisa /root, bisa /home/container. Dulu hook
/// hanya ditulis ke `$HOME/.sandbox`; bila startup berjalan dari home
/// lain, hook tidak pernah terbaca dan panel tidak auto-start.
/// Sekarang hook ditulis ke semua kandidat yang masuk akal.
fn sandbox_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    let mut push = |d: PathBuf| { if !v.contains(&d) { v.push(d); } };
    if let Ok(d) = std::env::var("PANEL_SANDBOX_DIR") {
        if !d.trim().is_empty() { push(PathBuf::from(d)); }
    }
    if let Ok(h) = std::env::var("HOME") {
        if !h.trim().is_empty() { push(PathBuf::from(h).join(".sandbox")); }
    }
    for base in ["/root", "/home/container"] {
        if Path::new(base).is_dir() { push(Path::new(base).join(".sandbox")); }
    }
    // Direktori kerja proses panel hanya bila .sandbox sudah ada di sana
    // atau cwd adalah home yang dikenal (hindari mengotori folder lain).
    if let Ok(cwd) = std::env::current_dir() {
        let cand = cwd.join(".sandbox");
        if cand.is_dir() || cwd == Path::new("/root") || cwd == Path::new("/home/container") {
            push(cand);
        }
    }
    if v.is_empty() { v.push(PathBuf::from("/root/.sandbox")); }
    v
}
const HOOK_BEGIN: &str = "# >>> hozin-panel autostart >>>";
const HOOK_END: &str = "# <<< hozin-panel autostart <<<";
/// Isi autostart.sh mandiri: watchdog shell yang menghidupkan panel
/// bila mati. Ditulis panel ke panel-data/autostart.sh DAN ditulis
/// ulang oleh blok hook start.sh setiap boot (self-healing bila
/// berkasnya terhapus). Log ke panel-data/autostart.log supaya
/// kegagalan auto-start terlihat, tidak diam-diam.
fn autostart_script(exe: &Path, home: &Path) -> String {
    let log = exe.parent().map(|d| d.join("panel.log")).unwrap_or_else(|| home.join("panel.log"));
    format!("#!/bin/sh\n\
# Hozin Panel auto-start watchdog — ditulis otomatis, jangan edit manual.\n\
export PATH=\"/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:$PATH\"\n\
HP_HOME={home}\nHP_EXE={exe}\nHP_LOG={log}\n\
mkdir -p \"$HP_HOME\" 2>/dev/null\n\
exec 9>\"$HP_HOME/watchdog.lock\"\n\
if command -v flock >/dev/null 2>&1; then flock -n 9 || exit 0; fi\n\
echo \"[autostart] $(date '+%F %T' 2>/dev/null) watchdog jalan (pid $$)\" >> \"$HP_HOME/autostart.log\" 2>/dev/null\n\
hp_alive() {{\n\
  pgrep -x hozin-panel >/dev/null 2>&1 && return 0\n\
  _port=$(sed -n 's/^port=//p' \"$HP_HOME/panel.conf\" 2>/dev/null | head -1)\n\
  [ -n \"$_port\" ] && command -v curl >/dev/null 2>&1 && curl -fsS -m 1 \"http://127.0.0.1:$_port/api/version\" >/dev/null 2>&1\n\
}}\n\
while :; do\n\
  if [ -f \"$HP_HOME/update-in-progress\" ]; then\n\
    _now=$(date +%s); _mt=$(stat -c %Y \"$HP_HOME/update-in-progress\" 2>/dev/null || echo 0)\n\
    if [ $((_now-_mt)) -lt 10 ]; then sleep 0.5; continue; fi\n\
  fi\n\
  if [ -x \"$HP_EXE\" ] && ! hp_alive; then\n\
    echo \"[autostart] $(date '+%F %T' 2>/dev/null) panel mati, dihidupkan\" >> \"$HP_HOME/autostart.log\" 2>/dev/null\n\
    ( exec 8>\"$HP_HOME/panel-start.lock\"; flock -n 8 || exit 0; hp_alive || PANEL_HOME=\"$HP_HOME\" nohup \"$HP_EXE\" >> \"$HP_LOG\" 2>&1 8>&- 9>&- & sleep 0.2 )\n\
  fi\n\
  sleep 1\n\
done\n",
        exe = shell_quote(&exe.to_string_lossy()),
        home = shell_quote(&home.to_string_lossy()),
        log = shell_quote(&log.to_string_lossy()))
}
/// Blok hook untuk start.sh. WAJIB di paling atas berkas (sesudah
/// shebang): isi bawaan start.sh sandbox bisa berakhir dengan
/// exec/wait (mis. sshd foreground) sehingga blok yang ditempel di
/// ekor tidak pernah tercapai — itu penyebab panel tidak auto-start
/// sesudah sandbox Start/restart. Watchdog dijalankan dengan setsid
/// (sesi sendiri) supaya tidak ikut mati saat start.sh selesai dan
/// grup proses startup dibersihkan.
fn hook_block(exe: &Path, home: &Path) -> String {
    let script = autostart_script(exe, home);
    format!("{begin}\n\
# Ditulis Hozin Panel: auto-start panel sesudah sandbox Start/restart.\n\
# Blok ini SENGAJA di paling atas: isi start.sh lain bisa exec/wait\n\
# sehingga blok di ekor tidak pernah jalan. Jangan edit manual.\n\
if [ -x {exe} ]; then\n\
  mkdir -p {home} 2>/dev/null\n\
  cat > {home}/autostart.sh <<'HOZIN_AUTOSTART_EOF'\n{script}HOZIN_AUTOSTART_EOF\n\
  chmod +x {home}/autostart.sh 2>/dev/null\n\
  echo \"[autostart] $(date '+%F %T' 2>/dev/null) start.sh jalan, watchdog dimulai\" >> {home}/autostart.log 2>/dev/null\n\
  if command -v setsid >/dev/null 2>&1; then\n\
    setsid sh {home}/autostart.sh >/dev/null 2>&1 </dev/null &\n\
  else\n\
    nohup sh {home}/autostart.sh >/dev/null 2>&1 </dev/null &\n\
  fi\n\
fi\n{end}\n",
        begin = HOOK_BEGIN, end = HOOK_END,
        exe = shell_quote(&exe.to_string_lossy()),
        home = shell_quote(&home.to_string_lossy()),
        script = script)
}
/// Sisipkan blok hook tepat sesudah shebang (atau di baris pertama),
/// buang blok lama di mana pun posisinya, pertahankan isi lain apa
/// adanya. Mengembalikan isi baru; sama dengan lama = tidak berubah.
fn hook_insert(old: &str, block: &str) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut in_block = false;
    for line in old.lines() {
        if line.trim() == HOOK_BEGIN { in_block = true; continue; }
        if line.trim() == HOOK_END { in_block = false; continue; }
        if !in_block { kept.push(line); }
    }
    while kept.first().map(|l| l.trim().is_empty()).unwrap_or(false) { kept.remove(0); }
    let mut new = String::new();
    if kept.is_empty() {
        new.push_str("#!/bin/sh\n");
        new.push_str(block);
        new.push_str("# Startup sandbox. Perintahmu sendiri boleh ditambah di berkas ini;\n# blok hozin-panel di atas diperbarui otomatis oleh panel.\n");
        return new;
    }
    if kept[0].starts_with("#!") {
        new.push_str(kept[0]); new.push('\n');
        new.push_str(block);
        new.push_str(&kept[1..].join("\n"));
    } else {
        new.push_str("#!/bin/sh\n");
        new.push_str(block);
        new.push_str(&kept.join("\n"));
    }
    if !new.ends_with('\n') { new.push('\n'); }
    new
}
/// Pasang/perbarui hook auto-start di semua kandidat .sandbox/start.sh
/// secara idempotent, tulis autostart.sh mandiri, dan tambahkan
/// pemicu cadangan di .bashrc/.profile (panel hidup lagi saat login
/// SSH bila startup sandbox tidak menjalankan start.sh sama sekali).
/// Berkas lama dicadangkan ke start.sh.bak hanya bila berubah.
fn install_autostart_hook(home: &Path) -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let block = hook_block(&exe, home);
    let mut changed = false;
    let mut first_err: Option<String> = None;
    // autostart.sh mandiri di panel-data (dipakai hook & pemicu shell)
    let auto = home.join("autostart.sh");
    let script = autostart_script(&exe, home);
    if fs::read_to_string(&auto).unwrap_or_default() != script {
        match fs::write(&auto, &script) {
            Ok(()) => {
                changed = true;
                #[cfg(unix)]
                { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&auto, fs::Permissions::from_mode(0o755)); }
            }
            Err(e) => first_err = Some(e.to_string()),
        }
    }
    for dir in sandbox_dirs() {
        if let Err(e) = fs::create_dir_all(&dir) {
            if first_err.is_none() { first_err = Some(e.to_string()); }
            continue;
        }
        let file = dir.join("start.sh");
        let old = fs::read_to_string(&file).unwrap_or_default();
        let new = hook_insert(&old, &block);
        if new == old { continue; }
        if !old.is_empty() { let _ = fs::copy(&file, dir.join("start.sh.bak")); }
        match fs::write(&file, &new) {
            Ok(()) => {
                changed = true;
                #[cfg(unix)]
                { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&file, fs::Permissions::from_mode(0o755)); }
            }
            Err(e) => if first_err.is_none() { first_err = Some(e.to_string()); },
        }
    }
    // Pemicu cadangan login shell (idempotent, berpenanda sama)
    let trigger = format!("{begin}\nif [ -x {home}/autostart.sh ]; then (setsid sh {home}/autostart.sh >/dev/null 2>&1 </dev/null &) 2>/dev/null || (nohup sh {home}/autostart.sh >/dev/null 2>&1 </dev/null &); fi\n{end}\n",
        begin = HOOK_BEGIN, end = HOOK_END, home = shell_quote(&home.to_string_lossy()));
    let mut rc_dirs: Vec<PathBuf> = Vec::new();
    if let Ok(h) = std::env::var("HOME") { if !h.trim().is_empty() { rc_dirs.push(PathBuf::from(h)); } }
    for base in ["/root", "/home/container"] {
        let b = PathBuf::from(base);
        if b.is_dir() && !rc_dirs.contains(&b) { rc_dirs.push(b); }
    }
    for base in rc_dirs {
        for name in [".bashrc", ".profile"] {
            let file = base.join(name);
            if !file.exists() { continue; }
            let old = fs::read_to_string(&file).unwrap_or_default();
            let mut kept: Vec<&str> = Vec::new();
            let mut in_block = false;
            for line in old.lines() {
                if line.trim() == HOOK_BEGIN { in_block = true; continue; }
                if line.trim() == HOOK_END { in_block = false; continue; }
                if !in_block { kept.push(line); }
            }
            while kept.last().map(|l| l.trim().is_empty()).unwrap_or(false) { kept.pop(); }
            let mut new = kept.join("\n");
            if !new.is_empty() { new.push('\n'); }
            new.push_str(&trigger);
            if new != old && fs::write(&file, &new).is_ok() { changed = true; }
        }
    }
    match first_err {
        Some(e) if !changed => Err(e),
        _ => Ok(changed),
    }
}
fn autostart_hook_installed() -> bool {
    use std::sync::Mutex;
    static CACHE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    {
        let c = CACHE.lock().unwrap();
        if let Some((t, v)) = &*c {
            if t.elapsed() < Duration::from_secs(5) { return *v; }
        }
    }
    // Terpasang = blok ada DAN di atas isi lain (sebelum baris perintah
    // pertama yang bukan shebang/komentar/kosong) di salah satu kandidat.
    let v = sandbox_dirs().iter().any(|dir| {
        let t = match fs::read_to_string(dir.join("start.sh")) { Ok(t) => t, Err(_) => return false };
        for line in t.lines() {
            let l = line.trim();
            if l == HOOK_BEGIN { return true; }
            if l.is_empty() || l.starts_with('#') { continue; }
            return false;
        }
        false
    });
    *CACHE.lock().unwrap() = Some((Instant::now(), v));
    v
}
/// Pastikan Warung Bakso aktif SEKARANG (sesudah update/restart
/// panel), tanpa menimpa yang sudah aktif dan tanpa dobel:
/// - tracked/adopsi hidup -> diam, pemantauan lanjut;
/// - python main.py yatim hidup -> diadopsi, tidak dibersihkan;
/// - tidak ada -> start sekali (kunci start di bakso_start).
fn ensure_bakso_active(st: &Arc<State>) -> bool {
    let key = format!("app:{}", BAKSO_APP);
    if proc_running(st, &key) {
        elog(st, "Warung Bakso sudah aktif, dipertahankan (tidak ditimpa, tidak dobel)");
        return true;
    }
    for pid in bakso_old_pids(st) {
        let cmd = proc_cmdline(pid);
        if cmd.contains("main.py") && cmd.contains("python") && pid_alive(pid) {
            st.adopted.lock().unwrap().insert(key.clone(), pid);
            proc_pid_write(&st.home, &key, pid);
            elog(st, &format!("Warung Bakso sudah aktif pid {}, diadopsi apa adanya (tidak ditimpa, tidak dobel)", pid));
            return true;
        }
    }
    if manual_off_contains(st, &key) {
        elog(st, "Warung Bakso dihentikan manual; tidak dihidupkan otomatis (tekan Start untuk jalan lagi)");
        return false;
    }
    let b = st.bakso.lock().unwrap().clone();
    if bakso_active_destinations(&b).is_empty() { return false; }
    if !bakso_deps_ok() {
        if st.install_state.lock().unwrap().get("bakso").map(|v| v.as_str()) != Some("running") {
            elog(st, "dependensi Warung Bakso belum lengkap, memasang otomatis lalu start");
            let st6 = st.clone();
            std::thread::spawn(move || bakso_install(st6));
        }
        return false;
    }
    match bakso_start(st) {
        Ok(()) => { elog(st, "Warung Bakso langsung aktif sesudah panel menyala"); true }
        Err(e) if e.to_lowercase().contains("sudah jalan") => true,
        Err(e) => { elog(st, &format!("PERINGATAN Warung Bakso gagal langsung aktif: {}", e)); false }
    }
}
/// Saat panel start: jalankan WordPress (MariaDB lokal bila mode lokal,
/// PHP situsnya) dan aplikasi yang ditandai auto-start.
fn autostart_all(st: Arc<State>) {
    // v1.0.91: Warung Bakso dulu, langsung aktif sesudah update;
    // WordPress/MariaDB tidak boleh menahannya. Yang sudah aktif
    // diadopsi apa adanya (tidak ditimpa, tidak dobel).
    ensure_bakso_active(&st);
    // v1.0.110: beri live 3 detik menyambung RTMP dulu; MariaDB/PHP
    // WordPress tidak berebut CPU sandbox 1,25 core di detik pemulihan.
    if !bakso_active_destinations(&st.bakso.lock().unwrap().clone()).is_empty() {
        std::thread::sleep(Duration::from_secs(3));
    }
    let wp = st.wp.lock().unwrap().clone();
    if !wp.site.is_empty() {
        let site = st.sites.lock().unwrap().iter().find(|s| s.name == wp.site).cloned();
        match site {
            Some(s) => match ensure_wp_db(&st, &s).and_then(|_| ensure_php(&st, &s)) {
                Ok(()) => elog(&st, &format!("auto-start WordPress '{}' jalan (database {})",
                    wp.site, if wp.external() { "eksternal" } else { "MariaDB lokal" })),
                Err(e) => elog(&st, &format!("PERINGATAN auto-start WordPress gagal: {}", e)),
            },
            None => elog(&st, "PERINGATAN auto-start WordPress: situs tidak ada di daftar situs"),
        }
    }
    // Aplikasi yang sedang jalan saat panel update/restart dicatat di
    // restart-apps.txt sebelum panel berhenti; jalankan lagi semuanya
    // (termasuk yang tidak ditandai auto-start), tanpa langkah manual.
    let restart_file = st.home.join("restart-apps.txt");
    let restart_names: Vec<String> = fs::read_to_string(&restart_file).unwrap_or_default()
        .lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    if !restart_names.is_empty() {
        let _ = fs::remove_file(&restart_file);
        elog(&st, &format!("menjalankan lagi aplikasi dari sebelum restart/update: {}", restart_names.join(", ")));
    }
    let apps: Vec<App> = st.apps.lock().unwrap().iter()
        .filter(|a| (a.autostart || restart_names.contains(&a.name))
            && !manual_off_contains(&st, &format!("app:{}", a.name)))
        .map(|a| App { name: a.name.clone(), command: a.command.clone(), cwd: a.cwd.clone(), autostart: true })
        .collect();
    for a in apps {
        if proc_running(&st, &format!("app:{}", a.name)) {
            elog(&st, &format!("aplikasi '{}' tetap jalan dari sebelum update/restart, pemantauan diambil alih panel baru", a.name));
            continue;
        }
        if a.name == BAKSO_APP { continue; } // sudah dipastikan di atas
        if a.name == RAIN_APP { continue; } // v1.0.123: Hujan diatur rain_supervisor, bukan perintah apps.tsv
        if a.name == BAKSO_APP && !bakso_deps_ok() {
            // Dependensi game belum lengkap (mis. habis ganti server):
            // pasang otomatis lalu start, pengguna tidak perlu klik Pasang.
            elog(&st, "dependensi Warung Bakso belum lengkap, memasang otomatis lalu start");
            let st6 = st.clone();
            std::thread::spawn(move || bakso_install(st6));
            continue;
        }
        let r = if a.name == BAKSO_APP { bakso_start(&st) }
                else { start_proc(&st, &format!("app:{}", a.name), &a.command, &a.cwd) };
        match r {
            Ok(()) => elog(&st, &format!("auto-start aplikasi '{}' jalan", a.name)),
            // Race supervisor brutal vs auto-start: aplikasi (Warung
            // Bakso) keburu dihidupkan jalur lain di antara cek
            // proc_running dan start di sini. Sudah jalan = hasil yang
            // diinginkan (satu instance), bukan kegagalan; jangan
            // menulis PERINGATAN gagal yang menyesatkan (log 25 Des 2026).
            Err(e) if e.to_lowercase().contains("sudah jalan") => {
                elog(&st, &format!("auto-start aplikasi '{}': sudah jalan (satu instance), tidak distart ulang", a.name));
            }
            Err(e) => elog(&st, &format!("PERINGATAN auto-start aplikasi '{}' gagal: {}", a.name, e)),
        }
    }
}


// ---------- Adopsi proses: update panel tidak mematikan aplikasi ----------
// Setiap proses yang distart panel dicatat pid-nya di procs/<key>.pid.
// Panel baru (habis update/restart) membaca catatan itu dan mengambil
// alih pemantauan proses lama yang masih hidup, jadi aplikasi (termasuk
// live Warung Bakso) jalan terus melewati update panel.
fn proc_pid_path(home: &Path, key: &str) -> PathBuf {
    home.join("procs").join(format!("{}.pid", key.replace(':', "-").replace('/', "_")))
}
fn proc_starttime_from_stat(stat: &str) -> String {
    // Field 22 /proc/<pid>/stat (starttime): sesudah ") " field
    // pertama adalah state (field 3), jadi starttime indeks 19.
    stat.rsplit(") ").next().unwrap_or("")
        .split_whitespace().nth(19).unwrap_or("").to_string()
}
fn proc_starttime(pid: u32) -> String {
    // Identitas proses untuk menolak adopsi PID yang sudah dipakai
    // ulang proses asing.
    let stat = fs::read_to_string(format!("/proc/{}/stat", pid)).unwrap_or_default();
    proc_starttime_from_stat(&stat)
}
fn proc_pid_write(home: &Path, key: &str, pid: u32) {
    let _ = fs::create_dir_all(home.join("procs"));
    let _ = fs::write(proc_pid_path(home, key),
        format!("{}\n{}\n{}\n", key, pid, proc_starttime(pid)));
}
/// Pid proses terkelola yang sedang jalan (untuk info status
/// restart di UI panel). 0 bila tidak jalan/tidak dikenal.
fn proc_pid(st: &Arc<State>, key: &str) -> u32 {
    if let Some(c) = st.procs.lock().unwrap().get_mut(key) {
        if c.try_wait().map(|s| s.is_none()).unwrap_or(false) { return c.id(); }
    }
    st.adopted.lock().unwrap().get(key).copied()
        .filter(|pid| pid_alive(*pid)).unwrap_or(0)
}
fn pid_alive(pid: u32) -> bool {
    // Hidup dan bukan zombie.
    match fs::read_to_string(format!("/proc/{}/stat", pid)) {
        Ok(s) => s.rsplit(") ").next().map(|r| !r.starts_with('Z')).unwrap_or(false),
        Err(_) => false,
    }
}
fn adopt_procs(st: &Arc<State>) {
    let dir = st.home.join("procs");
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            let txt = fs::read_to_string(e.path()).unwrap_or_default();
            let mut lines = txt.lines();
            let (Some(key), Some(pid)) = (lines.next(), lines.next().and_then(|v| v.trim().parse::<u32>().ok())) else { continue };
            let starttime = lines.next().unwrap_or("").trim().to_string();
            // v1.0.110: pid hidup saja tidak cukup. Starttime harus
            // cocok (pidfile baru) dan cmdline harus sesuai key untuk
            // proses live; PID reuse tidak diadopsi (dan tidak akan
            // dibunuh stop_proc sebagai proses asing).
            let cmd = proc_cmdline(pid);
            let cmd_ok = if key == format!("app:{}", BAKSO_APP) {
                cmd.contains("main.py")
            } else if key == format!("app:{}", LIVE_SCENE_APP) {
                cmd.contains("live_scenes.py")
            } else if key == format!("app:{}", RAIN_APP) {
                rain_cmdline(&cmd) || cmd.contains("ffmpeg")
            } else { true };
            let id_ok = starttime.is_empty() || starttime == proc_starttime(pid);
            if pid_alive(pid) && cmd_ok && id_ok {
                st.adopted.lock().unwrap().insert(key.to_string(), pid);
                elog(st, &format!("mengambil alih pemantauan proses '{}' pid {} yang tetap jalan (tidak dimatikan update/restart panel)", key, pid));
            } else {
                if pid_alive(pid) {
                    elog(st, &format!("pidfile '{}' pid {} ditolak (identitas proses tidak cocok/PID dipakai ulang); tidak diadopsi", key, pid));
                }
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

// ---------- Proses ----------

/// v1.0.162 generalisasi semua aplikasi/live (bukan cuma Bakso):
/// klasifikasi live, prioritas CPU, cache media RAM, restart
/// stop-start terverifikasi berlaku untuk warung-bakso, hujan-asmr,
/// scene katalog (toko/akuarium/klinik/gerbang/avatar/kutipan),
/// dan aplikasi pengguna live seperti live-yt1 (python live.py).
/// Parser menu/harga tetap khusus Warung Bakso.
fn app_is_live(name: &str, command: &str) -> bool {
    let n = name.to_lowercase(); let c = command.to_lowercase();
    n == BAKSO_APP || n == RAIN_APP || n.contains("live")
        || LIVE_SCENE_IDS.contains(&n.as_str())
        || c.contains("live_scenes.py") || c.contains("live.py")
        || c.contains("ffmpeg") && (c.contains("rtmp") || c.contains("-f flv") || c.contains("-f tee"))
}
/// Aplikasi live aktif alokasi CPU terbesar (nice negatif dicoba,
/// gagal izin diabaikan); live kedua Hujan mengalah; aplikasi
/// non-live/panel/WordPress/backup mengalah ke RAM/cache/jeda.
fn app_cpu_nice(name: &str, command: &str) -> i32 {
    if name == RAIN_APP || name == KEEPALIVE_APP || name == KEEPALIVE_HUJAN_APP { return 15; }
    if app_is_live(name, command) { return -5; }
    10
}
fn app_apply_cpu_priority(key: &str, command: &str, pid: u32) {
    let name = key.strip_prefix("app:").unwrap_or(key);
    let nice = app_cpu_nice(name, command);
    // renice grup sesi (shell+anak); best-effort, tanpa log spam.
    let _ = Command::new("renice").args(["-n", &nice.to_string(), "-g", &pid.to_string()])
        .stdout(Stdio::null()).stderr(Stdio::null()).status();
}
/// Sumber media aplikasi generik (.mp4/.mkv/.mp3/.ogg/.wav pada
/// perintah) disalin sekali ke tmpfs RAM maks 512MB bila
/// MemAvailable cukup; perintah diarahkan ke salinan RAM.
/// Bakso/Hujan punya jalur RAM sendiri, tidak disentuh di sini.
fn app_media_ram_command(key: &str, command: &str, cwd: &str) -> String {
    let name = key.strip_prefix("app:").unwrap_or("");
    if name == BAKSO_APP || name == RAIN_APP || name == KEEPALIVE_APP || name == KEEPALIVE_HUJAN_APP { return command.to_string(); }
    let mut out = command.to_string();
    for tok in command.split_whitespace() {
        let bersih = tok.trim_matches(|c| c=='\'' || c=='"' || c==';');
        let lower = bersih.to_lowercase();
        if !(lower.ends_with(".mp4") || lower.ends_with(".mkv") || lower.ends_with(".mp3")
             || lower.ends_with(".ogg") || lower.ends_with(".wav")) { continue; }
        let src = if Path::new(bersih).is_absolute() { PathBuf::from(bersih) }
                  else { Path::new(if cwd.is_empty() {"/root"} else {cwd}).join(bersih) };
        if let Some(ram) = rain_ram_copy(&src, &format!("app-{}", name)) {
            out = out.replace(bersih, &ram.to_string_lossy());
        }
    }
    out
}
/// Restart generik benar: stop, tunggu benar-benar mati, start;
/// sisa "sudah jalan" sesudah stop dicoba sekali lagi, bukan
/// langsung gagal seperti tombol Restart lama.
fn app_restart_generic(st: &Arc<State>, name: &str, cmd: &str, cwd: &str) -> Result<(), String> {
    let key = format!("app:{}", name);
    let _ = stop_proc(st, &key);
    for _ in 0..40 { if !proc_running(st, &key) { break; } std::thread::sleep(Duration::from_millis(50)); }
    match start_proc(st, &key, cmd, cwd) {
        Err(e) if e.to_lowercase().contains("sudah jalan") => {
            std::thread::sleep(Duration::from_millis(300));
            let _ = stop_proc(st, &key);
            start_proc(st, &key, cmd, cwd)
        }
        r => r,
    }
}

fn start_proc(st: &Arc<State>, key: &str, command: &str, cwd: &str) -> Result<(), String> {
    start_proc_env(st, key, command, cwd, &[])
}
fn start_proc_env(st: &Arc<State>, key: &str, command: &str, cwd: &str, envs: &[(String, String)]) -> Result<(), String> {
    st.supervisor_off.lock().unwrap().remove(key);
    // Start eksplisit menghapus Stop manual. Jalur otomatis
    // (supervisor/auto-start) memeriksa manual_off SEBELUM sampai
    // ke sini, jadi penghapusan ini tidak membatalkan Stop manual.
    manual_off_set(st, key, false);
    let command_owned = app_media_ram_command(key, command, cwd);
    let command = command_owned.as_str();
    if proc_running(st, key) { return Err("Sudah jalan".into()); }
    {
        let mut p = st.procs.lock().unwrap();
        if let Some(c) = p.get_mut(key) {
            if c.try_wait().map(|s| s.is_none()).unwrap_or(false) { return Err("Sudah jalan".into()); }
        }
        p.remove(key);
    }
    let logdir = st.home.join("logs");
    let _ = fs::create_dir_all(&logdir);
    let logname = key.replace(':', "-").replace('/', "_");
    let log = OpenOptions::new().create(true).append(true).open(logdir.join(format!("{}.log", logname))).map_err(|e| e.to_string())?;
    let log2 = log.try_clone().map_err(|e| e.to_string())?;
    let _ = writeln!(&log, "\n=== mulai {} : {} ===", now(), command);
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg(command)
        .current_dir(if cwd.is_empty() { "/root" } else { cwd })
        .env("PATH", full_path());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // v1.0.110 penjaga live: proses terkelola (terutama Warung
        // Bakso + ffmpeg anaknya) masuk SESI sendiri, bukan hanya
        // process group. Panel yang restart/dibunuh (update, ambil
        // alih port, SIGHUP terminal) tidak menyeret live ikut mati;
        // panel baru mengadopsi pid yang sama. stop_proc tetap bisa
        // membunuh grupnya karena pid anak = pgid sesi barunya.
        unsafe {
            cmd.pre_exec(|| {
                extern "C" { fn setsid() -> i32; }
                if setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    for (k, v) in envs { cmd.env(k, v); }
    let child = cmd
        .stdin(Stdio::null()).stdout(Stdio::from(log)).stderr(Stdio::from(log2))
        .spawn().map_err(|e| e.to_string())?;
    app_apply_cpu_priority(key, command, child.id());
    proc_pid_write(&st.home, key, child.id());
    st.procs.lock().unwrap().insert(key.to_string(), child);
    Ok(())
}

fn proc_pgrp(pid: u32) -> u32 {
    // Field 5 /proc/<pid>/stat (pgrp): sesudah ") " indeks 2.
    let stat = fs::read_to_string(format!("/proc/{}/stat", pid)).unwrap_or_default();
    stat.rsplit(") ").next().unwrap_or("")
        .split_whitespace().nth(2).and_then(|v| v.parse().ok()).unwrap_or(0)
}
fn kill_group(pid: u32, sig: &str) {
    // v1.0.110: sinyal grup hanya bila pid terbukti pemimpin grupnya
    // sendiri (hasil setsid start_proc_env). Pid python/ffmpeg adopsi
    // bukan pgid; menebak kill -SIG -<pid> bisa mengenai grup lain.
    // Anak langsung tetap dibunuh (ffmpeg anak python game), lalu pid.
    let grup = if proc_pgrp(pid) == pid {
        format!("kill -{sig} -{pid} 2>/dev/null; ")
    } else { String::new() };
    let _ = Command::new("sh").arg("-c").arg(format!(
        "{grup}pkill -{sig} -P {pid} 2>/dev/null; kill -{sig} {pid} 2>/dev/null"))
        .stdout(Stdio::null()).stderr(Stdio::null()).status();
}
/// Bunuh SATU pid saja, tanpa grup dan tanpa anaknya. Khusus panel
/// lama saat ambil alih port: kill_group di sana ikut membunuh anak
/// langsung panel (shell Warung Bakso) lewat pkill -P, memutus live
/// yang justru harus lanjut melewati restart panel (v1.0.110).
fn kill_pid_only(pid: u32, sig: &str) {
    let _ = Command::new("sh").arg("-c").arg(format!(
        "kill -{sig} {pid} 2>/dev/null"))
        .stdout(Stdio::null()).stderr(Stdio::null()).status();
}
/// Pindai /proc: pid proses warung-bakso lama (python main.py di folder
/// bakso) dan ffmpeg yatim ke RTMP YouTube. Cmdline ffmpeg mengandung
/// stream key: hanya dicocokkan, tidak pernah dicatat ke log.
fn bakso_old_pids(st: &Arc<State>) -> Vec<u32> {
    let dir = bakso_dir(st).to_string_lossy().into_owned();
    let self_pid = std::process::id();
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(pid) = name.parse::<u32>() else { continue };
            if pid == self_pid { continue; }
            let cmd = fs::read(e.path().join("cmdline")).unwrap_or_default();
            if cmd.is_empty() { continue; }
            let cmd = String::from_utf8_lossy(&cmd).replace('\0', " ");
            // Cmdline bakso hanya "python3 main.py" (cwd terpisah):
            // syarat path di cmdline membuat instance lama tidak
            // pernah terdeteksi (bug sama scene v1.0.78). Cocokkan cwd.
            let cwd = fs::read_link(e.path().join("cwd"))
                .map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let is_bakso_py = cmd.contains("main.py") && cmd.contains("python")
                && (cwd == dir || cmd.contains(&dir));
            // ffmpeg Hujan ASMR (live kedua) bukan yatim bakso:
            // penanda berkas loop-nya; jangan dibunuh cleanup bakso.
            let is_orphan_ffmpeg = !rain_cmdline(&cmd)
                && cmdline_is_ffmpeg(&cmd) && (cmd.contains("-f flv") || cmd.contains("-f tee")) && {
                let stat = fs::read_to_string(e.path().join("stat")).unwrap_or_default();
                let ppid: u32 = stat.rsplit(") ").next().unwrap_or("")
                    .split_whitespace().nth(1).and_then(|v| v.parse().ok()).unwrap_or(0);
                // Yatim: induk mati, atau induk bukan python live
                // (bakso/scene) yang sah. ffmpeg ekstra yang induknya
                // panel/shell lain tetap memegang stream key.
                if ppid <= 1 || !Path::new(&format!("/proc/{}", ppid)).exists() { true }
                else {
                    let pcmd = fs::read(format!("/proc/{}/cmdline", ppid)).unwrap_or_default();
                    let pcmd = String::from_utf8_lossy(&pcmd).replace('\0', " ");
                    // v1.0.110: induk ada tapi cmdline gagal terbaca
                    // (CPU jenuh/race) bukan bukti yatim; lewati
                    // putaran ini, jangan bunuh ffmpeg live sehat.
                    !pcmd.trim().is_empty()
                        && !(pcmd.contains("main.py") || pcmd.contains("live_scenes.py"))
                }
            };
            if is_bakso_py || is_orphan_ffmpeg { out.push(pid); }
        }
    }
    out
}
/// Bersihkan semua instance lama warung-bakso (tracked + yatim) sampai mati.
fn bakso_cleanup_old(st: &Arc<State>) {
    let _ = stop_proc(st, &format!("app:{}", BAKSO_APP));
    for _ in 0..3 {
        let pids = bakso_old_pids(st);
        if pids.is_empty() { return; }
        elog(st, &format!("membersihkan {} proses warung-bakso lama (pid {:?})", pids.len(), pids));
        for pid in &pids { kill_group(*pid, "TERM"); }
        for _ in 0..16 { if bakso_old_pids(st).is_empty() { break; } std::thread::sleep(Duration::from_millis(50)); }
        for pid in bakso_old_pids(st) { kill_group(pid, "KILL"); }
        for _ in 0..8 { if bakso_old_pids(st).is_empty() { break; } std::thread::sleep(Duration::from_millis(50)); }
    }
}
// ---------- Stop manual persisten (v1.0.119) ----------
// Bukti Kas 27 Des 2026: tombol Stop + Matikan auto-start di menu
// Aplikasi tidak berpengaruh (refresh pun sama) karena mode brutal
// menghidupkan Warung Bakso lagi <2 detik dan memaksa auto-start
// aktif lagi tiap 500ms. Perintah eksplisit Kas sekarang menang:
// Stop manual dicatat persisten di manual-off.txt, supervisor
// (umum + brutal) dan auto-start panel menghormatinya melewati
// refresh/restart panel/sandbox, sampai Kas menekan Start/Restart.
// Crash/kematian sendiri tetap dihidupkan lagi seperti sebelumnya;
// stop INTERNAL (watchdog, ganti scene, simpan pengaturan) tidak
// menyentuh catatan ini.
fn manual_off_load(home: &Path) -> HashSet<String> {
    fs::read_to_string(home.join("manual-off.txt")).unwrap_or_default()
        .lines().map(|l| l.trim().to_string())
        .filter(|l| l.starts_with("app:")).collect()
}
fn manual_off_contains(st: &Arc<State>, key: &str) -> bool {
    st.manual_off.lock().unwrap().contains(key)
}
fn manual_off_set(st: &Arc<State>, key: &str, on: bool) {
    if !key.starts_with("app:") { return; }
    let mut set = st.manual_off.lock().unwrap();
    let changed = if on { set.insert(key.to_string()) } else { set.remove(key) };
    if on { st.supervisor_off.lock().unwrap().insert(key.to_string()); }
    else { st.supervisor_off.lock().unwrap().remove(key); }
    if changed {
        let mut lines: Vec<String> = set.iter().cloned().collect();
        lines.sort();
        let _ = fs::write(st.home.join("manual-off.txt"),
            if lines.is_empty() { String::new() } else { lines.join("\n") + "\n" });
    }
}
/// Stop dari tombol panel/agen: langsung berhenti DAN tetap berhenti.
/// Idempotent: aplikasi yang sudah berhenti pun sukses (tetap off).
fn app_stop_manual(st: &Arc<State>, name: &str) -> Result<(), String> {
    manual_off_set(st, &format!("app:{}", name), true);
    if name == BAKSO_APP { bakso_cleanup_old(st); }
    else if name == RAIN_APP {
        // v1.0.123: Stop Hujan dari menu Aplikasi harus mematikan
        // rain_enabled juga; kalau hanya prosesnya dibunuh,
        // rain_supervisor menghidupkan lagi dalam 2 detik.
        st.bakso.lock().unwrap().rain_enabled = false;
        bakso_save(st);
        rain_stop(st);
    }
    else { let _ = stop_proc(st, &format!("app:{}", name)); }
    elog(st, &format!("aplikasi '{}' dihentikan manual dari panel; supervisor tidak menghidupkan lagi sampai Start manual", name));
    Ok(())
}
fn bakso_stop(st: &Arc<State>) -> Result<(), String> {
    bakso_cleanup_old(st);
    Ok(())
}
fn stop_proc(st: &Arc<State>, key: &str) -> Result<(), String> {
    st.supervisor_off.lock().unwrap().insert(key.to_string());
    if let Some(pid) = st.adopted.lock().unwrap().remove(key) {
        kill_group(pid, "TERM");
        for _ in 0..16 { if !pid_alive(pid) { break; } std::thread::sleep(Duration::from_millis(50)); }
        if pid_alive(pid) { kill_group(pid, "KILL"); }
        let _ = fs::remove_file(proc_pid_path(&st.home, key));
        return Ok(());
    }
    let mut p = st.procs.lock().unwrap();
    match p.get_mut(key) {
        Some(c) => {
            // Bunuh SELURUH process group (shell + python + ffmpeg anaknya).
            // Dulu hanya anak langsung: ffmpeg yatim tetap jalan berebut
            // stream key/port dengan instance baru.
            let pid = c.id();
            kill_group(pid, "TERM");
            for _ in 0..16 { if !pid_alive(pid) { break; } std::thread::sleep(Duration::from_millis(50)); }
            if pid_alive(pid) { kill_group(pid, "KILL"); }
            let _ = c.kill();
            let _ = c.wait();
            p.remove(key);
            drop(p);
            let _ = fs::remove_file(proc_pid_path(&st.home, key));
            Ok(())
        }
        None => Err("Tidak jalan".into()),
    }
}
/// Satu baris alasan kematian ke log aplikasi itu sendiri (v1.0.74).
/// Dulu proses yang mati setelah berjam-jam (tersangka OOM/kill) tidak
/// meninggalkan alasan apa pun di log: sesi baru mulai begitu saja dan
/// broadcast lama berakhir tanpa diagnosis. Sekali per kematian:
/// pemanggil membuang entri tracked sebelum/bersamaan menulis baris ini.
fn log_proc_death(st: &Arc<State>, key: &str, reason: &str) {
    let logdir = st.home.join("logs");
    let _ = fs::create_dir_all(&logdir);
    let logname = key.replace(':', "-").replace('/', "_");
    if let Ok(f) = OpenOptions::new().create(true).append(true)
        .open(logdir.join(format!("{}.log", logname))) {
        let _ = writeln!(&f, "=== proses mati {} : {} {} ===", now(), key, reason);
    }
    elog(st, &format!("proses '{}' mati: {}", key, reason));
}
fn exit_reason(status: &std::process::ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            let name = match sig {
                2 => "SIGINT", 6 => "SIGABRT", 9 => "SIGKILL (tersangka OOM/kill paksa)",
                11 => "SIGSEGV", 15 => "SIGTERM", _ => "",
            };
            return if name.is_empty() { format!("dibunuh sinyal {}", sig) }
                   else { format!("dibunuh sinyal {} {}", sig, name) };
        }
    }
    match status.code() {
        Some(code) => format!("kode keluar {}", code),
        None => "alasan keluar tidak terbaca".into(),
    }
}
fn crash_stderr_tail(st: &Arc<State>, key: &str) -> String {
    // v1.0.160: ekor log aplikasi untuk sebab crash, disensor
    // baris yang mungkin memuat key/token/URL RTMP.
    let tail = tail_log(st, key, 40);
    let mut lines: Vec<String> = tail.lines().map(clean_log_line)
        .filter(|l| !l.is_empty()
            && !l.to_lowercase().contains("stream_key")
            && !l.to_lowercase().contains("token")
            && !l.contains("rtmp://") && !l.contains("rtmps://"))
        .collect();
    if lines.len() > 8 { lines = lines.split_off(lines.len() - 8); }
    lines.join(" | ").chars().take(900).collect()
}
fn bakso_exit_file_reason(st: &Arc<State>) -> String {
    // Wrapper shell Warung Bakso menulis kode keluar python ke
    // .bakso-exit; panel baru/adopsi tetap bisa membacanya.
    let txt = fs::read_to_string(bakso_dir(st).join(".bakso-exit")).unwrap_or_default();
    let code = txt.split_whitespace().next().unwrap_or("");
    if code.is_empty() { String::new() } else { format!("kode keluar {} (catatan wrapper)", code) }
}
fn proc_running(st: &Arc<State>, key: &str) -> bool {
    {
        let mut p = st.procs.lock().unwrap();
        if let Some(c) = p.get_mut(key) {
            match c.try_wait() {
                Ok(None) => return true,
                Ok(Some(status)) => {
                    // Mati: buang entri (sekali saja) + catat alasannya
                    // ke log aplikasi itu, supaya kematian berikutnya
                    // terdiagnosis (kode keluar vs sinyal OOM/kill).
                    let pid = c.id();
                    p.remove(key);
                    drop(p);
                    let _ = fs::remove_file(proc_pid_path(&st.home, key));
                    if key == format!("app:{}", RAIN_APP) {
                        let mut h = st.rain_health.lock().unwrap();
                        h.last_exit = exit_reason(&status);
                        h.last_died_at = now();
                    }
                    let reason = format!("pid {} {}", pid, exit_reason(&status));
                    st.proc_last_exit.lock().unwrap().insert(key.to_string(), reason.clone());
                    log_proc_death(st, key, &reason);
                    return false;
                }
                Err(_) => {}
            }
        }
    }
    let pid = st.adopted.lock().unwrap().get(key).copied();
    match pid {
        Some(pid) if pid_alive(pid) => true,
        Some(pid) => {
            st.adopted.lock().unwrap().remove(key);
            let _ = fs::remove_file(proc_pid_path(&st.home, key));
            // v1.0.160 adopsi tidak lagi kehilangan kode: wrapper
            // shell menulis .bakso-exit; proses lama tanpa wrapper
            // memakai ekor stderr log sebagai sebab.
            let file_reason = if key == format!("app:{}", BAKSO_APP) { bakso_exit_file_reason(st) } else { String::new() };
            let reason = if !file_reason.is_empty() {
                format!("pid {} (adopsi) {}", pid, file_reason)
            } else {
                format!("pid {} (adopsi) hilang; kode tidak terbaca (proses lama tanpa wrapper), ekor log: {}", pid, crash_stderr_tail(st, key))
            };
            st.proc_last_exit.lock().unwrap().insert(key.to_string(), reason.clone());
            log_proc_death(st, key, &reason);
            false
        }
        None => false,
    }
}
/// Perkiraan progres pasang dari log apt: antre 5%, apt update 15%,
/// unduh paket 40%, unpack/setup dihitung dari jumlah paket.
/// Progres pasang Warung Bakso dari baris penanda "[bakso NN%] ..."
/// TERAKHIR di log. Tahapnya teks log apa adanya, bukan label statis.
fn bakso_progress_from_log(t: &str) -> Option<(u32, String)> {
    let mut last = None;
    for line in t.lines() {
        if let Some(rest) = line.trim().strip_prefix("[bakso ") {
            if let Some((pct, stage)) = rest.split_once("%] ") {
                if let Ok(pct) = pct.parse::<u32>() {
                    last = Some((pct.min(100), stage.chars().take(90).collect()));
                }
            }
        }
    }
    last
}
fn install_progress(st: &Arc<State>, id: &str, state: &str) -> (u32, String) {
    if state == "done" { return (100, "Selesai".into()); }
    if state == "error" { return (100, "Gagal".into()); }
    if state != "running" { return (0, String::new()); }
    let t = fs::read_to_string(st.home.join("logs").join(format!("install-{}.log", id))).unwrap_or_default();
    if id == "bakso" {
        // v1.0.115+116: persen/tahap dari baris penanda TERAKHIR di
        // log pasang; tahap ditimpa baris log terakhir yang berarti
        // (Downloading..., Get:..., Setting up...) supaya Kas lihat
        // lagi ngapain sekarang, bukan label membeku.
        if let Some((pct, stage)) = bakso_progress_from_log(&t) {
            let last = t.lines().rev().map(clean_log_line)
                .find(|l| !l.is_empty()).unwrap_or_default();
            if !last.is_empty() && !last.starts_with("[bakso") {
                return (pct, last.chars().take(90).collect());
            }
            return (pct, stage);
        }
    }
    if t.contains("Menunggu antrean") && !t.contains("Giliran") { return (5, "Menunggu antrean".into()); }
    let mut total = 0u32;
    for line in t.lines() {
        if line.contains("newly installed") {
            let nums: Vec<u32> = line.split(|c: char| !c.is_ascii_digit())
                .filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect();
            if nums.len() >= 2 { total = nums[0] + nums[1]; }
        }
    }
    let setup = t.matches("Setting up ").count() as u32;
    let unpack = t.matches("Unpacking ").count() as u32;
    if total > 0 && (setup > 0 || unpack > 0) {
        let done = setup.max(unpack / 2);
        let pct = 50 + (45 * done.min(total) / total.max(1));
        return (pct.min(95), format!("Memasang paket {}/{}", done.min(total), total));
    }
    if t.contains("Get:") || t.contains("Fetched") { return (40, "Mengunduh paket".into()); }
    if t.contains("Reading package lists") || t.contains("Hit:") { return (20, "Memperbarui daftar paket".into()); }
    (10, "Memasang".into())
}
/// v1.0.153: baca ekor berkas saja (seek 256 KiB), bukan seluruh log.
fn tail_file(path: &Path, lines: usize) -> String {
    let raw = (|| -> Option<String> {
        let mut f = File::open(path).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(256 * 1024))).ok()?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).ok()?;
        Some(String::from_utf8_lossy(&buf).into_owned())
    })().unwrap_or_default();
    let ls: Vec<&str> = raw.lines().collect();
    let start = ls.len().saturating_sub(lines);
    ls[start..].join("\n")
}
fn tail_log(st: &Arc<State>, key: &str, lines: usize) -> String {
    let logname = key.replace(':', "-").replace('/', "_");
    tail_file(&st.home.join("logs").join(format!("{}.log", logname)), lines)
}
/// Satu baris log dibersihkan untuk ditampilkan: kode ANSI dibuang,
/// sisa progress apt/pip yang memakai \r sudah dipisah pemanggil.
fn clean_log_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // Lewati urutan CSI: ESC [ ... huruf akhir.
            let mut it = chars.by_ref();
            if it.next() == Some('[') {
                for c2 in it { if c2.is_ascii_alphabetic() { break; } }
            }
            continue;
        }
        if c != '\u{8}' { out.push(c); }
    }
    out.trim().to_string()
}
/// Ekor log install yang siap tampil: baris kosong dibuang, progress
/// \r apt/pip jadi baris sendiri-sendiri (yang terakhir = keadaan
/// sekarang), hanya `lines` baris terakhir. Murni, bisa diuji.
fn log_tail_text(raw: &str, lines: usize) -> (String, String) {
    let ls: Vec<String> = raw.split(|c| c == '\n' || c == '\r')
        .map(clean_log_line).filter(|l| !l.is_empty()).collect();
    let last = ls.last().cloned().unwrap_or_default();
    let start = ls.len().saturating_sub(lines);
    (ls[start..].join("\n"), last)
}
/// Baca ekor log install-<id>.log tanpa membaca seluruh berkas
/// (dipanggil polling panel 2x/detik): 64 KiB terakhir saja.
/// Balikan: (ekor log bersih, baris terakhir, umur baris terakhir
/// dalam detik dari mtime berkas; 0 = baru saja / tidak ada berkas).
fn install_log_tail(st: &Arc<State>, id: &str, lines: usize) -> (String, String, u64) {
    let path = st.home.join("logs").join(format!("install-{}.log", id));
    let age = fs::metadata(&path).and_then(|m| m.modified()).ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|t| now().saturating_sub(t.as_secs())).unwrap_or(0);
    let raw = (|| -> Option<String> {
        let mut f = File::open(&path).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(64 * 1024))).ok()?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).ok()?;
        Some(String::from_utf8_lossy(&buf).into_owned())
    })().unwrap_or_default();
    let (tail, last) = log_tail_text(&raw, lines);
    (tail, last, age)
}

// ---------- Hosting ----------
/// 404 generik yang sama untuk semua jalur tidak dikenal/sensitif:
/// dorking tidak bisa membedakan ada/tidaknya berkas panel.
fn generic_404(stream: &mut TcpStream) {
    respond(stream, 404, "text/html; charset=utf-8",
        b"<!doctype html><html><head><title>404</title></head><body><h1>404 - Tidak ditemukan</h1></body></html>",
        "X-Robots-Tag: noindex, nofollow\r\nCache-Control: no-store\r\n");
}
/// Jalur sensitif yang tidak pernah disajikan dari web root situs
/// mana pun (static/PHP/proxy): env, config, kunci, log, backup,
/// panel-data. File sensitif panel sendiri ada di home, di luar
/// folder situs (home/sites/*), ini lapis kedua bila berkas
/// sensitif tertaruh di dalam folder situs.
fn path_sensitif(rel: &str) -> bool {
    let lower = rel.to_lowercase();
    let segs: Vec<&str> = lower.split('/').filter(|x| !x.is_empty()).collect();
    for seg in &segs {
        if seg.starts_with(".env") || *seg == ".git" || *seg == ".svn"
            || *seg == "panel-data" || *seg == "mariadb-data"
            || *seg == "wp-config.php" || *seg == ".htpasswd"
            || seg.starts_with("panel-secret.key") || *seg == "password.hash"
            || *seg == "secrets.enc" || seg.starts_with("backup-")
            || seg.starts_with("restore-") || seg.starts_with(".bakso-")
            || seg.starts_with("id_rsa") || seg.starts_with("id_ed25519")
            || seg.ends_with(".conf") || seg.ends_with(".key")
            || seg.ends_with(".hash") || seg.ends_with(".log")
            || seg.ends_with(".sql") || seg.ends_with(".pem")
            || seg.contains(".tar.gz") {
            return true;
        }
    }
    false
}
/// Allowlist file publik langsung (anti-dorking v1.0.165): situs
/// statis hanya menyajikan URL path lengkap ke berkas publik
/// (gambar.jpg, style.css, index.html, ...). Ekstensi lain,
/// listing direktori, dan config = generic 404 yang sama.
/// Login panel/terminal SSH tidak kena aturan ini.
fn file_publik_diizinkan(rel: &str) -> bool {
    let lower = rel.to_lowercase();
    let name = lower.rsplit('/').next().unwrap_or("");
    if name.is_empty() { return true; } // direktori -> index.html saja
    match name.rsplit('.').next().unwrap_or("") {
        "html" | "htm" | "css" | "js" | "mjs" | "txt" | "xml"
        | "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "ico" | "avif"
        | "mp4" | "webm" | "mp3" | "ogg" | "wav" | "m4a"
        | "woff" | "woff2" | "ttf" | "otf" | "pdf" => true,
        _ => false,
    }
}
fn serve_static(stream: &mut TcpStream, folder: &str, rel: &str) {
    if path_sensitif(rel) || !file_publik_diizinkan(rel) { generic_404(stream); return; }
    let base = match fs::canonicalize(folder) { Ok(b) => b, Err(_) => { err(stream, 404, "Folder situs tidak ada"); return; } };
    let mut target = base.join(rel.trim_start_matches('/'));
    if target.is_dir() {
        if base.join(rel.trim_start_matches('/')).join("index.html").exists() { target = target.join("index.html"); }
        else if target.join("index.php").exists() { target = target.join("index.php"); }
    }
    let canon = match fs::canonicalize(&target) { Ok(c) => c, Err(_) => { respond(stream, 404, "text/html; charset=utf-8", b"<h1>404 - Tidak ditemukan</h1>", ""); return; } };
    if !canon.starts_with(&base) { err(stream, 400, "Path tidak valid"); return; }
    if canon.is_dir() { generic_404(stream); return; }
    match fs::read(&canon) {
        Ok(data) => respond(stream, 200, mime(&canon.to_string_lossy()), &data, ""),
        Err(_) => generic_404(stream),
    }
}
/// Host publik asli dari reverse proxy di depan panel (mis. HTTPS Altare:
/// Host yang sampai ke panel bisa alamat upstream us-dal02...:27981,
/// sedangkan host publik ada di X-Forwarded-Host / Forwarded).
fn forwarded_host(req: &Req) -> Option<String> {
    let valid = |h: &str| !h.is_empty() && h.len() <= 255
        && h.chars().all(|c| c.is_alphanumeric() || ".-:[]".contains(c));
    if let Some(v) = req.headers.get("x-forwarded-host") {
        let h = v.split(',').next().unwrap_or("").trim().to_string();
        if valid(&h) { return Some(h); }
    }
    if let Some(v) = req.headers.get("forwarded") {
        for part in v.split(';') {
            if let Some(h) = part.trim().strip_prefix("host=") {
                let h = h.trim().trim_matches('"').to_string();
                if valid(&h) { return Some(h); }
            }
        }
    }
    None
}
/// Skema publik asli. Tanpa header proto tapi ada X-Forwarded-Host,
/// panel hampir pasti di belakang terminator TLS (Altare/Cloudflare):
/// anggap https supaya aset WordPress tidak jadi mixed-content http.
fn forwarded_proto(req: &Req) -> String {
    // Cloudflare di depan gateway Altare mengirim CF-Visitor berisi skema
    // publik asli, walau X-Forwarded-Proto dari gateway bisa "http"
    // (gateway->panel memang http). Skema publik https menang.
    if let Some(v) = req.headers.get("cf-visitor") {
        let v = v.to_lowercase().replace(' ', "");
        if v.contains("\"scheme\":\"https\"") { return "https".into(); }
    }
    if let Some(v) = req.headers.get("x-forwarded-proto") {
        let p = v.split(',').next().unwrap_or("").trim().to_lowercase();
        if p == "https" || p == "http" { return p; }
    }
    if let Some(v) = req.headers.get("forwarded") {
        for part in v.split(';') {
            if let Some(p) = part.trim().strip_prefix("proto=") {
                let p = p.trim().trim_matches('"').to_lowercase();
                if p == "https" || p == "http" { return p; }
            }
        }
    }
    if req.headers.get("x-forwarded-ssl").map(|v| v.to_lowercase()) == Some("on".into())
        || req.headers.get("x-forwarded-scheme").map(|v| v.to_lowercase()) == Some("https".into()) {
        return "https".into();
    }
    if forwarded_host(req).is_some() { return "https".into(); }
    // Domain publik Altare (mis. laswate.go.altare.global, tanpa port
    // upstream) hanya melayani HTTPS di gateway; Host upstream langsung
    // selalu membawa port panel (us-dal02...:27981) jadi tidak kena ini.
    let host = req.headers.get("host").map(|h| h.to_lowercase()).unwrap_or_default();
    let host_noport = host.strip_suffix(":443").unwrap_or(&host);
    if host_noport.ends_with(".go.altare.global") && !host_noport.contains(':') {
        return "https".into();
    }
    "http".into()
}
/// Tulis ulang URL http://host-publik -> https://host-publik di badan
/// teks (HTML/CSS/JS/JSON). Ini jaring pengaman terakhir mixed-content:
/// walau wp-config/DB WordPress masih menyimpan alamat http (instalasi
/// lama), CSS/JS/form yang sampai ke browser sudah https semua.
fn rewrite_https_urls(body: &[u8], host: &str) -> Vec<u8> {
    let text = String::from_utf8_lossy(body);
    let plain = format!("http://{}", host);
    let escaped = format!("http:\\/\\/{}", host);
    if !text.contains(&plain) && !text.contains(&escaped) { return body.to_vec(); }
    text.replace(&plain, &format!("https://{}", host))
        .replace(&escaped, &format!("https:\\/\\/{}", host))
        .into_bytes()
}
fn proxy(stream: &mut TcpStream, req: &Req, port: u16, rel_path: &str, prefix: &str) {
    let mut up = match TcpStream::connect(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(e) => { respond(stream, 502, "text/html; charset=utf-8", format!("<h1>502</h1><p>App di port {} tidak merespons: {}</p>", port, e).as_bytes(), ""); return; }
    };
    up.set_read_timeout(Some(Duration::from_secs(30))).ok();
    let path = if req.qs.is_empty() { rel_path.to_string() } else { format!("{}?{}", rel_path, req.qs) };
    // Teruskan Host + skema PUBLIK asli ke PHP/app, bukan alamat upstream
    // panel (us-dal02...:27981) - kalau tidak, WordPress membuat URL aset
    // http://upstream/... yang diblokir browser sebagai mixed content.
    let orig_host = forwarded_host(req)
        .or_else(|| req.headers.get("host").cloned())
        .unwrap_or_else(|| format!("127.0.0.1:{}", port));
    let proto = forwarded_proto(req);
    let https = proto == "https";
    let mut head = format!("{} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nX-Forwarded-Host: {}\r\nX-Forwarded-Proto: {}\r\nX-Forwarded-Port: {}\r\nForwarded: host={};proto={}\r\n",
        req.method, path, orig_host, orig_host, proto, if https { 443 } else { 80 }, orig_host, proto);
    if https { head.push_str("X-Forwarded-Ssl: on\r\n"); }
    if !prefix.is_empty() { head.push_str(&format!("X-Panel-Prefix: {}\r\n", prefix)); }
    for (k, v) in &req.headers {
        // accept-encoding dibuang: badan teks harus identity supaya bisa
        // ditulis ulang http->https (gzip tidak bisa di-replace mentah).
        if k != "host" && k != "connection" && k != "x-forwarded-host" && k != "x-forwarded-proto"
            && k != "x-forwarded-port" && k != "x-forwarded-ssl" && k != "accept-encoding"
            && k != "forwarded" && k != "x-forwarded-scheme" && k != "x-panel-prefix" {
            head.push_str(&format!("{}: {}\r\n", k, v));
        }
    }
    head.push_str("\r\n");
    if up.write_all(head.as_bytes()).is_err() || up.write_all(&req.body).is_err() {
        respond(stream, 502, "text/plain", b"502 proxy gagal", ""); return;
    }
    // Baca kepala respons dulu: Location/Set-Cookie diperbaiki, badan teks
    // di-buffer untuk rewrite; sisanya (gambar/video/dll) tetap streaming.
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 16384];
    let head_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") { break pos + 4; }
        if buf.len() > 65536 { break buf.len(); }
        match up.read(&mut chunk) {
            Ok(0) => break buf.len(),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => break buf.len(),
        }
    };
    if head_end == 0 { return; }
    let head_text = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head_text.lines();
    let status_line = lines.next().unwrap_or("HTTP/1.1 502 Bad Gateway").to_string();
    let status: u16 = status_line.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(502);
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_lowercase(), v.trim().to_string()));
        }
    }
    let get_h = |name: &str| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
    let ctype = get_h("content-type").unwrap_or_default().to_lowercase();
    let textual = ctype.starts_with("text/") || ctype.contains("json")
        || ctype.contains("javascript") || ctype.contains("xml");
    let encoded = get_h("content-encoding").map(|v| !v.is_empty() && v != "identity").unwrap_or(false);
    let clen: Option<usize> = get_h("content-length").and_then(|v| v.parse().ok());
    let chunked = get_h("transfer-encoding").map(|v| v.to_lowercase().contains("chunked")).unwrap_or(false);
    let no_body = req.method == "HEAD" || status == 204 || status == 304 || (100..200).contains(&status);
    let buffer_body = https && textual && !encoded && !no_body
        && clen.map(|n| n <= 16 * 1024 * 1024).unwrap_or(true);
    // Kepala keluar: hop-by-hop dibuang, Location http->https, cookie Secure.
    let mut out_head = format!("{}\r\n", status_line);
    for (k, v) in &headers {
        if ["connection", "keep-alive", "proxy-connection", "te", "trailer", "upgrade"].contains(&k.as_str()) { continue; }
        if buffer_body && (k == "content-length" || k == "transfer-encoding") { continue; }
        let mut val = v.clone();
        if https && k == "location" {
            val = val.replace(&format!("http://{}", orig_host), &format!("https://{}", orig_host));
        }
        if https && k == "set-cookie" && !val.to_lowercase().contains("secure") {
            val.push_str("; Secure");
        }
        out_head.push_str(&format!("{}: {}\r\n", k, val));
    }
    let rest = buf[head_end..].to_vec();
    if !buffer_body {
        out_head.push_str("Connection: close\r\n\r\n");
        if stream.write_all(out_head.as_bytes()).is_err() { return; }
        if stream.write_all(&rest).is_err() { return; }
        loop {
            match up.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => { if stream.write_all(&chunk[..n]).is_err() { break; } }
                Err(_) => break,
            }
        }
        return;
    }
    // Badan teks: baca sampai habis (content-length / chunked / tutup).
    let mut raw = rest;
    loop {
        let done = if let Some(n) = clen { raw.len() >= n }
            else if chunked { raw.windows(5).any(|w| w == b"\r\n0\r\n") || raw.starts_with(b"0\r\n") }
            else { false };
        if done || raw.len() > 32 * 1024 * 1024 { break; }
        match up.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    let body: Vec<u8> = if chunked {
        // Dekode chunked sederhana.
        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos < raw.len() {
            let Some(eol) = raw[pos..].windows(2).position(|w| w == b"\r\n") else { break };
            let size_s = String::from_utf8_lossy(&raw[pos..pos + eol]).into_owned();
            let size = usize::from_str_radix(size_s.split(';').next().unwrap_or("").trim(), 16).unwrap_or(0);
            pos += eol + 2;
            if size == 0 { break; }
            let take = size.min(raw.len().saturating_sub(pos));
            out.extend_from_slice(&raw[pos..pos + take]);
            pos += take + 2; // data + CRLF
        }
        out
    } else if let Some(n) = clen {
        raw[..n.min(raw.len())].to_vec()
    } else { raw };
    let body = rewrite_https_urls(&body, &orig_host);
    out_head.push_str(&format!("Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()));
    let _ = stream.write_all(out_head.as_bytes());
    let _ = stream.write_all(&body);
}

// ---------- Paksa HTTPS WordPress (anti mixed-content) ----------
// Blok ini disisipkan panel ke wp-config.php (instalasi baru maupun lama).
// Tanpa ini WordPress di belakang gateway HTTPS Altare mengira skemanya
// http: URL CSS/JS dan action form login jadi http://... lalu diblokir
// browser sebagai mixed content (tampilan polos tanpa CSS).
const WP_HTTPS_BEGIN: &str = "// BEGIN hozin-panel https";
const WP_HTTPS_END: &str = "// END hozin-panel https";
fn wp_https_block() -> &'static str {
    r#"// BEGIN hozin-panel https (dikelola panel, jangan edit manual)
$wp_fwd_proto = isset( $_SERVER['HTTP_X_FORWARDED_PROTO'] )
    ? strtolower( trim( explode( ',', $_SERVER['HTTP_X_FORWARDED_PROTO'] )[0] ) ) : '';
if ( isset( $_SERVER['HTTP_CF_VISITOR'] )
    && strpos( str_replace( ' ', '', strtolower( $_SERVER['HTTP_CF_VISITOR'] ) ), '"scheme":"https"' ) !== false ) {
    $wp_fwd_proto = 'https';
}
$wp_fwd_host = isset( $_SERVER['HTTP_X_FORWARDED_HOST'] )
    ? trim( explode( ',', $_SERVER['HTTP_X_FORWARDED_HOST'] )[0] ) : '';
if ( $wp_fwd_host !== '' && ! preg_match( '/^[A-Za-z0-9.\-:\[\]]+$/', $wp_fwd_host ) ) { $wp_fwd_host = ''; }
$wp_host = $wp_fwd_host !== '' ? $wp_fwd_host
    : ( isset( $_SERVER['HTTP_HOST'] ) ? $_SERVER['HTTP_HOST'] : '' );
if ( $wp_host !== '' && ! preg_match( '/^[A-Za-z0-9.\-:\[\]]+$/', $wp_host ) ) { $wp_host = ''; }
$wp_is_https = $wp_fwd_proto === 'https'
    || ( $wp_fwd_proto === '' && $wp_fwd_host !== '' )
    || ( isset( $_SERVER['HTTP_X_FORWARDED_SSL'] ) && strtolower( $_SERVER['HTTP_X_FORWARDED_SSL'] ) === 'on' )
    || (bool) preg_match( '/\.go\.altare\.global(?::443)?$/', $wp_host );
if ( $wp_is_https ) {
    $_SERVER['HTTPS'] = 'on';
    $_SERVER['SERVER_PORT'] = 443;
    if ( ! defined( 'FORCE_SSL_ADMIN' ) ) { define( 'FORCE_SSL_ADMIN', true ); }
}
if ( $wp_host !== '' && ! defined( 'WP_HOME' ) ) {
    $wp_scheme = $wp_is_https ? 'https' : 'http';
    $wp_prefix = isset( $_SERVER['HTTP_X_PANEL_PREFIX'] ) ? $_SERVER['HTTP_X_PANEL_PREFIX'] : '';
    if ( ! preg_match( '#^/[A-Za-z0-9._\-/]*$#', $wp_prefix ) ) { $wp_prefix = ''; }
    define( 'WP_HOME', $wp_scheme . '://' . $wp_host . $wp_prefix );
    if ( ! defined( 'WP_SITEURL' ) ) { define( 'WP_SITEURL', WP_HOME ); }
}
// END hozin-panel https
"#
}
/// Cari define( 'NAMA', ... ) pertama. Hasil: (awal isi literal, akhir
/// isi literal, nilai literal). Nilai None = bukan literal string
/// (mis. getenv()/konstanta lain) — dikelola pemilik, jangan disentuh.
fn wp_define_literal(text: &str, name: &str) -> Option<(usize, usize, Option<String>)> {
    let bytes = text.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = text[from..].find("define") {
        let start = from + rel;
        let mut i = start + 6;
        let skip_ws = |mut j: usize| { while j < bytes.len() && bytes[j].is_ascii_whitespace() { j += 1; } j };
        i = skip_ws(i);
        if i >= bytes.len() || bytes[i] != b'(' { from = start + 6; continue; }
        i = skip_ws(i + 1);
        if i >= bytes.len() || (bytes[i] != b'\'' && bytes[i] != b'"') { from = start + 6; continue; }
        let q = bytes[i];
        let name_start = i + 1;
        let Some(name_end_rel) = text[name_start..].find(q as char) else { return None };
        let name_end = name_start + name_end_rel;
        if &text[name_start..name_end] != name { from = name_end + 1; continue; }
        i = skip_ws(name_end + 1);
        if i >= bytes.len() || bytes[i] != b',' { return Some((i, i, None)); }
        i = skip_ws(i + 1);
        if i >= bytes.len() || (bytes[i] != b'\'' && bytes[i] != b'"') {
            return Some((i, i, None));
        }
        let q2 = bytes[i];
        let val_start = i + 1;
        let mut j = val_start;
        let mut val = String::new();
        while j < bytes.len() {
            match bytes[j] {
                b'\\' if j + 1 < bytes.len() => {
                    let n = bytes[j + 1];
                    if n == q2 || n == b'\\' { val.push(n as char); j += 2; }
                    else { val.push('\\'); j += 1; }
                }
                c if c == q2 => return Some((val_start, j, Some(val))),
                c => {
                    // salin satu char UTF-8 utuh
                    let ch_len = text[j..].chars().next().map(|ch| ch.len_utf8()).unwrap_or(1);
                    val.push_str(&text[j..j + ch_len.min(bytes.len() - j)]);
                    j += ch_len.max(1);
                    let _ = c;
                }
            }
        }
        return Some((val_start, j, None)); // literal tidak tertutup: jangan sentuh
    }
    None
}
fn wp_salt_values(text: &str) -> Vec<String> {
    ["AUTH_KEY", "SECURE_AUTH_KEY", "LOGGED_IN_KEY", "NONCE_KEY",
     "AUTH_SALT", "SECURE_AUTH_SALT", "LOGGED_IN_SALT", "NONCE_SALT"]
        .iter().filter_map(|n| wp_define_literal(text, n).and_then(|(_, _, v)| v)).collect()
}
/// Key layak menurut WordPress AI Key Encryption: tidak kosong, bukan
/// placeholder wp-config-sample, bukan salinan salt/key autentikasi.
fn wp_secrets_key_usable(text: &str, value: &str) -> bool {
    let v = value.trim();
    !v.is_empty() && v != "put your unique phrase here"
        && !wp_salt_values(text).iter().any(|s| s == v)
}
/// Status untuk panel (tanpa pernah mengekspos nilainya).
fn wp_secrets_key_ready(text: &str) -> bool {
    match wp_define_literal(text, "WP_SECRETS_KEY") {
        Some((_, _, Some(v))) => wp_secrets_key_usable(text, &v),
        Some((_, _, None)) => true, // ekspresi milik pemilik (mis. getenv)
        None => false,
    }
}
/// Pastikan WP_SECRETS_KEY ada dan layak di teks wp-config.
/// KEAMANAN: key layak yang sudah ada TIDAK PERNAH diganti/di-rotate —
/// menggantinya membuat secret terenkripsi tidak terbaca. Hanya nilai
/// kosong/placeholder/salinan salt (yang ditolak WordPress, jadi belum
/// ada secret yang terenkripsi dengannya) yang diganti key acak baru.
/// True bila teks berubah.
fn ensure_wp_secrets_key(text: &mut String) -> Result<bool, String> {
    match wp_define_literal(text, "WP_SECRETS_KEY") {
        Some((_, _, Some(v))) if wp_secrets_key_usable(text, &v) => Ok(false),
        Some((a, b, Some(_))) => {
            let key = wp_secrets_key_new()?;
            text.replace_range(a..b, &key);
            Ok(true)
        }
        Some((_, _, None)) => Ok(false),
        None => {
            let key = wp_secrets_key_new()?;
            let line = format!(
                "// Ditulis Hozin Panel: kunci enkripsi API key WordPress AI.\n\
                 // JANGAN diganti/dihapus sesudah API key tersimpan terenkripsi.\n\
                 define( 'WP_SECRETS_KEY', '{}' );\n", key);
            let insert_at = text.find(WP_HTTPS_BEGIN)
                .or_else(|| text.find("if ( ! defined( 'ABSPATH' ) )"))
                .or_else(|| text.find("require_once ABSPATH"))
                .or_else(|| text.find("require_once( ABSPATH"))
                .unwrap_or(text.len());
            text.insert_str(insert_at, &line);
            Ok(true)
        }
    }
}
/// Perbaiki wp-config.php yang sudah ada: blok HTTPS panel terbaru +
/// WP_SECRETS_KEY otomatis (key layak lama dipertahankan persis).
/// Rahasia/DB lain tidak disentuh. Idempoten; true bila file berubah.
fn repair_wp_config(folder: &Path) -> Result<bool, String> {
    // Request bersamaan tidak boleh menulis file tmp yang sama.
    static LOCK: std::sync::OnceLock<Mutex<()>> = std::sync::OnceLock::new();
    let _guard = LOCK.get_or_init(|| Mutex::new(())).lock().unwrap();
    let path = folder.join("wp-config.php");
    let old = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(_) => return Ok(false), // bukan WordPress / belum ada config
    };
    let block = wp_https_block();
    let mut text = old.clone();
    if !text.contains(block) {
        // Buang blok berpenanda versi sebelumnya.
        if let (Some(a), Some(b)) = (text.find(WP_HTTPS_BEGIN), text.find(WP_HTTPS_END)) {
            if b > a {
                let end = b + WP_HTTPS_END.len();
                let end = if text[end..].starts_with('\n') { end + 1 } else { end };
                text.replace_range(a..end, "");
            }
        }
        // Buang blok lama tanpa penanda (template install <= v1.0.65): dari
        // komentar pembukanya sampai sebelum ABSPATH/wp-settings.
        if let Some(a) = text.find("// Di belakang HTTPS Altare") {
            let tail = &text[a..];
            let cut = tail.find("if ( ! defined( 'ABSPATH' ) )")
                .or_else(|| tail.find("require_once ABSPATH"));
            if let Some(c) = cut { text.replace_range(a..a + c, ""); }
        }
        // Sisipkan blok baru sebelum wp-settings dimuat.
        let insert_at = text.find("if ( ! defined( 'ABSPATH' ) )")
            .or_else(|| text.find("require_once ABSPATH"))
            .or_else(|| text.find("require_once( ABSPATH"))
            .unwrap_or(text.len());
        text.insert_str(insert_at, block);
    }
    ensure_wp_secrets_key(&mut text)?;
    if text == old { return Ok(false); }
    // Tulis atomik + cek sintaks PHP dulu; config rusak tidak boleh lolos.
    let tmp = folder.join("wp-config.php.tmp-panel");
    fs::write(&tmp, &text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt;
      let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)); }
    if which("php") {
        let ok = Command::new("php").arg("-l").arg(&tmp)
            .stdout(Stdio::null()).stderr(Stdio::null())
            .status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            let _ = fs::remove_file(&tmp);
            return Err("wp-config hasil perbaikan gagal cek sintaks PHP, config lama dipertahankan".into());
        }
    }
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt;
      let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)); }
    Ok(true)
}

/// Penjaga tema WordPress: functions.php tema yang error sintaks membuat
/// situs + wp-admin 500 total dan pemilik tidak bisa masuk untuk
/// memperbaikinya. Bila php -l membuktikan error, berkas rusak disimpan
/// sebagai .rusak-<waktu> dan diganti functions.php minimal yang aman,
/// supaya situs hidup lagi. Dicek per berkas berdasarkan mtime+ukuran.
fn guard_wp_theme(st: &Arc<State>, folder: &Path) {
    if !folder.join("wp-config.php").exists() || !which("php") { return; }
    static CACHE: Mutex<Option<HashMap<PathBuf, (u64, u64)>>> = Mutex::new(None);
    let themes = folder.join("wp-content").join("themes");
    let Ok(rd) = fs::read_dir(&themes) else { return };
    for e in rd.flatten() {
        let f = e.path().join("functions.php");
        let Ok(md) = fs::metadata(&f) else { continue };
        let mtime = md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        let sig = (mtime, md.len());
        {
            let mut g = CACHE.lock().unwrap();
            let map = g.get_or_insert_with(HashMap::new);
            if map.get(&f) == Some(&sig) { continue; }
            map.insert(f.clone(), sig);
        }
        let ok = Command::new("php").arg("-l").arg(&f)
            .stdout(Stdio::null()).stderr(Stdio::null())
            .status().map(|x| x.success()).unwrap_or(true);
        if ok { continue; }
        let bak = e.path().join(format!("functions.php.rusak-{}", now()));
        if fs::rename(&f, &bak).is_ok() {
            let minimal = "<?php\n// functions.php lama error sintaks dan membuat situs 500;\n// panel menyimpannya sebagai functions.php.rusak-* dan memasang\n// pengganti minimal ini supaya situs hidup lagi.\nadd_action('after_setup_theme', function () { add_theme_support('title-tag'); });\nadd_action('wp_enqueue_scripts', function () { wp_enqueue_style('laswate-style', get_stylesheet_uri(), [], '1.0'); });\n";
            let _ = fs::write(&f, minimal);
            elog(st, &format!("PERINGATAN tema '{}' functions.php error sintaks: disimpan ke {} dan diganti minimal, situs dipulihkan", e.file_name().to_string_lossy(), bak.display()));
        }
    }
}
fn ensure_php(st: &Arc<State>, site: &Site) -> Result<(), String> {
    // WordPress lama: paksa HTTPS + WP_SECRETS_KEY di wp-config
    // (anti CSS polos/mixed-content; enkripsi API key WordPress AI).
    guard_wp_theme(st, Path::new(&site.folder));
    match repair_wp_config(Path::new(&site.folder)) {
        Ok(true) => elog(st, &format!("wp-config situs '{}' diperbaiki: paksa HTTPS + WP_SECRETS_KEY (nilai tidak dicatat)", site.name)),
        Ok(false) => {}
        Err(e) => elog(st, &format!("PERINGATAN perbaikan wp-config situs '{}': {}", site.name, e)),
    }
    let key = format!("php:{}", site.name);
    if proc_running(st, &key) { return Ok(()); }
    // v1.0.84 crash loop php:laswate kode 1 tiap 4 detik: port situs
    // sudah dipegang php yatim dari panel sebelumnya, php baru gagal
    // bind (Address already in use) dan supervisor mengulanginya
    // selamanya. Adopsi php yatim di port yang sama; port sibuk oleh
    // proses bukan php = error jelas, bukan start berulang.
    if TcpStream::connect(("127.0.0.1", site.port)).is_ok() {
        let mut yatim: Option<u32> = None;
        if let Ok(rd) = fs::read_dir("/proc") {
            for e in rd.flatten() {
                let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
                if pid == std::process::id() { continue; }
                let cmd = proc_cmdline(pid);
                if cmd.contains("php") && cmd.contains("-S")
                    && cmd.contains(&format!("127.0.0.1:{}", site.port)) {
                    yatim = Some(pid); break;
                }
            }
        }
        match yatim {
            Some(pid) => {
                let _ = Command::new("renice").args(["-n", "15", "-p", &pid.to_string()])
                    .stdout(Stdio::null()).stderr(Stdio::null()).status();
                st.adopted.lock().unwrap().insert(key.clone(), pid);
                proc_pid_write(&st.home, &key, pid);
                elog(st, &format!("php situs '{}' sudah jalan sebagai proses yatim pid {} di port {}; diambil alih, tidak distart ulang", site.name, pid, site.port));
                return Ok(());
            }
            None => return Err(format!("Port {} situs '{}' sudah dipakai proses lain (bukan PHP panel); PHP tidak distart berulang", site.port, site.name)),
        }
    }
    if !which("php") { return Err("PHP belum terpasang. Pasang dulu dari menu Pasang Aplikasi.".into()); }
    // v1.0.85 prioritas CPU: PHP/WordPress nice +10 supaya
    // panel+live selalu menang di kuota 1,25 core.
    let cmd = format!("nice -n 15 php -S 127.0.0.1:{} -t {}", site.port, shell_quote(&site.folder));
    start_proc(st, &key, &cmd, &site.folder)?;
    // tunggu siap
    for _ in 0..30 {
        if TcpStream::connect(("127.0.0.1", site.port)).is_ok() { return Ok(()); }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("PHP server tidak kunjung siap, cek log situs".into())
}
fn shell_quote(s: &str) -> String { format!("'{}'", s.replace('\'', "'\\''")) }
fn serve_site(st: &Arc<State>, stream: &mut TcpStream, req: &Req, site: &Site, rel: &str, prefix: &str) {
    if path_sensitif(rel) { generic_404(stream); return; }
    // Routing admin WordPress: tautan admin kadang tiba di root
    // (/update-core.php) padahal file aslinya di wp-admin/. Bila file
    // .php tidak ada di root situs tapi ada di wp-admin/, alihkan ke
    // jalur benar (query dipertahankan) alih-alih 404.
    if site.kind == "php" {
        let name = rel.trim_start_matches('/');
        if !name.contains('/') && name.ends_with(".php")
            && name.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c))
            && !Path::new(&site.folder).join(name).exists()
            && Path::new(&site.folder).join("wp-admin").join(name).exists() {
            let qs = if req.qs.is_empty() { String::new() } else { format!("?{}", req.qs) };
            respond(stream, 302, "text/plain", b"",
                &format!("Location: {}/wp-admin/{}{}\r\n", prefix, name, qs));
            return;
        }
    }
    match site.kind.as_str() {
        "php" => match ensure_wp_db(st, site).and_then(|_| ensure_php(st, site)) {
            Ok(()) => proxy(stream, req, site.port, if rel.is_empty() { "/" } else { rel }, prefix),
            Err(e) => respond(stream, 502, "text/html; charset=utf-8", format!("<h1>PHP belum siap</h1><p>{}</p>", e).as_bytes(), ""),
        },
        "proxy" => proxy(stream, req, site.port, if rel.is_empty() { "/" } else { rel }, prefix),
        _ => serve_static(stream, &site.folder, rel),
    }
}




// ---------- Warung Bakso Live (YouTube Shorts interaktif) ----------
// main.py prototipe tertanam di binary; stream key hanya di bakso.conf
// (mode 600, rahasia) dan diteruskan sebagai env saat proses start —
// tidak masuk apps.tsv, UI, atau log.
const BAKSO_MAIN_PY: &str = include_str!("warung_bakso.py");
const LIVE_SCENES_PY: &str = include_str!("live_scenes.py");
const HUJAN_SAPA_PY: &str = include_str!("hujan_sapa.py");
const LIVE_SCENE_IDS: &[&str] = &["toko", "akuarium", "klinik", "gerbang", "avatar", "kutipan"];
const LIVE_SCENE_APP: &str = "live-scenes";
// v1.0.86: satu-satunya backsound Warung Bakso adalah lagu buatan
// Kas (Bakso Tycoon), termasuk saat event Natal/Tahun Baru. Tidak
// ada melodi sintesis event atau lagu event lain.
const BAKSO_SONG: &[u8] = include_bytes!("backsound-kas.ogg");
const BAKSO_APP: &str = "warung-bakso";
// v1.0.148: URL donasi publik Kas. Hanya dipakai bila
// saweria_qr lama kosong; username custom pemilik tidak ditimpa.
const SAWERIA_QR_DEFAULT: &str = "hozinking";
// Live KEDUA Hujan ASMR (v1.0.102): loop video vertikal pra-render
// tertanam di binary, dikirim ffmpeg -c copy (tanpa encode ulang,
// nyaris nol CPU) ke stream key kedua, BERSAMAAN dengan live utama.
// Penanda prosesnya nama berkas hujan-loop.mp4 di cmdline ffmpeg;
// semua pembersih ffmpeg ekstra wajib mengecualikannya.
const RAIN_APP: &str = "hujan-asmr";
const RAIN_SAPA_APP: &str = "hujan-sapa";
const RAIN_LOOP: &[u8] = include_bytes!("hujan-loop.mp4");
/// v1.0.163 segmen idle anti-black-screen TERTANAM di binary
/// panel (720x1280/20fps, 2 detik, H.264 ~405kbps, ~101KB):
/// keepalive tidak lagi menunggu manifest/segmen eksternal
/// hasil Actions yang belum terpasang (sebab Kas restart tetap
/// black screen di v161/v162). Ditulis sekali ke tmpfs RAM.
const KEEPALIVE_IDLE_TS: &[u8] = include_bytes!("keepalive-idle.ts");
const BAKSO_MENU: &[(&str, &str, i64)] = &[("bakso-biasa", "Bakso Biasa", 10000), ("bakso-urat", "Bakso Urat", 15000), ("bakso-halus", "Bakso Halus", 12000), ("bakso-telur", "Bakso Telur", 14000), ("bakso-beranak", "Bakso Beranak", 50000), ("bakso-pedas", "Bakso Pedas", 15000), ("bakso-mercon", "Bakso Mercon", 18000), ("bakso-jumbo", "Bakso Jumbo", 45000), ("bakso-keju", "Bakso Keju", 17000), ("bakso-campur", "Bakso Campur", 18000), ("bakso-tetelan", "Bakso Tetelan", 18000), ("bakso-iga", "Bakso Iga", 25000), ("bakso-bakar", "Bakso Bakar", 10000), ("bakso-tusuk", "Bakso Tusuk", 8000), ("bakso-goreng", "Bakso Goreng", 10000), ("tahu-bakso", "Tahu Bakso", 10000), ("siomay-bakso", "Siomay Bakso", 12000), ("bakso-aci", "Bakso Aci", 10000), ("mie-ayam", "Mie Ayam", 12000), ("mie-ayam-bakso", "Mie Ayam Bakso", 17000), ("mie-bakso", "Mie Bakso", 15000), ("mie", "Mie", 8000), ("pangsit-bakso", "Pangsit Bakso", 14000), ("pangsit-kuah", "Pangsit Kuah", 12000), ("es-teh", "Es Teh", 5000), ("es-teh-jumbo", "Es Teh Jumbo", 15000), ("es-teh-manis", "Es Teh Manis", 5000), ("kopi", "Kopi", 5000), ("kopi-susu", "Kopi Susu", 7000), ("es-kopi", "Es Kopi", 7000), ("es-kopi-susu", "Es Kopi Susu", 8000), ("susu-hangat", "Susu Hangat", 7000), ("es-susu", "Es Susu", 7000), ("es-kelapa-muda", "Es Kelapa Muda", 10000), ("es-buah", "Es Buah", 10000), ("soda-gembira", "Soda Gembira", 10000), ("es-jeruk", "Es Jeruk", 10000), ("es-campur", "Es Campur", 8000), ("teh-hangat", "Teh Hangat", 4000), ("jeruk-hangat", "Jeruk Hangat", 5000), ("air-mineral", "Air Mineral", 4000), ("air-putih", "Air Putih", 3000), ("kerupuk", "Kerupuk", 3000), ("bakso-natal", "Bakso Natal", 18000), ("bakso-tahun-baru", "Bakso Tahun Baru", 20000), ("kolak-takjil", "Kolak Takjil", 8000), ("bakso-ketupat", "Bakso Ketupat", 20000), ("bakso-merah-putih", "Bakso Merah Putih", 17000), ("bakso-labu", "Bakso Labu", 16000), ("bakso-hoki", "Bakso Hoki", 19000), ("bakso-bola", "Bakso Bola", 500000), ("bakso-sapi", "Bakso Sapi", 25000), ("mie-ayam-bakso-pangsit", "Mie Ayam Bakso Pangsit", 25000), ("mie-ayam-bakso-urat", "Mie Ayam Bakso Urat", 26000), ("es-boba", "Es Boba", 10000), ("jus-buah-naga", "Jus Buah Naga", 10000), ("jus-mangga", "Jus Mangga", 10000), ("ayam-bakar", "Ayam Bakar", 18000), ("sop-buah", "Sop Buah", 12000), ("es-krim", "Es Krim", 10000)];
fn bakso_menu_min_price(slug: &str) -> i64 {
    // v1.0.146 batas minimum resmi Kas.
    match slug {
        "es-teh-jumbo" => 15000,
        "bakso-jumbo" => 45000,
        "bakso-bola" => 500000,
        "mie-ayam-bakso-pangsit" => 25000,
        "mie-ayam-bakso-urat" => 26000,
        _ => 500,
    }
}
fn bakso_menu_max_price(slug: &str) -> i64 {
    if slug == "bakso-bola" { 2000000 } else { 100000 }
}
fn bakso_menu_price_clamp(slug: &str, v: i64) -> i64 {
    // Harga lama di bawah batas minimum bermigrasi naik;
    // panel/game tidak boleh menurunkannya di bawah batas itu.
    ((v + 250) / 500 * 500)
        .clamp(bakso_menu_min_price(slug), bakso_menu_max_price(slug))
}
fn bakso_menu_prices(b: &Bakso) -> std::collections::BTreeMap<String, i64> {
    BAKSO_MENU.iter().map(|(slug, _label, def)| {
        let mut v = b.menu_prices.get(*slug).copied()
            .unwrap_or(if *slug == "bakso-biasa" { b.price } else { *def });
        // v1.0.146: Es Jeruk menu lama (bukan dobel), harga
        // resmi baru Rp10rb; save lama tepat default lama
        // Rp6rb bermigrasi naik. Es Teh lama tidak disentuh.
        if *slug == "es-jeruk" && v == 6000 { v = 10000; }
        (slug.to_string(), bakso_menu_price_clamp(slug, v))
    }).collect()
}
fn bakso_menu_prices_text(b: &Bakso) -> String {
    bakso_menu_prices(b).iter().map(|(k, v)| format!("{}:{}", k, v)).collect::<Vec<_>>().join(",")
}
fn bakso_menu_prices_json(b: &Bakso) -> String {
    let prices = bakso_menu_prices(b);
    let items: Vec<String> = BAKSO_MENU.iter().map(|(slug, label, def)| format!(
        "{{\"slug\":\"{}\",\"label\":\"{}\",\"price\":{},\"default\":{}}}",
        slug, jesc(label), prices[*slug], def)).collect();
    format!("[{}]", items.join(","))
}
fn bakso_bot_text(v: &str, fallback: &str) -> String {
    // Teks bot satu baris aman untuk bakso.conf/env/banner.
    let t: String = v.chars().filter(|c| *c != '\n' && *c != '\r' && *c != '\t')
        .collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    let t: String = t.chars().take(220).collect();
    if t.is_empty() { fallback.to_string() } else { t }
}
fn bakso_bot_custom(v: &str) -> String {
    // Perintah custom "!kata=jawaban" per baris; di conf/env disimpan
    // dengan pemisah literal \n supaya tetap satu baris.
    let mut out: Vec<String> = Vec::new();
    for line in v.replace("\\n", "\n").lines() {
        if let Some((cmd, ans)) = line.split_once('=') {
            let cmd: String = cmd.trim().trim_start_matches('!').to_ascii_lowercase()
                .chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            let ans = bakso_bot_text(ans, "");
            if !cmd.is_empty() && !ans.is_empty() && out.len() < 30 {
                out.push(format!("!{}={}", cmd, ans.chars().take(180).collect::<String>()));
            }
        }
    }
    out.join("\\n")
}
fn bakso_bot_json(b: &Bakso) -> String {
    format!("{{\"enabled\":{},\"welcome\":{},\"commands\":{},\"spam\":{},\"timer_mins\":{},\"welcome_text\":\"{}\",\"timer_text\":\"{}\",\"custom\":\"{}\"}}",
        b.bot_enabled, b.bot_welcome, b.bot_commands, b.bot_spam, b.bot_timer_mins,
        jesc(&b.bot_welcome_text), jesc(&b.bot_timer_text),
        jesc(&b.bot_custom.replace("\\n", "\n")))
}
fn bakso_conf_path(st: &Arc<State>) -> PathBuf { st.home.join("bakso.conf") }
fn bakso_dir(st: &Arc<State>) -> PathBuf { st.home.join("apps").join(BAKSO_APP) }
fn bakso_load(st: &Arc<State>) {
    let t = fs::read_to_string(bakso_conf_path(st)).unwrap_or_default();
    bakso_load_text(st, &t, true);
}
/// Muat bakso.conf dari teks. decrypt=true: nilai enc:v1: dibuka
/// dengan kunci perangkat; plaintext lama ditandai untuk migrasi
/// (ditulis ulang terenkripsi). decrypt=false: teks hasil restore
/// yang rahasianya sudah dibuka dengan password admin di memori.
fn bakso_load_text(st: &Arc<State>, t: &str, decrypt: bool) {
    let mut plaintext_lama = false;
    let mut dekripsi_gagal = 0usize;
    let mut buka = |field: &str, v: &str| -> String {
        if !decrypt || v.is_empty() { return v.to_string(); }
        match secret_decrypt(st, field, v) {
            Ok((plain, terenkripsi)) => { if !terenkripsi { plaintext_lama = true; } plain }
            Err(_) => { dekripsi_gagal += 1; String::new() }
        }
    };
    let mut b = Bakso::default();
    // Bot Chat v1.0.88: DEFAULT MATI. Sub-fitur boleh siap (true),
    // tetapi bot_enabled hanya true bila bakso.conf eksplisit 1
    // sesudah Kas mencentang sakelar panel. Update tidak menghidupkan.
    b.bot_enabled = false;
    // v1.0.176 portrait full 720x1280 dikunci total di kode
    // game/scene; konfigurasi lama diabaikan dan tidak ditulis lagi.
    b.bot_welcome = true; b.bot_commands = true; b.bot_spam = true;
    b.bot_welcome_text = "Selamat datang {nama}! Ketik nama menu untuk pesan, !help untuk perintah.".into();
    b.bot_timer_text = "Ketik nama menu untuk pesan \u{2022} !menu daftar menu \u{2022} LIKE & subscribe ya!".into();
    b.saweria_qr = SAWERIA_QR_DEFAULT.into();
    for line in t.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k { "key" => b.key = buka("key", v), "video_id" => b.video_id = v.into(), "handle" => b.handle = v.into(),
                      "installed" => b.installed = v == "1",
                      "saweria_token" => b.saweria_token = buka("saweria_token", v), "saweria_qr" => b.saweria_qr = bakso_saweria_qr(v),
                      "tiktok_server" => b.tiktok_server = v.into(), "tiktok_key" => b.tiktok_key = buka("tiktok_key", v),
                      "active_live" => b.active_live = v.into(),
                      "scene_until" => b.scene_until = v.parse().unwrap_or(0),
                      "dest" => { let f: Vec<&str> = v.split('\t').collect();
                          if f.len() == 5 { b.destinations.push(LiveDest {
                              id: f[0].into(), name: f[1].into(), server: f[2].into(),
                              key: buka(&format!("dest:{}", f[0]), f[3]), enabled: f[4] == "1" }); } },
                      "tiktok_user" => b.tiktok_user = v.trim_start_matches('@').into(),
                      "tts_voice" => b.tts_voice = bakso_tts_voice(v),
                      "bot_enabled" => b.bot_enabled = v == "1",
                      "bot_welcome" => b.bot_welcome = v == "1",
                      "bot_commands" => b.bot_commands = v == "1",
                      "bot_spam" => b.bot_spam = v == "1",
                      "bot_timer_mins" => b.bot_timer_mins = v.parse::<u64>().unwrap_or(0).min(120),
                      "bot_welcome_text" => b.bot_welcome_text = bakso_bot_text(v, &b.bot_welcome_text.clone()),
                      "bot_timer_text" => b.bot_timer_text = bakso_bot_text(v, &b.bot_timer_text.clone()),
                      "bot_custom" => b.bot_custom = bakso_bot_custom(v),
                      "rain_enabled" => b.rain_enabled = v == "1",
                      "rain_server" => b.rain_server = v.into(),
                      "rain_key" => b.rain_key = buka("rain_key", v),
                      "rain_started" => b.rain_started = v.parse().unwrap_or(0),
                      "rain_audio_chain_applied" => b.rain_audio_chain_applied = v.parse().unwrap_or(0),
                      "rain_name" => b.rain_name = v.into(),
                      "rain_source_name" => b.rain_source_name = v.into(),
                      "rain_source_info" => b.rain_source_info = v.into(),
                      "rain_source" => { let f: Vec<&str> = v.split('\t').collect();
                          if f.len() == 4 { if let Ok(id) = f[0].parse::<u64>() {
                              b.rain_sources.push(RainSource { id, enabled: f[1] == "1",
                                  name: f[2].into(), info: f[3].into() }); } } },
                      "telegram_source" => b.telegram_source = v.into(),
                      "egress_budget_kbps" => b.egress_budget_kbps = v.parse().unwrap_or(0),
                      "egress_cadangan_kbps" => b.egress_cadangan_kbps = v.parse().unwrap_or(0),
                      "price" => b.price = v.parse().unwrap_or(10000),
                      "menu_prices" => { for part in v.split(',') { if let Some((slug, price)) = part.split_once(':') {
                          if BAKSO_MENU.iter().any(|(s, _, _)| *s == slug) {
                              if let Ok(price) = price.parse::<i64>() { b.menu_prices.insert(slug.into(), bakso_menu_price_clamp(slug, price)); }
                          } } } },
                      _ => {} }
        }
    }
    if b.saweria_qr.is_empty() { b.saweria_qr = SAWERIA_QR_DEFAULT.into(); }
    if b.tts_voice.is_empty() { b.tts_voice = "ardi".into(); }
    if b.rain_server.is_empty() { b.rain_server = "rtmp://a.rtmp.youtube.com/live2".into(); }
    if b.telegram_source != "hujan" { b.telegram_source = "utama".into(); }
    if b.price <= 0 { b.price = 10000; }
    b.price = bakso_clamp_price(b.price);
    b.menu_prices = bakso_menu_prices(&b);
    b.price = b.menu_prices["bakso-biasa"];
    b.video_id = bakso_parse_video_id(&b.video_id); // ID lama invalid dibuang
    if b.installed && !bakso_dir(st).join("main.py").exists() { b.installed = false; }
    bakso_migrate_destinations(&mut b);
    if b.active_live != "bakso" && !LIVE_SCENE_IDS.contains(&b.active_live.as_str()) {
        b.active_live = "bakso".into();
    }
    *st.bakso.lock().unwrap() = b;
    if dekripsi_gagal > 0 {
        elog(st, &format!("PERINGATAN {} stream key/token tidak bisa didekripsi (kunci perangkat berubah/hilang); isi ulang di menu Stream Key atau restore backup dengan password admin", dekripsi_gagal));
    } else if plaintext_lama {
        bakso_save(st);
        elog(st, "stream key/token lama dimigrasi ke enkripsi at-rest (XChaCha20-Poly1305, kunci perangkat)");
    }
}
fn bakso_dest_clean(v: &str) -> String {
    v.chars().filter(|c| *c != '\t' && *c != '\n' && *c != '\r').collect::<String>().trim().to_string()
}
fn bakso_migrate_destinations(b: &mut Bakso) {
    // Pengaturan lama YouTube/TikTok menjadi tujuan live; tidak ada
    // yang hilang. Tujuan yang sudah ada tidak diduplikasi.
    if !b.key.is_empty() && !b.destinations.iter().any(|d| d.id == "youtube"
        || (d.server.trim_end_matches('/') == "rtmp://a.rtmp.youtube.com/live2" && d.key == b.key)) {
        b.destinations.insert(0, LiveDest { id: "youtube".into(), name: "YouTube".into(),
            server: "rtmp://a.rtmp.youtube.com/live2".into(), key: b.key.clone(), enabled: true });
    }
    if bakso_tiktok_ready(b) && !b.destinations.iter().any(|d| d.id == "tiktok"
        || (d.server.trim_end_matches('/') == b.tiktok_server.trim_end_matches('/') && d.key == b.tiktok_key)) {
        b.destinations.push(LiveDest { id: "tiktok".into(), name: "TikTok".into(),
            server: b.tiktok_server.clone(), key: b.tiktok_key.clone(), enabled: true });
    }
    bakso_sync_legacy(b);
}
fn bakso_sync_legacy(b: &mut Bakso) {
    // Kolom lama tetap sinkron supaya turun versi tidak kehilangan key.
    if let Some(d) = b.destinations.iter().find(|d| d.id == "youtube") { b.key = d.key.clone(); }
    if let Some(d) = b.destinations.iter().find(|d| d.id == "tiktok") {
        b.tiktok_server = d.server.clone(); b.tiktok_key = d.key.clone();
    }
}
fn bakso_upsert_dest(b: &mut Bakso, id: &str, name: &str, server: &str, key: &str) {
    match b.destinations.iter_mut().find(|d| d.id == id) {
        Some(d) => { d.name = name.into();
                     if !server.is_empty() { d.server = server.into(); }
                     if !key.is_empty() { d.key = key.into(); }
                     d.enabled = true; }
        None => b.destinations.push(LiveDest { id: id.into(), name: name.into(),
            server: server.into(), key: key.into(), enabled: true }),
    }
    bakso_sync_legacy(b);
}
fn bakso_active_destinations(b: &Bakso) -> Vec<LiveDest> {
    // Dedupe server+key: dua koneksi RTMP dengan stream key sama
    // saling menendang di ingest (layar hitam/flapping) walau render
    // dan HLS lokal normal (bukti Kas 26 Des 2026 v1.0.80).
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut out = Vec::new();
    for d in b.destinations.iter().filter(|d| d.enabled && !d.key.is_empty()
        && bakso_tiktok_server_ok(&d.server)
        // Sumber Telegram = Hujan ASMR: tujuan Telegram dikirim dari
        // ffmpeg hujan, BUKAN tee live utama (satu key satu koneksi).
        && !(d.id == "telegram" && bakso_telegram_source(b) == "hujan")) {
        // a.rtmp.youtube.com vs b.rtmp.youtube.com vs rtmps:443
        // dengan key sama adalah ingest yang sama.
        let srv = d.server.trim().trim_end_matches('/');
        let host = srv.split("://").nth(1).unwrap_or(srv)
            .split('/').next().unwrap_or("").split(':').next().unwrap_or("")
            .to_ascii_lowercase();
        let canon = if host.ends_with(".rtmp.youtube.com") {
            "youtube".to_string()
        } else { srv.to_string() };
        let sig = (canon, d.key.clone());
        if seen.contains(&sig) { continue; }
        seen.push(sig);
        out.push(d.clone());
    }
    out
}
/// v1.0.149 egress adaptif prioritas Bakso. Audit v1.0.148:
/// Bakso 700k pada kasus YT+Telegram+Hujan bukan karena Bakso
/// harus sekecil itu, melainkan Hujan masih -c:v copy sumber
/// 1300k+AAC128k per keluaran dan Bakso yang dikorbankan.
/// Sekarang Hujan mengalah lebih dulu (encode ulang ringan
/// 540x960/20fps ultrafast nice+10 saat berebut uplink; audio
/// stereo tetap AAC128k), Telegram tetap dihitung sebagai
/// keluaran tee penuh, dan sisa anggaran diberikan ke Bakso.
/// Anggaran awal 3100kbps dari uplink teramati ~3,3Mbps; ini
/// BUKAN upgrade batas provider Altare dan kode tidak bisa
/// mengubah batas provider. Anggaran hanya bergerak
/// 2600..3400kbps dari bukti kesehatan game (speed/write/
/// frame unik/reconnect) dan berlaku pada start/restart
/// berikutnya; adaptif di game menurunkan sesi lebih cepat
/// bila write/frame memburuk. Probe uplink aktif tidak
/// dijalankan karena probe yang cukup besar untuk membuktikan
/// ruang justru merebut uplink live; yang dipakai adalah
/// counter keluar /proc/net/dev yang sudah ada.
const EGRESS_BUDGET_AWAL_KBPS: u32 = 3100;
const EGRESS_BUDGET_MIN_KBPS: u32 = 2600;
const EGRESS_BUDGET_MAX_KBPS: u32 = 3400;
const EGRESS_AUDIO_KBPS: u32 = 64; // v192 Hujan mengalah: audio 64k saat berebut, Bakso prioritas
const EGRESS_BAKSO_AUDIO_KBPS: u32 = 96; // v1.0.156 audio Bakso 96k
/// v1.0.156: cadangan dapat dikonfigurasi (egress_cadangan_kbps
/// di bakso.conf), bawaan aman 350k untuk konfigurasi lama.
/// Total terencana TIDAK pernah melewati anggaran: semua
/// pembulatan ke bawah dan verifikasi akhir di egress_plan.
/// Render Bakso 720x1280@20fps (bukan @30).
const EGRESS_CADANGAN_KBPS: u32 = 150; // v192 cadangan 350k membuat Bakso burik 800k
fn egress_cadangan_clamp(v: u32) -> u32 {
    if v == 0 { EGRESS_CADANGAN_KBPS } else { v.min(150) } // v192 config lama 350 dipangkas
}
fn egress_budget_clamp(v: u32) -> u32 {
    if v == 0 { EGRESS_BUDGET_AWAL_KBPS }
    else { (v / 100 * 100).clamp(EGRESS_BUDGET_MIN_KBPS, EGRESS_BUDGET_MAX_KBPS) }
}
#[derive(Clone, Debug, PartialEq)]
struct EgressPlan {
    budget_kbps: u32, bakso_video_kbps: u32, bakso_tujuan: usize,
    hujan_video_kbps: u32, hujan_tujuan: usize, terencana_kbps: u32,
    cadangan_kbps: u32,
    alasan: String,
}
#[allow(dead_code)]
fn egress_plan(budget: u32, bakso_tujuan: usize, hujan_tujuan: usize) -> EgressPlan {
    egress_plan_cadangan(budget, bakso_tujuan, hujan_tujuan, EGRESS_CADANGAN_KBPS)
}
fn egress_plan_cadangan(budget: u32, bakso_tujuan: usize, hujan_tujuan: usize, cadangan: u32) -> EgressPlan {
    let budget = egress_budget_clamp(budget);
    let cadangan = egress_cadangan_clamp(cadangan).min(budget);
    // Hujan berebut selalu 250k video (audio tetap 128k);
    // tanpa Bakso boleh 1300k, tetap dibatasi anggaran.
    let hujan_desired = if hujan_tujuan == 0 { 0 }
        else if bakso_tujuan == 0 { 1300 } else { 150 }; // v192 Hujan 150k, sisa ke Bakso
    let hujan_video = if hujan_tujuan == 0 { 0 } else {
        let maks = (budget.saturating_sub(cadangan) / hujan_tujuan as u32)
            .saturating_sub(EGRESS_AUDIO_KBPS);
        hujan_desired.min(maks / 50 * 50)
    };
    let hujan_total = hujan_tujuan as u32 * (hujan_video + EGRESS_AUDIO_KBPS);
    let bakso_video = if bakso_tujuan == 0 { 0 } else {
        let sisa = budget.saturating_sub(hujan_total)
            .saturating_sub(cadangan)
            .saturating_sub(bakso_tujuan as u32 * EGRESS_BAKSO_AUDIO_KBPS);
        let mut v = (sisa / bakso_tujuan as u32) / 100 * 100; // bulat ke bawah
        if bakso_tujuan == 1 && hujan_tujuan > 0 { v = v.min(1500); }
        v.min(2500)
    };
    let terencana = bakso_tujuan as u32 * (bakso_video + EGRESS_BAKSO_AUDIO_KBPS)
        + hujan_total + cadangan;
    debug_assert!(terencana <= budget, "egress terencana {} > anggaran {}", terencana, budget);
    let mut alasan = format!("alokasi egress: Bakso {}k video + {}k audio x{} tujuan, Hujan {}k video + {}k audio x{} keluaran, cadangan {}k, total terencana {}k dari anggaran {}k (render 720x1280@20fps; uplink provider tidak diubah kode)",
        bakso_video, EGRESS_BAKSO_AUDIO_KBPS, bakso_tujuan,
        hujan_video, EGRESS_AUDIO_KBPS, hujan_tujuan,
        cadangan, terencana, budget);
    if bakso_tujuan > 0 && bakso_video < 600 {
        alasan.push_str(&format!("; PERINGATAN Bakso {}k/tujuan <600k: tujuan terlalu banyak untuk anggaran {}k, kurangi tujuan atau naikkan anggaran bila uplink terbukti sanggup", bakso_video, budget));
    }
    EgressPlan { budget_kbps: budget, bakso_video_kbps: bakso_video,
        bakso_tujuan, hujan_video_kbps: hujan_video, hujan_tujuan,
        terencana_kbps: terencana, cadangan_kbps: cadangan, alasan }
}
fn hujan_keluaran_count(rain_enabled: bool, ada_key_kedua: bool, telegram_ke_hujan: bool) -> usize {
    if !rain_enabled { return 0; }
    ada_key_kedua as usize + telegram_ke_hujan as usize
}
/// Kaki tujuan terbukti mati lama (>10 menit, dicatat watchdog):
/// planner berhenti menghitungnya dan start berikutnya tidak
/// mengirim ke sana sampai kaki itu terbukti hidup lagi atau
/// Kas mengubah tujuan. Satu kaki sehat selalu dipertahankan.
fn dead_dest_ids() -> &'static Mutex<Vec<(String, u64)>> {
    static DEAD: std::sync::OnceLock<Mutex<Vec<(String, u64)>>> = std::sync::OnceLock::new();
    DEAD.get_or_init(|| Mutex::new(Vec::new()))
}
fn dest_mati_lama(id: &str) -> bool {
    dead_dest_ids().lock().unwrap().iter()
        .any(|(d, sejak)| d == id && now().saturating_sub(*sejak) >= 600)
}
fn bakso_destinations_hidup(b: &Bakso) -> Vec<LiveDest> {
    let semua = bakso_active_destinations(b);
    let hidup: Vec<LiveDest> = semua.iter()
        .filter(|d| !dest_mati_lama(&d.id)).cloned().collect();
    if hidup.is_empty() { semua } else { hidup }
}
fn egress_plan_bakso(b: &Bakso) -> EgressPlan {
    egress_plan_cadangan(b.egress_budget_kbps, bakso_destinations_hidup(b).len(),
        hujan_keluaran_count(b.rain_enabled, !b.rain_key.is_empty(), bakso_telegram_ke_hujan(b)), b.egress_cadangan_kbps)
}
fn bakso_bitrate_awal(b: &Bakso) -> u32 { egress_plan_bakso(b).bakso_video_kbps.max(100) }
/// Keputusan anggaran dari bukti kesehatan. Buruk = speed
/// <0,85x, write_max >250ms, frame unik <12/dtk, atau kaki
/// RTMP gagal >=3/menit: turun 200k cepat (lantai 2600k).
/// Sehat penuh berkelanjutan >=600 detik dan terukur masih
/// di bawah rencana: naik 100k (langit 3400k). Selain itu
/// tahan; menaikkan total tanpa bukti hanya mengundang
/// buffering, dan restart encode sendiri membuat celah.
fn egress_budget_berikutnya(budget: u32, speed: f64, write_max_ms: f64,
                            unik_per_detik: f64, slave_fails_60: u32,
                            sehat_detik: u64, terukur_kbps: f64,
                            terencana_kbps: u32) -> u32 {
    let budget = egress_budget_clamp(budget);
    // v1.0.151: unik rendah sendiri tidak menurunkan anggaran;
    // harus dikuatkan speed/write buruk (regresi unik 5,7/dtk
    // palsu saat statistik sehat 19-20/dtk, speed 1,00x).
    let _unik_buruk = unik_per_detik < 12.0 && speed < 0.75;
    if speed < 0.75 || slave_fails_60 >= 3 { // v192 write pipe=CPU, bukan uplink
        return budget.saturating_sub(200).max(EGRESS_BUDGET_MIN_KBPS);
    }
    if sehat_detik >= 180 && speed >= 0.98 && write_max_ms <= 250.0
        && unik_per_detik >= 17.0 && slave_fails_60 == 0
        && terukur_kbps > 0.0 && terukur_kbps < terencana_kbps as f64 * 0.98 {
        return (budget + 200).min(EGRESS_BUDGET_MAX_KBPS);
    }
    budget
}
fn egress_json(st: &Arc<State>, b: &Bakso) -> String {
    let plan = egress_plan_bakso(b);
    let (_rx, tx_kib_s, ..) = net_sample(st);
    let terukur = tx_kib_s * 8.192; // KiB/s -> kbps
    format!("{{\"budget_kbps\":{},\"terencana_kbps\":{},\"terukur_kbps\":{:.0},\"bakso_video_kbps\":{},\"bakso_audio_kbps\":{},\"bakso_tujuan\":{},\"hujan_video_kbps\":{},\"hujan_audio_kbps\":{},\"hujan_tujuan\":{},\"cadangan_kbps\":{},\"alasan\":\"{}\",\"provider\":\"batas uplink provider Altare tidak bisa diubah dari kode panel; angka ini alokasi adaptif dari uplink teramati\"}}",
        plan.budget_kbps, plan.terencana_kbps, terukur,
        plan.bakso_video_kbps, EGRESS_BAKSO_AUDIO_KBPS, plan.bakso_tujuan,
        plan.hujan_video_kbps, EGRESS_AUDIO_KBPS, plan.hujan_tujuan, plan.cadangan_kbps,
        jesc(&plan.alasan))
}
fn bakso_destinations_json(b: &Bakso) -> String {
    // Publik ke panel: nama/server/status saja, key TIDAK pernah ikut.
    let items: Vec<String> = b.destinations.iter().map(|d| format!(
        "{{\"id\":\"{}\",\"name\":\"{}\",\"server\":\"{}\",\"enabled\":{},\"has_key\":{},\"masked\":\"{}\"}}",
        jesc(&d.id), jesc(&d.name), jesc(&d.server), d.enabled, !d.key.is_empty(),
        jesc(&mask_token(&d.key)))).collect();
    format!("[{}]", items.join(","))
}
// ---- Daftar stream key terpadu (v1.0.111) ----
// Satu daftar untuk semua key tersimpan: tujuan live utama
// (destinations, satu render di-tee ke yang aktif) + key Hujan
// ASMR. Status dihitung dari penugasan + proses yang benar-benar
// jalan, supaya pemilik melihat key mana dipakai live mana dan
// key yang sudah terpasang tidak bisa dipilih lagi untuk live
// lain (dua koneksi key sama saling menendang di ingest).
fn ingest_canon(server: &str) -> String {
    let srv = server.trim().trim_end_matches('/');
    let host = srv.split("://").nth(1).unwrap_or(srv)
        .split('/').next().unwrap_or("").split(':').next().unwrap_or("")
        .to_ascii_lowercase();
    if host.ends_with(".rtmp.youtube.com") { "youtube".into() } else { srv.into() }
}
fn key_fingerprint(key: &str) -> String {
    // Sidik jari pendek dari hash, BUKAN potongan key aslinya:
    // cukup untuk membedakan key di daftar tanpa membocorkan key.
    sha256(key.as_bytes()).iter().take(3).map(|x| format!("{:02x}", x)).collect()
}
fn main_live_label(b: &Bakso) -> String {
    match b.active_live.as_str() {
        "toko" => "Live utama — Toko Kelontong Live".into(),
        "akuarium" => "Live utama — Akuarium Penonton".into(),
        "klinik" => "Live utama — Klinik Curhat Live".into(),
        "gerbang" => "Live utama — Gerbang Uji Nyali".into(),
        "avatar" => "Live utama — Avatar AI Live".into(),
        "kutipan" => "Live utama — Panggung Kutipan".into(),
        _ => "Live utama — Warung Bakso".into(),
    }
}
/// Key yang sama (ingest sama) sudah tersimpan di mana?
/// exclude_dest: id tujuan yang sedang diubah sendiri.
fn stream_key_conflict(b: &Bakso, server: &str, key: &str, exclude_dest: &str) -> Option<String> {
    if key.is_empty() { return None; }
    let canon = ingest_canon(server);
    for d in &b.destinations {
        if d.id != exclude_dest && d.key == key && ingest_canon(&d.server) == canon {
            return Some(if d.enabled {
                format!("{} (tujuan \"{}\")", main_live_label(b), d.name)
            } else {
                format!("daftar key cadangan \"{}\"", d.name)
            });
        }
    }
    if b.rain_key == key && ingest_canon(&b.rain_server) == canon {
        return Some("Live kedua — Hujan ASMR".into());
    }
    None
}
fn key_platform(id: &str, name: &str, server: &str) -> String {
    // Platform asal key untuk SEMUA key, bukan hanya YouTube:
    // ditebak dari host server RTMP (bukti kuat), nama/id hanya
    // cadangan untuk server generik.
    let srv = server.trim().trim_end_matches('/');
    let host = srv.split("://").nth(1).unwrap_or(srv)
        .split('/').next().unwrap_or("").split(':').next().unwrap_or("")
        .to_ascii_lowercase();
    let nm = format!("{} {}", id, name).to_ascii_lowercase();
    let cek = |kata: &str| host.contains(kata) || nm.contains(kata);
    if host.ends_with(".rtmp.youtube.com") || cek("youtube") { "YouTube".into() }
    else if host == "rtmp.t.me" || host.ends_with(".rtmp.t.me") || cek("telegram") { "Telegram".into() }
    else if cek("tiktok") { "TikTok".into() }
    else if cek("facebook") || host.contains("fbcdn") { "Facebook".into() }
    else if cek("twitch") { "Twitch".into() }
    else if cek("instagram") { "Instagram".into() }
    else if host.is_empty() { "RTMP lain".into() }
    else { format!("RTMP lain ({})", host) }
}
fn stream_keys_json(st: &Arc<State>, b: &Bakso) -> String {
    let main_running = proc_running(st, &format!("app:{}", BAKSO_APP))
        || proc_running(st, &format!("app:{}", LIVE_SCENE_APP));
    let rain_running = proc_running(st, &format!("app:{}", RAIN_APP));
    stream_keys_json_inner(b, main_running, rain_running)
}
fn stream_keys_json_inner(b: &Bakso, main_running: bool, rain_running: bool) -> String {
    // SEMUA key tampil, termasuk tujuan yang key-nya belum diisi dan
    // Hujan ASMR yang belum punya key: statusnya "belum-ada-key",
    // supaya tidak ada sumber live yang sembunyi dari daftar.
    let mut items: Vec<String> = Vec::new();
    for d in &b.destinations {
        // Tujuan Telegram dipakai sumber terpilih (utama/hujan),
        // bukan selalu live utama.
        let tg_hujan = d.id == "telegram" && bakso_telegram_source(b) == "hujan";
        let (sumber_jalan, sumber_label) = if tg_hujan {
            (rain_running, "Live kedua — Hujan ASMR → Telegram".to_string())
        } else { (main_running, main_live_label(b)) };
        let (status, used_by) = if d.key.is_empty() {
            ("belum-ada-key", format!("{} — key belum diisi", sumber_label))
        } else if d.enabled {
            (if sumber_jalan { "dipakai" } else { "terpasang" }, sumber_label)
        } else { ("bebas", "Belum dipakai — cadangan".to_string()) };
        let bebas = status == "bebas";
        items.push(format!(
            "{{\"id\":\"{}\",\"source\":\"tujuan\",\"name\":\"{}\",\"server\":\"{}\",\"platform\":\"{}\",\"fingerprint\":\"{}\",\"masked\":\"{}\",\"has_key\":{},\"status\":\"{}\",\"used_by\":\"{}\",\"bisa_utama\":{},\"bisa_hujan\":{}}}",
            jesc(&d.id), jesc(&d.name), jesc(&d.server),
            jesc(&key_platform(&d.id, &d.name, &d.server)),
            if d.key.is_empty() { String::new() } else { key_fingerprint(&d.key) },
            jesc(&mask_token(&d.key)),
            !d.key.is_empty(), status, jesc(&used_by),
            bebas, bebas && b.rain_key.is_empty()));
    }
    {
        let name = if b.rain_name.is_empty() { "YouTube kedua".to_string() } else { b.rain_name.clone() };
        let status = if b.rain_key.is_empty() { "belum-ada-key" }
            else if rain_running { "dipakai" } else { "terpasang" };
        items.push(format!(
            "{{\"id\":\"__rain__\",\"source\":\"hujan\",\"name\":\"{}\",\"server\":\"{}\",\"platform\":\"{}\",\"fingerprint\":\"{}\",\"masked\":\"{}\",\"has_key\":{},\"status\":\"{}\",\"used_by\":\"Live kedua — Hujan ASMR\",\"bisa_utama\":false,\"bisa_hujan\":false}}",
            jesc(&name), jesc(&b.rain_server),
            jesc(&key_platform("__rain__", &name, &b.rain_server)),
            if b.rain_key.is_empty() { String::new() } else { key_fingerprint(&b.rain_key) },
            jesc(&mask_token(&b.rain_key)),
            !b.rain_key.is_empty(), status));
    }
    format!("[{}]", items.join(","))
}
fn bakso_destinations_env(b: &Bakso) -> String {
    // Hanya lewat env proses game/scene; tidak masuk log/respons API.
    let items: Vec<String> = bakso_destinations_hidup(b).iter().map(|d| format!(
        "{{\"name\":\"{}\",\"server\":\"{}\",\"key\":\"{}\"}}",
        jesc(&d.name), jesc(&d.server), jesc(&d.key))).collect();
    format!("[{}]", items.join(","))
}
fn bakso_conf_text(b: &Bakso, enc: &dyn Fn(&str, &str) -> Result<String, String>) -> Result<String, String> {
    let mut txt = format!("key={}\nvideo_id={}\nhandle={}\ninstalled={}\nsaweria_token={}\nsaweria_qr={}\nprice={}\nmenu_prices={}\ntiktok_server={}\ntiktok_key={}\ntiktok_user={}\ntts_voice={}\nactive_live={}\nscene_until={}\nbot_enabled={}\nbot_welcome={}\nbot_commands={}\nbot_spam={}\nbot_timer_mins={}\nbot_welcome_text={}\nbot_timer_text={}\nbot_custom={}\n", enc("key", &b.key)?, b.video_id, b.handle, if b.installed {1} else {0}, enc("saweria_token", &b.saweria_token)?, b.saweria_qr, bakso_menu_prices(&b)["bakso-biasa"], bakso_menu_prices_text(&b), b.tiktok_server, enc("tiktok_key", &b.tiktok_key)?, b.tiktok_user, bakso_tts_voice(&b.tts_voice), if b.active_live.is_empty() { "bakso" } else { &b.active_live }, b.scene_until,
        if b.bot_enabled {1} else {0}, if b.bot_welcome {1} else {0},
        if b.bot_commands {1} else {0}, if b.bot_spam {1} else {0},
        b.bot_timer_mins.min(120), bakso_bot_text(&b.bot_welcome_text, ""),
        bakso_bot_text(&b.bot_timer_text, ""), bakso_bot_custom(&b.bot_custom));
    txt.push_str(&format!("rain_enabled={}\nrain_server={}\nrain_key={}\nrain_started={}\nrain_audio_chain_applied={}\nrain_name={}\nrain_source_name={}\nrain_source_info={}\n",
        if b.rain_enabled {1} else {0},
        bakso_dest_clean(&b.rain_server), enc("rain_key", &bakso_dest_clean(&b.rain_key))?,
        b.rain_started, b.rain_audio_chain_applied, bakso_dest_clean(&b.rain_name),
        bakso_dest_clean(&b.rain_source_name), bakso_dest_clean(&b.rain_source_info)));
    for r in &b.rain_sources {
        txt.push_str(&format!("rain_source={}\t{}\t{}\t{}\n", r.id,
            if r.enabled { 1 } else { 0 },
            bakso_dest_clean(&r.name), bakso_dest_clean(&r.info)));
    }
    txt.push_str(&format!("telegram_source={}\negress_budget_kbps={}\negress_cadangan_kbps={}\n", bakso_telegram_source(&b), egress_budget_clamp(b.egress_budget_kbps), egress_cadangan_clamp(b.egress_cadangan_kbps)));
    for d in &b.destinations {
        txt.push_str(&format!("dest={}\t{}\t{}\t{}\t{}\n", bakso_dest_clean(&d.id),
            bakso_dest_clean(&d.name), bakso_dest_clean(&d.server),
            enc(&format!("dest:{}", d.id), &bakso_dest_clean(&d.key))?, if d.enabled { 1 } else { 0 }));
    }
    Ok(txt)
}
fn bakso_save(st: &Arc<State>) {
    let b = st.bakso.lock().unwrap().clone();
    // Enkripsi gagal = conf lama dipertahankan, TIDAK menulis plaintext.
    match bakso_conf_text(&b, &|field, plain| secret_encrypt(st, field, plain)) {
        Ok(txt) => {
            let _ = fs::write(bakso_conf_path(st), txt);
            #[cfg(unix)]
            { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(bakso_conf_path(st), fs::Permissions::from_mode(0o600)); }
        }
        Err(e) => elog(st, &format!("PERINGATAN bakso.conf tidak disimpan: {}", e)),
    }
}
fn bakso_saweria_qr(v: &str) -> String {
    // Username/link publik Saweria untuk QR donasi. Token/stream key
    // TIDAK pernah jadi isi QR (rahasia); QR hanya link donasi publik.
    let mut u = v.trim().trim_start_matches('@').to_string();
    for mark in ["saweria.co/", "www.saweria.co/"] {
        if let Some(pos) = u.find(mark) { u = u[pos + mark.len()..].to_string(); break; }
    }
    let u: String = u.chars().take_while(|c| c.is_alphanumeric() || *c == '.' || *c == '_' || *c == '-').collect();
    if u.len() >= 3 && u.len() <= 40 && !["widgets","admin","login","register","overlay","integrations"].contains(&u.as_str()) { u } else { String::new() }
}
fn bakso_saweria_qr_or_default(v: &str) -> String {
    // Kosong/invalid dari konfigurasi lama atau form panel
    // bermigrasi ke username publik Kas; nilai custom valid
    // pemilik dipertahankan persis.
    let u = bakso_saweria_qr(v);
    if u.is_empty() { SAWERIA_QR_DEFAULT.into() } else { u }
}
fn saweria_username_from_text(txt: &str) -> String {
    // v1.0.129: cari username publik kreator dari respons Saweria.
    // Hanya field eksplisit / link publik; nama donatur tidak diambil.
    let t = txt.replace("\\/", "/");
    for key in ["\"creator_username\"", "\"streamer_username\"",
                "\"owner_username\"", "\"username\""] {
        let mut rest = t.as_str();
        while let Some(pos) = rest.find(key) {
            let after = &rest[pos + key.len()..];
            if let Some(colon) = after.find(':') {
                let v = after[colon + 1..].trim_start();
                if let Some(v) = v.strip_prefix('"') {
                    if let Some(end) = v.find('"') {
                        let u = bakso_saweria_qr(&v[..end]);
                        if !u.is_empty() { return u; }
                    }
                }
            }
            rest = &rest[pos + key.len()..];
        }
    }
    let mut rest = t.as_str();
    while let Some(pos) = rest.find("saweria.co/") {
        let after = &rest[pos + "saweria.co/".len()..];
        let u = bakso_saweria_qr(after);
        if !u.is_empty() { return u; }
        rest = after;
    }
    String::new()
}
fn saweria_resolve_qr_async(st: &Arc<State>) {
    // QR Saweria belum tampil karena username/link belum terisi dan
    // pencarian lama hanya sekali saat game start. Panel sekarang
    // ikut mencari dari token tersimpan (API backend widget, header
    // stream-key lewat stdin curl supaya token tidak tampil di
    // daftar proses) lalu menyimpan username-nya; game juga mencoba
    // lagi berkala. Token tidak pernah masuk QR/log/UI.
    let (token, qr) = { let b = st.bakso.lock().unwrap();
        (b.saweria_token.clone(), b.saweria_qr.clone()) };
    if token.is_empty() || !qr.is_empty() { return; }
    let st2 = st.clone();
    std::thread::spawn(move || {
        for ep in ["milestone-progress", "vote", "leaderboard"] {
            let url = format!("https://backend.saweria.co/widgets/{}", ep);
            let mut child = match Command::new("curl")
                .args(["-fsS", "--max-time", "12", "--connect-timeout", "5",
                       "-K", "-", &url])
                .stdin(Stdio::piped()).stdout(Stdio::piped())
                .stderr(Stdio::null()).spawn() {
                Ok(c) => c, Err(_) => return,
            };
            if let Some(mut sin) = child.stdin.take() {
                let _ = write!(sin, "header = \"stream-key: {}\"\nheader = \"Accept: application/json\"\n", token);
            }
            if let Ok(out) = child.wait_with_output() {
                let txt = String::from_utf8_lossy(&out.stdout);
                let u = saweria_username_from_text(&txt);
                if !u.is_empty() {
                    { let mut b = st2.bakso.lock().unwrap();
                      if b.saweria_qr.is_empty() { b.saweria_qr = u.clone(); } }
                    bakso_save(&st2);
                    elog(&st2, &format!("QR Saweria aktif otomatis dari token tersimpan (saweria.co/{})", u));
                    return;
                }
            }
        }
        elog(&st2, "QR Saweria: username belum ketemu otomatis dari token; isi username/link Saweria di Pasang Aplikasi > Donasi Saweria supaya QR langsung tampil di live");
    });
}
fn bakso_tts_voice(v: &str) -> String {
    // Narator manusia Indonesia saja (preset edge-tts id-ID).
    match v.trim() { "gadis" | "ardi-pelan" | "gadis-pelan" => v.trim().into(),
                     _ => "ardi".into() }
}
fn bakso_clamp_price(v: i64) -> i64 { ((v + 250) / 500 * 500).clamp(500, 100000) }
// v1.0.109 (minta Kas): naikkan SEMUA harga dari panel web, persen
// dari harga sekarang atau tambah nominal rupiah. Harga menu selalu
// kelipatan Rp500, jadi persen dibulatkan KE ATAS ke kelipatan 500
// berikutnya -- pembulatan terdekat membuat naik 1% tidak mengubah
// apa pun (Rp10.000 + 1% = Rp10.100 -> kembali Rp10.000). Akibatnya
// menu murah naik efektif lebih dari persennya (Es Teh Rp5.000 +1%
// jadi Rp5.500); UI menyebut ini terus terang sebelum konfirmasi.
fn bakso_bulk_price(old: i64, percent: Option<f64>, add: Option<i64>) -> i64 {
    bakso_bulk_price_slug("", old, percent, add)
}
fn bakso_bulk_price_slug(slug: &str, old: i64, percent: Option<f64>, add: Option<i64>) -> i64 {
    if let Some(p) = percent {
        let naik = (old as f64 * (1.0 + p / 100.0) / 500.0 - 1e-9).ceil() as i64 * 500; // epsilon: kelipatan pas (15000+10%=16500) tidak melompat karena sisa float
        return naik.clamp(bakso_menu_min_price(slug), bakso_menu_max_price(slug));
    }
    bakso_menu_price_clamp(slug, old + add.unwrap_or(0))
}
fn bakso_tiktok_server_ok(v: &str) -> bool {
    // Server RTMP TikTok saja (rtmp://.../app), TANPA key/query:
    // key yang ikut di server akan tampil lagi di panel.
    (v.starts_with("rtmp://") || v.starts_with("rtmps://"))
        && v.len() > 12 && !v.contains(char::is_whitespace)
        && !v.contains('?') && !v.contains('#')
}
fn bakso_tiktok_ready(b: &Bakso) -> bool {
    bakso_tiktok_server_ok(&b.tiktok_server) && !b.tiktok_key.is_empty()
}
fn bakso_telegram_server_ok(v: &str) -> bool {
    // Server URL live Telegram dari menu "Stream with..." channel/grup,
    // bentuknya rtmps://dcN-1.rtmp.t.me/s/ . Host dibatasi ke rtmp.t.me
    // supaya stream key tidak terkirim ke server asing karena salah tempel.
    if !bakso_tiktok_server_ok(v) { return false; }
    let host = v.split("://").nth(1).unwrap_or("")
        .split('/').next().unwrap_or("").split(':').next().unwrap_or("")
        .to_ascii_lowercase();
    host == "rtmp.t.me" || host.ends_with(".rtmp.t.me")
}
fn bakso_telegram_dest(b: &Bakso) -> Option<LiveDest> {
    b.destinations.iter().find(|d| d.id == "telegram").cloned()
}
/// Sumber live yang dikirim ke Telegram, dipilih Kas di panel:
/// "utama" (live utama Warung Bakso/scene katalog aktif, bawaan lama)
/// atau "hujan" (live kedua Hujan ASMR). Nilai lain = utama.
fn bakso_telegram_source(b: &Bakso) -> &'static str {
    if b.telegram_source == "hujan" { "hujan" } else { "utama" }
}
fn bakso_telegram_source_label(b: &Bakso) -> String {
    if bakso_telegram_source(b) == "hujan" { "Live kedua \u{2014} Hujan ASMR".into() }
    else { main_live_label(b) }
}
/// Telegram benar-benar dikirim dari ffmpeg Hujan ASMR sekarang?
fn bakso_telegram_ke_hujan(b: &Bakso) -> bool {
    bakso_telegram_source(b) == "hujan"
        && bakso_telegram_dest(b).map(|d| d.enabled && !d.key.is_empty()
            && bakso_telegram_server_ok(&d.server)).unwrap_or(false)
}
/// Daftar sumber live untuk Telegram + mana yang aktif, untuk panel:
/// tiap sumber disebut labelnya, jalan/berhenti, terpilih/tidak, dan
/// aktif = terpilih + jalan + tujuan Telegram siap. Key tidak ikut.
fn telegram_sources_json(st: &Arc<State>, b: &Bakso) -> String {
    let main_running = proc_running(st, &format!("app:{}", BAKSO_APP))
        || proc_running(st, &format!("app:{}", LIVE_SCENE_APP));
    let rain_running = proc_running(st, &format!("app:{}", RAIN_APP));
    telegram_sources_json_inner(b, main_running, rain_running)
}
/// Tujuan Telegram diubah dari daftar tujuan/stream key: bila sumber
/// Telegram = Hujan ASMR dan hujan jalan, restart hujan sekali supaya
/// keluaran Telegram baru langsung berlaku (atau berhenti bila tidak
/// ada keluaran lain). Live utama tidak disentuh di sini.
fn telegram_hujan_terapkan(st: &Arc<State>) {
    let b = st.bakso.lock().unwrap().clone();
    if bakso_telegram_source(&b) != "hujan" { return; }
    if !proc_running(st, &format!("app:{}", RAIN_APP)) { return; }
    if rain_validate(&b).is_ok() {
        if let Err(e) = rain_enqueue_restart(st, "tujuan Telegram Hujan berubah", false) {
            elog(st, &format!("restart Hujan untuk Telegram belum diantre: {}", e));
        }
    } else if let Err(e) = rain_enqueue_stop(st, false, "tujuan Telegram Hujan tidak punya keluaran lain") {
        elog(st, &format!("stop Hujan untuk Telegram belum diantre: {}", e));
    }
}
fn telegram_sources_json_inner(b: &Bakso, main_running: bool, rain_running: bool) -> String {
    let siap = bakso_telegram_dest(b).map(|d| d.enabled && !d.key.is_empty()).unwrap_or(false);
    let sumber = bakso_telegram_source(b);
    let item = |id: &str, label: String, running: bool| {
        let selected = sumber == id;
        format!("{{\"id\":\"{}\",\"label\":\"{}\",\"running\":{},\"selected\":{},\"active\":{}}}",
            id, jesc(&label), running, selected, selected && running && siap)
    };
    format!("[{},{}]", item("utama", main_live_label(b), main_running),
        item("hujan", "Live kedua \u{2014} Hujan ASMR".into(), rain_running))
}
/// Tujuan Telegram berubah dari yang tersimpan? Start Telegram hanya
/// me-restart live yang jalan bila berubah (baru/dimatikan/server/key
/// beda); tidak berubah = kiriman sudah jalan, live tidak diganggu.
fn bakso_telegram_berubah(old: &Option<LiveDest>, srv: &str, k: &str) -> bool {
    match old {
        None => true,
        Some(d) => !d.enabled
            || d.server.trim_end_matches('/') != srv.trim_end_matches('/')
            || d.key != k,
    }
}
fn bakso_log(st: &Arc<State>, msg: &str) {
    let logdir = st.home.join("logs");
    let _ = fs::create_dir_all(&logdir);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(logdir.join("install-bakso.log")) {
        let _ = writeln!(f, "{}", msg);
    }
}
fn bakso_run(st: &Arc<State>, label: &str, cmd: &str) -> Result<(), String> {
    bakso_log(st, &format!("$ {}", label));
    let logpath = st.home.join("logs").join("install-bakso.log");
    let log = OpenOptions::new().append(true).open(&logpath).map_err(|e| e.to_string())?;
    let log2 = log.try_clone().map_err(|e| e.to_string())?;
    let status = Command::new("sh").arg("-c").arg(cmd)
        .env("DEBIAN_FRONTEND", "noninteractive").env("PATH", full_path())
        // Log progres real-time: Python/pip tanpa buffer dan tanpa
        // progress bar \r, supaya tiap baris (Collecting/Downloading/
        // Installing) langsung masuk log dan tampil di panel.
        .env("PYTHONUNBUFFERED", "1").env("PIP_PROGRESS_BAR", "off")
        .env("PIP_DISABLE_PIP_VERSION_CHECK", "1")
        .stdin(Stdio::null()).stdout(Stdio::from(log)).stderr(Stdio::from(log2))
        .status().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("{} gagal (cek Log Warung Bakso)", label)) }
}
fn bakso_write_main(st: &Arc<State>) -> Result<(), String> {
    let dir = bakso_dir(st);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Tulis atomik lewat berkas sementara lalu rename: main.py lama tidak
    // pernah terbaca setengah tertulis. Hanya main.py yang diganti;
    // backsound.mp3, events.txt, dan berkas lain di folder tidak disentuh.
    // v1.0.110: isi sudah sama = tidak menulis ulang. Start pemulihan
    // sesudah restart tidak membayar tulis 470KB + hash lagu sebelum
    // ffmpeg/RTMP menyambung lagi.
    if fs::read_to_string(dir.join("main.py")).map(|old| old != BAKSO_MAIN_PY).unwrap_or(true) {
        let tmp = dir.join(format!(".main.py.tmp-{}", std::process::id()));
        let r = fs::write(&tmp, BAKSO_MAIN_PY)
            .and_then(|_| fs::rename(&tmp, dir.join("main.py")));
        if r.is_err() { let _ = fs::remove_file(&tmp); }
        r.map_err(|e| format!("gagal menulis ulang main.py Warung Bakso: {}", e))?;
    }
    // Lagu Kas: tulis bila belum ada / beda isi, atomik juga.
    // backsound.mp3 pilihan Kas sendiri tidak disentuh dan tetap menang.
    for (name, bytes) in [("backsound-kas.ogg", BAKSO_SONG)] {
        let song = dir.join(name);
        let same = fs::metadata(&song).map(|m| m.len() == bytes.len() as u64).unwrap_or(false)
            && fs::read(&song).map(|old| old == bytes).unwrap_or(false);
        if !same {
            let tmp = dir.join(format!(".{}.tmp-{}", name, std::process::id()));
            let r = fs::write(&tmp, bytes).and_then(|_| fs::rename(&tmp, &song));
            if r.is_err() { let _ = fs::remove_file(&tmp); }
            r.map_err(|e| format!("gagal menulis backsound lagu Kas: {}", e))?;
        }
    }
    Ok(())
}
fn bakso_parse_video_id(v: &str) -> String {
    // Terima URL watch/youtu.be/live/shorts/embed atau ID polos.
    // Video ID YouTube tepat 11 karakter; selain itu invalid -> kosong
    // (diabaikan, deteksi otomatis handle), bukan error/traceback.
    let v = v.trim();
    let valid = |id: &str| id.len() == 11 && id.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    for mark in ["v=", "youtu.be/", "/live/", "/shorts/", "/embed/"] {
        if let Some(pos) = v.find(mark) {
            let rest = &v[pos + mark.len()..];
            let id: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
            if valid(&id) { return id; }
            return String::new();
        }
    }
    if valid(v) { v.to_string() } else { String::new() }
}
/// Versi Python terpasang, mis. "3.12". Kosong bila python3 tidak ada.
fn py_version() -> String {
    Command::new("python3").args(["-c", "import sys;print('%d.%d'%sys.version_info[:2])"])
        .output().ok().filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}
/// Folder paket Python PERSISTEN di panel-data, per versi Python.
/// v1.0.115: pip dulu memasang ke sistem sandbox; sandbox restart =
/// semua paket hilang = install ulang semuanya (lama). Paket di sini
/// selamat melewati restart sandbox/update panel, jadi yang dipasang
/// hanya yang benar-benar kurang/berubah.
fn py_pkg_dir(home: &Path) -> PathBuf {
    let v = py_version();
    if v.is_empty() { home.join("python-packages") }
    else { home.join(format!("python-packages-py{}", v)) }
}
/// Pasang PYTHONPATH panel ke folder paket persisten; semua proses
/// anak (game, scene, cek dependensi) mewarisinya.
fn py_pkg_env(home: &Path) {
    let dir = py_pkg_dir(home);
    let _ = fs::create_dir_all(&dir);
    let old = std::env::var("PYTHONPATH").unwrap_or_default();
    let dir_s = dir.to_string_lossy().into_owned();
    if !old.split(':').any(|x| x == dir_s) {
        std::env::set_var("PYTHONPATH", if old.is_empty() { dir_s } else { format!("{}:{}", dir_s, old) });
    }
}
/// Paket Python yang dibutuhkan game: (modul import, nama pip).
const BAKSO_PY_PKGS: [(&str, &str); 4] = [
    ("PIL", "Pillow"), ("pytchat", "pytchat"),
    ("edge_tts", "edge-tts"), ("qrcode", "qrcode"),
];
/// Nama pip yang BELUM bisa di-import, dicek dalam SATU proses python
/// (dulu satu spawn per modul, import pytchat/TikTokLive berat di
/// sandbox jenuh). TikTokLive hanya dicek bila TikTok memang diatur.
fn bakso_py_missing(need_tiktok: bool) -> Vec<&'static str> {
    let mut pkgs: Vec<(&str, &str)> = BAKSO_PY_PKGS.to_vec();
    if need_tiktok { pkgs.push(("TikTokLive", "TikTokLive")); }
    let list = pkgs.iter().map(|(m, n)| format!("('{}','{}')", m, n)).collect::<Vec<_>>().join(",");
    let code = format!(
        "import importlib
for m,n in [{}]:
    try: importlib.import_module(m)
    except Exception: print(n)",
        list);
    match Command::new("python3").args(["-c", &code]).output() {
        Ok(o) if o.status.success() => {
            let out = String::from_utf8_lossy(&o.stdout).into_owned();
            pkgs.iter().map(|(_, n)| *n).filter(|n| out.lines().any(|l| l.trim() == *n)).collect()
        }
        // python3 rusak/tidak ada: anggap semua kurang, jalur apt/pip
        // di bakso_install yang membereskan dan melaporkan errornya.
        _ => pkgs.iter().map(|(_, n)| *n).collect(),
    }
}
/// Perintah pip: hanya paket yang disebut, ke folder persisten,
/// cache wheel juga persisten (unduh ulang tidak perlu).
fn pip_install_cmd(home: &Path, pkgs: &[&str]) -> String {
    let target = shell_quote(&py_pkg_dir(home).to_string_lossy());
    let cache = shell_quote(&home.join("pip-cache").to_string_lossy());
    let list = pkgs.join(" ");
    format!("python3 -m pip install --break-system-packages --no-input --disable-pip-version-check --cache-dir {cache} --target {target} --ignore-installed --upgrade {list} || python3 -m pip install --no-input --disable-pip-version-check --cache-dir {cache} --target {target} --ignore-installed --upgrade {list}")
}
fn bakso_deps_ok() -> bool {
    // v1.0.110: hasil OK di-cache 10 menit. Import PIL+pytchat di
    // sandbox jenuh bisa detik-an dan dulu dibayar di jalur start
    // pemulihan (ensure + supervisor) sebelum live menyambung lagi.
    // Hasil gagal tidak di-cache: sesudah Pasang langsung terdeteksi.
    static OK_AT: Mutex<Option<Instant>> = Mutex::new(None);
    if let Some(t) = *OK_AT.lock().unwrap() {
        if t.elapsed() < Duration::from_secs(600) { return true; }
    }
    let ok = which("python3") && which("ffmpeg") && Command::new("python3")
        .args(["-c", "import PIL, pytchat"])
        .stdout(Stdio::null()).stderr(Stdio::null())
        .status().map(|s| s.success()).unwrap_or(false);
    if ok { *OK_AT.lock().unwrap() = Some(Instant::now()); }
    ok
}
fn bakso_start(st: &Arc<State>) -> Result<(), String> {
    // Satu instance saja: kunci start bersamaan, tolak bila sudah jalan,
    // bersihkan instance lama yatim (berebut port 8765/stream key) dulu.
    static START_LOCK: Mutex<()> = Mutex::new(());
    let _guard = START_LOCK.lock().unwrap();
    if proc_running(st, &format!("app:{}", BAKSO_APP)) {
        return Err("Warung Bakso sudah jalan (satu instance saja). Tekan Restart untuk memulai ulang.".into());
    }
    // v1.0.91: instance aktif yatim diadopsi, tidak ditimpa/dibersihkan.
    // Restart manual tetap bisa: jalurnya stop dulu baru start.
    let old_pids = bakso_old_pids(st);
    for pid in &old_pids {
        let cmd = proc_cmdline(*pid);
        if cmd.contains("main.py") && cmd.contains("python") && pid_alive(*pid) {
            let key = format!("app:{}", BAKSO_APP);
            st.adopted.lock().unwrap().insert(key.clone(), *pid);
            proc_pid_write(&st.home, &key, *pid);
            return Err("Warung Bakso sudah jalan (satu instance saja). Tekan Restart untuk memulai ulang.".into());
        }
    }
    // v1.0.151: penjaga start persisten antar-panel. Start main.py
    // berdekatan (23:24 dan 23:27) tidak boleh menimpa instance
    // yang baru mulai; pid penjaga hidup = adopsi, bukan start lagi.
    {
        let guard = bakso_dir(st).join(".bakso-panel-start-guard");
        if let Ok(txt) = fs::read_to_string(&guard) {
            let mut it = txt.split_whitespace();
            let gpid = it.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
            let gat = it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            if gpid > 0 && now().saturating_sub(gat) < 180 && pid_alive(gpid) {
                let cmd = proc_cmdline(gpid);
                // v1.0.154: pid penjaga adalah shell induk
                // (cmdline sh, bukan python3 main.py) sehingga
                // guard lama tidak pernah cocok dan main.py
                // mulai dua kali berdekatan 14:13. Denyut game
                // segar = instance itu hidup, adopsi shell-nya.
                let denyut_segar = bakso_status(st)
                    .map(|(umur, _, _, _)| umur <= 15.0).unwrap_or(false);
                if (cmd.contains("main.py") && cmd.contains("python"))
                    || denyut_segar {
                    let key = format!("app:{}", BAKSO_APP);
                    st.adopted.lock().unwrap().insert(key.clone(), gpid);
                    proc_pid_write(&st.home, &key, gpid);
                    return Err("Warung Bakso sudah jalan (satu instance saja). Tekan Restart untuk memulai ulang.".into());
                }
            }
        }
    }
    // v1.0.110: tidak ada proses lama/yatim = tidak ada yang
    // dibersihkan. Cleanup lama memindai /proc berulang kali di
    // jalur pemulihan dan menunda RTMP menyambung lagi.
    if !old_pids.is_empty() { bakso_cleanup_old(st); }
    let b = st.bakso.lock().unwrap().clone();
    if bakso_active_destinations(&b).is_empty() { return Err("Belum ada tujuan live aktif; isi stream key YouTube/TikTok atau tambah tujuan live di panel".into()); }
    // Satu live pada satu waktu (sandbox 1,25 core). active_live
    // diganti DULU supaya supervisor tidak menghidupkan scene lagi
    // di tengah proses stop.
    { let mut bb = st.bakso.lock().unwrap(); bb.active_live = "bakso".into(); bb.scene_until = 0; }
    bakso_save(st);
    if !live_scene_old_pids(st).is_empty() { live_scene_cleanup_old(st); }
    if !b.installed { return Err("Warung Bakso belum terpasang, tekan Pasang & Start".into()); }
    // Setiap Start (manual, restart, auto-start panel, selesai Pasang)
    // menulis ulang main.py dari salinan tertanam di binary panel ini,
    // supaya update panel benar-benar mengganti game lama tanpa Pasang ulang.
    bakso_write_main(st)?;
    let handle = if b.handle.is_empty() { "hozinwate".to_string() } else { b.handle.clone() };
    let envs = vec![("BAKSO_PRICE".to_string(), bakso_menu_prices(&b)["bakso-biasa"].to_string()),
                    ("BAKSO_MENU_PRICES".to_string(), bakso_menu_prices_text(&b)),
                    ("YT_STREAM_KEY".to_string(), b.key.clone()),
                    ("YT_VIDEO_ID".to_string(), bakso_parse_video_id(&b.video_id)),
                    ("YT_HANDLE".to_string(), handle),
                    // QR Saweria: link publik saja; token diteruskan hanya
                    // agar game bisa mencari username dari widget Saweria
                    // server-side, token tidak pernah masuk QR/log.
                    ("SAWERIA_QR_URL".to_string(), format!("https://saweria.co/{}", bakso_saweria_qr_or_default(&b.saweria_qr))),
                    ("SAWERIA_TOKEN".to_string(), b.saweria_token.clone()),
                    // TikTok: server+key RTMP (key rahasia, hanya env)
                    // + username publik untuk chat/gift.
                    ("TIKTOK_RTMP_SERVER".to_string(), b.tiktok_server.clone()),
                    ("TIKTOK_STREAM_KEY".to_string(), b.tiktok_key.clone()),
                    ("TIKTOK_USERNAME".to_string(), b.tiktok_user.clone()),
                    ("BAKSO_TTS_VOICE".to_string(), bakso_tts_voice(&b.tts_voice)),
                    // Port panel untuk sinkron harga dari perintah chat
                    // pemilik ("harga naik 1rb") ke bakso.conf.
                    ("PANEL_PORT".to_string(), st.port.to_string()),
                    // Bot Chat default MATI: env 0 kecuali Kas
                    // mencentang sakelar panel (bot_enabled tersimpan).
                    ("BAKSO_BOT_ENABLED".to_string(), if b.bot_enabled {"1".into()} else {"0".into()}),
                    ("BAKSO_BOT_WELCOME".to_string(), if b.bot_welcome {"1".into()} else {"0".into()}),
                    ("BAKSO_BOT_COMMANDS".to_string(), if b.bot_commands {"1".into()} else {"0".into()}),
                    ("BAKSO_BOT_SPAM".to_string(), if b.bot_spam {"1".into()} else {"0".into()}),
                    ("BAKSO_BOT_TIMER_MINS".to_string(), b.bot_timer_mins.min(120).to_string()),
                    ("BAKSO_BOT_WELCOME_TEXT".to_string(), bakso_bot_text(&b.bot_welcome_text, "")),
                    ("BAKSO_BOT_TIMER_TEXT".to_string(), bakso_bot_text(&b.bot_timer_text, "")),
                    ("BAKSO_BOT_CUSTOM".to_string(), bakso_bot_custom(&b.bot_custom)),
                    ("BAKSO_BITRATE_KBPS".to_string(), bakso_bitrate_awal(&b).to_string()),
                    ("BAKSO_LIVE_DESTINATIONS".to_string(), bakso_destinations_env(&b)),
                    // v1.0.161 prototipe pre-render: aktif hanya bila
                    // segmen hasil Actions/manual ada di folder Bakso;
                    // tanpa segmen env 0 = mode lama persis.
                    ("BAKSO_PRERENDER".to_string(),
                     "0".into()), // portrait full+dagu terkunci: stream-copy tidak boleh melewati dagu
                    ("BAKSO_SEGMENT_DIR".to_string(),
                     bakso_dir(st).join("segmen-bakso").to_string_lossy().into_owned())];
    let _ = fs::remove_file(bakso_dir(st).join(".bakso-exit"));
    keepalive_stop(st); // satu stream key: keepalive mati dulu
    let started = start_proc_env(st, &format!("app:{}", BAKSO_APP),
                   "python3 main.py; c=$?; echo $c > .bakso-exit; exit $c",
                   &bakso_dir(st).to_string_lossy(), &envs);
    if started.is_ok() {
        elog(st, &egress_plan_bakso(&b).alasan);
        let pid = proc_pid(st, &format!("app:{}", BAKSO_APP));
        if pid > 0 {
            let _ = fs::write(bakso_dir(st).join(".bakso-panel-start-guard"),
                              format!("{} {}\n", pid, now()));
        }
    } else {
        // Gagal start (termasuk Restart manual): poster keepalive
        // bawaan menutupi layar, bukan hitam menunggu supervisor.
        keepalive_start(st, &b);
    }
    started
}

fn ensure_dir(path: &Path) -> Result<(), String> {
    // Folder aplikasi mungkin belum ada sama sekali di sandbox baru,
    // atau tertinggal sebagai berkas/symlink rusak dari pemasangan lama.
    // Buat otomatis; penghalang bukan-folder dipindah ke samping,
    // tidak dihapus, supaya Start tidak gagal "No such file".
    for _ in 0..3 {
        match fs::create_dir_all(path) {
            Ok(()) if path.is_dir() => return Ok(()),
            _ => {
                if path.exists() && !path.is_dir() {
                    let aside = path.with_extension(format!("lama-{}", std::process::id()));
                    let _ = fs::rename(path, &aside);
                }
                if let Some(parent) = path.parent() {
                    if parent.exists() && !parent.is_dir() {
                        let aside = parent.with_extension(format!("lama-{}", std::process::id()));
                        let _ = fs::rename(parent, &aside);
                    }
                    let _ = fs::create_dir_all(parent);
                }
            }
        }
    }
    if path.is_dir() { Ok(()) } else {
        Err(format!("Folder aplikasi {} tidak bisa dibuat. Periksa ruang disk sandbox, lalu tekan Start lagi.", path.display()))
    }
}
fn write_app_file(dir: &Path, name: &str, isi: &str) -> Result<(), String> {
    // Tulis atomik dengan percobaan ulang: folder dibuat ulang tiap
    // percobaan (bisa terhapus proses lain di tengah), target yang
    // tertinggal sebagai folder dipindah ke samping.
    let target = dir.join(name);
    let mut last = String::new();
    for _ in 0..3 {
        ensure_dir(dir)?;
        if target.exists() && !target.is_file() {
            let aside = dir.join(format!("{}.lama-{}", name, std::process::id()));
            let _ = fs::rename(&target, &aside);
        }
        let tmp = dir.join(format!(".{}.tmp-{}", name, std::process::id()));
        match fs::write(&tmp, isi).and_then(|_| fs::rename(&tmp, &target)) {
            Ok(()) if target.is_file() => return Ok(()),
            Ok(()) => last = "berkas tidak muncul sesudah ditulis".into(),
            Err(e) => { last = e.to_string(); let _ = fs::remove_file(&tmp);
                        // Cadangan: tulis langsung tanpa rename.
                        if fs::write(&target, isi).is_ok() && target.is_file() {
                            return Ok(());
                        } }
        }
    }
    Err(format!("Berkas {} tidak bisa ditulis ({last}). Periksa ruang disk sandbox, lalu tekan Start lagi.", target.display()))
}
fn live_scene_dir(st: &Arc<State>) -> PathBuf { st.home.join("apps").join(LIVE_SCENE_APP) }
/// Pid proses scene katalog lama/yatim: python live_scenes.py di folder
/// scene. Update panel mengadopsi proses lama tanpa mengganti kodenya,
/// jadi scene versi lama bisa stuck di layar live melewati update
/// (bukti Kas 26 Des 2026: panel sudah v1.0.77, layar masih scene
/// v1.0.76 terpotong antrean 0). Cmdline tidak pernah dicatat ke log.
fn live_scene_old_pids(st: &Arc<State>) -> Vec<u32> {
    let dir = live_scene_dir(st).to_string_lossy().into_owned();
    let self_pid = std::process::id();
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
            if pid == self_pid { continue; }
            let cmd = fs::read(e.path().join("cmdline")).unwrap_or_default();
            if cmd.is_empty() { continue; }
            let cmd = String::from_utf8_lossy(&cmd).replace('\0', " ");
            // Cmdline scene hanya "python3 live_scenes.py" (cwd tidak
            // ikut cmdline): syarat path folder membuat proses lama
            // tidak pernah terdeteksi di sandbox (bukti Kas v1.0.78).
            let _ = &dir;
            if cmd.contains("live_scenes.py") {
                out.push(pid);
            }
            // ffmpeg scene yatim yang tetap memegang RTMP: tee flv
            // tanpa induk scene hidup. Cmdline mengandung stream key:
            // hanya dicocokkan, tidak pernah dicatat.
            if !rain_cmdline(&cmd)
                && cmdline_is_ffmpeg(&cmd) && cmd.contains("tee") && cmd.contains("flv") {
                let stat = fs::read_to_string(e.path().join("stat")).unwrap_or_default();
                let ppid: u32 = stat.rsplit(") ").next().unwrap_or("")
                    .split_whitespace().nth(1).and_then(|v| v.parse().ok()).unwrap_or(0);
                let induk_sah = if ppid > 1 {
                    let pcmd = fs::read(format!("/proc/{}/cmdline", ppid)).unwrap_or_default();
                    let pcmd = String::from_utf8_lossy(&pcmd).replace('\0', " ");
                    // Cmdline kosong padahal induk ada = bacaan gagal
                    // sesaat; anggap sah putaran ini (v1.0.110).
                    pcmd.trim().is_empty()
                        || pcmd.contains("main.py") || pcmd.contains("live_scenes.py")
                } else { false };
                if !induk_sah {
                    out.push(pid);
                }
            }
        }
    }
    out
}
/// Hentikan scene katalog lama sampai mati: tracked, adopsi update,
/// dan yatim. Dipanggil sebelum scene baru start dan saat watchdog
/// mengembalikan live ke Warung Bakso.
fn live_scene_cleanup_old(st: &Arc<State>) {
    let _ = stop_proc(st, &format!("app:{}", LIVE_SCENE_APP));
    for _ in 0..3 {
        let pids = live_scene_old_pids(st);
        if pids.is_empty() { return; }
        elog(st, &format!("membersihkan {} proses scene katalog lama (pid {:?})", pids.len(), pids));
        for pid in &pids { kill_group(*pid, "TERM"); }
        for _ in 0..16 { if live_scene_old_pids(st).is_empty() { break; } std::thread::sleep(Duration::from_millis(50)); }
        for pid in live_scene_old_pids(st) { kill_group(pid, "KILL"); }
        for _ in 0..8 { if live_scene_old_pids(st).is_empty() { break; } std::thread::sleep(Duration::from_millis(50)); }
    }
}
/// Rekonsiliasi live saat panel menyala (v1.0.110 penjaga live):
/// panel restart/update TIDAK PERNAH membunuh proses live yang
/// masih hidup. Siapa yang benar-benar hidup diadopsi dan
/// active_live mengikuti kenyataan; tidak ada yang hidup -> bakso
/// distart ensure/supervisor. Scene/bakso macet sungguhan tetap
/// ditangani watchdog masing-masing dengan ambangnya sendiri,
/// bukan dibunuh di startup. Kode baru yang butuh restart sesi
/// ditunda supervisor selama live sehat (lihat bakso_brutal_supervisor).
fn force_bakso_on_panel_start(st: &Arc<State>) {
    let lama = st.bakso.lock().unwrap().active_live.clone();
    let bakso_pid = bakso_old_pids(st).into_iter()
        .find(|pid| proc_cmdline(*pid).contains("main.py") && pid_alive(*pid));
    let bakso_hidup = proc_running(st, &format!("app:{}", BAKSO_APP)) || bakso_pid.is_some();
    let scene_pids: Vec<u32> = live_scene_old_pids(st).into_iter()
        .filter(|pid| proc_cmdline(*pid).contains("live_scenes.py") && pid_alive(*pid))
        .collect();
    let scene_hidup = proc_running(st, &format!("app:{}", LIVE_SCENE_APP)) || !scene_pids.is_empty();
    // Yang sedang aktif menurut catatan dan masih hidup: pertahankan
    // apa adanya, termasuk denyut scene yang sesaat basi (watchdog
    // scene yang menilai macet, bukan startup).
    if lama == "bakso" && bakso_hidup {
        if let Some(pid) = bakso_pid {
            let key = format!("app:{}", BAKSO_APP);
            st.adopted.lock().unwrap().insert(key.clone(), pid);
            proc_pid_write(&st.home, &key, pid);
        }
        elog(st, &format!("panel v{} menyala: Warung Bakso sudah aktif, dipertahankan (tidak ditimpa, tidak dobel, live tidak diputus)", VERSION));
        return;
    }
    if LIVE_SCENE_IDS.contains(&lama.as_str()) && scene_hidup {
        elog(st, &format!("panel v{} menyala: scene katalog '{}' masih hidup pid {:?}, dipertahankan (live tidak diputus)", VERSION, lama, scene_pids));
        return;
    }
    // Catatan dan kenyataan beda: ikuti proses yang hidup.
    if scene_hidup && !bakso_hidup {
        let status = fs::read_to_string(
            live_scene_dir(st).join("scene-status.json")).unwrap_or_default();
        let scene_id = status.split("\"scene\":\"").nth(1)
            .and_then(|t| t.split('"').next()).unwrap_or("").to_string();
        if LIVE_SCENE_IDS.contains(&scene_id.as_str()) {
            { let mut bb = st.bakso.lock().unwrap(); bb.active_live = scene_id.clone(); }
            bakso_save(st);
            elog(st, &format!("panel v{} menyala: scene katalog '{}' yang hidup diadopsi (sebelumnya '{}', live tidak diputus)", VERSION, scene_id, lama));
            return;
        }
    }
    if bakso_hidup {
        if let Some(pid) = bakso_pid {
            let key = format!("app:{}", BAKSO_APP);
            st.adopted.lock().unwrap().insert(key.clone(), pid);
            proc_pid_write(&st.home, &key, pid);
        }
        { let mut bb = st.bakso.lock().unwrap(); bb.active_live = "bakso".into(); bb.scene_until = 0; }
        bakso_save(st);
        elog(st, &format!("panel v{} menyala: Warung Bakso yang hidup diadopsi (sebelumnya '{}', live tidak diputus)", VERSION, lama));
        return;
    }
    if manual_off_contains(st, &format!("app:{}", BAKSO_APP)) {
        elog(st, &format!("panel v{} menyala: Warung Bakso dihentikan manual, dibiarkan berhenti (tekan Start untuk jalan lagi)", VERSION));
        return;
    }
    // Tidak ada live yang hidup (sandbox/panel restart): penjaga
    // menghidupkan Warung Bakso sekarang lewat ensure/supervisor,
    // tanpa cleanup startup yang menunda pemulihan.
    { let mut bb = st.bakso.lock().unwrap(); bb.active_live = "bakso".into(); bb.scene_until = 0; }
    bakso_save(st);
    elog(st, &format!("panel v{} menyala: penjaga live menghidupkan Warung Bakso sekarang (sebelumnya '{}', tidak ada proses live hidup)", VERSION, lama));
}
fn live_scene_start(st: &Arc<State>, scene: &str, demo: bool) -> Result<(), String> {
    live_scene_start_dur(st, scene, demo, None)
}
/// Pindah langsung antar aplikasi katalog: live lama (bakso/scene)
/// berhenti bersih, aplikasi baru jalan, tanpa Stop dulu. duration:
/// Some(detik>0) = habis durasi otomatis balik Warung Bakso;
/// Some(0) = sampai dihentikan; None = pertahankan batas yang ada
/// (restart supervisor/destinasi tidak menggeser hitung mundur).
fn live_scene_start_dur(st: &Arc<State>, scene: &str, demo: bool, duration: Option<u64>) -> Result<(), String> {
    if !LIVE_SCENE_IDS.contains(&scene) { return Err("Aplikasi katalog tidak dikenal".into()); }
    let b = st.bakso.lock().unwrap().clone();
    if !demo && bakso_active_destinations(&b).is_empty() {
        return Err("Belum ada tujuan live aktif; isi tujuan live (multi stream key) di menu Pasang Aplikasi dulu, atau tekan Uji demo".into());
    }
    // Satu live pada satu waktu. active_live diganti DULU supaya
    // supervisor tidak menghidupkan live lama di tengah stop.
    { let mut bb = st.bakso.lock().unwrap(); bb.active_live = scene.into();
      if let Some(d) = duration { bb.scene_until = if d > 0 { now() + d } else { 0 }; } }
    bakso_save(st);
    if proc_running(st, &format!("app:{}", BAKSO_APP)) { let _ = bakso_stop(st); }
    // Scene lama/yatim dari versi panel sebelumnya wajib mati dulu:
    // start baru tidak boleh meninggalkan layar versi lama di live.
    live_scene_cleanup_old(st);
    let dir = live_scene_dir(st);
    if let Err(e) = write_app_file(&dir, "live_scenes.py", LIVE_SCENES_PY) {
        { let mut bb = st.bakso.lock().unwrap(); bb.active_live = "bakso".into(); bb.scene_until = 0; }
        bakso_save(st);
        elog(st, &format!("scene katalog '{}' gagal start: {}; kembali ke Warung Bakso", scene, e));
        return Err(e);
    }
    let handle = if b.handle.is_empty() { "hozinwate".to_string() } else { b.handle.clone() };
    let envs = vec![("LIVE_SCENE".to_string(), scene.to_string()),
                    ("LIVE_DEMO".to_string(), if demo { "1".into() } else { "0".into() }),
                    ("BAKSO_LIVE_DESTINATIONS".to_string(), bakso_destinations_env(&b)),
                    ("YT_VIDEO_ID".to_string(), bakso_parse_video_id(&b.video_id)),
                    ("YT_HANDLE".to_string(), handle),
                    ("TIKTOK_USERNAME".to_string(), b.tiktok_user.clone())];
    keepalive_stop(st); // satu stream key: keepalive mati dulu
    let r = start_proc_env(st, &format!("app:{}", LIVE_SCENE_APP), "python3 live_scenes.py",
                   &dir.to_string_lossy(), &envs);
    if let Err(e) = &r {
        keepalive_start_scene(st, &b); // anti black screen gagal start scene
        { let mut bb = st.bakso.lock().unwrap(); bb.active_live = "bakso".into(); bb.scene_until = 0; }
        bakso_save(st);
        elog(st, &format!("scene katalog '{}' gagal start: {}; kembali ke Warung Bakso", scene, e));
    }
    r
}
fn live_scene_stop(st: &Arc<State>) -> Result<(), String> {
    { let mut bb = st.bakso.lock().unwrap(); bb.active_live = "bakso".into(); bb.scene_until = 0; }
    bakso_save(st);
    live_scene_cleanup_old(st);
    Ok(())
}
// ---------- Live kedua: Hujan ASMR (loop vertikal, key kedua) ----------
// Jalan BERSAMAAN dengan live utama (bakso/scene katalog): tidak
// menyentuh active_live. Aset loop pra-render 720x1280 dikirim
// -c copy, jadi CPU nyaris nol dan tidak merebut jatah render bakso
// di sandbox 1,25 core. Stream key kedua hanya di bakso.conf (600)
// + env proses; perintah shell memakai $RAIN_* supaya key tidak
// ikut tertulis ke log proses oleh start_proc_env.
fn rain_dir(st: &Arc<State>) -> PathBuf { st.home.join("apps").join(RAIN_APP) }
fn rain_ffmpeg_pids() -> Vec<u32> {
    live_ffmpeg_pids().into_iter()
        .filter(|pid| { let c = proc_cmdline(*pid);
            rain_cmdline(&c) }).collect()
}
/// Penanda cmdline ffmpeg Hujan: loop bawaan, sumber tunggal
/// lama (v1.0.125), atau daftar putar sumber (v1.0.131).
/// Proses normalisasi unggahan sengaja TIDAK memakai nama ini
/// supaya tidak dikira ffmpeg live dan dibunuh watchdog.
fn rain_cmdline(cmd: &str) -> bool {
    cmd.contains("hujan-loop.mp4") || cmd.contains("sumber-live.mp4")
        || cmd.contains("daftar-sumber-hujan.txt")
        || cmd.contains("/dev/shm/hozin-panel-hujan")
}
/// v1.0.131: sumber live Hujan berupa DAFTAR video MP4 unggahan
/// Kas (permintaan 27 Des 2026: tidak cuma 1 sumber, bisa upload
/// beberapa, diputar ganti-gantian berurutan lalu loop, dan tiap
/// sumber bisa dinonaktifkan, mis. sumber 1 dan 3 dari 5).
/// Tiap unggahan dinormalkan SEKALI saat upload ke format sama
/// persis (720x1280/20fps H.264 1300k + AAC 128k; tanpa audio
/// diberi suara hujan buatan panel yang sinkron, v1.0.132)
/// lalu disimpan sumber-<id>.mp4. Saat live, yang
/// aktif ditulis ke daftar-sumber-hujan.txt dan diputar concat
/// demuxer -stream_loop -1 -c copy: urutan 1,2,3,... lalu ulang
/// dari awal, CPU nyaris nol, satu koneksi RTMP terus (tidak
/// putus-sambung tiap ganti video). Concat demuxer mentah tanpa
/// normalisasi terbukti rusak lokal: codec beda (HEVC) membuat
/// decoder gagal dan segmen tanpa audio hilang durasinya.
fn rain_source_file(st: &Arc<State>, id: u64) -> PathBuf {
    rain_dir(st).join(format!("sumber-{}.mp4", id))
}
fn rain_legacy_path(st: &Arc<State>) -> PathBuf { rain_dir(st).join("sumber-live.mp4") }
fn rain_sources_enabled(b: &Bakso) -> Vec<RainSource> {
    b.rain_sources.iter().filter(|r| r.enabled).cloned().collect()
}
/// Daftar tampil: sumber tersimpan; sumber tunggal lama yang
/// belum dimigrasi tampil sebagai sumber 1 aktif.
fn rain_sources_view(b: &Bakso) -> Vec<RainSource> {
    if !b.rain_sources.is_empty() { return b.rain_sources.clone(); }
    if !b.rain_source_name.is_empty() {
        return vec![RainSource { id: 1, name: b.rain_source_name.clone(),
            info: b.rain_source_info.clone(), enabled: true }];
    }
    Vec::new()
}
fn rain_source_info_json(st: &Arc<State>, b: &Bakso) -> String {
    let view = rain_sources_view(b);
    let items: Vec<String> = view.iter().enumerate().map(|(i, r)| {
        let path = if b.rain_sources.is_empty() { rain_legacy_path(st) }
            else { rain_source_file(st, r.id) };
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        format!("{{\"id\":{},\"no\":{},\"name\":\"{}\",\"info\":\"{}\",\"size\":{},\"enabled\":{}}}",
            r.id, i + 1, jesc(&r.name), jesc(&r.info), size, r.enabled)
    }).collect();
    let aktif = view.iter().filter(|r| r.enabled).count();
    // custom/name/info lama dipertahankan untuk UI lama: nama
    // sumber aktif pertama.
    let pertama = view.iter().find(|r| r.enabled);
    format!("{{\"custom\":{},\"name\":\"{}\",\"info\":\"{}\",\"size\":0,\"aktif\":{},\"total\":{},\"items\":[{}]}}",
        aktif > 0,
        jesc(pertama.map(|r| r.name.as_str()).unwrap_or("")),
        jesc(pertama.map(|r| r.info.as_str()).unwrap_or("")),
        aktif, view.len(), items.join(","))
}
/// v1.0.132: suara hujan ASMR buatan panel untuk MP4 tanpa
/// audio (permintaan Kas 27 Des 2026: unggahannya tidak ada
/// suara, minta dibuatkan dan disinkronkan). Dua derau pink
/// beda seed jadi kiri/kanan (stereo tidak mono), lapisan
/// dasar lowpass = hujan di atap, lapisan rintik bandpass
/// tremolo pelan = tetesan. Mulai di detik 0, durasi persis
/// video (-shortest + fade 0,25 detik di kedua ujung supaya
/// sambungan loop/playlist tidak klik), level terukur lokal
/// mean -19 dB / max -6,4 dB: terdengar jelas, tidak menusuk.
fn rain_suara_hujan_filter(durasi: f64) -> String {
    let fade_out = if durasi > 1.0 {
        format!(",afade=t=out:st={:.3}:d=0.25", (durasi - 0.25).max(0.0))
    } else { String::new() };
    format!("[0:v]scale=720:1280:force_original_aspect_ratio=increase,crop=720:1280,fps=20[v];[1:a]asplit=2[l1][l2];[2:a]asplit=2[r1][r2];[l1]highpass=f=220,lowpass=f=1500,volume=1.35[lb];[l2]highpass=f=1800,lowpass=f=6500,tremolo=f=11:d=0.35,volume=0.35[lp];[r1]highpass=f=220,lowpass=f=1500,volume=1.35[rb];[r2]highpass=f=1800,lowpass=f=6500,tremolo=f=13:d=0.35,volume=0.35[rp];[lb][lp]amix=inputs=2:normalize=0[L];[rb][rp]amix=inputs=2:normalize=0[R];[L][R]join=inputs=2:channel_layout=stereo,alimiter=limit=0.89,afade=t=in:st=0:d=0.25{}[a]", fade_out)
}
/// Seed derau per berkas tujuan: sumber beda bunyinya sedikit
/// beda, sumber sama selalu sama (deterministik).
fn rain_suara_seed(dst: &Path) -> u64 {
    let mut h: u64 = 1469598103934665603;
    for b in dst.to_string_lossy().bytes() {
        h ^= b as u64; h = h.wrapping_mul(1099511628211);
    }
    h % 900000 + 1000
}

/// v1.0.151: sidik jari ringan berkas sumber Hujan. Restart
/// biasa tidak boleh ffprobe/normalisasi ulang playlist yang
/// tidak berubah. Identitas = path + ukuran + mtime nanos +
/// hash 64KiB pertama/terakhir; berubah salah satu = probe lagi.
fn rain_file_fingerprint(path: &Path) -> Option<String> {
    let m = fs::metadata(path).ok()?;
    if !m.is_file() || m.len() == 0 { return None; }
    let mt = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let mut f = File::open(path).ok()?;
    let mut head = vec![0u8; 65536.min(m.len() as usize)];
    f.read_exact(&mut head).ok()?;
    let mut tail = Vec::new();
    if m.len() > 65536 {
        tail = vec![0u8; 65536];
        f.seek(SeekFrom::End(-65536)).ok()?;
        f.read_exact(&mut tail).ok()?;
    }
    let mut material = head; material.extend_from_slice(&tail);
    Some(format!("{}|{}|{}.{:09}|{}", path.to_string_lossy(), m.len(),
        mt.as_secs(), mt.subsec_nanos(), hex(&sha256(&material))))
}
fn rain_cache_path(path: &Path) -> PathBuf {
    path.parent().map(|d| d.join(".rain-source-cache.tsv"))
        .unwrap_or_else(|| PathBuf::from(".rain-source-cache.tsv"))
}
fn rain_cache_get(path: &Path, kind: &str) -> Option<String> {
    let fp = rain_file_fingerprint(path)?;
    let txt = fs::read_to_string(rain_cache_path(path)).ok()?;
    for line in txt.lines() {
        let mut it = line.splitn(3, '\t');
        if it.next() == Some(kind) && it.next() == Some(fp.as_str()) {
            return it.next().map(|v| v.replace("\\n", "\n").replace("\\t", "\t"));
        }
    }
    None
}
fn rain_cache_put(path: &Path, kind: &str, value: &str) {
    let Some(fp) = rain_file_fingerprint(path) else { return };
    let cache = rain_cache_path(path);
    let mut lines: Vec<String> = fs::read_to_string(&cache).unwrap_or_default()
        .lines().filter(|line| {
            let mut it = line.splitn(3, '\t');
            !(it.next() == Some(kind) && it.next() == Some(fp.as_str()))
        }).map(|v| v.to_string()).collect();
    lines.push(format!("{}\t{}\t{}", kind, fp,
        value.replace('\t', "\\t").replace('\n', "\\n")));
    if lines.len() > 200 { lines.drain(0..lines.len() - 200); }
    let _ = fs::write(cache, lines.join("\n") + "\n");
}
fn rain_source_cache_valid(path: &Path) -> bool {
    rain_cache_get(path, "probe").is_some()
        || rain_cache_get(path, "normalized-v2").is_some()
}
fn rain_durasi(path: &Path) -> f64 {
    if let Some(v) = rain_cache_get(path, "duration") {
        if let Ok(d) = v.parse::<f64>() { return d; }
    }
    let out = run_timeout(&format!(
        "ffprobe -v error -show_entries format=duration -of csv=p=0 {}",
        sh_quote(path)), "/root", 30);
    let d = out.trim().parse().unwrap_or(0.0);
    if d > 0.0 { rain_cache_put(path, "duration", &d.to_string()); }
    d
}
/// Info sumber lama yang masih sunyi -> label suara hujan.
fn rain_info_suara_hujan(info: &str) -> String {
    info.replace("tanpa audio (diberi sunyi)",
                 "tanpa audio (suara hujan dibuat panel, sinkron)")
        .replace("diberi sunyi", "suara hujan dibuat panel, sinkron")
}
/// Normalkan satu MP4 ke format playlist. nice +10 + 1 thread:
/// live utama selalu menang CPU selama unggahan diproses.
fn rain_normalize(src: &Path, dst: &Path, ada_audio: bool) -> Result<(), String> {
    if src == dst && rain_cache_get(dst, "normalized-v2").is_some() {
        return Ok(());
    }
    if !which("ffmpeg") { return Err("ffmpeg belum terpasang; pasang lewat menu Pasang Aplikasi".into()); }
    let tmp = dst.with_extension(format!("normalisasi-{}.mp4", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let cmd = if ada_audio {
        format!("nice -n 10 ffmpeg -hide_banner -nostats -loglevel error -threads 1 -i {} -vf scale=720:1280:force_original_aspect_ratio=increase,crop=720:1280,fps=20 -af aresample=44100:async=1:first_pts=0,apad -c:v libx264 -preset ultrafast -b:v 1300k -maxrate 1300k -bufsize 2600k -pix_fmt yuv420p -bf 0 -g 40 -keyint_min 40 -sc_threshold 0 -c:a aac -b:a 128k -ar 44100 -ac 2 -shortest -movflags +faststart -y {}",
            sh_quote(src), sh_quote(&tmp))
    } else {
        // Tanpa audio: suara hujan buatan panel, sinkron durasi
        // video (v1.0.132), bukan lagi sunyi.
        let seed = rain_suara_seed(dst);
        format!("nice -n 10 ffmpeg -hide_banner -nostats -loglevel error -threads 1 -i {} -f lavfi -i anoisesrc=color=pink:amplitude=0.9:sample_rate=44100:seed={} -f lavfi -i anoisesrc=color=pink:amplitude=0.9:sample_rate=44100:seed={} -filter_complex \"{}\" -map \"[v]\" -map \"[a]\" -c:v libx264 -preset ultrafast -b:v 1300k -maxrate 1300k -bufsize 2600k -pix_fmt yuv420p -bf 0 -g 40 -keyint_min 40 -sc_threshold 0 -c:a aac -b:a 128k -ar 44100 -ac 2 -shortest -movflags +faststart -y {}",
            sh_quote(src), seed, seed + 54321,
            rain_suara_hujan_filter(rain_durasi(src)), sh_quote(&tmp))
    };
    let out = run_timeout(&cmd, "/root", 1500);
    let probe_info = rain_probe_mp4_uncached(&tmp).ok();
    let ok = fs::metadata(&tmp).map(|m| m.len() > 1024).unwrap_or(false)
        && probe_info.is_some();
    if !ok {
        let _ = fs::remove_file(&tmp);
        let sebab: String = out.lines().last().unwrap_or("").chars().take(200).collect();
        return Err(format!("gagal menormalkan MP4 sumber{}",
            if sebab.is_empty() { String::new() } else { format!(": {}", sebab) }));
    }
    fs::rename(&tmp, dst).map_err(|e| format!("gagal memasang sumber MP4: {}", e))?;
    rain_cache_put(dst, "normalized-v2", "720x1280/20fps");
    if let Some(info) = probe_info {
        rain_cache_put(dst, "probe", &info);
    }
    Ok(())
}
/// Migrasi sumber tunggal lama (sumber-live.mp4) menjadi sumber
/// 1 playlist, dinormalkan sekali. Dipanggil sebelum start /
/// upload / ubah daftar, bukan dari polling JSON.
fn rain_sources_migrate(st: &Arc<State>) -> Result<(), String> {
    let b = st.bakso.lock().unwrap().clone();
    if !b.rain_sources.is_empty() || b.rain_source_name.is_empty() { return Ok(()); }
    let legacy = rain_legacy_path(st);
    if !fs::metadata(&legacy).map(|m| m.len() > 0).unwrap_or(false) {
        // Nama lama tanpa berkas: buang supaya tidak menggantung.
        let mut bb = st.bakso.lock().unwrap();
        bb.rain_source_name.clear(); bb.rain_source_info.clear();
        drop(bb); bakso_save(st); return Ok(());
    }
    ensure_dir(&rain_dir(st))?;
    let ada_audio = !b.rain_source_info.contains("tanpa audio");
    rain_normalize(&legacy, &rain_source_file(st, 1), ada_audio)?;
    {
        let mut bb = st.bakso.lock().unwrap();
        bb.rain_sources = vec![RainSource { id: 1,
            name: b.rain_source_name.clone(), info: b.rain_source_info.clone(),
            enabled: true }];
        bb.rain_source_name.clear(); bb.rain_source_info.clear();
    }
    bakso_save(st);
    let _ = fs::remove_file(&legacy);
    elog(st, "sumber MP4 Hujan lama dimigrasi jadi sumber 1 playlist");
    Ok(())
}
/// v1.0.132: sumber lama yang terlanjur dinormalkan dengan
/// audio sunyi (info mengandung "diberi sunyi", mis. unggahan
/// Kas 1000462041.mp4) dinormalkan ulang sekali dengan suara
/// hujan sinkron, tanpa Kas harus unggah ulang. Gagal =
/// dicatat log dan live tetap jalan dengan berkas lama.
fn rain_sources_suara_hujan(st: &Arc<State>) {
    let b = st.bakso.lock().unwrap().clone();
    let sunyi: Vec<RainSource> = b.rain_sources.iter()
        .filter(|r| r.info.contains("diberi sunyi")).cloned().collect();
    for r in sunyi {
        let path = rain_source_file(st, r.id);
        if !fs::metadata(&path).map(|m| m.len() > 0).unwrap_or(false) { continue; }
        match rain_normalize(&path, &path, false) {
            Ok(()) => {
                let mut bb = st.bakso.lock().unwrap();
                if let Some(x) = bb.rain_sources.iter_mut().find(|x| x.id == r.id) {
                    x.info = rain_info_suara_hujan(&x.info);
                }
                drop(bb); bakso_save(st);
                elog(st, &format!("sumber Hujan {} ({}) yang sunyi diberi suara hujan sinkron", r.id, r.name));
            }
            Err(e) => elog(st, &format!("PERINGATAN gagal memberi suara hujan ke sumber {} ({}): {}", r.id, r.name, e)),
        }
    }
}
/// Tulis daftar putar yang aktif; kembalikan jumlah aktif yang
/// berkasnya ada. Semua nonaktif / kosong = 0 (pakai bawaan).
fn rain_playlist_write(st: &Arc<State>, b: &Bakso) -> usize {
    let mut lines: Vec<String> = Vec::new();
    for r in rain_sources_enabled(b) {
        if fs::metadata(rain_source_file(st, r.id)).map(|m| m.len() > 0).unwrap_or(false) {
            lines.push(format!("file 'sumber-{}.mp4'", r.id));
        }
    }
    let n = lines.len();
    if n > 0 {
        let _ = ensure_dir(&rain_dir(st));
        let _ = fs::write(rain_dir(st).join("daftar-sumber-hujan.txt"),
            lines.join("\n") + "\n");
    }
    n
}
/// Validasi MP4 unggahan dengan ffprobe: harus ada trek video,
/// durasi > 0. Mengembalikan info ringkas untuk UI. Audio tidak
/// wajib: sumber tanpa audio diberi suara hujan buatan panel
/// yang sinkron (v1.0.132) supaya live kedua tidak bisu.
fn rain_probe_mp4(path: &Path) -> Result<String, String> {
    if let Some(info) = rain_cache_get(path, "probe") { return Ok(info); }
    let info = rain_probe_mp4_uncached(path)?;
    rain_cache_put(path, "probe", &info);
    Ok(info)
}
fn rain_probe_mp4_uncached(path: &Path) -> Result<String, String> {
    if !which("ffprobe") { return Err("ffprobe belum terpasang; pasang lewat menu Pasang Aplikasi".into()); }
    let out = run_timeout(&format!(
        "ffprobe -v error -show_entries stream=codec_type,codec_name,width,height -show_entries format=duration -of default=noprint_wrappers=1 {}",
        sh_quote(path)), "/root", 30);
    let mut video = String::new(); let mut audio = String::new();
    let mut dur = 0f64; let mut cur = String::new();
    for line in out.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("codec_name=") { cur = v.to_string(); }
        else if line == "codec_type=video" && video.is_empty() { video = cur.clone(); }
        else if line == "codec_type=audio" && audio.is_empty() { audio = cur.clone(); }
        else if let Some(v) = line.strip_prefix("duration=") { dur = v.parse().unwrap_or(0.0); }
    }
    if video.is_empty() || dur <= 0.0 {
        return Err("Berkas itu bukan MP4 video yang bisa diputar (trek video/durasi tidak terbaca ffprobe). Unggah file .mp4 lain.".into());
    }
    let wh: Vec<&str> = out.lines().filter_map(|l| l.trim().strip_prefix("width=")
        .or_else(|| l.trim().strip_prefix("height="))).collect();
    let res = if wh.len() >= 2 { format!("{}x{}", wh[0], wh[1]) } else { String::new() };
    Ok(format!("{} {} \u{00b7} {:.0} detik{}", video, res, dur,
        if audio.is_empty() { " \u{00b7} tanpa audio (suara hujan dibuat panel, sinkron)" } else { "" }))
}
fn rain_validate(b: &Bakso) -> Result<(), String> {
    // Keluaran Hujan ASMR: stream key kedua dan/atau Telegram bila
    // sumber Telegram dipilih Hujan ASMR. Minimal satu keluaran.
    let ke_telegram = bakso_telegram_ke_hujan(b);
    if b.rain_key.is_empty() && !ke_telegram {
        return Err("Isi stream key kedua dulu: buat live baru kedua di YouTube Studio, salin stream key-nya (bukan key Warung Bakso)".into());
    }
    if !b.rain_key.is_empty() && !bakso_tiktok_server_ok(&b.rain_server) {
        return Err("Server Hujan ASMR harus rtmp://... tanpa key/query (key di kolom sebelahnya)".into());
    }
    if b.rain_key.contains(char::is_whitespace) {
        return Err("Stream key kedua tidak boleh mengandung spasi".into());
    }
    // Key sama dengan tujuan live utama = dua koneksi RTMP berebut
    // ingest yang sama, kedua live hitam/flapping. Tolak keras.
    let rain_host = b.rain_server.split("://").nth(1).unwrap_or("")
        .split('/').next().unwrap_or("").split(':').next().unwrap_or("")
        .to_ascii_lowercase();
    for d in &b.destinations {
        if d.key == b.rain_key {
            let host = d.server.split("://").nth(1).unwrap_or("")
                .split('/').next().unwrap_or("").split(':').next().unwrap_or("")
                .to_ascii_lowercase();
            let sama_ingest = host == rain_host
                || (host.ends_with(".rtmp.youtube.com")
                    && rain_host.ends_with(".rtmp.youtube.com"));
            if sama_ingest {
                return Err("Stream key kedua sama dengan key live utama; dua live dengan key sama saling menendang. Buat live baru kedua di YouTube Studio dan pakai stream key-nya yang berbeda".into());
            }
        }
    }
    if let Some(e) = rain_duplicate_reason(b) { return Err(e); }
    Ok(())
}
fn rain_write_asset(st: &Arc<State>) -> Result<(), String> {
    let dir = rain_dir(st);
    ensure_dir(&dir)?;
    let target = dir.join("hujan-loop.mp4");
    let embedded_fp = format!("{}:{}", RAIN_LOOP.len(), hex(&sha256(RAIN_LOOP)));
    let same = fs::metadata(&target).map(|m| m.len() as usize == RAIN_LOOP.len()).unwrap_or(false)
        && rain_cache_get(&target, "embedded-loop").as_deref() == Some(embedded_fp.as_str());
    if !same {
        let tmp = dir.join(format!(".hujan-loop.mp4.tmp-{}", std::process::id()));
        let r = fs::write(&tmp, RAIN_LOOP).and_then(|_| fs::rename(&tmp, &target));
        if r.is_err() { let _ = fs::remove_file(&tmp); }
        r.map_err(|e| format!("gagal menulis aset loop Hujan ASMR: {}", e))?;
        rain_cache_put(&target, "embedded-loop", &embedded_fp);
    }
    Ok(())
}
/// Argumen keluaran ffmpeg Hujan ASMR. Tee butuh -map eksplisit
/// dan -tag FLV: tanpa tag, slave flv menolak tag avc1 dari MP4
/// (teruji lokal ffmpeg: keluaran 0 byte); fifo recovery supaya
/// kaki RTMP yang putus/ditolak menyambung ulang sendiri tiap
/// 1 detik ke server+key yang sama, proses Hujan tidak mati dan
/// status panel tidak kedip jalan/berhenti (v1.0.124).
fn rain_keluaran(ada_hujan: bool, ada_telegram: bool) -> String { rain_keluaran_map(ada_hujan, ada_telegram, true) }
fn rain_keluaran_map(ada_hujan: bool, ada_telegram: bool, map_perlu: bool) -> String {
    let mut slaves: Vec<&str> = Vec::new();
    if ada_hujan { slaves.push("[f=flv:flvflags=no_duration_filesize:onfail=ignore]$RAIN_RTMP_SERVER/$RAIN_STREAM_KEY"); }
    if ada_telegram { slaves.push("[f=flv:flvflags=no_duration_filesize:onfail=ignore]$TG_RTMP_SERVER/$TG_STREAM_KEY"); }
    format!("{}-tag:v 7 -tag:a 10 -use_fifo 1 -fifo_options queue_size=600:drop_pkts_on_overflow=1:attempt_recovery=1:recover_any_error=1:max_recovery_attempts=1000:recovery_wait_time=1:restart_with_keyframe=1 -f tee \"{}\"", if map_perlu { "-map 0:v -map 0:a " } else { "" }, slaves.join("|"))
}

/// v1.0.141: versi rantai audio Hujan. v1 = lapisan mono
/// volume=0.08 (mean -41,6 dB, tidak terdengar di live Kas);
/// v2 = lapisan stereo dua seed skala 0,30 (mean sekitar
/// -30 dB). Penanda persisten rain_audio_chain_applied hanya
/// ditulis sesudah rain_start benar-benar memulai proses baru;
/// adopsi ffmpeg lama tidak pernah menandainya, jadi supervisor
/// tahu proses adopsi warisan update masih rantai lama dan
/// merestart Hujan sekali dengan key yang sama.
const RAIN_AUDIO_CHAIN_VERSION: u64 = 3;
/// Filter lapisan hujan tambahan stereo (dua seed, seperti
/// filter baked v1.0.132) skala 0,30 dicampur ke audio sumber.
/// Input: 0=sumber, 1=derau kiri, 2=derau kanan.
fn rain_audio_chain_filter() -> String { rain_audio_chain_filter_input("[0:a]") }
fn rain_audio_chain_filter_input(input: &str) -> String {
    format!("{}aresample=44100:async=1:first_pts=0,apad[a0];[1:a]asplit=2[l1][l2];[2:a]asplit=2[r1][r2];[l1]highpass=f=220,lowpass=f=1500,volume=1.35[lb];[l2]highpass=f=1800,lowpass=f=6500,tremolo=f=11:d=0.35,volume=0.35[lp];[r1]highpass=f=220,lowpass=f=1500,volume=1.35[rb];[r2]highpass=f=1800,lowpass=f=6500,tremolo=f=13:d=0.35,volume=0.35[rp];[lb][lp]amix=inputs=2:normalize=0[L];[rb][rp]amix=inputs=2:normalize=0[R];[L][R]join=inputs=2:channel_layout=stereo,volume=0.30[rain];[a0][rain]amix=inputs=2:normalize=0,alimiter=limit=0.89[a]", input)
}
/// Cmdline ffmpeg/shell Hujan memakai rantai audio sekarang?
/// Penanda: seed kedua + join stereo + skala 0,30. Rantai lama
/// mono volume=0.08 tidak lolos.
fn rain_cmdline_audio_chain_current(cmd: &str) -> bool {
    // v3 (v1.0.194): rantai v2 + TTS FIFO sidechain ducking +
    // popup drawtext. Cmdline lama tanpa sidechain direstart sekali.
    cmd.contains("seed=478563") && cmd.contains("join=inputs=2:channel_layout=stereo")
        && cmd.contains("volume=0.30")
        && cmd.contains("sidechaincompress") && cmd.contains("tts-hujan.pcm")
}
/// Filter ducking v1.0.194: keluaran rantai hujan [rainmix]
/// diturunkan sidechaincompress oleh TTS (attack 120ms, release
/// 900ms, seperti mixer Warung Bakso), lalu TTS dicampur di atas.
/// Input TTS = FIFO PCM dari pendamping hujan_sapa.py.
fn rain_ducking_filter(tts_idx: usize) -> String {
    format!(";[{}:a]aresample=44100:async=1,apad,asplit=2[tts][sc];[rainmix][sc]sidechaincompress=threshold=0.05:ratio=6:attack=120:release=900:makeup=1[ducked];[ducked][tts]amix=inputs=2:normalize=0,alimiter=limit=0.89[a]", tts_idx)
}
/// Popup sapaan/like/subscribe 3,0 detik: drawtext membaca
/// berkas popup tiap frame (reload=1); berkas kosong = tidak ada
/// kotak/teks. Font tidak ada = popup visual dilewati, TTS tetap.
fn rain_popup_filter(w: u32) -> String {
    let font = ["/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf"]
        .iter().find(|f| Path::new(f).exists());
    match font {
        Some(f) => format!(",drawtext=fontfile={}:textfile=popup-hujan.txt:reload=1:fontsize={}:fontcolor=white:box=1:boxcolor=black@0.55:boxborderw=16:x=(w-text_w)/2:y={}",
            f, if w >= 720 { 44 } else { 34 }, if w >= 720 { 240 } else { 180 }),
        None => String::new(),
    }
}
/// Pendamping sapaan Hujan (hujan_sapa.py): baca chat broadcast
/// Hujan, sapa penonton baru, bacakan nama+komentar, popup
/// like/subscribe sekali per kunjungan, tulis PCM TTS ke FIFO.
/// Dimulai SEBELUM ffmpeg Hujan (rendezvous FIFO), dihentikan
/// bersama Hujan. Gagal start pendamping tidak menggagalkan live:
/// ffmpeg tetap membuka FIFO yang dibuat panel... (lihat rain_start)
fn rain_sapa_pids() -> Vec<u32> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            if let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() {
                if pid != std::process::id()
                    && proc_cmdline(pid).contains("hujan_sapa.py") {
                    out.push(pid);
                }
            }
        }
    }
    out
}
fn rain_sapa_start(st: &Arc<State>, b: &Bakso) {
    // Pendamping yatim warisan restart panel diadopsi, jangan dobel
    // (dua penulis FIFO = TTS dobel).
    if let Some(pid) = rain_sapa_pids().into_iter().next() {
        let key = format!("app:{}", RAIN_SAPA_APP);
        st.adopted.lock().unwrap().insert(key.clone(), pid);
        proc_pid_write(&st.home, &key, pid);
        return;
    }
    let dir = rain_dir(st);
    let _ = fs::create_dir_all(&dir);
    let target = dir.join("hujan_sapa.py");
    if fs::read_to_string(&target).map(|old| old != HUJAN_SAPA_PY).unwrap_or(true) {
        let tmp = dir.join(".hujan_sapa.py.tmp");
        if fs::write(&tmp, HUJAN_SAPA_PY).is_ok() {
            let _ = fs::rename(&tmp, &target);
        }
    }
    let _ = fs::write(dir.join("popup-hujan.txt"), "");
    let envs = vec![
        ("YT_HANDLE".to_string(), b.handle.clone()),
        ("BAKSO_VIDEO_ID".to_string(), b.video_id.clone()),
        ("HUJAN_TTS_VOICE".to_string(), bakso_tts_voice(&b.tts_voice)),
        ("HUJAN_TTS_FIFO".to_string(), "tts-hujan.pcm".to_string()),
        ("HUJAN_POPUP_FILE".to_string(), "popup-hujan.txt".to_string()),
    ];
    match start_proc_env(st, &format!("app:{}", RAIN_SAPA_APP),
        "nice -n 15 python3 hujan_sapa.py",
        &dir.to_string_lossy(), &envs) {
        Ok(()) => elog(st, "pendamping sapaan Hujan jalan: sapa penonton baru, TTS nama+komentar, popup like/subscribe sekali per kunjungan, ducking volume hujan"),
        Err(e) => elog(st, &format!("pendamping sapaan Hujan belum jalan: {}", e)),
    }
}
fn rain_sapa_stop(st: &Arc<State>) {
    let key = format!("app:{}", RAIN_SAPA_APP);
    st.supervisor_off.lock().unwrap().insert(key.clone());
    let mut child = st.procs.lock().unwrap().remove(&key);
    let adopted = st.adopted.lock().unwrap().remove(&key);
    if let Some(c) = child.as_ref() { kill_group(c.id(), "TERM"); }
    if let Some(pid) = adopted { kill_group(pid, "TERM"); }
    for pid in rain_sapa_pids() { kill_group(pid, "TERM"); }
    if let Some(c) = child.as_mut() {
        for _ in 0..25 {
            if c.try_wait().map(|v| v.is_some()).unwrap_or(true) { break; }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = c.kill();
    }
    let _ = fs::remove_file(proc_pid_path(&st.home, &key));
}
/// Keputusan murni restart-sekali rantai audio: hanya bila
/// Hujan memang harus jalan (enabled, bukan Stop manual),
/// proses sedang jalan, dan versi terpasang belum versi kode
/// atau cmdline proses yang jalan terbukti rantai lama.
fn rain_audio_chain_restart_needed(enabled: bool, manual_off: bool, running: bool,
                                   applied: u64, cmdline_current: Option<bool>) -> bool {
    if !enabled || manual_off || !running { return false; }
    if cmdline_current == Some(false) { return true; }
    applied != RAIN_AUDIO_CHAIN_VERSION && cmdline_current != Some(true)
}

/// v1.0.151: audit duplikasi tujuan Hujan/Bakso/Telegram.
/// Key sama pada ingest sama (YouTube a/b dianggap sama) tidak
/// boleh dipakai dua live; Telegram yang sumbernya Hujan tetap
/// tujuan terpisah dan key-nya tidak boleh sama dengan key Hujan
/// atau tujuan Bakso lain. Nilai key tidak pernah masuk pesan.
fn rain_duplicate_reason(b: &Bakso) -> Option<String> {
    let mut seen: Vec<(String, String, String)> = Vec::new(); // canon,key,label
    let mut cek = |server: &str, key: &str, label: String| -> Option<String> {
        if key.is_empty() { return None; }
        let canon = ingest_canon(server);
        if let Some((_, _, lama)) = seen.iter().find(|(c, k, _)| *c == canon && k == key) {
            return Some(format!("Stream key yang sama dipakai {} dan {}; dua koneksi key sama saling menendang. Buat stream key berbeda untuk tiap live.", lama, label));
        }
        seen.push((canon, key.to_string(), label));
        None
    };
    for d in b.destinations.iter().filter(|d| d.enabled && !d.key.is_empty()) {
        let label = if d.id == "telegram" { "Telegram".to_string() }
            else { format!("live utama tujuan \"{}\"", d.name) };
        if let Some(e) = cek(&d.server, &d.key, label) { return Some(e); }
    }
    if !b.rain_key.is_empty() {
        if let Some(e) = cek(&b.rain_server, &b.rain_key,
            "live kedua Hujan ASMR".into()) { return Some(e); }
    }
    None
}
fn rain_backoff_secs(fails: u32) -> u64 {
    match fails { 0 => 0, 1 => 10, 2 => 20, 3 => 40, 4 => 80, 5 => 160, _ => 300 }
}
/// Klasifikasi alasan ffmpeg Hujan mati dari log teredaksi.
/// Header FLV duration/filesize hanya gejala penutupan, bukan akar.
fn rain_failure_reason(log: &str, exit: &str) -> String {
    let l = log.to_ascii_lowercase();
    let kategori = if l.contains("invalid stream key") || l.contains("stream key")
        && (l.contains("invalid") || l.contains("rejected") || l.contains("403")
            || l.contains("401") || l.contains("unauthorized")) {
        "server/key RTMP ditolak; periksa live kedua masih terbuka dan stream key Hujan benar"
    } else if l.contains("403") || l.contains("401") || l.contains("unauthorized")
        || l.contains("access denied") || l.contains("permission denied") {
        "server RTMP menolak koneksi (kemungkinan key/broadcast tidak diterima)"
    } else if l.contains("broadcast") && (l.contains("ended") || l.contains("not found")
        || l.contains("inactive") || l.contains("complete")) {
        "broadcast tujuan sudah berakhir/tidak aktif"
    } else if l.contains("connection refused") || l.contains("connection reset")
        || l.contains("connection timed out") || l.contains("network is unreachable")
        || l.contains("temporary failure in name resolution")
        || l.contains("broken pipe") || l.contains("input/output error") {
        "koneksi RTMP putus/ditolak jaringan"
    } else if l.contains("invalid data found") || l.contains("moov atom not found")
        || l.contains("error opening input") || l.contains("no such file")
        || l.contains("invalid argument") && l.contains("sumber") {
        "sumber Hujan rusak/tidak terbaca"
    } else if l.contains("failed to update header duration")
        || l.contains("failed to update header filesize") {
        "ffmpeg menutup keluaran FLV; penyebab RTMP tidak terbaca dari log terakhir"
    } else if exit.contains("kode keluar 0") || exit == "0" {
        "ffmpeg berhenti sendiri kode 0 tanpa error RTMP yang terbaca"
    } else {
        "ffmpeg Hujan mati; lihat log aplikasi hujan-asmr"
    };
    if exit.is_empty() { kategori.to_string() }
    else { format!("{} ({})", kategori, exit) }
}
fn rain_health_reset(st: &Arc<State>, alasan: &str) {
    let mut h = st.rain_health.lock().unwrap();
    if h.fails > 0 || h.next_attempt_at > now() {
        elog(st, &format!("circuit breaker Hujan direset: {}", alasan));
    }
    h.fails = 0; h.next_attempt_at = 0;
}
fn rain_health_record_death(st: &Arc<State>, uptime_secs: u64, exit: &str, log: &str) -> (u32, u64, String) {
    let reason = rain_failure_reason(log, exit);
    let mut h = st.rain_health.lock().unwrap();
    h.last_reason = reason.clone();
    h.last_exit = exit.to_string();
    h.last_died_at = now();
    if uptime_secs >= 60 {
        h.fails = 0; h.next_attempt_at = 0;
        return (0, 0, reason);
    }
    h.fails = h.fails.saturating_add(1);
    let jeda = rain_backoff_secs(h.fails);
    h.next_attempt_at = now() + jeda;
    (h.fails, jeda, reason)
}
fn rain_log_tail(st: &Arc<State>, max_chars: usize) -> String {
    let path = st.home.join("logs").join("app-hujan-asmr.log");
    let txt = fs::read_to_string(path).unwrap_or_default();
    let start = txt.len().saturating_sub(max_chars);
    let mut start = start;
    while start < txt.len() && !txt.is_char_boundary(start) { start += 1; }
    txt[start..].to_string()
}
/// Cmdline proses Hujan yang jalan sesuai planner sekarang?
/// Proses adopsi lama -c copy/anullsrc/source-live 1300k tidak
/// lolos dan direstart sekali ke perintah planner 550k/700k.
fn rain_cmdline_planner_current(cmd: &str, hujan_video_kbps: u32) -> bool {
    if !rain_cmdline_audio_chain_current(cmd) { return false; }
    if hujan_video_kbps >= 1300 {
        cmd.contains("-c:v copy") || cmd.contains("-b:v 1300k")
    } else {
        cmd.contains(&format!("-b:v {}k", hujan_video_kbps))
            && cmd.contains("scale=540:960")
    }
}
/// Pipeline penyensor tidak boleh menutupi status ffmpeg:
/// marker keluar dicetak shell, python meneruskannya sebagai
/// kode keluar proses. Log tetap teredaksi dari env key.
fn rain_ffmpeg_command(masukan: &str, keluaran: &str) -> String {
    format!("{{ nice -n 15 ffmpeg -hide_banner -nostats -loglevel warning -threads 1 {} {}; echo __RAIN_FFMPEG_EXIT__:$?; }} 2>&1 | python3 -u -c 'import os,sys; ks=[os.environ.get(n,\"\") for n in (\"RAIN_STREAM_KEY\",\"TG_STREAM_KEY\")]; code=0\nfor l in sys.stdin:\n if l.startswith(\"__RAIN_FFMPEG_EXIT__:\"):\n  code=int(l.strip().rsplit(\":\",1)[1] or 0); continue\n for k in ks:\n  if k: l=l.replace(k,\"***\")\n print(l,end=\"\")\nprint(\"ffmpeg Hujan keluar dengan kode\",code,flush=True)\nsys.exit(code)'", masukan, keluaran)
}
/// v1.0.161 Hujan full RAM: sumber MP4 disalin sekali ke tmpfs
/// /dev/shm (page cache terkendali), ffmpeg membaca dari RAM,
/// tidak baca disk berulang tiap loop. Batas aman: maks 512MB
/// dan menyisakan >=768MB MemAvailable; RAM kurang/tmpfs tidak
/// ada = fallback berkas disk lama, live tetap jalan.
fn rain_ram_limit_bytes(mem_available: u64) -> u64 {
    let cap = 512 * 1024 * 1024u64;
    cap.min(mem_available.saturating_sub(768 * 1024 * 1024))
}
fn rain_mem_available() -> u64 {
    fs::read_to_string("/proc/meminfo").unwrap_or_default().lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))
        .and_then(|v| v.split_whitespace().next())
        .and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) * 1024
}
fn rain_ram_dir() -> PathBuf { PathBuf::from("/dev/shm/hozin-panel-hujan") }
fn rain_ram_copy(src: &Path, nama: &str) -> Option<PathBuf> {
    let meta = fs::metadata(src).ok()?;
    let mtime = meta.modified().ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs()).unwrap_or(0);
    let dir = rain_ram_dir();
    fs::create_dir_all(&dir).ok()?;
    let dst = dir.join(format!("{}-{}-{}.mp4", nama, meta.len(), mtime));
    if fs::metadata(&dst).map(|m| m.len() == meta.len()).unwrap_or(false) {
        return Some(dst); // sudah di RAM, nol baca disk
    }
    let tmp = dir.join(format!(".tmp-{}", std::process::id()));
    fs::copy(src, &tmp).ok()?;
    fs::rename(&tmp, &dst).ok()?;
    Some(dst)
}
/// Kembalikan (input ffmpeg, label sumber, bytes RAM) atau None
/// untuk fallback disk.
fn rain_ram_input(st: &Arc<State>, b: &Bakso, aktif: usize, legacy: bool)
    -> Option<(String, String, u64)> {
    let mut berkas: Vec<(PathBuf, String)> = Vec::new();
    if aktif > 0 {
        for r in rain_sources_enabled(b) {
            let f = rain_source_file(st, r.id);
            if fs::metadata(&f).map(|m| m.len() > 0).unwrap_or(false) {
                berkas.push((f, format!("sumber-{}", r.id)));
            }
        }
    } else if legacy {
        berkas.push((rain_legacy_path(st), "sumber-live".into()));
    } else {
        berkas.push((rain_dir(st).join("hujan-loop.mp4"), "hujan-loop".into()));
    }
    if berkas.is_empty() { return None; }
    let total: u64 = berkas.iter()
        .map(|(f, _)| fs::metadata(f).map(|m| m.len()).unwrap_or(0)).sum();
    if total == 0 || total > rain_ram_limit_bytes(rain_mem_available()) {
        return None;
    }
    let mut ram: Vec<PathBuf> = Vec::new();
    for (src, nama) in &berkas {
        ram.push(rain_ram_copy(src, nama)?);
    }
    // Pangkas cache RAM lama yang tidak dipakai lagi.
    if let Ok(rd) = fs::read_dir(rain_ram_dir()) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().map(|x| x == "mp4").unwrap_or(false)
                && !ram.contains(&p) { let _ = fs::remove_file(p); }
        }
    }
    if ram.len() == 1 {
        Some((format!("-stream_loop -1 -re -i {}", ram[0].display()),
              format!("RAM tmpfs {}MB (tanpa baca disk berulang)", total / 1048576),
              total))
    } else {
        let list = rain_ram_dir().join("daftar-sumber-hujan-ram.txt");
        let isi: String = ram.iter()
            .map(|p| format!("file '{}'\n", p.display())).collect();
        fs::write(&list, isi).ok()?;
        Some((format!("-stream_loop -1 -re -f concat -safe 0 -i {}", list.display()),
              format!("playlist RAM tmpfs {} berkas {}MB", ram.len(), total / 1048576),
              total))
    }
}

fn rain_start(st: &Arc<State>) -> Result<(), String> {
    static RAIN_LOCK: Mutex<()> = Mutex::new(());
    let _guard = RAIN_LOCK.lock().unwrap();
    if proc_running(st, &format!("app:{}", RAIN_APP)) {
        return Err(format!("Hujan ASMR sudah jalan (satu instance saja, pid {})",
            proc_pid(st, &format!("app:{}", RAIN_APP))));
    }
    // ffmpeg hujan yatim warisan update: adopsi, jangan dobel key.
    if let Some(pid) = rain_ffmpeg_pids().into_iter().next() {
        let key = format!("app:{}", RAIN_APP);
        st.adopted.lock().unwrap().insert(key.clone(), pid);
        proc_pid_write(&st.home, &key, pid);
        return Err(format!("Hujan ASMR sudah jalan (ffmpeg lama pid {} diadopsi, satu instance saja)", pid));
    }
    let b = st.bakso.lock().unwrap().clone();
    rain_validate(&b)?;
    if !which("ffmpeg") { return Err("ffmpeg belum terpasang; pasang lewat menu Pasang Aplikasi".into()); }
    // v1.0.151: restart biasa TIDAK migrasi/normalisasi/probe
    // ulang. Playlist yang sudah dinormalkan saat upload langsung
    // diputar; sumber tunggal lama sumber-live.mp4 diputar langsung
    // lewat planner egress (bukan encode 1300k warisan); sumber
    // sunyi tidak dinormalkan ulang karena rantai audio live sudah
    // mencampur lapisan hujan stereo. Migrasi/normalisasi hanya
    // jalur upload/ubah daftar yang memang mengubah sumber.
    let aktif = rain_playlist_write(st, &b);
    let legacy = aktif == 0 && !b.rain_source_name.is_empty()
        && fs::metadata(rain_legacy_path(st)).map(|m| m.len() > 0).unwrap_or(false);
    let custom = aktif > 0 || legacy;
    if !custom { rain_write_asset(st)?; }
    // Keluaran: stream key kedua dan/atau Telegram (bila sumber
    // Telegram = Hujan ASMR). Dua keluaran = tee -c copy, tetap
    // tanpa encode ulang; satu keluaran = flv langsung seperti lama.
    let tg = if bakso_telegram_ke_hujan(&b) { bakso_telegram_dest(&b) } else { None };
    let mut envs = vec![("RAIN_RTMP_SERVER".to_string(),
                     b.rain_server.trim().trim_end_matches('/').to_string()),
                    ("RAIN_STREAM_KEY".to_string(), b.rain_key.clone())];
    if let Some(d) = &tg {
        envs.push(("TG_RTMP_SERVER".to_string(),
                   d.server.trim().trim_end_matches('/').to_string()));
        envs.push(("TG_STREAM_KEY".to_string(), d.key.clone()));
    }
    let ada_hujan = !b.rain_key.is_empty();
    let plan = egress_plan_bakso(&b);
    // v1.0.124 status Hujan kedip jalan/berhenti: SEMUA keluaran
    // Hujan, termasuk tunggal (key kedua saja / Telegram saja),
    // lewat tee + fifo recovery sama seperti live utama v1.0.122.
    // Dulu keluaran tunggal FLV langsung dan tee dua keluaran
    // tanpa recover_any_error: ingest menolak/putus sesaat =
    // ffmpeg mati dalam ±2 detik, supervisor menyalakan lagi,
    // status di panel kedip jalan<->berhenti dan "sejak" reset
    // terus (screenshot Kas 27 Des 2026 19:48 WIB). Sekarang kaki
    // yang putus menyambung ulang sendiri tiap 1 detik ke
    // server+key yang sama tanpa membunuh proses Hujan.
    // Parser tee memakai | dan [ ] sebagai pemisah; key yang
    // mengandungnya akan memecah URL keluaran. Tolak terus terang
    // daripada mengirim ke alamat yang salah.
    let khusus = |k: &str| k.chars().any(|c| "|[]'\"$`\\".contains(c));
    if khusus(&b.rain_key) || tg.as_ref().map(|d| khusus(&d.key)).unwrap_or(false) {
        return Err("Stream key mengandung karakter khusus (| [ ] dan sejenisnya) sehingga Hujan ASMR tidak bisa mengirim lewat tee pemulihan; buat stream key baru di YouTube Studio/Telegram lalu tempel lagi".into());
    }
    // v1.0.133: audio Hujan di-encode ulang AAC 128k terus-
    // menerus (video tetap -c:v copy, CPU nyaris nol). Sebab
    // audio terbaca 0 di YouTube Studio (screenshot Kas
    // 20.35): AAC sunyi hanya +-2 kbps walau diset -b:a 128k.
    // v1.0.141: lapisan hujan tambahan stereo dua seed skala
    // 0,30 (rantai audio v2, mean sekitar -30 dB, max sekitar
    // -17 dB terukur lokal). Lapisan lama mono volume=0.08
    // mean -41,6 dB, 21-23 dB di bawah sumber normal, jadi
    // Kas tidak mendengar suara tambahan apa pun. Stereo dua
    // seed jelas terdengar tanpa menenggelamkan sumber;
    // limiter 0,89 menjaga puncak; apad+async menjaga paket
    // audio tidak bolong di sambungan loop/playlist.
    let keluaran = rain_keluaran_map(ada_hujan, tg.is_some(), false);
    // nice +5: live utama selalu menang CPU. -re + stream_loop +
    // -c copy: loop pra-render dikirim apa adanya, tanpa encode.
    // Playlist unggahan sudah dinormalkan saat upload; loop
    // bawaan juga -c copy. nice +5: live utama menang CPU.
    let legacy_tanpa_audio = legacy && (b.rain_source_info.contains("tanpa audio")
        || rain_probe_mp4(&rain_legacy_path(st))
            .map(|info| info.contains("tanpa audio")).unwrap_or(false));
    let ram = rain_ram_input(st, &b, aktif, legacy);
    let sumber = if let Some((input, _label, _bytes)) = &ram {
        input.clone()
    } else if aktif > 0 {
        // Playlist sumber aktif: berurutan lalu loop dari awal.
        "-stream_loop -1 -re -f concat -safe 0 -i daftar-sumber-hujan.txt".to_string()
    } else if legacy {
        "-stream_loop -1 -re -i sumber-live.mp4".to_string()
    } else {
        "-stream_loop -1 -re -i hujan-loop.mp4".to_string()
    };
    // v1.0.149: Hujan mengalah lebih dulu saat berebut uplink.
    // Di bawah 1300k video di-encode ulang ringan 540x960/20fps
    // ultrafast (nice+10 di bawah) supaya Bakso naik dari 700k;
    // tanpa Bakso tetap -c:v copy 1300k. Audio stereo AAC128k
    // tidak diturunkan, suara hujan tidak dikorbankan.
    // v1.0.194 sapaan/TTS/popup Hujan: video selalu di-encode
    // ultrafast (popup drawtext tidak bisa -c copy), ukuran
    // mengikuti planner (540x960 saat berebut, 720x1280 saat
    // Hujan sendiri), audio rantai hujan di-ducking sidechain
    // oleh TTS dari FIFO pendamping hujan_sapa.py.
    let (w, h, fps) = if plan.hujan_video_kbps >= 1300 {
        (720, 1280, 20)
    } else { (540, 960, 10) };
    let tts_idx = if legacy_tanpa_audio { 4 } else { 3 };
    let audio_in = if legacy_tanpa_audio { "[3:a]" } else { "[0:a]" };
    let rantai = rain_audio_chain_filter_input(audio_in)
        .replace(",alimiter=limit=0.89[a]", "[rainmix]");
    let filter = format!("[0:v]scale={}:{}:force_original_aspect_ratio=increase,crop={}:{},fps={},setsar=1{}[v];{}{}",
        w, h, w, h, fps, rain_popup_filter(w), rantai,
        rain_ducking_filter(tts_idx));
    let map_video = "[v]".to_string();
    let video_args = format!("-c:v libx264 -preset ultrafast -tune zerolatency -b:v {}k -maxrate {}k -bufsize {}k -pix_fmt yuv420p -bf 0 -g {} -keyint_min {} -sc_threshold 0",
        plan.hujan_video_kbps, plan.hujan_video_kbps, plan.hujan_video_kbps,
        fps * 2, fps * 2);
    let anull = if legacy_tanpa_audio {
        " -f lavfi -i anullsrc=channel_layout=stereo:sample_rate=44100"
    } else { "" };
    let masukan = format!("-fflags +genpts {} -f lavfi -i anoisesrc=color=pink:amplitude=0.9:sample_rate=44100:seed=424242 -f lavfi -i anoisesrc=color=pink:amplitude=0.9:sample_rate=44100:seed=478563{} -f s16le -ar 44100 -ac 2 -i tts-hujan.pcm -filter_complex \"{}\" -map {} -map \"[a]\" {} -c:a aac -b:a 64k -ar 44100 -ac 2 -max_muxing_queue_size 2048 -avoid_negative_ts make_zero", sumber, anull, filter, map_video, video_args);
    let cmd = rain_ffmpeg_command(&masukan, &keluaran);
    keepalive_hujan_stop(st); // satu stream key Hujan: keepalive mati dulu
    rain_sapa_start(st, &b); // pendamping FIFO dulu, ffmpeg menyusul
    let r = start_proc_env(st, &format!("app:{}", RAIN_APP),
        // stderr ffmpeg disensor: pesan error RTMP mencetak URL
        // utuh termasuk stream key ke log aplikasi.
        &cmd,
        &rain_dir(st).to_string_lossy(), &envs);
    if r.is_ok() {
        // Proses BARU benar-benar start: penanda rantai audio
        // boleh ditulis. Jalur adopsi ffmpeg lama di atas
        // return Err sebelum titik ini, tidak menandai apa pun.
        {
            let mut bb = st.bakso.lock().unwrap();
            bb.rain_started = now();
            bb.rain_audio_chain_applied = RAIN_AUDIO_CHAIN_VERSION;
        }
        bakso_save(st);
        {
            let mut h = st.rain_health.lock().unwrap();
            h.last_started_at = now();
        }
        elog(st, &format!("Hujan ASMR start proses baru: rantai audio v{}, sumber {}, video {}k per keluaran (egress terencana {}k dari anggaran {}k, Bakso prioritas), lapisan hujan stereo dua seed skala 0,30 target mean sekitar -30,3 dB, AAC 64k",
            RAIN_AUDIO_CHAIN_VERSION,
            if let Some((_i, label, _b)) = &ram { label.as_str() }
            else if aktif > 0 { "playlist unggahan (cache, tanpa normalisasi ulang)" }
            else if legacy { "sumber-live lama langsung lewat planner" }
            else { "loop bawaan" },
            plan.hujan_video_kbps, plan.terencana_kbps, plan.budget_kbps));
    } else {
        rain_sapa_stop(st);
        keepalive_hujan_start(st, &b); // anti black screen Hujan gagal start
    }
    r
}
fn rain_stop(st: &Arc<State>) -> u64 {
    let t0 = Instant::now();
    let key = format!("app:{}", RAIN_APP);
    st.supervisor_off.lock().unwrap().insert(key.clone());
    // Ambil child/adopted keluar dari lock dulu: polling status
    // tidak boleh ikut menggantung selama stop menunggu proses.
    let mut child = st.procs.lock().unwrap().remove(&key);
    let adopted = st.adopted.lock().unwrap().remove(&key);
    let mut pids: Vec<u32> = Vec::new();
    if let Some(c) = child.as_ref() { pids.push(c.id()); }
    if let Some(pid) = adopted { if !pids.contains(&pid) { pids.push(pid); } }
    for pid in rain_ffmpeg_pids() { if !pids.contains(&pid) { pids.push(pid); } }
    for pid in &pids { kill_group(*pid, "TERM"); }
    // Grace singkat terukur: ffmpeg RTMP normal mati <500ms.
    for _ in 0..25 {
        let child_done = child.as_mut().map(|c| c.try_wait().map(|v| v.is_some()).unwrap_or(true)).unwrap_or(true);
        if child_done && rain_ffmpeg_pids().is_empty() { break; }
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut sisa = rain_ffmpeg_pids();
    if let Some(c) = child.as_mut() {
        if c.try_wait().map(|v| v.is_none()).unwrap_or(false) && !sisa.contains(&c.id()) {
            sisa.push(c.id());
        }
    }
    for pid in &sisa { kill_group(*pid, "KILL"); }
    if let Some(c) = child.as_mut() {
        let _ = c.kill();
        for _ in 0..25 {
            if c.try_wait().map(|v| v.is_some()).unwrap_or(true) { break; }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    for _ in 0..25 {
        if rain_ffmpeg_pids().is_empty() { break; }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = fs::remove_file(proc_pid_path(&st.home, &key));
    rain_sapa_stop(st);
    let ms = t0.elapsed().as_millis() as u64;
    elog(st, &format!("Hujan ASMR stop selesai dalam {} ms ({} pid ditangani)", ms, pids.len()));
    ms
}
fn rain_json(st: &Arc<State>) -> String {
    let b = st.bakso.lock().unwrap().clone();
    let key = format!("app:{}", RAIN_APP);
    let running = proc_running(st, &key);
    let pid = proc_pid(st, &key);
    // Adopsi lama = proses jalan tetapi cmdline-nya bukan
    // rantai audio sekarang (warisan update, belum direstart).
    let adopsi_lama = running && pid > 0
        && !rain_cmdline_audio_chain_current(&proc_cmdline(pid));
    format!("{{\"enabled\":{},\"server\":\"{}\",\"has_key\":{},\"running\":{},\"pid\":{},\"started_at\":{},\"uptime_detik\":{},\"audio_chain_version\":{},\"audio_chain_applied\":{},\"audio_chain_adopsi_lama\":{}, {},\"source\":{}}}",
        b.rain_enabled, jesc(&b.rain_server), !b.rain_key.is_empty(),
        running, pid,
        if running { b.rain_started } else { 0 },
        if running && b.rain_started > 0 { now().saturating_sub(b.rain_started) } else { 0 },
        RAIN_AUDIO_CHAIN_VERSION, b.rain_audio_chain_applied, adopsi_lama,
        rain_action_json_fields(st), rain_source_info_json(st, &b))
}
/// v1.0.123: kartu Hujan ASMR di menu Aplikasi. Hujan jalan
/// sebagai proses app:hujan-asmr tetapi tidak pernah masuk
/// apps.tsv, jadi menu Aplikasi (yang membaca apps.tsv) tidak
/// pernah menampilkannya (bukti screenshot Kas 27 Des 2026:
/// bot-wa/live-yt1/warung-bakso ada, Hujan tidak ada). Kartu ini
/// bawaan panel: selalu tampil, tidak bisa diedit/dihapus dari
/// Aplikasi (server/key diatur di menu Stream Key), dan tidak
/// pernah memuat stream key.
fn rain_app_json_inner(enabled: bool, running: bool, pid: u32, manual_off: bool, cwd: &str) -> String {
    format!("{{\"name\":\"{}\",\"label\":\"hujan-asmr (Live kedua \u{2014} Hujan ASMR)\",\"command\":\"ffmpeg daftar putar sumber Hujan (berurutan, loop, -c copy) / loop bawaan ke stream key kedua\",\"cwd\":\"{}\",\"running\":{},\"pid\":{},\"autostart\":{},\"manual_off\":{},\"builtin\":true,\"note\":\"Live kedua bawaan panel. Server + stream key kedua diatur di menu Stream Key; key tidak ditampilkan di sini. Auto-start Hujan = rain_enabled: mengaktifkan auto-start langsung menghidupkan live kedua, mematikannya ikut menghentikan live kedua.\"}}",
        RAIN_APP, jesc(cwd), running, pid, enabled, manual_off)
}
fn rain_app_json(st: &Arc<State>) -> String {
    let enabled = st.bakso.lock().unwrap().rain_enabled;
    let mut j = rain_app_json_inner(enabled,
        proc_running(st, &format!("app:{}", RAIN_APP)),
        proc_pid(st, &format!("app:{}", RAIN_APP)),
        manual_off_contains(st, &format!("app:{}", RAIN_APP)),
        &rain_dir(st).to_string_lossy());
    j.pop();
    j.push_str(&format!(",{}}}", rain_action_json_fields(st)));
    j
}
/// v1.0.144: aksi Hujan dari request HTTP tidak boleh menjalankan
/// pekerjaan berat di thread request. Bukti Kas 27 Des 21:49 WIB:
/// Start/Restart hujan-asmr membalas "Panel tidak merespons dalam
/// 15 detik" karena rain_start dapat memigrasi/menormalkan ulang
/// sumber sunyi (ffmpeg sampai 1500 detik) dan Restart menunggu
/// stop+start sinkron, sementara UI memutus fetch pada 15 detik.
/// Sekarang request hanya memvalidasi + mengantre satu job; job
/// berjalan di thread sendiri, status/hasil akhir terlihat lewat
/// rain_json/kartu Aplikasi dan log. Supervisor diam selama job
/// berjalan supaya tidak balapan start/stop.
fn rain_action_can_start(state: &str) -> bool { state != "running" }
fn rain_action_timeout_secs(action: &str) -> u64 {
    match action {
        "source-upload" => 1800,
        "source-toggle" | "source-move" | "source-delete" | "source-clear" => 60,
        _ => 20, // start/restart/stop biasa harus cepat
    }
}
fn rain_action_timed_out(state: &str, deadline_at: u64, at: u64) -> bool {
    state == "running" && deadline_at > 0 && at >= deadline_at
}
fn rain_action_watchdog(st: &Arc<State>) -> bool {
    let mut log_msg = String::new();
    {
        let mut a = st.rain_action.lock().unwrap();
        if rain_action_timed_out(&a.state, a.deadline_at, now()) {
            let elapsed = now().saturating_sub(a.started_at);
            a.generation += 1; // worker lama tidak boleh menimpa hasil timeout
            a.state = "error".into();
            a.message = format!("Aksi Hujan '{}' melewati batas {} detik pada tahap '{}' (berjalan {} detik); job dilepas dan supervisor mengambil alih pemulihan.",
                a.action, a.timeout_secs, a.stage, elapsed);
            a.finished_at = now();
            log_msg = a.message.clone();
        }
    }
    if !log_msg.is_empty() {
        elog(st, &format!("PERINGATAN {}", log_msg));
        return true;
    }
    false
}
fn rain_action_snapshot(st: &Arc<State>) -> RainActionState {
    rain_action_watchdog(st);
    st.rain_action.lock().unwrap().clone()
}
fn rain_action_running(st: &Arc<State>) -> bool {
    rain_action_watchdog(st);
    st.rain_action.lock().unwrap().state == "running"
}
fn rain_action_set_stage(st: &Arc<State>, id: u64, generation: u64, stage: &str, message: &str) {
    let mut a = st.rain_action.lock().unwrap();
    if a.id == id && a.generation == generation && a.state == "running" {
        a.stage = stage.into();
        a.stage_started_at = now();
        a.message = message.into();
    }
}
fn rain_action_cancelled(st: &Arc<State>, id: u64, generation: u64) -> bool {
    let a = st.rain_action.lock().unwrap();
    a.id != id || a.generation != generation || a.state != "running"
}
fn rain_action_json_fields(st: &Arc<State>) -> String {
    let a = rain_action_snapshot(st);
    let elapsed = if a.started_at > 0 {
        (if a.state == "running" { now() } else if a.finished_at > 0 { a.finished_at } else { now() })
            .saturating_sub(a.started_at)
    } else { 0 };
    let stage_elapsed = if a.stage_started_at > 0 {
        (if a.state == "running" { now() } else if a.finished_at > 0 { a.finished_at } else { now() })
            .saturating_sub(a.stage_started_at)
    } else { 0 };
    let h = st.rain_health.lock().unwrap().clone();
    format!("\"action_id\":{},\"action\":\"{}\",\"action_state\":\"{}\",\"action_message\":\"{}\",\"action_stage\":\"{}\",\"action_elapsed_secs\":{},\"action_stage_elapsed_secs\":{},\"action_timeout_secs\":{},\"action_started_at\":{},\"action_finished_at\":{},\"health_fails\":{},\"health_last_reason\":\"{}\",\"health_last_exit\":\"{}\",\"health_next_attempt_at\":{},\"health_next_attempt_in_secs\":{}",
        a.id, jesc(&a.action),
        if a.state.is_empty() { "idle" } else { &a.state },
        jesc(&a.message), jesc(&a.stage), elapsed, stage_elapsed,
        a.timeout_secs, a.started_at, a.finished_at,
        h.fails, jesc(&h.last_reason), jesc(&h.last_exit),
        h.next_attempt_at, h.next_attempt_at.saturating_sub(now()))
}
fn rain_enqueue<F>(st: &Arc<State>, action: &str, queued_msg: &str, work: F)
    -> Result<(u64, String), String>
where F: FnOnce(&Arc<State>, u64, u64) -> Result<String, String> + Send + 'static {
    rain_action_watchdog(st);
    let timeout = rain_action_timeout_secs(action);
    let (id, generation) = {
        let mut a = st.rain_action.lock().unwrap();
        if !rain_action_can_start(&a.state) {
            return Err(format!("Aksi Hujan ASMR '{}' masih berjalan pada tahap '{}' ({} detik): {}. Tunggu selesai, jangan tekan lagi.",
                a.action, a.stage, now().saturating_sub(a.started_at), a.message));
        }
        a.id += 1;
        a.generation += 1;
        a.action = action.into();
        a.state = "running".into();
        a.stage = "mengantre".into();
        a.message = queued_msg.into();
        a.started_at = now();
        a.stage_started_at = a.started_at;
        a.timeout_secs = timeout;
        a.deadline_at = a.started_at + timeout;
        a.finished_at = 0;
        (a.id, a.generation)
    };
    elog(st, &format!("aksi Hujan ASMR '{}' diantre async (job {}, batas {} detik): {}", action, id, timeout, queued_msg));
    let st2 = st.clone();
    let action2 = action.to_string();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let hasil = work(&st2, id, generation);
        let (state, message) = match &hasil {
            Ok(m) => ("done", m.clone()),
            Err(e) => ("error", e.clone()),
        };
        let mut diterima = false;
        {
            let mut a = st2.rain_action.lock().unwrap();
            if a.id == id && a.generation == generation && a.state == "running" {
                a.state = state.into();
                a.stage = if state == "done" { "selesai".into() } else { "gagal".into() };
                a.message = message.clone();
                a.finished_at = now();
                diterima = true;
            }
        }
        if diterima {
            if state == "done" {
                elog(&st2, &format!("aksi Hujan ASMR '{}' selesai dalam {:.1} detik (job {}): {}", action2, t0.elapsed().as_secs_f64(), id, message));
            } else {
                elog(&st2, &format!("PERINGATAN aksi Hujan ASMR '{}' gagal dalam {:.1} detik (job {}): {}", action2, t0.elapsed().as_secs_f64(), id, message));
            }
        } else {
            elog(&st2, &format!("aksi Hujan ASMR '{}' job {} selesai terlambat sesudah timeout; hasil lama diabaikan", action2, id));
        }
    });
    Ok((id, queued_msg.to_string()))
}
fn rain_prepare_start(st: &Arc<State>) -> Result<(), String> {
    let b = st.bakso.lock().unwrap().clone();
    if let Err(e) = rain_validate(&b) {
        st.bakso.lock().unwrap().rain_enabled = false;
        bakso_save(st);
        return Err(e);
    }
    manual_off_set(st, &format!("app:{}", RAIN_APP), false);
    st.bakso.lock().unwrap().rain_enabled = true;
    bakso_save(st);
    Ok(())
}
fn rain_enqueue_start(st: &Arc<State>, source: &str) -> Result<(u64, String), String> {
    if rain_action_running(st) {
        let a = rain_action_snapshot(st);
        return Err(format!("Aksi Hujan ASMR '{}' masih berjalan pada tahap '{}': {}.", a.action, a.stage, a.message));
    }
    rain_prepare_start(st)?;
    // Start manual memutus circuit breaker dan mencoba segera.
    rain_health_reset(st, "Start manual");
    let source = source.to_string();
    rain_enqueue(st, "start", "Start Hujan ASMR: memeriksa sumber dari cache.", move |st, id, gen| {
        rain_action_set_stage(st, id, gen, "memeriksa sumber", "Start Hujan ASMR: memeriksa sumber dari cache, tanpa normalisasi ulang.");
        if rain_action_cancelled(st, id, gen) { return Err("job Start Hujan dibatalkan timeout".into()); }
        rain_action_set_stage(st, id, gen, "memulai ffmpeg", "Start Hujan ASMR: memulai ffmpeg.");
        match rain_start(st) {
            Ok(()) => Ok(format!("Live kedua Hujan ASMR jalan ({}).", source)),
            Err(e) if e.contains("sudah jalan") => Ok("Hujan ASMR sudah jalan (satu instance).".into()),
            Err(e) => {
                st.bakso.lock().unwrap().rain_enabled = false;
                bakso_save(st);
                Err(e)
            }
        }
    })
}
fn rain_enqueue_restart(st: &Arc<State>, source: &str, repair_silent: bool)
    -> Result<(u64, String), String> {
    rain_enqueue_restart_inner(st, source, repair_silent, true)
}
fn rain_enqueue_restart_inner(st: &Arc<State>, source: &str, repair_silent: bool,
                              reset_health: bool)
    -> Result<(u64, String), String> {
    if rain_action_running(st) {
        let a = rain_action_snapshot(st);
        return Err(format!("Aksi Hujan ASMR '{}' masih berjalan pada tahap '{}': {}.", a.action, a.stage, a.message));
    }
    rain_prepare_start(st)?;
    // Restart manual memutus backoff/circuit breaker; restart
    // internal supervisor tidak ikut mereset hitungan crash.
    if reset_health { rain_health_reset(st, "Restart manual"); }
    let source = source.to_string();
    rain_enqueue(st, "restart", "Restart Hujan ASMR: menghentikan proses lama.", move |st, id, gen| {
        let t0 = Instant::now();
        rain_action_set_stage(st, id, gen, "menghentikan proses lama", "Restart Hujan ASMR: menghentikan proses lama.");
        let stop_ms = rain_stop(st);
        if rain_action_cancelled(st, id, gen) { return Err("job Restart Hujan dibatalkan timeout sesudah stop".into()); }
        // repair_silent tidak lagi menormalisasi: rantai audio live
        // sudah mencampur hujan stereo ke sumber sunyi.
        let _ = repair_silent;
        rain_action_set_stage(st, id, gen, "memeriksa sumber", "Restart Hujan ASMR: sumber valid dari cache, tanpa probe/normalisasi ulang.");
        rain_action_set_stage(st, id, gen, "memulai ffmpeg", "Restart Hujan ASMR: memulai ffmpeg baru.");
        match rain_start(st) {
            Ok(()) => Ok(format!("Live kedua Hujan ASMR direstart dan jalan ({}) dalam {:.1} detik (stop {} ms).",
                source, t0.elapsed().as_secs_f64(), stop_ms)),
            Err(e) if e.contains("sudah jalan") => Ok("Hujan ASMR sudah jalan (satu instance).".into()),
            Err(e) => Err(format!("Hujan ASMR belum jalan lagi: {}; supervisor mencoba lagi dengan backoff.", e)),
        }
    })
}
fn rain_enqueue_stop(st: &Arc<State>, clear_key: bool, source: &str)
    -> Result<(u64, String), String> {
    if rain_action_running(st) {
        let a = rain_action_snapshot(st);
        return Err(format!("Aksi Hujan ASMR '{}' masih berjalan pada tahap '{}': {}.", a.action, a.stage, a.message));
    }
    // Niat berhenti dicatat SEBELUM job jalan: supervisor tidak
    // boleh menghidupkan lagi di tengah stop async.
    st.bakso.lock().unwrap().rain_enabled = false;
    bakso_save(st);
    manual_off_set(st, &format!("app:{}", RAIN_APP), true);
    let source = source.to_string();
    rain_enqueue(st, if clear_key { "clear" } else { "stop" },
        "Stop Hujan ASMR: menghentikan proses.", move |st, id, gen| {
        rain_action_set_stage(st, id, gen, "menghentikan proses", "Stop Hujan ASMR: menghentikan proses.");
        let stop_ms = rain_stop(st);
        if clear_key {
            let mut b = st.bakso.lock().unwrap();
            b.rain_enabled = false;
            b.rain_key.clear();
            b.rain_name.clear();
            drop(b);
            bakso_save(st);
            Ok(format!("Stream key kedua dihapus dan Hujan ASMR berhenti ({}, stop {} ms).", source, stop_ms))
        } else {
            Ok(format!("Hujan ASMR berhenti ({}, stop {} ms). Live utama tetap jalan.", source, stop_ms))
        }
    })
}

fn rain_restart_after_source_change(st: &Arc<State>, msg: &mut String) {
    if proc_running(st, &format!("app:{}", RAIN_APP)) {
        rain_stop(st);
        match rain_start(st) {
            Ok(()) => msg.push_str(" Live kedua direstart sekali."),
            Err(e) => msg.push_str(&format!(" Live kedua belum jalan lagi: {}; supervisor mencoba lagi otomatis.", e)),
        }
    }
}
fn rain_source_upload_op(st: &Arc<State>, safe: String, body: Vec<u8>) -> Result<String, String> {
    rain_sources_migrate(st)?;
    if st.bakso.lock().unwrap().rain_sources.len() >= 20 {
        return Err("Daftar sumber Hujan sudah 20 video; hapus yang tidak dipakai dulu".into());
    }
    let dir = rain_dir(st);
    ensure_dir(&dir)?;
    let tmp = dir.join(format!(".unggahan.tmp-{}-{}.mp4", std::process::id(), now()));
    fs::write(&tmp, &body).map_err(|e| format!("gagal menyimpan unggahan: {}", e))?;
    let hasil = (|| {
        let info = rain_probe_mp4(&tmp)?;
        let new_id = st.bakso.lock().unwrap().rain_sources.iter()
            .map(|r| r.id).max().unwrap_or(0) + 1;
        let ada_audio = !info.contains("tanpa audio");
        rain_normalize(&tmp, &rain_source_file(st, new_id), ada_audio)?;
        let no = {
            let mut b = st.bakso.lock().unwrap();
            b.rain_sources.push(RainSource { id: new_id, name: safe.clone(),
                info: info.clone(), enabled: true });
            b.rain_sources.len()
        };
        bakso_save(st);
        let mut msg = format!("Sumber {} terpasang: {} ({}). Diputar berurutan dalam daftar putar Hujan lalu loop.", no, safe, info);
        rain_restart_after_source_change(st, &mut msg);
        elog(st, &format!("sumber Hujan {} diunggah: {} ({})", no, safe, info));
        Ok(msg)
    })();
    let _ = fs::remove_file(&tmp);
    hasil
}
fn rain_source_toggle_op(st: &Arc<State>, id: u64, enabled: bool) -> Result<String, String> {
    rain_sources_migrate(st)?;
    let sebelum: Vec<u64> = rain_sources_enabled(&st.bakso.lock().unwrap())
        .iter().map(|r| r.id).collect();
    let hasil = {
        let mut b = st.bakso.lock().unwrap();
        match b.rain_sources.iter().position(|r| r.id == id) {
            Some(i) => { b.rain_sources[i].enabled = enabled;
                Some((i + 1, b.rain_sources[i].name.clone())) }
            None => None,
        }
    };
    let Some((no, nama)) = hasil else {
        return Err("Sumber Hujan itu tidak ditemukan".into());
    };
    bakso_save(st);
    let sesudah: Vec<u64> = rain_sources_enabled(&st.bakso.lock().unwrap())
        .iter().map(|r| r.id).collect();
    let mut msg = if enabled {
        format!("Sumber {} ({}) diaktifkan; ikut diputar berurutan.", no, nama)
    } else if sesudah.is_empty() {
        format!("Sumber {} ({}) dinonaktifkan. Semua sumber nonaktif, live kedua memakai loop Hujan ASMR bawaan.", no, nama)
    } else {
        format!("Sumber {} ({}) dinonaktifkan; dilewati dalam daftar putar.", no, nama)
    };
    if sebelum != sesudah { rain_restart_after_source_change(st, &mut msg); }
    Ok(msg)
}
fn rain_source_move_op(st: &Arc<State>, id: u64, naik: bool) -> Result<String, String> {
    rain_sources_migrate(st)?;
    let sebelum: Vec<u64> = rain_sources_enabled(&st.bakso.lock().unwrap())
        .iter().map(|r| r.id).collect();
    let hasil = {
        let mut b = st.bakso.lock().unwrap();
        match b.rain_sources.iter().position(|r| r.id == id) {
            Some(i) => {
                let j = if naik { i.checked_sub(1) }
                    else if i + 1 < b.rain_sources.len() { Some(i + 1) } else { None };
                match j {
                    Some(j) => { b.rain_sources.swap(i, j);
                        Some((j + 1, b.rain_sources[j].name.clone())) }
                    None => Some((i + 1, b.rain_sources[i].name.clone())),
                }
            }
            None => None,
        }
    };
    let Some((no, nama)) = hasil else {
        return Err("Sumber Hujan itu tidak ditemukan".into());
    };
    bakso_save(st);
    let sesudah: Vec<u64> = rain_sources_enabled(&st.bakso.lock().unwrap())
        .iter().map(|r| r.id).collect();
    let mut msg = format!("{} sekarang sumber {}.", nama, no);
    if sebelum != sesudah { rain_restart_after_source_change(st, &mut msg); }
    Ok(msg)
}
fn rain_source_delete_op(st: &Arc<State>, id: u64) -> Result<String, String> {
    rain_sources_migrate(st)?;
    let target = st.bakso.lock().unwrap().rain_sources.iter()
        .find(|r| r.id == id).cloned();
    let Some(target) = target else {
        return Err("Sumber Hujan itu tidak ditemukan".into());
    };
    let was_running = proc_running(st, &format!("app:{}", RAIN_APP));
    if was_running && target.enabled { rain_stop(st); }
    let _ = fs::remove_file(rain_source_file(st, id));
    st.bakso.lock().unwrap().rain_sources.retain(|r| r.id != id);
    bakso_save(st);
    let mut msg = format!("Sumber {} dihapus dari daftar putar Hujan.", target.name);
    if was_running && target.enabled {
        match rain_start(st) {
            Ok(()) => msg.push_str(" Live kedua direstart sekali."),
            Err(e) => msg.push_str(&format!(" Live kedua belum jalan lagi: {}; supervisor mencoba lagi otomatis.", e)),
        }
    }
    Ok(msg)
}
fn rain_source_clear_op(st: &Arc<State>) -> Result<String, String> {
    let was_running = proc_running(st, &format!("app:{}", RAIN_APP));
    if was_running { rain_stop(st); }
    let ids: Vec<u64> = st.bakso.lock().unwrap().rain_sources.iter()
        .map(|r| r.id).collect();
    for id in ids { let _ = fs::remove_file(rain_source_file(st, id)); }
    let _ = fs::remove_file(rain_legacy_path(st));
    {
        let mut b = st.bakso.lock().unwrap();
        b.rain_sources.clear();
        b.rain_source_name.clear();
        b.rain_source_info.clear();
    }
    bakso_save(st);
    let mut msg = "Semua sumber MP4 dihapus; live kedua kembali memakai loop Hujan ASMR bawaan.".to_string();
    if was_running {
        match rain_start(st) {
            Ok(()) => msg.push_str(" Live kedua direstart sekali."),
            Err(e) => msg.push_str(&format!(" Live kedua belum jalan lagi: {}; supervisor mencoba lagi otomatis.", e)),
        }
    }
    Ok(msg)
}
/// Keputusan supervisor Hujan (v1.0.138). Dipisah sebagai fungsi
/// murni supaya regresi log Kas 27 Des 21:26 WIB bisa diuji:
/// pid adopsi mati tetapi tidak ada log restart/alasan. Supervisor
/// wajib membedakan mati karena rain_enabled=0, Stop manual,
/// ffmpeg lama masih hidup, atau benar-benar harus start lagi.
#[derive(Debug, PartialEq, Eq)]
enum RainRestartDecision { Start, AdoptExisting(u32), Blocked(&'static str) }
fn rain_restart_decision(enabled: bool, manual_off: bool, running: bool,
                         ffmpeg_pids: &[u32]) -> RainRestartDecision {
    if running { return RainRestartDecision::Blocked("proses Hujan masih jalan"); }
    if !enabled { return RainRestartDecision::Blocked("rain_enabled=0"); }
    if manual_off { return RainRestartDecision::Blocked("manual_off=1 (Stop manual)"); }
    if let Some(pid) = ffmpeg_pids.first() {
        return RainRestartDecision::AdoptExisting(*pid);
    }
    RainRestartDecision::Start
}
/// Supervisor live kedua: rain_enabled=1 = harus jalan terus
/// (hidup lagi sesudah crash/putus RTMP/update panel/sandbox),
/// rain_enabled=0 = harus mati. Backoff supaya key salah/ingest
/// menolak tidak jadi loop restart membakar CPU/log.

/// v1.0.156 histeresis Hujan: pause hanya buruk >=30 detik,
/// lanjut hanya sehat >=180 detik dan pause minimum 300 detik
/// (v1.0.177: log Kas Hujan start lalu pause lagi ~40 detik
/// berulang, tiap start encode merebut CPU Bakso).
/// Denyut hilang (None) = tidak tahu: keadaan dipertahankan,
/// tidak start. Unik rendah hanya buruk bila dikuatkan
/// speed/write (pelajaran v1.0.151).
#[derive(Clone, Copy, PartialEq, Debug)]
enum RainHystAction { None, Pause, Resume }
#[derive(Clone, Default)]
struct RainHysteresis { paused: bool, bad_since: Option<u64>,
    good_since: Option<u64>, paused_at: u64 }
fn rain_health_class(speed: f64, write: f64, unik: f64) -> i8 {
    // 1 buruk, -1 sehat, 0 netral
    let unik_buruk = unik >= 0.0 && unik < 17.0 && (speed < 0.95 || write > 160.0);
    if speed < 0.9 || write > 160.0 || unik_buruk { return 1; }
    if speed >= 0.95 && write <= 160.0 && (unik < 0.0 || unik >= 17.0) { return -1; }
    0
}
impl RainHysteresis {
    fn update(&mut self, now_s: u64, health: Option<(f64, f64, f64)>) -> RainHystAction {
        let Some((speed, write, unik)) = health else {
            self.bad_since = None; self.good_since = None;
            return RainHystAction::None;
        };
        match rain_health_class(speed, write, unik) {
            1 => {
                self.good_since = None;
                let since = *self.bad_since.get_or_insert(now_s);
                if !self.paused && now_s.saturating_sub(since) >= 30 {
                    self.paused = true; self.paused_at = now_s;
                    return RainHystAction::Pause;
                }
            }
            -1 => {
                self.bad_since = None;
                let since = *self.good_since.get_or_insert(now_s);
                if self.paused && now_s.saturating_sub(since) >= 180
                    && now_s.saturating_sub(self.paused_at) >= 300 {
                    self.paused = false; self.good_since = None;
                    return RainHystAction::Resume;
                }
            }
            _ => { self.bad_since = None; self.good_since = None; }
        }
        RainHystAction::None
    }
}
fn rain_supervisor(st: Arc<State>) {
    let mut pertama = true;
    let mut alasan_tercatat = String::new();
    let mut pernah_jalan = false;
    let mut was_running = false;
    let mut observed_started_at: u64 = 0;
    let mut planner_restart_pid: u32 = 0;
    let mut rain_hyst = RainHysteresis::default();
    loop {
        if pertama { pertama = false; } else {
            // v1.0.153 CPU seminim mungkin: supervisor 5 detik.
            std::thread::sleep(Duration::from_secs(5));
        }
        rain_action_watchdog(&st);
        let b = st.bakso.lock().unwrap().clone();
        let key = format!("app:{}", RAIN_APP);
        let running = proc_running(&st, &key);
        let manual_off = manual_off_contains(&st, &key);
        if running { pernah_jalan = true; }
        // Job manual/internal memegang stop/start: supervisor diam,
        // kematian karena restart manual tidak dihitung crash.
        if rain_action_running(&st) {
            was_running = running;
            if running && observed_started_at == 0 { observed_started_at = now(); }
            continue;
        }
        if !b.rain_enabled || manual_off {
            keepalive_hujan_stop(&st); // stop manual/nonaktif = tanpa keepalive
            if running || !rain_ffmpeg_pids().is_empty() {
                elog(&st, &format!("Hujan ASMR dimatikan (rain_enabled={}, manual_off={}), proses dihentikan",
                    b.rain_enabled as u8, manual_off as u8));
                rain_stop(&st);
            } else if pernah_jalan {
                let alasan = if manual_off { "manual_off=1 (Stop manual)" } else { "rain_enabled=0" };
                if alasan_tercatat != alasan {
                    elog(&st, &format!("Hujan ASMR tidak direstart otomatis: {}", alasan));
                    alasan_tercatat = alasan.into();
                }
            }
            was_running = false;
            observed_started_at = 0;
            continue;
        }
        // v1.0.156 histeresis: tidak berputar pause/start tiap
        // sampel; denyut hilang mempertahankan keadaan.
        let health = bakso_egress_health(&st).map(|(sp, wr, un, _)| (sp, wr, un));
        match rain_hyst.update(now(), health) {
            RainHystAction::Pause => {
                let (sp, wr, un) = health.unwrap_or((0.0, 0.0, -1.0));
                elog(&st, &format!("mode darurat CPU anti-lag: Hujan ASMR dipause (Bakso buruk >=30 detik: speed {:.2}x write_max {:.0}ms unik {:.1}/dtk); lanjut sesudah sehat >=180 detik dan pause >=300 detik", sp, wr, un));
                if running { rain_stop(&st); }
            }
            RainHystAction::Resume => {
                let (sp, wr, un) = health.unwrap_or((0.0, 0.0, -1.0));
                elog(&st, &format!("mode darurat CPU anti-lag: Hujan ASMR dilanjut (Bakso sehat >=180 detik: speed {:.2}x write_max {:.0}ms unik {:.1}/dtk)", sp, wr, un));
            }
            RainHystAction::None => {}
        }
        if rain_hyst.paused {
            // Pause darurat CPU menang: keepalive tidak boleh
            // mengembalikan beban egress/CPU Hujan diam-diam.
            keepalive_hujan_stop(&st);
            if running { rain_stop(&st); }
            was_running = false;
            observed_started_at = 0;
            continue;
        }
        if running {
            if !was_running {
                let h = st.rain_health.lock().unwrap().clone();
                observed_started_at = if h.last_started_at > 0
                    && now().saturating_sub(h.last_started_at) < 3600 {
                    h.last_started_at
                } else { now() };
            }
            was_running = true;
            alasan_tercatat.clear();
            let uptime = now().saturating_sub(observed_started_at);
            if uptime >= 60 {
                let mut h = st.rain_health.lock().unwrap();
                if h.fails > 0 || h.next_attempt_at > 0 {
                    elog(&st, "Hujan ASMR stabil 60 detik; circuit breaker direset");
                }
                h.fails = 0; h.next_attempt_at = 0;
            }
            let pid_jalan = proc_pid(&st, &key);
            let cmd = if pid_jalan > 0 { proc_cmdline(pid_jalan) } else { String::new() };
            let plan = egress_plan_bakso(&b);
            let planner_current = rain_cmdline_planner_current(&cmd, plan.hujan_video_kbps);
            let cmdline_current = if pid_jalan > 0 {
                Some(rain_cmdline_audio_chain_current(&cmd))
            } else { None };
            let rantai_lama = rain_audio_chain_restart_needed(
                b.rain_enabled, manual_off, running,
                b.rain_audio_chain_applied, cmdline_current);
            if cmdline_current == Some(true) && planner_current
                && b.rain_audio_chain_applied != RAIN_AUDIO_CHAIN_VERSION {
                st.bakso.lock().unwrap().rain_audio_chain_applied = RAIN_AUDIO_CHAIN_VERSION;
                bakso_save(&st);
            }
            // Proses adopsi lama (-c copy/anullsrc/source-live
            // 1300k) melewati planner 550k/700k dan rantai audio:
            // restart sekali per pid ke perintah sekarang.
            if rantai_lama && pid_jalan > 0
                && planner_restart_pid != pid_jalan {
                planner_restart_pid = pid_jalan;
                elog(&st, &format!("proses Hujan pid {} masih perintah lama/melewati planner (target video {}k); direstart sekali ke perintah sekarang",
                    pid_jalan, plan.hujan_video_kbps));
                match rain_enqueue_restart_inner(&st, "perintah Hujan lama diganti planner sekarang", false, false) {
                    Ok(_) => {}
                    Err(e) => elog(&st, &format!("restart planner Hujan belum diantre: {}", e)),
                }
                continue;
            }
            // Pendamping sapaan mati sendiri: hidupkan lagi tanpa
            // merestart live Hujan.
            if !proc_running(&st, &format!("app:{}", RAIN_SAPA_APP))
                && rain_sapa_pids().is_empty() {
                rain_sapa_start(&st, &b);
            }
            // Duplikat ffmpeg berebut key: sisakan tertua.
            let mut pids = rain_ffmpeg_pids();
            pids.sort_by_key(|pid| proc_starttime(*pid).parse::<u64>().unwrap_or(u64::MAX));
            if pids.len() > 1 {
                for pid in &pids[1..] {
                    elog(&st, &format!("watchdog: ffmpeg Hujan ASMR duplikat pid {} dibunuh (satu instance)", pid));
                    kill_group(*pid, "TERM");
                }
            }
            continue;
        }
        // Transisi jalan -> mati di luar job manual = crash,
        // termasuk proses hasil Restart manual yang mati 4 detik.
        if was_running {
            let uptime = now().saturating_sub(observed_started_at);
            let exit = st.rain_health.lock().unwrap().last_exit.clone();
            let log = rain_log_tail(&st, 12000);
            let (fails, jeda, reason) = rain_health_record_death(&st, uptime, &exit, &log);
            if jeda > 0 {
                elog(&st, &format!("PERINGATAN Hujan ASMR crash-loop: mati sesudah {} detik ({}x berturut): {}. Circuit breaker: percobaan berikutnya {} detik lagi; Restart manual memutus backoff dan mencoba segera.",
                    uptime, fails, reason, jeda));
                alasan_tercatat = format!("circuit breaker {} detik: {}", jeda, reason);
            } else {
                elog(&st, &format!("Hujan ASMR mati sesudah {} detik: {}; restart otomatis sekarang", uptime, reason));
            }
            was_running = false;
            observed_started_at = 0;
        }
        let ffmpeg_pids = rain_ffmpeg_pids();
        match rain_restart_decision(b.rain_enabled, manual_off, running, &ffmpeg_pids) {
            RainRestartDecision::Blocked(alasan) => {
                if alasan_tercatat != alasan {
                    elog(&st, &format!("Hujan ASMR tidak direstart otomatis: {}", alasan));
                    alasan_tercatat = alasan.into();
                }
                continue;
            }
            RainRestartDecision::AdoptExisting(pid) => {
                let cmd = proc_cmdline(pid);
                let plan = egress_plan_bakso(&b);
                if !rain_cmdline_audio_chain_current(&cmd) {
                    elog(&st, &format!("ffmpeg Hujan adopsi lama pid {} rantai audio lama; dihentikan lalu distart perintah sekarang", pid));
                    rain_stop(&st);
                    // Jatuh ke start di bawah pada putaran ini.
                } else {
                    // v1.0.152: beda bitrate planner saja BUKAN alasan
                    // membunuh Hujan adopsi saat panel restart;
                    // planner berlaku pada start berikutnya.
                    let alasan = format!("ffmpeg Hujan lama masih terdeteksi pid {}; diadopsi, tidak start dobel", pid);
                    if alasan_tercatat != alasan {
                        elog(&st, &format!("Hujan ASMR tidak distart ulang: {}", alasan));
                        alasan_tercatat = alasan;
                    }
                    match rain_start(&st) {
                        Err(e) if e.contains("sudah jalan") => {
                            was_running = true;
                            observed_started_at = now();
                        }
                        Err(e) => elog(&st, &format!("PERINGATAN Hujan ASMR gagal mengadopsi ffmpeg lama pid {}: {}", pid, e)),
                        Ok(()) => {
                            was_running = true;
                            observed_started_at = now();
                            alasan_tercatat.clear();
                        }
                    }
                    continue;
                }
            }
            RainRestartDecision::Start => {}
        }
        let health = st.rain_health.lock().unwrap().clone();
        if health.next_attempt_at > now() {
            let sisa = health.next_attempt_at - now();
            let alasan = format!("circuit breaker Hujan: {} ({}x crash); percobaan berikutnya {} detik lagi",
                health.last_reason, health.fails, sisa);
            if alasan_tercatat != alasan {
                elog(&st, &alasan);
                alasan_tercatat = alasan;
            }
            keepalive_hujan_start(&st, &b); // poster selama jeda circuit breaker
            continue;
        }
        elog(&st, "supervisor Hujan ASMR: rain_enabled=1, manual_off=0, proses mati; restart otomatis sekarang");
        match rain_start(&st) {
            Ok(()) => {
                elog(&st, "live kedua Hujan ASMR jalan dengan perintah planner sekarang");
                was_running = true;
                observed_started_at = now();
                alasan_tercatat.clear();
                pernah_jalan = true;
            }
            Err(e) if e.contains("sudah jalan") => {
                if alasan_tercatat != e {
                    elog(&st, &format!("Hujan ASMR tidak distart ulang: {}", e));
                    alasan_tercatat = e;
                }
                was_running = true;
                observed_started_at = now();
            }
            Err(e) => {
                let (fails, jeda, reason) = rain_health_record_death(&st, 0, "", &e);
                elog(&st, &format!("PERINGATAN Hujan ASMR gagal start ({}x): {}; circuit breaker percobaan berikutnya {} detik lagi", fails, reason, jeda));
                alasan_tercatat = format!("gagal start: {}", reason);
            }
        }
    }
}

// ---------- Webhook donasi Saweria ----------
// Saweria POST JSON donasi ke /webhook/saweria dengan header
// Saweria-Callback-Signature = HMAC-SHA256(stream key Saweria,
// version+id+amount_raw+donator_name+donator_email). Token yang Kas
// isi di panel adalah stream key Saweria itu; tersimpan di bakso.conf
// mode 600, tidak pernah ditampilkan lagi / masuk log.
fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 { k[..32].copy_from_slice(&sha256(key)); }
    else { k[..key.len()].copy_from_slice(key); }
    let mut inner: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    inner.extend_from_slice(msg);
    let ih = sha256(&inner);
    let mut outer: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    outer.extend_from_slice(&ih);
    sha256(&outer)
}
fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() { return false; }
    let mut d = 0u8;
    for i in 0..a.len() { d |= a[i] ^ b[i]; }
    d == 0
}
/// Ambil field string JSON sederhana ("k":"v" dengan escape dasar).
fn json_str(body: &str, key: &str) -> String {
    let pat = format!("\"{}\"", key);
    let Some(mut i) = body.find(&pat) else { return String::new() };
    i += pat.len();
    let rest = &body[i..];
    let Some(c) = rest.find(':') else { return String::new() };
    let rest = rest[c + 1..].trim_start();
    if !rest.starts_with('"') { return String::new(); }
    let mut out = String::new();
    let mut chars = rest[1..].chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => break,
            '\\' => match chars.next() {
                Some('n') => out.push('\n'), Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('u') => {
                    let h: String = chars.by_ref().take(4).collect();
                    if let Some(c) = u32::from_str_radix(&h, 16).ok().and_then(char::from_u32) {
                        out.push(c);
                    }
                }
                Some(other) => out.push(other), None => break,
            },
            c => out.push(c),
        }
    }
    out
}
fn json_num(body: &str, key: &str) -> i64 {
    let pat = format!("\"{}\"", key);
    let Some(mut i) = body.find(&pat) else { return 0 };
    i += pat.len();
    let rest = &body[i..];
    let Some(c) = rest.find(':') else { return 0 };
    let rest = rest[c + 1..].trim_start();
    if rest.starts_with('"') { return json_str(body, key).parse().unwrap_or(0); }
    let num: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
    num.parse().unwrap_or(0)
}
fn bakso_send_event(body: &str) -> Result<(), String> {
    let req = format!("POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                      body.len(), body);
    let addr = "127.0.0.1:8765".parse().unwrap();
    let mut c = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|_| "Warung Bakso belum siap menerima event".to_string())?;
    let _ = c.set_read_timeout(Some(Duration::from_secs(3)));
    c.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut resp = String::new();
    let _ = c.read_to_string(&mut resp);
    if resp.contains("\"ok\":true") { Ok(()) }
    else { Err("aplikasi tidak menjawab event".into()) }
}
// Mode Uji Ramai otomatis sekali sesudah update (v1.0.62): penanda
// versi terakhir yang sudah dihidupkan otomatis disimpan persisten,
// jadi restart panel/game/sandbox TIDAK mengulanginya, dan Kas yang
// menekan Matikan Uji Ramai tidak dilawan supervisor. Versi panel
// berikutnya (penanda != VERSION) menghidupkannya sekali lagi.
fn bakso_uji_auto_path(st: &Arc<State>) -> PathBuf { st.home.join("bakso-uji-auto.conf") }
fn bakso_uji_auto_done(st: &Arc<State>) -> bool {
    fs::read_to_string(bakso_uji_auto_path(st))
        .map(|t| t.trim() == VERSION).unwrap_or(false)
}
fn bakso_uji_auto_mark(st: &Arc<State>) -> Result<(), String> {
    let path = bakso_uji_auto_path(st);
    let tmp = st.home.join(format!(".bakso-uji-auto.tmp-{}", std::process::id()));
    let r = fs::write(&tmp, format!("{}\n", VERSION))
        .and_then(|_| fs::rename(&tmp, &path));
    if r.is_err() { let _ = fs::remove_file(&tmp); }
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)); }
    r.map_err(|e| e.to_string())
}
fn bakso_uji_apply(st: &Arc<State>, on: bool, log_msg: &str) -> Result<(), String> {
    // Payload juga membawa name/text Panel supaya handler game lama
    // (sebelum hot-reload selesai) tetap meneruskannya sebagai event
    // yang dikenali scene baru.
    let event = if on {
        "{\"kind\":\"uji_ramai\",\"on\":true,\"name\":\"Panel\",\"text\":\"uji ramai on\"}"
    } else {
        "{\"kind\":\"uji_ramai\",\"on\":false,\"name\":\"Panel\",\"text\":\"uji ramai off\"}"
    };
    if proc_running(st, &format!("app:{}", BAKSO_APP)) {
        bakso_send_event(event)?;
    } else if on {
        return Err("Warung Bakso belum jalan. Tekan Start dulu, baru Uji Ramai.".into());
    }
    *st.bakso_uji_until.lock().unwrap() = if on { now() + 600 } else { 0 };
    elog(st, log_msg);
    Ok(())
}

// ---------- Pratinjau stream langsung (panel + publik /live) ----------
// Game menyediakan JPEG kecil 288x512 di 127.0.0.1:8765/preview.jpg
// (hanya localhost). Panel meneruskannya sebagai MJPEG ~4fps:
// - /api/bakso/preview.mjpg  (login panel)
// - /live + /live/stream.mjpg (publik tanpa login, hanya gambar)
// Aman: tidak ada kontrol/API di halaman publik, stream key tidak
// pernah keluar, penonton dibatasi supaya bandwidth sandbox tidak
// habis dan live YouTube/TikTok tidak ikut buffering.
const PREVIEW_MAX_VIEWERS: usize = 6;
fn bakso_preview_frame() -> Option<Vec<u8>> {
    let addr = "127.0.0.1:8765".parse().unwrap();
    let mut c = TcpStream::connect_timeout(&addr, Duration::from_millis(900)).ok()?;
    let _ = c.set_read_timeout(Some(Duration::from_millis(900)));
    let _ = c.set_write_timeout(Some(Duration::from_millis(900)));
    c.write_all(b"GET /preview.jpg HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").ok()?;
    let mut raw = Vec::new();
    let mut tmp = [0u8; 16384];
    loop {
        match c.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&tmp[..n]);
                if raw.len() > 600_000 { return None; }
            }
            Err(_) => break,
        }
    }
    let pos = raw.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    let head = String::from_utf8_lossy(&raw[..pos]).to_lowercase();
    if !head.contains(" 200") || !head.contains("image/jpeg") { return None; }
    let body = raw[pos..].to_vec();
    // Validasi JPEG (SOI/EOI) supaya respons aneh tidak diteruskan.
    if body.len() < 100 || body[0] != 0xFF || body[1] != 0xD8 { return None; }
    Some(body)
}
fn bakso_chat_status() -> String {
    // Status pembaca chat dari game (localhost): video, pembaca
    // sehat, polling/pesan terakhir, error terakhir. Kegagalan chat
    // di sandbox harus terlihat di panel, bukan diam.
    let addr = "127.0.0.1:8765".parse().unwrap();
    let Ok(mut c) = TcpStream::connect_timeout(&addr, Duration::from_millis(700)) else { return "null".into() };
    let _ = c.set_read_timeout(Some(Duration::from_millis(700)));
    if c.write_all(b"GET /chat-status.json HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").is_err() { return "null".into(); }
    let mut raw = Vec::new(); let mut tmp = [0u8; 8192];
    loop { match c.read(&mut tmp) { Ok(0) => break, Ok(n) => { raw.extend_from_slice(&tmp[..n]); if raw.len() > 65536 { return "null".into(); } } Err(_) => break } }
    let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") else { return "null".into() };
    let body = String::from_utf8_lossy(&raw[pos + 4..]).trim().to_string();
    if body.starts_with('{') && body.ends_with('}') && body.contains("\"video_id\"") { body } else { "null".into() }
}
struct PreviewGuard(Arc<State>);
impl Drop for PreviewGuard {
    fn drop(&mut self) {
        let mut v = self.0.preview_viewers.lock().unwrap();
        *v = v.saturating_sub(1);
    }
}
fn handle_bakso_preview(st: &Arc<State>, stream: &mut TcpStream, interval_ms: u64) {
    // Batas penonton bersamaan: pratinjau tidak boleh menghabiskan
    // bandwidth/CPU sandbox sampai live utama buffering.
    {
        let mut v = st.preview_viewers.lock().unwrap();
        if *v >= PREVIEW_MAX_VIEWERS {
            respond(stream, 503, "text/plain; charset=utf-8",
                "Pratinjau sedang penuh, coba lagi sebentar lagi.".as_bytes(),
                "Cache-Control: no-store\r\nRetry-After: 10\r\n");
            return;
        }
        *v += 1;
    }
    let _guard = PreviewGuard(st.clone());
    let first = match bakso_preview_frame() {
        Some(f) => f,
        None => {
            respond(stream, 503, "text/plain; charset=utf-8",
                "Warung Bakso belum jalan / pratinjau belum siap.".as_bytes(),
                "Cache-Control: no-store\r\nRetry-After: 5\r\n");
            return;
        }
    };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_nodelay(true); // frame langsung terkirim, tanpa Nagle
    let head = "HTTP/1.1 200 OK\r\nContent-Type: multipart/x-mixed-replace; boundary=baksoframe\r\nCache-Control: no-store, no-cache, must-revalidate\r\nPragma: no-cache\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n\r\n";
    if stream.write_all(head.as_bytes()).is_err() { return; }
    let mut frame = first;
    let mut misses = 0;
    loop {
        let part_head = format!("--baksoframe\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n", frame.len());
        if stream.write_all(part_head.as_bytes()).is_err()
            || stream.write_all(&frame).is_err()
            || stream.write_all(b"\r\n").is_err()
            || stream.flush().is_err() {
            return; // penonton pergi
        }
        std::thread::sleep(Duration::from_millis(interval_ms));
        match bakso_preview_frame() {
            Some(f) => { frame = f; misses = 0; }
            None => {
                misses += 1;
                if misses > (10000 / interval_ms.max(50)) as u32 { return; } // game mati >10 dtk
                std::thread::sleep(Duration::from_millis(interval_ms));
            }
        }
    }
}
fn public_handle(v: &str) -> String {
    // Handle publik saja untuk tautan; karakter lain dibuang.
    v.trim().trim_start_matches('@').chars()
        .filter(|c| c.is_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .take(40).collect()
}
// ---------- Live web publik HLS (video + suara) ----------
// Game menulis HLS fMP4 540x960 30fps veryfast maks 550k + AAC 48k
// ke apps/warung-bakso/web-live (segmen 2 detik, rolling). Panel
// hanya menyajikan playlist/init/segmen dengan nama persis; tidak
// ada stream key, kontrol, atau API di jalur publik ini. Penonton
// HLS dibatasi 4 bersamaan. Audit v1.0.54: pacing unduhan segmen
// 300 KB/detik dihapus — pacing membuat segmen sampai lebih lambat
// dari realtime saat uplink berbagi dengan RTMP, pemutar tertinggal
// dan buffering tidak pernah pulih; perlindungan uplink sekarang
// dari bitrate web yang jauh lebih kecil (550k vs 1500k).
const WEB_LIVE_MAX_VIEWERS: usize = 1; // v1.0.154 HLS tee-copy bitrate utama: maks 1 penonton web supaya egress tidak merebut live utama
const WEB_LIVE_MAX_DOWNLOADS: usize = 8;
fn web_live_viewer_id(req: &Req) -> String {
    for part in req.qs.split('&') {
        if let Some(v) = part.strip_prefix("v=") {
            let id: String = v.chars()
                .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
                .take(64).collect();
            if id.len() >= 8 { return id; }
        }
    }
    // Pemutar native tanpa id: IP + user-agent. Di belakang proxy
    // Altare IP bisa sama, user-agent membedakan sebagian penonton.
    let ua = req.headers.get("user-agent").cloned().unwrap_or_default();
    hex(&sha256(format!("{}|{}", req.ip, ua).as_bytes()))[..24].to_string()
}
fn web_live_admit(st: &Arc<State>, req: &Req) -> bool {
    let id = web_live_viewer_id(req);
    let now = Instant::now();
    let mut viewers = st.web_viewers.lock().unwrap();
    viewers.retain(|_, seen| now.duration_since(*seen) < Duration::from_secs(20));
    if viewers.contains_key(&id) {
        viewers.insert(id, now);
        return true;
    }
    if viewers.len() >= WEB_LIVE_MAX_VIEWERS { return false; }
    viewers.insert(id, now);
    true
}
fn web_live_file_name(path: &str) -> Option<String> {
    let name = path.strip_prefix("/live/hls/")?;
    if name == "stream.m3u8" || name == "init.mp4" {
        return Some(name.to_string());
    }
    let digits = name.strip_prefix("seg_")?.strip_suffix(".m4s")?;
    if digits.len() == 5 && digits.chars().all(|c| c.is_ascii_digit()) {
        Some(name.to_string())
    } else { None }
}
struct WebDownloadGuard(Arc<State>);
impl Drop for WebDownloadGuard {
    fn drop(&mut self) {
        let mut n = self.0.web_downloads.lock().unwrap();
        *n = n.saturating_sub(1);
    }
}
/// Parse header Range untuk berkas HLS sepanjang `len` byte.
/// None = unit bukan bytes (abaikan, balas 200 utuh);
/// Some(None) = range bytes tidak valid / tidak terpenuhi (416);
/// Some(Some((start, end))) = 206 dengan start < end <= len.
/// Semua hitungan checked/saturating: input musuh seperti
/// bytes=100-50 atau bytes=0-18446744073709551615 tidak boleh panic
/// (panic=abort mematikan seluruh panel publik).
fn parse_http_range(header: &str, len: usize) -> Option<Option<(usize, usize)>> {
    let head = header.as_bytes().get(..6)?;
    if !head.eq_ignore_ascii_case(b"bytes=") { return None; }
    // 6 byte pertama ASCII "bytes=", jadi batas char di indeks 6 aman.
    let spec = header[6..].trim();
    let invalid = Some(None);
    // Satu range saja; multi-range (koma) ditolak 416, bukan ditebak.
    if spec.contains(',') { return invalid; }
    let Some((a, b)) = spec.split_once('-') else { return invalid; };
    if b.contains('-') { return invalid; }
    let (a, b) = (a.trim(), b.trim());
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    // Parse saturating: angka raksasa dijepit ke usize::MAX, bukan
    // overflow/panic; validasi terhadap len sesudahnya yang menolak.
    let parse_sat = |s: &str| s.bytes().fold(0usize,
        |v, c| v.saturating_mul(10).saturating_add((c - b'0') as usize));
    let (start, end) = if a.is_empty() {
        // Suffix range bytes=-N: N byte terakhir (N > len = utuh).
        if !digits(b) { return invalid; }
        let n = parse_sat(b);
        if n == 0 || len == 0 { return invalid; }
        (len.saturating_sub(n), len)
    } else {
        if !digits(a) { return invalid; }
        let start = parse_sat(a);
        if start >= len { return invalid; }
        let end = if b.is_empty() {
            len
        } else {
            if !digits(b) { return invalid; }
            let last = parse_sat(b);
            if last < start { return invalid; }
            // last = usize::MAX: checked_add gagal -> jepit ke len.
            last.checked_add(1).map(|v| v.min(len)).unwrap_or(len)
        };
        (start, end)
    };
    if start < end && end <= len { Some(Some((start, end))) } else { invalid }
}
fn handle_web_live_file(st: &Arc<State>, stream: &mut TcpStream, req: &Req) {
    let Some(name) = web_live_file_name(&req.path) else {
        respond(stream, 404, "text/plain; charset=utf-8", b"Tidak ditemukan",
            "Cache-Control: no-store\r\n");
        return;
    };
    let is_playlist = name == "stream.m3u8";
    if is_playlist && !web_live_admit(st, req) {
        respond(stream, 503, "text/plain; charset=utf-8",
            "Live web sedang penuh (maks 1 penonton), coba lagi sebentar lagi.".as_bytes(),
            "Cache-Control: no-store\r\nRetry-After: 10\r\n");
        return;
    }
    {
        let mut n = st.web_downloads.lock().unwrap();
        if *n >= WEB_LIVE_MAX_DOWNLOADS {
            respond(stream, 503, "text/plain; charset=utf-8",
                "Live web sedang penuh, coba lagi sebentar lagi.".as_bytes(),
                "Cache-Control: no-store\r\nRetry-After: 5\r\n");
            return;
        }
        *n += 1;
    }
    let _guard = WebDownloadGuard(st.clone());
    let path = bakso_dir(st).join("web-live").join(&name);
    // Playlist harus segar (game hidup); segmen boleh lebih tua
    // selama masih di jendela playlist 10 segmen (20 detik) plus
    // kelonggaran penonton yang sempat tertinggal.
    // init.mp4 ditulis sekali saat ffmpeg mulai: batas umur berkas
    // membuatnya 503 sesudah 60 detik dan pemutar /live hitam.
    // Gerbangnya kesegaran playlist, bukan umur init.
    let fresh_path = if name == "init.mp4" {
        bakso_dir(st).join("web-live").join("stream.m3u8")
    } else { path.clone() };
    let fresh_limit = if is_playlist || name == "init.mp4" { 25 } else { 60 };
    let fresh = fs::metadata(&fresh_path)
        .and_then(|m| m.modified())
        .map(|t| t.elapsed().map(|d| d < Duration::from_secs(fresh_limit)).unwrap_or(false))
        .unwrap_or(false);
    if !fresh {
        respond(stream, 503, "text/plain; charset=utf-8",
            "Live web belum siap, Warung Bakso sedang mulai/restart.".as_bytes(),
            "Cache-Control: no-store\r\nRetry-After: 5\r\n");
        return;
    }
    let Ok(data) = fs::read(&path) else {
        respond(stream, 503, "text/plain; charset=utf-8",
            "Live web belum siap.".as_bytes(),
            "Cache-Control: no-store\r\nRetry-After: 5\r\n");
        return;
    };
    if is_playlist {
        let txt = String::from_utf8_lossy(&data);
        if !txt.starts_with("#EXTM3U") || !txt.contains("seg_") {
            respond(stream, 503, "text/plain; charset=utf-8",
                "Live web belum siap.".as_bytes(),
                "Cache-Control: no-store\r\nRetry-After: 5\r\n");
            return;
        }
    }
    let ctype = if is_playlist { "application/vnd.apple.mpegurl" }
        else if name == "init.mp4" { "video/mp4" }
        else { "video/iso.segment" };
    // Range sederhana untuk pemutar native; MSE mengambil utuh.
    // parse_http_range menjamin start < end <= len atau 416:
    // header musuh tidak boleh membuat slice panic (panic=abort).
    let (mut code, mut start, mut end) = (200u16, 0usize, data.len());
    let mut range_head = String::new();
    if let Some(range) = req.headers.get("range") {
        match parse_http_range(range, data.len()) {
            Some(Some((s, e))) => {
                code = 206; start = s; end = e;
                range_head = format!("Content-Range: bytes {}-{}/{}\r\n", s, e - 1, data.len());
            }
            Some(None) => {
                respond(stream, 416, "text/plain; charset=utf-8", b"Range tidak valid",
                    &format!("Content-Range: bytes */{}\r\nCache-Control: no-store\r\n", data.len()));
                return;
            }
            None => {} // unit range bukan bytes: abaikan, balas utuh
        }
    }
    let body = &data[start..end];
    let head = format!("HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nAccept-Ranges: bytes\r\nCache-Control: no-store\r\n{}\r\n",
        code, if code == 206 { "Partial Content" } else { "OK" }, ctype, body.len(), range_head);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_nodelay(true);
    if stream.write_all(head.as_bytes()).is_err() { return; }
    // Tanpa pacing: segmen dikirim secepat uplink sanggup supaya
    // pemutar bisa membangun buffer di depan live edge. Pacing lama
    // (300 KB/detik) terbukti membuat segmen tiba lebih lambat dari
    // realtime saat berbagi uplink dengan RTMP -> buffering terus.
    for chunk in body.chunks(65536) {
        if stream.write_all(chunk).is_err() || stream.flush().is_err() { return; }
    }
}
fn handle_public_live(st: &Arc<State>, stream: &mut TcpStream) {
    let b = st.bakso.lock().unwrap().clone();
    let handle = public_handle(if b.handle.is_empty() { "hozinwate" } else { &b.handle });
    let tt = public_handle(&b.tiktok_user);
    let mut links = String::new();
    if !handle.is_empty() {
        links.push_str(&format!("<a href=\"https://www.youtube.com/@{}/live\" target=\"_blank\" rel=\"noopener\">YouTube</a>", handle));
    }
    if !tt.is_empty() {
        links.push_str(&format!("<a href=\"https://www.tiktok.com/@{}/live\" target=\"_blank\" rel=\"noopener\">TikTok</a>", tt));
    }
    let html = r#"<!doctype html><html lang="id"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Warung Bakso Live</title>
<style>
*{box-sizing:border-box}body{margin:0;background:#0b1020;color:#f5f0e6;font-family:system-ui,sans-serif;display:flex;flex-direction:column;align-items:center;min-height:100vh;padding:14px}
h1{font-size:22px;margin:4px 0 2px}.live{color:#ff5a5a;font-weight:700;letter-spacing:1px}
p{color:#b9c0d8;margin:4px 0 12px;text-align:center;font-size:14px}
.frame{position:relative;width:min(94vw,430px);aspect-ratio:9/16;background:#141a30;border:2px solid #2c3a66;border-radius:18px;overflow:hidden}
.frame video,.frame img{width:100%;height:100%;object-fit:cover;display:block;background:#141a30}
#poster{position:absolute;inset:0;z-index:2}
#sound{position:absolute;left:50%;bottom:64px;transform:translateX(-50%);border:0;border-radius:999px;background:#ffb020;color:#201400;font-weight:800;font-size:16px;padding:12px 20px;box-shadow:0 4px 18px #0009;cursor:pointer;white-space:nowrap}
#fs{position:absolute;right:10px;top:10px;border:0;border-radius:999px;background:#000a;color:#fff;font-weight:700;font-size:14px;padding:8px 14px;cursor:pointer}
.frame:fullscreen{width:100%;height:100%;aspect-ratio:auto;border:0;border-radius:0}
.frame:fullscreen video,.frame:fullscreen img{object-fit:contain}
.links{display:flex;gap:10px;margin-top:14px;flex-wrap:wrap;justify-content:center}
.links a{background:#1d2a52;color:#fff;text-decoration:none;padding:10px 18px;border-radius:999px;font-weight:600}
small{color:#9aa6c7;margin-top:12px;text-align:center}
</style></head><body>
<div class="live">● LIVE</div><h1>Warung Bakso Live</h1>
<p>Komentar di live jadi pelanggan warung. Video dengan suara.</p>
<div class="frame" id="frame">
<video id="v" autoplay muted playsinline controls></video>
<img id="poster" alt="Warung Bakso Live">
<img id="fallback" alt="Warung Bakso Live" style="display:none">
<button id="fs" type="button">Layar penuh</button>
<button id="sound" type="button">Nyalakan suara</button>
</div>
<div class="links">__LINKS__</div>
<small id="st">Menghubungkan video langsung…</small>
<script>
const video=document.getElementById('v'),fallback=document.getElementById('fallback'),poster=document.getElementById('poster'),
sound=document.getElementById('sound'),st=document.getElementById('st'),
frame=document.getElementById('frame'),fsBtn=document.getElementById('fs');
let userSound=false;
fsBtn.onclick=async()=>{try{if(document.fullscreenElement)await document.exitFullscreen();else if(frame.requestFullscreen)await frame.requestFullscreen();else if(video.webkitEnterFullscreen)video.webkitEnterFullscreen()}catch(e){}};
let viewerId=sessionStorage.getItem('bakso-viewer');
if(!viewerId){viewerId=(crypto.randomUUID?crypto.randomUUID():'v'+Date.now()+'-'+Math.random().toString(16).slice(2));sessionStorage.setItem('bakso-viewer',viewerId)}
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
let generation=0,failures=0,fallbackOn=false;
function status(t){st.textContent=t}
// Anti black screen: gambar frame terakhir menutupi video selama
// menyambung/restart sesi. Gambar baru hanya dipasang sesudah
// berhasil dimuat, jadi kegagalan tidak mengganti gambar bagus
// dengan layar hitam/broken image.
let posterTimer=null,lastVideoTime=-1,lastVideoAt=Date.now();
function refreshPoster(){
  const im=new Image();
  im.onload=()=>{poster.src=im.src};
  im.src='/live/frame.jpg?t='+Date.now();
}
function showPoster(){poster.style.display='block';refreshPoster();
  if(!posterTimer)posterTimer=setInterval(refreshPoster,1000)}
function hidePoster(){poster.style.display='none';
  if(posterTimer){clearInterval(posterTimer);posterTimer=null}}
setInterval(()=>{
  if(fallbackOn){hidePoster();return}
  if(video.currentTime!==lastVideoTime){lastVideoTime=video.currentTime;lastVideoAt=Date.now()}
  if(video.readyState>=3&&!video.paused&&Date.now()-lastVideoAt<3000)hidePoster();
  else showPoster();
},700);
showPoster();
function updateSound(){sound.textContent=video.muted||video.volume===0?'Nyalakan suara':'Suara aktif';sound.style.display=fallbackOn?'none':'block'}
sound.onclick=async()=>{userSound=true;video.muted=false;video.volume=1;try{await video.play()}catch(e){}updateSound()};
video.addEventListener('volumechange',updateSound);
async function tryPlay(){if(!userSound)video.muted=true;try{await video.play()}catch(e){if(!userSound)sound.textContent='Putar video'}updateSound()}
function seekToBuffer(){
  try{
    if(!video.buffered.length)return;
    const start=video.buffered.start(0),end=video.buffered.end(video.buffered.length-1);
    if(video.currentTime<start||video.currentTime>end)video.currentTime=start+0.05;
    else if(end-video.currentTime>16)video.currentTime=end-8;
  }catch(e){}
}
function showFallback(msg){
  if(fallbackOn)return;fallbackOn=true;generation++;hidePoster();
  video.style.display='none';sound.style.display='none';fallback.style.display='block';
  fallback.src='/live/stream.mjpg?t='+Date.now();
  fallback.onerror=()=>setTimeout(()=>{if(fallbackOn)fallback.src='/live/stream.mjpg?t='+Date.now()},4000);
  status(msg||'Pemutar video tidak didukung; mode gambar ringan tanpa suara.');
}
function parsePlaylist(text){
  let seq=0,map='init.mp4',dur=2;const segments=[];
  for(const raw of text.split(/\r?\n/)){
    const line=raw.trim();
    if(line.startsWith('#EXT-X-MEDIA-SEQUENCE:'))seq=parseInt(line.split(':')[1],10)||0;
    else if(line.startsWith('#EXT-X-MAP:')){const m=line.match(/URI="([^"]+)"/);if(m)map=m[1]}
    else if(line.startsWith('#EXTINF:'))dur=parseFloat(line.slice(8))||2;
    else if(line&&!line.startsWith('#')){segments.push({seq:seq++,uri:line.split('/').pop(),dur})}
  }
  return {map,segments};
}
async function fetchBytes(url){
  const ctl=new AbortController();const t=setTimeout(()=>ctl.abort(),8000);
  try{
    const r=await fetch(url,{cache:'no-store',signal:ctl.signal});
    if(!r.ok)throw new Error('HTTP '+r.status);
    return await r.arrayBuffer();
  }finally{clearTimeout(t)}
}
function appendBuffer(sb,data){
  return new Promise((resolve,reject)=>{
    const done=()=>{sb.removeEventListener('updateend',done);sb.removeEventListener('error',bad);resolve()};
    const bad=e=>{sb.removeEventListener('updateend',done);sb.removeEventListener('error',bad);reject(e)};
    sb.addEventListener('updateend',done);sb.addEventListener('error',bad);
    try{sb.appendBuffer(data)}catch(e){bad(e)}
  });
}
function trimBuffer(sb){
  try{
    if(sb.updating||!video.buffered.length)return;
    const start=video.buffered.start(0),end=video.buffered.end(video.buffered.length-1);
    if(end-start>45&&video.currentTime-start>25)sb.remove(start,video.currentTime-20);
  }catch(e){}
}
async function startMSE(){
  const MS=window.ManagedMediaSource||window.MediaSource;
  const codecs=['video/mp4; codecs="avc1.4d4028,mp4a.40.2"',
                'video/mp4; codecs="avc1.640028,mp4a.40.2"',
                'video/mp4; codecs="avc1.42c01f,mp4a.40.2"',
                'video/mp4; codecs="avc1.42E01E,mp4a.40.2"'];
  const codec=codecs.find(c=>MS.isTypeSupported&&MS.isTypeSupported(c));
  if(!codec)throw new Error('codec tidak didukung');
  const gen=++generation;
  const ms=new MS();
  if(window.ManagedMediaSource)video.disableRemotePlayback=true;
  const oldUrl=video.src;
  video.src=URL.createObjectURL(ms);
  if(oldUrl&&oldUrl.startsWith('blob:'))setTimeout(()=>URL.revokeObjectURL(oldUrl),1000);
  await new Promise((resolve,reject)=>{
    const t=setTimeout(()=>reject(new Error('MediaSource timeout')),8000);
    ms.addEventListener('sourceopen',()=>{clearTimeout(t);resolve()},{once:true});
  });
  const sb=ms.addSourceBuffer(codec);
  sb.mode='segments';
  let nextSeq=null,lastProgressAt=Date.now(),lastTime=-1;
  while(gen===generation&&!fallbackOn){
    try{
      const ctl=new AbortController();const pt=setTimeout(()=>ctl.abort(),8000);
      let resp;
      try{resp=await fetch('/live/hls/stream.m3u8?v='+encodeURIComponent(viewerId)+'&t='+Date.now(),{cache:'no-store',signal:ctl.signal})}
      finally{clearTimeout(pt)}
      if(!resp.ok)throw new Error('HTTP '+resp.status);
      const text=await resp.text();
      const pl=parsePlaylist(text);
      if(!pl.segments.length)throw new Error('playlist kosong');
      const first=pl.segments[0].seq,last=pl.segments[pl.segments.length-1].seq;
      if(nextSeq===null){
        const init=await fetchBytes('/live/hls/'+pl.map+'?v='+encodeURIComponent(viewerId)+'&t='+Date.now());
        await appendBuffer(sb,init);
        nextSeq=Math.max(first,last-3); // buffer awal 4 segmen (8 detik)
      }
      if(last<nextSeq-1){
        status('Sesi live berganti, menyambung ulang video…');
        return startMSE();
      }
      // Tertinggal dari jendela playlist / macet >5 detik: lompat ke
      // dekat live edge. Mengejar segmen lama satu-satu saat unduhan
      // lebih lambat dari realtime = buffering tidak pernah pulih
      // (penyebab utama audit v1.0.54).
      if(video.currentTime!==lastTime){lastTime=video.currentTime;lastProgressAt=Date.now()}
      const stalled=!video.paused&&Date.now()-lastProgressAt>5000;
      if(first>nextSeq||stalled){
        nextSeq=Math.max(first,last-1);
        lastProgressAt=Date.now();
        try{
          if(video.buffered.length){
            const end=video.buffered.end(video.buffered.length-1);
            if(end-video.currentTime>4)video.currentTime=end-4;
          }
        }catch(e){}
      }
      let appended=false;
      while(nextSeq<=last&&gen===generation){
        // Unduh sampai 3 segmen paralel, tempel tetap berurutan.
        const batch=[];
        for(let q=nextSeq;q<=Math.min(last,nextSeq+2);q++){
          const seg=pl.segments.find(x=>x.seq===q);
          if(seg)batch.push(seg);
        }
        if(!batch.length)break;
        let datas;
        try{
          datas=await Promise.all(batch.map(seg=>fetchBytes('/live/hls/'+seg.uri+'?v='+encodeURIComponent(viewerId))));
        }catch(e){
          // Segmen kedaluwarsa/penuh: resync ke live edge, bukan gagal total.
          nextSeq=Math.max(first,last-1);
          await sleep(500);
          break;
        }
        for(const data of datas){
          try{await appendBuffer(sb,data)}
          catch(e){trimBuffer(sb);await sleep(300);await appendBuffer(sb,data)}
          nextSeq++;appended=true;failures=0;
          seekToBuffer();
          status('Video langsung aktif. Ketuk Nyalakan suara untuk mendengar.');
          if(video.paused)tryPlay();
        }
      }
      trimBuffer(sb);
      seekToBuffer();
      await sleep(appended?500:800);
    }catch(e){
      if(gen!==generation||fallbackOn)return;
      failures++;
      status(failures<4?'Menghubungkan video langsung…':'Video belum siap / penuh, mencoba lagi…');
      if(failures>=20){showFallback();return}
      await sleep(1500);
    }
  }
}
async function start(){
  updateSound();
  const MS=window.ManagedMediaSource||window.MediaSource;
  if(MS){
    try{await startMSE();return}catch(e){failures++}
  }
  if(video.canPlayType('application/vnd.apple.mpegurl')){
    video.src='/live/hls/stream.m3u8?v='+encodeURIComponent(viewerId);
    video.addEventListener('loadedmetadata',()=>{status('Video langsung aktif. Ketuk Nyalakan suara untuk mendengar.');tryPlay()},{once:true});
    video.addEventListener('error',()=>showFallback(),{once:true});
    tryPlay();return;
  }
  showFallback();
}
start();
</script></body></html>"#.replace("__LINKS__", &links);
    respond(stream, 200, "text/html; charset=utf-8", html.as_bytes(),
        "Cache-Control: no-store\r\nContent-Security-Policy: default-src 'none'; media-src 'self' blob:; connect-src 'self'; img-src 'self'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'\r\n");
}
fn saweria_pending_path(st: &Arc<State>) -> PathBuf { st.home.join("saweria-pending.jsonl") }
fn saweria_deliver(st: &Arc<State>, event_json: &str) {
    // Kirim ke game; bila game sedang restart, simpan antrean di disk
    // (tanpa email donatur) dan supervisor mengirim ulang tiap 5 detik.
    if bakso_send_event(event_json).is_ok() { return; }
    let path = saweria_pending_path(st);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{}", event_json);
    }
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)); }
    elog(st, "donasi Saweria diterima, Warung Bakso belum siap: disimpan antrean, dikirim ulang otomatis");
}
fn saweria_flush_pending(st: &Arc<State>) {
    let path = saweria_pending_path(st);
    let Ok(txt) = fs::read_to_string(&path) else { return };
    if txt.trim().is_empty() { return; }
    let mut sisa: Vec<&str> = Vec::new();
    for line in txt.lines() {
        if line.trim().is_empty() { continue; }
        if !sisa.is_empty() || bakso_send_event(line).is_err() { sisa.push(line); }
    }
    if sisa.is_empty() {
        let _ = fs::remove_file(&path);
        elog(st, "antrean donasi Saweria terkirim ke Warung Bakso");
    } else if sisa.len() < txt.lines().filter(|l| !l.trim().is_empty()).count() {
        let _ = fs::write(&path, sisa.join("\n") + "\n");
    }
}
fn handle_saweria_webhook(st: &Arc<State>, stream: &mut TcpStream, req: &Req) {
    if req.method != "POST" { err(stream, 400, "Webhook Saweria hanya menerima POST"); return; }
    if req.body.len() > 65536 { err(stream, 400, "Payload terlalu besar"); return; }
    let token = st.bakso.lock().unwrap().saweria_token.clone();
    if token.is_empty() {
        err(stream, 503, "Webhook Saweria belum aktif: isi token Saweria di panel dulu");
        return;
    }
    let body = String::from_utf8_lossy(&req.body).into_owned();
    let version = json_str(&body, "version");
    let id = json_str(&body, "id");
    let amount = json_num(&body, "amount_raw");
    let name = json_str(&body, "donator_name");
    let email = json_str(&body, "donator_email");
    let message = json_str(&body, "message");
    let typ = json_str(&body, "type");
    if !typ.is_empty() && typ != "donation" {
        json(stream, 200, "{\"ok\":true,\"ignored\":true}".into());
        return;
    }
    if id.is_empty() || amount <= 0 {
        err(stream, 400, "Payload donasi tidak lengkap");
        return;
    }
    // Verifikasi tanda tangan Saweria (HMAC-SHA256 stream key).
    let sig = req.headers.get("saweria-callback-signature")
        .cloned().unwrap_or_default().trim().to_lowercase();
    let payload = format!("{}{}{}{}{}", version, id, amount, name, email);
    let expect = hex(&hmac_sha256(token.as_bytes(), payload.as_bytes()));
    if sig.is_empty() || !ct_eq(&sig, &expect) {
        elog(st, &format!("PERINGATAN webhook Saweria ditolak: tanda tangan tidak cocok dari {}", req.ip));
        security_alert_req(st, req, "token",
            "Webhook Saweria ditolak: tanda tangan salah",
            "Token/tanda tangan webhook tidak cocok.", None, false);
        err(stream, 401, "Tanda tangan webhook tidak cocok");
        return;
    }
    let donor = if name.trim().is_empty() { "Anonim".to_string() } else { name };
    let event = format!("{{\"kind\":\"saweria\",\"name\":\"{}\",\"amount\":{},\"message\":\"{}\",\"donation_id\":\"{}\"}}",
                        jesc(&donor), amount, jesc(&message), jesc(&id));
    saweria_deliver(st, &event);
    elog(st, &format!("donasi Saweria masuk Rp{} dari {}", amount, donor));
    json(stream, 200, "{\"ok\":true}".into());
}
static BAKSO_INSTALL_START: Mutex<Option<Instant>> = Mutex::new(None);
fn bakso_install_elapsed() -> u64 {
    BAKSO_INSTALL_START.lock().unwrap()
        .map(|t| t.elapsed().as_secs()).unwrap_or(0)
}
fn bakso_install(st: Arc<State>) {
    let _antre = st.install_lock.lock().unwrap();
    *BAKSO_INSTALL_START.lock().unwrap() = Some(Instant::now());
    // v1.0.115: log pasang = pemasangan TERAKHIR saja (yang lama
    // disimpan sebagai .prev).
    {
        let logdir = st.home.join("logs");
        let _ = fs::create_dir_all(&logdir);
        let _ = fs::rename(logdir.join("install-bakso.log"), logdir.join("install-bakso.prev.log"));
    }
    bakso_log(&st, "Giliran pasang Warung Bakso jalan sekarang.");
    let r = (|| -> Result<(), String> {
        bakso_log(&st, "[bakso 10%] Menyiapkan Warung Bakso Live...");
        // Hanya pasang yang kurang: pasang ulang tidak boleh mengulang
        // apt/pip untuk yang sudah terpasang (lama + buang kuota).
        let pip_ok = which("python3") && Command::new("python3").args(["-m", "pip", "--version"])
            .stdout(Stdio::null()).stderr(Stdio::null())
            .status().map(|x| x.success()).unwrap_or(false);
        let mut apt_missing: Vec<&str> = Vec::new();
        if !which("python3") { apt_missing.push("python3"); }
        if !pip_ok { apt_missing.push("python3-pip"); }
        if !which("ffmpeg") { apt_missing.push("ffmpeg"); }
        if !Path::new("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf").exists() {
            apt_missing.push("fonts-dejavu-core");
        }
        if !which("espeak-ng") && !which("espeak") { apt_missing.push("espeak-ng"); }
        if apt_missing.is_empty() {
            bakso_log(&st, "[bakso 25%] Python 3 + pip + FFmpeg + font + TTS sudah terpasang, apt dilewati.");
        } else {
            bakso_log(&st, &format!("[bakso 25%] Memasang yang kurang saja: {}...", apt_missing.join(" ")));
            // v1.0.115: coba pasang langsung dulu (daftar paket yang
            // sudah ada biasanya cukup); apt-get update yang lama
            // hanya bila pasang langsung gagal. --no-install-recommends
            // supaya tidak ikut memasang paket saran yang tidak dipakai.
            let pkgs = apt_missing.join(" ");
            bakso_run(&st, &format!("apt install {}", pkgs),
                &format!("DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends {pkgs} || ((apt-get -o Acquire::Retries=1 -o Acquire::http::Timeout=15 -o Acquire::https::Timeout=15 update || echo apt-update-sebagian-gagal-lanjut) && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends {pkgs})"))?;
        }
        // v1.0.115: hanya yang kurang/berubah yang dipasang.
        // - Cek semua modul dalam satu proses python.
        // - Paket dipasang ke folder persisten panel-data
        //   (py_pkg_dir), selamat melewati restart sandbox, jadi
        //   pemasangan berikutnya melewati pip sama sekali.
        // - TikTokLive hanya bila TikTok diatur (username/key), dan
        //   dipasang di LATAR BELAKANG sesudah live jalan: pohon
        //   dependensinya besar dan dulu memblokir start live.
        py_pkg_env(&st.home);
        let need_tiktok = {
            let b = st.bakso.lock().unwrap();
            !b.tiktok_user.trim().is_empty() || bakso_tiktok_ready(&b)
        };
        let missing = bakso_py_missing(need_tiktok);
        let core_missing: Vec<&str> = missing.iter().copied().filter(|n| *n != "TikTokLive").collect();
        let tiktok_missing = missing.iter().any(|n| *n == "TikTokLive");
        if core_missing.is_empty() {
            bakso_log(&st, "[bakso 55%] Paket Python sudah lengkap (Pillow, pytchat, edge-tts, qrcode), pip dilewati.");
        } else {
            bakso_log(&st, &format!("[bakso 55%] Memasang yang kurang saja: {}...", core_missing.join(", ")));
            bakso_run(&st, &format!("pip install {}", core_missing.join(" ")),
                &pip_install_cmd(&st.home, &core_missing))?;
        }
        if !need_tiktok {
            bakso_log(&st, "[bakso 65%] TikTokLive dilewati (TikTok belum diatur di panel).");
        } else if !tiktok_missing {
            bakso_log(&st, "[bakso 65%] TikTokLive sudah terpasang, dilewati.");
        }
        bakso_log(&st, "[bakso 80%] Menulis aplikasi warung bakso...");
        let dir = bakso_dir(&st);
        bakso_write_main(&st)?;
        {
            let mut apps = st.apps.lock().unwrap();
            // Pasang ulang tidak menimpa pilihan auto-start Kas.
            let auto_lama = apps.iter().find(|a| a.name == BAKSO_APP)
                .map(|a| a.autostart).unwrap_or(true);
            apps.retain(|a| a.name != BAKSO_APP);
            apps.push(App { name: BAKSO_APP.into(), command: "python3 main.py".into(),
                            cwd: dir.to_string_lossy().into_owned(), autostart: auto_lama });
        }
        st.save_apps();
        { st.bakso.lock().unwrap().installed = true; }
        bakso_save(&st);
        bakso_log(&st, "[bakso 95%] Menjalankan live...");
        bakso_cleanup_old(&st);
        bakso_start(&st)?;
        bakso_log(&st, "=== BERHASIL: Warung Bakso Live jalan (auto-start aktif) ===");
        if tiktok_missing {
            // Live sudah jalan; TikTokLive menyusul di latar belakang
            // dan terbaca game pada start berikutnya (chat/gift TikTok
            // memang opsional, kegagalannya tidak menggagalkan live).
            bakso_log(&st, "[bakso 100%] TikTokLive dipasang di latar belakang, live tidak ditahan.");
            let st_bg = st.clone();
            std::thread::spawn(move || {
                let _antre = st_bg.install_lock.lock().unwrap();
                if bakso_py_missing(true).iter().any(|n| *n == "TikTokLive") {
                    match bakso_run(&st_bg, "pip install TikTokLive (latar belakang)",
                        &pip_install_cmd(&st_bg.home, &["TikTokLive"])) {
                        Ok(()) => bakso_log(&st_bg, "TikTokLive terpasang (latar belakang)."),
                        Err(e) => bakso_log(&st_bg, &format!("TikTokLive gagal dipasang di latar belakang: {}; live tetap jalan.", e)),
                    }
                }
            });
        }
        Ok(())
    })();
    *BAKSO_INSTALL_START.lock().unwrap() = None;
    match r {
        Ok(()) => {
            elog(&st, "Warung Bakso Live terpasang dan jalan");
            st.install_state.lock().unwrap().insert("bakso".into(), "done".into());
        }
        Err(e) => {
            bakso_log(&st, &format!("=== GAGAL: {} ===", e));
            elog(&st, &format!("PERINGATAN pasang Warung Bakso gagal: {}", e));
            st.install_state.lock().unwrap().insert("bakso".into(), "error".into());
        }
    }
}


/// Watchdog eksternal panel: proses shell terpisah (flock tunggal) yang
/// mengecek tiap 500ms dan menghidupkan panel lagi bila mati, termasuk
/// watchdog lama dari hook yang masih tidur 5 detik. Menahan diri selama
/// update berjalan (lock update-in-progress) supaya tidak menghidupkan
/// binary lama.
fn ensure_panel_watchdog(st: &Arc<State>) {
    let exe = match std::env::current_exe() { Ok(e) => e, Err(_) => return };
    // Watchdog lama (versi sebelumnya) memegang flock dan tidak akan
    // digantikan script baru. Bunuh watchdog beda versi supaya aturan
    // kesehatan terbaru yang berlaku, bukan aturan lama selamanya.
    if let Ok(txt) = fs::read_to_string(st.home.join("watchdog.pid")) {
        let mut it = txt.split_whitespace();
        if let (Some(pid), Some(ver)) = (it.next().and_then(|v| v.parse::<u32>().ok()), it.next()) {
            if ver != VERSION {
                let cmdline = fs::read(format!("/proc/{}/cmdline", pid)).unwrap_or_default();
                if String::from_utf8_lossy(&cmdline).contains("watchdog-fast.lock") {
                    kill_pid_only(pid, "TERM");
                    std::thread::sleep(Duration::from_millis(300));
                }
            }
        }
    }
    // Selain proses hidup, panel harus MENJAWAB HTTP. Proses yang hidup
    // tapi macet/tidak listen membuat gateway membalas HTML 502 dan
    // login terlihat rusak; watchdog lama hanya mengecek pgrep.
    // v1.0.85: watchdog TIDAK PERNAH membunuh panel yang masih
    // hidup. Bukti 27 Des: /api/version menjawab 17 detik saat CPU
    // jenuh, curl -m 5 gagal 6x -> watchdog pkill panel -> panel
    // restart sendiri berulang dan memutus live. Panel lambat
    // bukan panel mati: HTTP lambat hanya dicatat peringatan
    // (maks 1x/5 menit), restart hanya bila proses benar-benar
    // mati. Panel macet total tanpa mati jauh lebih jarang
    // daripada CPU jenuh, dan membunuhnya memutus live.
    let script = format!(
        "exec 9>{home}/watchdog-fast.lock; if command -v flock >/dev/null 2>&1; then flock -n 9 || exit 0; fi; \
         echo \"$$ {ver}\" > {home}/watchdog.pid; _fail=0; _tick=0; _grace=240; _warn=0; \
         while :; do \
           if [ -f {home}/update-in-progress ]; then _now=$(date +%s); _mt=$(stat -c %Y {home}/update-in-progress 2>/dev/null || echo 0); \
             if [ $((_now-_mt)) -lt 10 ]; then sleep 0.5; continue; fi; fi; \
           if ! pgrep -x hozin-panel >/dev/null 2>&1 && ! curl -fsS -m 1 http://127.0.0.1:{port}/api/version >/dev/null 2>&1; then ( exec 8>{home}/panel-start.lock; flock -n 8 || exit 0; pgrep -x hozin-panel >/dev/null 2>&1 || curl -fsS -m 1 http://127.0.0.1:{port}/api/version >/dev/null 2>&1 || {{ echo \"[watchdog] panel tidak ada proses dan tidak menjawab HTTP; menghidupkan panel\" >> {home}/panel.log; PANEL_HOME={home} nohup {exe} >> {home}/panel.log 2>&1 8>&- 9>&- & }}; sleep 0.2 ); _fail=0; _grace=240; \
           elif command -v curl >/dev/null 2>&1; then _tick=$((_tick+1)); \
             if [ $_grace -gt 0 ]; then _grace=$((_grace-1)); _fail=0; \
             elif [ $((_tick % 10)) -eq 0 ]; then \
               if curl -fsS -m 1 http://127.0.0.1:{port}/api/version >/dev/null 2>&1; then _fail=0; else _fail=$((_fail+1)); fi; \
               if [ $_fail -ge 6 ] && [ $((_tick-_warn)) -ge 600 ]; then _warn=$_tick; echo \"[watchdog] panel lambat menjawab HTTP (CPU jenuh?), TIDAK direstart supaya live tidak putus\" >> {home}/panel.log; fi; \
             fi; fi; \
           sleep 0.5; done",
        home = shell_quote(&st.home.to_string_lossy()),
        exe = shell_quote(&exe.to_string_lossy()),
        ver = VERSION, port = st.port);
    let _ = Command::new("sh").arg("-c").arg(format!("nohup sh -c {} >/dev/null 2>&1 &", shell_quote(&script)))
        .stdout(Stdio::null()).stderr(Stdio::null()).status();
}
/// Supervisor umum 500ms: WordPress (PHP + MariaDB lokal) dan aplikasi
/// auto-start tidak boleh mati lebih dari 5 detik. Yang dihentikan manual
/// lewat panel tidak dihidupkan lagi (kecuali Warung Bakso mode brutal).
fn autostart_supervisor(st: Arc<State>) {
    let mut next_try: HashMap<String, Instant> = HashMap::new();
    // v1.0.84: crash loop (php mati kode 1 tiap 4 detik) tidak boleh
    // dicoba ulang dengan jeda tetap selamanya: jeda naik 4->8->16->
    // 32->60 detik, reset bila proses terbukti jalan.
    let mut fails: HashMap<String, u32> = HashMap::new();
    let backoff = |f: u32| Duration::from_secs((4u64 << f.min(4)).min(60));
    loop {
        // v1.0.155: WordPress/app mengalah, cek 15 detik saat live.
        std::thread::sleep(Duration::from_secs(15));
        let off = st.supervisor_off.lock().unwrap().clone();
        // WordPress
        let wp = st.wp.lock().unwrap().clone();
        if !wp.site.is_empty() {
            if let Some(site) = st.sites.lock().unwrap().iter().find(|x| x.name == wp.site).cloned() {
                let php_key = format!("php:{}", wp.site);
                if proc_running(&st, &php_key) { fails.remove(&php_key); }
                if !off.contains(&php_key) && !proc_running(&st, &php_key)
                    && next_try.get(&php_key).map(|t| Instant::now() >= *t).unwrap_or(true) {
                    let f = fails.entry(php_key.clone()).or_insert(0);
                    next_try.insert(php_key.clone(), Instant::now() + backoff(*f));
                    *f += 1;
                    let st9 = st.clone(); let site9 = site.clone(); let name9 = wp.site.clone();
                    std::thread::spawn(move || {
                        match ensure_wp_db(&st9, &site9).and_then(|_| ensure_php(&st9, &site9)) {
                            Ok(()) => elog(&st9, &format!("supervisor: WordPress '{}' dihidupkan lagi", name9)),
                            Err(e) => elog(&st9, &format!("PERINGATAN supervisor WordPress gagal: {}", e)),
                        }
                    });
                } else if !wp.external() && !off.contains("mariadb") && !mariadb_running()
                    && next_try.get("mariadb").map(|t| Instant::now() >= *t).unwrap_or(true) {
                    let f = fails.entry("mariadb".into()).or_insert(0);
                    next_try.insert("mariadb".into(), Instant::now() + backoff(*f));
                    *f += 1;
                    let st9 = st.clone();
                    std::thread::spawn(move || {
                        if let Err(e) = ensure_mariadb(&st9) {
                            elog(&st9, &format!("PERINGATAN supervisor MariaDB gagal: {}", e));
                        } else {
                            elog(&st9, "supervisor: MariaDB dihidupkan lagi");
                        }
                    });
                }
            }
        }
        // Aplikasi auto-start (Warung Bakso ditangani supervisor brutal)
        let apps: Vec<App> = st.apps.lock().unwrap().iter()
            .filter(|a| a.autostart && a.name != BAKSO_APP && a.name != RAIN_APP)
            .map(|a| App { name: a.name.clone(), command: a.command.clone(), cwd: a.cwd.clone(), autostart: true })
            .collect();
        for a in apps {
            let key = format!("app:{}", a.name);
            if proc_running(&st, &key) { fails.remove(&key); }
            if off.contains(&key) || manual_off_contains(&st, &key) || proc_running(&st, &key) { continue; }
            if next_try.get(&key).map(|t| Instant::now() < *t).unwrap_or(false) { continue; }
            let f = fails.entry(key.clone()).or_insert(0);
            next_try.insert(key.clone(), Instant::now() + backoff(*f));
            *f += 1;
            match start_proc(&st, &key, &a.command, &a.cwd) {
                Ok(()) => elog(&st, &format!("supervisor: aplikasi auto-start '{}' dihidupkan lagi", a.name)),
                Err(e) if e.contains("Sudah jalan") => {}
                Err(e) => elog(&st, &format!("PERINGATAN supervisor aplikasi '{}' gagal: {}", a.name, e)),
            }
        }
    }
}

/// MODE BRUTAL Warung Bakso: selama stream key tersimpan, aplikasi
/// tidak boleh menetap berhenti karena crash/dibunuh/update/restart.
/// Supervisor mengecek tiap 500ms dan menghidupkan lagi dengan jeda
/// maks 2 detik. PENGECUALIAN v1.0.119: Stop manual Kas (manual_off)
/// dihormati — tetap berhenti sampai Start/Restart manual; pilihan
/// auto-start juga tidak dipaksa aktif lagi.

// ---------- Pengaman keluaran live (v1.0.81 layar hitam) ----------
// Bukti Kas 26 Des 2026: YouTube hitam total padahal pratinjau
// Warung Bakso berwarna, segmen HLS maju, chat masuk. Render sehat,
// kaki RTMP mati/berebut, supervisor lama hanya mengecek shell hidup
// sehingga keadaan itu menetap berjam-jam. Pengaman ini mengecek
// denyut status game (frame hitam/basi), frame ffmpeg maju, jumlah
// ffmpeg live, dan koneksi TCP RTMP milik ffmpeg.
fn proc_cmdline(pid: u32) -> String {
    let raw = fs::read(format!("/proc/{}/cmdline", pid)).unwrap_or_default();
    String::from_utf8_lossy(&raw).replace('\0', " ")
}
fn proc_ppid(pid: u32) -> u32 {
    let stat = fs::read_to_string(format!("/proc/{}/stat", pid)).unwrap_or_default();
    stat.rsplit(") ").next().unwrap_or("")
        .split_whitespace().nth(1).and_then(|v| v.parse().ok()).unwrap_or(0)
}
/// Apakah cmdline ini proses ffmpeg ASLI (argv0 = ffmpeg), bukan
/// shell pembungkus `sh -c "nice ffmpeg ... hujan-loop.mp4 ..."`
/// yang cmdline-nya ikut mengandung kata ffmpeg + nama berkas +
/// -f tee. v1.0.128: Hujan ASMR mati terus tiap 3-5 detik (log Kas
/// 27 Des 2026 19.59 WIB) karena shell pembungkus dan ffmpeg asli
/// sama-sama terhitung rain_ffmpeg_pids (2 pid), lalu watchdog
/// duplikat di rain_supervisor membunuh yang termuda = ffmpeg asli
/// tiap putaran; supervisor menyalakan lagi, begitu terus. Tee
/// recovery v1.0.124 tidak menolong karena yang membunuh panel
/// sendiri, bukan ingest. Bukti lokal: simulasi perintah Hujan
/// persis menghasilkan 2 pid cocok filter lama (sh + ffmpeg).
fn cmdline_is_ffmpeg(cmd: &str) -> bool {
    let argv0 = cmd.split_whitespace().next().unwrap_or("");
    argv0.rsplit('/').next().unwrap_or("") == "ffmpeg"
}
/// Pid ffmpeg live (RTMP/tee flv). Cmdline mengandung stream key:
/// hanya dicocokkan, tidak pernah dicatat ke log.
fn live_ffmpeg_pids() -> Vec<u32> {
    let self_pid = std::process::id();
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
            if pid == self_pid { continue; }
            let cmd = proc_cmdline(pid);
            // Hanya ffmpeg KELUARAN live (-f flv / -f tee), bukan
            // ffmpeg penerima/input RTMP.
            if cmdline_is_ffmpeg(&cmd)
                && (cmd.contains("-f flv") || cmd.contains("-f tee")) {
                out.push(pid);
            }
        }
    }
    out
}
/// Bunuh ffmpeg live ekstra: induknya bukan python live sah, atau
/// milik aplikasi yang sedang tidak aktif (scene saat bakso aktif
/// dan sebaliknya). Satu live = satu ffmpeg.
fn kill_extra_live_ffmpeg(st: &Arc<State>, active: &str) {
    for pid in live_ffmpeg_pids() {
        let ppid = proc_ppid(pid);
        let pcmd = if ppid > 1 { proc_cmdline(ppid) } else { String::new() };
        // v1.0.90: cmdline induk kosong padahal proses induk masih ada
        // = bacaan /proc gagal sesaat (CPU jenuh/race), bukan bukti
        // ffmpeg yatim. Melewatkan satu putaran aman; membunuh ffmpeg
        // sah memutus live.
        if ppid > 1 && pcmd.trim().is_empty()
            && Path::new(&format!("/proc/{}", ppid)).exists() { continue; }
        let milik_bakso = pcmd.contains("main.py");
        let milik_scene = pcmd.contains("live_scenes.py");
        // Live kedua Hujan ASMR sah bersamaan dengan live utama
        // selama rain_enabled; mati = ffmpeg-nya ekstra.
        let cmd_pid = proc_cmdline(pid);
        let milik_hujan = rain_cmdline(&cmd_pid)
            && st.bakso.lock().unwrap().rain_enabled;
        let ekstra = !milik_hujan
            && if active == "bakso" { !milik_bakso } else { !milik_scene };
        if ekstra {
            elog(st, &format!("watchdog: ffmpeg live ekstra pid {} dibunuh (berebut stream key, active={})", pid, active));
            kill_group(pid, "TERM");
            for _ in 0..8 { if !pid_alive(pid) { break; } std::thread::sleep(Duration::from_millis(50)); }
            if pid_alive(pid) { kill_group(pid, "KILL"); }
        }
    }
}
fn dest_ports(b: &Bakso) -> Vec<u16> {
    bakso_active_destinations(b).iter().map(|d| {
        let srv = d.server.trim();
        let hostport = srv.split("://").nth(1).unwrap_or(srv)
            .split('/').next().unwrap_or("");
        hostport.rsplit(':').next()
            .and_then(|v| if hostport.contains(':') { v.parse::<u16>().ok() } else { None })
            .unwrap_or(if srv.starts_with("rtmps://") { 443 } else { 1935 })
    }).collect()
}
/// Jumlah koneksi TCP ESTABLISHED ke port tujuan RTMP milik pid
/// ffmpeg live, lewat /proc/net/tcp{,6} + fd socket ffmpeg.
fn rtmp_conn_count(ports: &[u16]) -> usize {
    if ports.is_empty() { return 0; }
    let mut inodes: Vec<String> = Vec::new();
    for f in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(txt) = fs::read_to_string(f) else { continue };
        for line in txt.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 10 || cols[3] != "01" { continue; } // ESTABLISHED
            let Some(rport) = cols[2].rsplit(':').next()
                .and_then(|h| u16::from_str_radix(h, 16).ok()) else { continue };
            if ports.contains(&rport) { inodes.push(cols[9].to_string()); }
        }
    }
    if inodes.is_empty() { return 0; }
    let mut count = 0;
    // Koneksi Hujan ASMR tidak dihitung sebagai kaki live utama:
    // bisa menutupi kaki bakso/scene yang mati.
    for pid in live_ffmpeg_pids().into_iter()
        .filter(|pid| { let c = proc_cmdline(*pid);
            !rain_cmdline(&c) }) {
        if let Ok(rd) = fs::read_dir(format!("/proc/{}/fd", pid)) {
            for e in rd.flatten() {
                if let Ok(target) = fs::read_link(e.path()) {
                    let t = target.to_string_lossy();
                    if let Some(inode) = t.strip_prefix("socket:[")
                        .and_then(|v| v.strip_suffix(']')) {
                        if inodes.iter().any(|i| i == inode) { count += 1; }
                    }
                }
            }
        }
    }
    count
}
/// v1.0.156: endpoint RTMP ESTABLISHED milik ffmpeg live
/// sebagai (IP tujuan, port tujuan), bukan port saja: dua
/// tujuan sama-sama port 1935 tetap terbedakan.
fn parse_proc_remote(addr: &str) -> Option<(String, u16)> {
    let (ip_hex, port_hex) = addr.rsplit_once(':')?;
    let port = u16::from_str_radix(port_hex, 16).ok()?;
    let ip = if ip_hex.len() == 8 {
        let v = u32::from_str_radix(ip_hex, 16).ok()?;
        std::net::Ipv4Addr::from(v.to_le_bytes()).to_string()
    } else if ip_hex.len() == 32 {
        let mut bytes = [0u8; 16];
        for i in 0..4 {
            let v = u32::from_str_radix(&ip_hex[i*8..i*8+8], 16).ok()?;
            bytes[i*4..i*4+4].copy_from_slice(&v.to_le_bytes());
        }
        std::net::Ipv6Addr::from(bytes).to_string()
    } else { return None; };
    Some((ip, port))
}
fn rtmp_conn_endpoints() -> Vec<(String, u16)> {
    let mut inode_ep: Vec<(String, (String, u16))> = Vec::new();
    for f in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(txt) = fs::read_to_string(f) else { continue };
        for line in txt.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 10 || cols[3] != "01" { continue; }
            if let Some(ep) = parse_proc_remote(cols[2]) {
                inode_ep.push((cols[9].to_string(), ep));
            }
        }
    }
    let mut eps = Vec::new();
    for pid in live_ffmpeg_pids().into_iter()
        .filter(|pid| !rain_cmdline(&proc_cmdline(*pid))) {
        if let Ok(rd) = fs::read_dir(format!("/proc/{}/fd", pid)) {
            for e in rd.flatten() {
                if let Ok(target) = fs::read_link(e.path()) {
                    let t = target.to_string_lossy();
                    if let Some(inode) = t.strip_prefix("socket:[")
                        .and_then(|v| v.strip_suffix(']')) {
                        if let Some((_, ep)) = inode_ep.iter().find(|(i, _)| i == inode) {
                            eps.push(ep.clone());
                        }
                    }
                }
            }
        }
    }
    eps
}
#[allow(dead_code)]
fn rtmp_conn_ports() -> Vec<u16> {
    rtmp_conn_endpoints().into_iter().map(|(_, p)| p).collect()
}
fn dest_host_of(d: &LiveDest) -> String {
    let srv = d.server.trim();
    let hostport = srv.split("://").nth(1).unwrap_or(srv)
        .split('/').next().unwrap_or("");
    hostport.rsplit_once(':')
        .filter(|(_, p)| p.parse::<u16>().is_ok())
        .map(|(h, _)| h.to_string())
        .unwrap_or_else(|| hostport.to_string())
}
fn dest_port_of(d: &LiveDest) -> u16 {
    let srv = d.server.trim();
    let hostport = srv.split("://").nth(1).unwrap_or(srv)
        .split('/').next().unwrap_or("");
    hostport.rsplit(':').next()
        .and_then(|v| if hostport.contains(':') { v.parse::<u16>().ok() } else { None })
        .unwrap_or(if srv.starts_with("rtmps://") { 443 } else { 1935 })
}
/// Resolusi host tujuan di-cache RAM 10 menit (DNS tidak
/// dipanggil tiap putaran supervisor).
fn dest_ips_cached(host: &str) -> Vec<String> {
    use std::net::ToSocketAddrs;
    static CACHE: std::sync::OnceLock<Mutex<std::collections::HashMap<String, (u64, Vec<String>)>>> =
        std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    if let Some((at, ips)) = cache.lock().unwrap().get(host).cloned() {
        if now().saturating_sub(at) < 600 { return ips; }
    }
    let ips: Vec<String> = format!("{}:1935", host).to_socket_addrs()
        .map(|it| it.map(|a| a.ip().to_string()).collect())
        .unwrap_or_default();
    cache.lock().unwrap().insert(host.to_string(), (now(), ips.clone()));
    ips
}
/// Tujuan yang kakinya tidak ESTABLISHED: (id, nama, kunci
/// stabil id+host:port). Kecocokan dari IP+port tujuan;
/// resolusi gagal = cadangan port saja, kunci tetap per tujuan.
fn dest_mati_detail(b: &Bakso) -> Vec<(String, String, String)> {
    let eps = rtmp_conn_endpoints();
    bakso_active_destinations(b).iter().filter(|d| {
        let port = dest_port_of(d);
        let ips = dest_ips_cached(&dest_host_of(d));
        if ips.is_empty() {
            !eps.iter().any(|(_, p)| *p == port)
        } else {
            !eps.iter().any(|(ip, p)| *p == port && ips.contains(ip))
        }
    }).map(|d| (d.id.clone(),
        if d.name.is_empty() { d.id.clone() } else { d.name.clone() },
        format!("{}@{}:{}", d.id, dest_host_of(d), dest_port_of(d))))
    .collect()
}
#[allow(dead_code)]
fn dest_mati_names(b: &Bakso) -> Vec<(String, String)> {
    dest_mati_detail(b).into_iter().map(|(id, n, _)| (id, n)).collect()
}
/// v1.0.156 state peringatan per cabang/kunci: peringatan
/// yang sama maks sekali per 30 menit walau cabang lain
/// menyela (dulu satu rtmp_warn_last bersama saling menimpa).
fn rtmp_warn_due(state: &mut std::collections::HashMap<String, u64>,
                 kunci: &str, now_s: u64) -> bool {
    match state.get(kunci) {
        Some(at) if now_s.saturating_sub(*at) < 1800 => false,
        _ => { state.insert(kunci.to_string(), now_s); true }
    }
}
/// Baca denyut status Warung Bakso (.bakso-status.json ditulis game
/// tiap ~2 detik): (umur detik, frame hitam, frame ffmpeg,
/// umur frame unik ms; -1 bila kode lama belum melaporkannya).
fn bakso_status(st: &Arc<State>) -> Option<(f64, bool, i64, f64)> {
    let txt = fs::read_to_string(bakso_dir(st).join(".bakso-status.json")).ok()?;
    let num = |k: &str| txt.split(&format!("\"{}\":", k)).nth(1)
        .and_then(|t| t.trim_start().split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).next())
        .and_then(|t| t.parse::<f64>().ok());
    let ts = num("ts")?;
    let now_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    Some((now_s - ts, num("black").unwrap_or(0.0) > 0.0,
          num("ffmpeg_frame").unwrap_or(-1.0) as i64,
          num("unique_age_ms").unwrap_or(-1.0)))
}

/// Sesi pacing yang BENAR-BENAR aktif di proses game (dari denyut
/// status segar), bukan sekadar isi main.py di disk. v1.0.93.
fn bakso_active_session(st: &Arc<State>) -> Option<i64> {
    let txt = fs::read_to_string(bakso_dir(st).join(".bakso-status.json")).ok()?;
    let num = |k: &str| txt.split(&format!("\"{}\":", k)).nth(1)
        .and_then(|t| t.trim_start().split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).next())
        .and_then(|t| t.parse::<f64>().ok());
    let ts = num("ts")?;
    let now_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    if now_s - ts > 15.0 { return None; }
    num("session_version").map(|v| v as i64)
}

/// Kesehatan egress dari denyut game v1.0.149:
/// (speed, write_max_ms, unik/dtk, kaki gagal/menit).
fn bakso_egress_health(st: &Arc<State>) -> Option<(f64, f64, f64, u32)> {
    let txt = fs::read_to_string(bakso_dir(st).join(".bakso-status.json")).ok()?;
    let num = |k: &str| txt.split(&format!("\"{}\":", k)).nth(1)
        .and_then(|t| t.trim_start().split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).next())
        .and_then(|t| t.parse::<f64>().ok());
    let ts = num("ts")?;
    let now_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    if now_s - ts > 15.0 { return None; }
    let speed = num("egress_speed")?;
    if speed < 0.0 { return None; }
    Some((speed, num("egress_write_max_ms").unwrap_or(0.0),
          num("egress_unik_per_detik").unwrap_or(-1.0),
          num("egress_slave_fails_60").unwrap_or(0.0) as u32))
}
/// Penonton platform segar dari denyut game (YouTube+TikTok);
/// None bila data tidak tersedia/basi.
fn bakso_viewers(st: &Arc<State>) -> Option<i64> {
    let txt = fs::read_to_string(bakso_dir(st).join(".bakso-status.json")).ok()?;
    let num = |k: &str| txt.split(&format!("\"{}\":", k)).nth(1)
        .and_then(|t| t.trim_start().split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).next())
        .and_then(|t| t.parse::<f64>().ok());
    let ts = num("ts")?;
    let now_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    if now_s - ts > 15.0 { return None; }
    let yt = num("viewers_youtube").unwrap_or(-1.0);
    let tt = num("viewers_tiktok").unwrap_or(-1.0);
    if yt < 0.0 && tt < 0.0 { return None; }
    Some(yt.max(0.0) as i64 + tt.max(0.0) as i64)
}
/// v1.0.163 anti black screen BAWAAN panel untuk SEMUA live:
/// poster/segmen idle tertanam binary (KEEPALIVE_IDLE_TS)
/// ditulis sekali ke tmpfs RAM lalu stream-copy (-c:v copy,
/// audio sunyi AAC 96k, nice +15, 1 thread) ke tujuan live
/// HANYA saat proses live mati (crash/restart/update/gagal
/// start/jeda backoff) dan bukan stop manual. Segmen eksternal
/// segmen-bakso/idle.ts bila ada tetap dipakai lebih dulu
/// (kualitas dinamis), tetapi TANPA manifest eksternal pun
/// keepalive jalan — itu sebab black screen v161/v162 hilang.
/// Keepalive dihentikan SEBELUM live start: satu stream key
/// tidak pernah berebut. Live utama/scene berbagi key yang
/// sama (bakso-keepalive); Hujan key kedua sendiri
/// (hujan-keepalive) dan tunduk pause darurat CPU.
const KEEPALIVE_APP: &str = "bakso-keepalive";
const KEEPALIVE_HUJAN_APP: &str = "hujan-keepalive";
/// Segmen idle di RAM: eksternal bila terpasang, selain itu
/// salinan tertanam. Kembalikan (path, label sumber).
fn keepalive_segment_ram(st: &Arc<State>) -> (PathBuf, &'static str) {
    let seg = bakso_dir(st).join("segmen-bakso/idle.ts");
    if seg.is_file() {
        if let Some(ram) = rain_ram_copy(&seg, "bakso-idle") {
            return (ram, "segmen eksternal RAM");
        }
        return (seg, "segmen eksternal");
    }
    let nama = format!("idle-tertanam-{}.ts", KEEPALIVE_IDLE_TS.len());
    for dir in [PathBuf::from("/dev/shm/hozin-panel-keepalive"),
                st.home.join("apps").join("keepalive")] {
        if fs::create_dir_all(&dir).is_err() { continue; }
        let dst = dir.join(&nama);
        if fs::metadata(&dst).map(|m| m.len() as usize == KEEPALIVE_IDLE_TS.len())
            .unwrap_or(false) {
            return (dst, "poster tertanam RAM");
        }
        let tmp = dir.join(format!(".tmp-{}", std::process::id()));
        if fs::write(&tmp, KEEPALIVE_IDLE_TS).is_ok()
            && fs::rename(&tmp, &dst).is_ok() {
            return (dst, "poster tertanam RAM");
        }
    }
    // Terakhir: tulis di folder Bakso (disk), tetap bukan hitam.
    let dst = bakso_dir(st).join("keepalive-idle.ts");
    let _ = fs::write(&dst, KEEPALIVE_IDLE_TS);
    (dst, "poster tertanam")
}
fn keepalive_stop_app(st: &Arc<State>, app: &str, siapa: &str) {
    if proc_running(st, &format!("app:{}", app)) {
        let _ = stop_proc(st, &format!("app:{}", app));
        elog(st, &format!("anti black screen: keepalive berhenti, {} mengambil alih stream key", siapa));
    }
}
fn keepalive_stop(st: &Arc<State>) {
    keepalive_stop_app(st, KEEPALIVE_APP, "live utama");
}
fn keepalive_hujan_stop(st: &Arc<State>) {
    keepalive_stop_app(st, KEEPALIVE_HUJAN_APP, "Hujan ASMR");
}
/// Inti keepalive generik: dests = (server, key) tujuan live.
fn keepalive_start_core(st: &Arc<State>, app: &str,
                        dests: &[(String, String)], alasan: &str) {
    if proc_running(st, &format!("app:{}", app)) || dests.is_empty() { return; }
    let khusus = |k: &str| k.chars().any(|c| "|[]'\"$`\\".contains(c));
    if dests.iter().any(|(_, k)| khusus(k)) { return; }
    let (ram, sumber) = keepalive_segment_ram(st);
    let mut envs: Vec<(String, String)> = Vec::new();
    let mut slaves: Vec<String> = Vec::new();
    for (i, (server, key)) in dests.iter().enumerate() {
        envs.push((format!("KEEPALIVE_DEST_{}", i),
                   format!("{}/{}", server.trim().trim_end_matches('/'), key)));
        slaves.push(format!("[f=flv:rtmp_buffer=100:tcp_nodelay=1:flush_packets=1:onfail=ignore]$KEEPALIVE_DEST_{}", i));
    }
    // -c:v copy dari RAM: CPU hanya mengirim paket + AAC sunyi.
    // Stderr disensor: URL RTMP utuh (termasuk key) tidak ke log.
    let cmd = format!(
        "nice -n 15 ffmpeg -hide_banner -nostats -loglevel warning -threads 1 -stream_loop -1 -re -i {} -f lavfi -i anullsrc=channel_layout=stereo:sample_rate=44100 -map 0:v -map 1:a -c:v copy -c:a aac -b:a 96k -ar 44100 -ac 2 -avoid_negative_ts make_zero -flush_packets 1 -use_fifo 1 -fifo_options queue_size=30:drop_pkts_on_overflow=1:attempt_recovery=1:recover_any_error=1:max_recovery_attempts=100:recovery_wait_time=30:restart_with_keyframe=1 -f tee '{}' 2>&1 | python3 -u -c 'import os,sys; ks=[v for k,v in os.environ.items() if k.startswith(\"KEEPALIVE_DEST_\")]; [print(l.replace(k,\"***\") if k else l,end=\"\") for l in sys.stdin for k in ks[:1]]'",
        ram.display(), slaves.join("|"));
    if start_proc_env(st, &format!("app:{}", app), &cmd,
                      &bakso_dir(st).to_string_lossy(), &envs).is_ok() {
        elog(st, &format!("anti black screen: keepalive {} stream-copy jalan ({})", sumber, alasan));
    }
}
fn keepalive_dests_bakso(b: &Bakso) -> Vec<(String, String)> {
    bakso_active_destinations(b).into_iter()
        .map(|d| (d.server, d.key)).collect()
}
fn keepalive_start(st: &Arc<State>, b: &Bakso) {
    if proc_running(st, &format!("app:{}", BAKSO_APP))
        || manual_off_contains(st, &format!("app:{}", BAKSO_APP)) { return; }
    keepalive_start_core(st, KEEPALIVE_APP, &keepalive_dests_bakso(b),
        "Warung Bakso crash/restart/update/gagal start");
}
/// Scene katalog berbagi tujuan/key live utama yang sama.
fn keepalive_start_scene(st: &Arc<State>, b: &Bakso) {
    if proc_running(st, &format!("app:{}", LIVE_SCENE_APP)) { return; }
    keepalive_start_core(st, KEEPALIVE_APP, &keepalive_dests_bakso(b),
        "scene katalog crash/restart/gagal start");
}
/// Hujan ASMR key kedua (+Telegram bila sumbernya Hujan).
/// Tunduk rain_enabled/manual-off; pause darurat CPU
/// menghentikannya dari supervisor (tidak melawan anti-lag).
fn keepalive_hujan_start(st: &Arc<State>, b: &Bakso) {
    if !b.rain_enabled
        || proc_running(st, &format!("app:{}", RAIN_APP))
        || manual_off_contains(st, &format!("app:{}", RAIN_APP)) { return; }
    let mut dests: Vec<(String, String)> = Vec::new();
    if !b.rain_key.is_empty() {
        dests.push((b.rain_server.clone(), b.rain_key.clone()));
    }
    if bakso_telegram_ke_hujan(b) {
        if let Some(d) = bakso_telegram_dest(b) {
            dests.push((d.server, d.key));
        }
    }
    keepalive_start_core(st, KEEPALIVE_HUJAN_APP, &dests,
        "Hujan ASMR crash/restart/gagal start/jeda circuit breaker");
}
fn bakso_brutal_supervisor(st: Arc<State>) {
    let key = format!("app:{}", BAKSO_APP);
    let mut fails: u32 = 0;
    let mut next = Instant::now();
    let mut started: Option<Instant> = None;
    let mut was_running = false;
    let mut hot_pending: Option<Instant> = None; // main.py baru ditulis, menunggu ack hot-reload game
    let uji_auto_done = bakso_uji_auto_done(&st); // Uji Ramai otomatis versi ini sudah jalan?
    let uji_auto_next = Instant::now(); // jeda percobaan otomatis (game belum siap menerima event)
    let mut flush_tick: u32 = 0;
    let mut scene_fails: u32 = 0;
    let mut scene_since: Option<Instant> = None;
    let mut scene_name = String::new();
    let mut scene_old_checked = false; // scene warisan update/restart sudah diperiksa?
    let mut health_bad_since: Option<Instant> = None; // keluaran bakso tidak sehat sejak
    let mut health_restarts: Vec<Instant> = Vec::new(); // batas restart pengaman
    let mut last_ffmpeg_frame: i64 = -1;
    let mut last_ffmpeg_frame_at = Instant::now();
    let mut scene_conn_bad_since: Option<Instant> = None;
    let mut rtmp_zero_since: Option<Instant> = None; // RTMP 0 menetap sejak (v1.0.90)
    let mut session_apply_seen: Option<(i64, Instant)> = None; // sesi baru terlihat sejak (v1.0.93)
    let mut session_apply_blocked_for: i64 = 0; // anti-loop penerapan sesi
    let mut health_good_since: Option<Instant> = None;
    let mut egress_healthy_since: Option<Instant> = None;
    let mut egress_last_change: Option<Instant> = None;
    let mut rtmp_warn_state: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
    let mut rtmp_was_bad = false;
    let mut bakso_death_cause = String::new();
    let mut manual_stop_logged = false;
    let mut session_delay_logged_for: i64 = 0;
    let mut dest_mati_sejak: std::collections::HashMap<String, Instant> = std::collections::HashMap::new();
    let backoff = |f: u32| Duration::from_millis((500u64 << f.min(2)).min(2000));
    loop {
        std::thread::sleep(Duration::from_secs(2)); // v1.0.153 supervisor Bakso 2 detik, deteksi mati tetap <5 detik
        flush_tick += 1;
        if flush_tick % 10 == 0 { saweria_flush_pending(&st); }
        let b = st.bakso.lock().unwrap().clone();
        // Penjaga yatim: active bakso tetapi proses scene katalog
        // masih hidup (warisan update/ffmpeg memegang RTMP) -> bunuh.
        if flush_tick % 10 == 0
            && !LIVE_SCENE_IDS.contains(&b.active_live.as_str())
            && proc_running(&st, &key)
            && !live_scene_old_pids(&st).is_empty() {
            elog(&st, "watchdog: proses scene katalog yatim saat active_live bakso, dibersihkan paksa");
            live_scene_cleanup_old(&st);
        }
        // Durasi scene habis: otomatis balik Warung Bakso (default),
        // diperiksa sebelum syarat destinasi supaya mode demo pun balik.
        if LIVE_SCENE_IDS.contains(&b.active_live.as_str()) && b.scene_until > 0 && now() >= b.scene_until {
            elog(&st, &format!("durasi scene '{}' habis, otomatis kembali ke Warung Bakso Live", b.active_live));
            live_scene_cleanup_old(&st);
            { let mut bb = st.bakso.lock().unwrap(); bb.active_live = "bakso".into(); bb.scene_until = 0; }
            bakso_save(&st);
            scene_fails = 0; scene_since = None; scene_name.clear();
            was_running = false; started = None; next = Instant::now();
            continue;
        }
        if bakso_active_destinations(&b).is_empty() { was_running = false; started = None; continue; }
        // Satu live pada satu waktu: bila aplikasi katalog yang aktif,
        // supervisor menjaga scene itu, bukan memaksa Warung Bakso.
        if LIVE_SCENE_IDS.contains(&b.active_live.as_str()) {
            health_bad_since = None; health_good_since = None;
            // Watchdog scene: gagal start / proses mati berulang /
            // denyut macet / pembaca chat tidak sehat >2 menit ->
            // otomatis kembali ke Warung Bakso, sebabnya di log.
            // Layar kosong menunggu selamanya tidak dibiarkan.
            if scene_name != b.active_live {
                scene_name = b.active_live.clone();
                scene_fails = 0; scene_since = Some(Instant::now());
            }
            // v1.0.110 penjaga live: scene warisan update/restart
            // yang masih hidup TIDAK direstart hanya karena diadopsi
            // atau berkasnya beda versi. Kode scene baru berlaku
            // pada start scene berikutnya; live yang jalan lanjut.
            // Scene macet sungguhan tetap jatuh ke fallback watchdog
            // di bawah (denyut/chat/RTMP), bukan dibunuh di sini.
            if !scene_old_checked {
                scene_old_checked = true;
                let disk = fs::read_to_string(live_scene_dir(&st).join("live_scenes.py"))
                    .unwrap_or_default();
                if proc_running(&st, &format!("app:{}", LIVE_SCENE_APP))
                    && !disk.is_empty() && disk != LIVE_SCENES_PY {
                    elog(&st, &format!("penjaga live: scene '{}' kode lama dipertahankan supaya live tidak putus; kode panel v{} berlaku pada start scene berikutnya", b.active_live, VERSION));
                }
            }
            let running = proc_running(&st, &format!("app:{}", LIVE_SCENE_APP));
            let mut fallback = String::new();
            if running {
                let status = fs::read_to_string(
                    live_scene_dir(&st).join("scene-status.json"))
                    .unwrap_or_default();
                let num = |k: &str| status.split(&format!("\"{}\":", k)).nth(1)
                    .and_then(|t| t.trim_start().split(|c: char| !(c.is_ascii_digit() || c == '.')).next())
                    .and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0);
                let now_s = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs_f64()).unwrap_or(0.0);
                let umur = scene_since.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                if umur > 45 && now_s - num("ts") > 30.0 {
                    fallback = "denyut scene macet >30 detik".into();
                } else if umur > 120 && num("chat_ok") > 0.0
                    && now_s - num("chat_ok") > 90.0 {
                    fallback = "pembaca chat scene tidak sehat >90 detik".into();
                } else if umur > 120 && num("chat_ok") == 0.0 {
                    fallback = "chat scene tidak pernah terhubung dalam 2 menit".into();
                }
                if fallback.is_empty() && umur > 60 { scene_fails = 0; }
                // Kaki RTMP scene mati diam-diam (tee onfail=ignore):
                // koneksi kurang dari tujuan aktif >30 detik -> bakso.
                if fallback.is_empty() && umur > 60 {
                    kill_extra_live_ffmpeg(&st, &b.active_live);
                    let want = bakso_active_destinations(&b).len();
                    let got = rtmp_conn_count(&dest_ports(&b));
                    if got > 0 { rtmp_zero_since = None; }
                    if want > 0 && got == 0 {
                        let since = *scene_conn_bad_since.get_or_insert(Instant::now());
                        if since.elapsed() > Duration::from_secs(90) {
                            fallback = format!("koneksi RTMP scene {}/{} tujuan aktif menetap 90 detik", got, want);
                        }
                    } else {
                        scene_conn_bad_since = None;
                    }
                }
            } else {
                let now_active = st.bakso.lock().unwrap().active_live.clone();
                if now_active == b.active_live {
                    keepalive_stop(&st); // satu stream key: keepalive mati dulu
                    match live_scene_start(&st, &b.active_live.clone(), false) {
                        Ok(()) => {
                            scene_since = Some(Instant::now());
                            elog(&st, &format!("supervisor: scene katalog '{}' dihidupkan lagi", b.active_live));
                        }
                        Err(e) => {
                            keepalive_start_scene(&st, &b); // anti black screen selama jeda gagal start scene
                            scene_fails += 1;
                            elog(&st, &format!("PERINGATAN supervisor scene '{}' gagal ({}x): {}", b.active_live, scene_fails, e));
                            if scene_fails >= 3 {
                                fallback = format!("gagal start {}x: {}", scene_fails, e);
                            }
                        }
                    }
                }
            }
            if !fallback.is_empty() {
                elog(&st, &format!("watchdog: scene '{}' {}, otomatis kembali ke Warung Bakso Live",
                                  b.active_live, fallback));
                live_scene_cleanup_old(&st);
                { let mut bb = st.bakso.lock().unwrap(); bb.active_live = "bakso".into(); bb.scene_until = 0; }
                bakso_save(&st);
                scene_fails = 0; scene_since = None; scene_name.clear();
                was_running = false; started = None; next = Instant::now();
                continue;
            }
            was_running = false; started = None; continue;
        }
        // Stop manual Kas menang atas mode brutal (v1.0.119):
        // tidak dihidupkan lagi sampai Start/Restart manual.
        if manual_off_contains(&st, &key) {
            keepalive_stop(&st); // stop manual = tidak ada keepalive
            if was_running && !manual_stop_logged {
                manual_stop_logged = true;
                bakso_death_cause = "stop manual dari panel".into();
                elog(&st, "Warung Bakso berhenti: sebab stop manual dari panel; supervisor tidak menghidupkan lagi sampai Start manual");
            }
            was_running = false; started = None; continue;
        }
        manual_stop_logged = false;
        // v1.0.149: anggaran egress persisten mengikuti bukti
        // kesehatan game, diperiksa tiap 30 detik. Perubahan
        // berlaku pada start/restart Bakso/Hujan berikutnya;
        // sesi game sendiri menurunkan bitrate lebih cepat
        // bila write/frame memburuk, jadi panel tidak perlu
        // memutus live hanya untuk mengganti anggaran.
        if flush_tick % 60 == 0 && proc_running(&st, &key) {
            if let Some((speed, write_ms, unik, fails)) = bakso_egress_health(&st) {
                let sehat = speed >= 0.98 && write_ms <= 160.0
                    && (unik < 0.0 || unik >= 17.0) && fails == 0;
                if sehat {
                    if egress_healthy_since.is_none() {
                        egress_healthy_since = Some(Instant::now());
                    }
                } else { egress_healthy_since = None; }
                let sehat_detik = egress_healthy_since
                    .map(|t| t.elapsed().as_secs()).unwrap_or(0);
                let plan = egress_plan_bakso(&b);
                let (_rx, tx_kib_s, ..) = net_sample(&st);
                let berikut = egress_budget_berikutnya(
                    b.egress_budget_kbps, speed, write_ms,
                    if unik < 0.0 { 20.0 } else { unik }, fails,
                    sehat_detik, tx_kib_s * 8.192, plan.terencana_kbps);
                let jeda_ok = egress_last_change
                    .map(|t| t.elapsed() > Duration::from_secs(300))
                    .unwrap_or(true);
                if berikut != egress_budget_clamp(b.egress_budget_kbps) && jeda_ok {
                    {
                        let mut bb = st.bakso.lock().unwrap();
                        bb.egress_budget_kbps = berikut;
                    }
                    bakso_save(&st);
                    egress_last_change = Some(Instant::now());
                    egress_healthy_since = None;
                    elog(&st, &format!(
                        "egress adaptif: anggaran {}k -> {}k (speed {:.2}x write_max {:.0}ms unik {:.1}/dtk kaki_gagal {}/menit sehat {} detik); berlaku start/restart berikutnya, Hujan mengalah lebih dulu",
                        egress_budget_clamp(b.egress_budget_kbps), berikut,
                        speed, write_ms, unik, fails, sehat_detik));
                }
            }
        }
        // Entri aplikasi dipastikan ada; pilihan auto-start Kas
        // TIDAK dipaksa aktif lagi (dulu tiap 500ms ditimpa).
        {
            let mut apps = st.apps.lock().unwrap();
            if !apps.iter().any(|a| a.name == BAKSO_APP) {
                apps.push(App { name: BAKSO_APP.into(), command: "python3 main.py".into(),
                    cwd: bakso_dir(&st).to_string_lossy().into_owned(), autostart: true });
                drop(apps); st.save_apps();
                elog(&st, "entri aplikasi Warung Bakso dibuat lagi (auto-start aktif bawaan)");
            }
        }
        if proc_running(&st, &key) {
            // Pengaman keluaran v1.0.81: shell hidup bukan bukti live
            // sehat. Denyut basi/hitam, frame ffmpeg macet, atau
            // koneksi RTMP kurang dari tujuan aktif >30 detik =
            // restart Warung Bakso bersih (batas 3x/10 menit).
            if flush_tick % 10 == 0
                && started.map(|t| t.elapsed() > Duration::from_secs(60)).unwrap_or(false) {
                kill_extra_live_ffmpeg(&st, "bakso");
                let mut sebab = String::new();
                let umur_proses = started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                match bakso_status(&st) {
                    Some((umur, hitam, ff, unique_age_ms)) => {
                        if ff != last_ffmpeg_frame {
                            last_ffmpeg_frame = ff;
                            last_ffmpeg_frame_at = Instant::now();
                        }
                        if unique_age_ms > 8000.0 {
                            // Suara benar + frame ffmpeg maju tetapi
                            // frame UNIK berhenti = gerakan freeze.
                            sebab = format!("freeze gerakan Warung Bakso: frame unik berhenti {:.0} detik (suara/ffmpeg tetap jalan)", unique_age_ms / 1000.0);
                        } else if umur > 15.0 && umur_proses > 180 {
                            sebab = format!("freeze denyut Warung Bakso basi {:.0} detik", umur);
                        } else if hitam && ff >= 0
                            && last_ffmpeg_frame_at.elapsed() > Duration::from_secs(30) {
                            // Hitam SENDIRI bukan sebab restart
                            // (v1.0.85): frame malam/deteksi sesaat
                            // bisa hitam padahal live sehat dan frame
                            // maju. Hitam + frame macet = bukti kuat.
                            sebab = "frame Warung Bakso hitam dan frame ffmpeg macet >30 detik".into();
                        } else if ff >= 0
                            && last_ffmpeg_frame_at.elapsed() > Duration::from_secs(30) {
                            sebab = "frame ffmpeg Warung Bakso macet >30 detik".into();
                        }
                    }
                    None => {
                        // Proses baru (prewarm lambat di sandbox) atau
                        // kode lama warisan: beri 180 detik sebelum
                        // denyut hilang dianggap bukti mati.
                        if umur_proses > 180 {
                            sebab = "denyut status Warung Bakso tidak ada".into();
                        }
                    }
                }
                if sebab.is_empty() {
                    let want = bakso_active_destinations(&b).len();
                    let got = rtmp_conn_count(&dest_ports(&b));
                    if got > 0 { rtmp_zero_since = None; }
                    if want > 0 && got == 0 {
                        // v1.0.90: RTMP 0 SENDIRI bukan sebab restart
                        // cepat. Di titik ini denyut segar dan frame
                        // ffmpeg maju (sebab lain kosong), jadi live
                        // terbukti jalan; penghitung TCP bisa salah
                        // baca (port tujuan, IPv6, race fd) dan
                        // me-restart bakso karenanya memutus live
                        // sehat ~1 jam (log Kas 27 Des). Kaki ingest
                        // benar-benar mati menetap 10 menit penuh
                        // baru direstart sekali.
                        let since = *rtmp_zero_since.get_or_insert(Instant::now());
                        if since.elapsed() > Duration::from_secs(90) {
                            sebab = format!("koneksi RTMP {}/{} tujuan aktif menetap 90 detik (kaki ingest mati, restart menyambung key sama)", got, want);
                        } else {
                            rtmp_was_bad = true;
                            if rtmp_warn_due(&mut rtmp_warn_state, &format!("nol:0/{}", want), now()) {
                                elog(&st, &format!("peringatan keluaran: koneksi RTMP {}/{} terbaca 0 tetapi frame ffmpeg maju; live tidak direstart (penghitung TCP bisa salah baca)", got, want));
                            }
                        }
                    } else if want > 1 && got < want {
                        // Satu tujuan sekunder mati tidak boleh
                        // mematikan live utama yang sehat. Log hanya
                        // saat berubah + pengingat 30 menit, menyebut
                        // tujuan mati tanpa key. Kaki mati >10 menit
                        // dicatat: planner/start berikutnya berhenti
                        // menghitung/mengirim ke sana.
                        rtmp_was_bad = true;
                        let mati = dest_mati_detail(&b);
                        for (id, _, _) in &mati {
                            let sejak = *dest_mati_sejak.entry(id.clone())
                                .or_insert(Instant::now());
                            if sejak.elapsed() >= Duration::from_secs(600) {
                                let mut dead = dead_dest_ids().lock().unwrap();
                                if !dead.iter().any(|(d, _)| d == id) {
                                    dead.push((id.clone(), now().saturating_sub(600)));
                                    elog(&st, &format!("kaki tujuan '{}' mati >10 menit; planner egress dan start berikutnya berhenti menghitung/mengirim ke sana sampai terbukti hidup lagi", id));
                                }
                            }
                        }
                        dest_mati_sejak.retain(|id, _| mati.iter().any(|(m, _, _)| m == id));
                        let nama: Vec<String> = mati.iter().map(|(_, n, _)| n.clone()).collect();
                        let kunci = format!("mati:{}", mati.iter().map(|(_, _, k)| k.clone()).collect::<Vec<_>>().join(","));
                        if rtmp_warn_due(&mut rtmp_warn_state, &kunci, now()) {
                            elog(&st, &format!("peringatan keluaran: koneksi RTMP {}/{} tujuan aktif; kaki mati: {}; live utama tidak direstart", got, want,
                                if nama.is_empty() { "tidak teridentifikasi".to_string() } else { nama.join(", ") }));
                        }
                        // Ringkasan berkala kaki mati menetap >1 jam.
                        for (id, nama_mati, kunci_mati) in &mati {
                            if dest_mati_sejak.get(id).map(|t| t.elapsed() >= Duration::from_secs(3600)).unwrap_or(false)
                                && rtmp_warn_due(&mut rtmp_warn_state, &format!("ringkasan:{}", kunci_mati), now()) {
                                elog(&st, &format!("ringkasan keluaran: kaki tujuan {} ({}) masih mati >1 jam; live utama tetap jalan, planner tidak menghitung kaki ini", nama_mati, kunci_mati));
                            }
                        }
                    } else {
                        dest_mati_sejak.clear();
                        if rtmp_was_bad {
                            elog(&st, "koneksi RTMP semua tujuan aktif lagi");
                            rtmp_was_bad = false;
                        }
                    }
                }
                // v1.0.151 audit main.py mulai 23:24 lalu 23:27:
                // watchdog 120 dtk bisa me-restart live yang egress
                // game-nya sehat (speed>=0,98 write<=160 unik>=17
                // kaki 0) hanya dari salah baca RTMP/frame/denyut.
                // Freeze unik terbukti tetap direstart; sebab lain
                // dibatalkan selama egress sehat.
                if !sebab.is_empty() && !sebab.contains("freeze gerakan") {
                    if let Some((speed, write_ms, unik, fails)) = bakso_egress_health(&st) {
                        if speed >= 0.98 && write_ms <= 160.0
                            && (unik < 0.0 || unik >= 17.0) && fails == 0 {
                            if rtmp_warn_due(&mut rtmp_warn_state, &format!("veto:{}", sebab), now()) {
                                elog(&st, &format!("watchdog keluaran: '{}' diabaikan, egress game sehat (speed {:.2}x write_max {:.0}ms unik {:.1}/dtk kaki_gagal {}); live tidak direstart", sebab, speed, write_ms, unik, fails));
                            }
                            sebab.clear();
                            rtmp_zero_since = None;
                        }
                    }
                }
                if sebab.is_empty() {
                    // Sebab berkedip (flapping) tidak boleh mereset
                    // konfirmasi: reset hanya sesudah sehat 60 detik.
                    let good = *health_good_since.get_or_insert(Instant::now());
                    if good.elapsed() > Duration::from_secs(60) {
                        health_bad_since = None;
                    }
                } else {
                    health_good_since = None;
                    if health_bad_since.is_none() {
                        elog(&st, &format!("watchdog keluaran: terdeteksi tidak sehat ({}); menunggu konfirmasi sebelum restart", sebab));
                    }
                    let since = *health_bad_since.get_or_insert(Instant::now());
                    // v1.0.85: konfirmasi 120 detik (v1.0.84: 60):
                    // CPU jenuh membuat denyut/frame/RTMP terlihat
                    // macet padahal live sehat (speed kembali
                    // 1,00x sendiri); restart palsu berulang memutus
                    // live yang sebelumnya jalan berjam-jam. Live
                    // benar-benar mati tetap direstart, hanya 1
                    // menit lebih lambat.
                    // Freeze terbukti (frame unik berhenti) tidak
                    // menunggu 120 detik: konfirmasi 10 detik cukup,
                    // penonton tidak menatap gambar diam 2 menit.
                    let confirm_secs = if sebab.contains("freeze") { 10 } else { 120 };
                    if since.elapsed() > Duration::from_secs(confirm_secs) {
                        health_restarts.retain(|t| t.elapsed() < Duration::from_secs(600));
                        // Batas anti-loop, tetapi tidak pernah
                        // menyerah permanen: sesudah 5 menit tanpa
                        // restart pengaman, satu restart lagi boleh.
                        if health_restarts.len() < 2
                            || health_restarts.last().map(|t| t.elapsed() > Duration::from_secs(600)).unwrap_or(true) {
                            health_restarts.push(Instant::now());
                            bakso_death_cause = format!("watchdog keluaran: {}", sebab);
                            elog(&st, &format!("watchdog keluaran: {}; Warung Bakso direstart bersih supaya live tampil lagi", sebab));
                            health_bad_since = None;
                            last_ffmpeg_frame = -1;
                            last_ffmpeg_frame_at = Instant::now();
                            bakso_cleanup_old(&st);
                            kill_extra_live_ffmpeg(&st, "bakso");
                            was_running = false; started = None; next = Instant::now();
                            continue;
                        } else if flush_tick % 120 == 0 {
                            elog(&st, &format!("watchdog keluaran: {} tetapi batas restart 2x/10 menit tercapai; menunggu 10 menit", sebab));
                        }
                    }
                }
            }
            // FULL AUTO: main.py versi panel ini ditulis atomik; game yang
            // sedang live hot-reload sendiri (ffmpeg tidak putus, state
            // lanjut) dan menulis ack hash. Ack tidak datang 10 detik
            // (game lama tanpa hot-reload / gagal muat) -> restart game
            // sekali sebagai cadangan, tetap tanpa campur tangan Kas.
            // Bukti penerapan sesi: denyut game melaporkan
            // session_version aktif; cocok = penanda dibersihkan
            // dan dicatat sekali di log panel.
            {
                let marker = bakso_dir(&st).join(".bakso-session-applied");
                if marker.exists() {
                    let sess0 = |txt: &str| txt.lines().find_map(|l| l.trim().strip_prefix("SESSION_VERSION ="))
                        .and_then(|v| v.split_whitespace().next()).and_then(|v| v.parse::<i64>().ok()).unwrap_or(1);
                    if bakso_active_session(&st) == Some(sess0(BAKSO_MAIN_PY)) {
                        let _ = fs::remove_file(&marker);
                        elog(&st, &format!("kode sesi Warung Bakso v{} terbukti aktif di proses live (denyut status game)", sess0(BAKSO_MAIN_PY)));
                    }
                }
            }
            // v1.0.110: main.py 470KB tidak dibaca tiap 500ms;
            // cek kode/sesi cukup tiap 10 detik (ack hot-reload
            // tetap dicek tiap putaran selama pending).
            if flush_tick % 20 != 0 && hot_pending.is_none() {
                if !was_running { was_running = true; started = Some(Instant::now()); }
                continue;
            }
            let cur = fs::read_to_string(bakso_dir(&st).join("main.py")).unwrap_or_default();
            if cur != BAKSO_MAIN_PY {
                // Kode sesi/pacing berubah: hot-reload scene saja tidak
                // mengganti loop pacing/ffmpeg lama, jadi restart sekali.
                let sess = |txt: &str| txt.lines().find_map(|l| l.trim().strip_prefix("SESSION_VERSION ="))
                    .and_then(|v| v.split_whitespace().next()).and_then(|v| v.parse::<i64>().ok()).unwrap_or(1);
                if sess(&cur) != sess(BAKSO_MAIN_PY) {
                    // v1.0.93: mempertahankan sesi lama tanpa batas
                    // terbukti membuat perbaikan pacing tidak pernah
                    // aktif (log Kas: panel v1.0.92, live masih
                    // pacing v1.0.91, slot terlewat+duplikat naik,
                    // suara rusak). Kode sesi/ffmpeg tidak bisa
                    // hot-reload, jadi terapkan SEKALI secara
                    // terkendali: debounce 10 detik (update beruntun
                    // tidak restart berkali-kali), satu instance
                    // (proses lama dibersihkan sampai mati sebelum
                    // start baru menulis main.py), state game lanjut
                    // dari database, penanda anti-loop maks 2x/10
                    // menit per versi sesi.
                    let want_sess = sess(BAKSO_MAIN_PY);
                    // v1.0.110 penjaga live: sesi baru TIDAK diterapkan
                    // dengan membunuh live yang sehat. Denyut segar
                    // (<=15 detik) = live lanjut dengan sesi lama;
                    // sesi baru berlaku pada restart alami/manual
                    // berikutnya (bakso_start menulis main.py baru).
                    // Live tidak sehat tetap jalur restart terkendali
                    // di bawah.
                    let denyut_segar = bakso_status(&st)
                        .map(|(umur, _, _, _)| umur <= 15.0).unwrap_or(false);
                    // v1.0.136: penanda SESSION_APPLY_SEGERA di kode
                    // tertanam = sesi ini memuat perbaikan thread
                    // lama (supervisor chat) yang tidak ikut
                    // hot-reload. Menundanya selama denyut segar
                    // berarti perbaikan tidak pernah aktif di live
                    // yang sehat (terbukti chat v1.0.134/135).
                    // Terapkan SEKALI lewat jalur restart cepat
                    // terkendali di bawah (debounce 10 dtk +
                    // anti-loop penanda persisten tetap berlaku);
                    // sesi tanpa penanda tetap ditunda seperti dulu.
                    let apply_segera = BAKSO_MAIN_PY
                        .contains("SESSION_APPLY_SEGERA = 1");
                    if denyut_segar && !apply_segera {
                        if session_apply_blocked_for != want_sess {
                            session_apply_blocked_for = want_sess;
                            // v1.0.136: sesi render/pacing tetap
                            // ditunda supaya live tidak putus,
                            // TETAPI main.py baru tetap ditulis:
                            // supervisor chat di proses game
                            // melihat SESSION_VERSION berkas
                            // berubah dan memperbarui dirinya
                            // tanpa restart render/RTMP. Tanpa
                            // penulisan ini perbaikan chat
                            // tertunda tanpa batas (terbukti
                            // v35/v36 tidak pernah aktif).
                            let _ = bakso_write_main(&st);
                            elog(&st, &format!("penjaga live: kode sesi Warung Bakso v{} ditunda supaya live tidak putus (aktif v{}, denyut segar); main.py baru ditulis supaya supervisor chat memperbarui diri tanpa restart, sesi render berlaku pada restart alami/manual berikutnya", want_sess, sess(&cur)));
                        }
                        if !was_running { was_running = true; started = Some(Instant::now()); }
                        continue;
                    }
                    let seen_at = match session_apply_seen {
                        Some((v, t)) if v == want_sess => t,
                        _ => {
                            session_apply_seen = Some((want_sess, Instant::now()));
                            elog(&st, &format!("kode sesi Warung Bakso baru v{} terdeteksi (aktif v{}); diterapkan otomatis sekali dalam 10 detik (restart cepat terkendali, satu instance, state lanjut)", want_sess, sess(&cur)));
                            Instant::now()
                        }
                    };
                    if seen_at.elapsed() < Duration::from_secs(10) {
                        if !was_running { was_running = true; started = Some(Instant::now()); }
                        continue;
                    }
                    // v1.0.156: live ramai (>=5 penonton platform
                    // segar) menunda restart penerapan sesi maks
                    // 30 menit sejak terdeteksi; sesudah itu tetap
                    // diterapkan. Data penonton tidak ada = jalan.
                    if seen_at.elapsed() < Duration::from_secs(1800) {
                        let penonton_opt = bakso_viewers(&st);
                        let speed_buruk = bakso_egress_health(&st).map(|(sp,wr,_,_)| sp < 0.9 || wr > 160.0).unwrap_or(false);
                        if let Some(penonton) = penonton_opt {
                            if penonton >= 5 || speed_buruk {
                                if session_delay_logged_for != want_sess {
                                    session_delay_logged_for = want_sess;
                                    elog(&st, &format!("penerapan kode sesi v{} ditunda: live ramai/speed buruk ({} penonton); diterapkan saat penonton <5 dan speed sehat atau maks 30 menit sejak terdeteksi", want_sess, penonton));
                                }
                                if !was_running { was_running = true; started = Some(Instant::now()); }
                                continue;
                            }
                        }
                    }
                    // Penanda persisten anti-loop.
                    let marker = bakso_dir(&st).join(".bakso-session-applied");
                    let (mut attempts, mut last_at) = (0u32, 0u64);
                    if let Ok(txt) = fs::read_to_string(&marker) {
                        let mut it = txt.split_whitespace();
                        let mv = it.next().and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
                        if mv == want_sess {
                            attempts = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                            last_at = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                        }
                    }
                    if attempts >= 2 && now().saturating_sub(last_at) < 600 {
                        if session_apply_blocked_for != want_sess {
                            elog(&st, &format!("PERINGATAN penerapan kode sesi v{} sudah dicoba {}x dalam 10 menit tetapi sesi aktif belum berganti; tidak diulang supaya live tidak restart beruntun", want_sess, attempts));
                        }
                        session_apply_blocked_for = want_sess;
                        if !was_running { was_running = true; started = Some(Instant::now()); }
                        continue;
                    }
                    // v1.0.94: sesudah 10 menit anti-loop lepas lagi
                    // (sebelumnya blocked permanen dalam umur panel).
                    if session_apply_blocked_for == want_sess {
                        session_apply_blocked_for = 0;
                        attempts = 0;
                    }
                    let _ = fs::write(&marker, format!("{} {} {}\n", want_sess, attempts + 1, now()));
                    let t0 = Instant::now();
                    bakso_death_cause = format!("penerapan kode sesi v{}", want_sess);
                    elog(&st, &format!("menerapkan kode sesi Warung Bakso v{} sekarang: restart cepat terkendali (satu instance, tidak dobel)", want_sess));
                    bakso_cleanup_old(&st);
                    kill_extra_live_ffmpeg(&st, "bakso");
                    elog(&st, &format!("proses Warung Bakso lama berhenti dalam {} ms; start sesi baru sekarang", t0.elapsed().as_millis()));
                    session_apply_seen = None;
                    hot_pending = None;
                    health_bad_since = None; health_good_since = None;
                    last_ffmpeg_frame = -1; last_ffmpeg_frame_at = Instant::now();
                    was_running = false; started = None; next = Instant::now();
                    continue;
                }
                session_apply_seen = None;
                if bakso_write_main(&st).is_ok() && hot_pending.is_none() {
                    hot_pending = Some(Instant::now());
                    elog(&st, "game Warung Bakso versi baru ditulis; live hot-reload otomatis tanpa restart");
                }
            } else if let Some(since) = hot_pending {
                let ack = fs::read_to_string(bakso_dir(&st).join(".bakso-code-ack"))
                    .unwrap_or_default();
                let want = hex(&sha256(BAKSO_MAIN_PY.as_bytes()));
                if ack.trim() == want {
                    hot_pending = None;
                    elog(&st, "hot-reload Warung Bakso berhasil: game baru tampil di live, state dilanjutkan");
                } else if ack.trim() == format!("gagal:{}", want) {
                    // Audit black screen v1.0.57: update gagal muat bukan
                    // alasan membunuh live. Kode lama yang sehat tetap
                    // jalan; restart hanya membuat celah hitam.
                    hot_pending = None;
                    elog(&st, "hot-reload Warung Bakso gagal muat; kode lama tetap live, tidak direstart");
                } else if since.elapsed() > Duration::from_secs(30) {
                    hot_pending = None;
                    if bakso_preview_frame().is_some()
                        || bakso_status(&st).map(|(umur, _, _, _)| umur <= 15.0).unwrap_or(false) {
                        // Game terbukti hidup dan frame segar (<5 dtk di
                        // sisi game): jangan restart live hanya karena
                        // ack hilang/terlambat.
                        elog(&st, "ack hot-reload tidak datang tetapi frame Warung Bakso segar; live tidak direstart");
                    } else {
                        bakso_death_cause = "hot-reload tidak terkonfirmasi dan pratinjau basi".into();
                        elog(&st, "hot-reload tidak terkonfirmasi dan pratinjau basi; restart Warung Bakso otomatis sebagai cadangan");
                        let _ = stop_proc(&st, &key);
                        was_running = false; started = None; next = Instant::now();
                        continue;
                    }
                }
            }
            // v1.0.65: Uji Ramai TIDAK lagi hidup otomatis sesudah
            // update. Otomatis tiap versi membuat live ramai paksa
            // 10 menit, CPU jenuh, dan chat penonton asli tenggelam
            // banner pelanggan uji. Sekarang manual dari tombol saja.
            let _ = (&uji_auto_done, &uji_auto_next);
            if !was_running { was_running = true; started = Some(Instant::now()); health_bad_since = None; health_good_since = None; last_ffmpeg_frame = -1; last_ffmpeg_frame_at = Instant::now(); scene_conn_bad_since = None; }
            if started.map(|s| s.elapsed() > Duration::from_secs(60)).unwrap_or(false) { fails = 0; }
            continue;
        }
        if was_running {
            was_running = false;
            let lived = started.map(|s| s.elapsed()).unwrap_or(Duration::ZERO);
            started = None;
            let is_crash = bakso_death_cause.is_empty();
            if lived < Duration::from_secs(180) { fails += 1; } else { fails = 0; }
            // v1.0.160 crash (bukan restart sesi/watchdog/manual)
            // umur <180 dtk atau beruntun: jeda 5/15/30 dtk supaya
            // tidak restart beruntun layar hitam. Restart sesi
            // terencana tetap cepat. Frame keepalive terakhir
            // disemai sesi baru (pacer seed), panel tidak membuat
            // proses RTMP kedua yang berebut key.
            next = if is_crash && fails > 1 {
                let jeda = [5u64, 15, 30][(fails - 2).min(2) as usize];
                elog(&st, &format!("mode brutal: crash Warung Bakso beruntun {}x, jeda {} detik sebelum start lagi (anti restart beruntun hitam)", fails, jeda));
                Instant::now() + Duration::from_secs(jeda)
            } else { Instant::now() };
            let sebab = if is_crash {
                let exit = st.proc_last_exit.lock().unwrap().get(&key).cloned()
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| {
                        let fr = bakso_exit_file_reason(&st);
                        if !fr.is_empty() { fr } else { format!("kode tidak terbaca, ekor log: {}", crash_stderr_tail(&st, &key)) }
                    });
                format!("CRASH proses mati sendiri ({}), umur proses {} detik", exit, lived.as_secs())
            } else { bakso_death_cause.clone() };
            elog(&st, &format!("mode brutal: Warung Bakso berhenti (sebab: {}; umur proses {} detik){}", sebab, lived.as_secs(),
                if is_crash && fails > 1 { ", dihidupkan lagi sesudah jeda anti-loop" } else { ", dihidupkan lagi sekarang" }));
            bakso_death_cause.clear();
            keepalive_start(&st, &b); // anti black screen selama jeda/restart
        }
        if Instant::now() < next { keepalive_start(&st, &b); continue; }
        if st.install_state.lock().unwrap().get("bakso").map(|v| v.as_str()) == Some("running") { continue; }
        if !bakso_deps_ok() {
            st.install_state.lock().unwrap().insert("bakso".into(), "running".into());
            elog(&st, "mode brutal: dependensi Warung Bakso belum lengkap, memasang otomatis lalu start");
            let st2 = st.clone();
            std::thread::spawn(move || bakso_install(st2));
            next = Instant::now() + Duration::from_secs(2);
            continue;
        }
        if !b.installed {
            // main.py ditulis ulang dari salinan tertanam oleh bakso_start.
            st.bakso.lock().unwrap().installed = true;
            bakso_save(&st);
        }
        keepalive_stop(&st); // satu stream key: keepalive mati dulu
        match bakso_start(&st) {
            Ok(()) => {
                was_running = true; started = Some(Instant::now());
                elog(&st, "mode brutal: Warung Bakso jalan lagi (auto-start paksa)");
            }
            Err(e) if e.contains("sudah jalan") => {
                was_running = true; started = Some(Instant::now());
            }
            Err(e) => {
                fails += 1;
                next = Instant::now() + backoff(fails);
                elog(&st, &format!("mode brutal: start Warung Bakso gagal ({}), coba lagi dalam {} ms", e, backoff(fails).as_millis()));
            }
        }
    }
}

// ---------- WordPress sekali klik ----------
fn wp_conf_path(st: &Arc<State>) -> PathBuf { st.home.join("wordpress.conf") }
fn wp_ca_path(st: &Arc<State>) -> PathBuf { st.home.join("wordpress-db-ca.pem") }
fn wp_load(st: &Arc<State>) {
    let t = fs::read_to_string(wp_conf_path(st)).unwrap_or_default();
    let mut w = Wp::default();
    for line in t.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k { "site" => w.site = v.into(), "db" => w.db = v.into(),
                      "user" => w.user = v.into(), "pass" => w.pass = v.into(),
                      "db_mode" => w.db_mode = if v == "external" { "external".into() } else { "local".into() },
                      "db_host" => w.db_host = v.into(),
                      "db_port" => w.db_port = v.parse().unwrap_or(3306),
                      "db_ssl" => w.db_ssl = v == "1",
                      "db_ssl_ca" => w.db_ssl_ca = v == "1",
                      "ext_host" => w.ext_host = v.into(),
                      "ext_port" => w.ext_port = v.parse().unwrap_or(3306),
                      "ext_db" => w.ext_db = v.into(),
                      "ext_user" => w.ext_user = v.into(),
                      "ext_pass" => w.ext_pass = v.into(),
                      "ext_ssl" => w.ext_ssl = v == "1",
                      _ => {} }
        }
    }
    if w.db_host.is_empty() { w.db_host = "127.0.0.1".into(); }
    if w.db_port == 0 { w.db_port = 3306; }
    if w.db_ssl_ca && !wp_ca_path(st).exists() { w.db_ssl_ca = false; }
    if w.ext_host.is_empty() && w.external() {
        w.ext_host = w.db_host.clone(); w.ext_port = w.db_port;
        w.ext_db = w.db.clone(); w.ext_user = w.user.clone();
        w.ext_pass = w.pass.clone(); w.ext_ssl = w.db_ssl;
    }
    *st.wp.lock().unwrap() = w;
}
fn wp_save(st: &Arc<State>) {
    let w = st.wp.lock().unwrap().clone();
    let txt = format!("site={}\ndb={}\nuser={}\npass={}\ndb_mode={}\ndb_host={}\ndb_port={}\ndb_ssl={}\ndb_ssl_ca={}\next_host={}\next_port={}\next_db={}\next_user={}\next_pass={}\next_ssl={}\n",
        w.site, w.db, w.user, w.pass, w.db_mode, w.db_host, w.db_port,
        if w.db_ssl {1} else {0}, if w.db_ssl_ca {1} else {0},
        w.ext_host, w.ext_port, w.ext_db, w.ext_user, w.ext_pass,
        if w.ext_ssl {1} else {0});
    let _ = fs::write(wp_conf_path(st), txt);
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(wp_conf_path(st), fs::Permissions::from_mode(0o600)); }
}
/// Pilihan database dari form kartu WordPress.
#[derive(Clone)]
struct WpDbChoice { mode: String, host: String, port: u16, db: String, user: String,
                    pass: String, ssl: bool, ssl_ca_pem: String }
impl WpDbChoice { fn external(&self) -> bool { self.mode == "external" } }
fn wp_choice_from_form(st: &Arc<State>, f: &HashMap<String, String>) -> Result<WpDbChoice, String> {
    let mode = f.get("db_mode").cloned().unwrap_or_else(|| "local".into());
    if mode != "external" {
        return Ok(WpDbChoice { mode: "local".into(), host: "127.0.0.1".into(), port: 3306,
            db: String::new(), user: String::new(), pass: String::new(), ssl: false, ssl_ca_pem: String::new() });
    }
    let clean = |k: &str| f.get(k).cloned().unwrap_or_default().trim().to_string();
    let host = clean("db_host");
    let db = clean("db_name");
    let user = clean("db_user");
    let mut pass = f.get("db_pass").cloned().unwrap_or_default();
    let ssl = f.get("db_ssl").map(|v| v == "1").unwrap_or(false);
    let ssl_ca_pem = f.get("db_ssl_ca").cloned().unwrap_or_default().trim().to_string();
    let port: u16 = clean("db_port").parse().unwrap_or(3306);
    if host.is_empty() || db.is_empty() || user.is_empty() {
        return Err("Database eksternal: host, nama database, dan user wajib diisi".into());
    }
    if port == 0 { return Err("Port database tidak valid".into()); }
    for (label, v) in [("host", &host), ("nama database", &db), ("user", &user)] {
        if v.chars().any(|c| c.is_whitespace() || c == '\'' || c == '"' || c == ';' || c == '\\') {
            return Err(format!("{} database mengandung karakter tidak valid", label));
        }
    }
    if pass.chars().any(|c| c == '\n' || c == '\r') {
        return Err("Password database tidak boleh mengandung baris baru".into());
    }
    if !ssl_ca_pem.is_empty() && !ssl_ca_pem.contains("BEGIN CERTIFICATE") {
        return Err("Sertifikat CA harus format PEM (-----BEGIN CERTIFICATE-----)".into());
    }
    if pass.is_empty() {
        // pasang ulang: pakai password tersimpan bila tujuannya sama persis
        let w = st.wp.lock().unwrap().clone();
        if w.ext_host == host && w.ext_port == port && w.ext_db == db && w.ext_user == user
            && !w.ext_pass.is_empty() {
            pass = w.ext_pass.clone();
        } else {
            return Err("Password database eksternal wajib diisi".into());
        }
    }
    Ok(WpDbChoice { mode, host, port, db, user, pass, ssl: ssl || !ssl_ca_pem.is_empty(), ssl_ca_pem })
}
/// Tes koneksi MySQL eksternal sungguhan (login + pilih database + SELECT 1)
/// lewat PHP mysqli, termasuk TLS bila diminta. Kredensial lewat environment,
/// tidak pernah masuk argv/log. Hasil jujur: gagal = pesan server apa adanya
/// (tanpa password).
fn wp_test_external(c: &WpDbChoice, ca_file: Option<&Path>) -> Result<String, String> {
    if !which("php") {
        return Err("PHP belum terpasang, tes koneksi belum bisa jalan. Pasang WordPress (PHP ikut terpasang) atau pasang PHP dulu dari menu Pasang Aplikasi.".into());
    }
    let script = r#"
mysqli_report(MYSQLI_REPORT_OFF);
$host=getenv('WP_T_HOST'); $port=(int)getenv('WP_T_PORT');
$db=getenv('WP_T_DB'); $user=getenv('WP_T_USER'); $pass=getenv('WP_T_PASS');
$ssl=getenv('WP_T_SSL')==='1'; $ca=getenv('WP_T_CA');
$m=mysqli_init();
if(!$m){fwrite(STDERR,"mysqli_init gagal\n");exit(2);}
$m->options(MYSQLI_OPT_CONNECT_TIMEOUT,8);
$flags=0;
if($ssl){
  if($ca){$m->ssl_set(null,null,$ca,null,null);}
  $flags|=MYSQLI_CLIENT_SSL;
}
$ok=@$m->real_connect($host,$user,$pass,$db,$port,null,$flags);
if(!$ok){fwrite(STDERR,"koneksi ditolak: ".$m->connect_error." (kode ".$m->connect_errno.")\n");exit(3);}
$r=$m->query("SELECT 1");
if(!$r){fwrite(STDERR,"login ok tapi SELECT gagal: ".$m->error."\n");exit(4);}
$cipher='';
if($ssl){$res=$m->query("SHOW SESSION STATUS LIKE 'Ssl_cipher'");
  if($res&&($row=$res->fetch_assoc())){$cipher=$row['Value'];}}
echo "OK".($cipher?" TLS ".$cipher:"")."\n";
"#;
    let mut cmd = Command::new("php");
    cmd.arg("-r").arg(script)
        .env("WP_T_HOST", &c.host).env("WP_T_PORT", c.port.to_string())
        .env("WP_T_DB", &c.db).env("WP_T_USER", &c.user).env("WP_T_PASS", &c.pass)
        .env("WP_T_SSL", if c.ssl {"1"} else {"0"})
        .env("WP_T_CA", ca_file.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default())
        .stdin(Stdio::null());
    let out = cmd.output().map_err(|e| format!("tes koneksi gagal jalan: {}", e))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() && stdout.starts_with("OK") {
        let tls = if c.ssl {
            if stdout.len() > 3 { format!(" lewat {}", stdout[3..].trim()) }
            else { " lewat TLS".to_string() }
        } else { String::new() };
        let verify = if c.ssl && ca_file.is_some() { " Sertifikat server diverifikasi dengan CA yang diberikan." }
            else if c.ssl { " Tanpa CA: koneksi terenkripsi, identitas server tidak diverifikasi penuh." }
            else { "" };
        Ok(format!("Koneksi database {}:{}/{} berhasil{} (login + SELECT 1 ok).{}",
            c.host, c.port, c.db, tls, verify))
    } else {
        let msg = if !stderr.is_empty() { stderr } else { stdout };
        Err(format!("Koneksi database {}:{}/{} gagal: {}", c.host, c.port, c.db,
            if msg.is_empty() { "tidak ada pesan dari server".to_string() } else { msg }))
    }
}
/// Tulis CA sementara untuk tes (mode 600), kembalikan path-nya.
fn wp_write_ca_temp(st: &Arc<State>, pem: &str) -> Result<PathBuf, String> {
    let p = st.home.join("wordpress-db-ca-test.pem");
    fs::write(&p, format!("{}\n", pem.trim())).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o600)); }
    Ok(p)
}
fn mariadb_datadir(st: &Arc<State>) -> PathBuf { st.home.join("mariadb-data") }
fn mariadb_socket(st: &Arc<State>) -> PathBuf { st.home.join("mariadb.sock") }
fn mariadb_running() -> bool { TcpStream::connect(("127.0.0.1", 3306)).is_ok() }
fn ensure_mariadb(st: &Arc<State>) -> Result<(), String> {
    if mariadb_running() { return Ok(()); }
    if !which("mariadbd") && !which("mysqld") {
        return Err("MariaDB belum terpasang. Pasang WordPress dari menu Pasang Aplikasi.".into());
    }
    if !proc_running(st, "mariadb") {
        let datadir = mariadb_datadir(st);
        if !datadir.join("mysql").exists() {
            return Err("Datadir MariaDB belum dibuat. Pasang WordPress dari menu Pasang Aplikasi.".into());
        }
        let bin = if which("mariadbd") { "mariadbd" } else { "mysqld" };
        let cmd = format!("nice -n 15 {} --datadir={} --socket={} --pid-file={} --bind-address=127.0.0.1 --port=3306 --user=root --skip-name-resolve",
            bin, shell_quote(&datadir.to_string_lossy()), shell_quote(&mariadb_socket(st).to_string_lossy()),
            shell_quote(&st.home.join("mariadb.pid").to_string_lossy()));
        start_proc(st, "mariadb", &cmd, &st.home.to_string_lossy())?;
    }
    for _ in 0..150 {
        if mariadb_running() { return Ok(()); }
        if !proc_running(st, "mariadb") { break; }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err("MariaDB tidak kunjung siap, cek log mariadb".into())
}
fn stop_mariadb(st: &Arc<State>) -> Result<(), String> {
    if proc_running(st, "mariadb") {
        let _ = Command::new("sh").arg("-c")
            .arg(format!("mariadb-admin --socket={} -u root shutdown 2>/dev/null || mysqladmin --socket={} -u root shutdown 2>/dev/null",
                shell_quote(&mariadb_socket(st).to_string_lossy()), shell_quote(&mariadb_socket(st).to_string_lossy())))
            .status();
        for _ in 0..25 { if !mariadb_running() { break; } std::thread::sleep(Duration::from_millis(200)); }
        if proc_running(st, "mariadb") { let _ = stop_proc(st, "mariadb"); }
        Ok(())
    } else if mariadb_running() {
        Err("MariaDB jalan di luar panel, tidak dihentikan dari sini".into())
    } else { Ok(()) }
}
fn ensure_wp_db(st: &Arc<State>, site: &Site) -> Result<(), String> {
    // Database eksternal: tidak ada MariaDB lokal yang perlu dijalankan.
    let need_local = { let w = st.wp.lock().unwrap();
        !w.site.is_empty() && w.site == site.name && !w.external() };
    if need_local { ensure_mariadb(st) } else { Ok(()) }
}
fn wp_db_running(st: &Arc<State>) -> bool {
    let w = st.wp.lock().unwrap().clone();
    if w.site.is_empty() { return false; }
    if !w.external() { return mariadb_running(); }
    use std::net::ToSocketAddrs;
    match (w.db_host.as_str(), w.db_port).to_socket_addrs() {
        Ok(mut addrs) => addrs.any(|a| TcpStream::connect_timeout(&a, Duration::from_millis(800)).is_ok()),
        Err(_) => false,
    }
}
fn wp_log(st: &Arc<State>, msg: &str) {
    let logdir = st.home.join("logs");
    let _ = fs::create_dir_all(&logdir);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(logdir.join("install-wordpress.log")) {
        let _ = writeln!(f, "{}", msg);
    }
}
fn wp_run(st: &Arc<State>, label: &str, cmd: &str, envs: &[(&str, &str)]) -> Result<(), String> {
    wp_log(st, &format!("\n=== {} ===", label));
    let logpath = st.home.join("logs").join("install-wordpress.log");
    let log = OpenOptions::new().append(true).open(&logpath).map_err(|e| e.to_string())?;
    let log2 = log.try_clone().map_err(|e| e.to_string())?;
    let mut c = Command::new("sh");
    c.arg("-c").arg(cmd).env("DEBIAN_FRONTEND", "noninteractive")
        .stdin(Stdio::null()).stdout(Stdio::from(log)).stderr(Stdio::from(log2));
    for (k, v) in envs { c.env(k, v); }
    let status = c.status().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("{} gagal (cek log pasang WordPress)", label)) }
}
fn php_sq(s: &str) -> String { s.replace('\\', "\\\\").replace('\'', "\\'") }
fn wp_install(st: Arc<State>, name: String, choice: WpDbChoice) {
    wp_log(&st, "Menunggu antrean pemasangan (apt satu-satu)...");
    let _antre = st.install_lock.lock().unwrap();
    let result = (|| -> Result<String, String> {
        let existing = st.wp.lock().unwrap().clone();
        if !existing.site.is_empty() && existing.site != name {
            return Err(format!("WordPress sudah terpasang sebagai situs '{}'. Satu WordPress per panel.", existing.site));
        }
        let folder = st.home.join("sites").join(&name);
        let _ = fs::create_dir_all(&folder);
        let external = choice.external();
        // 1) PHP + ekstensi. MariaDB lokal HANYA bila mode lokal dipilih;
        //    mode eksternal tidak memasang/menjalankan MariaDB lokal.
        let php_ok = which("php") && Command::new("sh")
            .arg("-c").arg("php -m 2>/dev/null | grep -qi '^mysqli$'")
            .status().map(|s| s.success()).unwrap_or(false);
        let need_apt = !php_ok || (!external && !which("mariadbd") && !which("mysqld"));
        if need_apt {
            let pkgs = if external {
                "php php-cli php-mysql php-curl php-gd php-mbstring php-xml php-zip php-intl php-bcmath php-soap curl ca-certificates tar"
            } else {
                "php php-cli php-mysql php-curl php-gd php-mbstring php-xml php-zip php-intl php-bcmath php-soap mariadb-server curl ca-certificates tar"
            };
            // v1.0.115: pasang langsung dulu, apt-get update hanya
            // bila gagal (daftar paket lama biasanya masih cukup).
            wp_run(&st, if external { "Pasang PHP & ekstensi (tanpa MariaDB lokal)" } else { "Pasang PHP, ekstensi & MariaDB" },
                &format!("DEBIAN_FRONTEND=noninteractive apt-get install -y {pkgs} || ((apt-get -o Acquire::Retries=1 -o Acquire::http::Timeout=15 -o Acquire::https::Timeout=15 update || echo apt-update-sebagian-gagal-lanjut) && DEBIAN_FRONTEND=noninteractive apt-get install -y {pkgs})"),
                &[])?;
        } else {
            wp_log(&st, if external { "PHP sudah ada, lewati apt. MariaDB lokal tidak dipasang/dijalankan (database eksternal)." }
                        else { "PHP & MariaDB sudah ada, lewati apt." });
        }
        // 2) database: eksternal dites dulu (TLS bila diminta) SEBELUM
        //    apa pun disimpan; lokal dibuatkan database + user acak.
        let (db, user, pass, db_host, db_port, db_ssl, db_ssl_ca) = if external {
            // CA: pakai yang baru diberikan, atau yang tersimpan bila form kosong
            let ca_temp;
            let ca_ref: Option<PathBuf> = if !choice.ssl_ca_pem.is_empty() {
                ca_temp = wp_write_ca_temp(&st, &choice.ssl_ca_pem)?;
                Some(ca_temp)
            } else if existing.external() && existing.db_ssl_ca && wp_ca_path(&st).exists() {
                Some(wp_ca_path(&st))
            } else { None };
            wp_log(&st, &format!("\n=== Tes koneksi database eksternal {}:{}/{} {} ===",
                choice.host, choice.port, choice.db,
                if choice.ssl { "(TLS wajib)" } else { "(tanpa TLS)" }));
            let test = wp_test_external(&choice, ca_ref.as_deref());
            match &test {
                Ok(msg) => wp_log(&st, msg),
                Err(e) => wp_log(&st, e),
            }
            test?; // gagal = berhenti, config lama tidak diubah
            // tes lulus: simpan CA permanen (mode 600) bila baru diberikan
            let mut has_ca = false;
            if !choice.ssl_ca_pem.is_empty() {
                fs::write(wp_ca_path(&st), format!("{}\n", choice.ssl_ca_pem.trim()))
                    .map_err(|e| e.to_string())?;
                #[cfg(unix)]
                { use std::os::unix::fs::PermissionsExt;
                  let _ = fs::set_permissions(wp_ca_path(&st), fs::Permissions::from_mode(0o600)); }
                has_ca = true;
            } else if ca_ref.is_some() {
                has_ca = true; // CA lama dipertahankan
            }
            if let Some(t) = &ca_ref {
                if *t != wp_ca_path(&st) { let _ = fs::remove_file(t); }
            }
            // hemat RAM: hentikan MariaDB lokal panel bila sedang jalan
            if proc_running(&st, "mariadb") {
                wp_log(&st, "Menghentikan MariaDB lokal panel (database sekarang eksternal).");
                let _ = stop_mariadb(&st);
            }
            (choice.db.clone(), choice.user.clone(), choice.pass.clone(),
             choice.host.clone(), choice.port, choice.ssl, has_ca)
        } else {
            let datadir = mariadb_datadir(&st);
            if !datadir.join("mysql").exists() {
                let _ = fs::create_dir_all(&datadir);
                wp_run(&st, "Buat datadir MariaDB",
                    &format!("(mariadb-install-db --datadir={} --auth-root-authentication-method=normal --skip-test-db --user=root || mysql_install_db --datadir={} --user=root)",
                        shell_quote(&datadir.to_string_lossy()), shell_quote(&datadir.to_string_lossy())), &[])?;
            }
            ensure_mariadb(&st)?;
            wp_log(&st, "MariaDB lokal jalan di 127.0.0.1:3306");
            let (db, user, pass) = if existing.site == name && !existing.external() && !existing.pass.is_empty() {
                (existing.db.clone(), existing.user.clone(), existing.pass.clone())
            } else {
                let suffix: String = name.chars().map(|c| if c == '-' { '_' } else { c }).collect();
                // Password DB acak wajib dari urandom; gagal = pasang gagal,
                // bukan password nol yang bisa ditebak.
                let pass = rand_token()?.chars().take(32).collect::<String>();
                (format!("wp_{}", suffix), format!("wp_{}", suffix.chars().take(28).collect::<String>()), pass)
            };
            let sql = "CREATE DATABASE IF NOT EXISTS $WP_DB CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci; \
                       CREATE USER IF NOT EXISTS '$WP_USER'@'127.0.0.1' IDENTIFIED BY '$WP_PASS'; \
                       CREATE USER IF NOT EXISTS '$WP_USER'@'localhost' IDENTIFIED BY '$WP_PASS'; \
                       ALTER USER '$WP_USER'@'127.0.0.1' IDENTIFIED BY '$WP_PASS'; \
                       ALTER USER '$WP_USER'@'localhost' IDENTIFIED BY '$WP_PASS'; \
                       GRANT ALL PRIVILEGES ON $WP_DB.* TO '$WP_USER'@'127.0.0.1'; \
                       GRANT ALL PRIVILEGES ON $WP_DB.* TO '$WP_USER'@'localhost'; FLUSH PRIVILEGES;";
            wp_run(&st, "Buat database & user WordPress lokal",
                &format!("mariadb --socket={} -u root -e \"{}\" || mariadb -h 127.0.0.1 -u root -e \"{}\"",
                    shell_quote(&mariadb_socket(&st).to_string_lossy()), sql, sql),
                &[("WP_DB", &db), ("WP_USER", &user), ("WP_PASS", &pass)])?;
            (db, user, pass, "127.0.0.1".to_string(), 3306u16, false, false)
        };
        // 3) unduh WordPress resmi terbaru
        if !folder.join("wp-includes").join("version.php").exists() {
            let tmp = st.home.join("wp-download");
            let _ = fs::remove_dir_all(&tmp);
            let _ = fs::create_dir_all(&tmp);
            wp_run(&st, "Unduh WordPress resmi terbaru",
                &format!("curl -fsSL https://wordpress.org/latest.tar.gz -o {}/latest.tar.gz && \
                          curl -fsSL https://wordpress.org/latest.tar.gz.sha1 -o {}/latest.sha1 && \
                          echo \"$(cat {}/latest.sha1)  {}/latest.tar.gz\" | sha1sum -c - && \
                          tar -xzf {}/latest.tar.gz -C {} && cp -a {}/wordpress/. {}/ && rm -rf {}",
                    tmp.display(), tmp.display(), tmp.display(), tmp.display(), tmp.display(), tmp.display(), tmp.display(),
                    shell_quote(&folder.to_string_lossy()), shell_quote(&tmp.to_string_lossy())), &[])?;
        } else {
            wp_log(&st, "File WordPress sudah ada, lewati unduh.");
        }
        // 4) wp-config.php (salt acak, mode 600; SSL eksternal bila diminta)
        // WP_SECRETS_KEY: pasang ulang WAJIB memakai key lama yang layak —
        // key baru membuat API key terenkripsi tidak terbaca lagi.
        let secrets_key = {
            let old_cfg = fs::read_to_string(folder.join("wp-config.php")).unwrap_or_default();
            match wp_define_literal(&old_cfg, "WP_SECRETS_KEY") {
                Some((_, _, Some(v))) if wp_secrets_key_usable(&old_cfg, &v) => v,
                _ => wp_secrets_key_new()?,
            }
        };
        // 8 salt wp-config dibuat di muka: gagal urandom = pasang gagal
        // sebelum wp-config tertulis, bukan salt nol.
        let mut salts: Vec<String> = Vec::with_capacity(8);
        for _ in 0..8 { salts.push(format!("{}{}", rand_token()?, rand_token()?)); }
        let host_port = if db_host.contains(':') && !db_host.starts_with('[') {
            format!("[{}]:{}", db_host, db_port)
        } else { format!("{}:{}", db_host, db_port) };
        let ssl_block = if external && db_ssl {
            let mut b = String::from(
                "// Database eksternal mewajibkan TLS (mis. MySQL Altare ssl-mode=REQUIRED).\n\
                 define( 'MYSQL_CLIENT_FLAGS', MYSQLI_CLIENT_SSL );\n");
            if db_ssl_ca {
                b.push_str(&format!(
                    "// Verifikasi sertifikat server dengan CA yang diberikan pemilik.\n\
                     define( 'MYSQL_SSL_CA', '{}' );\n",
                    php_sq(&wp_ca_path(&st).to_string_lossy())));
            } else {
                b.push_str("// Tanpa CA: koneksi terenkripsi, identitas server tidak diverifikasi penuh.\n");
            }
            b
        } else { String::new() };
        let cfg = format!(r#"<?php
// Dibuat otomatis oleh Hozin Panel. Berisi password database - jangan dibagikan.
define( 'DB_NAME', '{db}' );
define( 'DB_USER', '{user}' );
define( 'DB_PASSWORD', '{pass}' );
define( 'DB_HOST', '{host_port}' );
{ssl_block}define( 'DB_CHARSET', 'utf8mb4' );
define( 'DB_COLLATE', '' );
define( 'AUTH_KEY', '{s1}' );
define( 'SECURE_AUTH_KEY', '{s2}' );
define( 'LOGGED_IN_KEY', '{s3}' );
define( 'NONCE_KEY', '{s4}' );
define( 'AUTH_SALT', '{s5}' );
define( 'SECURE_AUTH_SALT', '{s6}' );
define( 'LOGGED_IN_SALT', '{s7}' );
define( 'NONCE_SALT', '{s8}' );
// Kunci enkripsi API key WordPress AI. JANGAN diganti/dihapus sesudah
// API key tersimpan terenkripsi, atau secret tidak terbaca lagi.
define( 'WP_SECRETS_KEY', '{secrets_key}' );
$table_prefix = 'wp_';
define( 'FS_METHOD', 'direct' );
define( 'DISALLOW_FILE_EDIT', true );
{https_block}if ( ! defined( 'ABSPATH' ) ) {{ define( 'ABSPATH', __DIR__ . '/' ); }}
require_once ABSPATH . 'wp-settings.php';
"#,
            db = php_sq(&db), user = php_sq(&user), pass = php_sq(&pass),
            host_port = php_sq(&host_port), ssl_block = ssl_block, https_block = wp_https_block(),
            s1 = &salts[0], s2 = &salts[1], s3 = &salts[2], s4 = &salts[3],
            s5 = &salts[4], s6 = &salts[5], s7 = &salts[6], s8 = &salts[7],
            secrets_key = php_sq(&secrets_key));
        fs::write(folder.join("wp-config.php"), cfg).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt;
          let _ = fs::set_permissions(folder.join("wp-config.php"), fs::Permissions::from_mode(0o600)); }
        wp_log(&st, "wp-config.php tertulis (mode 600).");
        // 5) daftarkan situs PHP + simpan kredensial (mode 600, tersembunyi)
        let port = {
            let mut sites = st.sites.lock().unwrap();
            if let Some(s) = sites.iter().find(|s| s.name == name) {
                let p = s.port;
                for x in sites.iter_mut() { x.primary = x.name == name; }
                p
            }
            else {
                let used: Vec<u16> = sites.iter().map(|s| s.port).collect();
                let p = (8100..8200).find(|p| !used.contains(p)).unwrap_or(8199);
                for x in sites.iter_mut() { x.primary = false; }
                sites.push(Site { name: name.clone(), folder: folder.to_string_lossy().into_owned(),
                                  kind: "php".into(), port: p, domain: String::new(), primary: true });
                p
            }
        };
        st.save_sites();
        { let mut w = st.wp.lock().unwrap();
          let (eh, ep, ed, eu, epw, es) = if external {
              (db_host.clone(), db_port, db.clone(), user.clone(), pass.clone(), db_ssl)
          } else {
              (existing.ext_host.clone(), existing.ext_port, existing.ext_db.clone(),
               existing.ext_user.clone(), existing.ext_pass.clone(), existing.ext_ssl)
          };
          *w = Wp { site: name.clone(), db, user, pass,
                    db_mode: if external { "external".into() } else { "local".into() },
                    db_host, db_port, db_ssl, db_ssl_ca,
                    ext_host: eh, ext_port: ep, ext_db: ed, ext_user: eu,
                    ext_pass: epw, ext_ssl: es }; }
        wp_save(&st);
        // password acak lokal ditampilkan sekali; password eksternal milik
        // pengguna sendiri tidak pernah ditampilkan lagi setelah simpan
        *st.wp_show_pass.lock().unwrap() = !external;
        let site = Site { name: name.clone(), folder: folder.to_string_lossy().into_owned(),
                          kind: "php".into(), port, domain: String::new(), primary: true };
        ensure_php(&st, &site)?;
        wp_log(&st, &format!("WordPress siap sebagai situs '{}' (port PHP {}, database {}). Buka lewat HTTPS, lalu selesaikan halaman install WordPress.",
            name, port, if external { "eksternal" } else { "MariaDB lokal" }));
        elog(&st, &format!("WordPress terpasang sebagai situs {} (database {})",
            name, if external { "eksternal" } else { "lokal" }));
        Ok(name)
    })();
    match result {
        Ok(_) => { st.install_state.lock().unwrap().insert("wordpress".into(), "done".into()); }
        Err(e) => {
            wp_log(&st, &format!("\n=== GAGAL: {} ===", e));
            elog(&st, &format!("PERINGATAN pasang WordPress gagal: {}", e));
            st.install_state.lock().unwrap().insert("wordpress".into(), "error".into());
        }
    }
}


// ---------- OTP email (SMTP langsung, tanpa relay) ----------
fn otp_conf_path(st: &Arc<State>) -> PathBuf { st.home.join("otp.conf") }
fn otp_load(st: &Arc<State>) {
    let t = fs::read_to_string(otp_conf_path(st)).unwrap_or_default();
    let mut o = Otp::default();
    for line in t.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k {
                "email" => o.email = v.into(),
                "enabled" => o.enabled = v == "1",
                "smtp_host" => o.smtp_host = v.into(),
                "smtp_port" => o.smtp_port = v.parse().unwrap_or(587),
                "smtp_user" => o.smtp_user = v.into(),
                "smtp_pass" => o.smtp_pass = v.into(),
                "smtp_from" => o.smtp_from = v.into(),
                "device" => {
                    let parts: Vec<&str> = v.split(':').collect();
                    if parts.len() >= 2 {
                        o.devices.push((parts[0].into(), parts[1].parse().unwrap_or(0),
                                        parts.get(2).copied().unwrap_or("").into()));
                    }
                }
                _ => {}
            }
        }
    }
    o.devices.retain(|(_, exp, _)| *exp > now());
    *st.otp.lock().unwrap() = o;
}
fn otp_save(st: &Arc<State>) {
    let o = st.otp.lock().unwrap().clone();
    let mut txt = format!("email={}\nenabled={}\nsmtp_host={}\nsmtp_port={}\nsmtp_user={}\nsmtp_pass={}\nsmtp_from={}\n",
        o.email, if o.enabled {1} else {0}, o.smtp_host, o.smtp_port, o.smtp_user, o.smtp_pass, o.smtp_from);
    for (h, exp, ip) in &o.devices { txt.push_str(&format!("device={}:{}:{}\n", h, exp, ip)); }
    let _ = fs::write(otp_conf_path(st), txt);
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(otp_conf_path(st), fs::Permissions::from_mode(0o600)); }
}
fn device_token(req: &Req) -> Option<String> {
    let cookie = req.headers.get("cookie")?;
    for part in cookie.split(';') {
        if let Some(v) = part.trim().strip_prefix("panel_device=") { return Some(v.to_string()); }
    }
    None
}
fn device_known(st: &Arc<State>, req: &Req) -> bool {
    let tok = match device_token(req) { Some(t) if !t.is_empty() => t, _ => return false };
    let h = hex(&sha256(tok.as_bytes()));
    let mut o = st.otp.lock().unwrap();
    o.devices.retain(|(_, exp, _)| *exp > now());
    if let Some(d) = o.devices.iter_mut().find(|(dh, _, _)| *dh == h) {
        d.1 = now() + 90 * 24 * 3600; // masa tenggang perangkat dikenal diperpanjang
        d.2 = req.ip.clone();
        drop(o); otp_save(st);
        true
    } else { false }
}
fn register_device(st: &Arc<State>, req: &Req) -> Result<String, String> {
    // Pakai cookie perangkat yang ada bila ada, selain itu buat baru;
    // gagal urandom = Err, perangkat tidak didaftarkan token nol.
    let tok = match device_token(req).filter(|t| !t.is_empty()) {
        Some(t) => t,
        None => rand_token()?,
    };
    let h = hex(&sha256(tok.as_bytes()));
    {
        let mut o = st.otp.lock().unwrap();
        o.devices.retain(|(dh, exp, _)| dh != &h && *exp > now());
        o.devices.push((h, now() + 90 * 24 * 3600, req.ip.clone()));
    }
    otp_save(st);
    Ok(tok)
}
fn smtp_read(stream: &mut TcpStream) -> Result<String, String> {
    let mut buf = Vec::new(); let mut tmp = [0u8; 1024];
    loop {
        let n = stream.read(&mut tmp).map_err(|e| format!("SMTP baca gagal: {}", e))?;
        if n == 0 { break; }
        buf.extend_from_slice(&tmp[..n]);
        let t = String::from_utf8_lossy(&buf).into_owned();
        // baris terakhir "250 " (spasi) = selesai, "250-" = lanjut
        if t.lines().last().map(|l| l.len() >= 4 && l.as_bytes()[3] == b' ').unwrap_or(false) { break; }
        if buf.len() > 65536 { break; }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}
fn smtp_cmd(stream: &mut TcpStream, cmd: &str, expect: &str) -> Result<String, String> {
    stream.write_all(format!("{}\r\n", cmd).as_bytes()).map_err(|e| e.to_string())?;
    let r = smtp_read(stream)?;
    if r.starts_with(expect) { Ok(r) } else { Err(format!("SMTP menolak {}: {}", cmd.split(' ').next().unwrap_or(""), r.trim())) }
}
fn mx_hosts(domain: &str) -> Vec<String> {
    // PANEL_SMTP_HOST: override untuk relay sendiri / pengujian SMTP palsu lokal
    if let Ok(h) = std::env::var("PANEL_SMTP_HOST") {
        if !h.trim().is_empty() { return vec![h.trim().to_string()]; }
    }
    for tool in ["dig", "nslookup", "host"] {
        let args: Vec<&str> = match tool {
            "dig" => vec!["+short", "MX", domain],
            "nslookup" => vec!["-type=mx", domain],
            _ => vec!["-t", "MX", domain],
        };
        if let Ok(o) = Command::new(tool).args(&args).output() {
            let t = String::from_utf8_lossy(&o.stdout).into_owned();
            let mut hosts: Vec<(u32, String)> = Vec::new();
            for line in t.lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                // dig: "10 mail.example.com." ; nslookup/host: "... mail exchanger = 10 mail.example.com."
                if parts.len() >= 2 {
                    if let Ok(prio) = parts[0].parse::<u32>() {
                        hosts.push((prio, parts[1].trim_end_matches('.').to_string()));
                    } else if let Some(pos) = parts.iter().position(|x| *x == "=") {
                        if let (Some(p), Some(h)) = (parts.get(pos + 1), parts.get(pos + 2)) {
                            if let Ok(prio) = p.parse::<u32>() {
                                hosts.push((prio, h.trim_end_matches('.').to_string()));
                            }
                        }
                    }
                }
            }
            if !hosts.is_empty() {
                hosts.sort();
                return hosts.into_iter().map(|(_, h)| h).collect();
            }
        }
    }
    vec![domain.to_string()]
}
fn b64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = ((c[0] as u32) << 16) | ((*c.get(1).unwrap_or(&0) as u32) << 8) | (*c.get(2).unwrap_or(&0) as u32);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}
/// Kirim lewat SMTP relay eksternal (Brevo/Gmail dll): 587 STARTTLS,
/// 465 TLS langsung, port lain polos (tes lokal). Transport TLS memakai
/// openssl s_client; password hanya lewat stdin, tidak pernah di argv/log.
fn send_email_relay(o: &Otp, to: &str, subject: &str, body: &str) -> Result<(), String> {
    let from = if o.smtp_from.contains('@') { o.smtp_from.clone() }
        else if o.smtp_user.contains('@') { o.smtp_user.clone() }
        else { return Err("Email pengirim relay belum diisi (wajib alamat email valid)".into()); };
    let hostname = fs::read_to_string("/etc/hostname").unwrap_or_default().trim().to_string();
    let hostname = if hostname.is_empty() { "panel".to_string() } else { hostname };
    let mut script = format!("EHLO {}\r\n", hostname);
    if !o.smtp_user.is_empty() {
        script.push_str(&format!("AUTH LOGIN\r\n{}\r\n{}\r\n", b64(o.smtp_user.as_bytes()), b64(o.smtp_pass.as_bytes())));
    }
    script.push_str(&format!("MAIL FROM:<{}>\r\nRCPT TO:<{}>\r\nDATA\r\nFrom: Hozin Panel <{}>\r\nTo: <{}>\r\nSubject: {}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{}\r\n.\r\nQUIT\r\n",
        from, to, from, to, subject, body.replace('\n', "\r\n")));
    let out = if o.smtp_port == 587 || o.smtp_port == 465 {
        let mut cmd = Command::new("openssl");
        cmd.args(["s_client", "-quiet", "-crlf", "-connect", &format!("{}:{}", o.smtp_host, o.smtp_port),
                  "-servername", &o.smtp_host]);
        if o.smtp_port == 587 { cmd.args(["-starttls", "smtp"]); }
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("openssl tidak bisa jalan ({}): pasang openssl atau kosongkan host relay", e))?;
        if let Some(mut si) = child.stdin.take() { let _ = si.write_all(script.as_bytes()); }
        child.wait_with_output().map_err(|e| e.to_string())?
    } else {
        // port polos: TCP langsung (relay lokal / tes)
        use std::net::ToSocketAddrs;
        let addr = (o.smtp_host.as_str(), o.smtp_port).to_socket_addrs().map_err(|e| e.to_string())?
            .next().ok_or("host relay tidak ter-resolve")?;
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
            .map_err(|e| format!("konek relay {}:{} gagal: {}", o.smtp_host, o.smtp_port, e))?;
        stream.set_read_timeout(Some(Duration::from_secs(15))).ok();
        let _ = smtp_read(&mut stream)?;
        stream.write_all(script.as_bytes()).map_err(|e| e.to_string())?;
        let mut buf = String::new();
        let mut tmp = [0u8; 4096];
        loop {
            match stream.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => { buf.push_str(&String::from_utf8_lossy(&tmp[..n]));
                           if buf.contains("221") || buf.len() > 65536 { break; } }
                Err(_) => break,
            }
        }
        // bungkus sebagai Output palsu lewat jalur yang sama di bawah
        return relay_verdict(&buf, o);
    };
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    relay_verdict(&text, o)
}
fn relay_verdict(text: &str, o: &Otp) -> Result<(), String> {
    let has = |code: &str| text.lines().any(|l| l.starts_with(code));
    if !o.smtp_user.is_empty() && !has("235") {
        let why = text.lines().find(|l| l.starts_with("535") || l.starts_with("530") || l.starts_with("454"))
            .unwrap_or("tidak ada balasan 235").trim();
        return Err(format!("Login SMTP relay ditolak ({}:{}): {}. Cek username/password (Gmail: pakai App Password, Brevo: SMTP key).",
            o.smtp_host, o.smtp_port, why));
    }
    if has("250") && (text.contains("250 2.0.0") || text.matches("250").count() >= 3) && !text.lines().any(|l| l.starts_with("550") || l.starts_with("553")) {
        return Ok(());
    }
    let why = text.lines().rev().find(|l| l.len() >= 3 && l.as_bytes()[0].is_ascii_digit())
        .unwrap_or("tidak ada balasan SMTP").trim();
    Err(format!("Relay {}:{} gagal: {}", o.smtp_host, o.smtp_port, why))
}
fn send_email(st: &Arc<State>, to: &str, subject: &str, body: &str) -> Result<(), String> {
    let o = st.otp.lock().unwrap().clone();
    if !o.smtp_host.trim().is_empty() {
        if !to.contains('@') { return Err("Alamat email tujuan tidak valid".into()); }
        return send_email_relay(&o, to, subject, body);
    }
    let domain = to.rsplit('@').next().unwrap_or("").trim().to_lowercase();
    if domain.is_empty() || !to.contains('@') { return Err("Alamat email tujuan tidak valid".into()); }
    let port: u16 = std::env::var("PANEL_SMTP_PORT").ok().and_then(|v| v.parse().ok()).unwrap_or(25);
    let hostname = fs::read_to_string("/etc/hostname").unwrap_or_default().trim().to_string();
    let hostname = if hostname.is_empty() { "panel".to_string() } else { hostname };
    let from = std::env::var("PANEL_SMTP_FROM").ok().filter(|v| v.contains('@'))
        .unwrap_or_else(|| format!("panel@{}", hostname));
    let mut last_err = String::new();
    for host in mx_hosts(&domain) {
        match send_email_via(&host, port, &hostname, &from, to, subject, body) {
            Ok(()) => return Ok(()),
            Err(e) => last_err = format!("{}: {}", host, e),
        }
    }
    Err(format!("Gagal kirim email langsung (port {}): {}. Email bisa ditolak/masuk spam karena server ini tanpa SPF/DKIM/relay.", port, last_err))
}
fn send_email_via(host: &str, port: u16, hostname: &str, from: &str, to: &str, subject: &str, body: &str) -> Result<(), String> {
    use std::net::ToSocketAddrs;
    let addr = (host, port).to_socket_addrs().map_err(|e| e.to_string())?
        .next().ok_or("host SMTP tidak ter-resolve")?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(15))
        .map_err(|e| format!("konek gagal: {}", e))?;
    stream.set_read_timeout(Some(Duration::from_secs(15))).ok();
    stream.set_write_timeout(Some(Duration::from_secs(15))).ok();
    let greet = smtp_read(&mut stream)?;
    if !greet.starts_with("220") { return Err(format!("sambutan SMTP: {}", greet.trim())); }
    smtp_cmd(&mut stream, &format!("EHLO {}", hostname), "250")?;
    smtp_cmd(&mut stream, &format!("MAIL FROM:<{}>", from), "250")?;
    smtp_cmd(&mut stream, &format!("RCPT TO:<{}>", to), "250")?;
    smtp_cmd(&mut stream, "DATA", "354")?;
    let msg = format!("From: Hozin Panel <{}>\r\nTo: <{}>\r\nSubject: {}\r\nDate: {}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{}\r\n.\r\n",
        from, to, subject, now(), body.replace('\n', "\r\n"));
    stream.write_all(msg.as_bytes()).map_err(|e| e.to_string())?;
    let r = smtp_read(&mut stream)?;
    if !r.starts_with("250") { return Err(format!("DATA ditolak: {}", r.trim())); }
    let _ = smtp_cmd(&mut stream, "QUIT", "221");
    Ok(())
}
fn otp_code() -> Result<String, String> {
    let mut buf = [0u8; 4];
    fill_random(&mut buf)?;
    Ok(format!("{:06}", u32::from_be_bytes(buf) % 1_000_000))
}
// Sesi login persisten: tetap masuk walau panel restart/update. Yang disimpan
// di sessions.conf (mode 600) hanya hash SHA-256 token + kedaluwarsa, bukan
// token mentah, jadi berkas bocor pun tidak bisa dipakai login.
const SESSION_TTL: u64 = 90 * 24 * 3600; // 90 hari, diperpanjang saat dipakai
fn sessions_conf_path(st: &Arc<State>) -> PathBuf { st.home.join("sessions.conf") }
fn sessions_save(st: &Arc<State>) {
    let mut map = st.sessions.lock().unwrap();
    map.retain(|_, (exp, _)| *exp > now());
    let txt: Vec<String> = map.iter().map(|(h, (exp, _))| format!("{} {}", h, exp)).collect();
    drop(map);
    // Tulis atomik (tmp + rename): panel mati di tengah tulis tidak boleh
    // mengosongkan sessions.conf dan memaksa login ulang.
    let path = sessions_conf_path(st);
    let tmp = path.with_extension("conf.tmp");
    if fs::write(&tmp, txt.join("\n")).is_ok() {
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)); }
        let _ = fs::rename(&tmp, &path);
    }
}
fn sessions_load(st: &Arc<State>) {
    let t = fs::read_to_string(sessions_conf_path(st)).unwrap_or_default();
    let mut map = st.sessions.lock().unwrap();
    for line in t.lines() {
        let mut it = line.split_whitespace();
        if let (Some(h), Some(exp)) = (it.next(), it.next().and_then(|v| v.parse::<u64>().ok())) {
            if exp > now() && h.len() == 64 { map.insert(h.to_string(), (exp, "/root".into())); }
        }
    }
}
fn make_session(st: &Arc<State>, req: &Req) -> Result<(String, String), String> {
    // Token sesi + perangkat dibuat dulu: gagal urandom = login gagal,
    // tidak ada sesi setengah jadi yang tersimpan.
    let tok = rand_token()?;
    let dev = register_device(st, req)?;
    let h = hex(&sha256(tok.as_bytes()));
    st.sessions.lock().unwrap().insert(h, (now() + SESSION_TTL, "/root".into()));
    sessions_save(st);
    Ok((tok, dev))
}
/// Tanggal Expires cookie (RFC 1123 GMT) dari unix time, tanpa crate.
fn cookie_expires(unix: u64) -> String {
    let days = (unix / 86400) as i64;
    let secs = unix % 86400;
    let (hh, mm, ss) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    // Algoritme civil-from-days (Howard Hinnant).
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    let wd = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"]
        [((days % 7 + 7) % 7) as usize];
    let mon = ["Jan", "Feb", "Mar", "Apr", "May", "Jun",
               "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][(m - 1) as usize];
    format!("{}, {:02} {} {} {:02}:{:02}:{:02} GMT", wd, d, mon, y, hh, mm, ss)
}
fn session_cookie_header(req: &Req, tok: &str) -> String {
    // Cookie persisten 90 hari (Max-Age + Expires): refresh/tutup
    // browser/restart panel tidak meminta password lagi. Sesi di
    // server disimpan hash-nya di sessions.conf dan diperpanjang
    // saat dipakai; logout menghapus cookie + sesi.
    let secure = if forwarded_proto(req) == "https" { "; Secure" } else { "" };
    format!("Set-Cookie: panel_session={}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}; Expires={}{}\r\n",
        tok, SESSION_TTL, cookie_expires(now() + SESSION_TTL), secure)
}
fn session_cookies(req: &Req, tok: &str, dev: &str) -> String {
    let secure = if forwarded_proto(req) == "https" { "; Secure" } else { "" };
    format!("{}Set-Cookie: panel_device={}; Path=/; HttpOnly; SameSite=Lax; Max-Age=7776000{}\r\n",
        session_cookie_header(req, tok), dev, secure)
}

// ---------- Log kejadian & peringatan ----------
fn elog(st: &Arc<State>, msg: &str) {
    let line = format!("[{}] {}\n", now(), msg);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(st.home.join("panel.log")) {
        let _ = f.write_all(line.as_bytes());
    }
    // Cetak ke stdout HANYA bila stdout terminal sungguhan. Launcher
    // produksi (install.sh/autostart/watchdog) menjalankan panel dengan
    // stdout+stderr diarahkan ke panel.log yang sama; mencetak juga ke
    // stdout membuat setiap baris log tertulis dua kali persis di file
    // (bukti log sandbox 25 Des 2026, semua baris [timestamp] ganda).
    use std::io::IsTerminal;
    if std::io::stdout().is_terminal() {
        println!("{}", line.trim());
    }
}
fn warnings(st: &Arc<State>) -> Vec<String> {
    // v1.0.153: cache RAM 15 detik single-flight.
    use std::sync::Mutex;
    static CACHE: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap();
    if let Some((t, w)) = &*c {
        if t.elapsed() < Duration::from_secs(15) { return w.clone(); }
    }
    let w = warnings_uncached(st);
    *c = Some((Instant::now(), w.clone()));
    w
}
fn warnings_uncached(st: &Arc<State>) -> Vec<String> {
    let mut w = Vec::new();
    let ss = stats_cached(st);
    if ss.mem_total > 0 && ss.mem_used as f64 / ss.mem_total as f64 > 0.90 { w.push("RAM terpakai di atas 90%".into()); }
    if ss.disk_scope == "container" && ss.disk_total > 0 && ss.disk_used as f64 / ss.disk_total as f64 > 0.85 { w.push("Disk terpakai di atas 85%".into()); }
    {
        let sites = st.sites.lock().unwrap();
        if sites.iter().any(|s| s.kind == "php") && !which("php") {
            w.push("Ada situs PHP tapi PHP belum terpasang".into());
        }
    }
    {
        let wp = st.wp.lock().unwrap().clone();
        if !wp.site.is_empty() && !wp.external() && !mariadb_running() {
            w.push("WordPress terpasang tapi MariaDB lokal tidak jalan. Start dari menu Pasang Aplikasi.".into());
        }
    }
    {
        let fails = st.login_fails.lock().unwrap();
        let locked = fails.values().filter(|(n, until)| *n >= 5 && *until > Instant::now()).count();
        if locked > 0 { w.push(format!("{} alamat IP sedang dikunci karena gagal login berulang", locked)); }
    }
    {
        let u = st.update.lock().unwrap();
        if u.available { w.push(format!("Update panel v{} tersedia (sekarang v{}). Buka menu Sistem untuk update.", u.latest, VERSION)); }
        if u.state == "error" && !u.error.is_empty() { w.push(format!("Update terakhir gagal: {}", u.error)); }
    }
    {
        let tg = st.telegram.lock().unwrap();
        if tg.enabled && tg.last_result.starts_with("gagal") {
            w.push(format!("Backup Telegram terakhir {}", tg.last_result));
        }
    }
    w
}

// ---------- Backup Telegram ----------
fn tg_conf_path(st: &Arc<State>) -> PathBuf { st.home.join("telegram.conf") }
fn tg_load(st: &Arc<State>) {
    let t = fs::read_to_string(tg_conf_path(st)).unwrap_or_default();
    tg_load_text(st, &t, true);
}
fn tg_load_text(st: &Arc<State>, t: &str, decrypt: bool) {
    let mut plaintext_lama = false;
    let mut tg = Telegram::default();
    for line in t.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k {
                "token" => tg.token = if decrypt && !v.is_empty() {
                    match secret_decrypt(st, "telegram_token", v) {
                        Ok((plain, terenkripsi)) => { if !terenkripsi { plaintext_lama = true; } plain }
                        Err(_) => { elog(st, "PERINGATAN token Telegram tidak bisa didekripsi (kunci perangkat berubah/hilang); isi ulang token backup"); String::new() }
                    }
                } else { v.into() },
                "chat_id" => tg.chat_id = v.into(),
                "interval_hours" => tg.interval_hours = v.parse().unwrap_or(6),
                "enabled" => tg.enabled = v == "1",
                "last_backup" => tg.last_backup = v.parse().unwrap_or(0),
                "last_result" => tg.last_result = v.into(),
                _ => {}
            }
        }
    }
    if tg.interval_hours == 0 { tg.interval_hours = 6; }
    // Migrasi sekali (v1.0.73): bawaan lama 24 jam -> 6 jam sesuai
    // permintaan pemilik. Penanda mencegah menimpa pilihan sesudahnya.
    if tg.interval_hours == 24 && !t.contains("interval_migrated=1") {
        tg.interval_hours = 6;
        *st.telegram.lock().unwrap() = tg.clone();
        tg_save(st);
        let _ = fs::OpenOptions::new().append(true).open(tg_conf_path(st))
            .map(|mut f| { use std::io::Write as _; let _ = f.write_all(b"interval_migrated=1\n"); });
        return;
    }
    *st.telegram.lock().unwrap() = tg;
    if plaintext_lama {
        tg_save(st);
        elog(st, "token Telegram lama dimigrasi ke enkripsi at-rest");
    }
}
fn tg_conf_text(tg: &Telegram, enc: &dyn Fn(&str, &str) -> Result<String, String>) -> Result<String, String> {
    Ok(format!("token={}\nchat_id={}\ninterval_hours={}\nenabled={}\nlast_backup={}\nlast_result={}\n",
        enc("telegram_token", &tg.token)?, tg.chat_id, tg.interval_hours,
        if tg.enabled {1} else {0}, tg.last_backup, tg.last_result.replace('\n', " ")))
}
fn tg_save(st: &Arc<State>) {
    let tg = st.telegram.lock().unwrap().clone();
    match tg_conf_text(&tg, &|field, plain| secret_encrypt(st, field, plain)) {
        Ok(txt) => {
            let _ = fs::write(tg_conf_path(st), txt);
            #[cfg(unix)]
            { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(tg_conf_path(st), fs::Permissions::from_mode(0o600)); }
        }
        Err(e) => elog(st, &format!("PERINGATAN telegram.conf tidak disimpan: {}", e)),
    }
}
fn tg_api(tg: &Telegram, method: &str, args: &[String]) -> Result<String, String> {
    if tg.token.is_empty() { return Err("Bot token belum diisi".into()); }
    if tg.chat_id.is_empty() && !matches!(method, "getUpdates" | "getMe") {
        return Err("Bot token / chat id belum diisi".into());
    }
    if !which("curl") { return Err("curl belum terpasang (apt install curl)".into()); }
    let url = format!("https://api.telegram.org/bot{}/{}", tg.token, method);
    // getUpdates long-poll interaktif: nice +5, max-time 35
    // (timeout long-poll 25) supaya pesan Kas terbaca seketika.
    // Unggahan backup/restore tetap nice +19 agar tidak
    // merebut CPU live.
    let (nice_n, max_time) = if method == "getUpdates" {
        ("5", "35")
    } else { ("19", "1800") };
    let mut cmd = Command::new("nice");
    cmd.args(["-n", nice_n, "curl"]);
    cmd.arg("-s").arg("--max-time").arg(max_time).arg(&url);
    for a in args { cmd.arg(a); }
    let out = cmd.output().map_err(|e| e.to_string())?;
    let body = String::from_utf8_lossy(&out.stdout).into_owned();
    if body.contains("\"ok\":true") { Ok(body) }
    else {
        // ambil description kalau ada, jangan tampilkan token
        let desc = body.split("\"description\":\"").nth(1)
            .and_then(|r| r.split('"').next()).unwrap_or("Telegram menolak permintaan");
        Err(format!("Telegram: {}", desc))
    }
}

// ---------- Identitas bot Telegram dari getMe (v1.0.187) ----------
// Kas bertanya username bot panelnya. Panel memanggil getMe
// dengan token existing, menampilkan @username + nama + link
// t.me di menu GPU Sewaan dan Backup Telegram. Token tidak
// pernah masuk respons API/UI/log; hasil di-cache di memori
// (segar 1 jam, gagal dicoba lagi sesudah 5 menit).
fn tg_valid_username(u: &str) -> bool {
    (5..=32).contains(&u.len())
        && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}
fn tg_parse_get_me(body: &str) -> Option<(String, String)> {
    if !body.contains("\"ok\":true") { return None; }
    let username = gpu_json_str(body, "username")?;
    if !tg_valid_username(&username) { return None; }
    let name = gpu_json_str(body, "first_name").unwrap_or_default();
    let name: String = name.chars().take(64).collect();
    Some((username, name))
}
fn tg_bot_identity(st: &Arc<State>) -> (String, String) {
    let (token, username, name, checked) = {
        let tg = st.telegram.lock().unwrap();
        (tg.token.clone(), tg.bot_username.clone(),
         tg.bot_name.clone(), tg.bot_checked_at)
    };
    if token.is_empty() { return (String::new(), String::new()); }
    let now = now();
    let segar = if username.is_empty() { 300 } else { 3600 };
    if checked > 0 && now.saturating_sub(checked) < segar {
        return (username, name);
    }
    // Tandai dulu supaya GET beruntun tidak memanggil getMe
    // berulang; curl pendek 10 detik, nice +19.
    {
        let mut tg = st.telegram.lock().unwrap();
        if tg.token == token { tg.bot_checked_at = now; }
    }
    let url = format!("https://api.telegram.org/bot{}/getMe", token);
    let out = Command::new("nice")
        .args(["-n", "19", "curl", "-s", "--max-time", "10", &url])
        .output();
    if let Ok(out) = out {
        let body = String::from_utf8_lossy(&out.stdout);
        if let Some((u, n)) = tg_parse_get_me(&body) {
            let mut tg = st.telegram.lock().unwrap();
            if tg.token == token {
                tg.bot_username = u.clone();
                tg.bot_name = n.clone();
            }
            return (u, n);
        }
    }
    (username, name)
}
fn tg_bot_json_fields(st: &Arc<State>) -> String {
    let (username, name) = tg_bot_identity(st);
    let link = if username.is_empty() { String::new() }
        else { format!("https://t.me/{}", username) };
    format!("\"bot_username\":\"{}\",\"bot_name\":\"{}\",\"bot_link\":\"{}\",\"owner_id\":{},\"owner_username\":\"{}\"",
        jesc(&username), jesc(&name), jesc(&link), TG_OWNER_ID, TG_OWNER_USERNAME)
}

// ---------- GPU sewaan + Ollama + Telegram AI (v1.0.184) ----------
// Panel (sandbox Altare, tanpa GPU) menyambung SSH ke GPU sewaan
// (mis. AyooTech template Standar / Dahono). Login SSH dua cara
// (v1.0.186): password, atau kunci private .pem (AyooTech memberi
// kunci .pem, bukan password). Keduanya terenkripsi at-rest
// seperti stream key, tidak pernah masuk argv/log/UI sesudah
// disimpan. SSH password lewat SSH_ASKPASS (env, tidak ada di
// ps); kunci .pem ditulis ke berkas temp unik mode 600 hanya
// selama satu panggilan ssh lalu dihapus. Ollama hanya dengar
// localhost di GPU; chat masuk lewat SSH lalu curl ke
// 127.0.0.1:11434 di GPU, API model tidak terbuka ke internet.
fn gpu_conf_path(st: &Arc<State>) -> PathBuf { st.home.join("gpu.conf") }
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // CSI: ESC [ ... huruf akhir; OSC: ESC ] ... BEL/ST.
            match chars.next() {
                Some('[') => {
                    for x in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&x) { break; }
                    }
                }
                Some(']') => {
                    for x in chars.by_ref() {
                        if x == '\u{7}' { break; }
                    }
                }
                _ => {}
            }
        } else if c == '\r' {
            out.push('\n');
        } else if !c.is_control() || c == '\n' || c == '\t' {
            out.push(c);
        }
    }
    out
}
fn gpu_log(st: &Arc<State>, msg: &str) {
    // Buang escape ANSI/control dari keluaran ollama pull/ssh
    // supaya kotak log + hasil salin rapi, tidak bocor meluber.
    let bersih = strip_ansi(msg);
    let mut g = st.gpu.lock().unwrap();
    for line in bersih.lines() {
        let line = line.trim_end();
        if !line.trim().is_empty() { g.log.push(line.chars().take(500).collect()); }
    }
    if g.log.len() > 200 { let n = g.log.len() - 200; g.log.drain(..n); }
}
fn gpu_conf_text(g: &Gpu, enc: &dyn Fn(&str, &str) -> Result<String, String>) -> Result<String, String> {
    // private_key disimpan sebagai base64(PEM) di dalam enkripsi:
    // PEM multiline tidak bisa jadi satu baris conf, dan jalur
    // restore backup (dekripsi -> teks conf polos) tetap satu baris.
    let key_b64 = if g.private_key.is_empty() { String::new() }
        else { gpu_b64(g.private_key.as_bytes()) };
    Ok(format!("host={}\nport={}\nuser={}\npassword={}\nauth={}\nprivate_key={}\nmodel={}\nmode={}\nendpoint_url={}\nendpoint_key={}\nendpoint_model={}\ntelegram_ai={}\ntg_offset={}\n",
        g.host, g.port, g.user, enc("gpu_ssh_password", &g.password)?,
        if g.auth == "key" { "key" } else { "password" },
        enc("gpu_ssh_private_key", &key_b64)?, g.model,
        if g.mode == "endpoint" { "endpoint" } else { "ssh" },
        g.endpoint_url, enc("gpu_endpoint_key", &g.endpoint_key)?,
        g.endpoint_model,
        if g.telegram_ai {1} else {0}, g.tg_offset))
}
fn gpu_save(st: &Arc<State>) {
    let g = st.gpu.lock().unwrap().clone();
    match gpu_conf_text(&g, &|field, plain| secret_encrypt(st, field, plain)) {
        Ok(txt) => {
            let _ = fs::write(gpu_conf_path(st), txt);
            #[cfg(unix)]
            { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(gpu_conf_path(st), fs::Permissions::from_mode(0o600)); }
        }
        Err(e) => elog(st, &format!("PERINGATAN gpu.conf tidak disimpan: {}", e)),
    }
}
fn gpu_load(st: &Arc<State>) {
    let t = fs::read_to_string(gpu_conf_path(st)).unwrap_or_default();
    if !t.is_empty() { gpu_load_text(st, &t, true); }
}
fn gpu_load_text(st: &Arc<State>, t: &str, decrypt: bool) {
    let mut g = Gpu::default();
    let mut plaintext_lama = false;
    for line in t.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k {
                "host" => g.host = v.into(),
                "port" => g.port = v.parse().unwrap_or(22),
                "user" => g.user = v.into(),
                "password" => g.password = if decrypt && !v.is_empty() {
                    match secret_decrypt(st, "gpu_ssh_password", v) {
                        Ok((plain, terenkripsi)) => { if !terenkripsi { plaintext_lama = true; } plain }
                        Err(_) => { elog(st, "PERINGATAN password SSH GPU tidak bisa didekripsi (kunci perangkat berubah/hilang); isi ulang di menu GPU Sewaan"); String::new() }
                    }
                } else { v.into() },
                "auth" => g.auth = if v == "key" { "key".into() } else { "password".into() },
                "private_key" => {
                    let b64 = if decrypt && !v.is_empty() {
                        match secret_decrypt(st, "gpu_ssh_private_key", v) {
                            Ok((plain, terenkripsi)) => { if !terenkripsi { plaintext_lama = true; } plain }
                            Err(_) => { elog(st, "PERINGATAN kunci .pem GPU tidak bisa didekripsi (kunci perangkat berubah/hilang); upload ulang di menu GPU Sewaan"); String::new() }
                        }
                    } else { v.into() };
                    g.private_key = gpu_unb64(&b64)
                        .map(|b| String::from_utf8_lossy(&b).into_owned())
                        .unwrap_or_default();
                }
                "model" => if !v.is_empty() { g.model = v.into() },
                "mode" => g.mode = if v == "endpoint" { "endpoint".into() } else { "ssh".into() },
                "endpoint_url" => g.endpoint_url = v.into(),
                "endpoint_key" => g.endpoint_key = if decrypt && !v.is_empty() {
                    match secret_decrypt(st, "gpu_endpoint_key", v) {
                        Ok((plain, terenkripsi)) => { if !terenkripsi { plaintext_lama = true; } plain }
                        Err(_) => { elog(st, "PERINGATAN API key endpoint AI tidak bisa didekripsi (kunci perangkat berubah/hilang); isi ulang di menu GPU Sewaan"); String::new() }
                    }
                } else { v.into() },
                "endpoint_model" => g.endpoint_model = v.into(),
                "telegram_ai" => g.telegram_ai = v == "1",
                "tg_offset" => g.tg_offset = v.parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    if g.port == 0 { g.port = 22; }
    // Conf lama (sebelum v1.0.186) tidak punya auth: kunci .pem
    // yang ada berarti login kunci, selain itu password.
    if g.auth.is_empty() {
        g.auth = if g.private_key.is_empty() { "password".into() } else { "key".into() };
    }
    if g.user.is_empty() { g.user = "root".into(); }
    if g.mode.is_empty() { g.mode = "ssh".into(); }
    g.status = if g.mode == "endpoint" {
        if g.endpoint_url.is_empty() { "belum diatur".into() } else { "endpoint tersimpan, belum dites".into() }
    } else if g.host.is_empty() { "belum diatur".into() } else { "tersimpan, belum dites".into() };
    *st.gpu.lock().unwrap() = g;
    if plaintext_lama { gpu_save(st); elog(st, "rahasia SSH GPU lama dimigrasi ke enkripsi at-rest"); }
}
fn gpu_valid_host(v: &str) -> bool {
    !v.is_empty() && v.len() <= 253
        && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        && !v.starts_with('-')
}
fn gpu_valid_user(v: &str) -> bool {
    !v.is_empty() && v.len() <= 64
        && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        && !v.starts_with('-')
}
fn gpu_valid_model(v: &str) -> bool {
    !v.is_empty() && v.len() <= 128
        && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '/'))
        && !v.starts_with('-') && !v.contains("..")
}
fn gpu_b64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        out.push(T[(b[0] >> 2) as usize] as char);
        out.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 { T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(b[2] & 63) as usize] as char } else { '=' });
    }
    out
}
fn gpu_unb64(s: &str) -> Option<Vec<u8>> {
    let s: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if s.is_empty() { return Some(Vec::new()); }
    let val = |b: u8| -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a' + 26) as u32),
            b'0'..=b'9' => Some((b - b'0' + 52) as u32),
            b'+' => Some(62), b'/' => Some(63), b'=' => Some(0),
            _ => None,
        }
    };
    let mut out = Vec::new();
    for chunk in s.chunks(4) {
        if chunk.len() < 2 { return None; }
        let mut n: u32 = 0;
        for i in 0..4 {
            n = (n << 6) | val(*chunk.get(i).unwrap_or(&b'='))?;
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 && chunk[2] != b'=' { out.push((n >> 8) as u8); }
        if chunk.len() > 3 && chunk[3] != b'=' { out.push(n as u8); }
    }
    Some(out)
}
/// Normalisasi + validasi kunci private PEM (upload/tempel dari
/// penyedia, mis. ayootech-gpu.pem). Tolak kunci berpassphrase
/// (panel tidak bisa menjawab prompt passphrase) dan isi bukan PEM.
fn gpu_normalize_pem(raw: &str) -> Result<String, String> {
    let t = raw.replace("\r\n", "\n").replace('\r', "\n");
    let t = t.trim();
    if t.is_empty() { return Err("Kunci .pem kosong".into()); }
    if t.len() > 16384 { return Err("Kunci .pem terlalu besar (maks 16 KB)".into()); }
    if t.contains('\0') { return Err("Kunci .pem tidak valid".into()); }
    let mut lines = t.lines().map(|l| l.trim()).filter(|l| !l.is_empty());
    let first = lines.next().unwrap_or("");
    let last = t.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).last().unwrap_or("");
    let jenis = if first == "-----BEGIN PRIVATE KEY-----" { Some("") }
        else { first.strip_prefix("-----BEGIN ")
            .and_then(|r| r.strip_suffix(" PRIVATE KEY-----")) };
    let jenis = match jenis {
        Some(j) if ["", "OPENSSH", "RSA", "EC", "DSA"].contains(&j.trim()) => j.trim(),
        _ => return Err("Isi bukan kunci private PEM (harus diawali -----BEGIN ... PRIVATE KEY-----). Unduh berkas .pem dari halaman sewa GPU lalu upload/tempel isinya".into()),
    };
    if first.contains("ENCRYPTED") {
        return Err("Kunci .pem berpassphrase tidak didukung; pakai kunci tanpa passphrase dari penyedia".into());
    }
    let akhir = if jenis.is_empty() { "-----END PRIVATE KEY-----".to_string() }
        else { format!("-----END {} PRIVATE KEY-----", jenis) };
    if last != akhir {
        return Err("Kunci .pem terpotong (baris akhir -----END ... PRIVATE KEY----- tidak ada)".into());
    }
    // Badan PEM: base64 (header lama Proc-Type/DEK-Info ditolak
    // karena itu kunci terenkripsi passphrase).
    let mut badan = String::new();
    for line in t.lines().map(|l| l.trim()).filter(|l| !l.is_empty()) {
        if line.starts_with("-----") { continue; }
        if line.contains(':') {
            return Err("Kunci .pem berpassphrase tidak didukung; pakai kunci tanpa passphrase dari penyedia".into());
        }
        if !line.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')) {
            return Err("Kunci .pem tidak valid (badan bukan base64)".into());
        }
        badan.push_str(line);
    }
    if badan.len() < 100 || gpu_unb64(&badan).map(|b| b.len()).unwrap_or(0) < 64 {
        return Err("Kunci .pem tidak valid (terlalu pendek/rusak)".into());
    }
    Ok(format!("{}\n", t.lines().map(|l| l.trim())
        .filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")))
}
fn gpu_ssh(st: &Arc<State>, remote: &str, timeout_secs: u64) -> Result<String, String> {
    let g = st.gpu.lock().unwrap().clone();
    let pakai_kunci = g.auth == "key"
        || (g.auth.is_empty() && !g.private_key.is_empty());
    if g.host.is_empty() {
        return Err("Host SSH GPU belum diisi di menu GPU Sewaan".into());
    }
    if pakai_kunci && g.private_key.is_empty() {
        return Err("Kunci .pem GPU belum diupload/ditempel di menu GPU Sewaan (unduh dari halaman sewa penyedia, mis. ayootech-gpu.pem)".into());
    }
    if !pakai_kunci && g.password.is_empty() {
        return Err("Password SSH GPU belum diisi di menu GPU Sewaan (atau ganti login ke kunci .pem)".into());
    }
    if !gpu_valid_host(&g.host) || !gpu_valid_user(&g.user) {
        return Err("Host/user SSH GPU tidak valid".into());
    }
    if !which("ssh") { return Err("ssh belum terpasang di sandbox (apt install openssh-client)".into()); }
    let known = st.home.join("gpu-known-hosts");
    let mut cmd = Command::new("nice");
    cmd.args(["-n", "10", "ssh",
           "-p", &g.port.to_string(),
           "-o", "StrictHostKeyChecking=accept-new",
           "-o", &format!("UserKnownHostsFile={}", known.display()),
           "-o", "ConnectTimeout=15",
           "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=4"]);
    // Kunci .pem: berkas temp unik per panggilan (chat/install/
    // Telegram bisa bersamaan), mode 600, dihapus sesudah ssh
    // selesai/timeout/gagal jalan. Isi kunci tidak masuk argv.
    let mut key_path: Option<PathBuf> = None;
    if pakai_kunci {
        use std::sync::atomic::{AtomicU64, Ordering};
        static URUT: AtomicU64 = AtomicU64::new(0);
        let n = URUT.fetch_add(1, Ordering::Relaxed);
        let path = st.home.join(format!(".gpu-ssh-key-{}-{}", std::process::id(), n));
        let pem = if g.private_key.ends_with('\n') { g.private_key.clone() }
            else { format!("{}\n", g.private_key) };
        fs::write(&path, pem).map_err(|e| format!("kunci .pem temp gagal ditulis: {}", e))?;
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)); }
        cmd.args(["-i", &path.to_string_lossy(),
                  "-o", "IdentitiesOnly=yes",
                  "-o", "BatchMode=yes",
                  "-o", "PreferredAuthentications=publickey",
                  "-o", "PubkeyAuthentication=yes",
                  "-o", "PasswordAuthentication=no"]);
        key_path = Some(path);
    } else {
        let askpass = st.home.join(".gpu-askpass.sh");
        let _ = fs::write(&askpass, "#!/bin/sh\nprintf %s \"$HOZIN_GPU_SSH_PASS\"\n");
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&askpass, fs::Permissions::from_mode(0o700)); }
        cmd.args(["-o", "PreferredAuthentications=password,keyboard-interactive",
                  "-o", "PubkeyAuthentication=no",
                  "-o", "NumberOfPasswordPrompts=1"])
            .env("SSH_ASKPASS", &askpass)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env("DISPLAY", ":0")
            .env("HOZIN_GPU_SSH_PASS", &g.password);
    }
    let hasil = (|| -> Result<String, String> {
        let mut child = cmd
            .arg(format!("{}@{}", g.user, g.host)).arg(remote)
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().map_err(|e| format!("ssh gagal jalan: {}", e))?;
        let mut readers = Vec::new();
        for pipe in [child.stdout.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
                     child.stderr.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>)] {
            if let Some(mut p) = pipe {
                readers.push(std::thread::spawn(move || {
                    let mut buf = Vec::new();
                    let _ = p.read_to_end(&mut buf);
                    buf
                }));
            }
        }
        let mulai = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) => {
                    if mulai.elapsed() > Duration::from_secs(timeout_secs) {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(format!("SSH GPU timeout {} detik", timeout_secs));
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(e) => return Err(e.to_string()),
            }
        };
        let mut gabung = String::new();
        for r in readers {
            if let Ok(buf) = r.join() { gabung.push_str(&String::from_utf8_lossy(&buf)); }
        }
        if !g.password.is_empty() { gabung = gabung.replace(&g.password, "***"); }
        if !g.private_key.is_empty() { gabung = gabung.replace(g.private_key.trim(), "***"); }
        let potong: String = gabung.chars().rev().take(20000).collect::<String>()
            .chars().rev().collect();
        if status.success() { Ok(potong) }
        else {
            let ringkas: String = potong.lines().rev().take(5).collect::<Vec<_>>()
                .into_iter().rev().collect::<Vec<_>>().join(" | ");
            Err(format!("SSH GPU gagal ({}): {}", status,
                if ringkas.is_empty() {
                    if pakai_kunci { "tanpa keluaran; cek host/port/kunci .pem dan GPU masih menyala" }
                    else { "tanpa keluaran; cek host/port/password dan GPU masih menyala" }
                } else { &ringkas }))
        }
    })();
    if let Some(path) = key_path { let _ = fs::remove_file(path); }
    hasil
}
/// Normalisasi base URL endpoint OpenAI-compatible (mis.
/// https://mcp.ayootech.com/v1). Hanya https, tanpa userinfo/
/// query/fragment/spasi; akhiran /chat/completions dibuang
/// supaya chat URL selalu base + /chat/completions.
fn gpu_normalize_endpoint_url(raw: &str) -> Result<String, String> {
    let t = raw.trim().trim_end_matches('/');
    let rest = t.strip_prefix("https://")
        .ok_or("Base URL endpoint harus diawali https:// (mis. https://mcp.ayootech.com/v1)")?;
    if rest.is_empty() || rest.len() > 500
        || rest.chars().any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\' | '@' | '?' | '#' | '<' | '>')) {
        return Err("Base URL endpoint tidak valid".into());
    }
    let (hostport, _path) = match rest.split_once('/') {
        Some((h, p)) => (h, p),
        None => (rest, ""),
    };
    let host = hostport.rsplit(':').next().unwrap_or("");
    let host = if hostport.contains(':') {
        let (h, port) = hostport.rsplit_once(':').unwrap();
        if port.parse::<u16>().map(|p| p == 0).unwrap_or(true) {
            return Err("Port base URL endpoint tidak valid".into());
        }
        h
    } else { host };
    if !gpu_valid_host(host) {
        return Err("Host base URL endpoint tidak valid".into());
    }
    let base = t.strip_suffix("/chat/completions").unwrap_or(t)
        .trim_end_matches('/');
    Ok(base.to_string())
}
fn gpu_endpoint_chat_url(base: &str) -> String {
    format!("{}/chat/completions", base.trim_end_matches('/'))
}
/// Chat langsung ke endpoint OpenAI-compatible dari panel.
/// API key tidak masuk argv/log: ditulis ke berkas config curl
/// temp unik mode 600, dihapus sesudahnya (seperti kunci .pem).
fn gpu_endpoint_chat(st: &Arc<State>, prompt: &str, max_tokens: u32)
    -> Result<String, String> {
    let g = st.gpu.lock().unwrap().clone();
    if g.endpoint_url.is_empty() || g.endpoint_key.is_empty()
        || g.endpoint_model.is_empty() {
        return Err("Endpoint AI belum lengkap: isi base URL, API key, dan model di menu GPU Sewaan".into());
    }
    let base = gpu_normalize_endpoint_url(&g.endpoint_url)?;
    if !gpu_valid_model(&g.endpoint_model) {
        return Err("Nama model endpoint tidak valid".into());
    }
    if !which("curl") { return Err("curl belum terpasang di sandbox".into()); }
    use std::sync::atomic::{AtomicU64, Ordering};
    static URUT: AtomicU64 = AtomicU64::new(0);
    let n = URUT.fetch_add(1, Ordering::Relaxed);
    let cfg_path = st.home.join(format!(".gpu-endpoint-curl-{}-{}", std::process::id(), n));
    // Escape untuk config curl: backslash dan kutip ganda.
    let key_esc = g.endpoint_key.replace('\\', "\\\\").replace('"', "\\\"");
    let cfg = format!("header = \"Authorization: Bearer {}\"\nheader = \"Content-Type: application/json\"\n", key_esc);
    fs::write(&cfg_path, cfg)
        .map_err(|e| format!("config curl endpoint gagal ditulis: {}", e))?;
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&cfg_path, fs::Permissions::from_mode(0o600)); }
    let payload = format!(
        "{{\"model\":\"{}\",\"stream\":false,\"max_tokens\":{},\"messages\":[{{\"role\":\"system\",\"content\":\"{}\"}},{{\"role\":\"user\",\"content\":\"{}\"}}]}}",
        jesc(&g.endpoint_model), max_tokens,
        jesc("Kamu asisten ngoding dan teknis untuk Hozin King. Jawab bahasa Indonesia yang baik, ringkas, langsung ke inti. Beri kode lengkap bila diminta membuat sesuatu."),
        jesc(prompt));
    let hasil = (|| -> Result<String, String> {
        let mut child = Command::new("nice")
            .args(["-n", "5", "curl", "-sS", "--max-time", "300",
                   "--connect-timeout", "15",
                   "-K", &cfg_path.to_string_lossy(),
                   "-w", "\n%{http_code}",
                   "--data-binary", "@-",
                   &gpu_endpoint_chat_url(&base)])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().map_err(|e| format!("curl endpoint gagal jalan: {}", e))?;
        if let Some(mut sin) = child.stdin.take() {
            use std::io::Write;
            let _ = sin.write_all(payload.as_bytes());
        }
        let out = child.wait_with_output()
            .map_err(|e| format!("curl endpoint gagal: {}", e))?;
        let body = String::from_utf8_lossy(&out.stdout).into_owned();
        let (body, kode) = match body.rsplit_once('\n') {
            Some((b, k)) if k.trim().chars().all(|c| c.is_ascii_digit()) && !k.trim().is_empty() =>
                (b.to_string(), k.trim().to_string()),
            _ => (body, String::new()),
        };
        let body = if g.endpoint_key.is_empty() { body }
            else { body.replace(&g.endpoint_key, "***") };
        if kode != "200" {
            let pesan = gpu_json_str(&body, "message")
                .or_else(|| gpu_json_str(&body, "error"))
                .unwrap_or_else(|| {
                    let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    if e.is_empty() { body.chars().take(300).collect() } else { e }
                });
            return Err(format!("Endpoint AI gagal (HTTP {}): {}",
                if kode.is_empty() { "?" } else { &kode }, pesan));
        }
        gpu_json_str(&body, "content")
            .filter(|x| !x.trim().is_empty())
            .ok_or_else(|| "Endpoint AI tidak memberi jawaban (cek nama model di menu GPU Sewaan)".to_string())
    })();
    let _ = fs::remove_file(&cfg_path);
    hasil
}
fn gpu_test(st: &Arc<State>) -> Result<String, String> {
    if st.gpu.lock().unwrap().mode == "endpoint" {
        gpu_log(st, "tes endpoint AI (chat ping)...");
        let jawab = gpu_endpoint_chat(st, "Balas persis: ok", 16)?;
        let model = st.gpu.lock().unwrap().endpoint_model.clone();
        st.gpu.lock().unwrap().status = "endpoint AI tersambung".into();
        let out = format!("Endpoint AI tersambung, model {} menjawab: {}", model,
            jawab.trim().chars().take(120).collect::<String>());
        gpu_log(st, &out);
        return Ok(out);
    }
    gpu_log(st, "tes koneksi SSH GPU...");
    let out = gpu_ssh(st,
        "echo HOST:$(hostname); nvidia-smi -L 2>/dev/null || echo 'GPU: tidak terbaca nvidia-smi'; \
         if command -v ollama >/dev/null 2>&1; then ollama --version; ollama list 2>/dev/null | head -20; \
         else echo 'Ollama: belum terpasang'; fi",
        60)?;
    st.gpu.lock().unwrap().status = "SSH tersambung".into();
    gpu_log(st, &out);
    Ok(out)
}
fn gpu_install_async(st: &Arc<State>) -> Result<String, String> {
    if st.gpu.lock().unwrap().mode == "endpoint" {
        return Err("Mode Endpoint AI tidak perlu install: model sudah jalan di penyedia, langsung Tes Koneksi lalu chat".into());
    }
    let model = {
        let mut g = st.gpu.lock().unwrap();
        if g.busy { return Err("Install GPU sedang jalan, tunggu selesai".into()); }
        if !gpu_valid_model(&g.model) { return Err("Nama model tidak valid".into()); }
        g.busy = true;
        g.status = format!("memasang Ollama + model {}...", g.model);
        g.model.clone()
    };
    let st2 = st.clone();
    std::thread::spawn(move || {
        gpu_log(&st2, &format!("install Ollama + model {} mulai (bisa belasan menit)...", model));
        elog(&st2, &format!("GPU sewaan: install Ollama + model {} mulai", model));
        security_alert_internal(&st2, "GPU/config",
            "Install Ollama/model GPU dimulai",
            &format!("Model {}.", model));
        let installer = concat!("https://ollama", ".com/install.sh");
        let remote = format!(
            "set -e; \
             if ! command -v ollama >/dev/null 2>&1; then \
               curl -fsSL {} -o /tmp/hozin-ollama-install.sh; \
               sh /tmp/hozin-ollama-install.sh; fi; \
             if ! curl -s --max-time 3 http://127.0.0.1:11434/api/version >/dev/null 2>&1; then \
               nohup ollama serve >/tmp/hozin-ollama.log 2>&1 & sleep 3; fi; \
             ollama pull {}; \
             curl -s --max-time 120 http://127.0.0.1:11434/api/generate \
               -H 'Content-Type: application/json' \
               -d '{{\"model\":\"{}\",\"keep_alive\":\"2h\"}}' >/dev/null 2>&1 || true; \
             ollama list",
            installer, model, model);
        let hasil = gpu_ssh(&st2, &remote, 3600);
        let mut g = st2.gpu.lock().unwrap();
        g.busy = false;
        match hasil {
            Ok(out) => {
                g.status = format!("Ollama + {} siap", model);
                drop(g);
                gpu_log(&st2, &out);
                gpu_log(&st2, "install selesai: model siap dipakai chat panel/Telegram");
                elog(&st2, &format!("GPU sewaan: Ollama + model {} siap", model));
                security_alert_internal(&st2, "GPU/config",
                    "Install Ollama/model GPU selesai",
                    &format!("Model {} siap.", model));
            }
            Err(e) => {
                g.status = "install gagal, lihat log GPU".into();
                drop(g);
                gpu_log(&st2, &format!("install gagal: {}", e));
                elog(&st2, &format!("PERINGATAN GPU sewaan install gagal: {}", e));
                security_alert_internal(&st2, "GPU/config",
                    "Install Ollama/model GPU gagal",
                    &format!("Model {}; {}", model,
                        e.chars().take(200).collect::<String>()));
            }
        }
    });
    Ok("Install Ollama + model jalan di latar; pantau status/log di menu GPU Sewaan".into())
}
fn gpu_json_str(body: &str, key: &str) -> Option<String> {
    let pat = format!("\"{}\":", key);
    let rest = body.split(&pat).nth(1)?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('u') => {
                    let hex4: String = chars.by_ref().take(4).collect();
                    let mut cp = u32::from_str_radix(&hex4, 16).unwrap_or(0xfffd);
                    if (0xd800..0xdc00).contains(&cp) {
                        let mut it = chars.clone();
                        if it.next() == Some('\\') && it.next() == Some('u') {
                            let lo_s: String = it.by_ref().take(4).collect();
                            if let Ok(lo) = u32::from_str_radix(&lo_s, 16) {
                                if (0xdc00..0xe000).contains(&lo) {
                                    cp = 0x10000 + ((cp - 0xd800) << 10) + (lo - 0xdc00);
                                    chars = it;
                                }
                            }
                        }
                    }
                    out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                }
                Some(x) => out.push(x),
                None => break,
            },
            c => out.push(c),
        }
    }
    None
}
/// Inti chat model (blocking, dipanggil thread job/Telegram).
/// Batas generate 300 detik: cukup untuk muat model 14B +
/// jawaban 2048 token di RTX 3060, tidak menggantung 11 menit.
fn gpu_chat_blocking(st: &Arc<State>, prompt: &str) -> Result<String, String> {
    let (model, endpoint) = {
        let g = st.gpu.lock().unwrap();
        (if g.mode == "endpoint" { g.endpoint_model.clone() } else { g.model.clone() },
         g.mode == "endpoint")
    };
    if endpoint {
        return gpu_endpoint_chat(st, prompt, 2048);
    }
    let payload = format!(
        "{{\"model\":\"{}\",\"stream\":false,\"keep_alive\":\"2h\",\"options\":{{\"num_predict\":2048,\"temperature\":0.2}},\"messages\":[{{\"role\":\"system\",\"content\":\"{}\"}},{{\"role\":\"user\",\"content\":\"{}\"}}]}}",
        jesc(&model),
        jesc("Kamu asisten ngoding dan teknis untuk Hozin King. Jawab bahasa Indonesia yang baik, ringkas, langsung ke inti. Beri kode lengkap bila diminta membuat sesuatu."),
        jesc(prompt));
    let remote = format!(
        "if ! curl -s --max-time 5 http://127.0.0.1:11434/api/version >/dev/null 2>&1; then            if command -v ollama >/dev/null 2>&1; then              nohup ollama serve >/tmp/hozin-ollama.log 2>&1 & sleep 3;            else echo '{{\"error\":\"Ollama belum terpasang di GPU, tekan Install Ollama + Model\"}}'; exit 0; fi; fi;          printf %s {} | base64 -d | curl -sS --max-time 300 http://127.0.0.1:11434/api/chat          -H 'Content-Type: application/json' -d @-",
        gpu_b64(payload.as_bytes()));
    let body = gpu_ssh(st, &remote, 330)?;
    if let Some(err) = gpu_json_str(&body, "error") {
        return Err(format!("Ollama: {} (model sudah diinstall? tekan Install Ollama + Model)", err));
    }
    gpu_json_str(&body, "content")
        .filter(|x| !x.trim().is_empty())
        .ok_or_else(|| format!(
            "Ollama tidak memberi jawaban; cek Ollama jalan di GPU (Tes Koneksi). Keluaran: {}",
            strip_ansi(&body).chars().take(300).collect::<String>()))
}
/// Mulai job chat async; kembali seketika dengan nomor job.
/// Satu job sekali waktu (panel + Telegram berbagi antrean ini).
fn gpu_chat_start(st: &Arc<State>, prompt: &str) -> Result<u64, String> {
    let prompt = prompt.trim().to_string();
    if prompt.is_empty() { return Err("Prompt kosong".into()); }
    if prompt.chars().count() > 8000 {
        return Err("Prompt terlalu panjang (maks 8000 karakter)".into());
    }
    let (job, model) = {
        let mut g = st.gpu.lock().unwrap();
        if g.chat_busy {
            return Err(format!(
                "Model sedang menjawab pertanyaan lain ({} detik), tunggu sebentar",
                now().saturating_sub(g.chat_started)));
        }
        let model = if g.mode == "endpoint" { g.endpoint_model.clone() } else { g.model.clone() };
        if !gpu_valid_model(&model) { return Err("Nama model tidak valid".into()); }
        g.chat_job += 1;
        g.chat_busy = true;
        g.chat_state = "running".into();
        g.chat_answer.clear();
        g.chat_error.clear();
        g.chat_started = now();
        g.chat_took = 0;
        (g.chat_job, model)
    };
    gpu_log(st, &format!("chat model {} mulai (job {}, {} karakter prompt)",
        model, job, prompt.chars().count()));
    let st2 = st.clone();
    std::thread::spawn(move || {
        let mulai = Instant::now();
        let hasil = gpu_chat_blocking(&st2, &prompt);
        let took = mulai.elapsed().as_secs();
        {
            let mut g = st2.gpu.lock().unwrap();
            if g.chat_job == job {
                g.chat_busy = false;
                g.chat_took = took;
                match &hasil {
                    Ok(jawaban) => {
                        g.chat_state = "done".into();
                        g.chat_answer = jawaban.clone();
                        g.chat_error.clear();
                    }
                    Err(e) => {
                        g.chat_state = "error".into();
                        g.chat_error = e.clone();
                    }
                }
            }
        }
        match &hasil {
            Ok(j) => gpu_log(&st2, &format!(
                "chat model {} dijawab dalam {} detik ({} karakter jawaban)",
                model, took, j.chars().count())),
            Err(e) => gpu_log(&st2, &format!(
                "chat gagal sesudah {} detik: {}", took, e)),
        }
    });
    Ok(job)
}
/// Tunggu job selesai (jalur Telegram); polling status job.
fn gpu_chat_wait(st: &Arc<State>, job: u64, timeout_secs: u64)
    -> Result<String, String> {
    let mulai = Instant::now();
    loop {
        {
            let g = st.gpu.lock().unwrap();
            if g.chat_job == job && !g.chat_busy {
                return if g.chat_state == "done" {
                    Ok(g.chat_answer.clone())
                } else {
                    Err(if g.chat_error.is_empty() {
                        "model tidak menjawab".into()
                    } else { g.chat_error.clone() })
                };
            }
            if g.chat_job != job && !g.chat_busy && g.chat_state == "done" {
                return Ok(g.chat_answer.clone());
            }
        }
        if mulai.elapsed() > Duration::from_secs(timeout_secs) {
            return Err(format!(
                "model belum menjawab sesudah {} detik, cek Log GPU Sewaan di panel",
                timeout_secs));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
/// Owner Telegram Kas (diberikan Kas 29 Des 2026): ID tetap ini
/// selalu diakui owner walau chat_id panel kosong/berbeda.
const TG_OWNER_ID: i64 = 2043313429;
const TG_OWNER_USERNAME: &str = "libownengine_so";
fn tg_owner_chat_id(cfg_chat_id: &str) -> i64 {
    let cfg: i64 = cfg_chat_id.trim().parse().unwrap_or(0);
    if cfg != 0 { cfg } else { TG_OWNER_ID }
}
fn gpu_tg_owner_ok(cfg_chat_id: &str, chat_id: i64, from_id: i64, chat_type: &str) -> bool {
    let cfg: i64 = cfg_chat_id.trim().parse().unwrap_or(0);
    chat_type == "private" && chat_id == from_id
        && (chat_id == TG_OWNER_ID || (cfg != 0 && chat_id == cfg))
}

/// Katalog model GPU per kategori (v1.0.191): sama dengan
/// daftar dropdown panel v1.0.185, dibawa ke Rust supaya Kas
/// bisa ganti model langsung dari Telegram (/models daftar
/// bernomor, /model <nomor/nama> pilih + install async).
/// (kategori, [(model, info ukuran/VRAM singkat)])
const GPU_MODEL_CATALOG: &[(&str, &[(&str, &str)])] = &[
    ("Coding (ngoding)", &[
        ("qwen2.5-coder:14b", "9,0 GB · muat 12 GB · REKOMENDASI ngoding"),
        ("qwen2.5-coder:7b", "4,7 GB · muat 12 GB · cepat"),
        ("deepseek-coder-v2:16b", "8,9 GB · muat 12 GB · MoE cepat"),
        ("devstral:24b", "14 GB · perlu 16-24 GB · agen ngoding"),
        ("qwen3-coder:30b", "19 GB · perlu 24 GB · agen ngoding besar"),
        ("qwen2.5-coder:32b", "20 GB · perlu 24 GB"),
    ]),
    ("Abliterated (tanpa penolakan)", &[
        ("huihui_ai/qwen2.5-coder-abliterate:14b", "9,0 GB · muat 12 GB · REKOMENDASI abli ngoding"),
        ("huihui_ai/qwen2.5-coder-abliterate:7b", "4,7 GB · muat 12 GB · abli ngoding cepat"),
        ("huihui_ai/qwen3-abliterated:8b", "5,0 GB · muat 12 GB · abli chat+berpikir"),
        ("huihui_ai/qwen3-abliterated:14b", "9,0 GB · muat 12 GB · abli lebih pintar"),
        ("huihui_ai/qwen2.5-abliterate:14b", "9,0 GB · muat 12 GB · abli chat umum"),
        ("huihui_ai/deepseek-r1-abliterated:14b", "9,0 GB · muat 12 GB · abli reasoning"),
    ]),
    ("Uncensored (tanpa sensor)", &[
        ("dolphin3:8b", "4,9 GB · muat 12 GB · REKOMENDASI uncensored"),
        ("dolphin-mistral", "4,1 GB · muat 12 GB · uncensored klasik"),
        ("llama2-uncensored:7b", "3,8 GB · muat 12 GB · lama, tidak disarankan"),
    ]),
    ("Reasoning (berpikir)", &[
        ("deepseek-r1:14b", "9,0 GB · muat 12 GB · REKOMENDASI reasoning"),
        ("qwen3:14b", "9,3 GB · muat 12 GB · berpikir + chat"),
        ("deepseek-r1:8b", "5,2 GB · muat 12 GB · reasoning cepat"),
        ("qwen3:8b", "5,2 GB · muat 12 GB"),
    ]),
    ("Chat umum", &[
        ("qwen2.5:14b", "9,0 GB · muat 12 GB · chat umum pintar"),
        ("llama3.1:8b", "4,9 GB · muat 12 GB"),
        ("qwen2.5:7b", "4,7 GB · muat 12 GB · cepat"),
    ]),
    ("Vision (baca gambar)", &[
        ("qwen2.5vl:7b", "6,0 GB · muat 12 GB · REKOMENDASI baca gambar"),
        ("llama3.2-vision:11b", "7,8 GB · muat 12 GB"),
        ("llava:13b", "8,0 GB · muat 12 GB · klasik"),
        ("llava:7b", "4,7 GB · muat 12 GB · cepat"),
    ]),
];
fn gpu_model_flat() -> Vec<(&'static str, &'static str, &'static str)> {
    let mut out = Vec::new();
    for (kat, models) in GPU_MODEL_CATALOG {
        for (model, info) in *models { out.push((*kat, *model, *info)); }
    }
    out
}
/// /model <nomor|nama>: nomor daftar /models, nama persis,
/// potongan nama unik, atau nama model khusus Ollama/GGUF HF
/// yang valid (mis. hf.co/pemilik/repo-GGUF:Q4_K_M).
fn gpu_model_resolve(arg: &str) -> Result<String, String> {
    let a = arg.trim();
    let flat = gpu_model_flat();
    if a.is_empty() {
        return Err("tulis nomor dari /models atau nama model".into());
    }
    if let Ok(n) = a.parse::<usize>() {
        if (1..=flat.len()).contains(&n) {
            return Ok(flat[n - 1].1.to_string());
        }
        return Err(format!("nomor {} di luar daftar 1-{}", n, flat.len()));
    }
    let rendah = a.to_lowercase();
    for (_, model, _) in &flat {
        if model.to_lowercase() == rendah { return Ok(model.to_string()); }
    }
    let cocok: Vec<&str> = flat.iter().map(|x| x.1)
        .filter(|m| m.to_lowercase().contains(&rendah)).collect();
    match cocok.len() {
        1 => return Ok(cocok[0].to_string()),
        n if n > 1 => return Err(format!(
            "\"{}\" cocok ke {} model ({}), tulis lebih lengkap atau pakai nomor /models",
            a, n, cocok.join(", "))),
        _ => {}
    }
    if gpu_valid_model(a) { return Ok(a.to_string()); }
    Err(format!("nama model \"{}\" tidak valid; lihat /models", a))
}
/// Daftar /models: bernomor global per kategori, model aktif
/// ditandai. Filter kategori opsional (/models abliterated),
/// nomor tetap nomor global supaya /model <nomor> konsisten.
fn gpu_models_text(active: &str, filter: &str) -> String {
    let f = filter.trim().to_lowercase();
    let mut out = format!("Model aktif: {}\nGanti: /model <nomor> atau /model <nama>\n",
        if active.is_empty() { "-" } else { active });
    let mut nomor = 0usize;
    let mut tampil = 0usize;
    for (kat, models) in GPU_MODEL_CATALOG {
        let baris: Vec<String> = models.iter().map(|(model, info)| {
            nomor += 1;
            format!("{}. {}{} — {}", nomor, model,
                if *model == active { " ✓ AKTIF" } else { "" }, info)
        }).collect();
        if f.is_empty() || kat.to_lowercase().contains(&f) {
            tampil += baris.len();
            out.push_str(&format!("\n{}\n{}\n", kat, baris.join("\n")));
        }
    }
    if tampil == 0 {
        out.push_str(&format!(
            "\nKategori \"{}\" tidak ada. Kategori: coding, abliterated, uncensored, reasoning, chat, vision. /models untuk semua.",
            filter.trim()));
    } else {
        out.push_str("\nContoh: /model 7 · /model dolphin3:8b · /models abliterated");
    }
    out
}
/// Ganti model langsung dari Telegram (owner saja, sudah
/// lolos gpu_tg_owner_ok di poller). SSH: model disimpan,
/// install async jalan, ack diedit berisi progres lalu hasil
/// akhir (typing dijaga); install gagal model dikembalikan
/// ke model lama supaya chat tidak rusak. Endpoint AI: nama
/// model endpoint diganti + disimpan, tanpa install.
fn gpu_tg_switch_model(st: &Arc<State>, chat_id: i64, arg: &str) {
    let model = match gpu_model_resolve(arg) {
        Ok(m) => m,
        Err(e) => {
            gpu_tg_reply(st, chat_id, &format!(
                "Ganti model gagal: {}. Kirim /models untuk daftar bernomor.", e));
            return;
        }
    };
    let (endpoint, lama, busy, chat_busy) = {
        let g = st.gpu.lock().unwrap();
        (g.mode == "endpoint",
         if g.mode == "endpoint" { g.endpoint_model.clone() } else { g.model.clone() },
         g.busy, g.chat_busy)
    };
    if chat_busy {
        gpu_tg_reply(st, chat_id,
            "Model sedang menjawab pertanyaan lain, tunggu selesai dulu baru ganti model.");
        return;
    }
    if endpoint {
        {
            let mut g = st.gpu.lock().unwrap();
            g.endpoint_model = model.clone();
            g.tg_history.clear();
            g.status = "endpoint tersimpan, belum dites".into();
        }
        gpu_save(st);
        gpu_log(st, &format!(
            "Telegram owner ganti model endpoint {} -> {}", lama, model));
        security_alert_internal(st, "GPU/config",
            "Model GPU diganti dari Telegram",
            &format!("Endpoint {} -> {}.", lama, model));
        gpu_tg_reply(st, chat_id, &format!(
            "Model endpoint diganti: {} (sebelumnya {}). Mode Endpoint AI tidak perlu install; pastikan penyedia memang menyediakan model itu, lalu chat biasa saja. /gpu untuk status.",
            model, lama));
        return;
    }
    if busy {
        gpu_tg_reply(st, chat_id, &format!(
            "Install model sedang jalan ({}), tunggu selesai. /gpu untuk status.",
            st.gpu.lock().unwrap().status));
        return;
    }
    {
        let mut g = st.gpu.lock().unwrap();
        g.model = model.clone();
        g.tg_history.clear();
    }
    gpu_save(st);
    gpu_log(st, &format!(
        "Telegram owner ganti model {} -> {}, install async mulai", lama, model));
    security_alert_internal(st, "GPU/config",
        "Model GPU diganti dari Telegram",
        &format!("SSH {} -> {}, install async mulai.", lama, model));
    tg_send_typing(st, chat_id);
    let ack_mid = gpu_tg_send_ack_text(st, chat_id, &format!(
        "Mengganti model ke {}… install di GPU sewaan jalan (bisa belasan menit untuk model baru, cepat bila sudah pernah diunduh).",
        model));
    if let Err(e) = gpu_install_async(st) {
        // Install tidak jadi mulai: kembalikan model lama.
        st.gpu.lock().unwrap().model = lama.clone();
        gpu_save(st);
        gpu_log(st, &format!("Telegram ganti model {} gagal mulai: {}", model, e));
        gpu_tg_finish_ack(st, chat_id, ack_mid, &format!(
            "Ganti model ke {} gagal mulai: {}. Model tetap {}.",
            model, e, lama));
        return;
    }
    let st2 = st.clone();
    std::thread::spawn(move || {
        let mulai = Instant::now();
        let mut typing_terakhir = Instant::now() - Duration::from_secs(10);
        let mut edit_terakhir = Instant::now();
        loop {
            let (busy, status, aktif) = {
                let g = st2.gpu.lock().unwrap();
                (g.busy, g.status.clone(), g.model.clone())
            };
            if !busy {
                let detik = mulai.elapsed().as_secs();
                if aktif == model && status.contains("siap") {
                    gpu_log(&st2, &format!(
                        "Telegram ganti model {} selesai dalam {} detik",
                        model, detik));
                    gpu_tg_finish_ack(&st2, chat_id, ack_mid, &format!(
                        "Model aktif sekarang: {} (install selesai {} detik, sudah dimuat ke VRAM). Chat biasa saja tanpa slash. /models untuk ganti lagi.",
                        model, detik));
                } else {
                    // Gagal: kembali ke model lama yang terbukti jalan.
                    if aktif == model {
                        st2.gpu.lock().unwrap().model = lama.clone();
                        gpu_save(&st2);
                    }
                    gpu_log(&st2, &format!(
                        "Telegram ganti model {} gagal ({}), kembali ke {}",
                        model, status, lama));
                    gpu_tg_finish_ack(&st2, chat_id, ack_mid, &format!(
                        "Install model {} gagal: {}. Model dikembalikan ke {}. Cek Log GPU Sewaan di panel, lalu coba /model lagi.",
                        model, status, lama));
                }
                return;
            }
            if mulai.elapsed() > Duration::from_secs(3700) {
                gpu_tg_finish_ack(&st2, chat_id, ack_mid, &format!(
                    "Install model {} masih jalan sesudah {} detik. Pantau /gpu dan Log GPU Sewaan di panel.",
                    model, mulai.elapsed().as_secs()));
                return;
            }
            if typing_terakhir.elapsed() >= Duration::from_secs(4) {
                tg_send_typing(&st2, chat_id);
                typing_terakhir = Instant::now();
            }
            if let Some(mid) = ack_mid.filter(|m| *m > 0) {
                if edit_terakhir.elapsed() >= Duration::from_secs(10) {
                    let _ = tg_edit_text_to(&st2, chat_id, mid, &format!(
                        "Mengganti model ke {}… ({} detik, {})",
                        model, mulai.elapsed().as_secs(), status));
                    edit_terakhir = Instant::now();
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}
fn gpu_tg_command(text: &str) -> (&'static str, String) {
    // Perintah boleh berbentuk /ai, /ai@namabot, /ai pertanyaan.
    // Chat biasa tanpa slash tetap dijawab model (v1.0.187:
    // /start dan /newchat memulai sesi baru, sesudah itu Kas
    // chat biasa saja tanpa slash).
    let t = text.trim();
    let (kata, sisa) = match t.split_once(char::is_whitespace) {
        Some((k, r)) => (k, r.trim()),
        None => (t, ""),
    };
    let perintah = kata.split('@').next().unwrap_or(kata).to_lowercase();
    match perintah.as_str() {
        "/start" | "/newchat" | "/reset" | "/baru" => ("newchat", String::new()),
        "/help" | "/bantuan" => ("help", String::new()),
        "/gpu" | "/status" => ("status", String::new()),
        "/models" | "/daftar-model" => ("models", sisa.to_string()),
        "/model" => ("model", sisa.to_string()),
        "/plugin" => ("plugin", sisa.to_string()),
        "/ai" => ("chat", sisa.to_string()),
        _ => ("chat", t.to_string()),
    }
}
fn gpu_tg_prompt_sesi(history: &[(String, String)], prompt: &str) -> String {
    if history.is_empty() { return prompt.to_string(); }
    let mut out = String::from(
        "Ini lanjutan sesi chat Telegram yang sama. Konteks sebelumnya:\n");
    for (tanya, jawab) in history.iter().rev().take(10).rev() {
        out.push_str(&format!("Kas: {}\nAsisten: {}\n",
            tanya.chars().take(1000).collect::<String>(),
            jawab.chars().take(2000).collect::<String>()));
    }
    out.push_str(&format!("\nPertanyaan baru Kas: {}", prompt));
    out
}
/// Balas ke chat pribadi owner yang mengirim pesan (bukan
/// chat_id konfigurasi backup yang bisa berupa grup). Retry
/// di tg_send_text_to; hasil akhir dicatat di Log GPU.
fn gpu_tg_reply(st: &Arc<State>, chat_id: i64, text: &str) {
    let mut sisa = text;
    loop {
        let (potong, habis) = if sisa.chars().count() <= 3800 {
            (sisa.to_string(), true)
        } else {
            (sisa.chars().take(3800).collect::<String>(), false)
        };
        match tg_send_text_to(st, chat_id, &potong, false) {
            Ok(mid) => gpu_log(st, &format!(
                "Telegram balasan terkirim ke owner chat {} (message_id {})",
                chat_id, mid)),
            Err(e) => {
                gpu_log(st, &format!(
                    "Telegram AI balasan gagal terkirim ke chat {}: {}",
                    chat_id, e));
                return;
            }
        }
        if habis { break; }
        sisa = &sisa[potong.len()..];
    }
}
/// Kirim ack "sedang menjawab" dan simpan message_id-nya
/// supaya ack yang sama diedit jadi jawaban (v1.0.190:
/// tidak ada sisa pesan ack di chat Kas).
fn gpu_tg_send_ack(st: &Arc<State>, chat_id: i64) -> Option<i64> {
    gpu_tg_send_ack_text(st, chat_id,
        "Model GPU sedang menjawab, tunggu sebentar…")
}
fn gpu_tg_send_ack_text(st: &Arc<State>, chat_id: i64, text: &str)
    -> Option<i64> {
    match tg_send_text_to(st, chat_id, text, false) {
        Ok(mid) if mid > 0 => Some(mid),
        Ok(_) => None,
        Err(e) => {
            gpu_log(st, &format!(
                "Telegram ack sedang menjawab gagal terkirim ke chat {}: {}",
                chat_id, e));
            None
        }
    }
}
/// Selesaikan ack: edit pesan ack menjadi jawaban/error.
/// Jawaban panjang: ack diedit jadi potongan pertama, sisanya
/// dikirim sebagai pesan lanjutan. Edit gagal: ack dihapus
/// (best-effort) lalu jawaban dikirim sebagai pesan baru,
/// jadi ack tidak pernah tertinggal sebagai sisa.
fn gpu_tg_finish_ack(st: &Arc<State>, chat_id: i64,
                     ack_mid: Option<i64>, text: &str) {
    let Some(mid) = ack_mid.filter(|m| *m > 0) else {
        gpu_tg_reply(st, chat_id, text);
        return;
    };
    let (potong, sisa) = if text.chars().count() <= 3800 {
        (text.to_string(), String::new())
    } else {
        let potong: String = text.chars().take(3800).collect();
        let sisa = text[potong.len()..].to_string();
        (potong, sisa)
    };
    match tg_edit_text_to(st, chat_id, mid, &potong) {
        Ok(_) => {
            gpu_log(st, &format!(
                "Telegram ack diedit jadi jawaban ke owner chat {} (message_id {})",
                chat_id, mid));
            if !sisa.is_empty() { gpu_tg_reply(st, chat_id, &sisa); }
        }
        Err(e) => {
            gpu_log(st, &format!(
                "Telegram edit ack message_id {} gagal, ack dihapus lalu jawaban dikirim baru: {}",
                mid, e));
            match tg_delete_message(st, chat_id, mid) {
                Ok(_) => gpu_log(st, &format!(
                    "Telegram ack message_id {} terhapus", mid)),
                Err(de) => gpu_log(st, &format!(
                    "Telegram hapus ack message_id {} gagal: {}", mid, de)),
            }
            gpu_tg_reply(st, chat_id, text);
        }
    }
}
/// Indikator "typing…" Telegram (sendChatAction), best-effort
/// tanpa retry supaya tidak menambah latensi jawaban.
fn tg_send_typing(st: &Arc<State>, chat_id: i64) {
    let tg = st.telegram.lock().unwrap().clone();
    if tg.token.trim().is_empty() || chat_id == 0 || !which("curl") { return; }
    let url = format!("https://api.telegram.org/bot{}/sendChatAction",
        tg.token.trim());
    let _ = Command::new("nice")
        .args(["-n", "5", "curl", "-s", "--max-time", "10",
               "--connect-timeout", "5", &url,
               "--data-urlencode", &format!("chat_id={}", chat_id),
               "--data-urlencode", "action=typing"])
        .output();
}
/// Tunggu job sambil menjaga indikator typing hidup (Telegram
/// mematikannya sesudah ~5 detik) dan mengedit ack berisi
/// detik berjalan tiap 5 detik, jadi Kas melihat progres
/// tanpa pesan sisa baru.
fn gpu_tg_wait_typing(st: &Arc<State>, chat_id: i64,
                      ack_mid: Option<i64>, job: u64)
    -> Result<String, String> {
    let mulai = Instant::now();
    let mut typing_terakhir = Instant::now() - Duration::from_secs(10);
    let mut edit_terakhir = Instant::now();
    loop {
        {
            let g = st.gpu.lock().unwrap();
            if g.chat_job == job && !g.chat_busy {
                return if g.chat_state == "done" {
                    Ok(g.chat_answer.clone())
                } else {
                    Err(if g.chat_error.is_empty() {
                        "model tidak menjawab".into()
                    } else { g.chat_error.clone() })
                };
            }
        }
        if mulai.elapsed() > Duration::from_secs(360) {
            return Err(
                "model belum menjawab sesudah 360 detik, cek Log GPU Sewaan di panel"
                .into());
        }
        if typing_terakhir.elapsed() >= Duration::from_secs(4) {
            tg_send_typing(st, chat_id);
            typing_terakhir = Instant::now();
        }
        if let Some(mid) = ack_mid.filter(|m| *m > 0) {
            if edit_terakhir.elapsed() >= Duration::from_secs(5) {
                let _ = tg_edit_text_to(st, chat_id, mid, &format!(
                    "Model GPU sedang menjawab… ({} detik)",
                    mulai.elapsed().as_secs()));
                edit_terakhir = Instant::now();
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
fn gpu_telegram_poller(st: Arc<State>) {
    let mut log_gagal_at = 0u64;
    let mut sebab_terakhir = String::new();
    let mut log_abaikan_at = 0u64;
    loop {
        let aktif = st.gpu.lock().unwrap().telegram_ai;
        let tg = st.telegram.lock().unwrap().clone();
        if !aktif || tg.token.is_empty() {
            // Log sebab chat Telegram tidak dijawab (sekali per
            // perubahan keadaan, tidak spam).
            let sebab = if !aktif {
                "centang Chat Telegram di menu GPU Sewaan belum aktif"
            } else if tg.token.is_empty() {
                "token bot Telegram belum diisi di menu Backup Telegram"
            } else {
                "token bot Telegram belum diisi di menu Backup Telegram"
            };
            if sebab != sebab_terakhir {
                sebab_terakhir = sebab.to_string();
                gpu_log(&st, &format!("Telegram AI tidak menjawab: {}", sebab));
            }
            std::thread::sleep(Duration::from_secs(10));
            continue;
        }
        sebab_terakhir.clear();
        let offset = st.gpu.lock().unwrap().tg_offset;
        // Long-poll 25 detik: Telegram menahan respons sampai
        // ada pesan, jadi latensi baca mendekati nol tanpa
        // polling rapat yang membakar CPU sandbox.
        let args = vec!["-d".into(), format!("offset={}", offset),
                        "-d".into(), "limit=20".into(),
                        "-d".into(), "timeout=25".into(),
                        "--data-urlencode".into(),
                        "allowed_updates=[\"message\"]".into()];
        let updates = match tg_api(&tg, "getUpdates", &args) {
            Ok(u) => u,
            Err(e) => {
                if now() >= log_gagal_at {
                    log_gagal_at = now() + 600;
                    gpu_log(&st, &format!("Telegram AI getUpdates gagal: {}", e));
                }
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        let mut potongan: Vec<(i64, String)> = Vec::new();
        let mut sisa = updates.as_str();
        while let Some(pos) = sisa.find("\"update_id\":") {
            let sesudah = &sisa[pos + 12..];
            let id: i64 = sesudah.trim_start()
                .chars().take_while(|c| c.is_ascii_digit() || *c == '-')
                .collect::<String>().parse().unwrap_or(0);
            let berikut = sesudah.find("\"update_id\":").map(|p| p + 12);
            let chunk = match berikut {
                Some(end) => &sesudah[..end - 12],
                None => sesudah,
            };
            if id > 0 { potongan.push((id, chunk.to_string())); }
            match berikut {
                Some(end) => sisa = &sesudah[end - 12..],
                None => break,
            }
        }
        if potongan.is_empty() {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        for (id, chunk) in potongan {
            {
                let mut g = st.gpu.lock().unwrap();
                if id + 1 > g.tg_offset { g.tg_offset = id + 1; }
            }
            if let Some(name) = gpu_json_str(&chunk, "file_name") {
                if name.starts_with("backup-") {
                    if let Some(fid) = gpu_json_str(&chunk, "file_id") {
                        let path = st.home.join("gpu-tg-backup-docs.txt");
                        let lama = fs::read_to_string(&path).unwrap_or_default();
                        let mut baris: Vec<String> = lama.lines()
                            .filter(|l| !l.starts_with(&format!("{}\t", name)))
                            .map(|l| l.to_string()).collect();
                        baris.push(format!("{}\t{}", name, fid));
                        if baris.len() > 40 { baris.drain(..baris.len() - 40); }
                        let _ = fs::write(&path, baris.join("\n"));
                    }
                    continue;
                }
            }
            let ambil_id = |penanda: &str| -> i64 {
                chunk.split(penanda).nth(1)
                    .and_then(|r| r.split("\"id\":").nth(1))
                    .map(|r| r.trim_start().chars()
                        .take_while(|c| c.is_ascii_digit() || *c == '-')
                        .collect::<String>())
                    .and_then(|v| v.parse().ok()).unwrap_or(0)
            };
            let chat_id = ambil_id("\"chat\":{");
            let from_id = ambil_id("\"from\":{");
            let chat_type = gpu_json_str(&chunk, "type").unwrap_or_default();
            if !gpu_tg_owner_ok(&tg.chat_id, chat_id, from_id, &chat_type) {
                if now() >= log_abaikan_at {
                    log_abaikan_at = now() + 600;
                    gpu_log(&st, &format!(
                        "Telegram AI pesan diabaikan: bukan owner (chat_id {}, from_id {}, tipe {}, chat id panel {})",
                        chat_id, from_id, chat_type, tg.chat_id));
                }
                continue;
            }
            let text = match gpu_json_str(&chunk, "text") {
                Some(t) if !t.trim().is_empty() => t,
                _ => continue,
            };
            let (cmd, arg) = gpu_tg_command(&text);
            match cmd {
                "newchat" | "help" => {
                    st.gpu.lock().unwrap().tg_history.clear();
                    let (username, _) = tg_bot_identity(&st);
                    let bot = if username.is_empty() { "bot ini".to_string() }
                        else { format!("@{}", username) };
                    gpu_log(&st, "Telegram owner memulai sesi chat baru (/newchat)");
                    gpu_tg_reply(&st, chat_id, &format!(
                        "Sesi baru dimulai di {}. Sekarang chat biasa saja tanpa slash, langsung kutanya ke model GPU. Perintah lain: /ai <pertanyaan>, /gpu status, /models daftar model, /model <nomor/nama> ganti model, /newchat untuk reset sesi.",
                        bot));
                }
                "status" => {
                    let g = st.gpu.lock().unwrap().clone();
                    gpu_tg_reply(&st, chat_id, &format!(
                        "GPU Sewaan: {}\nMode: {}\nHost: {}:{}\nLogin SSH: {}\nModel: {}\nInstall jalan: {}\nChat jalan: {}",
                        g.status,
                        if g.mode == "endpoint" { "Endpoint AI" } else { "SSH" },
                        if g.mode == "endpoint" { &g.endpoint_url }
                            else if g.host.is_empty() {"-"} else {&g.host}, g.port,
                        if g.mode == "endpoint" { "API key" }
                            else if g.auth == "key" { "kunci .pem" } else { "password" },
                        if g.mode == "endpoint" { &g.endpoint_model } else { &g.model },
                        if g.busy {"ya"} else {"tidak"},
                        if g.chat_busy {"ya"} else {"tidak"}));
                }
                "plugin" => {
                    // Plugin lewat Telegram: hanya owner (sudah
                    // lolos gpu_tg_owner_ok di atas).
                    if arg.is_empty() {
                        gpu_tg_reply(&st, chat_id, &format!("Plugin terpasang:\n{}\nJalankan: /plugin <id> [aksi]", plugin_list_json(&st)));
                    } else {
                        let mut it = arg.split_whitespace();
                        let pid = it.next().unwrap_or("");
                        let act = it.next().unwrap_or("run");
                        match plugin_run(&st, pid, act, "") {
                            Ok(out) => gpu_tg_reply(&st, chat_id, &out),
                            Err(e) => gpu_tg_reply(&st, chat_id, &format!("Plugin gagal: {}", e)),
                        }
                    }
                }
                "models" => {
                    let g = st.gpu.lock().unwrap().clone();
                    let aktif = if g.mode == "endpoint" {
                        g.endpoint_model.clone()
                    } else { g.model.clone() };
                    gpu_tg_reply(&st, chat_id, &gpu_models_text(&aktif, &arg));
                }
                "model" => {
                    if arg.is_empty() {
                        let g = st.gpu.lock().unwrap().clone();
                        gpu_tg_reply(&st, chat_id, &format!(
                            "Model aktif: {}\nStatus: {}\nGanti langsung di sini: /models lalu /model <nomor>, atau /model <nama>.",
                            if g.mode == "endpoint" { &g.endpoint_model } else { &g.model },
                            g.status));
                    } else {
                        gpu_tg_switch_model(&st, chat_id, &arg);
                    }
                }
                _ => {
                    if arg.is_empty() {
                        gpu_tg_reply(&st, chat_id, "Tulis pertanyaanmu langsung tanpa slash, atau /ai <pertanyaan>. /newchat reset sesi, /gpu status, /models daftar model, /model <nomor/nama> ganti model.");
                        continue;
                    }
                    gpu_log(&st, "Telegram owner bertanya ke model GPU...");
                    tg_send_typing(&st, chat_id);
                    let prompt = {
                        let g = st.gpu.lock().unwrap();
                        gpu_tg_prompt_sesi(&g.tg_history, &arg)
                    };
                    match gpu_chat_start(&st, &prompt) {
                        Ok(job) => {
                            let ack_mid = gpu_tg_send_ack(&st, chat_id);
                            let st2 = st.clone();
                            let arg2 = arg.clone();
                            std::thread::spawn(move || {
                                match gpu_tg_wait_typing(&st2, chat_id, ack_mid, job) {
                                    Ok(jawaban) => {
                                        {
                                            let mut g = st2.gpu.lock().unwrap();
                                            g.tg_history.push((arg2, jawaban.clone()));
                                            if g.tg_history.len() > 10 {
                                                let n = g.tg_history.len() - 10;
                                                g.tg_history.drain(..n);
                                            }
                                        }
                                        gpu_tg_finish_ack(&st2, chat_id, ack_mid, &jawaban);
                                    }
                                    Err(e) => {
                                        gpu_log(&st2, &format!(
                                            "Telegram AI chat gagal: {}", e));
                                        gpu_tg_finish_ack(&st2, chat_id, ack_mid, &format!(
                                            "Model GPU belum bisa menjawab: {}", e));
                                    }
                                }
                            });
                        }
                        Err(e) => {
                            gpu_log(&st, &format!("Telegram AI chat gagal mulai: {}", e));
                            gpu_tg_reply(&st, chat_id, &format!(
                                "Model GPU belum bisa menjawab: {}", e));
                        }
                    }
                }
            }
        }
        gpu_save(&st);
        std::thread::sleep(Duration::from_millis(100));
    }
}
fn gpu_json(st: &Arc<State>) -> String {
    let g = st.gpu.lock().unwrap().clone();
    let tg = st.telegram.lock().unwrap().clone();
    format!("{{\"ok\":true,\"host\":\"{}\",\"port\":{},\"user\":\"{}\",\"has_password\":{},\"auth\":\"{}\",\"has_private_key\":{},\"model\":\"{}\",\"mode\":\"{}\",\"endpoint_url\":\"{}\",\"has_endpoint_key\":{},\"endpoint_model\":\"{}\",\"telegram_ai\":{},\"telegram_ready\":{},\"status\":\"{}\",\"busy\":{},\"chat_busy\":{},\"chat_job\":{},\"chat_state\":\"{}\",\"chat_answer\":\"{}\",\"chat_error\":\"{}\",\"chat_elapsed_secs\":{},{},\"log\":\"{}\"}}",
        jesc(&g.host), g.port, jesc(&g.user), !g.password.is_empty(),
        if g.auth == "key" { "key" } else { "password" }, !g.private_key.is_empty(),
        jesc(&g.model),
        if g.mode == "endpoint" { "endpoint" } else { "ssh" },
        jesc(&g.endpoint_url), !g.endpoint_key.is_empty(),
        jesc(&g.endpoint_model), g.telegram_ai,
        !tg.token.is_empty(),
        jesc(&g.status), g.busy, g.chat_busy, g.chat_job,
        jesc(&g.chat_state), jesc(&g.chat_answer), jesc(&g.chat_error),
        if g.chat_busy { now().saturating_sub(g.chat_started) } else { g.chat_took },
        tg_bot_json_fields(st),
        jesc(&g.log.join("\n")))
}

// ---------- Backup rahasia terikat password admin (v1.0.165) ----------
// Arsip backup memuat secrets.enc: bakso.conf + telegram.conf yang
// nilai rahasianya dienkripsi ulang dengan KEK turunan password
// admin. Kunci perangkat dan password.hash TIDAK ikut arsip, jadi
// arsip yang didapat orang tidak bisa didekripsi/direstore di VPS
// lain tanpa password admin. Restore meminta password itu; salah
// password = seluruh restore ditolak sebelum apa pun diekstrak.
fn backup_kek(material_hex: &str, backup_salt_hex: &str) -> [u8; 32] {
    // material = hash password admin (Argon2id/legacy). Iterasi
    // tambahan memisahkan KEK backup dari hash login.
    let mut h = sha256(format!("hozin-panel-backup-v1:{}:{}", backup_salt_hex, material_hex).as_bytes());
    for _ in 1..100_000 { h = sha256(&h); }
    h
}
/// (alg, salt, iter/m, t, p, material hash hex) dari pass_hash.
fn pass_material(stored: &str) -> Option<(String, String, u32, u32, u32, String)> {
    if let Some(rest) = stored.strip_prefix("argon2id:") {
        let parts: Vec<&str> = rest.split(':').collect();
        if parts.len() != 3 { return None; }
        let (mut m, mut t, mut p) = (ARGON_M_KIB, ARGON_T, ARGON_P);
        for kv in parts[0].split(',') {
            if let Some((k, v)) = kv.split_once('=') {
                match k { "m" => m = v.parse().ok()?, "t" => t = v.parse().ok()?,
                          "p" => p = v.parse().ok()?, _ => {} }
            }
        }
        return Some(("argon2id".into(), parts[1].into(), m, t, p, parts[2].into()));
    }
    let parts: Vec<&str> = stored.split(':').collect();
    match parts.len() {
        3 => Some(("legacy".into(), parts[0].into(), parts[1].parse().ok()?, 0, 0, parts[2].into())),
        2 => Some(("legacy".into(), parts[0].into(), 1, 0, 0, parts[1].into())),
        _ => None,
    }
}
fn secrets_export_text(st: &Arc<State>) -> Result<String, String> {
    let stored = st.pass_hash.lock().unwrap().clone();
    let (alg, salt, m, t, p, material) = pass_material(&stored)
        .ok_or("hash password admin tidak dikenal; backup rahasia dibatalkan")?;
    let mut bsalt = [0u8; 16];
    fill_random(&mut bsalt)?;
    let kek = backup_kek(&material, &hex(&bsalt));
    let b = st.bakso.lock().unwrap().clone();
    let tg = st.telegram.lock().unwrap().clone();
    let bakso_txt = bakso_conf_text(&b, &|field, plain| secret_encrypt_with(&kek, field, plain))?;
    let tg_txt = tg_conf_text(&tg, &|field, plain| secret_encrypt_with(&kek, field, plain))?;
    let gpu = st.gpu.lock().unwrap().clone();
    let gpu_txt = gpu_conf_text(&gpu, &|field, plain| secret_encrypt_with(&kek, field, plain))?;
    Ok(format!("hozin-panel-secrets-v1\nalg={}\nadmin_salt={}\nadmin_m={}\nadmin_t={}\nadmin_p={}\nbackup_salt={}\n===bakso.conf===\n{}===telegram.conf===\n{}===gpu.conf===\n{}",
        alg, salt, m, t, p, hex(&bsalt), bakso_txt, tg_txt, gpu_txt))
}
/// Buka secrets.enc dengan password admin -> (bakso.conf, telegram.conf)
/// plaintext HANYA di memori. Salah password gagal di tag AEAD.
fn secrets_import_text(text: &str, password: &str) -> Result<(String, String, String), String> {
    let mut meta: HashMap<String, String> = HashMap::new();
    let mut section = "";
    let mut bakso_txt = String::new();
    let mut tg_txt = String::new();
    let mut gpu_txt = String::new();
    for line in text.lines() {
        match line {
            "===bakso.conf===" => { section = "bakso"; continue; }
            "===telegram.conf===" => { section = "telegram"; continue; }
            "===gpu.conf===" => { section = "gpu"; continue; }
            _ => {}
        }
        match section {
            "bakso" => { bakso_txt.push_str(line); bakso_txt.push('\n'); }
            "telegram" => { tg_txt.push_str(line); tg_txt.push('\n'); }
            "gpu" => { gpu_txt.push_str(line); gpu_txt.push('\n'); }
            _ => {
                if let Some((k, v)) = line.split_once('=') { meta.insert(k.into(), v.into()); }
            }
        }
    }
    if !text.starts_with("hozin-panel-secrets-v1") || bakso_txt.is_empty() {
        return Err("secrets.enc tidak dikenal".into());
    }
    if password.is_empty() {
        return Err("Backup ini terenkripsi password admin. Isi password admin panel asal untuk restore.".into());
    }
    let alg = meta.get("alg").cloned().unwrap_or_default();
    let salt = meta.get("admin_salt").cloned().unwrap_or_default();
    let m: u32 = meta.get("admin_m").and_then(|v| v.parse().ok()).unwrap_or(0);
    let material = if alg == "argon2id" {
        let t: u32 = meta.get("admin_t").and_then(|v| v.parse().ok()).unwrap_or(0);
        let p: u32 = meta.get("admin_p").and_then(|v| v.parse().ok()).unwrap_or(0);
        if !(8..=262144).contains(&m) || !(1..=10).contains(&t) || !(1..=8).contains(&p) {
            return Err("parameter Argon2id backup tidak wajar".into());
        }
        let salt_b = unhex(&salt).ok_or("salt backup rusak")?;
        hex(&argon2id_hash(password, &salt_b, m, t, p)?)
    } else if alg == "legacy" {
        if m == 0 || m > 1_000_000 { return Err("parameter hash backup tidak wajar".into()); }
        hash_pass(&salt, password, m)
    } else {
        return Err("algoritme backup tidak dikenal".into());
    };
    let bsalt = meta.get("backup_salt").cloned().unwrap_or_default();
    let kek = backup_kek(&material, &bsalt);
    let buka_conf = |txt: &str, fields: &[&str]| -> Result<String, String> {
        let mut out = String::new();
        for line in txt.lines() {
            if let Some((k, v)) = line.split_once('=') {
                if k == "dest" {
                    let f: Vec<&str> = v.split('\t').collect();
                    if f.len() == 5 {
                        let (plain, _) = secret_decrypt_with(&kek, &format!("dest:{}", f[0]), f[3])
                            .map_err(|_| "password admin salah atau backup diubah".to_string())?;
                        out.push_str(&format!("dest={}\t{}\t{}\t{}\t{}\n", f[0], f[1], f[2], plain, f[4]));
                        continue;
                    }
                }
                if fields.contains(&k) && v.starts_with("enc:") {
                    let (plain, _) = secret_decrypt_with(&kek, k, v)
                        .map_err(|_| "password admin salah atau backup diubah".to_string())?;
                    out.push_str(&format!("{}={}\n", k, plain));
                    continue;
                }
            }
            out.push_str(line); out.push('\n');
        }
        Ok(out)
    };
    // Field bakso memakai nama field yang sama; token telegram
    // field-nya telegram_token walau kunci conf-nya "token".
    let bakso_plain = buka_conf(&bakso_txt, &["key", "tiktok_key", "rain_key", "saweria_token"])?;
    let mut tg_plain = String::new();
    for line in tg_txt.lines() {
        if let Some(v) = line.strip_prefix("token=") {
            if v.starts_with("enc:") {
                let (plain, _) = secret_decrypt_with(&kek, "telegram_token", v)
                    .map_err(|_| "password admin salah atau backup diubah".to_string())?;
                tg_plain.push_str(&format!("token={}\n", plain));
                continue;
            }
        }
        tg_plain.push_str(line); tg_plain.push('\n');
    }
    let gpu_plain = if gpu_txt.is_empty() { String::new() } else {
        let mut out = String::new();
        for line in gpu_txt.lines() {
            // password dan private_key (base64 PEM) sama-sama
            // terenkripsi KEK; hasil dekripsi tetap satu baris.
            let rahasia = line.strip_prefix("password=")
                .map(|v| ("password", "gpu_ssh_password", v))
                .or_else(|| line.strip_prefix("private_key=")
                    .map(|v| ("private_key", "gpu_ssh_private_key", v)))
                .or_else(|| line.strip_prefix("endpoint_key=")
                    .map(|v| ("endpoint_key", "gpu_endpoint_key", v)));
            if let Some((nama, field, v)) = rahasia {
                if v.starts_with("enc:") {
                    let (plain, _) = secret_decrypt_with(&kek, field, v)
                        .map_err(|_| "password admin salah atau backup diubah".to_string())?;
                    out.push_str(&format!("{}={}\n", nama, plain));
                    continue;
                }
            }
            out.push_str(line); out.push('\n');
        }
        out
    };
    Ok((bakso_plain, tg_plain, gpu_plain))
}

fn do_backup(st: &Arc<State>) -> Result<String, String> {
    let tg = st.telegram.lock().unwrap().clone();
    if tg.token.is_empty() || tg.chat_id.is_empty() { return Err("Bot token / chat id belum diisi".into()); }
    let stamp = now();
    let archive = st.home.join(format!("backup-{}.tar.gz", stamp));
    // Dump database WordPress ikut (tanpa ini restore tidak utuh).
    // wp-config.php tetap dikecualikan (berisi password DB).
    let stage = st.home.join(format!("backup-stage-{}", stamp));
    let _ = fs::remove_dir_all(&stage);
    let _ = fs::create_dir_all(stage.join("db"));
    // Rahasia ikut backup HANYA sebagai secrets.enc terikat
    // password admin; panel-secret.key/password.hash tidak ikut.
    match secrets_export_text(st) {
        Ok(txt) => { let _ = fs::write(stage.join("secrets.enc"), txt); }
        Err(e) => return Err(format!("backup rahasia gagal dibuat: {}", e)),
    }
    {
        let wp = st.wp.lock().unwrap().clone();
        let dump_bin = ["mariadb-dump", "mysqldump"].into_iter().find(|b| which(b));
        if !wp.db.is_empty() && !wp.user.is_empty() {
            if let Some(bin) = dump_bin {
                let out = Command::new("nice")
                    .args(["-n", "19", bin])
                    .env("MYSQL_PWD", &wp.pass)
                    .args(["-h", &wp.db_host, "-P", &wp.db_port.to_string(), "-u", &wp.user,
                           "--single-transaction", "--routines", &wp.db])
                    .output();
                match out {
                    Ok(o) if o.status.success() && o.stdout.len() > 100 => {
                        let _ = fs::write(stage.join("db").join("wordpress.sql"), &o.stdout);
                    }
                    Ok(o) => elog(st, &format!("PERINGATAN dump database backup gagal: {}",
                        String::from_utf8_lossy(&o.stderr).trim())),
                    Err(e) => elog(st, &format!("PERINGATAN dump database backup gagal: {}", e)),
                }
            }
        }
    }
    // arsip: folder situs + config situs/app + dump DB (tanpa password &
    // token); cache/log/node_modules/.git tidak ikut supaya tidak bengkak.
    let mut tar = Command::new("nice");
    tar.args(["-n", "19", "tar"]);
    tar.arg("-czf").arg(&archive)
        .arg("--exclude=wp-config.php")
        .arg("--exclude=panel-secret.key")
        .arg("--exclude=panel-secret.key.old")
        .arg("--exclude=password.hash")
        .arg("--exclude=*/wp-content/cache/*")
        .arg("--exclude=*.log")
        .arg("--exclude=*/node_modules/*")
        .arg("--exclude=*/.git/*")
        .arg("-C").arg(&st.home);
    for item in ["sites", "sites.tsv", "apps.tsv"] {
        if st.home.join(item).exists() { tar.arg(item); }
    }
    tar.arg("-C").arg(&stage).arg("db").arg("secrets.enc");
    let out = tar.output().map_err(|e| format!("tar gagal: {}", e))?;
    let _ = fs::remove_dir_all(&stage);
    if !out.status.success() { return Err(format!("tar gagal: {}", String::from_utf8_lossy(&out.stderr))); }
    let size = fs::metadata(&archive).map(|m| m.len()).unwrap_or(0);
    // Telegram bot menolak dokumen >50 MB: pecah per 45 MB.
    const PART: u64 = 45 * 1024 * 1024;
    let mut parts: Vec<PathBuf> = Vec::new();
    if size > PART {
        let data = fs::read(&archive).map_err(|e| e.to_string())?;
        for (i, chunk) in data.chunks(PART as usize).enumerate() {
            let pf = st.home.join(format!("backup-{}.tar.gz.part{:03}", stamp, i + 1));
            fs::write(&pf, chunk).map_err(|e| e.to_string())?;
            parts.push(pf);
        }
    } else {
        parts.push(archive.clone());
    }
    let host = fs::read_to_string("/etc/hostname").unwrap_or_default().trim().to_string();
    let n = parts.len();
    let mut result: Result<(), String> = Ok(());
    for (i, pf) in parts.iter().enumerate() {
        let caption = if n > 1 {
            format!("Backup panel {} bagian {}/{} (total {} KB). Restore: teruskan semua bagian ke bot ini, lalu panel > Backup Telegram > Restore dari Telegram.", host, i + 1, n, size / 1024)
        } else {
            format!("Backup panel {} ({} KB). Restore: teruskan berkas ini ke bot ini, lalu panel > Backup Telegram > Restore dari Telegram.", host, size / 1024)
        };
        // v1.0.152: backup 51MB tanpa batas merebut uplink live
        // (buffering). Batasi unggahan 200KB/dtk (~1,6Mbps sisa
        // untuk live); 45MB bagian selesai ~4 menit.
        let args = vec![
            "--limit-rate".into(), "200K".into(),
            "-F".into(), format!("chat_id={}", tg.chat_id),
            "-F".into(), format!("caption={}", caption),
            "-F".into(), format!("document=@{}", pf.display()),
        ];
        if let Err(e) = tg_api(&tg, "sendDocument", &args) { result = Err(e); break; }
    }
    for pf in &parts { let _ = fs::remove_file(pf); }
    let _ = fs::remove_file(&archive);
    match result {
        Ok(()) => {
            { let mut t = st.telegram.lock().unwrap(); t.last_backup = stamp; t.last_result = "berhasil".into(); }
            tg_save(st);
            elog(st, &format!("backup Telegram berhasil ({} KB, {} bagian)", size / 1024, n));
            security_alert_internal(st, "backup", "Backup Telegram selesai",
                &format!("Ukuran {} KB, {} bagian.", size / 1024, n));
            Ok(format!("Backup terkirim ke Telegram ({} KB{})", size / 1024,
                if n > 1 { format!(", {} bagian", n) } else { String::new() }))
        }
        Err(e) => {
            { let mut t = st.telegram.lock().unwrap(); t.last_result = format!("gagal: {}", e); }
            tg_save(st);
            elog(st, &format!("PERINGATAN backup Telegram gagal: {}", e));
            security_alert_internal(st, "backup", "Backup Telegram gagal",
                &e.chars().take(240).collect::<String>());
            Err(e)
        }
    }
}
/// Restore dari arsip backup (utuh atau pecahan .partNNN yang sudah
/// terkumpul di restore-inbox). Kondisi sekarang dicadangkan dulu ke
/// restore-snapshot-<waktu>.tar.gz; isi arsip divalidasi hanya
/// sites/, sites.tsv, apps.tsv, db/ sebelum diekstrak.
fn do_restore(st: &Arc<State>, archive: &Path, password: &str) -> Result<String, String> {
    let list = Command::new("tar").arg("-tzf").arg(archive).output()
        .map_err(|e| format!("tar gagal: {}", e))?;
    if !list.status.success() {
        return Err(format!("Arsip backup tidak terbaca: {}", String::from_utf8_lossy(&list.stderr).trim()));
    }
    for line in String::from_utf8_lossy(&list.stdout).lines() {
        let l = line.trim_start_matches("./");
        let ok = l == "sites" || l.starts_with("sites/") || l == "sites.tsv"
            || l == "apps.tsv" || l == "db" || l.starts_with("db/")
            || l == "secrets.enc";
        if !ok || l.contains("..") {
            return Err(format!("Arsip ditolak, berisi jalur tidak dikenal: {}", line));
        }
    }
    // Backup terenkripsi: password admin diverifikasi DULU dari
    // secrets.enc di arsip; salah password = tidak ada yang
    // diekstrak/ditimpa.
    let mut secrets_plain: Option<(String, String, String)> = None;
    if String::from_utf8_lossy(&list.stdout).lines()
        .any(|l| l.trim_start_matches("./") == "secrets.enc") {
        let out = Command::new("tar").arg("-xzOf").arg(archive).arg("secrets.enc").output()
            .map_err(|e| format!("tar gagal: {}", e))?;
        if !out.status.success() {
            return Err("secrets.enc di backup tidak terbaca".into());
        }
        secrets_plain = Some(secrets_import_text(
            &String::from_utf8_lossy(&out.stdout), password)?);
    }
    // Cadangkan kondisi sekarang sebelum ditimpa.
    let snap = st.home.join(format!("restore-snapshot-{}.tar.gz", now()));
    let mut tar = Command::new("tar");
    tar.arg("-czf").arg(&snap).arg("-C").arg(&st.home);
    for item in ["sites", "sites.tsv", "apps.tsv"] {
        if st.home.join(item).exists() { tar.arg(item); }
    }
    let _ = tar.output();
    let out = Command::new("tar").arg("-xzf").arg(archive).arg("-C").arg(&st.home).output()
        .map_err(|e| format!("tar gagal: {}", e))?;
    if !out.status.success() {
        return Err(format!("Ekstrak restore gagal: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    // Impor dump database bila ada.
    let sql = st.home.join("db").join("wordpress.sql");
    let mut db_note = String::new();
    if sql.exists() {
        let wp = st.wp.lock().unwrap().clone();
        let bin = ["mariadb", "mysql"].into_iter().find(|b| which(b));
        if let (Some(bin), false) = (bin, wp.db.is_empty() || wp.user.is_empty()) {
            let f = fs::File::open(&sql).map_err(|e| e.to_string())?;
            let r = Command::new(bin).env("MYSQL_PWD", &wp.pass)
                .args(["-h", &wp.db_host, "-P", &wp.db_port.to_string(), "-u", &wp.user, &wp.db])
                .stdin(Stdio::from(f)).output();
            match r {
                Ok(o) if o.status.success() => db_note = " + database WordPress".into(),
                Ok(o) => db_note = format!(" (impor database gagal: {})",
                    String::from_utf8_lossy(&o.stderr).trim()),
                Err(e) => db_note = format!(" (impor database gagal: {})", e),
            }
        }
        let _ = fs::remove_dir_all(st.home.join("db"));
    }
    // Muat ulang daftar situs/aplikasi + hentikan PHP lama supaya situs
    // hasil restore langsung dilayani dari berkas baru.
    {
        let sites: Vec<Site> = fs::read_to_string(st.home.join("sites.tsv")).unwrap_or_default().lines()
            .filter_map(|l| { let v: Vec<&str> = l.split('\t').collect();
                if v.len() >= 4 { Some(Site { name: v[0].into(), folder: v[1].into(), kind: v[2].into(),
                    port: v[3].parse().unwrap_or(8100), domain: v.get(4).copied().unwrap_or("").into(),
                    primary: v.get(5).copied().unwrap_or("") == "utama" }) } else { None } }).collect();
        *st.sites.lock().unwrap() = sites;
    }
    let php_keys: Vec<String> = st.procs.lock().unwrap().keys()
        .filter(|k| k.starts_with("php:")).cloned().collect();
    for k in php_keys { let _ = stop_proc(st, &k); }
    if let Some((bakso_txt, tg_txt, gpu_txt)) = secrets_plain {
        // Rahasia dibuka di memori, lalu disimpan ulang terenkripsi
        // kunci perangkat VPS ini. Berkas secrets.enc hasil ekstrak
        // dihapus supaya tidak tertinggal di panel-data.
        bakso_load_text(st, &bakso_txt, false);
        bakso_save(st);
        tg_load_text(st, &tg_txt, false);
        tg_save(st);
        if !gpu_txt.is_empty() { gpu_load_text(st, &gpu_txt, false); gpu_save(st); }
        let _ = fs::remove_file(st.home.join("secrets.enc"));
        db_note.push_str(" + stream key/token (terenkripsi ulang kunci perangkat ini)");
    }
    elog(st, &format!("restore backup selesai{}; snapshot sebelum restore: {}", db_note, snap.display()));
    security_alert_internal(st, "restore/password/config",
        "Restore backup selesai",
        &format!("Snapshot sebelum restore: {}", snap.display()));
    Ok(format!("Restore selesai{}. Snapshot kondisi sebelumnya: {}", db_note,
        snap.file_name().unwrap_or_default().to_string_lossy()))
}
fn restore_inbox(st: &Arc<State>) -> PathBuf {
    let d = st.home.join("restore-inbox");
    let _ = fs::create_dir_all(&d);
    d
}
/// Gabungkan pecahan .partNNN di inbox (atau pakai .tar.gz utuh) lalu restore.
fn restore_from_inbox(st: &Arc<State>, password: &str) -> Result<String, String> {
    let inbox = restore_inbox(st);
    let mut names: Vec<String> = fs::read_dir(&inbox).map(|rd| rd.flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    names.sort();
    let whole: Vec<&String> = names.iter().filter(|n| n.ends_with(".tar.gz")).collect();
    let archive = if let Some(w) = whole.last() {
        inbox.join(w)
    } else {
        let parts: Vec<&String> = names.iter().filter(|n| n.contains(".tar.gz.part")).collect();
        if parts.is_empty() { return Err("Belum ada berkas backup di inbox restore".into()); }
        let joined = inbox.join("restore-joined.tar.gz");
        let mut buf: Vec<u8> = Vec::new();
        for p in &parts { buf.extend(fs::read(inbox.join(p)).map_err(|e| e.to_string())?); }
        fs::write(&joined, &buf).map_err(|e| e.to_string())?;
        joined
    };
    let r = do_restore(st, &archive, password);
    if r.is_ok() {
        for n in &names { let _ = fs::remove_file(inbox.join(n)); }
        let _ = fs::remove_file(inbox.join("restore-joined.tar.gz"));
    }
    r
}
/// Restore dari Telegram: ambil dokumen backup terakhir yang diterima
/// bot (pemilik meneruskan berkas dari grup ke bot). Bot API tidak bisa
/// mengambil pesan dari tautan t.me, jadi jalur teruskan-ke-bot ini yang
/// dipakai.
fn restore_from_telegram(st: &Arc<State>, password: &str) -> Result<String, String> {
    let tg = st.telegram.lock().unwrap().clone();
    if tg.token.is_empty() { return Err("Bot token belum diisi".into()); }
    let updates = tg_api(&tg, "getUpdates", &["-d".into(), "limit=100".into()])?;
    // Kumpulkan (file_name, file_id) dokumen backup-*.
    let mut docs: Vec<(String, String)> = Vec::new();
    for chunk in updates.split("\"file_name\":\"").skip(1) {
        let name = chunk.split('"').next().unwrap_or("").to_string();
        if !name.starts_with("backup-") { continue; }
        if let Some(fid) = chunk.split("\"file_id\":\"").nth(1).and_then(|r| r.split('"').next()) {
            docs.push((name, fid.to_string()));
        }
    }
    if let Ok(catatan) = fs::read_to_string(st.home.join("gpu-tg-backup-docs.txt")) {
        for line in catatan.lines() {
            if let Some((name, fid)) = line.split_once('\t') {
                if name.starts_with("backup-") && !docs.iter().any(|(n, _)| n == name) {
                    docs.push((name.to_string(), fid.to_string()));
                }
            }
        }
    }
    if docs.is_empty() {
        return Err("Bot belum menerima berkas backup. Teruskan berkas backup dari grup ke bot ini dulu, lalu tekan lagi.".into());
    }
    // Kelompok stamp terbaru.
    let stamp_of = |n: &str| n.trim_start_matches("backup-").split('.').next().unwrap_or("").to_string();
    let latest = docs.iter().map(|(n, _)| stamp_of(n)).max().unwrap_or_default();
    let inbox = restore_inbox(st);
    let mut got = 0;
    for (name, fid) in docs.iter().filter(|(n, _)| stamp_of(n) == latest) {
        let meta = tg_api(&tg, "getFile", &["-d".into(), format!("file_id={}", fid)])?;
        let fp = meta.split("\"file_path\":\"").nth(1).and_then(|r| r.split('"').next())
            .ok_or("Telegram tidak memberi jalur berkas")?;
        let url = format!("https://api.telegram.org/file/bot{}/{}", tg.token, fp);
        let dest = inbox.join(name);
        let out = Command::new("curl").args(["-fsS", "--max-time", "300", "-o"])
            .arg(&dest).arg(&url).output().map_err(|e| e.to_string())?;
        if !out.status.success() { return Err(format!("Unduh {} dari Telegram gagal", name)); }
        got += 1;
    }
    if got == 0 { return Err("Tidak ada bagian backup terbaru yang bisa diunduh".into()); }
    restore_from_inbox(st, password)
}
fn backup_scheduler(st: Arc<State>) {
    let mut tunda_log_at = 0u64;
    loop {
        std::thread::sleep(Duration::from_secs(60));
        let (due, sangat_telat) = {
            let tg = st.telegram.lock().unwrap();
            let batas = tg.last_backup + tg.interval_hours.max(1) * 3600;
            (tg.enabled && !tg.token.is_empty() && now() >= batas,
             now() >= batas + 6 * 3600)
        };
        if !due { continue; }
        // v1.0.152: backup terjadwal tidak jalan saat Warung Bakso
        // live (tar+gzip+unggah merebut CPU/egress = buffering).
        // Ditunda per menit, tetapi maks 6 jam supaya backup tidak
        // hilang selamanya di live 24 jam; sesudah itu tetap jalan
        // dengan nice +19 + limit-rate 200K. Backup manual tombol
        // panel tidak ditunda (keputusan Kas sendiri).
        let bakso_live = proc_running(&st, &format!("app:{}", BAKSO_APP))
            || proc_running(&st, &format!("app:{}", LIVE_SCENE_APP));
        if bakso_live && !sangat_telat {
            if now() >= tunda_log_at {
                tunda_log_at = now() + 3600;
                elog(&st, "backup Telegram terjadwal ditunda: Warung Bakso sedang live (maks tunda 6 jam, lalu jalan nice +19 + limit-rate)");
            }
            continue;
        }
        let _ = do_backup(&st);
    }
}



// ---------- Update panel ----------
fn ver_tuple(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v').split(|c: char| !c.is_ascii_digit())
        .filter(|x| !x.is_empty()).map(|x| x.parse().unwrap_or(0)).collect()
}
fn ver_newer(latest: &str, current: &str) -> bool {
    let (a, b) = (ver_tuple(latest), ver_tuple(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y { return x > y; }
    }
    false
}
fn json_str_field<'a>(body: &'a str, key: &str) -> Option<String> {
    let pat = format!("\"{}\":", key);
    let rest = body.split(&pat).nth(1)?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new(); let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next() {
                Some('n') => out.push('\n'), Some('r') => out.push('\r'),
                Some('t') => out.push('\t'), Some(x) => out.push(x), None => break,
            },
            c => out.push(c),
        }
    }
    None
}
fn curl_get(url: &str) -> Result<String, String> {
    if !which("curl") { return Err("curl belum terpasang (apt install curl)".into()); }
    let out = Command::new("curl").args(["-fsSL", "--max-time", "12", "--connect-timeout", "5", "-H", "Accept: application/vnd.github+json", "-H", &format!("User-Agent: hozin-panel/{}", VERSION), url])
        .output().map_err(|e| e.to_string())?;
    if !out.status.success() { return Err(format!("gagal menghubungi GitHub: {}", String::from_utf8_lossy(&out.stderr).trim())); }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
/// GET bersyarat ETag: Ok((None, etag)) bila 304 Not Modified.
fn curl_get_etag(url: &str, etag: &str) -> Result<(Option<String>, String), String> {
    if !which("curl") { return Err("curl belum terpasang (apt install curl)".into()); }
    let mut args: Vec<String> = ["-sS", "--max-time", "30", "-D", "-",
        "-H", "Accept: application/vnd.github+json",
        "-H", &format!("User-Agent: hozin-panel/{}", VERSION)]
        .iter().map(|s| s.to_string()).collect();
    if !etag.is_empty() {
        args.push("-H".into());
        args.push(format!("If-None-Match: {}", etag));
    }
    args.push(url.to_string());
    let out = Command::new("curl").args(&args).output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let (head, body) = match text.split_once("\r\n\r\n") {
        Some((h, b)) => (h.to_string(), b.to_string()),
        None => (String::new(), text.clone()),
    };
    let status: u32 = head.lines().next().unwrap_or("")
        .split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let new_etag = head.lines()
        .find(|l| l.to_lowercase().starts_with("etag:"))
        .map(|l| l[5..].trim().to_string())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| etag.to_string());
    if status == 304 {
        return Ok((None, new_etag));
    }
    if status != 200 {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if status == 403 || status == 429 {
            return Err("GitHub membatasi permintaan API sementara (batas 60/jam tanpa token); cek berikutnya ditunda otomatis dan update tetap terdeteksi lewat halaman rilis".into());
        }
        return Err(format!("gagal menghubungi GitHub (HTTP {}): {}", status, msg));
    }
    Ok((Some(body), new_etag))
}
/// Tag rilis terbaru TANPA API GitHub: HEAD halaman
/// github.com/<repo>/releases/latest menjawab redirect 302 ke
/// /releases/tag/vX.Y.Z. Jalur ini tidak memakan kuota API
/// (60/jam/IP tanpa token). Audit v1.0.58: cek API tiap 15 detik
/// = 240/jam; anggapan "304 ETag tidak memakan kuota" hanya benar
/// untuk permintaan BERTOKEN, tanpa token tetap dihitung ->
/// GitHub menjawab HTTP 403 dan cek update terlihat gagal di panel
/// Kas padahal rilisnya ada. Sekarang API hanya dipanggil SEKALI
/// saat tag baru benar-benar terdeteksi (untuk catatan rilis).
fn latest_tag_via_redirect(repo: &str) -> Result<String, String> {
    if !which("curl") { return Err("curl belum terpasang (apt install curl)".into()); }
    let url = format!("https://github.com/{}/releases/latest", repo);
    let out = Command::new("curl").args(["-sS", "-I", "--max-time", "8", "--connect-timeout", "5",
        "-H", &format!("User-Agent: hozin-panel/{}", VERSION), &url])
        .output().map_err(|e| e.to_string())?;
    let head = String::from_utf8_lossy(&out.stdout).into_owned();
    for line in head.lines() {
        if line.to_lowercase().starts_with("location:") {
            if let Some(tag) = line.split("/releases/tag/").nth(1) {
                let tag = tag.trim().trim_end_matches('/').to_string();
                if !tag.is_empty() { return Ok(tag); }
            }
        }
    }
    Err("halaman rilis GitHub tidak memberi tag terbaru (mungkin belum ada rilis)".into())
}
fn check_update(st: &Arc<State>) -> Result<UpdateInfo, String> {
    {
        let cur = st.update.lock().unwrap().clone();
        if cur.state == "running" { return Ok(cur); }
    }
    // Jalur uji/lokal: API URL eksplisit tetap memakai API seperti dulu.
    if std::env::var("PANEL_UPDATE_API_URL").is_ok() {
        return check_update_api(st);
    }
    let repo = std::env::var("PANEL_UPDATE_REPO").unwrap_or_else(|_| UPDATE_REPO.into());
    let tag = latest_tag_via_redirect(&repo)?;
    let latest = tag.trim_start_matches('v').to_string();
    let prev = st.update.lock().unwrap().clone();
    if prev.latest == latest && !prev.url.is_empty() {
        // Tag sama seperti cek sebelumnya: tidak ada panggilan API.
        let mut info = prev.clone();
        info.checked = now();
        info.available = ver_newer(&latest, VERSION);
        info.error = String::new();
        *st.update.lock().unwrap() = info.clone();
        return Ok(info);
    }
    if ver_newer(&latest, VERSION) {
        // Versi baru: satu panggilan API untuk catatan + URL aset.
        // Bila API sedang dibatasi (403), update TIDAK ikut gagal:
        // URL aset pola tetap rilis ini, checksum tetap diverifikasi.
        match check_update_api(st) {
            Ok(info) if info.latest == latest => return Ok(info),
            Ok(_) => {}
            Err(e) => elog(st, &format!("catatan rilis v{} tidak terbaca ({}); update tetap lanjut dari halaman rilis", latest, e)),
        }
    }
    let url = format!("https://github.com/{}/releases/download/{}/hozin-panel-linux-x86_64", repo, tag);
    let info = UpdateInfo { checked: now(), available: ver_newer(&latest, VERSION),
        latest: latest.clone(), notes: String::new(), checksum_url: format!("{}.sha256", url),
        url, state: "idle".into(), error: String::new(), progress: 0,
        stage: String::new(), etag: prev.etag.clone() };
    *st.update.lock().unwrap() = info.clone();
    if info.available { elog(st, &format!("update tersedia: v{} (sekarang v{})", info.latest, VERSION)); }
    Ok(info)
}
fn check_update_api(st: &Arc<State>) -> Result<UpdateInfo, String> {
    {
        let cur = st.update.lock().unwrap().clone();
        if cur.state == "running" { return Ok(cur); }
    }
    let api = std::env::var("PANEL_UPDATE_API_URL").unwrap_or_else(|_| {
        let repo = std::env::var("PANEL_UPDATE_REPO").unwrap_or_else(|_| UPDATE_REPO.into());
        format!("https://api.github.com/repos/{}/releases/latest", repo)
    });
    // API hanya dipanggil saat tag baru terdeteksi (atau jalur uji):
    // ETag tetap dipakai supaya panggilan berulang murah.
    let prev = st.update.lock().unwrap().clone();
    let (body_opt, etag) = curl_get_etag(&api, &prev.etag)?;
    let body = match body_opt {
        Some(b) => b,
        None => {
            let mut info = prev.clone();
            info.checked = now();
            *st.update.lock().unwrap() = info.clone();
            return Ok(info);
        }
    };
    let tag = json_str_field(&body, "tag_name").ok_or("respons GitHub tidak ada tag_name")?;
    let notes = json_str_field(&body, "body").unwrap_or_default();
    // cari URL aset binary + checksum
    let mut url = String::new(); let mut checksum_url = String::new();
    for part in body.split("\"browser_download_url\":").skip(1) {
        if let Some(u) = part.trim_start().strip_prefix('"').and_then(|r| r.split('"').next()) {
            if u.ends_with("hozin-panel-linux-x86_64") { url = u.into(); }
            if u.ends_with("hozin-panel-linux-x86_64.sha256") { checksum_url = u.into(); }
        }
    }
    if url.is_empty() {
        let repo = std::env::var("PANEL_UPDATE_REPO").unwrap_or_else(|_| UPDATE_REPO.into());
        url = format!("https://github.com/{}/releases/download/{}/hozin-panel-linux-x86_64", repo, tag);
        checksum_url = format!("{}.sha256", url);
    }
    let latest = tag.trim_start_matches('v').to_string();
    let info = UpdateInfo { checked: now(), available: ver_newer(&latest, VERSION),
        latest, notes, url, checksum_url, state: "idle".into(), error: String::new(), progress: 0, stage: String::new(), etag };
    *st.update.lock().unwrap() = info.clone();
    if info.available { elog(st, &format!("update tersedia: v{} (sekarang v{})", info.latest, VERSION)); }
    Ok(info)
}
/// Catatan "terakhir diupdate" (v1.0.106): versi + waktu panel
/// terakhir berganti versi, persisten di last-update.conf supaya
/// tetap tampil sesudah restart sandbox. Script apply-update
/// menulisnya sesudah verifikasi versi baru (dan sesudah rollback),
/// jadi waktunya waktu update sungguhan; last_update_record di
/// start panel adalah cadangan untuk pasang manual (install.sh /
/// update.sh / ganti binary tangan) yang melewati apply-update.
fn last_update_parse(txt: &str) -> (String, u64) {
    let mut version = String::new(); let mut at = 0u64;
    for line in txt.lines() {
        if let Some(v) = line.strip_prefix("version=") { version = v.trim().to_string(); }
        if let Some(v) = line.strip_prefix("at=") { at = v.trim().parse().unwrap_or(0); }
    }
    (version, at)
}
fn last_update_load(home: &Path) -> (String, u64) {
    last_update_parse(&fs::read_to_string(home.join("last-update.conf")).unwrap_or_default())
}
fn last_update_save(home: &Path, version: &str, at: u64) {
    let path = home.join("last-update.conf");
    let _ = fs::write(&path, format!("version={}\nat={}\n", version, at));
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)); }
}
/// Dipanggil sekali sesudah panel berhasil bind (versi ini benar
/// melayani): versi tersimpan sama = pertahankan waktu lama (restart
/// biasa bukan update); versi beda/belum ada catatan = panel baru
/// saja diupdate/dipasang, catat sekarang. --version/--check-update/
/// --update keluar sebelum bind, jadi tidak ikut mencatat.
fn last_update_record(st: &Arc<State>) {
    let (version, at) = last_update_load(&st.home);
    if version == VERSION && at > 0 {
        *st.last_updated.lock().unwrap() = (version, at);
        return;
    }
    let at = now();
    last_update_save(&st.home, VERSION, at);
    *st.last_updated.lock().unwrap() = (VERSION.to_string(), at);
    if !version.is_empty() {
        elog(st, &format!("panel terakhir diupdate: v{} -> v{}", version, VERSION));
    }
}
fn update_json(st: &Arc<State>, info: &UpdateInfo) -> String {
    // Hitung dulu sebelum format!: guard mutex tidak boleh hidup
    // selama format! karena update_poll_secs mengunci mutex yang sama
    // (deadlock /api/update, ketahuan di smoke v1.0.59).
    let webhook_configured = !github_webhook_secret(st).is_empty();
    let webhook_last = *st.github_webhook_last.lock().unwrap();
    let poll_secs = update_poll_secs(st);
    let (last_updated_version, last_updated) = st.last_updated.lock().unwrap().clone();
    format!("{{\"ok\":true,\"version\":\"{}\",\"latest\":\"{}\",\"available\":{},\"notes\":\"{}\",\"checked\":{},\"last_updated\":{},\"last_updated_version\":\"{}\",\"state\":\"{}\",\"error\":\"{}\",\"progress\":{},\"stage\":\"{}\",\"auto_update\":{},\"webhook_configured\":{},\"webhook_last\":{},\"poll_secs\":{}}}",
        VERSION, jesc(&info.latest), info.available, jesc(&info.notes), info.checked, last_updated, jesc(&last_updated_version), jesc(&info.state), jesc(&info.error), info.progress, jesc(&info.stage), auto_update_enabled(&st.home),
        webhook_configured, webhook_last, poll_secs)
}
/// Catat percobaan update versi ini, supaya auto-update tidak berputar
/// restart tanpa henti bila binary baru gagal jalan & rollback: versi yang
/// sama dicoba otomatis lagi setelah 10 menit (bukan 6 jam: update harus
/// langsung diterapkan; manual tetap bisa kapan pun). Dicatat hanya
/// sesudah binary terunduh + checksum + versi terverifikasi (v1.0.89):
/// kegagalan unduh sementara tidak boleh kena jeda ini.
fn update_attempt_record(st: &Arc<State>, version: &str) {
    let _ = fs::write(st.home.join("update-attempt.conf"),
        format!("version={}\nat={}\n", version, now()));
}
fn update_attempt_recent(st: &Arc<State>, version: &str) -> bool {
    update_attempt_wait_secs(&st.home, version, now()) > 0
}
fn update_attempt_wait_secs(home: &Path, version: &str, at_now: u64) -> u64 {
    let t = fs::read_to_string(home.join("update-attempt.conf")).unwrap_or_default();
    let mut v = ""; let mut at = 0u64;
    for line in t.lines() {
        if let Some(x) = line.strip_prefix("version=") { v = x; }
        if let Some(x) = line.strip_prefix("at=") { at = x.parse().unwrap_or(0); }
    }
    if v != version { return 0; }
    600u64.saturating_sub(at_now.saturating_sub(at))
}
/// Jeda coba lagi auto-update menurut jenis kegagalan (v1.0.138).
/// Asset rilis belum siap (404 saat tag sudah terlihat tetapi
/// binary/checksum belum terunggah workflow) BUKAN kegagalan
/// binary: coba lagi sekitar 60 detik, sejajar polling update.
/// Checksum tidak cocok, binary mengaku versi lain, script
/// restart gagal, atau rollback tetap backoff aman 10 menit.
fn update_failure_retry_secs(error: &str) -> u64 {
    let e = error.to_lowercase();
    if e.contains("checksum sha-256 tidak cocok")
        || e.contains("binary terunduh mengaku")
        || e.contains("gagal menjalankan script update")
        || e.contains("rollback") {
        return 600;
    }
    // 404, unduh binary/checksum gagal, jaringan sementara, dan
    // kegagalan unduh lain: asset bisa siap semenit kemudian.
    60
}
fn update_retry_record(home: &Path, version: &str, delay_secs: u64, at_now: u64) {
    let _ = fs::write(home.join("update-retry.conf"),
        format!("version={}\nnext_at={}\ndelay={}\n", version, at_now + delay_secs, delay_secs));
}
fn update_retry_wait_secs(home: &Path, version: &str, at_now: u64) -> u64 {
    let t = fs::read_to_string(home.join("update-retry.conf")).unwrap_or_default();
    let mut v = ""; let mut next_at = 0u64;
    for line in t.lines() {
        if let Some(x) = line.strip_prefix("version=") { v = x; }
        if let Some(x) = line.strip_prefix("next_at=") { next_at = x.parse().unwrap_or(0); }
    }
    if v != version { return 0; }
    next_at.saturating_sub(at_now)
}
fn update_retry_clear(home: &Path) {
    let _ = fs::remove_file(home.join("update-retry.conf"));
}
fn sh_quote(p: &Path) -> String { format!("'{}'", p.display().to_string().replace('\'', "'\\''")) }
// Unduh + verifikasi checksum, lalu jadwalkan ganti binary + restart + rollback.
// Mengembalikan pesan; proses panel lama akan berhenti, script yang mengambil alih.
fn set_progress(st: &Arc<State>, pct: u32, stage: &str) {
    let mut u = st.update.lock().unwrap(); u.progress = pct; u.stage = stage.into();
}
/// v1.0.156: verifikasi aset binary + checksum benar-benar ada
/// (HEAD mengikuti redirect) sebelum auto-apply; tag terlihat
/// sebelum workflow selesai bukan lagi unduhan 404 berisik.
fn http_head_status(url: &str) -> Result<u32, String> {
    if !which("curl") { return Err("curl belum terpasang (apt install curl)".into()); }
    let out = Command::new("curl").args(["-sS", "-I", "-L",
        "--connect-timeout", "5", "--max-time", "15",
        "-H", &format!("User-Agent: hozin-panel/{}", VERSION),
        "-o", "/dev/null", "-w", "%{http_code}", url])
        .output().map_err(|e| e.to_string())?;
    String::from_utf8_lossy(&out.stdout).trim().parse::<u32>()
        .map_err(|_| format!("status HTTP aset tidak terbaca: {}",
            String::from_utf8_lossy(&out.stderr).trim()))
}
fn update_download_limit_kbps(live_aktif: bool) -> u32 { if live_aktif { 128 } else { 512 } }
fn session_apply_tunda(penonton: Option<u64>, speed: f64, write_ms: f64, elapsed_secs: u64) -> bool {
    elapsed_secs < 1800 && (penonton.map(|p| p >= 5).unwrap_or(false) || speed < 0.9 || write_ms > 160.0)
}
fn update_assets_ready(info: &UpdateInfo) -> Result<bool, String> {
    Ok(http_head_status(&info.url)? == 200
        && http_head_status(&info.checksum_url)? == 200)
}
fn apply_update(st: &Arc<State>) -> Result<String, String> {
    let info = {
        let cur = st.update.lock().unwrap().clone();
        if cur.latest.is_empty() { check_update(st)? } else { cur }
    };
    if !info.available { return Err(format!("Sudah versi terbaru (v{})", VERSION)); }
    if info.checksum_url.is_empty() { return Err("Rilis tidak menyediakan checksum, update ditolak demi keamanan".into()); }
    match update_assets_ready(&info) {
        Ok(true) => {}
        Ok(false) => {
            update_retry_record(&st.home, &info.latest, 60, now());
            { let mut u = st.update.lock().unwrap();
              u.state = "idle".into(); u.error = String::new();
              u.stage = format!("menunggu aset rilis v{}", info.latest); }
            elog(st, &format!("menunggu aset rilis v{}: binary/checksum belum tersedia, coba lagi 60 detik; panel v{} tetap jalan", info.latest, VERSION));
            return Err(format!("menunggu aset rilis v{}", info.latest));
        }
        Err(e) => {
            update_retry_record(&st.home, &info.latest, 60, now());
            elog(st, &format!("menunggu aset rilis v{}: verifikasi aset belum berhasil ({}), coba lagi 60 detik", info.latest, e));
            return Err(format!("menunggu aset rilis v{}", info.latest));
        }
    }
    {
        let mut u = st.update.lock().unwrap();
        if u.state == "running" { return Err("Update sedang berjalan".into()); }
        u.state = "running".into(); u.error = String::new(); u.progress = 5; u.stage = "Menyiapkan update".into();
    }
    // v1.0.89: percobaan TIDAK dicatat di sini. Dulu kegagalan
    // sementara (aset rilis belum terunggah workflow saat webhook
    // datang, unduh 404/timeout) ikut kena jeda 10 menit, jadi
    // auto-update terlihat tidak jalan padahal rilisnya ada.
    // Catatan percobaan hanya sesudah binary terverifikasi dan
    // siap restart (jeda itu untuk mencegah putaran rollback).
    elog(st, &format!("update ke v{} dimulai (sekarang v{})", info.latest, VERSION));
    security_alert_internal(st, "update", "Update panel dimulai",
        &format!("Dari v{} ke v{}.", VERSION, info.latest));
    let fail = |st: &Arc<State>, e: String| -> String {
        let jeda = update_failure_retry_secs(&e);
        // 404/asset belum siap hanya masuk update-retry.conf
        // (60 detik), TIDAK update-attempt.conf (10 menit, khusus
        // binary terverifikasi yang gagal restart/rollback dan
        // kegagalan checksum/versi). Log menyebut kapan coba lagi
        // supaya tidak terlihat panel diam tidak auto-restart.
        update_retry_record(&st.home, &info.latest, jeda, now());
        let mut u = st.update.lock().unwrap(); u.state = "error".into(); u.error = e.clone();
        elog(st, &format!("PERINGATAN update ke v{} gagal: {}; panel v{} tetap jalan; auto-update coba lagi sekitar {} detik", info.latest, e, VERSION, jeda));
        security_alert_internal(st, "update", "Update panel gagal",
            &format!("Target v{}; {}; panel v{} tetap jalan.",
                info.latest, e.chars().take(200).collect::<String>(), VERSION));
        e
    };
    let dir = st.home.join("update");
    let _ = fs::create_dir_all(&dir);
    let newbin = dir.join("hozin-panel.new");
    set_progress(st, 20, "Mengunduh binary baru dari GitHub (prioritas rendah, live didahulukan)");
    // Panel nice -5 diwarisi anak proses: unduh/verifikasi tanpa
    // nice merebut CPU render (gerakan freeze) dan terasa lama
    // karena berebut dengan live. Turunkan prioritas + batasi laju
    // supaya RTMP/render selalu menang; binary kecil tetap cepat.
    let dl_t0 = Instant::now();
    let dl = Command::new("nice").args(["-n", "19", "curl", "-fsSL",
        "--connect-timeout", "10", "--max-time", "180",
        "--speed-limit", "10240", "--speed-time", "20",
        "--limit-rate", "128k", "--retry", "2", "--retry-delay", "2",
        "-w", "%{http_code}", "-o"]).arg(&newbin).arg(&info.url).output()
        .map_err(|e| fail(st, e.to_string()))?;
    let http_code = String::from_utf8_lossy(&dl.stdout).trim().to_string();
    if !dl.status.success() {
        return Err(fail(st, format!("unduh binary gagal (HTTP {}): {}",
            if http_code.is_empty() { "?".into() } else { http_code },
            String::from_utf8_lossy(&dl.stderr).trim())));
    }
    elog(st, &format!("update ke v{}: unduh binary selesai (HTTP {}) dalam {} ms", info.latest, http_code, dl_t0.elapsed().as_millis()));
    set_progress(st, 60, "Mengunduh checksum");
    let sumtxt = curl_get(&info.checksum_url).map_err(|e| fail(st, format!("unduh checksum gagal: {}", e)))?;
    let expected = sumtxt.split_whitespace().next().unwrap_or("").to_lowercase();
    set_progress(st, 75, "Memverifikasi checksum SHA-256");
    // v1.0.159: checksum streaming chunk oleh sha256sum nice19,
    // binary 3,7MB tidak dibaca utuh ke RAM panel saat live.
    let sum_out = Command::new("nice").args(["-n","19","sha256sum"]).arg(&newbin).output()
        .map_err(|e| fail(st, e.to_string()))?;
    let actual = String::from_utf8_lossy(&sum_out.stdout).split_whitespace().next().unwrap_or("").to_lowercase();
    if expected.len() != 64 || actual != expected {
        let _ = fs::remove_file(&newbin);
        return Err(fail(st, "checksum SHA-256 tidak cocok, binary baru dibuang".into()));
    }
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&newbin, fs::Permissions::from_mode(0o755)); }
    // Binary baru juga harus mengaku versi yang dituju sebelum dipasang.
    let ver_out = Command::new(&newbin).arg("--version").output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    if ver_out != format!("hozin-panel v{}", info.latest) {
        let _ = fs::remove_file(&newbin);
        return Err(fail(st, format!("binary terunduh mengaku '{}', bukan v{}; dibuang", ver_out, info.latest)));
    }
    update_attempt_record(st, &info.latest);
    update_retry_clear(&st.home);
    set_progress(st, 90, "Checksum cocok, menyiapkan restart panel");
    // Update panel TIDAK menghentikan aplikasi yang jalan (termasuk live
    // Warung Bakso): hanya binary panel yang diganti. Pid semua proses
    // dicatat supaya panel baru mengambil alih pemantauannya; game baru
    // ditulis ke disk oleh panel baru tanpa mematikan live dan berlaku
    // mulai restart alami berikutnya.
    {
        let mut running: Vec<String> = Vec::new();
        for (k, c) in st.procs.lock().unwrap().iter_mut() {
            if c.try_wait().map(|s| s.is_none()).unwrap_or(false) {
                proc_pid_write(&st.home, k, c.id());
                running.push(k.clone());
            }
        }
        for (k, pid) in st.adopted.lock().unwrap().iter() {
            if pid_alive(*pid) { proc_pid_write(&st.home, k, *pid); running.push(k.clone()); }
        }
        if !running.is_empty() {
            elog(st, &format!("update: aplikasi {} TETAP JALAN melewati update, panel baru mengambil alih pemantauannya", running.join(", ")));
        }
    }
    let exe = std::env::current_exe().map_err(|e| fail(st, e.to_string()))?;
    let script = dir.join("apply-update.sh");
    let logf = st.home.join("panel.log");
    // Script: tahan watchdog dengan lock, bunuh panel lama sampai benar
    // mati, ganti binary, start, lalu VERIFIKASI versi yang menjawab
    // /api/version harus versi baru. Dulu health-check hanya curl / :
    // watchdog menghidupkan binary lama dalam jeda pkill->mv, curl lolos
    // oleh proses lama, log bilang berhasil tapi versi tidak naik.
    let body = format!(r#"#!/bin/sh
# Hozin Panel: ganti binary, restart maks 10 detik (target 1 detik),
# verifikasi versi, rollback bila gagal. Warung Bakso tidak disentuh.
sleep 0.2
EXE={exe}; NEW={new}; HOME_DIR={home}; PORT={port}; LOG={log}; WANT={want}; OLD={old}
LOCK="$HOME_DIR/update-in-progress"
log() {{ echo "$(date '+%F %T') $*" >> "$LOG"; }}
touch "$LOCK"
cp --reflink=auto -f "$EXE" "$EXE.bak" 2>/dev/null || cp -f "$EXE" "$EXE.bak" 2>/dev/null
T0=$(date +%s%N 2>/dev/null || echo 0)
log "update ke v$WANT: menghentikan panel lama (watchdog ditahan lock update)"
pkill -x hozin-panel 2>/dev/null
i=0
while pgrep -x hozin-panel >/dev/null 2>&1 && [ $i -lt 20 ]; do
  sleep 0.05; i=$((i+1))
done
if pgrep -x hozin-panel >/dev/null 2>&1; then
  pkill -9 -x hozin-panel 2>/dev/null
  i=0
  while pgrep -x hozin-panel >/dev/null 2>&1 && [ $i -lt 20 ]; do sleep 0.05; i=$((i+1)); done
fi
mv -f "$NEW" "$EXE"; chmod +x "$EXE"
start_panel() {{ PANEL_HOME="$HOME_DIR" PANEL_PORT="$PORT" nohup "$EXE" >> "$LOG" 2>&1 & }}
start_panel
i=0; OK=0; BODY=""
while [ $i -lt 20 ]; do
  BODY=$(curl -s --max-time 1 "http://127.0.0.1:$PORT/api/version" 2>/dev/null)
  case "$BODY" in *"\"version\":\"$WANT\""*) OK=1; break;; esac
  if [ $((i % 20)) -eq 0 ]; then touch "$LOCK"; fi
  sleep 0.05; i=$((i+1))
done
T1=$(date +%s%N 2>/dev/null || echo 0)
if [ "$T0" != 0 ] && [ "$T1" != 0 ]; then MS=$(( (T1-T0)/1000000 )); else MS="?"; fi
if [ "$OK" != 1 ]; then
  # Cek ulang sekali dengan timeout longgar sebelum rollback:
  # panel baru lambat menjawab karena CPU live jenuh bukan panel
  # gagal; rollback palsu = panel restart dua kali (v1.0.110).
  BODY=$(curl -s --max-time 2 "http://127.0.0.1:$PORT/api/version" 2>/dev/null)
  case "$BODY" in *"\"version\":\"$WANT\""*) OK=1;; esac
fi
if [ "$OK" = 1 ]; then
  log "update berhasil: panel v$WANT jalan dan terverifikasi lewat /api/version (restart ${{MS}}ms)"
  printf 'version=%s\nat=%s\n' "$WANT" "$(date +%s)" > "$HOME_DIR/last-update.conf"; chmod 600 "$HOME_DIR/last-update.conf" 2>/dev/null
  rm -f "$LOCK"
else
  log "PERINGATAN update ke v$WANT GAGAL verifikasi dalam 8 detik (respons /api/version: ${{BODY:-kosong}}); rollback ke versi lama"
  pkill -x hozin-panel 2>/dev/null; sleep 0.2; pkill -9 -x hozin-panel 2>/dev/null
  mv -f "$EXE.bak" "$EXE"; chmod +x "$EXE"
  start_panel
  i=0
  while [ $i -lt 40 ]; do
    curl -s --max-time 1 "http://127.0.0.1:$PORT/api/version" >/dev/null 2>&1 && break
    sleep 0.05; i=$((i+1))
  done
  printf 'version=%s\nat=%s\n' "$OLD" "$(date +%s)" > "$HOME_DIR/last-update.conf"; chmod 600 "$HOME_DIR/last-update.conf" 2>/dev/null
  rm -f "$LOCK"
  log "rollback selesai dalam batas 10 detik, panel versi lama dijalankan lagi"
fi
"#,
        exe = sh_quote(&exe), new = sh_quote(&newbin), home = sh_quote(&st.home),
        port = st.port, log = sh_quote(&logf), want = sh_quote(Path::new(&info.latest)),
        old = sh_quote(Path::new(VERSION)));
    fs::write(&script, body).map_err(|e| fail(st, e.to_string()))?;
    set_progress(st, 100, "Restart panel dengan versi baru");
    elog(st, &format!("update ke v{}: checksum + versi binary cocok, mengganti binary dan restart panel", info.latest));
    security_alert_internal(st, "update", "Update panel terverifikasi, restart panel",
        &format!("Target v{}; checksum dan versi binary cocok.", info.latest));
    match Command::new("sh").arg(&script).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(_) => Ok(format!("Update ke v{} dimulai. Hanya panel yang restart; aplikasi yang jalan tidak dimatikan.", info.latest)),
        Err(e) => {
            // Script gagal jalan: panel lama tetap jalan, aplikasi tidak
            // pernah dihentikan, tidak ada yang perlu dihidupkan lagi.
            Err(fail(st, format!("gagal menjalankan script update: {}", e)))
        }
    }
}
/// Satu putaran cek + (bila auto-update aktif) langsung pasang versi baru.
/// Dipakai scheduler dan saat saklar auto-update baru dinyalakan.
fn maybe_auto_update(st: &Arc<State>) -> bool {
    match check_update(st) {
        Ok(info) => {
            if !info.available { return true; }
            if !auto_update_enabled(&st.home) {
                elog(st, &format!("update v{} tersedia, auto-update MATI: menunggu Update sekarang di menu Sistem", info.latest));
                return true;
            }
            let retry_wait = update_retry_wait_secs(&st.home, &info.latest, now());
            if retry_wait > 0 {
                elog(st, &format!("auto-update v{} menunggu asset/kegagalan sementara: coba lagi sekitar {} detik; Update sekarang tetap bisa manual", info.latest, retry_wait));
                return true;
            }
            if update_attempt_recent(st, &info.latest) {
                let sisa = update_attempt_wait_secs(&st.home, &info.latest, now());
                elog(st, &format!("auto-update v{} dilewati: percobaan terverifikasi/rollback terakhir, coba lagi sekitar {} detik; Update sekarang tetap bisa manual", info.latest, sisa));
                return true;
            }
            elog(st, &format!("auto-update: memasang v{} sekarang (panel + aplikasi restart otomatis)", info.latest));
            if let Err(e) = apply_update(st) {
                if !e.starts_with("menunggu aset rilis") {
                    elog(st, &format!("PERINGATAN auto-update v{} gagal: {}", info.latest, e));
                }
            }
            true
        }
        Err(e) => { elog(st, &format!("cek update gagal: {}; cek berikutnya ditunda (backoff)", e)); false }
    }
}

// ---------- Komunikasi dua arah panel <-> GitHub (v1.0.59) ----------
// Arah GitHub -> panel: webhook rilis. Saat rilis diterbitkan, GitHub
// POST ke /webhook/github-release dengan tanda tangan
// X-Hub-Signature-256 = HMAC-SHA256(secret, body). Panel membalas ack
// seketika (GitHub tahu panel menerima), lalu memverifikasi tag lewat
// redirect halaman rilis sebelum update: URL/tag dari payload TIDAK
// pernah dipercaya mentah, checksum binary tetap diverifikasi.
// Arah panel -> GitHub: cek berkala lewat redirect halaman rilis
// (tanpa kuota API) dengan User-Agent berisi versi panel; API hanya
// dipanggil sekali saat versi baru terdeteksi. Polling tetap
// 60 detik walau webhook hidup (v1.0.89): melambat ke 15 menit
// membuat auto-update terlihat tidak jalan. Tidak ada jalur yang
// kena limit API karena cek berkala memakai redirect, bukan API.
fn github_webhook_secret(st: &Arc<State>) -> String {
    if let Ok(v) = std::env::var("PANEL_GITHUB_WEBHOOK_SECRET") {
        if !v.trim().is_empty() { return v.trim().to_string(); }
    }
    for line in fs::read_to_string(st.home.join("github-webhook.conf")).unwrap_or_default().lines() {
        if let Some(v) = line.strip_prefix("secret=") { return v.trim().to_string(); }
    }
    String::new()
}
fn github_webhook_secret_save(st: &Arc<State>, secret: &str) {
    let last = *st.github_webhook_last.lock().unwrap();
    let path = st.home.join("github-webhook.conf");
    let _ = fs::write(&path, format!("secret={}\nlast={}\n", secret, last));
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)); }
}
fn github_webhook_last_load(home: &Path) -> u64 {
    for line in fs::read_to_string(home.join("github-webhook.conf")).unwrap_or_default().lines() {
        if let Some(v) = line.strip_prefix("last=") { return v.trim().parse().unwrap_or(0); }
    }
    0
}
fn github_webhook_touch(st: &Arc<State>) {
    *st.github_webhook_last.lock().unwrap() = now();
    let secret = github_webhook_secret(st);
    if !secret.is_empty() && std::env::var("PANEL_GITHUB_WEBHOOK_SECRET").is_err() {
        github_webhook_secret_save(st, &secret);
    }
}
/// Interval polling update: SELALU 60 detik (v1.0.89). Dulu webhook
/// yang pernah hidup membuat polling melambat ke 15 menit; audit
/// 27 Des 2026 v1.0.87->v1.0.88: rilis + aset siap 09:22 WIB, panel
/// baru memasang ~09:27 dan di layar terlihat "auto-update aktif"
/// tetapi versi tidak naik. Cek redirect halaman rilis itu murah
/// dan tidak memakan kuota API, jadi webhook hanya bonus jalur
/// cepat, bukan alasan memperlambat polling.
fn update_poll_secs(_st: &Arc<State>) -> u64 {
    if let Ok(v) = std::env::var("PANEL_UPDATE_INTERVAL_SECS") {
        if let Ok(n) = v.parse::<u64>() { if n >= 30 { return n.min(60); } }
    }
    60
}
fn handle_github_webhook(st: &Arc<State>, stream: &mut TcpStream, req: &Req) {
    if req.method != "POST" { err(stream, 400, "Webhook GitHub hanya menerima POST"); return; }
    if req.body.len() > 262144 { err(stream, 400, "Payload terlalu besar"); return; }
    let secret = github_webhook_secret(st);
    if secret.is_empty() {
        err(stream, 503, "Webhook GitHub belum aktif: buat secret di menu Sistem dulu");
        return;
    }
    // Verifikasi tanda tangan GitHub atas body mentah persis.
    let sig = req.headers.get("x-hub-signature-256").cloned().unwrap_or_default();
    let expect = format!("sha256={}", hex(&hmac_sha256(secret.as_bytes(), &req.body)));
    if sig.is_empty() || !ct_eq(sig.trim().to_lowercase().as_str(), &expect) {
        elog(st, &format!("PERINGATAN webhook GitHub ditolak: tanda tangan tidak cocok dari {}", req.ip));
        security_alert_req(st, req, "token/update",
            "Webhook GitHub ditolak: tanda tangan salah",
            "Secret/tanda tangan webhook tidak cocok.", None, false);
        err(stream, 401, "Tanda tangan webhook tidak cocok");
        return;
    }
    let event = req.headers.get("x-github-event").cloned().unwrap_or_default();
    let delivery = req.headers.get("x-github-delivery").cloned().unwrap_or_default();
    if !delivery.is_empty() {
        let mut seen = st.github_deliveries.lock().unwrap();
        if seen.contains(&delivery) {
            json(stream, 200, "{\"ok\":true,\"duplicate\":true}".into());
            return;
        }
        seen.push(delivery);
        if seen.len() > 50 { seen.remove(0); }
    }
    github_webhook_touch(st);
    if event == "ping" {
        elog(st, "webhook GitHub tersambung (ping diterima); polling update tetap 60 detik");
        json(stream, 200, format!("{{\"ok\":true,\"panel\":\"hozin-panel\",\"version\":\"{}\",\"pong\":true}}", VERSION));
        return;
    }
    if event != "release" {
        json(stream, 200, "{\"ok\":true,\"ignored\":true}".into());
        return;
    }
    let body = String::from_utf8_lossy(&req.body).into_owned();
    let action = json_str(&body, "action");
    let repo = json_str(&body, "full_name");
    let tag = json_str(&body, "tag_name");
    let want_repo = std::env::var("PANEL_UPDATE_REPO").unwrap_or_else(|_| UPDATE_REPO.into());
    if repo != want_repo {
        elog(st, &format!("PERINGATAN webhook GitHub ditolak: repo '{}' bukan '{}'", repo, want_repo));
        security_alert_req(st, req, "update",
            "Webhook GitHub ditolak: repo tidak cocok",
            &format!("Repo payload: {}", repo.chars().take(120).collect::<String>()),
            None, false);
        err(stream, 403, "Repo tidak cocok");
        return;
    }
    if action != "published" && action != "released" {
        json(stream, 200, "{\"ok\":true,\"ignored\":true}".into());
        return;
    }
    // Tag hanya pola vX.Y.Z; sisanya diverifikasi ulang ke GitHub.
    let ver = tag.trim_start_matches('v');
    let pola_ok = tag.starts_with('v') && !ver.is_empty()
        && ver.chars().all(|c| c.is_ascii_digit() || c == '.');
    if !pola_ok {
        err(stream, 400, "Tag rilis tidak dikenal");
        return;
    }
    elog(st, &format!("webhook GitHub: rilis {} diterbitkan; panel memverifikasi ke GitHub lalu update bila auto-update aktif", tag));
    // Ack seketika supaya GitHub tidak timeout/retry; verifikasi +
    // update jalan di thread sendiri (check_update membaca tag terbaru
    // dari redirect halaman rilis, bukan percaya payload).
    json(stream, 202, format!("{{\"ok\":true,\"panel\":\"hozin-panel\",\"version\":\"{}\",\"release\":\"{}\",\"accepted\":true}}", VERSION, jesc(&tag)));
    let st2 = st.clone();
    std::thread::spawn(move || { maybe_auto_update(&st2); });
}

/// Cek update otomatis: langsung saat panel start, lalu tiap 60 detik
/// lewat redirect halaman rilis (tanpa kuota API GitHub; cek API
/// tiap 15 detik dulu membuat HTTP 403, lihat latest_tag_via_redirect).
/// Gagal cek -> coba lagi 60 detik berikutnya (v1.0.89; dulu
/// backoff 5 menit ikut membuat update terlambat terpasang).
/// Versi baru langsung dipasang real-time bila auto-update aktif.
/// Auto-update default AKTIF (menu Sistem): versi baru langsung diunduh,
/// diverifikasi SHA-256, dipasang, panel restart, aplikasi auto-start
/// (termasuk Warung Bakso dengan game terbaru) jalan lagi sendiri.
fn update_scheduler(st: Arc<State>) {
    loop {
        let _ok = maybe_auto_update(&st);
        let interval = update_poll_secs(&st);
        std::thread::sleep(Duration::from_secs(interval));
    }
}

// ---------- API Agen (Stella) ----------
fn agent_conf_path(st: &Arc<State>) -> PathBuf { st.home.join("agent.conf") }
fn agent_load(st: &Arc<State>) {
    let t = fs::read_to_string(agent_conf_path(st)).unwrap_or_default();
    let mut a = Agent::default();
    for line in t.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k { "mode" => a.mode = v.into(), "token_hash" => a.token_hash = v.into(), _ => {} }
        }
    }
    if !["off", "read", "write"].contains(&a.mode.as_str()) { a.mode = "off".into(); }
    *st.agent.lock().unwrap() = a;
}
fn agent_save(st: &Arc<State>) {
    let a = st.agent.lock().unwrap().clone();
    let _ = fs::write(agent_conf_path(st), format!("mode={}\ntoken_hash={}\n", a.mode, a.token_hash));
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(agent_conf_path(st), fs::Permissions::from_mode(0o600)); }
}
const AGENT_ALLOW: &[&str] = &["ls","cat","df","free","ps","uptime","whoami","hostname","tail","head","du","date","uname","id","pwd","echo","mkdir","touch","cp","mv","tar","curl","apt-get","pip3","npm","node","python3","php","git","nginx","redis-cli"];
fn agent_auth(st: &Arc<State>, req: &Req) -> Result<String, (u16, String)> {
    let a = st.agent.lock().unwrap().clone();
    if a.mode == "off" { return Err((403, "API agen mati. Aktifkan dulu di panel menu Agen Stella.".into())); }
    if a.token_hash.is_empty() { return Err((403, "Token agen belum dibuat di panel.".into())); }
    let tok = req.headers.get("authorization")
        .and_then(|v| v.strip_prefix("Bearer ").map(|s| s.trim().to_string()))
        .or_else(|| req.headers.get("x-agent-token").cloned())
        .unwrap_or_default();
    let calc = hex(&sha256(tok.as_bytes()));
    let ok = calc.len() == a.token_hash.len()
        && calc.bytes().zip(a.token_hash.bytes()).fold(0u8, |x, (p, q)| x | (p ^ q)) == 0;
    if !ok { return Err((401, "Token agen salah".into())); }
    Ok(a.mode)
}
fn agent_path(st: &Arc<State>, p: &str) -> Result<PathBuf, String> {
    // agen hanya boleh di dalam root panel (PANEL_HOME)
    let base = fs::canonicalize(&st.home).map_err(|e| e.to_string())?;
    let joined = if p.is_empty() || p == "/" { base.clone() }
        else if p.starts_with('/') { PathBuf::from(p) }
        else { base.join(p) };
    // normalisasi manual untuk path yang belum ada
    let mut norm = PathBuf::new();
    for c in joined.components() {
        use std::path::Component::*;
        match c {
            RootDir => norm.push("/"),
            CurDir => {}
            ParentDir => { norm.pop(); }
            Normal(x) => norm.push(x),
            Prefix(_) => {}
        }
    }
    if !norm.starts_with(&base) { return Err("Agen hanya boleh mengakses folder panel".into()); }
    if norm.ends_with("password.hash") || norm.ends_with("panel-secret.key") || norm.ends_with("secrets.enc") || norm.ends_with("telegram.conf") || norm.ends_with("agent.conf")
        || norm.ends_with("wordpress.conf") || norm.ends_with("otp.conf") || norm.ends_with("bakso.conf") || norm.ends_with("wp-config.php")
        || norm.ends_with("wordpress-db-ca.pem") || norm.ends_with("wordpress-db-ca-test.pem") || norm.ends_with("panel.conf") || norm.ends_with("network-totals.conf") || norm.ends_with("sandbox-uptime.conf") || norm.ends_with("saweria-pending.jsonl") || norm.ends_with("bakso-viewers.db") || norm.ends_with("bakso-viewers.db-wal") || norm.ends_with("bakso-viewers.db-shm") || norm.to_string_lossy().contains("/mariadb-data/") {
        return Err("File rahasia panel tidak bisa diakses agen".into());
    }
    Ok(norm)
}
fn handle_agent(st: &Arc<State>, stream: &mut TcpStream, req: &Req) {
    let mode = match agent_auth(st, req) {
        Ok(m) => m,
        Err((code, msg)) => {
            elog(st, &format!("PERINGATAN API agen ditolak dari {}: {}", req.ip, msg));
            security_alert_req(st, req, "token",
                "Token/izin API agen ditolak",
                &format!("Endpoint {} {}; {}", req.method, req.path, msg),
                None, false);
            err(stream, code, &msg);
            return;
        }
    };
    let write_ok = mode == "write";
    let need_write = |stream: &mut TcpStream| -> bool {
        if write_ok { true } else {
            elog(st, "PERINGATAN agen mencoba aksi ubah saat izin baca saja");
            err(stream, 403, "Izin agen hanya baca. Kas perlu mengubah saklar izin ke 'boleh ubah' di panel.");
            false
        }
    };
    let q = query(&req.qs);
    let f = form(&req.body);
    {
        let aksi = f.get("action").cloned().unwrap_or_default();
        let nama = f.get("name").cloned().unwrap_or_default();
        let cmd0 = f.get("cmd").map(|c| c.split_whitespace().next()
            .unwrap_or("").to_string()).unwrap_or_default();
        let path_aman = q.get("path").cloned().unwrap_or_default();
        security_alert_req(st, req, "token/config",
            "API agen dipakai dengan token sah",
            &format!("Endpoint {} {}; mode={}{}{}{}{}",
                req.method, req.path, mode,
                if aksi.is_empty() { String::new() } else { format!(", action={}", aksi) },
                if nama.is_empty() { String::new() } else { format!(", name={}", nama) },
                if cmd0.is_empty() { String::new() } else { format!(", cmd={}", cmd0) },
                if path_aman.is_empty() { String::new() } else { format!(", path={}", path_aman.chars().take(120).collect::<String>()) }),
            None, false);
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/agent/status") => {
            elog(st, "AGEN membaca status");
            let ss = stats_cached(st);
            let w: Vec<String> = warnings(st).iter().map(|x| format!("\"{}\"", jesc(x))).collect();
            let sites: Vec<String> = st.sites.lock().unwrap().iter()
                .map(|s| format!("{{\"name\":\"{}\",\"kind\":\"{}\",\"port\":{},\"folder\":\"{}\"}}", jesc(&s.name), s.kind, s.port, jesc(&s.folder))).collect();
            let apps: Vec<String> = st.apps.lock().unwrap().iter()
                .map(|a| format!("{{\"name\":\"{}\",\"running\":{}}}", jesc(&a.name), proc_running(st, &format!("app:{}", a.name)))).collect();
            json(stream, 200, format!("{{\"ok\":true,\"mode\":\"{}\",{},{},\"warnings\":[{}],\"sites\":[{}],\"apps\":[{}]}}",
                mode, stats_json(&ss), uptime_json(&st.home), w.join(","), sites.join(","), apps.join(",")));
        }
        ("GET", "/api/agent/logs") => {
            elog(st, "AGEN membaca log");
            let t = fs::read_to_string(st.home.join("panel.log")).unwrap_or_default();
            let ls: Vec<&str> = t.lines().collect();
            let start = ls.len().saturating_sub(200);
            json(stream, 200, format!("{{\"ok\":true,\"log\":\"{}\"}}", jesc(&ls[start..].join("\n"))));
        }
        ("GET", "/api/agent/files") => {
            let p = q.get("path").cloned().unwrap_or_default();
            match agent_path(st, &p) {
                Err(e) => err(stream, 403, &e),
                Ok(dir) => match fs::read_dir(&dir) {
                    Ok(rd) => {
                        elog(st, &format!("AGEN daftar file {}", dir.display()));
                        let items: Vec<String> = rd.filter_map(|e| e.ok())
                            .filter(|e| !is_secret(st, &e.path().to_string_lossy())).map(|e| format!(
                            "{{\"name\":\"{}\",\"dir\":{},\"size\":{}}}", jesc(&e.file_name().to_string_lossy()),
                            e.path().is_dir(), e.metadata().map(|m| m.len()).unwrap_or(0))).collect();
                        json(stream, 200, format!("{{\"ok\":true,\"path\":\"{}\",\"items\":[{}]}}", jesc(&dir.to_string_lossy()), items.join(",")));
                    }
                    Err(e) => err(stream, 400, &e.to_string()),
                },
            }
        }
        ("GET", "/api/agent/file") => {
            let p = q.get("path").cloned().unwrap_or_default();
            match agent_path(st, &p) {
                Err(e) => err(stream, 403, &e),
                Ok(path) => match fs::read(&path) {
                    Ok(data) => {
                        elog(st, &format!("AGEN membaca file {}", path.display()));
                        if data.len() > 2_000_000 { err(stream, 400, "File terlalu besar"); }
                        else { respond(stream, 200, "text/plain; charset=utf-8", &data, ""); }
                    }
                    Err(e) => err(stream, 400, &e.to_string()),
                },
            }
        }
        ("POST", "/api/agent/file") => {
            if !need_write(stream) { return; }
            let p = q.get("path").cloned().unwrap_or_default();
            match agent_path(st, &p) {
                Err(e) => err(stream, 403, &e),
                Ok(path) => {
                    if let Some(parent) = path.parent() { let _ = fs::create_dir_all(parent); }
                    match fs::write(&path, &req.body) {
                        Ok(()) => { elog(st, &format!("AGEN menulis file {} ({} byte)", path.display(), req.body.len())); json(stream, 200, "{\"ok\":true}".into()); }
                        Err(e) => err(stream, 400, &e.to_string()),
                    }
                }
            }
        }
        ("POST", "/api/agent/exec") => {
            if !need_write(stream) { return; }
            let cmd = f.get("cmd").cloned().unwrap_or_default();
            let trimmed = cmd.trim();
            let first = trimmed.split_whitespace().next().unwrap_or("");
            if trimmed.chars().any(|c| ";|&><`$\n\r".contains(c)) || trimmed.contains("$(") {
                elog(st, &format!("PERINGATAN agen perintah ditolak (karakter shell): {}", trimmed));
                err(stream, 403, "Perintah agen tidak boleh memakai karakter shell ; | & > < ` $");
                return;
            }
            if !AGENT_ALLOW.contains(&first) {
                elog(st, &format!("PERINGATAN agen perintah di luar daftar izin: {}", trimmed));
                err(stream, 403, &format!("Perintah '{}' tidak ada di daftar izin agen. Izin: {}", first, AGENT_ALLOW.join(", ")));
                return;
            }
            elog(st, &format!("AGEN menjalankan: {}", trimmed));
            let out = run_timeout(trimmed, &st.home.to_string_lossy(), 60);
            json(stream, 200, format!("{{\"ok\":true,\"out\":\"{}\"}}", jesc(&out)));
        }
        ("POST", "/api/agent/apps/action") => {
            if !need_write(stream) { return; }
            let name = f.get("name").cloned().unwrap_or_default();
            let action = f.get("action").cloned().unwrap_or_default();
            let app = st.apps.lock().unwrap().iter().find(|a| a.name == name).map(|a| (a.command.clone(), a.cwd.clone()));
            match app {
                None => err(stream, 404, "Aplikasi tidak ada"),
                Some((cmd, cwd)) => {
                    let key = format!("app:{}", name);
                    let r = match action.as_str() {
                        "start" if name == BAKSO_APP => bakso_start(st),
                        "start" => start_proc(st, &key, &cmd, &cwd),
                        "stop" => app_stop_manual(st, &name),
                        "restart" if name == BAKSO_APP => { let _ = bakso_stop(st); bakso_start(st) }
                        "restart" => app_restart_generic(st, &name, &cmd, &cwd),
                        _ => Err("Aksi tidak dikenal".into()),
                    };
                    elog(st, &format!("AGEN {} aplikasi {}: {}", action, name, if r.is_ok() {"berhasil"} else {"gagal"}));
                    match r { Ok(()) => json(stream, 200, "{\"ok\":true}".into()), Err(e) => err(stream, 400, &e) }
                }
            }
        }
        ("POST", "/api/agent/backup") => {
            if !need_write(stream) { return; }
            elog(st, "AGEN meminta backup sekarang");
            match do_backup(st) {
                Ok(m) => json(stream, 200, format!("{{\"ok\":true,\"msg\":\"{}\"}}", jesc(&m))),
                Err(e) => err(stream, 400, &e),
            }
        }
        _ => err(stream, 404, "Endpoint agen tidak dikenal"),
    }
}

// ---------- Auth ----------
fn hash_pass(salt: &str, pass: &str, iter: u32) -> String {
    // Legacy (sebelum v1.0.165): SHA-256 beriterasi. Hanya untuk
    // verifikasi hash lama; login sukses langsung di-rehash Argon2id.
    let mut h = sha256(format!("{}:{}", salt, pass).as_bytes());
    for _ in 1..iter { h = sha256(&h); }
    hex(&h)
}
const ARGON_M_KIB: u32 = 65536; // 64 MiB
const ARGON_T: u32 = 3;
const ARGON_P: u32 = 1;
fn argon2id_hash(pass: &str, salt: &[u8], m_kib: u32, t: u32, p: u32) -> Result<[u8; 32], String> {
    let params = argon2::Params::new(m_kib, t, p, Some(32)).map_err(|e| e.to_string())?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = [0u8; 32];
    a.hash_password_into(pass.as_bytes(), salt, &mut out).map_err(|e| e.to_string())?;
    Ok(out)
}
/// Format: argon2id:m=65536,t=3,p=1:<salt hex 16B>:<hash hex>
fn make_pass_hash(pass: &str) -> Result<String, String> {
    let mut salt = [0u8; 16];
    fill_random(&mut salt)?;
    let h = argon2id_hash(pass, &salt, ARGON_M_KIB, ARGON_T, ARGON_P)?;
    Ok(format!("argon2id:m={},t={},p={}:{}:{}", ARGON_M_KIB, ARGON_T, ARGON_P, hex(&salt), hex(&h)))
}
fn ct_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).fold(0u8, |x, (p, q)| x | (p ^ q)) == 0
}
fn check_pass_hash(stored: &str, pass: &str) -> bool {
    if let Some(rest) = stored.strip_prefix("argon2id:") {
        let parts: Vec<&str> = rest.split(':').collect();
        if parts.len() != 3 { return false; }
        let mut m = ARGON_M_KIB; let mut t = ARGON_T; let mut p = ARGON_P;
        for kv in parts[0].split(',') {
            if let Some((k, v)) = kv.split_once('=') {
                match k { "m" => m = v.parse().unwrap_or(0), "t" => t = v.parse().unwrap_or(0),
                          "p" => p = v.parse().unwrap_or(0), _ => {} }
            }
        }
        // Batas wajar: hash rusak/bermusuhan tidak boleh OOM panel.
        if !(8..=262144).contains(&m) || !(1..=10).contains(&t) || !(1..=8).contains(&p) { return false; }
        let (Some(salt), Some(want)) = (unhex(parts[1]), unhex(parts[2])) else { return false };
        return match argon2id_hash(pass, &salt, m, t, p) {
            Ok(got) => ct_eq_bytes(&got, &want),
            Err(_) => false,
        };
    }
    let parts: Vec<&str> = stored.split(':').collect();
    let (salt, iter, hash) = match parts.len() {
        3 => (parts[0], parts[1].parse().unwrap_or(1), parts[2]),
        2 => (parts[0], 1, parts[1]),
        _ => return false,
    };
    if iter > 1_000_000 { return false; }
    ct_eq_bytes(hash_pass(salt, pass, iter).as_bytes(), hash.as_bytes())
}
fn check_pass(st: &State, pass: &str) -> bool {
    check_pass_hash(&st.pass_hash.lock().unwrap().clone(), pass)
}
/// Sesudah login sukses dengan hash legacy: rehash Argon2id dan
/// simpan. Gagal rehash tidak menggagalkan login.
fn maybe_rehash_pass(st: &Arc<State>, pass: &str) {
    if st.pass_hash.lock().unwrap().starts_with("argon2id:") { return; }
    match make_pass_hash(pass) {
        Ok(h) if check_pass_hash(&h, pass) => {
            let path = st.home.join("password.hash");
            if fs::write(&path, &h).is_ok() {
                #[cfg(unix)]
                { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)); }
                *st.pass_hash.lock().unwrap() = h;
                elog(st, "hash password admin dimigrasi ke Argon2id (m=64MiB,t=3,p=1)");
            }
        }
        _ => {}
    }
}
fn session_token(req: &Req) -> Option<String> {
    let cookie = req.headers.get("cookie")?;
    for part in cookie.split(';') {
        let part = part.trim();
        if let Some(v) = part.strip_prefix("panel_session=") { return Some(v.to_string()); }
    }
    None
}
/// Kembalikan (hash sesi, sesi baru diperpanjang). Perpanjang masa sesi dan
/// cookie saat dipakai (maks sekali sehari) supaya perangkat aktif tidak
/// pernah diminta password lagi; pemanggil menyegarkan cookie bila flag true.
fn authed(st: &Arc<State>, req: &Req) -> Option<(String, bool)> {
    let tok = session_token(req).filter(|t| !t.is_empty())?;
    let h = hex(&sha256(tok.as_bytes()));
    let mut extended = false;
    {
        let mut s = st.sessions.lock().unwrap();
        match s.get_mut(&h) {
            Some((exp, _)) if *exp > now() => {
                if *exp < now() + SESSION_TTL - 24 * 3600 { *exp = now() + SESSION_TTL; extended = true; }
            }
            _ => { s.remove(&h); return None; }
        }
    }
    if extended { sessions_save(st); }
    Some((h, extended))
}

fn is_secret(st: &Arc<State>, p: &str) -> bool {
    let canon = fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p));
    canon == st.home.join("password.hash") || canon == st.home.join("panel-secret.key") || canon == st.home.join("panel-secret.key.old") || canon == st.home.join("secrets.enc") || canon == st.home.join("telegram.conf")
        || canon == st.home.join("agent.conf") || canon == st.home.join("wordpress.conf") || canon == st.home.join("otp.conf") || canon == st.home.join("bakso.conf")
        || canon == st.home.join("wordpress-db-ca.pem") || canon == st.home.join("wordpress-db-ca-test.pem") || canon == st.home.join("panel.conf") || canon == st.home.join("sessions.conf") || canon == st.home.join("github-webhook.conf") || canon == st.home.join("network-totals.conf") || canon == st.home.join("sandbox-uptime.conf") || canon == st.home.join("saweria-pending.jsonl") || canon == st.home.join("bakso-uji-auto.conf") || canon == st.home.join("bakso-viewers.db") || canon == st.home.join("bakso-viewers.db-wal") || canon == st.home.join("bakso-viewers.db-shm")
        || canon.starts_with(st.home.join("mariadb-data"))
        || p.ends_with("password.hash") || p.ends_with("panel-secret.key") || p.ends_with("panel-secret.key.old") || p.ends_with("secrets.enc") || p.ends_with("telegram.conf")
        || p.ends_with("agent.conf") || p.ends_with("wordpress.conf") || p.ends_with("otp.conf") || p.ends_with("bakso.conf")
        || p.ends_with("wordpress-db-ca.pem") || p.ends_with("wordpress-db-ca-test.pem") || p.ends_with("panel.conf") || p.ends_with("sessions.conf") || p.ends_with("github-webhook.conf") || p.ends_with("network-totals.conf") || p.ends_with("sandbox-uptime.conf") || p.ends_with("saweria-pending.jsonl") || p.ends_with("bakso-uji-auto.conf") || p.ends_with("bakso-viewers.db") || p.ends_with("bakso-viewers.db-wal") || p.ends_with("bakso-viewers.db-shm")
        || p.ends_with("wp-config.php") || p.contains("/mariadb-data/")
}

// ---------- Zip / Unzip (python3 zipfile, tanpa dependensi baru) ----------
const ZIP_MAX_BYTES: u64 = 512 * 1024 * 1024;
const ZIP_MAX_ENTRIES: usize = 10_000;
fn dir_total_size(st: &Arc<State>, path: &Path) -> Result<(u64, usize), String> {
    let md = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if md.file_type().is_symlink() { return Err("Symlink tidak di-zip demi keamanan".into()); }
    if is_secret(st, &path.to_string_lossy()) { return Err("File rahasia panel tidak bisa di-zip".into()); }
    if md.is_file() { return Ok((md.len(), 1)); }
    if !md.is_dir() { return Err("Hanya file/folder biasa yang bisa di-zip".into()); }
    let mut total = 0u64; let mut count = 0usize;
    let mut stack = vec![path.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).map_err(|e| e.to_string())? {
            let e = e.map_err(|e| e.to_string())?;
            let ep = e.path();
            if is_secret(st, &ep.to_string_lossy()) { continue; }
            let m = fs::symlink_metadata(&ep).map_err(|e| e.to_string())?;
            if m.file_type().is_symlink() { continue; }
            if m.is_dir() { stack.push(ep); }
            else if m.is_file() { total += m.len(); count += 1; }
            if total > ZIP_MAX_BYTES { return Err("Terlalu besar untuk di-zip (maks 512 MB)".into()); }
            if count > ZIP_MAX_ENTRIES { return Err("Terlalu banyak file untuk di-zip (maks 10000)".into()); }
        }
    }
    Ok((total, count))
}
fn run_zip_python(mode: &str, src: &Path, dst: &Path) -> Result<String, String> {
    if !which("python3") {
        return Err("python3 belum terpasang, zip/unzip belum bisa jalan. Pasang Python dari menu Pasang Aplikasi dulu.".into());
    }
    let script = r#"
import os, sys, zipfile, stat
mode, src, dst = sys.argv[1], sys.argv[2], sys.argv[3]
SECRET = {"password.hash","panel-secret.key","panel-secret.key.old","secrets.enc","telegram.conf","agent.conf","wordpress.conf","otp.conf","bakso.conf","panel.conf","network-totals.conf","sandbox-uptime.conf","saweria-pending.jsonl","bakso-uji-auto.conf","bakso-viewers.db","bakso-viewers.db-wal","bakso-viewers.db-shm","wp-config.php","wordpress-db-ca.pem","wordpress-db-ca-test.pem"}
MAXU = 1024*1024*1024
if mode == "zip":
    parent = os.path.dirname(src.rstrip("/")) or "/"
    count = 0
    with zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED) as z:
        if os.path.isfile(src):
            z.write(src, os.path.basename(src)); count = 1
        else:
            for base, dirs, files in os.walk(src):
                dirs[:] = [d for d in dirs if d != "mariadb-data" and not os.path.islink(os.path.join(base, d))]
                for fn in files:
                    if fn in SECRET: continue
                    full = os.path.join(base, fn)
                    if os.path.islink(full): continue
                    z.write(full, os.path.relpath(full, parent)); count += 1
    print(count)
else:
    dest = os.path.dirname(os.path.abspath(src))
    with zipfile.ZipFile(src) as z:
        infos = z.infolist()
        if len(infos) > 10000: raise SystemExit("Terlalu banyak isi zip (maks 10000)")
        total = sum(i.file_size for i in infos)
        if total > MAXU: raise SystemExit("Isi zip terlalu besar (maks 1 GB setelah dibuka)")
        # validasi semua dulu sebelum ekstrak apa pun (zip slip / symlink / rahasia / timpa)
        for i in infos:
            name = i.filename.replace("\\", "/")
            parts = [x for x in name.split("/") if x not in ("", ".")]
            if name.startswith("/") or ".." in parts: raise SystemExit("Zip berisi path berbahaya: " + i.filename)
            if stat.S_ISLNK(i.external_attr >> 16): raise SystemExit("Zip berisi symlink, ditolak: " + i.filename)
            if parts and parts[-1] in SECRET: raise SystemExit("Zip berisi file rahasia panel, ditolak: " + i.filename)
            if "mariadb-data" in parts: raise SystemExit("Zip berisi mariadb-data, ditolak")
            target = os.path.join(dest, *parts) if parts else dest
            if os.path.lexists(target) and not i.is_dir():
                raise SystemExit("Sudah ada, tidak ditimpa: " + "/".join(parts))
        count = 0
        for i in infos:
            name = i.filename.replace("\\", "/")
            parts = [x for x in name.split("/") if x not in ("", ".")]
            if not parts: continue
            target = os.path.join(dest, *parts)
            if i.is_dir():
                os.makedirs(target, exist_ok=True); continue
            os.makedirs(os.path.dirname(target), exist_ok=True)
            with z.open(i) as r, open(target, "xb") as w:
                while True:
                    chunk = r.read(1024*256)
                    if not chunk: break
                    w.write(chunk)
            count += 1
    print(count)
"#;
    let out = Command::new("python3").arg("-c").arg(script).arg(mode).arg(src).arg(dst)
        .env("PATH", full_path()).stdin(Stdio::null()).output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let e = String::from_utf8_lossy(&out.stderr);
        let last = e.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("gagal").trim();
        Err(last.to_string())
    }
}
fn zip_path(st: &Arc<State>, p: &str) -> Result<String, String> {
    let src = fs::canonicalize(p).map_err(|_| "File/folder tidak ada".to_string())?;
    let (total, _) = dir_total_size(st, &src)?;
    if total > ZIP_MAX_BYTES { return Err("Terlalu besar untuk di-zip (maks 512 MB)".into()); }
    let parent = src.parent().ok_or("Folder induk tidak ada")?.to_path_buf();
    let base = src.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|| "arsip".into());
    let stem = if src.is_file() { base.rsplit_once('.').map(|x| x.0.to_string()).filter(|x| !x.is_empty()).unwrap_or(base.clone()) } else { base };
    let mut dst = parent.join(format!("{}.zip", stem));
    let mut n = 1;
    while dst.exists() { dst = parent.join(format!("{} ({}).zip", stem, n)); n += 1; }
    match run_zip_python("zip", &src, &dst) {
        Ok(count) => Ok(format!("Zip dibuat: {} ({} file)", dst.display(), count)),
        Err(e) => { let _ = fs::remove_file(&dst); Err(e) }
    }
}
fn unzip_path(st: &Arc<State>, p: &str) -> Result<String, String> {
    let src = fs::canonicalize(p).map_err(|_| "File zip tidak ada".to_string())?;
    if !src.is_file() || !src.to_string_lossy().to_lowercase().ends_with(".zip") {
        return Err("Hanya file .zip yang bisa di-unzip".into());
    }
    if is_secret(st, &src.to_string_lossy()) { return Err("File rahasia panel tidak bisa diakses".into()); }
    let size = fs::metadata(&src).map(|m| m.len()).unwrap_or(0);
    if size > ZIP_MAX_BYTES { return Err("File zip terlalu besar (maks 512 MB)".into()); }
    let count = run_zip_python("unzip", &src, &src)?;
    Ok(format!("Unzip selesai: {} file diekstrak ke folder yang sama", count))
}

// ---------- API ----------

/// Status ping keepalive eksternal (Cloudflare Worker tiap 1 menit) untuk
/// kartu Beranda. Hanya untuk domain Las Wate; panel lain null. Diambil
/// server-side dengan curl, cache 20 detik, gagal = null (bukan error).
fn keepalive_json(req: &Req) -> String {
    let host = req.headers.get("host").cloned().unwrap_or_default().to_lowercase();
    if !host.contains("laswate.go.altare.global") { return "null".into(); }
    static CACHE: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    {
        let g = CACHE.lock().unwrap();
        if let Some((t, v)) = g.as_ref() {
            if t.elapsed() < Duration::from_secs(20) { return v.clone(); }
        }
    }
    let out = Command::new("curl").args(["-fsS", "-m", "4",
        "https://laswate-keepalive.muchammadhozin.workers.dev/?format=json"]).output();
    let v = match out {
        Ok(o) if o.status.success() => {
            let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if t.starts_with('{') && t.len() < 8192 { t } else { "null".into() }
        }
        _ => "null".into(),
    };
    *CACHE.lock().unwrap() = Some((Instant::now(), v.clone()));
    v
}

// ---------- Alert login Telegram pribadi (v1.0.167) ----------
// Kas: peringatan login dari luar lokasi ke Telegram pribadi berisi
// IP, daerah, sandi salah + sandi yang dimasukkan penyerang.
// Sandi percobaan HANYA hidup di RAM sesaat dan di pesan Telegram
// owner: tidak ditulis ke disk, panel.log, UI, atau argv proses
// (teks dikirim lewat stdin curl). Rate-limit alert per IP + global
// supaya penyerang tidak bisa membanjiri Telegram owner; lockout
// login yang ada tidak berubah.
fn client_ip(req: &Req) -> String {
    // Header forwarded hanya dipercaya bila request memang lewat
    // proxy (ada x-forwarded-host); akses langsung memakai peer.
    if req.headers.contains_key("x-forwarded-host") {
        for h in ["cf-connecting-ip", "x-forwarded-for", "x-real-ip"] {
            if let Some(v) = req.headers.get(h) {
                let first = v.split(',').next().unwrap_or("").trim();
                if first.parse::<std::net::IpAddr>().is_ok() { return first.to_string(); }
            }
        }
    }
    req.ip.clone()
}
fn ip_publik(ip: &str) -> bool {
    match ip.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(a)) => !a.is_private() && !a.is_loopback()
            && !a.is_link_local() && !a.is_broadcast() && !a.is_unspecified(),
        Ok(std::net::IpAddr::V6(a)) => !a.is_loopback() && !a.is_unspecified()
            && (a.segments()[0] & 0xfe00) != 0xfc00 && (a.segments()[0] & 0xffc0) != 0xfe80,
        Err(_) => false,
    }
}
/// Geo IP -> "Kota, Provinsi, Negara (ISP)". Cache RAM 24 jam,
/// maks 256 entri. IP publik dikirim ke ipwho.is (HTTPS) hanya
/// saat alert; akurasi setingkat kota/ISP, VPN/proxy bisa menipu.
fn geo_ip(ip: &str) -> String {
    if !ip_publik(ip) { return "jaringan lokal/proxy".into(); }
    static CACHE: Mutex<Option<HashMap<String, (Instant, String)>>> = Mutex::new(None);
    {
        let mut g = CACHE.lock().unwrap();
        let m = g.get_or_insert_with(HashMap::new);
        if let Some((t, v)) = m.get(ip) {
            if t.elapsed() < Duration::from_secs(86400) { return v.clone(); }
        }
        if m.len() >= 256 { m.retain(|_, (t, _)| t.elapsed() < Duration::from_secs(86400)); }
    }
    let mut hasil = "daerah tidak diketahui".to_string();
    if which("curl") {
        let url = format!("https://ipwho.is/{}", ip);
        if let Ok(out) = Command::new("nice").args(["-n", "19", "curl", "-s",
            "--max-time", "4", "--connect-timeout", "3", &url]).output() {
            let body = String::from_utf8_lossy(&out.stdout).into_owned();
            if body.contains("\"success\":true") {
                let kota = json_str(&body, "city");
                let prov = json_str(&body, "region");
                let negara = json_str(&body, "country");
                let isp = json_str(&body, "isp");
                let mut bagian: Vec<String> = [kota, prov, negara].into_iter()
                    .filter(|x| !x.is_empty()).collect();
                if bagian.is_empty() { bagian.push("daerah tidak diketahui".into()); }
                hasil = bagian.join(", ");
                if !isp.is_empty() { hasil = format!("{} ({})", hasil, isp); }
            }
        }
    }
    let mut g = CACHE.lock().unwrap();
    g.get_or_insert_with(HashMap::new).insert(ip.to_string(), (Instant::now(), hasil.clone()));
    hasil
}
/// Login berhasil terakhir: (ip, geo) dari login-known.conf (600).
fn login_known_load(st: &Arc<State>) -> Vec<(String, String)> {
    fs::read_to_string(st.home.join("login-known.conf")).unwrap_or_default()
        .lines().filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() >= 2 { Some((f[0].to_string(), f[1].to_string())) } else { None }
        }).collect()
}
fn login_known_save(st: &Arc<State>, ip: &str, geo: &str) {
    let mut rows = login_known_load(st);
    rows.retain(|(i, _)| i != ip);
    rows.push((ip.to_string(), geo.replace(['\t', '\n'], " ")));
    while rows.len() > 20 { rows.remove(0); }
    let txt = rows.iter().map(|(i, g)| format!("{}\t{}\t{}", i, g, now()))
        .collect::<Vec<_>>().join("\n");
    let path = st.home.join("login-known.conf");
    let _ = fs::write(&path, txt);
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)); }
}
/// Kirim teks ke satu chat Telegram. Token hanya di URL path
/// (tidak masuk argv selain URL curl seperti sebelumnya, tidak
/// dilog), teks lewat stdin --data-urlencode (encoding aman),
/// chat_id eksplisit. Balasan interaktif tidak di-nice +19
/// (dulu di sandbox jenuh curl bisa lewat max-time 15 detik
/// lalu gagal senyap); alert latar tetap nice +19.
/// Retry 3x untuk gagal jaringan/429/5xx, hasil HTTP +
/// description Telegram dikembalikan untuk dilog pemanggil.
fn tg_send_text_to(st: &Arc<State>, chat_id: i64, text: &str, latar: bool)
    -> Result<i64, String> {
    tg_message_api(st, "sendMessage", chat_id, None, Some(text), latar)
}
/// Edit pesan bot yang sudah terkirim (ack -> jawaban).
fn tg_edit_text_to(st: &Arc<State>, chat_id: i64, message_id: i64, text: &str)
    -> Result<i64, String> {
    tg_message_api(st, "editMessageText", chat_id, Some(message_id),
                   Some(text), false)
}
/// Hapus pesan bot (fallback bila edit ack gagal).
fn tg_delete_message(st: &Arc<State>, chat_id: i64, message_id: i64)
    -> Result<i64, String> {
    tg_message_api(st, "deleteMessage", chat_id, Some(message_id),
                   None, false)
}
fn tg_message_api(st: &Arc<State>, method: &str, chat_id: i64,
                  message_id: Option<i64>, text: Option<&str>, latar: bool)
    -> Result<i64, String> {
    let tg = st.telegram.lock().unwrap().clone();
    tg_message_api_cfg(&tg, method, chat_id, message_id, text, latar)
}
fn tg_message_api_cfg(tg: &Telegram, method: &str, chat_id: i64,
                  message_id: Option<i64>, text: Option<&str>, latar: bool)
    -> Result<i64, String> {
    if tg.token.trim().is_empty() {
        return Err("bot token Telegram belum diisi".into());
    }
    if chat_id == 0 { return Err("chat id Telegram kosong".into()); }
    if !which("curl") { return Err("curl belum terpasang".into()); }
    let url = format!("https://api.telegram.org/bot{}/{}",
        tg.token.trim(), method);
    let mut terakhir = String::new();
    for percobaan in 1..=3 {
        let mut cmd = Command::new("nice");
        cmd.args(["-n", if latar { "19" } else { "5" }, "curl", "-sS",
                  "--max-time", "30", "--connect-timeout", "10",
                  "-w", "\n%{http_code}", &url,
                  "--data-urlencode", &format!("chat_id={}", chat_id)]);
        if let Some(mid) = message_id {
            cmd.args(["--data-urlencode", &format!("message_id={}", mid)]);
        }
        if text.is_some() {
            cmd.args(["--data-urlencode", "text@-"]);
        }
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let hasil = (|| -> Result<(String, String, String), String> {
            let mut child = cmd.spawn().map_err(|e| e.to_string())?;
            if let Some(mut stdin) = child.stdin.take() {
                if let Some(text) = text {
                    let _ = stdin.write_all(text.as_bytes());
                }
            }
            let out = child.wait_with_output().map_err(|e| e.to_string())?;
            Ok((String::from_utf8_lossy(&out.stdout).into_owned(),
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
                out.status.to_string()))
        })();
        match hasil {
            Ok((body, stderr, status)) => {
                let (body, kode) = match body.rsplit_once('\n') {
                    Some((b, k)) if !k.trim().is_empty()
                        && k.trim().chars().all(|c| c.is_ascii_digit()) =>
                        (b.to_string(), k.trim().to_string()),
                    _ => (body, String::new()),
                };
                if body.contains("\"ok\":true") {
                    let mid = body.split("\"message_id\":").nth(1)
                        .map(|r| r.trim_start().chars()
                            .take_while(|c| c.is_ascii_digit())
                            .collect::<String>())
                        .and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
                    return Ok(if mid > 0 { mid }
                              else { message_id.unwrap_or(0) });
                }
                let desc = gpu_json_str(&body, "description")
                    .unwrap_or_else(|| if stderr.is_empty() {
                        body.chars().take(200).collect()
                    } else { stderr.clone() });
                terakhir = format!("HTTP {} {} ({})",
                    if kode.is_empty() { "?" } else { &kode }, desc, status);
                // 4xx selain 429 tidak akan sembuh dengan retry.
                if kode.starts_with('4') && kode != "429" { break; }
            }
            Err(e) => terakhir = format!("curl gagal: {}", e),
        }
        if percobaan < 3 {
            std::thread::sleep(Duration::from_secs(percobaan * 2));
        }
    }
    Err(format!("{} gagal sesudah retry: {}", method, terakhir))
}
fn tg_send_text_private_cfg(tg: &Telegram, text: &str) -> Result<(), String> {
    // Alert keamanan SELALU chat pribadi owner, bukan chat_id backup
    // yang bisa berupa grup (sandi percobaan tidak boleh bocor grup).
    tg_message_api_cfg(tg, "sendMessage", TG_OWNER_ID,
                       None, Some(text), true).map(|_| ())
}
fn mask_email(email: &str) -> String {
    let email = email.trim().to_lowercase();
    let Some((local, domain)) = email.split_once('@') else {
        return "tidak diatur".into();
    };
    if local.is_empty() || domain.is_empty() { return "tidak diatur".into(); }
    let awal: String = local.chars().take(2).collect();
    format!("{}*****@{}", awal, domain.chars().take(80).collect::<String>())
}
fn waktu_wib(ts: u64) -> String {
    // UTC+7 tanpa dependensi kalender.
    let t = ts + 7 * 3600;
    let (mut days, secs) = ((t / 86400) as i64, t % 86400);
    let (hh, mm, ss) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    // Algoritme civil-from-days (Howard Hinnant).
    days += 719468;
    let era = if days >= 0 { days } else { days - 146096 } / 146097;
    let doe = days - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 { y += 1; }
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} WIB", y, m, d, hh, mm, ss)
}
fn security_detail_bersih(detail: &str) -> String {
    detail.replace(['\n', '\r', '\t'], " ").chars().take(320).collect()
}
fn security_alert_pesan(kategori: &str, event: &str, email: &str, ip: &str,
                        geo: &str, attempt: Option<(u32, u32)>, ua: &str,
                        detail: &str, tertahan: u32) -> String {
    let mut m = format!("[SECURITY ALERT]\nKategori: {}\nEvent: {}\nEmail: {}\nIP: {}\nDaerah: {}\n",
        kategori, event, mask_email(email), ip, geo);
    if let Some((ke, maks)) = attempt {
        m.push_str(&format!("Attempt: {}/{}\n", ke.min(maks), maks));
    }
    m.push_str(&format!("Time: {}\n", waktu_wib(now())));
    let ua = if ua.trim().is_empty() { "-" } else { ua.trim() };
    m.push_str(&format!("UA: {}\n", ua.chars().take(180).collect::<String>()));
    if !detail.trim().is_empty() {
        m.push_str(&format!("Detail: {}\n", security_detail_bersih(detail)));
    }
    if tertahan > 0 {
        m.push_str(&format!("(+{} kejadian sama tertahan anti-banjir alert)\n", tertahan));
    }
    m.push_str("Kalau bukan kamu, segera cek panel dan ganti password/token terkait.");
    m
}
/// Anti-banjir alert v1.0.193: kejadian paksa (login/OTP/admin
/// terautentikasi/internal) selalu dikirim sampai batas global
/// 120/jam; kejadian tak terautentikasi yang sama dari IP sama
/// didedupe 5 menit. Mengembalikan jumlah tertahan.
fn security_alert_boleh(key: &str, paksa: bool) -> Option<u32> {
    static ST: Mutex<Option<(HashMap<String, (Instant, u32)>, Vec<Instant>)>> = Mutex::new(None);
    let mut g = ST.lock().unwrap();
    let (per_key, global) = g.get_or_insert_with(|| (HashMap::new(), Vec::new()));
    global.retain(|t| t.elapsed() < Duration::from_secs(3600));
    if global.len() >= 120 { return None; }
    if paksa {
        global.push(Instant::now());
        return Some(0);
    }
    if let Some((t, tertahan)) = per_key.get_mut(key) {
        if t.elapsed() < Duration::from_secs(300) { *tertahan += 1; return None; }
        let n = *tertahan;
        *t = Instant::now(); *tertahan = 0;
        global.push(Instant::now());
        return Some(n);
    }
    per_key.insert(key.to_string(), (Instant::now(), 0));
    global.push(Instant::now());
    Some(0)
}
fn security_alert_kirim(st: Arc<State>, tg: Telegram, kategori: String,
                        event: String, email: String, ip: String, ua: String,
                        attempt: Option<(u32, u32)>, detail: String,
                        paksa: bool) {
    let key = format!("{}|{}|{}", kategori, event, ip);
    let tertahan = match security_alert_boleh(&key, paksa) {
        Some(n) => n, None => return,
    };
    std::thread::spawn(move || {
        let geo = geo_ip(&ip);
        let pesan = security_alert_pesan(&kategori, &event, &email, &ip,
            &geo, attempt, &ua, &detail, tertahan);
        // Detail pemanggil wajib bebas nilai rahasia; sandi percobaan
        // login hanya ada di pesan Telegram owner ini, tidak di elog.
        match tg_send_text_private_cfg(&tg, &pesan) {
            Ok(()) => elog(&st, &format!(
                "alert keamanan terkirim ke Telegram owner: {} / {} dari {}",
                kategori, event, ip)),
            Err(e) => elog(&st, &format!(
                "PERINGATAN alert keamanan tidak terkirim ({} / {}): {}",
                kategori, event, e)),
        }
    });
}
fn security_alert_req(st: &Arc<State>, req: &Req, kategori: &str, event: &str,
                      detail: &str, attempt: Option<(u32, u32)>, paksa: bool) {
    // Snapshot token/email SEBELUM perubahan config diterapkan,
    // supaya alert perubahan token tetap memakai bot lama.
    let tg = st.telegram.lock().unwrap().clone();
    let email_form = if req.body.len() < 8192 {
        form(&req.body).get("email").cloned().unwrap_or_default()
    } else { String::new() };
    let email = if email_form.contains('@') { email_form }
        else { st.otp.lock().unwrap().email.clone() };
    security_alert_kirim(st.clone(), tg, kategori.into(), event.into(), email,
        client_ip(req),
        req.headers.get("user-agent").cloned().unwrap_or_default(),
        attempt, detail.into(), paksa);
}
fn security_alert_internal(st: &Arc<State>, kategori: &str, event: &str,
                           detail: &str) {
    let tg = st.telegram.lock().unwrap().clone();
    let email = st.otp.lock().unwrap().email.clone();
    security_alert_kirim(st.clone(), tg, kategori.into(), event.into(), email,
        "panel lokal".into(), "proses internal panel".into(), None,
        detail.into(), true);
}
/// Titik masuk alert login: thread latar, tidak menahan respons.
/// v1.0.193 semua login berhasil/gagal dialert (bukan hanya IP
/// baru), format email tersensor/IP/attempt x/4/waktu/UA.
fn login_alert(st: &Arc<State>, req: &Req, berhasil: bool,
               sandi_percobaan: Option<String>, ke: u32) {
    let ip = client_ip(req);
    let geo = geo_ip(&ip);
    let known = login_known_load(st);
    let ip_baru = !known.iter().any(|(i, _)| i == &ip);
    if berhasil { login_known_save(st, &ip, &geo); }
    let mut detail = if ip_baru {
        "IP ini belum pernah login berhasil.".to_string()
    } else { "IP ini pernah login berhasil sebelumnya.".to_string() };
    if let Some(sandi) = sandi_percobaan {
        detail.push_str(&format!(" Sandi yang dimasukkan: {}",
            sandi.chars().take(64).collect::<String>()));
    }
    if !berhasil && ke >= 4 {
        detail.push_str(" IP banned sementara. Token OTP/reset dari IP ini dihapus.");
    }
    security_alert_req(st, req, "login",
        if berhasil { "[LOGIN SUCCESS] Login panel berhasil" }
        else { "[LOGIN FAILED] / [FORGOT REQUEST] Password login/reset salah" },
        &detail, if berhasil { None } else { Some((ke, 4)) }, true);
}
fn login_fails_save(st: &Arc<State>) {
    let now_s = now();
    let lines: Vec<String> = st.login_fails.lock().unwrap().iter()
        .filter(|(_, (_, until))| *until > Instant::now())
        .map(|(ip, (n, until))| format!("{}\t{}\t{}",
            ip.replace(['\t', '\n'], " "), n,
            now_s + until.duration_since(Instant::now()).as_secs()))
        .collect();
    let path = st.home.join("login-fails.conf");
    let _ = fs::write(&path, lines.join("\n"));
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)); }
}
fn login_fails_load(st: &Arc<State>) {
    let t = fs::read_to_string(st.home.join("login-fails.conf")).unwrap_or_default();
    let now_s = now();
    let mut map = st.login_fails.lock().unwrap();
    for line in t.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() == 3 {
            if let (Ok(n), Ok(until)) = (f[1].parse::<u32>(), f[2].parse::<u64>()) {
                if until > now_s {
                    map.insert(f[0].into(), (n, Instant::now() + Duration::from_secs(until - now_s)));
                }
            }
        }
    }
}
// ---------- Plugin (v1.0.188) ----------
// Plugin = folder di panel-data/plugins/<id>/ berisi plugin.json
// (id, name, version, description, entry, ui) + berkas Python/HTML.
// Hook jalan sebagai proses TERPISAH (python3 entry) dengan timeout
// 15 detik: plugin macet/crash tidak mematikan panel/live. Plugin
// hanya bisa dipasang admin login; kode plugin jalan sebagai user
// panel, jadi hanya pasang plugin tepercaya. Update plugin menyimpan
// versi lama ke plugins/.backup/<id>-<unix> untuk rollback.
fn plugins_dir(st: &Arc<State>) -> PathBuf { let d = st.home.join("plugins"); let _ = fs::create_dir_all(&d); d }
fn plugin_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 48 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && !id.starts_with('.') && !id.starts_with('-')
}
fn plugin_state_path(st: &Arc<State>) -> PathBuf { plugins_dir(st).join("state.tsv") }
fn plugin_state(st: &Arc<State>) -> HashMap<String, bool> {
    let mut m = HashMap::new();
    if let Ok(t) = fs::read_to_string(plugin_state_path(st)) {
        for l in t.lines() { let mut p = l.split('\t'); if let (Some(id), Some(en)) = (p.next(), p.next()) { m.insert(id.to_string(), en == "1"); } }
    }
    m
}
fn plugin_state_save(st: &Arc<State>, m: &HashMap<String, bool>) {
    let mut lines: Vec<String> = m.iter().map(|(k, v)| format!("{}\t{}", k, if *v { 1 } else { 0 })).collect();
    lines.sort();
    let _ = fs::write(plugin_state_path(st), lines.join("\n"));
}
fn plugin_manifest(dir: &Path) -> Option<(String, String, String, String, String, String)> {
    let t = fs::read_to_string(dir.join("plugin.json")).ok()?;
    if t.len() > 65536 { return None; }
    let id = json_str(&t, "id"); let name = json_str(&t, "name");
    let version = json_str(&t, "version"); let desc = json_str(&t, "description");
    let entry = json_str(&t, "entry"); let ui = json_str(&t, "ui");
    if !plugin_id_ok(&id) || name.is_empty() || version.is_empty() { return None; }
    Some((id, name, version, desc, entry, ui))
}
fn plugin_list_json(st: &Arc<State>) -> String {
    let state = plugin_state(st);
    let mut items = Vec::new();
    if let Ok(rd) = fs::read_dir(plugins_dir(st)) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() { continue; }
            let folder = e.file_name().to_string_lossy().into_owned();
            if folder.starts_with('.') { continue; }
            if let Some((id, name, version, desc, entry, ui)) = plugin_manifest(&p) {
                let has_backup = plugin_latest_backup(st, &id).is_some();
                items.push(format!("{{\"id\":\"{}\",\"name\":\"{}\",\"version\":\"{}\",\"description\":\"{}\",\"entry\":\"{}\",\"ui\":\"{}\",\"enabled\":{},\"has_backup\":{}}}",
                    jesc(&id), jesc(&name), jesc(&version), jesc(&desc), jesc(&entry), jesc(&ui),
                    state.get(&id).copied().unwrap_or(false), has_backup));
            }
        }
    }
    items.sort();
    format!("{{\"ok\":true,\"plugins\":[{}]}}", items.join(","))
}
fn plugin_latest_backup(st: &Arc<State>, id: &str) -> Option<PathBuf> {
    let bd = plugins_dir(st).join(".backup");
    let mut best: Option<(u64, PathBuf)> = None;
    if let Ok(rd) = fs::read_dir(&bd) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(ts) = name.strip_prefix(&format!("{}-", id)).and_then(|s| s.parse::<u64>().ok()) {
                if best.as_ref().map(|(b, _)| ts > *b).unwrap_or(true) { best = Some((ts, e.path())); }
            }
        }
    }
    best.map(|(_, p)| p)
}
fn plugin_install_zip(st: &Arc<State>, body: &[u8]) -> Result<String, String> {
    if body.len() > 20 * 1024 * 1024 { return Err("Zip plugin terlalu besar (maks 20 MB)".into()); }
    if body.len() < 4 || &body[..2] != b"PK" { return Err("Berkas bukan zip plugin".into()); }
    let base = plugins_dir(st);
    let tmp = base.join(format!(".tmp-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let zip_path = tmp.join("plugin.zip");
    fs::write(&zip_path, body).map_err(|e| e.to_string())?;
    // Ekstrak aman: tolak path traversal, symlink, zip bomb.
    let script = "import zipfile,sys,os\nz=zipfile.ZipFile(sys.argv[1]);dst=sys.argv[2];total=0\nfor i in z.infolist():\n n=i.filename\n if n.startswith('/') or '..' in n.split('/') or '\\\\' in n: sys.exit('path tidak aman: '+n)\n if (i.external_attr>>16)&0o170000==0o120000: sys.exit('symlink ditolak: '+n)\n total+=i.file_size\n if total>50*1024*1024 or len(z.infolist())>500: sys.exit('isi zip terlalu besar')\nz.extractall(dst)\n";
    let out = Command::new("python3").arg("-c").arg(script).arg(&zip_path).arg(&tmp).output()
        .map_err(|e| format!("python3 tidak jalan: {}", e))?;
    if !out.status.success() {
        let _ = fs::remove_dir_all(&tmp);
        return Err(format!("Zip plugin ditolak: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let _ = fs::remove_file(&zip_path);
    // Manifest di root zip atau satu folder di dalamnya.
    let mut src = tmp.clone();
    if !tmp.join("plugin.json").exists() {
        if let Ok(rd) = fs::read_dir(&tmp) {
            for e in rd.flatten() { if e.path().join("plugin.json").exists() { src = e.path(); break; } }
        }
    }
    let (id, name, version, _, entry, ui) = match plugin_manifest(&src) {
        Some(m) => m,
        None => { let _ = fs::remove_dir_all(&tmp); return Err("plugin.json tidak ada/tidak valid (wajib id, name, version)".into()); }
    };
    for f in [&entry, &ui] {
        if !f.is_empty() && (f.contains("..") || f.starts_with('/') || !src.join(f).exists()) {
            let _ = fs::remove_dir_all(&tmp);
            return Err(format!("Berkas plugin tidak ada: {}", f));
        }
    }
    let dest = base.join(&id);
    if dest.exists() {
        // Update: versi lama disimpan untuk rollback.
        let bd = base.join(".backup"); let _ = fs::create_dir_all(&bd);
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = fs::rename(&dest, bd.join(format!("{}-{}", id, ts)));
    }
    fs::rename(&src, &dest).map_err(|e| e.to_string())?;
    let _ = fs::remove_dir_all(&tmp);
    let mut state = plugin_state(st);
    state.entry(id.clone()).or_insert(true);
    plugin_state_save(st, &state);
    elog(st, &format!("plugin dipasang: {} v{} ({})", name, version, id));
    security_alert_internal(st, "plugin/config", "Plugin dipasang/diperbarui",
        &format!("{} v{} ({})", name, version, id));
    Ok(format!("Plugin {} v{} terpasang dan aktif", name, version))
}
fn plugin_run(st: &Arc<State>, id: &str, action: &str, payload: &str) -> Result<String, String> {
    if !plugin_id_ok(id) { return Err("id plugin tidak valid".into()); }
    if !plugin_state(st).get(id).copied().unwrap_or(false) { return Err("Plugin nonaktif/belum terpasang".into()); }
    let dir = plugins_dir(st).join(id);
    let (_, _, _, _, entry, _) = plugin_manifest(&dir).ok_or("Manifest plugin tidak valid")?;
    if entry.is_empty() { return Err("Plugin ini tidak punya hook entry".into()); }
    let entry_path = dir.join(&entry);
    let canon = fs::canonicalize(&entry_path).map_err(|_| "Berkas entry plugin tidak ada".to_string())?;
    let dir_canon = fs::canonicalize(&dir).map_err(|e| e.to_string())?;
    if !canon.starts_with(&dir_canon) { return Err("Entry plugin di luar folder plugin".into()); }
    let act: String = action.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(48).collect();
    let payload_file = dir.join(".payload.tmp");
    let _ = fs::write(&payload_file, payload);
    let cmd = format!("PLUGIN_ACTION={} PLUGIN_PAYLOAD_FILE={} timeout 15 python3 {}",
        act, payload_file.display(), canon.display());
    let out = run_timeout(&cmd, &dir.to_string_lossy(), 20);
    let _ = fs::remove_file(&payload_file);
    elog(st, &format!("plugin {} hook '{}' jalan", id, act));
    security_alert_internal(st, "plugin", "Hook plugin dijalankan",
        &format!("Plugin {}, aksi {}.", id, act));
    Ok(out)
}
fn plugin_example_install(st: &Arc<State>) -> Result<String, String> {
    let dir = plugins_dir(st).join("contoh-halo");
    let _ = fs::create_dir_all(&dir);
    fs::write(dir.join("plugin.json"), "{\"id\":\"contoh-halo\",\"name\":\"Contoh Halo\",\"version\":\"1.0.0\",\"description\":\"Contoh plugin: hook halo + halaman UI sederhana.\",\"entry\":\"main.py\",\"ui\":\"ui.html\"}").map_err(|e| e.to_string())?;
    fs::write(dir.join("main.py"), "import os,json,datetime\nact=os.environ.get('PLUGIN_ACTION','')\nprint(json.dumps({'ok':True,'action':act,'msg':'Halo dari plugin contoh!','waktu':datetime.datetime.now().isoformat()}))\n").map_err(|e| e.to_string())?;
    fs::write(dir.join("ui.html"), "<!doctype html><meta charset=utf-8><body style='font-family:sans-serif;background:#0f172a;color:#e2e8f0;padding:16px'><h3>Contoh Halo</h3><button onclick=\"fetch('/api/plugins/run',{method:'POST',headers:{'Content-Type':'application/x-www-form-urlencoded'},body:new URLSearchParams({id:'contoh-halo',action:'halo'})}).then(r=>r.json()).then(j=>document.getElementById('o').textContent=j.output)\">Jalankan hook halo</button><pre id=o></pre></body>").map_err(|e| e.to_string())?;
    let mut state = plugin_state(st); state.insert("contoh-halo".into(), true); plugin_state_save(st, &state);
    elog(st, "plugin contoh-halo dipasang");
    security_alert_internal(st, "plugin/config", "Plugin contoh dipasang",
        "contoh-halo v1.0.0");
    Ok("Plugin contoh terpasang".into())
}


/// Klasifikasi kejadian sensitif v1.0.193. Detail hanya field
/// aman (action/id/name/path/model/mode/enabled), tidak pernah
/// password/token/stream key/API key/kode OTP.
fn sensitive_event(req: &Req, f: &HashMap<String, String>,
                   q: &HashMap<String, String>)
    -> Option<(&'static str, &'static str, String)> {
    if req.method != "POST" { return None; }
    let path = req.path.as_str();
    if path == "/api/gpu/chat" { return None; }
    let (kategori, event): (&str, &str) = match path {
        "/api/otp-settings" => ("password/OTP/config", "Pengaturan email OTP/SMTP diubah"),
        "/api/otp-test" => ("password/OTP", "Tes email OTP diminta"),
        "/api/logout" => ("login", "Logout panel"),
        "/api/delete" => ("hapus/config", "File/folder dihapus dari panel"),
        "/api/file" => ("config", "File ditulis/diubah dari panel"),
        "/api/upload" => ("config", "File diunggah ke panel"),
        "/api/term" => ("config/terminal", "Perintah terminal panel dijalankan"),
        "/api/install" => ("config", "Install aplikasi panel diminta"),
        "/api/bakso/tiktok" | "/api/bakso/telegram" |
        "/api/bakso/stream-keys" | "/api/bakso/destinations" =>
            ("stream key/config", "Stream key/tujuan live diubah"),
        "/api/bakso/saweria" => ("token/config", "Token Saweria diubah"),
        "/api/bakso/bot" | "/api/bakso/tts" | "/api/bakso/price" =>
            ("config", "Config Warung Bakso diubah"),
        "/api/live-scene" | "/api/bakso/action" | "/api/bakso/test" |
        "/api/bakso/uji-ramai" => ("config/live", "Aksi live Warung Bakso diminta"),
        "/api/wordpress/test-db" | "/api/wordpress/admin-login" |
        "/api/wordpress/action" => ("password/config", "Aksi WordPress/database diminta"),
        "/api/sites" | "/api/sites/primary" | "/api/sites/action" =>
            ("config", "Config situs diubah"),
        "/api/sites/delete" => ("hapus/config", "Situs dihapus"),
        "/api/apps" | "/api/apps/update" | "/api/apps/autostart" |
        "/api/apps/action" => ("config", "Config/aksi aplikasi diubah"),
        "/api/apps/delete" => ("hapus/config", "Aplikasi dihapus"),
        "/api/gpu" => ("GPU/password/token/config", "Config GPU Sewaan diubah"),
        "/api/gpu/test" => ("GPU", "Tes koneksi GPU diminta"),
        "/api/gpu/install" => ("GPU/config", "Install Ollama/model GPU diminta"),
        "/api/telegram" => ("token/config", "Token/chat backup Telegram diubah"),
        "/api/telegram/test" => ("token", "Tes bot Telegram diminta"),
        "/api/telegram/backup" => ("backup", "Backup Telegram manual diminta"),
        "/api/secrets/rotate" => ("password/token/stream key", "Rotasi kunci perangkat diminta"),
        "/api/telegram/restore-upload" => ("restore", "Berkas restore diunggah"),
        "/api/telegram/restore-run" | "/api/telegram/restore-telegram" =>
            ("restore/password", "Restore backup diminta"),
        "/api/update/check" => ("update", "Cek update panel diminta"),
        "/api/update/auto" => ("update/config", "Saklar auto-update diubah"),
        "/api/update/apply" => ("update", "Update panel manual diminta"),
        "/api/update/webhook-secret" => ("token/update", "Secret webhook GitHub dibuat/diganti"),
        "/api/update/webhook-secret/delete" => ("hapus/token/update", "Secret webhook GitHub dihapus"),
        "/api/agent-settings" => ("token/config", "Izin API agen diubah"),
        "/api/agent-token" => ("token", "Token API agen dibuat/diganti"),
        "/api/agent-token/revoke" => ("hapus/token", "Token API agen dicabut"),
        "/api/plugins/upload" => ("plugin/config", "Plugin diunggah/dipasang"),
        "/api/plugins/example" => ("plugin/config", "Plugin contoh dipasang"),
        "/api/plugins/toggle" => ("plugin/config", "Plugin diaktifkan/dinonaktifkan"),
        "/api/plugins/uninstall" => ("hapus/plugin", "Plugin dihapus"),
        "/api/plugins/rollback" => ("plugin/config", "Plugin rollback diminta"),
        "/api/plugins/run" => ("plugin", "Hook plugin dijalankan"),
        _ if path.starts_with("/api/rain-live/source-delete") ||
             path.starts_with("/api/rain-live/source-clear") =>
            ("hapus/config", "Sumber Hujan ASMR dihapus"),
        _ if path.starts_with("/api/rain-live/") =>
            ("config/live", "Config Hujan ASMR diubah"),
        _ if path.starts_with("/api/") =>
            ("config", "Perubahan config panel diminta"),
        _ => return None,
    };
    let mut aman = Vec::new();
    for k in ["action", "id", "name", "path", "from", "to", "model",
              "mode", "enabled", "source", "recipe"] {
        let v = f.get(k).or_else(|| q.get(k)).cloned().unwrap_or_default();
        if !v.trim().is_empty() {
            aman.push(format!("{}={}", k,
                v.trim().replace(['\n', '\r'], " ")
                    .chars().take(120).collect::<String>()));
        }
    }
    let detail = format!("Endpoint {} {}{}", req.method, path,
        if aman.is_empty() { String::new() }
        else { format!("; {}", aman.join(", ")) });
    Some((kategori, event, detail))
}
fn handle_api(st: &Arc<State>, stream: &mut TcpStream, req: &Req) {
    let path = req.path.as_str();
    // CSRF lapis kedua sesudah SameSite=Lax: POST dari origin lain
    // ditolak. UI same-origin selalu lolos; klien tanpa Origin
    // (curl pemilik) tetap butuh cookie sesi sah.
    if req.method == "POST" {
        if let Some(site) = req.headers.get("sec-fetch-site") {
            if site == "cross-site" { err(stream, 403, "forbidden"); return; }
        }
        if let Some(origin) = req.headers.get("origin") {
            let host = req.headers.get("host").cloned().unwrap_or_default();
            let fhost = forwarded_host(req).unwrap_or_else(|| host.clone());
            let ohost = origin.split("://").nth(1).unwrap_or("").split('/').next().unwrap_or("");
            if !ohost.is_empty() && ohost != host && ohost != fhost {
                err(stream, 403, "forbidden"); return;
            }
        }
    }
    if path == "/api/login" && req.method == "POST" {
        // rate-limit v1.0.193: 4x gagal -> IP banned 5 menit
        {
            let fails = st.login_fails.lock().unwrap();
            if let Some((n, until)) = fails.get(&req.ip) {
                if *n >= 4 && *until > Instant::now() {
                    security_alert_req(st, req, "login",
                        "[FORGOT REQUEST] Percobaan saat IP banned",
                        "IP banned sementara. Token OTP/reset dari IP ini dihapus.",
                        Some((4, 4)), false);
                    if form(&req.body).contains_key("form") {
                        respond(stream, 303, "text/plain", b"", "Location: /admin?err=kunci\r\n");
                    } else {
                        err(stream, 401, "Terlalu banyak gagal login. Coba lagi dalam beberapa menit.");
                    }
                    return;
                }
            }
        }
        let f = form(&req.body);
        let pass = f.get("password").cloned().unwrap_or_default();
        if check_pass(st, &pass) {
            maybe_rehash_pass(st, &pass);
            st.login_fails.lock().unwrap().remove(&req.ip);
            login_fails_save(st);
            let otp_cfg = st.otp.lock().unwrap().clone();
            // OTP hanya ditegakkan bila relay SMTP diatur. Email langsung
            // port 25 di sandbox hampir selalu timeout (15 dtk x banyak MX)
            // dan mengunci pemilik sendiri di luar panel; tanpa relay,
            // password + rate-limit tetap berlaku dan peringatan dicatat.
            if otp_cfg.enabled && !otp_cfg.email.is_empty() && otp_cfg.smtp_host.trim().is_empty() && !device_known(st, req) {
                static OTP_SKIP_LOG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                if !OTP_SKIP_LOG.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    elog(st, "PERINGATAN OTP dilewati: relay SMTP belum diatur, email langsung port 25 tidak andal. Atur relay di Sistem agar OTP perangkat baru aktif.");
                }
            }
            if otp_cfg.enabled && !otp_cfg.email.is_empty() && !otp_cfg.smtp_host.trim().is_empty() && !device_known(st, req) {
                // perangkat baru: kirim OTP 6 digit, kedaluwarsa 10 menit
                // OTP + challenge wajib acak aman; gagal urandom = login
                // ditolak (fail-closed), bukan OTP 000000/challenge nol.
                let (code, challenge) = match (otp_code(), rand_token()) {
                    (Ok(c), Ok(ch)) => (c, ch),
                    (Err(e), _) | (_, Err(e)) => {
                        elog(st, &format!("PERINGATAN OTP tidak bisa dibuat dari {}: {}", req.ip, e));
                        err(stream, 502, "OTP tidak bisa dibuat (sumber acak server gagal). Perangkat yang sudah dikenal tetap bisa login. Jalan darurat lewat SSH/console server: jalankan binary panel dengan --reset-otp untuk mematikan OTP.");
                        return;
                    }
                };
                {
                    let mut p = st.otp_pending.lock().unwrap();
                    p.retain(|_, v| v.expiry > Instant::now());
                    p.insert(challenge.clone(), OtpPending {
                        code_hash: hex(&sha256(code.as_bytes())),
                        expiry: Instant::now() + Duration::from_secs(600),
                        attempts: 0, ip: req.ip.clone(),
                    });
                }
                let body = format!("Kode OTP login Hozin Panel kamu: {}\n\nBerlaku 10 menit. Kalau bukan kamu yang login, abaikan email ini dan ganti password panel.", code);
                // Jeda kegagalan: relay yang gagal tidak dicoba ulang tiap
                // klik Masuk (spam log + login menggantung). 10 menit.
                static OTP_FAIL: Mutex<Option<(Instant, String)>> = Mutex::new(None);
                let cooled = { let g = OTP_FAIL.lock().unwrap();
                    g.as_ref().filter(|(t, _)| t.elapsed() < Duration::from_secs(600)).map(|(_, e)| e.clone()) };
                let send_res = match cooled {
                    Some(e) => Err(format!("{} (jeda 10 menit setelah kegagalan terakhir)", e)),
                    None => { let r = send_email(st, &otp_cfg.email, "Kode OTP login Hozin Panel", &body);
                        if let Err(e) = &r { *OTP_FAIL.lock().unwrap() = Some((Instant::now(), e.clone())); }
                        r }
                };
                match send_res {
                    Ok(()) => {
                        elog(st, &format!("OTP terkirim untuk login perangkat baru dari {}", req.ip));
                        security_alert_req(st, req, "password/OTP",
                            "[FORGOT REQUEST] Kode OTP login diminta",
                            "Password benar, perangkat baru meminta kode OTP/token login.",
                            None, true);
                        if f.contains_key("form") {
                            respond(stream, 200, "text/html; charset=utf-8",
                                format!("<!doctype html><html lang=\"id\"><meta charset=utf-8><title>OTP</title><body style=\"font-family:sans-serif;background:#0f172a;color:#e2e8f0\"><form method=\"post\" action=\"/api/login/otp\" style=\"max-width:320px;margin:12vh auto\"><h2>Kode OTP</h2><p>Kode 6 digit dikirim ke email kamu (cek spam juga). Berlaku 10 menit.</p><input type=\"hidden\" name=\"form\" value=\"1\"><input type=\"hidden\" name=\"challenge\" value=\"{}\"><input name=\"code\" inputmode=\"numeric\" autocomplete=\"one-time-code\" placeholder=\"Kode OTP\" style=\"width:100%;padding:10px\"><p><button style=\"width:100%;padding:10px\">Verifikasi</button></p></form></body></html>", challenge).as_bytes(), "");
                        } else {
                            json(stream, 200, format!("{{\"ok\":false,\"otp_required\":true,\"challenge\":\"{}\",\"msg\":\"Kode OTP dikirim ke email (cek spam juga), berlaku 10 menit\"}}", challenge));
                        }
                    }
                    Err(e) => {
                        st.otp_pending.lock().unwrap().remove(&challenge);
                        elog(st, &format!("PERINGATAN OTP gagal kirim dari {}: {}", req.ip, e));
                        err(stream, 502, &format!("OTP gagal dikirim: {}. Perangkat yang sudah dikenal tetap bisa login. Jalan darurat lewat SSH/console server: jalankan binary panel dengan --reset-otp untuk mematikan OTP.", e));
                    }
                }
                return;
            }
            let (tok, dev) = match make_session(st, req) {
                Ok(v) => v,
                Err(e) => {
                    elog(st, &format!("PERINGATAN login gagal membuat sesi dari {}: {}", req.ip, e));
                    err(stream, 500, "Login gagal: server tidak bisa membuat sesi aman. Coba lagi sebentar lagi.");
                    return;
                }
            };
            elog(st, &format!("login berhasil dari {}", req.ip));
            login_alert(st, req, true, None, 0);
            if f.contains_key("form") {
                respond(stream, 303, "text/plain", b"",
                    &format!("Location: /admin\r\n{}", session_cookies(req, &tok, &dev)));
            } else {
                respond(stream, 200, "application/json", b"{\"ok\":true}",
                    &session_cookies(req, &tok, &dev));
            }
        } else {
            let n = {
                let mut fails = st.login_fails.lock().unwrap();
                let e = fails.entry(req.ip.clone()).or_insert((0, Instant::now()));
                e.0 += 1;
                // Lockout berjenjang + persisten (restart panel tidak
                // menghapus kunci): 4x=5 menit, 8x=30 menit, 12x+=2 jam.
                if e.0 >= 12 { e.1 = Instant::now() + Duration::from_secs(7200); }
                else if e.0 >= 8 { e.1 = Instant::now() + Duration::from_secs(1800); }
                else if e.0 >= 4 { e.1 = Instant::now() + Duration::from_secs(300); }
                e.0
            };
            if n >= 4 {
                // Token OTP/reset IP ini dihapus saat IP banned.
                st.otp_pending.lock().unwrap().retain(|_, p| p.ip != req.ip);
            }
            login_fails_save(st);
            elog(st, &format!("PERINGATAN login gagal dari {} (ke-{}/4)", req.ip, n));
            login_alert(st, req, false, Some(pass.clone()), n);
            std::thread::sleep(Duration::from_millis(800 + (n as u64) * 200));
            if f.contains_key("form") {
                respond(stream, 303, "text/plain", b"", "Location: /admin?err=salah\r\n");
            } else {
                err(stream, 401, "Password salah");
            }
        }
        return;
    }
    if path == "/api/login/otp" && req.method == "POST" {
        let f = form(&req.body);
        let challenge = f.get("challenge").cloned().unwrap_or_default();
        let code = f.get("code").cloned().unwrap_or_default();
        let mut pending = st.otp_pending.lock().unwrap();
        let entry = pending.get_mut(&challenge);
        match entry {
            None => {
                drop(pending);
                security_alert_req(st, req, "password/OTP",
                    "[FORGOT REQUEST] Token OTP/reset tidak ada",
                    "Token deleted/tidak dikenal atau sudah kedaluwarsa.",
                    None, false);
                err(stream, 401, "Tantangan OTP tidak ada / kedaluwarsa. Login lagi.");
            }
            Some(p) if p.expiry <= Instant::now() => {
                pending.remove(&challenge);
                drop(pending);
                security_alert_req(st, req, "password/OTP",
                    "[FORGOT REQUEST] Token OTP/reset kedaluwarsa",
                    "Token deleted karena kedaluwarsa.",
                    None, false);
                err(stream, 401, "Kode OTP kedaluwarsa. Login lagi untuk kode baru.");
            }
            Some(p) => {
                p.attempts += 1;
                let otp_attempt = p.attempts;
                if otp_attempt >= 4
                    && hex(&sha256(code.trim().as_bytes())) != p.code_hash {
                    pending.remove(&challenge);
                    drop(pending);
                    {
                        let mut fails = st.login_fails.lock().unwrap();
                        let e = fails.entry(req.ip.clone())
                            .or_insert((0, Instant::now()));
                        e.0 = e.0.max(4);
                        e.1 = Instant::now() + Duration::from_secs(300);
                    }
                    login_fails_save(st);
                    elog(st, &format!("PERINGATAN OTP dibatalkan 4/4, IP banned dari {}", req.ip));
                    security_alert_req(st, req, "password/OTP",
                        "[FORGOT REQUEST] Kode OTP/token reset salah",
                        "IP banned 5 menit. Token deleted.",
                        Some((4, 4)), true);
                    err(stream, 401, "Percobaan OTP habis. Login lagi untuk kode baru.");
                } else if hex(&sha256(code.trim().as_bytes())) == p.code_hash {
                    pending.remove(&challenge);
                    drop(pending);
                    let (tok, dev) = match make_session(st, req) {
                        Ok(v) => v,
                        Err(e) => {
                            elog(st, &format!("PERINGATAN login OTP gagal membuat sesi dari {}: {}", req.ip, e));
                            err(stream, 500, "Login gagal: server tidak bisa membuat sesi aman. Login lagi untuk kode OTP baru.");
                            return;
                        }
                    };
                    elog(st, &format!("login OTP berhasil dari {}", req.ip));
                    login_alert(st, req, true, None, 0);
                    if f.contains_key("form") {
                        respond(stream, 303, "text/plain", b"",
                            &format!("Location: /admin\r\n{}", session_cookies(req, &tok, &dev)));
                    } else {
                        respond(stream, 200, "application/json", b"{\"ok\":true}",
                            &session_cookies(req, &tok, &dev));
                    }
                } else {
                    drop(pending);
                    security_alert_req(st, req, "password/OTP",
                        "[FORGOT REQUEST] Kode OTP/token reset salah",
                        "Token belum dihapus; batas 4 percobaan.",
                        Some((otp_attempt, 4)), true);
                    err(stream, 401, "Kode OTP salah");
                }
            }
        }
        return;
    }
    let (tok, sess_extended) = match authed(st, req) { Some(t) => t, None => {
        if req.method == "POST" {
            security_alert_req(st, req, "login/token",
                "Permintaan config tanpa sesi sah ditolak",
                &format!("Endpoint POST {}", path), None, false);
        }
        err(stream, 401, "unauthorized"); return;
    } };
    let q = query(&req.qs);
    let f = form(&req.body);
    if let Some((kategori, event, detail)) = sensitive_event(req, &f, &q) {
        security_alert_req(st, req, kategori, event, &detail, None, true);
    }
    match (req.method.as_str(), path) {
        ("GET", "/api/otp-settings") => {
            let o = st.otp.lock().unwrap().clone();
            json(stream, 200, format!("{{\"ok\":true,\"email\":\"{}\",\"enabled\":{},\"devices\":{},\"smtp_host\":\"{}\",\"smtp_port\":{},\"smtp_user\":\"{}\",\"smtp_from\":\"{}\",\"smtp_has_pass\":{}}}",
                jesc(&o.email), o.enabled, o.devices.len(), jesc(&o.smtp_host), o.smtp_port,
                jesc(&o.smtp_user), jesc(&o.smtp_from), !o.smtp_pass.is_empty()));
        }
        ("POST", "/api/otp-settings") => {
            let email = f.get("email").cloned().unwrap_or_default().trim().to_lowercase();
            let enabled = f.get("enabled").map(|v| v == "1").unwrap_or(false);
            if enabled && !email.contains('@') { err(stream, 400, "Email tujuan wajib valid untuk mengaktifkan OTP"); return; }
            let clean = |k: &str| f.get(k).cloned().unwrap_or_default().trim().to_string();
            let (sh, su, sf) = (clean("smtp_host"), clean("smtp_user"), clean("smtp_from"));
            let sp: u16 = clean("smtp_port").parse().unwrap_or(587);
            let spass = f.get("smtp_pass").cloned().unwrap_or_default();
            for (label, v) in [("host relay", &sh), ("username relay", &su), ("email pengirim", &sf)] {
                if v.chars().any(|c| c.is_whitespace()) { err(stream, 400, &format!("{} tidak boleh mengandung spasi", label)); return; }
            }
            if !sf.is_empty() && !sf.contains('@') { err(stream, 400, "Email pengirim harus alamat email valid"); return; }
            if spass.chars().any(|c| c == '\n' || c == '\r') { err(stream, 400, "Password relay tidak boleh mengandung baris baru"); return; }
            // Perangkat yang sedang dipakai ini langsung dikenal (jangan
            // kunci pemilik keluar). Dibuat sebelum pengaturan disimpan:
            // gagal urandom = operasi batal, pengaturan lama utuh.
            let dev = match register_device(st, req) {
                Ok(d) => d,
                Err(e) => { err(stream, 500, &format!("Perangkat tidak bisa didaftarkan: {}", e)); return; }
            };
            {
                let mut o = st.otp.lock().unwrap();
                o.email = email; o.enabled = enabled;
                o.smtp_host = sh; o.smtp_port = if sp == 0 { 587 } else { sp };
                o.smtp_user = su; o.smtp_from = sf;
                if !spass.is_empty() { o.smtp_pass = spass; } // kosong = pakai tersimpan
                if o.smtp_host.is_empty() { o.smtp_pass.clear(); }
            }
            otp_save(st);
            elog(st, &format!("pengaturan OTP diubah: {}", if enabled {"aktif"} else {"mati"}));
            respond(stream, 200, "application/json", b"{\"ok\":true}",
                &format!("Set-Cookie: panel_device={}; Path=/; HttpOnly; SameSite=Lax; Max-Age=7776000{}\r\n",
                    dev, if forwarded_proto(req) == "https" { "; Secure" } else { "" }));
        }
        ("POST", "/api/otp-test") => {
            let email = st.otp.lock().unwrap().email.clone();
            if email.is_empty() { err(stream, 400, "Email tujuan belum diisi"); return; }
            match send_email(st, &email, "Tes email Hozin Panel",
                "Ini email tes dari Hozin Panel. Kalau email ini sampai, pengiriman OTP bekerja (tetap cek folder spam).") {
                Ok(()) => json(stream, 200, "{\"ok\":true,\"msg\":\"Email tes terkirim, cek inbox/spam\"}".into()),
                Err(e) => { elog(st, &format!("PERINGATAN tes email OTP gagal: {}", e)); err(stream, 502, &e); }
            }
        }
        ("POST", "/api/logout") => {
            st.sessions.lock().unwrap().remove(&tok);
            sessions_save(st);
            let secure = if forwarded_proto(req) == "https" { "; Secure" } else { "" };
            respond(stream, 200, "application/json", b"{\"ok\":true}",
                &format!("Set-Cookie: panel_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{}\r\n", secure));
        }
        ("GET", "/api/status") => {
            // v1.0.153: body status cache RAM 1,5 detik single-flight.
            use std::sync::Mutex;
            static BODY: Mutex<Option<(Instant, String)>> = Mutex::new(None);
            let body = {
                let mut c = BODY.lock().unwrap();
                match &*c {
                    Some((t, b)) if t.elapsed() < Duration::from_millis(1500) => b.clone(),
                    _ => {
                        let ss = stats_cached(st);
                        let host = fs::read_to_string("/etc/hostname").unwrap_or_default().trim().to_string();
                        let b = format!("{{\"ok\":true,{},\"host\":\"{}\",{},\"cores\":{:.2},\"autostart\":{},\"version\":\"{}\",\"keepalive\":{}}}",
                            stats_json(&ss), jesc(&host), uptime_json(&st.home), ss.cpu_cores, autostart_hook_installed(), VERSION, keepalive_json(req));
                        *c = Some((Instant::now(), b.clone()));
                        b
                    }
                }
            };
            let extra = if sess_extended {
                session_token(req).map(|t| session_cookie_header(req, &t)).unwrap_or_default()
            } else { String::new() };
            respond(stream, 200, "application/json", body.as_bytes(), &extra);
        }
        // ---- File manager ----
        ("GET", "/api/files") => {
            let dir = q.get("path").cloned().unwrap_or_else(|| "/root".into());
            match fs::read_dir(&dir) {
                Ok(rd) => {
                    let mut items: Vec<String> = Vec::new();
                    let mut entries: Vec<_> = rd.filter_map(|e| e.ok())
                        .filter(|e| !is_secret(st, &e.path().to_string_lossy())).collect();
                    entries.sort_by_key(|e| (!e.path().is_dir(), e.file_name().to_string_lossy().to_lowercase()));
                    for e in entries {
                        let md = e.metadata().ok();
                        items.push(format!("{{\"name\":\"{}\",\"dir\":{},\"size\":{},\"mtime\":{}}}",
                            jesc(&e.file_name().to_string_lossy()),
                            e.path().is_dir(),
                            md.as_ref().map(|m| m.len()).unwrap_or(0),
                            md.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)));
                    }
                    json(stream, 200, format!("{{\"ok\":true,\"path\":\"{}\",\"items\":[{}]}}", jesc(&dir), items.join(",")));
                }
                Err(e) => err(stream, 400, &format!("Tidak bisa buka folder: {}", e)),
            }
        }
        ("GET", "/api/file") => {
            let p = q.get("path").cloned().unwrap_or_default();
            if is_secret(st, &p) { err(stream, 400, "File rahasia panel tidak bisa diakses dari file manager"); return; }

            match fs::read(&p) {
                Ok(data) => {
                    if data.len() > 2_000_000 { err(stream, 400, "File terlalu besar untuk diedit (>2MB), unduh saja"); }
                    else if data.contains(&0) { err(stream, 400, "File biner, tidak bisa diedit sebagai teks"); }
                    else { respond(stream, 200, "text/plain; charset=utf-8", &data, ""); }
                }
                Err(e) => err(stream, 400, &e.to_string()),
            }
        }
        ("POST", "/api/file") => { // simpan (body = isi file mentah)
            let p = q.get("path").cloned().unwrap_or_default();
            if p.is_empty() { err(stream, 400, "Path kosong"); return; }
            if is_secret(st, &p) { err(stream, 400, "File rahasia tidak bisa ditulis dari file manager"); return; }
            if let Some(parent) = Path::new(&p).parent() { let _ = fs::create_dir_all(parent); }
            match fs::write(&p, &req.body) {
                Ok(()) => json(stream, 200, "{\"ok\":true}".into()),
                Err(e) => err(stream, 400, &e.to_string()),
            }
        }
        ("POST", "/api/upload") => { // body mentah, ?path=folder&name=nama
            let dir = q.get("path").cloned().unwrap_or_else(|| "/root".into());
            let name = q.get("name").cloned().unwrap_or_default();
            let safe = Path::new(&name).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if safe.is_empty() { err(stream, 400, "Nama file kosong"); return; }
            if is_secret(st, &Path::new(&dir).join(&safe).to_string_lossy()) { err(stream, 400, "File rahasia tidak bisa ditimpa dari file manager"); return; }
            let _ = fs::create_dir_all(&dir);
            match fs::write(Path::new(&dir).join(&safe), &req.body) {
                Ok(()) => json(stream, 200, format!("{{\"ok\":true,\"name\":\"{}\"}}", jesc(&safe))),
                Err(e) => err(stream, 400, &e.to_string()),
            }
        }
        ("GET", "/api/download") => {
            let p = q.get("path").cloned().unwrap_or_default();
            if is_secret(st, &p) { err(stream, 400, "File rahasia panel tidak bisa diakses dari file manager"); return; }

            match fs::read(&p) {
                Ok(data) => {
                    let name = Path::new(&p).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
                    respond(stream, 200, "application/octet-stream", &data,
                        &format!("Content-Disposition: attachment; filename=\"{}\"\r\n", name.replace('"', "")));
                }
                Err(e) => err(stream, 400, &e.to_string()),
            }
        }
        ("POST", "/api/delete") => {
            let p = f.get("path").cloned().unwrap_or_default();
            if is_secret(st, &p) { err(stream, 400, "File rahasia panel tidak bisa diakses dari file manager"); return; }

            let r = if Path::new(&p).is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) };
            match r { Ok(()) => json(stream, 200, "{\"ok\":true}".into()), Err(e) => err(stream, 400, &e.to_string()) }
        }
        ("POST", "/api/mkdir") => {
            let p = f.get("path").cloned().unwrap_or_default();
            match fs::create_dir_all(&p) { Ok(()) => json(stream, 200, "{\"ok\":true}".into()), Err(e) => err(stream, 400, &e.to_string()) }
        }
        ("POST", "/api/rename") => {
            let from = f.get("from").cloned().unwrap_or_default();
            let to = f.get("to").cloned().unwrap_or_default();
            if is_secret(st, &from) || is_secret(st, &to) { err(stream, 400, "File rahasia panel tidak bisa diganti nama dari file manager"); return; }
            match fs::rename(&from, &to) { Ok(()) => json(stream, 200, "{\"ok\":true}".into()), Err(e) => err(stream, 400, &e.to_string()) }
        }
        ("POST", "/api/zip") => {
            let p = f.get("path").cloned().unwrap_or_default();
            match zip_path(st, &p) {
                Ok(msg) => { elog(st, &msg); json(stream, 200, format!("{{\"ok\":true,\"msg\":\"{}\"}}", jesc(&msg))); }
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/unzip") => {
            let p = f.get("path").cloned().unwrap_or_default();
            match unzip_path(st, &p) {
                Ok(msg) => { elog(st, &msg); json(stream, 200, format!("{{\"ok\":true,\"msg\":\"{}\"}}", jesc(&msg))); }
                Err(e) => err(stream, 400, &e),
            }
        }
        // ---- Terminal ----
        ("POST", "/api/term") => {
            let cmd = f.get("cmd").cloned().unwrap_or_default();
            let mut cwd = st.sessions.lock().unwrap().get(&tok).map(|v| v.1.clone()).unwrap_or_else(|| "/root".into());
            if let Some(rest) = cmd.trim().strip_prefix("cd ") {
                let target = rest.trim().trim_matches('"').trim_matches('\'');
                let p = if target.starts_with('/') { PathBuf::from(target) } else { Path::new(&cwd).join(target) };
                match fs::canonicalize(&p) {
                    Ok(c) if c.is_dir() => {
                        cwd = c.to_string_lossy().into_owned();
                        if let Some(v) = st.sessions.lock().unwrap().get_mut(&tok) { v.1 = cwd.clone(); }
                        json(stream, 200, format!("{{\"ok\":true,\"cwd\":\"{}\",\"out\":\"\"}}", jesc(&cwd)));
                    }
                    _ => json(stream, 200, format!("{{\"ok\":true,\"cwd\":\"{}\",\"out\":\"cd: folder tidak ada: {}\"}}", jesc(&cwd), jesc(target))),
                }
                return;
            }
            let out = run_timeout(&cmd, &cwd, 60);
            json(stream, 200, format!("{{\"ok\":true,\"cwd\":\"{}\",\"out\":\"{}\"}}", jesc(&cwd), jesc(&out)));
        }
        // ---- Installer ----
        ("GET", "/api/recipes") => {
            let states = st.install_state.lock().unwrap().clone();
            let wp_installed = !st.wp.lock().unwrap().site.is_empty();
            let bakso_installed = st.bakso.lock().unwrap().installed;
            let items: Vec<String> = RECIPES.iter().map(|r| {
                let bin = recipe_binary(r);
                let installed = if r.id == "wordpress" { wp_installed }
                                else if r.id == "bakso" { bakso_installed } else { bin.is_some() };
                let mut state = states.get(r.id).cloned().unwrap_or_default();
                // Pasang pernah "done" tapi binary tidak ketemu = gagal, jangan
                // tampilkan seolah berhasil / belum terpasang tanpa penjelasan.
                if state == "done" && !installed { state = "error".into(); }
                let (prog, stage) = install_progress(st, r.id, &state);
                format!(
                "{{\"id\":\"{}\",\"name\":\"{}\",\"note\":\"{}\",\"installed\":{},\"state\":\"{}\",\"path\":\"{}\",\"progress\":{},\"stage\":\"{}\"}}",
                r.id, jesc(r.name), jesc(r.note), installed, state,
                jesc(&bin.map(|b| b.to_string_lossy().into_owned()).unwrap_or_default()), prog, jesc(&stage))
            }).collect();
            json(stream, 200, format!("{{\"ok\":true,\"items\":[{}]}}", items.join(",")));
        }
        ("POST", "/api/install") => {
            let id = f.get("id").cloned().unwrap_or_default();
            if id == "bakso" {
                let key = f.get("stream_key").cloned().unwrap_or_default().trim().to_string();
                let vid_raw = f.get("video_id").cloned().unwrap_or_default().trim().to_string();
                let vid = bakso_parse_video_id(&vid_raw);
                let handle = f.get("handle").cloned().unwrap_or_default().trim()
                    .trim_start_matches('@').to_string();
                let tt_server = f.get("tiktok_server").cloned().unwrap_or_default().trim().to_string();
                let tt_key = f.get("tiktok_key").cloned().unwrap_or_default().trim().to_string();
                let tt_user = f.get("tiktok_user").cloned().unwrap_or_default().trim()
                    .trim_start_matches('@').to_string();
                if key.contains(char::is_whitespace) || tt_key.contains(char::is_whitespace) { err(stream, 400, "Stream key tidak boleh mengandung spasi"); return; }
                if !tt_server.is_empty() && !bakso_tiktok_server_ok(&tt_server) {
                    err(stream, 400, "Server TikTok harus rtmp://... tanpa key/query (key di kolom sebelahnya)"); return;
                }
                if !tt_user.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-' || c == '_') {
                    err(stream, 400, "Username TikTok hanya boleh huruf, angka, titik, - dan _"); return;
                }
                // URL/ID invalid (bukan 11 karakter) diabaikan -> deteksi
                // otomatis handle, bukan error yang menghalangi live.
                let _ = &vid_raw;
                if !handle.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-' || c == '_') {
                    err(stream, 400, "Handle channel hanya boleh huruf, angka, titik, - dan _"); return;
                }
                if !key.is_empty() {
                    let b0 = st.bakso.lock().unwrap().clone();
                    if let Some(dipakai) = stream_key_conflict(&b0, "rtmp://a.rtmp.youtube.com/live2", &key, "youtube") {
                        err(stream, 400, &format!("Stream key itu sudah dipakai untuk {}; satu key hanya untuk satu live. Pakai key lain atau lepas dulu dari daftar stream key", dipakai)); return;
                    }
                }
                {
                    let mut b = st.bakso.lock().unwrap();
                    if !key.is_empty() { b.key = key.clone();
                        bakso_upsert_dest(&mut b, "youtube", "YouTube",
                            "rtmp://a.rtmp.youtube.com/live2", &key); } // kosong = pakai tersimpan
                    b.video_id = vid;
                    b.handle = handle;
                    if !tt_server.is_empty() { b.tiktok_server = tt_server.clone(); }
                    if !tt_key.is_empty() { b.tiktok_key = tt_key.clone(); }
                    if bakso_tiktok_ready(&b) {
                        let (srv, k) = (b.tiktok_server.clone(), b.tiktok_key.clone());
                        bakso_upsert_dest(&mut b, "tiktok", "TikTok", &srv, &k);
                    }
                    b.tiktok_user = tt_user;
                    if bakso_active_destinations(&b).is_empty() {
                        err(stream, 400, "Isi stream key YouTube (YouTube Studio > Go Live) atau server+key TikTok dulu"); return;
                    }
                }
                bakso_save(&st);
                {
                    let mut s = st.install_state.lock().unwrap();
                    if s.get("bakso").map(|v| v.as_str()) == Some("running") { err(stream, 400, "Sedang dipasang"); return; }
                    s.insert("bakso".into(), "running".into());
                }
                let _ = fs::create_dir_all(st.home.join("logs"));
                let _ = fs::write(st.home.join("logs").join("install-bakso.log"),
                    "=== pasang warung bakso live ===\nMenunggu antrean pemasangan...\n");
                let st2 = st.clone();
                std::thread::spawn(move || bakso_install(st2));
                json(stream, 200, "{\"ok\":true}".into());
                return;
            }
            if id == "wordpress" {
                let name = f.get("name").cloned().unwrap_or_else(|| "wordpress".into()).trim().to_lowercase()
                    .chars().filter(|c| c.is_alphanumeric() || *c == '-').collect::<String>();
                let name = if name.is_empty() { "wordpress".to_string() } else { name };
                let choice = match wp_choice_from_form(st, &f) {
                    Ok(c) => c, Err(e) => { err(stream, 400, &e); return; }
                };
                {
                    let mut s = st.install_state.lock().unwrap();
                    if s.get("wordpress").map(|v| v.as_str()) == Some("running") { err(stream, 400, "Sedang dipasang"); return; }
                    s.insert("wordpress".into(), "running".into());
                }
                let _ = fs::write(st.home.join("logs").join("install-wordpress.log"), "=== pasang wordpress ===
");
                let st2 = st.clone();
                std::thread::spawn(move || wp_install(st2, name, choice));
                json(stream, 200, "{\"ok\":true}".into());
                return;
            }
            let recipe = match RECIPES.iter().find(|r| r.id == id) { Some(r) => r, None => { err(stream, 400, "Resep tidak dikenal"); return; } };
            {
                let mut s = st.install_state.lock().unwrap();
                if s.get(&id).map(|v| v.as_str()) == Some("running") { err(stream, 400, "Sedang dipasang"); return; }
                s.insert(id.clone(), "running".into());
            }
            let st2 = st.clone();
            let (rid, cmd) = (id.clone(), recipe.install.to_string());
            let checks: Vec<String> = recipe.check.iter().map(|c| c.to_string()).collect();
            std::thread::spawn(move || {
                let logdir = st2.home.join("logs");
                let _ = fs::create_dir_all(&logdir);
                let logpath = logdir.join(format!("install-{}.log", rid));
                let _ = fs::write(&logpath, format!("=== pasang {} ===\n$ {}\nMenunggu antrean pemasangan (apt satu-satu supaya tidak bentrok lock)...\n", rid, cmd));
                let _antre = st2.install_lock.lock().unwrap();
                if let Ok(mut l) = OpenOptions::new().append(true).open(&logpath) { let _ = writeln!(l, "Giliran {} jalan sekarang.", rid); }
                let log = OpenOptions::new().append(true).open(&logpath).ok();
                let status = log.and_then(|l| {
                    let l2 = l.try_clone().ok()?;
                    Command::new("sh").arg("-c").arg(&cmd)
                        .env("DEBIAN_FRONTEND", "noninteractive")
                        .env("PATH", full_path())
                        .stdin(Stdio::null()).stdout(Stdio::from(l)).stderr(Stdio::from(l2))
                        .status().ok()
                });
                let code = status.and_then(|s| s.code());
                let cmd_ok = status.map(|s| s.success()).unwrap_or(false);
                // Verifikasi hasil: binary harus benar-benar ketemu (PATH +
                // lokasi umum). apt exit 0 tapi binary absen = gagal.
                let found = checks.iter().find_map(|c| which_path(c));
                let ok = cmd_ok && found.is_some();
                if let Ok(mut l) = OpenOptions::new().append(true).open(&logpath) {
                    let _ = writeln!(l, "\nKode keluar perintah pasang: {}",
                        code.map(|c| c.to_string()).unwrap_or_else(|| "tidak diketahui".into()));
                    match &found {
                        Some(b) => { let _ = writeln!(l, "Binary terdeteksi: {}", b.display()); }
                        None => { let _ = writeln!(l, "Binary TIDAK ditemukan ({}) di PATH/lokasi umum.", checks.join(", ")); }
                    }
                    if ok {
                        let _ = writeln!(l, "=== BERHASIL: {} terpasang ===", rid);
                    } else if cmd_ok {
                        let _ = writeln!(l, "=== GAGAL: perintah selesai tapi {} tidak terdeteksi terpasang ===", rid);
                    } else {
                        let _ = writeln!(l, "=== GAGAL: perintah pasang {} error (lihat log di atas) ===", rid);
                    }
                }
                elog(&st2, &format!("pasang {}: {}", rid, if ok { "berhasil" } else { "gagal" }));
                st2.install_state.lock().unwrap().insert(rid, if ok { "done".into() } else { "error".into() });
            });
            json(stream, 200, "{\"ok\":true}".into());
        }
        ("GET", "/api/install-log") => {
            let id = q.get("id").cloned().unwrap_or_default();
            let state = st.install_state.lock().unwrap().get(&id).cloned().unwrap_or_default();
            let (log, last, age) = install_log_tail(st, &id, 200);
            let elapsed = if id == "bakso" { bakso_install_elapsed() } else { 0 };
            json(stream, 200, format!("{{\"ok\":true,\"state\":\"{}\",\"log\":\"{}\",\"last\":\"{}\",\"age\":{},\"elapsed\":{}}}",
                state, jesc(&log), jesc(&last), age, elapsed));
        }
        ("GET", "/api/bakso") => {
            let b = st.bakso.lock().unwrap().clone();
            let state = st.install_state.lock().unwrap().get("bakso").cloned().unwrap_or_default();
            let (prog, stage) = install_progress(st, "bakso", &state);
            // Log progres real-time langsung di status: Kas tidak perlu
            // menekan "Log pasang" dulu untuk tahu lagi ngapain.
            let (ilog, ilast, iage) = if state == "running" || state == "error" {
                install_log_tail(st, "bakso", 40)
            } else { (String::new(), String::new(), 0) };
            let ielapsed = bakso_install_elapsed();
            let uji_sisa = (*st.bakso_uji_until.lock().unwrap()).saturating_sub(now());
            json(stream, 200, format!("{{\"ok\":true,\"installed\":{},\"has_key\":{},\"video_id\":\"{}\",\"handle\":\"{}\",\"running\":{},\"state\":\"{}\",\"progress\":{},\"stage\":\"{}\",\"install_log\":\"{}\",\"install_last\":\"{}\",\"install_elapsed\":{},\"install_age\":{},\"has_saweria_token\":{},\"saweria_qr\":\"{}\",\"price\":{},\"menu_prices\":{},\"tiktok_server\":\"{}\",\"has_tiktok_key\":{},\"tiktok_user\":\"{}\",\"telegram_server\":\"{}\",\"has_telegram_key\":{},\"telegram_enabled\":{},\"telegram_source\":\"{}\",\"telegram_sources\":{},\"tts_voice\":\"{}\",\"uji_ramai\":{},\"uji_sisa_detik\":{},\"chat\":{},\"destinations\":{},\"active_live\":\"{}\",\"scene_running\":{},\"scene_until\":{},\"scene_sisa_detik\":{},\"bot\":{},\"portrait_full\":true,\"rain\":{},\"stream_keys\":{},\"egress\":{}}}",
                b.installed, !b.key.is_empty(), jesc(&b.video_id), jesc(&b.handle),
                proc_running(st, &format!("app:{}", BAKSO_APP)), state, prog, jesc(&stage),
                jesc(&ilog), jesc(&ilast), ielapsed, iage,
                !b.saweria_token.is_empty(), jesc(&b.saweria_qr), bakso_menu_prices(&b)["bakso-biasa"], bakso_menu_prices_json(&b),
                jesc(&b.tiktok_server), !b.tiktok_key.is_empty(), jesc(&b.tiktok_user),
                jesc(&bakso_telegram_dest(&b).map(|d| d.server).unwrap_or_default()),
                bakso_telegram_dest(&b).map(|d| !d.key.is_empty()).unwrap_or(false),
                bakso_telegram_dest(&b).map(|d| d.enabled).unwrap_or(false),
                bakso_telegram_source(&b), telegram_sources_json(st, &b),
                bakso_tts_voice(&b.tts_voice), uji_sisa > 0, uji_sisa, bakso_chat_status(),
                bakso_destinations_json(&b), jesc(&b.active_live),
                proc_running(st, &format!("app:{}", LIVE_SCENE_APP)),
                b.scene_until, b.scene_until.saturating_sub(now()), bakso_bot_json(&b),
                rain_json(st), stream_keys_json(st, &b), egress_json(st, &b)));
        }
        ("GET", "/api/bakso/preview.mjpg") => {
            handle_bakso_preview(st, stream, 500); // v1.0.153 panel ~2fps
        }
        ("GET", "/api/bakso/preview.jpg") => {
            // v1.0.93: satu frame JPEG untuk pratinjau panel yang
            // memperbarui diri sendiri (blob swap di UI). MJPEG di
            // <img> bisa membeku diam saat koneksi putus/panel
            // restart tanpa onerror, memaksa refresh manual.
            match bakso_preview_frame() {
                Some(f) => respond(stream, 200, "image/jpeg", &f,
                    "Cache-Control: no-store\r\n"),
                None => respond(stream, 503, "text/plain; charset=utf-8",
                    "Pratinjau belum siap.".as_bytes(),
                    "Cache-Control: no-store\r\nRetry-After: 2\r\n"),
            }
        }
        ("POST", "/api/bakso/tiktok") => {
            // Simpan server/key/username TikTok. Key kosong = pakai
            // tersimpan; tiktok_clear=1 mematikan tujuan TikTok.
            // Key tidak pernah ditampilkan lagi / masuk log. Bila
            // game sedang jalan, restart sekali supaya tujuan baru
            // langsung berlaku (key TikTok berganti tiap sesi live).
            let clear = f.get("tiktok_clear").map(|v| v == "1").unwrap_or(false);
            let server = f.get("tiktok_server").cloned().unwrap_or_default().trim().to_string();
            let tt_key = f.get("tiktok_key").cloned().unwrap_or_default().trim().to_string();
            let tt_user = f.get("tiktok_user").cloned().unwrap_or_default().trim()
                .trim_start_matches('@').to_string();
            if tt_key.contains(char::is_whitespace) { err(stream, 400, "Stream key TikTok tidak boleh mengandung spasi"); return; }
            if !clear && !server.is_empty() && !bakso_tiktok_server_ok(&server) {
                err(stream, 400, "Server TikTok harus rtmp://... tanpa key/query (key di kolom sebelahnya)"); return;
            }
            if !tt_user.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-' || c == '_') {
                err(stream, 400, "Username TikTok hanya boleh huruf, angka, titik, - dan _"); return;
            }
            {
                let mut b = st.bakso.lock().unwrap();
                if clear {
                    b.tiktok_server.clear(); b.tiktok_key.clear();
                    b.destinations.retain(|d| d.id != "tiktok");
                } else {
                    if !server.is_empty() { b.tiktok_server = server; }
                    if !tt_key.is_empty() { b.tiktok_key = tt_key; }
                    if bakso_tiktok_ready(&b) {
                        let (srv, k) = (b.tiktok_server.clone(), b.tiktok_key.clone());
                        bakso_upsert_dest(&mut b, "tiktok", "TikTok", &srv, &k);
                    }
                }
                b.tiktok_user = tt_user;
            }
            bakso_save(st);
            elog(st, if clear { "tujuan TikTok dimatikan dari panel" }
                     else { "server/key/username TikTok diperbarui (key tidak ditampilkan)" });
            let ready = bakso_tiktok_ready(&st.bakso.lock().unwrap().clone());
            let mut restarted = false;
            if proc_running(st, &format!("app:{}", BAKSO_APP)) {
                let _ = bakso_stop(st);
                restarted = bakso_start(st).is_ok();
            }
            json(stream, 200, format!("{{\"ok\":true,\"has_tiktok_key\":{},\"msg\":\"{}\"}}",
                ready,
                if clear { "TikTok dimatikan. Live lanjut ke YouTube saja." }
                else if ready && restarted { "TikTok tersimpan dan live direstart sekali: sekarang kirim ke YouTube+TikTok." }
                else if ready { "TikTok tersimpan. Tekan Start untuk live YouTube+TikTok." }
                else { "Isi server + stream key TikTok dulu (TikTok LIVE Studio / Cast to PC)." }));
        }
        ("POST", "/api/bakso/telegram") => {
            // Live channel/grup Telegram lewat RTMPS: admin channel membuka
            // Live Stream -> "Stream with..." -> Telegram memberi Server URL
            // + Stream Key; keduanya ditempel di sini. Tujuan disimpan
            // sebagai destination id "telegram" (satu render disalin tee,
            // tanpa encode ulang). Key tidak pernah ditampilkan lagi/log.
            // telegram_clear=1 menghapus tujuan Telegram.
            // telegram_start=1 (tombol Start Telegram): simpan + aktifkan
            // tujuan, lalu pastikan live benar-benar jalan mengirim ke
            // Telegram dari panel ini. Langkah terakhir tetap di aplikasi
            // Telegram (tombol Start Streaming di jendela live channel);
            // panel tidak bisa menekan tombol di aplikasi Telegram.
            let clear = f.get("telegram_clear").map(|v| v == "1").unwrap_or(false);
            let start = !clear && f.get("telegram_start").map(|v| v == "1").unwrap_or(false);
            let server = f.get("telegram_server").cloned().unwrap_or_default()
                .trim().trim_end_matches('/').to_string();
            let tg_key = f.get("telegram_key").cloned().unwrap_or_default().trim().to_string();
            if tg_key.contains(char::is_whitespace) { err(stream, 400, "Stream key Telegram tidak boleh mengandung spasi"); return; }
            // Sumber live Telegram: "utama" | "hujan"; kosong = tetap.
            let source_in = f.get("telegram_source").cloned().unwrap_or_default()
                .trim().to_ascii_lowercase();
            if !source_in.is_empty() && source_in != "utama" && source_in != "hujan" {
                err(stream, 400, "Sumber live Telegram harus utama atau hujan"); return;
            }
            if !clear && !server.is_empty() && !bakso_telegram_server_ok(&server) {
                err(stream, 400, "Server URL Telegram harus persis dari Telegram, bentuknya rtmps://dcN-1.rtmp.t.me/s/ (tanpa stream key/query)"); return;
            }
            let mut ready = false;
            // Tujuan berubah (baru/dimatikan/server/key beda) = live yang
            // jalan harus direstart sekali supaya env tujuan baru dipakai.
            // Tidak berubah + live jalan = kiriman ke Telegram sudah jalan,
            // jangan restart (live tidak diganggu).
            let mut berubah: bool;
            let mut sumber_saja = false;
            {
                let mut b = st.bakso.lock().unwrap();
                if clear {
                    b.destinations.retain(|d| d.id != "telegram");
                    berubah = bakso_telegram_source(&b) == "hujan";
                    b.telegram_source = "utama".into();
                } else {
                    let old = bakso_telegram_dest(&b);
                    let srv = if server.is_empty() { old.as_ref().map(|d| d.server.clone()).unwrap_or_default() } else { server.clone() };
                    let k = if tg_key.is_empty() { old.as_ref().map(|d| d.key.clone()).unwrap_or_default() } else { tg_key.clone() };
                    if srv.is_empty() || k.is_empty() {
                        // Ganti sumber saja boleh sebelum server/key diisi.
                        if !source_in.is_empty() && server.is_empty() && tg_key.is_empty() && !start {
                            berubah = bakso_telegram_source(&b) != source_in;
                            b.telegram_source = source_in.clone();
                            sumber_saja = true;
                        } else {
                            err(stream, 400, "Isi Server URL + Stream Key Telegram dari menu Live Stream channel (Stream with...)"); return;
                        }
                    } else {
                    if old.is_none() && b.destinations.len() >= 6 {
                        err(stream, 400, "Maksimal 6 tujuan live; hapus tujuan lain dulu"); return;
                    }
                    if b.destinations.iter().any(|d| d.id != "telegram"
                        && d.server.trim_end_matches('/') == srv.trim_end_matches('/') && d.key == k) {
                        err(stream, 400, "Server + stream key yang sama sudah dipakai tujuan lain; dua koneksi key sama membuat live berebut"); return;
                    }
                    berubah = bakso_telegram_berubah(&old, &srv, &k);
                    bakso_upsert_dest(&mut b, "telegram", "Telegram", &srv, &k);
                    ready = true;
                    if !source_in.is_empty() && bakso_telegram_source(&b) != source_in {
                        b.telegram_source = source_in.clone();
                        berubah = true;
                    }
                    }
                }
            }
            bakso_save(st);
            elog(st, &format!("{} (sumber live Telegram: {})",
                     if clear { "tujuan Telegram dimatikan dari panel" }
                     else if start { "Start Telegram dari panel: tujuan Telegram diaktifkan (key tidak ditampilkan)" }
                     else { "server/key/sumber Telegram diperbarui (key tidak ditampilkan)" },
                     bakso_telegram_source(&st.bakso.lock().unwrap().clone())));
            // Terapkan langsung ke sumber terpilih. Simpan biasa:
            // restart live terdampak yang sedang jalan sekali (utama
            // dan/atau hujan). Start Telegram: sumber jalan + tujuan
            // tidak berubah = kiriman sudah jalan, tidak direstart;
            // sumber berhenti = distart sekarang dari panel. Start
            // eksplisit menghapus Stop manual lewat start_proc_env.
            let b = st.bakso.lock().unwrap().clone();
            let sumber = bakso_telegram_source(&b);
            let sumber_label = bakso_telegram_source_label(&b);
            let scene_jalan = LIVE_SCENE_IDS.contains(&b.active_live.as_str())
                && proc_running(st, &format!("app:{}", LIVE_SCENE_APP));
            let bakso_jalan = proc_running(st, &format!("app:{}", BAKSO_APP));
            let hujan_jalan = proc_running(st, &format!("app:{}", RAIN_APP));
            let mut restarted = false;
            let mut started = false;
            let mut gagal_restart = false;
            // Live utama terdampak bila sumber utama, atau sumber baru
            // saja pindah ke hujan (Telegram harus dicabut dari tee
            // utama) / tujuan dimatikan saat sumber hujan.
            let utama_terdampak = sumber == "utama" || berubah;
            if utama_terdampak && (scene_jalan || bakso_jalan) && (!start || berubah) {
                restarted = if scene_jalan {
                    live_scene_start(st, &b.active_live.clone(), false).is_ok()
                } else {
                    let _ = bakso_stop(st);
                    bakso_start(st).is_ok()
                };
                gagal_restart = !restarted;
            }
            // Hujan terdampak bila sumber hujan (keluaran Telegram
            // berubah) atau sumber baru pindah dari hujan ke utama.
            if hujan_jalan && berubah {
                // Restart/stop Hujan async: request Telegram tidak
                // menunggu normalisasi sumber atau ffmpeg berhenti.
                let b2 = st.bakso.lock().unwrap().clone();
                let antre = if rain_validate(&b2).is_ok() {
                    rain_enqueue_restart(st, "tujuan Telegram berubah", false)
                } else {
                    rain_enqueue_stop(st, false, "tujuan Telegram berubah dan Hujan tidak punya keluaran lain")
                };
                match antre {
                    Ok(_) => restarted = true,
                    Err(e) => {
                        gagal_restart = true;
                        elog(st, &format!("PERINGATAN aksi Hujan untuk Telegram belum diantre: {}", e));
                    }
                }
            }
            if start && sumber == "hujan" && !hujan_jalan {
                match rain_enqueue_start(st, "Start Telegram") {
                    Ok(_) => started = true,
                    Err(e) => {
                        elog(st, &format!("PERINGATAN Start Telegram: Hujan ASMR gagal diantre: {}", e));
                        err(stream, 400, &format!("Telegram tersimpan dan aktif, tetapi sumber Hujan ASMR gagal diantre dari panel: {}. Perbaiki itu dulu, lalu tekan Start Telegram lagi.", e));
                        return;
                    }
                }
                elog(st, "Start Telegram: sumber Hujan ASMR diantre async dari panel");
            } else if start && sumber == "utama" && !scene_jalan && !bakso_jalan {
                let r = if LIVE_SCENE_IDS.contains(&b.active_live.as_str()) {
                    live_scene_start(st, &b.active_live.clone(), false)
                } else {
                    bakso_start(st)
                };
                match r {
                    Ok(()) => started = true,
                    Err(e) => {
                        elog(st, &format!("PERINGATAN Start Telegram: live gagal distart: {}", e));
                        err(stream, 400, &format!("Telegram tersimpan dan aktif, tetapi live gagal distart dari panel: {}. Perbaiki itu dulu, lalu tekan Start Telegram lagi.", e));
                        return;
                    }
                }
            }
            if start && gagal_restart {
                elog(st, "PERINGATAN Start Telegram: live gagal direstart untuk menerapkan tujuan Telegram");
                err(stream, 400, "Telegram tersimpan dan aktif, tetapi live gagal direstart dari panel. Tekan Restart live, lalu Start Telegram lagi.");
                return;
            }
            let hujan_jalan = proc_running(st, &format!("app:{}", RAIN_APP));
            let sumber_jalan = if sumber == "hujan" { hujan_jalan }
                else { scene_jalan || bakso_jalan || started || restarted };
            let msg = if clear { "Telegram dimatikan. Live lanjut ke tujuan lain.".to_string() }
                else if sumber_saja { format!("Sumber live Telegram diganti ke {}. Isi Server URL + Stream Key Telegram, lalu tekan Start Telegram.", sumber_label) }
                else if started && sumber == "hujan" { "Sumber Hujan ASMR sedang distart di latar belakang untuk Telegram; status Hujan diperbarui otomatis. Langkah terakhir: kembali ke aplikasi Telegram lalu tekan Start Streaming di jendela live channel/grup.".to_string() }
                else if started { format!("Sumber {} distart dari panel dan sekarang mengirim ke Telegram. Langkah terakhir: kembali ke aplikasi Telegram lalu tekan Start Streaming di jendela live channel/grup.", sumber_label) }
                else if restarted && sumber == "hujan" { "Telegram aktif dari sumber Hujan ASMR dan restart Hujan berjalan di latar belakang; status diperbarui otomatis. Langkah terakhir: kembali ke aplikasi Telegram lalu tekan Start Streaming di jendela live channel/grup.".to_string() }
                else if restarted { format!("Telegram aktif dari sumber {} dan live direstart sekali supaya kiriman ke Telegram jalan. Langkah terakhir: kembali ke aplikasi Telegram lalu tekan Start Streaming di jendela live channel/grup.", sumber_label) }
                else if start && sumber_jalan { format!("Sumber {} sudah jalan dan kiriman ke Telegram sudah aktif, tidak direstart. Langkah terakhir: kembali ke aplikasi Telegram lalu tekan Start Streaming di jendela live channel/grup.", sumber_label) }
                else { format!("Telegram tersimpan, sumbernya {}. Tekan Start Telegram untuk memulai kiriman dari panel, lalu tekan Start Streaming di jendela live Telegram.", sumber_label) };
            json(stream, 200, format!("{{\"ok\":true,\"has_telegram_key\":{},\"telegram_enabled\":{},\"telegram_source\":\"{}\",\"telegram_source_label\":\"{}\",\"live_running\":{},\"rain_running\":{},\"started\":{},\"restarted\":{},\"msg\":\"{}\"}}",
                ready, ready, sumber, jesc(&sumber_label), sumber_jalan, hujan_jalan,
                started, restarted, jesc(&msg)));
        }
        ("POST", "/api/bakso/saweria") => {
            // Simpan token webhook Saweria (stream key Saweria). Kosong =
            // pakai tersimpan; token tidak pernah ditampilkan lagi.
            let tok = f.get("saweria_token").cloned().unwrap_or_default().trim().to_string();
            if tok.contains(char::is_whitespace) { err(stream, 400, "Token Saweria tidak boleh mengandung spasi"); return; }
            if let Some(qr) = f.get("saweria_qr") {
                st.bakso.lock().unwrap().saweria_qr = bakso_saweria_qr_or_default(qr);
                bakso_save(st);
            }
            if !tok.is_empty() {
                st.bakso.lock().unwrap().saweria_token = tok;
                bakso_save(st);
                elog(st, "token webhook Saweria diperbarui (tidak ditampilkan)");
            }
            saweria_resolve_qr_async(st);
            let (has, qr) = { let b = st.bakso.lock().unwrap();
                (!b.saweria_token.is_empty(), b.saweria_qr.clone()) };
            json(stream, 200, format!("{{\"ok\":true,\"has_saweria_token\":{},\"saweria_qr\":\"{}\",\"msg\":\"{}\"}}",
                has, jesc(&qr),
                if !qr.is_empty() { "Saweria tersimpan. QR donasi tampil permanen rapi di kanan atas live Warung Bakso." }
                else if has { "Webhook Saweria aktif, QR dicari otomatis dari token. Isi username/link Saweria di kolom QR supaya langsung tampil." }
                else { "Isi token Saweria dulu." }));
        }
        ("POST", "/api/bakso/saweria-test") => {
            if !proc_running(st, &format!("app:{}", BAKSO_APP)) {
                err(stream, 400, "Warung Bakso belum jalan. Tekan Start dulu, baru Tes Donasi.");
                return;
            }
            let event = format!("{{\"kind\":\"saweria\",\"name\":\"Penonton Tes\",\"amount\":25000,\"message\":\"Semangat bang!\",\"donation_id\":\"tes-{}\"}}", now());
            match bakso_send_event(&event) {
                Ok(()) => json(stream, 200, "{\"ok\":true,\"msg\":\"Donasi contoh Rp25.000 terkirim: hujan bakso + uang, banner, klunting/TTS. Lihat live-nya.\"}".into()),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/bakso/bot") => {
            // Bot Chat gaya Nightbot. DEFAULT MATI: enabled hanya
            // true bila form panel eksplisit mengirim bot_enabled=1
            // (Kas mencentang sendiri). Menyimpan tanpa centang =
            // tetap mati. Hot-reload ke game bila live jalan.
            {
                let mut b = st.bakso.lock().unwrap();
                b.bot_enabled = f.get("bot_enabled").map(|v| v == "1").unwrap_or(false);
                b.bot_welcome = f.get("bot_welcome").map(|v| v == "1").unwrap_or(false);
                b.bot_commands = f.get("bot_commands").map(|v| v == "1").unwrap_or(false);
                b.bot_spam = f.get("bot_spam").map(|v| v == "1").unwrap_or(false);
                b.bot_timer_mins = f.get("bot_timer_mins").and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0).min(120);
                if let Some(v) = f.get("bot_welcome_text") {
                    b.bot_welcome_text = bakso_bot_text(v, &b.bot_welcome_text.clone());
                }
                if let Some(v) = f.get("bot_timer_text") {
                    b.bot_timer_text = bakso_bot_text(v, &b.bot_timer_text.clone());
                }
                if let Some(v) = f.get("bot_custom") {
                    b.bot_custom = bakso_bot_custom(v);
                }
            }
            bakso_save(st);
            let b = st.bakso.lock().unwrap().clone();
            elog(st, if b.bot_enabled { "bot chat Warung Bakso DIHIDUPKAN dari panel" }
                     else { "bot chat Warung Bakso mati (pengaturan tersimpan)" });
            let live = proc_running(st, &format!("app:{}", BAKSO_APP));
            if live {
                let ev = format!("{{\"kind\":\"bot_config\",\"bot\":{}}}", bakso_bot_json(&b));
                if let Err(e) = bakso_send_event(&ev) {
                    err(stream, 400, &e); return;
                }
            }
            json(stream, 200, format!("{{\"ok\":true,\"bot\":{},\"msg\":\"{}\"}}",
                bakso_bot_json(&b),
                if b.bot_enabled && live { "Bot chat AKTIF di live: sambutan, perintah, filter spam, pengingat. Jawaban tampil di banner live." }
                else if b.bot_enabled { "Bot chat tersimpan AKTIF, berlaku saat live start." }
                else { "Bot chat MATI. Pengaturan tersimpan, tidak aktif." }));
        }
        ("POST", "/api/bakso/tts") => {
            // Pilih narator manusia Indonesia + tes suara di live.
            let voice = bakso_tts_voice(f.get("tts_voice").map(|v| v.as_str()).unwrap_or("ardi"));
            let test = f.get("test").map(|v| v == "1").unwrap_or(false);
            st.bakso.lock().unwrap().tts_voice = voice.clone();
            bakso_save(st);
            elog(st, &format!("suara narator Warung Bakso: {}", voice));
            let live = proc_running(st, &format!("app:{}", BAKSO_APP));
            if live {
                let ev = format!("{{\"kind\":\"tts\",\"voice\":\"{}\",\"test\":{}}}",
                                 voice, if test { "true" } else { "false" });
                if let Err(e) = bakso_send_event(&ev) {
                    err(stream, 400, &e); return;
                }
            } else if test {
                err(stream, 400, "Suara tersimpan. Warung Bakso belum jalan: tekan Start dulu, baru Tes suara.");
                return;
            }
            json(stream, 200, format!("{{\"ok\":true,\"tts_voice\":\"{}\",\"msg\":\"{}\"}}",
                voice,
                if test { "Tes suara terkirim, dengarkan di live." }
                else if live { "Suara narator tersimpan dan langsung berlaku di live." }
                else { "Suara narator tersimpan, berlaku saat live start." }));
        }
        ("POST", "/api/bakso/price") => {
            // Harga TIAP menu terpisah: form mengirim price_<slug>
            // untuk tiap menu (atau price lama = Bakso Biasa saja).
            // Reset mengembalikan semua harga bawaan.
            let reset = f.get("reset").map(|v| v == "1").unwrap_or(false);
            // v1.0.109: naikkan semua sekaligus -- bulk_percent (persen
            // dari harga sekarang, mis. 1) ATAU bulk_add (tambah
            // rupiah, mis. 1000), tidak boleh dua-duanya. Basisnya
            // harga price_<slug> yang dikirim panel (yang tampil di
            // kotak), menu tanpa kiriman memakai harga tersimpan.
            let bulk_percent_raw = f.get("bulk_percent").cloned().unwrap_or_default();
            let bulk_add_raw = f.get("bulk_add").cloned().unwrap_or_default();
            let mut bulk_percent: Option<f64> = None;
            let mut bulk_add: Option<i64> = None;
            if !bulk_percent_raw.trim().is_empty() && !bulk_add_raw.trim().is_empty() {
                err(stream, 400, "Pilih satu: naik persen atau naik rupiah, bukan dua-duanya"); return;
            }
            if !bulk_percent_raw.trim().is_empty() {
                let p: f64 = bulk_percent_raw.trim().replace(',', ".").parse().unwrap_or(0.0);
                if !(p > 0.0 && p <= 100.0) { err(stream, 400, "Persen kenaikan harus di atas 0 sampai 100, contoh 1"); return; }
                bulk_percent = Some(p);
            }
            if !bulk_add_raw.trim().is_empty() {
                let a: i64 = bulk_add_raw.trim().parse().unwrap_or(0);
                if a < 500 || a > 50000 || a % 500 != 0 { err(stream, 400, "Tambahan rupiah harus kelipatan 500 antara 500 dan 50000, contoh 1000"); return; }
                bulk_add = Some(a);
            }
            let bulk = bulk_percent.is_some() || bulk_add.is_some();
            let ditahan: Vec<String> = BAKSO_MENU.iter()
                .filter(|(slug, _label, _def)| {
                    f.get(&format!("price_{}", slug))
                        .and_then(|raw| raw.trim().parse::<i64>().ok())
                        .map(|raw| raw < bakso_menu_min_price(slug))
                        .unwrap_or(false)
                })
                .map(|(slug, label, _def)| format!(
                    "Harga {} ditahan di Rp{}, batas minimum resmi",
                    label, bakso_menu_min_price(slug)))
                .collect();
            {
                let mut b = st.bakso.lock().unwrap();
                let mut prices = bakso_menu_prices(&b);
                if reset {
                    prices = BAKSO_MENU.iter().map(|(slug, _l, def)| (slug.to_string(), *def)).collect();
                } else {
                    let mut any = false;
                    for (slug, _label, _def) in BAKSO_MENU {
                        if let Some(raw) = f.get(&format!("price_{}", slug)) {
                            let raw: i64 = raw.trim().parse().unwrap_or(0);
                            if raw <= 0 { err(stream, 400, "Semua harga harus angka rupiah, contoh 15000"); return; }
                            prices.insert(slug.to_string(), bakso_menu_price_clamp(slug, raw)); any = true;
                        }
                    }
                    if bulk {
                        for (slug, _label, _def) in BAKSO_MENU {
                            let naik = bakso_bulk_price_slug(slug, prices[*slug], bulk_percent, bulk_add);
                            prices.insert(slug.to_string(), naik);
                        }
                    } else if !any {
                        let raw: i64 = f.get("price").cloned().unwrap_or_default().trim().parse().unwrap_or(0);
                        if raw <= 0 { err(stream, 400, "Harga harus angka rupiah, contoh 15000"); return; }
                        prices.insert("bakso-biasa".into(), bakso_clamp_price(raw));
                    }
                }
                b.price = prices["bakso-biasa"];
                b.menu_prices = prices;
            }
            bakso_save(st);
            let b = st.bakso.lock().unwrap().clone();
            let prices = bakso_menu_prices(&b);
            let live = proc_running(st, &format!("app:{}", BAKSO_APP));
            if live {
                let obj: Vec<String> = prices.iter().map(|(k, v)| format!("\"{}\":{}", k, v)).collect();
                let _ = bakso_send_event(&format!("{{\"kind\":\"prices\",\"prices\":{{{}}}}}", obj.join(",")));
            }
            let bulk_label = if let Some(p) = bulk_percent.filter(|_| !reset) {
                format!("Semua harga naik {}% (dibulatkan ke atas kelipatan Rp500)", if p.fract() == 0.0 { format!("{}", p as i64) } else { format!("{}", p).replace('.', ",") })
            } else if let Some(a) = bulk_add.filter(|_| !reset) {
                format!("Semua harga naik Rp{}", a)
            } else { "Harga tiap menu".to_string() };
            elog(st, &format!("{} diubah dari panel", bulk_label));
            json(stream, 200, format!("{{\"ok\":true,\"price\":{},\"menu_prices\":{},\"msg\":\"{} tersimpan{}{}.\"}}",
                prices["bakso-biasa"], bakso_menu_prices_json(&b), bulk_label,
                if live { " dan langsung berlaku di live" } else { ", berlaku saat live start" },
                if ditahan.is_empty() { String::new() } else { format!(". {}", ditahan.join(". ")) }));
        }
        ("POST", "/api/bakso/stream-keys") => {
            // Daftar stream key terpadu: tambah key YouTube baru,
            // tugaskan ke live utama / Hujan ASMR / cadangan bebas,
            // lepas, atau hapus. Key yang sudah terpasang di satu
            // live DITOLAK untuk live lain, dengan menyebut live
            // pemakainya. Key tidak pernah ditampilkan/dicatat log.
            let action = f.get("action").cloned().unwrap_or_default();
            let id = bakso_dest_clean(&f.get("id").cloned().unwrap_or_default());
            let name = bakso_dest_clean(&f.get("name").cloned().unwrap_or_default());
            let mut server = f.get("server").cloned().unwrap_or_default()
                .trim().trim_end_matches('/').to_string();
            if server.is_empty() { server = "rtmp://a.rtmp.youtube.com/live2".into(); }
            let nkey = f.get("key").cloned().unwrap_or_default().trim().to_string();
            let assign = f.get("assign").cloned().unwrap_or_default();
            if nkey.contains(char::is_whitespace) {
                err(stream, 400, "Stream key tidak boleh mengandung spasi"); return;
            }
            if !bakso_tiktok_server_ok(&server) {
                err(stream, 400, "Server harus rtmp://... tanpa key/query (key di kolom sebelahnya)"); return;
            }
            let main_running = proc_running(st, &format!("app:{}", BAKSO_APP))
                || proc_running(st, &format!("app:{}", LIVE_SCENE_APP));
            let rain_running = proc_running(st, &format!("app:{}", RAIN_APP));
            let mut msg = String::new();
            let mut main_changed = false;
            {
                let mut b = st.bakso.lock().unwrap();
                match action.as_str() {
                    "add" => {
                        if nkey.is_empty() {
                            err(stream, 400, "Tempel stream key YouTube yang baru dulu"); return;
                        }
                        if let Some(dipakai) = stream_key_conflict(&b, &server, &nkey, "") {
                            err(stream, 400, &format!("Stream key itu sudah dipakai untuk {}; satu key hanya untuk satu live. Buat live baru di YouTube Studio dan pakai stream key-nya yang berbeda", dipakai)); return;
                        }
                        let nama = if name.is_empty() {
                            format!("YouTube key {}", b.destinations.len() + 1)
                        } else { name.clone() };
                        match assign.as_str() {
                            "hujan" => {
                                if !b.rain_key.is_empty() {
                                    err(stream, 400, "Live kedua Hujan ASMR sudah memakai stream key lain; lepas/hapus key Hujan dulu dari daftar, baru pilih key ini"); return;
                                }
                                b.rain_server = server.clone();
                                b.rain_key = nkey.clone();
                                b.rain_name = nama.clone();
                                msg = format!("Key \"{}\" terpasang untuk Live kedua — Hujan ASMR. Tekan Start live kedua untuk jalan.", nama);
                            }
                            "utama" | "bebas" | "" => {
                                if b.destinations.len() >= 6 {
                                    err(stream, 400, "Maksimal 6 tujuan/key tersimpan; hapus yang tidak dipakai dulu"); return;
                                }
                                let aktif = assign == "utama";
                                b.destinations.push(LiveDest {
                                    id: format!("tujuan-{}", now()), name: nama.clone(),
                                    server: server.clone(), key: nkey.clone(), enabled: aktif });
                                main_changed = aktif;
                                msg = if aktif {
                                    format!("Key \"{}\" terpasang untuk {}.", nama, main_live_label(&b))
                                } else {
                                    format!("Key \"{}\" tersimpan sebagai cadangan bebas, belum dipakai live mana pun.", nama)
                                };
                            }
                            _ => { err(stream, 400, "Pilihan pemakaian key tidak dikenal"); return; }
                        }
                    }
                    "assign" => {
                        if id == "__rain__" {
                            // Key Hujan dipindah: hanya bila tidak sedang jalan.
                            if b.rain_key.is_empty() {
                                err(stream, 400, "Key Hujan tidak ditemukan"); return;
                            }
                            if assign == "hujan" {
                                msg = "Key itu memang sudah terpasang untuk Live kedua — Hujan ASMR.".into();
                            } else if rain_running {
                                err(stream, 400, "Stream key itu sedang dipakai untuk Live kedua — Hujan ASMR yang sedang jalan; Stop Hujan dulu, baru pindahkan key-nya"); return;
                            } else if assign == "utama" || assign == "bebas" {
                                if b.destinations.len() >= 6 {
                                    err(stream, 400, "Maksimal 6 tujuan/key tersimpan; hapus yang tidak dipakai dulu"); return;
                                }
                                let nama = if b.rain_name.is_empty() { "YouTube kedua".into() } else { b.rain_name.clone() };
                                let (rain_server, rain_key) = (b.rain_server.clone(), b.rain_key.clone());
                                b.destinations.push(LiveDest {
                                    id: format!("tujuan-{}", now()), name: nama.clone(),
                                    server: rain_server, key: rain_key,
                                    enabled: assign == "utama" });
                                b.rain_enabled = false;
                                b.rain_key.clear();
                                b.rain_name.clear();
                                main_changed = assign == "utama";
                                msg = if assign == "utama" {
                                    format!("Key \"{}\" sekarang terpasang untuk {}.", nama, main_live_label(&b))
                                } else {
                                    format!("Key \"{}\" dilepas dari Hujan ASMR, sekarang cadangan bebas.", nama)
                                };
                            } else { err(stream, 400, "Pilihan pemakaian key tidak dikenal"); return; }
                        } else {
                            let pos = match b.destinations.iter().position(|d| d.id == id) {
                                Some(p) => p,
                                None => { err(stream, 400, "Stream key tidak ditemukan di daftar"); return; }
                            };
                            let d = b.destinations[pos].clone();
                            let sekarang = if d.enabled { "utama" } else { "bebas" };
                            if assign == sekarang {
                                msg = format!("Key \"{}\" memang sudah {}.", d.name,
                                    if d.enabled { "terpasang untuk live utama" } else { "cadangan bebas" });
                            } else if d.enabled && main_running {
                                err(stream, 400, &format!("Stream key \"{}\" sedang dipakai untuk {} yang sedang jalan; tidak bisa dipindah/dilepas sebelum live utama berhenti", d.name, main_live_label(&b))); return;
                            } else {
                                match assign.as_str() {
                                    "utama" => {
                                        if !b.rain_key.is_empty() && d.key == b.rain_key
                                            && ingest_canon(&d.server) == ingest_canon(&b.rain_server) {
                                            err(stream, 400, "Stream key itu sudah dipakai untuk Live kedua — Hujan ASMR; tidak bisa dipakai live utama juga"); return;
                                        }
                                        b.destinations[pos].enabled = true;
                                        main_changed = true;
                                        msg = format!("Key \"{}\" sekarang terpasang untuk {}.", d.name, main_live_label(&b));
                                    }
                                    "bebas" => {
                                        b.destinations[pos].enabled = false;
                                        main_changed = true;
                                        msg = format!("Key \"{}\" dilepas, sekarang cadangan bebas.", d.name);
                                    }
                                    "hujan" => {
                                        if !b.rain_key.is_empty() {
                                            err(stream, 400, "Live kedua Hujan ASMR sudah memakai stream key lain; lepas/hapus key Hujan dulu dari daftar, baru pilih key ini"); return;
                                        }
                                        b.destinations.remove(pos);
                                        b.rain_server = d.server.clone();
                                        b.rain_key = d.key.clone();
                                        b.rain_name = d.name.clone();
                                        msg = format!("Key \"{}\" sekarang terpasang untuk Live kedua — Hujan ASMR. Tekan Start live kedua untuk jalan.", d.name);
                                    }
                                    _ => { err(stream, 400, "Pilihan pemakaian key tidak dikenal"); return; }
                                }
                            }
                        }
                    }
                    "delete" => {
                        if id == "__rain__" {
                            if rain_running {
                                err(stream, 400, "Stream key itu sedang dipakai untuk Live kedua — Hujan ASMR yang sedang jalan; Stop Hujan dulu, baru hapus key-nya"); return;
                            }
                            b.rain_enabled = false;
                            b.rain_key.clear();
                            b.rain_name.clear();
                            msg = "Stream key Hujan ASMR dihapus dari daftar.".into();
                        } else {
                            let pos = match b.destinations.iter().position(|d| d.id == id) {
                                Some(p) => p,
                                None => { err(stream, 400, "Stream key tidak ditemukan di daftar"); return; }
                            };
                            if b.destinations[pos].enabled && main_running {
                                err(stream, 400, &format!("Stream key \"{}\" sedang dipakai untuk {} yang sedang jalan; lepas/stop dulu, baru hapus", b.destinations[pos].name, main_live_label(&b))); return;
                            }
                            let d = b.destinations.remove(pos);
                            if d.id == "youtube" { b.key.clear(); }
                            if d.id == "tiktok" { b.tiktok_server.clear(); b.tiktok_key.clear(); }
                            main_changed = d.enabled;
                            msg = format!("Stream key \"{}\" dihapus dari daftar.", d.name);
                        }
                    }
                    _ => { err(stream, 400, "Aksi stream key tidak dikenal"); return; }
                }
                bakso_sync_legacy(&mut b);
            }
            bakso_save(st);
            elog(st, "daftar stream key diperbarui dari panel");
            // Tujuan utama berubah saat live jalan: restart sekali
            // supaya tee tujuan baru langsung berlaku (pola lama).
            if main_changed && main_running {
                let b = st.bakso.lock().unwrap().clone();
                let restarted = if LIVE_SCENE_IDS.contains(&b.active_live.as_str())
                    && proc_running(st, &format!("app:{}", LIVE_SCENE_APP)) {
                    live_scene_start(st, &b.active_live.clone(), false).is_ok()
                } else if proc_running(st, &format!("app:{}", BAKSO_APP)) {
                    let _ = bakso_stop(st);
                    bakso_start(st).is_ok()
                } else { false };
                if restarted { msg.push_str(" Live utama direstart sekali, sekarang kirim ke semua key aktif."); }
            }
            let b = st.bakso.lock().unwrap().clone();
            json(stream, 200, format!("{{\"ok\":true,\"stream_keys\":{},\"destinations\":{},\"rain\":{},\"msg\":\"{}\"}}",
                stream_keys_json(st, &b), bakso_destinations_json(&b),
                rain_json(st), jesc(&msg)));
        }
        ("POST", "/api/bakso/destinations") => {
            // Multi stream key: tambah/ubah/hapus/aktifkan tujuan live.
            // Key tidak pernah ditampilkan lagi / masuk log. Satu render
            // disalin ke semua tujuan aktif; perubahan berlaku sesudah
            // live direstart sekali (otomatis bila sedang jalan).
            let action = f.get("action").cloned().unwrap_or_default();
            let id = bakso_dest_clean(&f.get("id").cloned().unwrap_or_default());
            let name = bakso_dest_clean(&f.get("name").cloned().unwrap_or_default());
            let server = f.get("server").cloned().unwrap_or_default().trim().trim_end_matches('/').to_string();
            let dkey = f.get("key").cloned().unwrap_or_default().trim().to_string();
            if dkey.contains(char::is_whitespace) { err(stream, 400, "Stream key tidak boleh mengandung spasi"); return; }
            if !server.is_empty() && !bakso_tiktok_server_ok(&server) {
                err(stream, 400, "Server harus rtmp://... tanpa key/query (key di kolom sebelahnya)"); return;
            }
            let mut msg = String::new();
            {
                let mut b = st.bakso.lock().unwrap();
                match action.as_str() {
                    "add" => {
                        if name.is_empty() || server.is_empty() || dkey.is_empty() {
                            err(stream, 400, "Isi nama tujuan, server RTMP, dan stream key"); return;
                        }
                        if b.destinations.len() >= 6 {
                            err(stream, 400, "Maksimal 6 tujuan live"); return;
                        }
                        if let Some(dipakai) = stream_key_conflict(&b, &server, &dkey, "") {
                            err(stream, 400, &format!("Stream key itu sudah dipakai untuk {}; dua koneksi key sama membuat live hitam/berebut", dipakai)); return;
                        }
                        let new_id = format!("tujuan-{}", now());
                        b.destinations.push(LiveDest { id: new_id, name: name.clone(),
                            server, key: dkey, enabled: true });
                        msg = format!("Tujuan {} ditambahkan dan aktif.", name);
                    }
                    "toggle" => {
                        // Mengaktifkan key yang sama dengan Hujan = berebut.
                        if let Some(d) = b.destinations.iter().find(|d| d.id == id) {
                            if !d.enabled && !b.rain_key.is_empty() && d.key == b.rain_key
                                && ingest_canon(&d.server) == ingest_canon(&b.rain_server) {
                                err(stream, 400, "Stream key itu sudah dipakai untuk Live kedua — Hujan ASMR; tidak bisa diaktifkan juga untuk live utama"); return;
                            }
                        }
                        match b.destinations.iter_mut().find(|d| d.id == id) {
                            Some(d) => { d.enabled = !d.enabled;
                                msg = format!("Tujuan {} {}.", d.name,
                                    if d.enabled { "diaktifkan" } else { "dimatikan" }); }
                            None => { err(stream, 400, "Tujuan tidak ditemukan"); return; }
                        }
                    }
                    "delete" => {
                        let before = b.destinations.len();
                        b.destinations.retain(|d| d.id != id);
                        if b.destinations.len() == before {
                            err(stream, 400, "Tujuan tidak ditemukan"); return;
                        }
                        if id == "youtube" { b.key.clear(); }
                        if id == "tiktok" { b.tiktok_server.clear(); b.tiktok_key.clear(); }
                        msg = "Tujuan live dihapus.".into();
                    }
                    _ => { err(stream, 400, "Aksi tujuan tidak dikenal"); return; }
                }
                bakso_sync_legacy(&mut b);
            }
            bakso_save(st);
            elog(st, "daftar tujuan live (multi stream key) diperbarui dari panel");
            // Terapkan langsung: restart live yang sedang jalan sekali.
            let b = st.bakso.lock().unwrap().clone();
            let mut restarted = false;
            if LIVE_SCENE_IDS.contains(&b.active_live.as_str())
                && proc_running(st, &format!("app:{}", LIVE_SCENE_APP)) {
                restarted = live_scene_start(st, &b.active_live.clone(), false).is_ok();
            } else if proc_running(st, &format!("app:{}", BAKSO_APP)) {
                let _ = bakso_stop(st);
                restarted = bakso_start(st).is_ok();
            }
            if restarted { msg.push_str(" Live direstart sekali, sekarang kirim ke semua tujuan aktif."); }
            if id == "telegram" { telegram_hujan_terapkan(st); }
            let b = st.bakso.lock().unwrap().clone();
            json(stream, 200, format!("{{\"ok\":true,\"destinations\":{},\"msg\":\"{}\"}}",
                bakso_destinations_json(&b), jesc(&msg)));
        }
        ("POST", "/api/live-scene") => {
            // Katalog Live: satu aplikasi berjalan pada satu waktu.
            let scene = f.get("scene").cloned().unwrap_or_default();
            let action = f.get("action").cloned().unwrap_or_default();
            // Durasi opsional: duration_sec (0 = sampai dihentikan).
            let dur: u64 = f.get("duration_sec").and_then(|v| v.parse().ok()).unwrap_or(0);
            let dur = dur.min(24 * 3600);
            let r = match action.as_str() {
                "start" => live_scene_start_dur(st, &scene, false, Some(dur)),
                "demo" => live_scene_start_dur(st, &scene, true, Some(dur)),
                "stop" | "bakso" | "default" => live_scene_stop(st),
                _ => Err("Aksi katalog tidak dikenal".into()),
            };
            match r {
                Ok(()) => {
                    elog(st, &format!("katalog live: {} {}", scene, action));
                    json(stream, 200, format!("{{\"ok\":true,\"active_live\":\"{}\",\"msg\":\"{}\"}}",
                        jesc(&st.bakso.lock().unwrap().active_live),
                        if action == "stop" || action == "bakso" || action == "default" { "Kembali ke Warung Bakso (default). Warung Bakso jalan lagi otomatis." }
                        else if action == "demo" { "Mode uji jalan: penonton simulasi, tetap dikirim ke tujuan live aktif." }
                        else { "Aplikasi katalog jalan, dikirim ke semua tujuan live aktif." }));
                }
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/rain-live/source") => {
            // Unggahan diterima request, tetapi probe/normalisasi/
            // restart berjalan async: request tidak menunggu ffmpeg.
            let name = q.get("name").cloned().unwrap_or_default();
            let safe = Path::new(&name).file_name()
                .map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if !safe.to_ascii_lowercase().ends_with(".mp4") {
                err(stream, 400, "Sumber live harus file .mp4"); return;
            }
            if req.body.len() < 1024 {
                err(stream, 400, "File MP4 kosong/terlalu kecil"); return;
            }
            if req.body.len() > 190_000_000 {
                err(stream, 400, "File MP4 terlalu besar (maks 190MB; lewat domain Cloudflare maks ~100MB)"); return;
            }
            let body = req.body.clone();
            match rain_enqueue(st, "source-upload",
                "Unggahan sumber Hujan diterima; memeriksa berkas.", move |st, id, gen| {
                    rain_action_set_stage(st, id, gen, "probe/normalisasi sumber", "Unggahan sumber Hujan: probe lalu normalisasi sekali karena sumber baru/berubah.");
                    rain_source_upload_op(st, safe, body)
                }) {
                Ok((id, msg)) => json(stream, 200, format!("{{\"ok\":true,\"async\":true,\"action_id\":{},\"rain\":{},\"msg\":\"{}\"}}",
                    id, rain_json(st), jesc(&msg))),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/rain-live/source-toggle") => {
            let id: u64 = f.get("id").and_then(|v| v.parse().ok()).unwrap_or(0);
            let enabled = f.get("enabled").map(|v| v == "1").unwrap_or(false);
            match rain_enqueue(st, "source-toggle",
                "Perubahan sumber Hujan berjalan di latar belakang.", move |st, job, gen| {
                    rain_action_set_stage(st, job, gen, "mengubah daftar sumber", "Perubahan sumber Hujan: memperbarui daftar putar.");
                    rain_source_toggle_op(st, id, enabled)
                }) {
                Ok((id2, msg)) => json(stream, 200, format!("{{\"ok\":true,\"async\":true,\"action_id\":{},\"rain\":{},\"msg\":\"{}\"}}",
                    id2, rain_json(st), jesc(&msg))),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/rain-live/source-move") => {
            let id: u64 = f.get("id").and_then(|v| v.parse().ok()).unwrap_or(0);
            let naik = f.get("dir").map(|v| v == "naik").unwrap_or(false);
            match rain_enqueue(st, "source-move",
                "Perubahan urutan sumber Hujan berjalan di latar belakang.", move |st, job, gen| {
                    rain_action_set_stage(st, job, gen, "mengubah urutan sumber", "Perubahan urutan sumber Hujan: memperbarui daftar putar.");
                    rain_source_move_op(st, id, naik)
                }) {
                Ok((id2, msg)) => json(stream, 200, format!("{{\"ok\":true,\"async\":true,\"action_id\":{},\"rain\":{},\"msg\":\"{}\"}}",
                    id2, rain_json(st), jesc(&msg))),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/rain-live/source-delete") => {
            let id: u64 = f.get("id").and_then(|v| v.parse().ok()).unwrap_or(0);
            match rain_enqueue(st, "source-delete",
                "Penghapusan sumber Hujan berjalan di latar belakang.", move |st, job, gen| {
                    rain_action_set_stage(st, job, gen, "menghapus sumber", "Penghapusan sumber Hujan: memperbarui daftar putar.");
                    rain_source_delete_op(st, id)
                }) {
                Ok((id2, msg)) => json(stream, 200, format!("{{\"ok\":true,\"async\":true,\"action_id\":{},\"rain\":{},\"msg\":\"{}\"}}",
                    id2, rain_json(st), jesc(&msg))),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/rain-live/source-clear") => {
            match rain_enqueue(st, "source-clear",
                "Penghapusan semua sumber Hujan berjalan di latar belakang.", move |st, job, gen| {
                    rain_action_set_stage(st, job, gen, "menghapus semua sumber", "Penghapusan semua sumber Hujan: kembali ke loop bawaan.");
                    rain_source_clear_op(st)
                }) {
                Ok((id, msg)) => json(stream, 200, format!("{{\"ok\":true,\"async\":true,\"action_id\":{},\"rain\":{},\"msg\":\"{}\"}}",
                    id, rain_json(st), jesc(&msg))),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/rain-live") => {
            // Live kedua Hujan ASMR: server+key kedua, start/stop
            // mandiri, tidak menyentuh live utama/active_live.
            // Key kosong saat save = pakai tersimpan; key tidak
            // pernah ditampilkan lagi / masuk log.
            let action = f.get("action").cloned().unwrap_or_default();
            let server = f.get("server").cloned().unwrap_or_default()
                .trim().trim_end_matches('/').to_string();
            let rkey = f.get("key").cloned().unwrap_or_default().trim().to_string();
            if rkey.contains(char::is_whitespace) {
                err(stream, 400, "Stream key kedua tidak boleh mengandung spasi"); return;
            }
            if !server.is_empty() && !bakso_tiktok_server_ok(&server) {
                err(stream, 400, "Server harus rtmp://... tanpa key/query (key di kolom sebelahnya)"); return;
            }
            let mut msg = String::new();
            match action.as_str() {
                "save" | "start" => {
                    {
                        let mut b = st.bakso.lock().unwrap();
                        if !server.is_empty() { b.rain_server = server; }
                        if !rkey.is_empty() { b.rain_key = rkey; }
                        if action == "start" { b.rain_enabled = true; }
                    }
                    let b = st.bakso.lock().unwrap().clone();
                    if let Err(e) = rain_validate(&b) {
                        // Start gagal validasi tidak meninggalkan
                        // rain_enabled=1 yang diulang supervisor.
                        if action == "start" {
                            st.bakso.lock().unwrap().rain_enabled = false;
                        }
                        bakso_save(st);
                        err(stream, 400, &e); return;
                    }
                    bakso_save(st);
                    if action == "start" {
                        match rain_enqueue_start(st, "menu Stream Key") {
                            Ok((_, m)) => msg = m,
                            Err(e) => { err(stream, 400, &e); return; }
                        }
                    } else if proc_running(st, &format!("app:{}", RAIN_APP)) {
                        // Server/key berubah saat jalan: restart
                        // hujan saja async, live utama tidak disentuh.
                        match rain_enqueue_restart(st, "pengaturan Hujan disimpan", false) {
                            Ok((_, m)) => msg = format!("Pengaturan Hujan ASMR tersimpan. {}", m),
                            Err(e) => { err(stream, 400, &e); return; }
                        }
                    } else {
                        msg = "Pengaturan Hujan ASMR tersimpan. Tekan Start live kedua untuk jalan.".into();
                    }
                }
                "stop" => {
                    match rain_enqueue_stop(st, false, "menu Stream Key") {
                        Ok((_, m)) => msg = m,
                        Err(e) => { err(stream, 400, &e); return; }
                    }
                }
                "clear" => {
                    match rain_enqueue_stop(st, true, "menu Stream Key") {
                        Ok((_, m)) => msg = m,
                        Err(e) => { err(stream, 400, &e); return; }
                    }
                }
                _ => { err(stream, 400, "Aksi Hujan ASMR tidak dikenal"); return; }
            }
            json(stream, 200, format!("{{\"ok\":true,\"rain\":{},\"msg\":\"{}\"}}",
                rain_json(st), jesc(&msg)));
        }
        ("POST", "/api/bakso/action") => {
            let action = f.get("action").cloned().unwrap_or_default();
                        let r = match action.as_str() {
                "start" => bakso_start(st),
                "stop" => app_stop_manual(st, BAKSO_APP),
                "restart" => { let _ = bakso_stop(st); bakso_start(st) }
                _ => Err("Aksi tidak dikenal".into()),
            };
            match r {
                Ok(()) => json(stream, 200, "{\"ok\":true,\"msg\":\"Warung Bakso jalan\"}".into()),
                // v1.0.160 Start saat sudah jalan = info hijau,
                // bukan gagal merah.
                Err(e) if action == "start" && e.contains("sudah jalan") =>
                    json(stream, 200, "{\"ok\":true,\"already_running\":true,\"msg\":\"Warung Bakso sudah jalan, tidak dobel\"}".into()),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/bakso/test") => {
            // Kirim event contoh ke aplikasi warung bakso yang sedang jalan
            if !proc_running(st, &format!("app:{}", BAKSO_APP)) {
                err(stream, 400, "Warung Bakso belum jalan. Tekan Start dulu, baru Tes/Coba.");
                return;
            }
            let contoh = [("Penonton Tes", "bakso satu bang!"), ("Penonton Tes", "like"),
                          ("Penonton Tes", "subscribe"), ("Penonton Tes", "share")];
            let mut gagal = String::new();
            for (nama, teks) in contoh {
                let body = format!("{{\"name\":\"{}\",\"text\":\"{}\"}}", nama, teks);
                let req = format!("POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                  body.len(), body);
                let addr = "127.0.0.1:8765".parse().unwrap();
                match TcpStream::connect_timeout(&addr, Duration::from_secs(3)) {
                    Ok(mut c) => {
                        let _ = c.set_read_timeout(Some(Duration::from_secs(3)));
                        if c.write_all(req.as_bytes()).is_err() { gagal = "gagal mengirim event tes".into(); break; }
                        let mut resp = String::new();
                        let _ = c.read_to_string(&mut resp);
                        if !resp.contains("\"ok\":true") { gagal = "aplikasi tidak menjawab event tes".into(); break; }
                    }
                    Err(_) => { gagal = "aplikasi belum siap menerima event (port 8765 tidak menjawab), tunggu sebentar lalu coba lagi".into(); break; }
                }
                std::thread::sleep(Duration::from_millis(700));
            }
            if gagal.is_empty() {
                json(stream, 200, "{\"ok\":true,\"msg\":\"Event contoh terkirim: pelanggan datang, like, subscribe, share. Lihat live-nya.\"}".into());
            } else { err(stream, 400, &gagal); }
        }
        ("POST", "/api/bakso/uji-ramai") => {
            // Mode Uji Ramai: live asli langsung sangat ramai sementara
            // dengan pelanggan contoh (tanpa label (uji) sejak v1.0.126). Game menjamin data
            // asli tidak berubah (uang/terlayani/level/stok/poin/database
            // penonton/state tersimpan tidak disentuh pelanggan uji) dan
            // mati otomatis 10 menit. Payload juga membawa name/text
            // Panel supaya handler game lama (sebelum hot-reload selesai)
            // tetap meneruskannya sebagai event yang dikenali scene baru.
            let on = f.get("on").map(|v| v == "1").unwrap_or(false);
            if let Err(e) = bakso_uji_apply(st, on,
                if on { "mode Uji Ramai Warung Bakso dihidupkan dari panel (10 menit, data asli aman)" }
                else { "mode Uji Ramai Warung Bakso dimatikan dari panel" }) {
                err(stream, 400, &e); return;
            }
            json(stream, 200, format!("{{\"ok\":true,\"uji_ramai\":{},\"uji_sisa_detik\":{},\"msg\":\"{}\"}}",
                on, if on { 600 } else { 0 },
                if on { "Uji Ramai hidup: live langsung sangat ramai dengan pelanggan contoh. Uang, poin, dan data penonton asli tidak berubah. Mati otomatis 10 menit, atau tekan tombolnya lagi untuk mematikan." }
                else { "Uji Ramai dimatikan: pelanggan contoh pulang, warung kembali normal." }));
        }
        ("GET", "/api/wordpress") => {
            let w = st.wp.lock().unwrap().clone();
            let state = st.install_state.lock().unwrap().get("wordpress").cloned().unwrap_or_default();
            let show = { let mut s = st.wp_show_pass.lock().unwrap(); let v = *s; if v { *s = false; } v };
            // password eksternal tidak pernah ditampilkan; password acak lokal sekali saja
            let pass = if show && !w.external() { jesc(&w.pass) } else { String::new() };
            // Status WP_SECRETS_KEY saja; nilainya tidak pernah keluar panel.
            let secrets_ready = {
                let folder = st.sites.lock().unwrap().iter()
                    .find(|s| s.name == w.site).map(|s| s.folder.clone());
                folder.map(|f| fs::read_to_string(Path::new(&f).join("wp-config.php"))
                    .map(|t| wp_secrets_key_ready(&t)).unwrap_or(false)).unwrap_or(false)
            };
            json(stream, 200, format!("{{\"ok\":true,\"installed\":{},\"site\":\"{}\",\"db\":\"{}\",\"user\":\"{}\",\"pass\":\"{}\",\"state\":\"{}\",\"db_mode\":\"{}\",\"db_host\":\"{}\",\"db_port\":{},\"db_ssl\":{},\"db_ssl_ca\":{},\"db_running\":{},\"mariadb_running\":{},\"php_running\":{},\"ext_host\":\"{}\",\"ext_port\":{},\"ext_db\":\"{}\",\"ext_user\":\"{}\",\"ext_ssl\":{},\"wp_secrets_key\":{}}}",
                !w.site.is_empty(), jesc(&w.site), jesc(&w.db), jesc(&w.user), pass, state,
                w.db_mode, jesc(&w.db_host), w.db_port, w.db_ssl, w.db_ssl_ca,
                wp_db_running(st), mariadb_running(),
                !w.site.is_empty() && proc_running(st, &format!("php:{}", w.site)),
                jesc(&w.ext_host), w.ext_port, jesc(&w.ext_db), jesc(&w.ext_user), w.ext_ssl,
                secrets_ready));
        }
        ("POST", "/api/wordpress/test-db") => {
            // Tes saja, tidak menyimpan apa pun (password/CA tidak disimpan di sini).
            let choice = match wp_choice_from_form(st, &f) {
                Ok(c) if c.external() => c,
                Ok(_) => { err(stream, 400, "Pilih database eksternal dulu untuk tes koneksi"); return; }
                Err(e) => { err(stream, 400, &e); return; }
            };
            let ca_temp;
            let ca_ref: Option<PathBuf> = if !choice.ssl_ca_pem.is_empty() {
                match wp_write_ca_temp(st, &choice.ssl_ca_pem) {
                    Ok(p) => { ca_temp = p; Some(ca_temp) }
                    Err(e) => { err(stream, 500, &e); return; }
                }
            } else {
                let w = st.wp.lock().unwrap().clone();
                if w.external() && w.db_ssl_ca && wp_ca_path(st).exists() { Some(wp_ca_path(st)) } else { None }
            };
            let r = wp_test_external(&choice, ca_ref.as_deref());
            if let Some(t) = &ca_ref {
                if *t != wp_ca_path(st) { let _ = fs::remove_file(t); }
            }
            match r {
                Ok(msg) => { elog(st, &format!("tes koneksi database eksternal {}:{} berhasil", choice.host, choice.port));
                             json(stream, 200, format!("{{\"ok\":true,\"msg\":\"{}\"}}", jesc(&msg))); }
                Err(e) => { elog(st, &format!("PERINGATAN tes koneksi database eksternal {}:{} gagal", choice.host, choice.port));
                            err(stream, 502, &e); }
            }
        }
        ("POST", "/api/wordpress/admin-login") => {
            // Login sebagai Admin WordPress sekali klik dari panel:
            // token acak sekali pakai (5 menit) ditulis sebagai hash ke
            // mu-plugin; plugin menghapus dirinya sesudah dipakai/gagal.
            // Hanya bisa dibuat dari panel yang sudah login (authed di atas).
            let w = st.wp.lock().unwrap().clone();
            if w.site.is_empty() { err(stream, 404, "WordPress belum terpasang"); return; }
            let site = st.sites.lock().unwrap().iter().find(|s| s.name == w.site)
                .map(|s| Site { name: s.name.clone(), folder: s.folder.clone(), kind: s.kind.clone(), port: s.port, domain: s.domain.clone(), primary: s.primary });
            let site = match site { Some(s) => s, None => { err(stream, 404, "Situs WordPress tidak ada"); return; } };
            // Pastikan PHP+DB jalan supaya login langsung berhasil.
            let start_r = if w.external() { ensure_php(st, &site) }
                else { ensure_mariadb(st).and_then(|_| ensure_php(st, &site)) };
            if let Err(e) = start_r { err(stream, 502, &format!("WordPress tidak bisa dijalankan: {}", e)); return; }
            let token = match rand_token() {
                Ok(t) => t,
                Err(e) => { err(stream, 500, &format!("Token login WordPress tidak bisa dibuat: {}", e)); return; }
            };
            let hash = hex(&sha256(token.as_bytes()));
            let expiry = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs()).unwrap_or(0) + 300;
            let dir = Path::new(&site.folder).join("wp-content").join("mu-plugins");
            if let Err(e) = fs::create_dir_all(&dir) {
                err(stream, 500, &format!("Folder mu-plugins tidak bisa dibuat: {}", e)); return;
            }
            let php = format!(r#"<?php
// Hozin Panel: login admin sekali pakai. File ini menghapus dirinya
// sesudah dipakai atau kedaluwarsa. Jangan dibagikan.
add_action('init', function () {{
    if (!isset($_GET['hozin_login'])) return;
    $file = __FILE__;
    $ok = time() <= {expiry}
        && hash_equals('{hash}', hash('sha256', (string) $_GET['hozin_login']));
    @unlink($file);
    if (!$ok) return;
    $admins = get_users(['role' => 'administrator', 'number' => 1, 'orderby' => 'ID']);
    if (!$admins) {{ wp_safe_redirect(admin_url('install.php')); exit; }}
    wp_set_current_user($admins[0]->ID);
    wp_set_auth_cookie($admins[0]->ID, true);
    wp_safe_redirect(admin_url());
    exit;
}});
"#, expiry = expiry, hash = hash);
            let path = dir.join("hozin-panel-login.php");
            let tmp = dir.join(".hozin-panel-login.tmp");
            if let Err(e) = fs::write(&tmp, php).and_then(|_| fs::rename(&tmp, &path)) {
                err(stream, 500, &format!("Plugin login tidak bisa ditulis: {}", e)); return;
            }
            { use std::os::unix::fs::PermissionsExt;
              let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)); }
            elog(st, "tautan login admin WordPress sekali pakai dibuat dari panel (berlaku 5 menit)");
            json(stream, 200, format!("{{\"ok\":true,\"url\":\"/?hozin_login={}\",\"msg\":\"Tautan login admin sekali pakai, berlaku 5 menit\"}}", token));
        }
        ("POST", "/api/wordpress/action") => {
            let action = f.get("action").cloned().unwrap_or_default();
            let w = st.wp.lock().unwrap().clone();
            if w.site.is_empty() { err(stream, 404, "WordPress belum terpasang"); return; }
            let site = st.sites.lock().unwrap().iter().find(|s| s.name == w.site)
                .map(|s| Site { name: s.name.clone(), folder: s.folder.clone(), kind: s.kind.clone(), port: s.port, domain: s.domain.clone(), primary: s.primary });
            // mode eksternal: Start/Stop/Restart hanya PHP, MariaDB lokal tidak disentuh
            let start = |st: &Arc<State>, s: &Site| -> Result<(), String> {
                if w.external() { ensure_php(st, s) } else { ensure_mariadb(st).and_then(|_| ensure_php(st, s)) }
            };
            let r = match (action.as_str(), site) {
                ("start", Some(s)) => start(st, &s),
                ("stop", _) => { let _ = stop_proc(st, &format!("php:{}", w.site));
                    if w.external() { Ok(()) } else { stop_mariadb(st) } }
                ("restart", Some(s)) => { let _ = stop_proc(st, &format!("php:{}", w.site));
                    if !w.external() { let _ = stop_mariadb(st); }
                    start(st, &s) }
                _ => Err("Aksi tidak dikenal / situs tidak ada".into()),
            };
            match r { Ok(()) => json(stream, 200, "{\"ok\":true}".into()), Err(e) => err(stream, 400, &e) }
        }
        // ---- Situs ----
        ("GET", "/api/sites") => {
            let sites = st.sites.lock().unwrap();
            let items: Vec<String> = sites.iter().map(|s| format!(
                "{{\"name\":\"{}\",\"folder\":\"{}\",\"kind\":\"{}\",\"port\":{},\"domain\":\"{}\",\"primary\":{},\"running\":{},\"pid\":{}}}",
                jesc(&s.name), jesc(&s.folder), s.kind, s.port, jesc(&s.domain), s.primary,
                s.kind == "php" && proc_running(st, &format!("php:{}", s.name)),
                proc_pid(st, &format!("php:{}", s.name)))).collect();
            json(stream, 200, format!("{{\"ok\":true,\"items\":[{}]}}", items.join(",")));
        }
        ("POST", "/api/sites") => {
            let name = f.get("name").cloned().unwrap_or_default().trim().to_lowercase()
                .chars().filter(|c| c.is_alphanumeric() || *c == '-').collect::<String>();
            let kind = f.get("kind").cloned().unwrap_or_else(|| "static".into());
            let domain = f.get("domain").cloned().unwrap_or_default().trim().to_lowercase();
            if name.is_empty() { err(stream, 400, "Nama situs kosong"); return; }
            let folder = f.get("folder").cloned().filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| st.home.join("sites").join(&name).to_string_lossy().into_owned());
            let port: u16 = f.get("port").and_then(|v| v.parse().ok()).unwrap_or_else(|| {
                let used: Vec<u16> = st.sites.lock().unwrap().iter().map(|s| s.port).collect();
                (8100..8200).find(|p| !used.contains(p)).unwrap_or(8199)
            });
            let _ = fs::create_dir_all(&folder);
            // file contoh kalau folder kosong
            let idx_html = Path::new(&folder).join("index.html");
            let idx_php = Path::new(&folder).join("index.php");
            if !idx_html.exists() && !idx_php.exists() {
                if kind == "php" {
                    let _ = fs::write(&idx_php, format!("<?php echo \"<h1>Situs {} jalan!</h1><p>PHP \".PHP_VERSION.\"</p>\"; ?>\n", name));
                } else if kind == "static" {
                    let _ = fs::write(&idx_html, format!("<h1>Situs {} jalan!</h1>\n", name));
                }
            }
            let primary = f.get("primary").map(|v| v == "1").unwrap_or(false);
            {
                let mut sites = st.sites.lock().unwrap();
                let was_primary = sites.iter().any(|s| s.name == name && s.primary);
                sites.retain(|s| s.name != name);
                if primary { for x in sites.iter_mut() { x.primary = false; } }
                sites.push(Site { name: name.clone(), folder, kind, port, domain, primary: primary || was_primary });
            }
            st.save_sites();
            json(stream, 200, format!("{{\"ok\":true,\"name\":\"{}\",\"port\":{}}}", jesc(&name), port));
        }
        ("POST", "/api/sites/primary") => {
            let name = f.get("name").cloned().unwrap_or_default();
            let mut sites = st.sites.lock().unwrap();
            if !sites.iter().any(|s| s.name == name) { err(stream, 404, "Situs tidak ada"); return; }
            for x in sites.iter_mut() { x.primary = x.name == name; }
            drop(sites);
            st.save_sites();
            json(stream, 200, "{\"ok\":true}".into());
        }
        ("POST", "/api/sites/delete") => {
            let name = f.get("name").cloned().unwrap_or_default();
            let _ = stop_proc(st, &format!("php:{}", name));
            st.sites.lock().unwrap().retain(|s| s.name != name);
            st.save_sites();
            json(stream, 200, "{\"ok\":true}".into());
        }
        ("POST", "/api/sites/action") => {
            let name = f.get("name").cloned().unwrap_or_default();
            let action = f.get("action").cloned().unwrap_or_default();
            let site = st.sites.lock().unwrap().iter().find(|s| s.name == name)
                .map(|s| Site { name: s.name.clone(), folder: s.folder.clone(), kind: s.kind.clone(), port: s.port, domain: s.domain.clone(), primary: s.primary });
            match site {
                None => err(stream, 404, "Situs tidak ada"),
                Some(s) => {
                    let r = match action.as_str() {
                        "start" => ensure_php(st, &s),
                        "stop" => stop_proc(st, &format!("php:{}", name)),
                        "restart" => { let _ = stop_proc(st, &format!("php:{}", name)); ensure_php(st, &s) }
                        _ => Err("Aksi tidak dikenal".into()),
                    };
                    match r { Ok(()) => json(stream, 200, "{\"ok\":true}".into()), Err(e) => err(stream, 400, &e) }
                }
            }
        }
        ("GET", "/api/sites/log") => {
            let name = q.get("name").cloned().unwrap_or_default();
            json(stream, 200, format!("{{\"ok\":true,\"log\":\"{}\"}}", jesc(&tail_log(st, &format!("php:{}", name), 200))));
        }
        // ---- Aplikasi / proses ----
        ("GET", "/api/apps") => {
            // v1.0.123: Hujan ASMR selalu tampil sebagai kartu
            // bawaan sesudah Warung Bakso (live utama + live
            // kedua berdampingan); entri apps.tsv bernama sama
            // (buatan manual lama) tidak didobel.
            let mut items: Vec<String> = Vec::new();
            let mut rain_pos: Option<usize> = None;
            {
                let apps = st.apps.lock().unwrap();
                for a in apps.iter() {
                    if a.name == RAIN_APP { continue; }
                    items.push(format!(
                        "{{\"name\":\"{}\",\"command\":\"{}\",\"cwd\":\"{}\",\"running\":{},\"pid\":{},\"autostart\":{},\"manual_off\":{}}}",
                        jesc(&a.name), jesc(&a.command), jesc(&a.cwd), proc_running(st, &format!("app:{}", a.name)), proc_pid(st, &format!("app:{}", a.name)), a.autostart, manual_off_contains(st, &format!("app:{}", a.name))));
                    if a.name == BAKSO_APP { rain_pos = Some(items.len()); }
                }
            }
            match rain_pos {
                Some(pos) => items.insert(pos, rain_app_json(st)),
                None => items.push(rain_app_json(st)),
            }
            json(stream, 200, format!("{{\"ok\":true,\"items\":[{}]}}", items.join(",")));
        }
        ("POST", "/api/apps") => {
            let name = f.get("name").cloned().unwrap_or_default().trim().to_string();
            let command = f.get("command").cloned().unwrap_or_default();
            let cwd = f.get("cwd").cloned().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "/root".into());
            if name.is_empty() || command.trim().is_empty() { err(stream, 400, "Nama & perintah wajib diisi"); return; }
            if name == RAIN_APP { err(stream, 400, "Nama hujan-asmr dicadangkan untuk live kedua Hujan ASMR bawaan panel; atur di menu Stream Key"); return; }
            let autostart = f.get("autostart").map(|v| v == "1").unwrap_or(false);
            {
                let mut apps = st.apps.lock().unwrap();
                apps.retain(|a| a.name != name);
                apps.push(App { name, command, cwd, autostart });
            }
            st.save_apps();
            json(stream, 200, "{\"ok\":true}".into());
        }
        ("POST", "/api/apps/update") => {
            let old = f.get("old_name").cloned().unwrap_or_default().trim().to_string();
            let name = f.get("name").cloned().unwrap_or_default().trim().to_string();
            let command = f.get("command").cloned().unwrap_or_default();
            let cwd = f.get("cwd").cloned().filter(|x| !x.trim().is_empty()).unwrap_or_else(|| "/root".into());
            if old.is_empty() || name.is_empty() || command.trim().is_empty() { err(stream, 400, "Nama lama, nama & perintah wajib diisi"); return; }
            if old == RAIN_APP || name == RAIN_APP { err(stream, 400, "Hujan ASMR bawaan panel tidak bisa diedit dari Aplikasi; server + stream key kedua diatur di menu Stream Key"); return; }
            if name.contains('\t') || name.contains('\n') || command.contains('\t') || command.contains('\n') || cwd.contains('\t') || cwd.contains('\n') {
                err(stream, 400, "Nama/perintah/folder tidak boleh mengandung tab atau baris baru"); return;
            }
            let autostart = f.get("autostart").map(|v| v == "1").unwrap_or(false);
            let was_running = proc_running(st, &format!("app:{}", old));
            {
                let mut apps = st.apps.lock().unwrap();
                if !apps.iter().any(|a| a.name == old) { err(stream, 404, "Aplikasi tidak ada"); return; }
                if apps.iter().any(|a| a.name == name && a.name != old) {
                    err(stream, 400, "Nama aplikasi sudah dipakai aplikasi lain"); return;
                }
            }
            if was_running { let _ = stop_proc(st, &format!("app:{}", old)); }
            {
                let mut apps = st.apps.lock().unwrap();
                if let Some(a) = apps.iter_mut().find(|a| a.name == old) {
                    a.name = name.clone(); a.command = command; a.cwd = cwd; a.autostart = autostart;
                }
            }
            st.save_apps();
            elog(st, &format!("aplikasi '{}' diedit menjadi '{}'{}", old, name, if was_running { " (dihentikan dulu)" } else { "" }));
            let msg = if was_running {
                format!("Aplikasi '{}' tersimpan. Karena sedang jalan, prosesnya dihentikan dulu — tekan Start untuk menjalankan lagi.", name)
            } else { format!("Aplikasi '{}' tersimpan.", name) };
            json(stream, 200, format!("{{\"ok\":true,\"msg\":\"{}\",\"was_running\":{}}}", jesc(&msg), was_running));
        }
        ("POST", "/api/apps/delete") => {
            let name = f.get("name").cloned().unwrap_or_default();
            if name == RAIN_APP { err(stream, 400, "Hujan ASMR bawaan panel tidak bisa dihapus; matikan lewat Stop/auto-start di kartu ini atau menu Stream Key"); return; }
            let _ = stop_proc(st, &format!("app:{}", name));
            manual_off_set(st, &format!("app:{}", name), false);
            st.apps.lock().unwrap().retain(|a| a.name != name);
            st.save_apps();
            json(stream, 200, "{\"ok\":true}".into());
        }
        ("POST", "/api/apps/autostart") => {
            let name = f.get("name").cloned().unwrap_or_default();
            let on = f.get("autostart").map(|v| v == "1").unwrap_or(false);
            if name == RAIN_APP {
                // Auto-start Hujan = rain_enabled (persisten):
                // nyala = supervisor menghidupkan + menjaga live
                // kedua; mati = live kedua ikut berhenti.
                if on {
                    match rain_enqueue_start(st, "auto-start menu Aplikasi") {
                        Ok((id, msg)) => { json(stream, 200, format!("{{\"ok\":true,\"async\":true,\"action_id\":{},\"msg\":\"Auto-start Hujan ASMR diaktifkan. {}\"}}", id, jesc(&msg))); return; }
                        Err(e) => { err(stream, 400, &e); return; }
                    }
                } else {
                    match rain_enqueue_stop(st, false, "auto-start menu Aplikasi dimatikan") {
                        Ok((id, msg)) => { json(stream, 200, format!("{{\"ok\":true,\"async\":true,\"action_id\":{},\"msg\":\"Auto-start Hujan ASMR dimatikan. {}\"}}", id, jesc(&msg))); return; }
                        Err(e) => { err(stream, 400, &e); return; }
                    }
                }
            }
            let found = {
                let mut apps = st.apps.lock().unwrap();
                match apps.iter_mut().find(|a| a.name == name) {
                    Some(a) => { a.autostart = on; true } None => false,
                }
            };
            if !found { err(stream, 404, "Aplikasi tidak ada"); return; }
            st.save_apps();
            elog(st, &format!("auto-start aplikasi '{}' {}", name, if on { "diaktifkan" } else { "dimatikan" }));
            json(stream, 200, "{\"ok\":true}".into());
        }
        ("POST", "/api/apps/action") => {
            let name = f.get("name").cloned().unwrap_or_default();
            let action = f.get("action").cloned().unwrap_or_default();
            if name == RAIN_APP {
                let r = match action.as_str() {
                    "start" => rain_enqueue_start(st, "menu Aplikasi"),
                    "stop" => rain_enqueue_stop(st, false, "menu Aplikasi"),
                    "restart" => rain_enqueue_restart(st, "menu Aplikasi", false),
                    _ => Err("Aksi tidak dikenal".into()),
                };
                match r {
                    Ok((id, msg)) => json(stream, 200, format!("{{\"ok\":true,\"async\":true,\"action_id\":{},\"msg\":\"{}\"}}", id, jesc(&msg))),
                    Err(e) => err(stream, 400, &e),
                }
                return;
            }
            let app = st.apps.lock().unwrap().iter().find(|a| a.name == name)
                .map(|a| (a.command.clone(), a.cwd.clone()));
            match app {
                None => err(stream, 404, "Aplikasi tidak ada"),
                Some((cmd, cwd)) => {
                    let key = format!("app:{}", name);
                    let r = match action.as_str() {
                        "start" if name == BAKSO_APP => bakso_start(st),
                        "start" => start_proc(st, &key, &cmd, &cwd),
                        "stop" => app_stop_manual(st, &name),
                        "restart" if name == BAKSO_APP => { let _ = bakso_stop(st); bakso_start(st) }
                        "restart" => { let _ = stop_proc(st, &key); start_proc(st, &key, &cmd, &cwd) }
                        _ => Err("Aksi tidak dikenal".into()),
                    };
                    match r {
                        Ok(()) => json(stream, 200, "{\"ok\":true,\"msg\":\"Aplikasi jalan\"}".into()),
                        Err(e) if action == "start" && e.to_lowercase().contains("sudah jalan") =>
                            json(stream, 200, format!("{{\"ok\":true,\"already_running\":true,\"msg\":\"{} sudah jalan, tidak dobel\"}}", jesc(&name))),
                        Err(e) => err(stream, 400, &e),
                    }
                }
            }
        }
        ("GET", "/api/apps/log") => {
            let name = q.get("name").cloned().unwrap_or_default();
            json(stream, 200, format!("{{\"ok\":true,\"log\":\"{}\"}}", jesc(&tail_log(st, &format!("app:{}", name), 200))));
        }
        ("GET", "/api/logs") => {
            json(stream, 200, format!("{{\"ok\":true,\"log\":\"{}\"}}",
                jesc(&tail_file(&st.home.join("panel.log"), 200))));
        }
        ("GET", "/api/warnings") => {
            let w: Vec<String> = warnings(st).iter().map(|x| format!("\"{}\"", jesc(x))).collect();
            json(stream, 200, format!("{{\"ok\":true,\"items\":[{}]}}", w.join(",")));
        }
        ("GET", "/api/gpu") => {
            json(stream, 200, gpu_json(st));
        }
        ("POST", "/api/gpu") => {
            let host = f.get("host").cloned().unwrap_or_default().trim().to_string();
            let user = f.get("user").cloned().unwrap_or_default().trim().to_string();
            let model = f.get("model").cloned().unwrap_or_default().trim().to_string();
            let port: u16 = f.get("port").and_then(|v| v.trim().parse().ok()).unwrap_or(0);
            let auth = f.get("auth").cloned().unwrap_or_default();
            let mode = f.get("mode").cloned().unwrap_or_else(|| "ssh".into());
            let ep_url_raw = f.get("endpoint_url").cloned().unwrap_or_default();
            let ep_model = f.get("endpoint_model").cloned().unwrap_or_default().trim().to_string();
            let ep_url = if ep_url_raw.trim().is_empty() { Ok(String::new()) }
                else { gpu_normalize_endpoint_url(&ep_url_raw) };
            let key_raw = f.get("private_key").cloned().unwrap_or_default();
            let key_baru = if key_raw.trim().is_empty() { Ok(String::new()) }
                else { gpu_normalize_pem(&key_raw) };
            if mode != "ssh" && mode != "endpoint" {
                err(stream, 400, "Mode GPU tidak valid (SSH atau Endpoint AI)");
            } else if auth != "key" && auth != "password" {
                err(stream, 400, "Cara login SSH tidak valid (kunci .pem atau password)");
            } else if let Err(e) = &key_baru {
                err(stream, 400, e);
            } else if let Err(e) = &ep_url {
                err(stream, 400, e);
            } else if mode == "endpoint" && ep_url.as_ref().map(|u| u.is_empty()).unwrap_or(true) {
                err(stream, 400, "Base URL endpoint belum diisi (mis. https://mcp.ayootech.com/v1)");
            } else if mode == "endpoint" && !gpu_valid_model(&ep_model) {
                err(stream, 400, "Nama model endpoint tidak valid (mis. gpu:<id-sewa>)");
            } else if !host.is_empty() && !gpu_valid_host(&host) {
                err(stream, 400, "Host SSH tidak valid (isi IP/hostname GPU sewaan, tanpa spasi)");
            } else if !gpu_valid_user(&user) {
                err(stream, 400, "User SSH tidak valid");
            } else if !gpu_valid_model(&model) {
                err(stream, 400, "Nama model tidak valid");
            } else if port == 0 {
                err(stream, 400, "Port SSH tidak valid (1-65535)");
            } else {
                {
                    let mut g = st.gpu.lock().unwrap();
                    g.host = host; g.port = port; g.user = user; g.model = model;
                    g.auth = auth;
                    let pass = f.get("password").cloned().unwrap_or_default();
                    if !pass.is_empty() { g.password = pass; }
                    if f.get("clear_password").map(|v| v == "1").unwrap_or(false) {
                        g.password.clear();
                    }
                    if let Ok(k) = &key_baru {
                        if !k.is_empty() { g.private_key = k.clone(); }
                    }
                    if f.get("clear_private_key").map(|v| v == "1").unwrap_or(false) {
                        g.private_key.clear();
                    }
                    g.mode = mode;
                    if let Ok(u) = &ep_url { g.endpoint_url = u.clone(); }
                    g.endpoint_model = ep_model;
                    let ep_key = f.get("endpoint_key").cloned().unwrap_or_default();
                    if !ep_key.trim().is_empty() { g.endpoint_key = ep_key.trim().into(); }
                    if f.get("clear_endpoint_key").map(|v| v == "1").unwrap_or(false) {
                        g.endpoint_key.clear();
                    }
                    g.telegram_ai = f.get("telegram_ai").map(|v| v == "1" || v == "true").unwrap_or(false);
                    if g.status == "belum diatur"
                        && ((g.mode == "endpoint" && !g.endpoint_url.is_empty())
                            || (g.mode != "endpoint" && !g.host.is_empty())) {
                        g.status = "tersimpan, belum dites".into();
                    }
                }
                gpu_save(st);
                gpu_log(st, "pengaturan GPU Sewaan disimpan (password/kunci .pem/API key terenkripsi)");
                elog(st, "pengaturan GPU Sewaan disimpan");
                json(stream, 200, gpu_json(st));
            }
        }
        ("POST", "/api/gpu/test") => {
            match gpu_test(st) {
                Ok(out) => json(stream, 200, format!("{{\"ok\":true,\"msg\":\"{}\"}}", jesc(&out))),
                Err(e) => { gpu_log(st, &format!("tes koneksi gagal: {}", e)); err(stream, 400, &e); }
            }
        }
        ("POST", "/api/gpu/install") => {
            match gpu_install_async(st) {
                Ok(m) => json(stream, 200, format!("{{\"ok\":true,\"msg\":\"{}\"}}", jesc(&m))),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/gpu/chat") => {
            // Job async: langsung kembali, UI polling /api/gpu.
            let prompt = f.get("prompt").cloned().unwrap_or_default();
            match gpu_chat_start(st, &prompt) {
                Ok(job) => json(stream, 200, format!(
                    "{{\"ok\":true,\"job\":{},\"state\":\"running\"}}", job)),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("GET", "/api/telegram") => {
            let tg = st.telegram.lock().unwrap().clone();
            let masked = mask_token(&tg.token);
            json(stream, 200, format!("{{\"ok\":true,\"token_masked\":\"{}\",\"chat_id\":\"{}\",\"interval_hours\":{},\"enabled\":{},\"last_backup\":{},\"last_result\":\"{}\",{}}}",
                jesc(&masked), jesc(&tg.chat_id), tg.interval_hours, tg.enabled, tg.last_backup, jesc(&tg.last_result), tg_bot_json_fields(st)));
        }
        ("POST", "/api/telegram") => {
            {
                let mut tg = st.telegram.lock().unwrap();
                let token = f.get("token").cloned().unwrap_or_default();
                if !token.trim().is_empty() && !token.contains('…') && tg.token != token.trim() {
                    tg.token = token.trim().into();
                    tg.bot_username.clear(); tg.bot_name.clear(); tg.bot_checked_at = 0;
                }
                tg.chat_id = f.get("chat_id").cloned().unwrap_or_default().trim().into();
                tg.interval_hours = f.get("interval_hours").and_then(|v| v.parse().ok()).unwrap_or(6).max(1);
                tg.enabled = f.get("enabled").map(|v| v == "1" || v == "true").unwrap_or(false);
            }
            tg_save(st);
            elog(st, "pengaturan backup Telegram disimpan");
            json(stream, 200, "{\"ok\":true}".into());
        }
        ("POST", "/api/telegram/test") => {
            let tg = st.telegram.lock().unwrap().clone();
            let host = fs::read_to_string("/etc/hostname").unwrap_or_default().trim().to_string();
            let args = vec!["-d".into(), format!("chat_id={}", tg.chat_id),
                "--data-urlencode".into(), format!("text=Tes dari Panel Server {}: sambungan Telegram jalan.", host)];
            match tg_api(&tg, "sendMessage", &args) {
                Ok(_) => { elog(st, "tes Telegram berhasil"); json(stream, 200, "{\"ok\":true,\"msg\":\"Pesan tes terkirim\"}".into()); }
                Err(e) => { elog(st, &format!("PERINGATAN tes Telegram gagal: {}", e)); err(stream, 400, &e); }
            }
        }
        ("POST", "/api/telegram/backup") => {
            match do_backup(st) {
                Ok(m) => json(stream, 200, format!("{{\"ok\":true,\"msg\":\"{}\"}}", jesc(&m))),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/secrets/rotate") => {
            // Rotasi kunci perangkat wajib password admin (sesi saja
            // tidak cukup untuk operasi kunci).
            let pass = f.get("password").cloned().unwrap_or_default();
            if !check_pass(st, &pass) {
                security_alert_req(st, req, "password/token/stream key",
                    "Password admin salah untuk rotasi kunci",
                    "Rotasi kunci dibatalkan.", None, true);
                err(stream, 401, "Password admin salah; rotasi kunci dibatalkan");
            } else {
                match secret_rotate(st) {
                    Ok(()) => json(stream, 200, "{\"ok\":true,\"msg\":\"Kunci perangkat dirotasi; semua stream key/token dienkripsi ulang\" }".into()),
                    Err(e) => err(stream, 500, &e),
                }
            }
        }
        ("POST", "/api/telegram/restore-upload") => {
            let name = q.get("name").cloned().unwrap_or_default();
            let safe = Path::new(&name).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
            if !(safe.ends_with(".tar.gz") || safe.contains(".tar.gz.part")) {
                err(stream, 400, "Berkas restore harus backup-*.tar.gz atau pecahannya .partNNN");
            } else {
                let dest = restore_inbox(st).join(&safe);
                match fs::write(&dest, &req.body) {
                    Ok(()) => json(stream, 200, format!("{{\"ok\":true,\"name\":\"{}\"}}", jesc(&safe))),
                    Err(e) => err(stream, 400, &e.to_string()),
                }
            }
        }
        ("POST", "/api/telegram/restore-run") => {
            match restore_from_inbox(st, f.get("password").map(|v| v.as_str()).unwrap_or("")) {
                Ok(m) => json(stream, 200, format!("{{\"ok\":true,\"msg\":\"{}\"}}", jesc(&m))),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/telegram/restore-telegram") => {
            match restore_from_telegram(st, f.get("password").map(|v| v.as_str()).unwrap_or("")) {
                Ok(m) => json(stream, 200, format!("{{\"ok\":true,\"msg\":\"{}\"}}", jesc(&m))),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("GET", "/api/update") => {
            let info = st.update.lock().unwrap().clone();
            json(stream, 200, update_json(st, &info));
        }
        ("POST", "/api/update/check") => {
            match check_update(st) {
                Ok(info) => json(stream, 200, update_json(st, &info)),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/update/auto") => {
            let on = f.get("enabled").map(|v| v == "1").unwrap_or(true);
            auto_update_set(&st.home, on);
            elog(st, &format!("auto-update panel {}", if on { "diaktifkan" } else { "dimatikan" }));
            if on { let st2 = st.clone(); std::thread::spawn(move || maybe_auto_update(&st2)); }
            let info = st.update.lock().unwrap().clone();
            json(stream, 200, update_json(st, &info));
        }
        ("POST", "/api/update/apply") => {
            let st2 = st.clone();
            std::thread::spawn(move || { let _ = apply_update(&st2); });
            json(stream, 200, "{\"ok\":true,\"msg\":\"Update dimulai\"}".into());
        }
        ("POST", "/api/update/webhook-secret") => {
            // Secret dibuat panel, tampil SEKALI untuk ditempel ke
            // GitHub repo Settings > Webhooks; sesudah itu tidak
            // pernah ditampilkan lagi (tersimpan mode 600, tersembunyi).
            // Gagal urandom = secret lama tetap berlaku, tidak diganti nol.
            let secret = match rand_token() {
                Ok(s) => s,
                Err(e) => { err(stream, 500, &format!("Secret webhook tidak bisa dibuat: {}", e)); return; }
            };
            github_webhook_secret_save(st, &secret);
            elog(st, "secret webhook GitHub dibuat/diganti (secret lama tidak berlaku)");
            json(stream, 200, format!("{{\"ok\":true,\"secret\":\"{}\"}}", secret));
        }
        ("POST", "/api/update/webhook-secret/delete") => {
            let _ = fs::remove_file(st.home.join("github-webhook.conf"));
            elog(st, "secret webhook GitHub dihapus; webhook rilis nonaktif, polling fallback tetap jalan");
            json(stream, 200, "{\"ok\":true}".into());
        }
        ("GET", "/api/agent-settings") => {
            let a = st.agent.lock().unwrap().clone();
            json(stream, 200, format!("{{\"ok\":true,\"mode\":\"{}\",\"has_token\":{}}}", a.mode, !a.token_hash.is_empty()));
        }
        ("POST", "/api/agent-settings") => {
            let mode = f.get("mode").cloned().unwrap_or_else(|| "off".into());
            if !["off", "read", "write"].contains(&mode.as_str()) { err(stream, 400, "Mode tidak dikenal"); return; }
            st.agent.lock().unwrap().mode = mode.clone();
            agent_save(st);
            elog(st, &format!("izin agen diubah ke: {}", mode));
            json(stream, 200, "{\"ok\":true}".into());
        }
        ("POST", "/api/agent-token") => {
            // Gagal urandom = token agen lama tetap berlaku.
            let token = match rand_token() {
                Ok(t) => format!("hzn_{}", t),
                Err(e) => { err(stream, 500, &format!("Token agen tidak bisa dibuat: {}", e)); return; }
            };
            st.agent.lock().unwrap().token_hash = hex(&sha256(token.as_bytes()));
            agent_save(st);
            elog(st, "token agen baru dibuat (token lama tidak berlaku)");
            json(stream, 200, format!("{{\"ok\":true,\"token\":\"{}\"}}", token));
        }
        ("POST", "/api/agent-token/revoke") => {
            st.agent.lock().unwrap().token_hash = String::new();
            agent_save(st);
            elog(st, "token agen dicabut");
            json(stream, 200, "{\"ok\":true}".into());
        }
        ("GET", "/api/plugins") => { json(stream, 200, plugin_list_json(st)); }
        ("POST", "/api/plugins/upload") => {
            match plugin_install_zip(st, &req.body) {
                Ok(m) => json(stream, 200, format!("{{\"ok\":true,\"msg\":\"{}\"}}", jesc(&m))),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/plugins/example") => {
            match plugin_example_install(st) {
                Ok(m) => json(stream, 200, format!("{{\"ok\":true,\"msg\":\"{}\"}}", jesc(&m))),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("POST", "/api/plugins/toggle") => {
            let id = f.get("id").cloned().unwrap_or_default();
            if !plugin_id_ok(&id) { err(stream, 400, "id plugin tidak valid"); return; }
            let mut state = plugin_state(st);
            let now = !state.get(&id).copied().unwrap_or(false);
            state.insert(id.clone(), now); plugin_state_save(st, &state);
            elog(st, &format!("plugin {} {}", id, if now { "diaktifkan" } else { "dinonaktifkan" }));
            json(stream, 200, format!("{{\"ok\":true,\"enabled\":{}}}", now));
        }
        ("POST", "/api/plugins/uninstall") => {
            let id = f.get("id").cloned().unwrap_or_default();
            if !plugin_id_ok(&id) { err(stream, 400, "id plugin tidak valid"); return; }
            let _ = fs::remove_dir_all(plugins_dir(st).join(&id));
            let mut state = plugin_state(st); state.remove(&id); plugin_state_save(st, &state);
            elog(st, &format!("plugin {} dihapus", id));
            json(stream, 200, "{\"ok\":true}".into());
        }
        ("POST", "/api/plugins/rollback") => {
            let id = f.get("id").cloned().unwrap_or_default();
            if !plugin_id_ok(&id) { err(stream, 400, "id plugin tidak valid"); return; }
            match plugin_latest_backup(st, &id) {
                Some(bak) => {
                    let dest = plugins_dir(st).join(&id);
                    let _ = fs::remove_dir_all(&dest);
                    match fs::rename(&bak, &dest) {
                        Ok(()) => { elog(st, &format!("plugin {} rollback ke versi sebelumnya", id)); json(stream, 200, "{\"ok\":true,\"msg\":\"Rollback selesai\"}".into()); }
                        Err(e) => err(stream, 400, &e.to_string()),
                    }
                }
                None => err(stream, 400, "Tidak ada cadangan versi sebelumnya"),
            }
        }
        ("POST", "/api/plugins/run") => {
            let id = f.get("id").cloned().unwrap_or_default();
            let action = f.get("action").cloned().unwrap_or_else(|| "run".into());
            let payload = f.get("payload").cloned().unwrap_or_default();
            match plugin_run(st, &id, &action, &payload) {
                Ok(out) => json(stream, 200, format!("{{\"ok\":true,\"output\":\"{}\"}}", jesc(&out))),
                Err(e) => err(stream, 400, &e),
            }
        }
        ("GET", "/api/plugins/ui") => {
            let id = q.get("id").cloned().unwrap_or_default();
            if !plugin_id_ok(&id) || !plugin_state(st).get(&id).copied().unwrap_or(false) {
                err(stream, 404, "Plugin nonaktif/tidak ada"); return;
            }
            let dir = plugins_dir(st).join(&id);
            let ui = plugin_manifest(&dir).map(|m| m.5).unwrap_or_default();
            if ui.is_empty() || ui.contains("..") { err(stream, 404, "Plugin tidak punya UI"); return; }
            match fs::read(dir.join(&ui)) {
                Ok(b) => respond(stream, 200, "text/html; charset=utf-8", &b, "Content-Security-Policy: sandbox allow-scripts allow-same-origin\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\n"),
                Err(_) => err(stream, 404, "UI plugin tidak ada"),
            }
        }
        _ => err(stream, 404, "Endpoint tidak dikenal"),
    }
}
/// Potong string ke maks `max_bytes` byte tanpa membelah karakter
/// UTF-8 (String::truncate panic bila batasnya di tengah karakter,
/// dan panic=abort mematikan panel).
fn truncate_utf8(s: &mut String, max_bytes: usize) {
    if s.len() <= max_bytes { return; }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) { end -= 1; }
    s.truncate(end);
}
/// Samarkan token untuk ditampilkan: 4 karakter pertama + 4 terakhir.
/// Berbasis karakter, bukan byte: token berisi karakter multibyte
/// tidak boleh membuat slice panic.
fn mask_token(token: &str) -> String {
    let chars: Vec<char> = token.chars().collect();
    if chars.is_empty() { return String::new(); }
    if chars.len() <= 8 { return "…".into(); }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{}…{}", head, tail)
}
fn run_timeout(cmd: &str, cwd: &str, secs: u64) -> String {
    // 1 byte ekstra dari batas tampil 200_000 sebagai penanda dipotong.
    const KEEP: usize = 200_001;
    let mut child = match Command::new("sh").arg("-c").arg(cmd)
        .current_dir(cwd).stdin(Stdio::null())
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(c) => c, Err(e) => return format!("gagal jalan: {}", e),
    };
    let pid = child.id();
    let deadline = Instant::now() + Duration::from_secs(secs);
    let timeout_msg = format!("[perintah dihentikan, lebih dari {} detik. Untuk proses lama pakai menu Aplikasi]", secs);
    let kill_tree = |pid: u32| {
        let _ = Command::new("sh").arg("-c")
            .arg(format!("pkill -KILL -P {} 2>/dev/null; kill -KILL {}", pid, pid)).status();
    };
    // Kuras stdout+stderr konkuren di thread sendiri sejak awal:
    // output > ukuran pipe (~64 KB, apalagi >1 MB) tidak deadlock
    // menunggu proses selesai. Yang disimpan dibatasi KEEP byte per
    // stream; sisanya tetap dikuras dan dibuang.
    let (tx, rx) = std::sync::mpsc::channel::<(bool, Vec<u8>)>();
    let mut readers = 0usize;
    let pipes: [(bool, Option<Box<dyn Read + Send>>); 2] = [
        (true, child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>)),
        (false, child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>)),
    ];
    for (is_stdout, pipe) in pipes {
        if let Some(mut pipe) = pipe {
            readers += 1;
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut buf: Vec<u8> = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    match pipe.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            if buf.len() < KEEP {
                                let take = (KEEP - buf.len()).min(n);
                                buf.extend_from_slice(&chunk[..take]);
                            }
                        }
                        Err(_) => break,
                    }
                }
                let _ = tx.send((is_stdout, buf));
            });
        }
    }
    drop(tx);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    kill_tree(pid);
                    let _ = child.kill();
                    let _ = child.wait();
                    // Thread pembaca ditinggal (detach): pipe tertutup
                    // saat proses mati, thread selesai sendiri.
                    return timeout_msg;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return format!("error: {}", e),
        }
    }
    // Proses selesai; tunggu kedua pipe EOF tapi tetap dalam batas
    // waktu (anak latar yang menahan pipe tidak menggantung panel).
    let mut out_bytes: Vec<u8> = Vec::new();
    let mut err_bytes: Vec<u8> = Vec::new();
    let mut got = 0usize;
    while got < readers {
        match rx.try_recv() {
            Ok((true, b)) => { out_bytes = b; got += 1; continue; }
            Ok((false, b)) => { err_bytes = b; got += 1; continue; }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        if Instant::now() >= deadline {
            kill_tree(pid);
            return timeout_msg;
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok((true, b)) => { out_bytes = b; got += 1; }
            Ok((false, b)) => { err_bytes = b; got += 1; }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    let mut s = String::from_utf8_lossy(&out_bytes).into_owned();
    let e = String::from_utf8_lossy(&err_bytes).into_owned();
    if !e.is_empty() { if !s.is_empty() && !s.ends_with('\n') { s.push('\n'); } s.push_str(&e); }
    if s.len() > 200_000 { truncate_utf8(&mut s, 200_000); s.push_str("\n[output dipotong]"); }
    s
}

// ---------- Routing & main ----------
const UI: &str = include_str!("ui.html");
/// Penanda status login di <head> ui.html:
/// `document.documentElement.dataset.auth=/*PANEL_AUTH*/"0";`
/// Server mengganti penanda+"0" dengan "1"/"0" sesuai cookie saat
/// /admin disajikan (v1.0.127). Posisi dicari sekali lalu di-cache;
/// HTML tidak disalin/digabung ulang per request.
const UI_AUTH_MARKER: &str = "/*PANEL_AUTH*/\"0\"";
fn ui_auth_split() -> (usize, usize) {
    static SPLIT: std::sync::OnceLock<(usize, usize)> = std::sync::OnceLock::new();
    *SPLIT.get_or_init(|| {
        let a = UI.find(UI_AUTH_MARKER).unwrap_or(UI.len());
        (a, a + UI_AUTH_MARKER.len())
    })
}
/// Request langsung dari mesin yang sama (loopback, tanpa header
/// proxy). Publik lewat domain/proxy selalu membawa X-Forwarded-*
/// atau CF-Connecting-IP dan peer bukan loopback murni, jadi jalur
/// ini tidak bisa dipakai dorking dari luar.
fn req_lokal_langsung(req: &Req) -> bool {
    (req.ip == "127.0.0.1" || req.ip == "::1")
        && !req.headers.contains_key("x-forwarded-host")
        && !req.headers.contains_key("x-forwarded-for")
        && !req.headers.contains_key("forwarded")
        && !req.headers.contains_key("cf-connecting-ip")
        && !req.headers.contains_key("x-real-ip")
}
fn handle(st: &Arc<State>, stream: &mut TcpStream, req: &Req) {
    // Panel di /admin. Root / untuk situs utama. API tetap /api/... (login/token).
    if req.path == "/admin" || req.path == "/admin/" {
        // v1.0.127 login cepat: status cookie diputuskan DI SINI,
        // saat HTML disajikan, lalu disuntik ke penanda /*PANEL_AUTH*/
        // di <head>. UI langsung menampilkan panel (cookie sah) atau
        // form login (tidak sah) sejak cat pertama, tanpa layar
        // "Mengecek sesi login" yang menunggu roundtrip /api/status
        // (timeout 15 detik + coba lagi tiap 2 detik di sandbox
        // jenuh = terasa lama banget). HTML ini bergantung cookie,
        // jadi wajib no-store: varian login/panel tidak boleh
        // disajikan ulang dari cache browser/CDN ke keadaan lain.
        let masuk = authed(st, req).is_some();
        let mut extra = "Content-Security-Policy: default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'self'\r\nX-Robots-Tag: noindex, nofollow\r\nCache-Control: no-store\r\n".to_string();
        // Cookie sesi yang valid selalu diperpanjang saat /admin
        // dibuka/di-refresh, jadi masa login tidak habis diam-diam.
        if masuk {
            if let Some(t) = session_token(req) { extra.push_str(&session_cookie_header(req, &t)); }
        }
        let (a, b) = ui_auth_split();
        let nilai: &[u8] = if masuk { b"\"1\"" } else { b"\"0\"" };
        respond_parts(stream, 200, "text/html; charset=utf-8",
            &[UI[..a].as_bytes(), nilai, UI[b..].as_bytes()], &extra);
        return;
    }
    if req.path == "/panel" {
        respond(stream, 302, "text/plain", b"", "Location: /admin\r\n");
        return;
    }
    if req.path == "/api/version" {
        // Tanpa login tidak membocorkan versi ke publik (fingerprint
        // dorking v1.0.165). Pengecualian: request loopback langsung
        // tanpa header proxy = script verifikasi update di mesin yang
        // sama (curl 127.0.0.1 apply-update.sh). Tanpa pengecualian
        // ini verifikasi selalu menerima {"ok":true} tanpa version
        // dan auto-update rollback palsu (log Kas v169/v170/v171).
        if authed(st, req).is_some() || req_lokal_langsung(req) {
            json(stream, 200, format!("{{\"ok\":true,\"version\":\"{}\"}}", VERSION));
        } else {
            json(stream, 200, "{\"ok\":true}".into());
        }
        return;
    }
    if req.path == "/webhook/saweria" { handle_saweria_webhook(st, stream, req); return; }
    if req.path == "/webhook/github-release" { handle_github_webhook(st, stream, req); return; }
    // Halaman tontonan publik tanpa login: video HLS + suara,
    // tanpa kontrol/API. Penonton dan unduhan segmen dibatasi.
    if req.method == "GET" && (req.path == "/live" || req.path == "/live/"
            || req.path == "/tonton" || req.path == "/tonton/") {
        handle_public_live(st, stream); return;
    }
    if req.method == "GET" && req.path.starts_with("/live/hls/") {
        handle_web_live_file(st, stream, req); return;
    }
    if req.method == "GET" && req.path == "/live/stream.mjpg" {
        handle_bakso_preview(st, stream, 500); return; // v1.0.153 publik ~2fps
    }
    if req.method == "GET" && req.path == "/live/frame.jpg" {
        match bakso_preview_frame() {
            Some(f) => respond(stream, 200, "image/jpeg", &f,
                "Cache-Control: no-store
"),
            None => respond(stream, 503, "text/plain; charset=utf-8",
                "Pratinjau belum siap.".as_bytes(),
                "Cache-Control: no-store
Retry-After: 5
"),
        }
        return;
    }
    // Sinkron harga dari game (perintah chat pemilik "harga naik 1rb"):
    // hanya dari proses lokal di mesin yang sama, tanpa header proxy.
    // Permintaan publik lewat domain selalu membawa X-Forwarded-* dan
    // IP proxy, jadi tidak bisa memakai jalur ini.
    if req.method == "POST" && req.path == "/internal/bakso/prices" {
        let lokal = (req.ip == "127.0.0.1" || req.ip == "::1")
            && !req.headers.contains_key("x-forwarded-host")
            && !req.headers.contains_key("x-forwarded-for")
            && !req.headers.contains_key("forwarded");
        if !lokal { err(stream, 403, "Hanya proses lokal"); return; }
        let f = form(&req.body);
        let mut berubah = false;
        {
            let mut b = st.bakso.lock().unwrap();
            let mut prices = bakso_menu_prices(&b);
            for (slug, _label, _def) in BAKSO_MENU {
                if let Some(raw) = f.get(&format!("price_{}", slug)) {
                    if let Ok(v) = raw.trim().parse::<i64>() {
                        if v > 0 {
                            let v = bakso_menu_price_clamp(slug, v);
                            if prices[*slug] != v {
                                prices.insert(slug.to_string(), v);
                                berubah = true;
                            }
                        }
                    }
                }
            }
            if berubah {
                b.price = prices["bakso-biasa"];
                b.menu_prices = prices;
            }
        }
        if berubah {
            bakso_save(st);
            elog(st, "harga menu diubah pemilik dari live chat, tersinkron ke panel");
        }
        json(stream, 200, "{\"ok\":true}".into());
        return;
    }
    if req.path.starts_with("/api/agent/") { handle_agent(st, stream, req); return; }
    if req.path.starts_with("/api/") { handle_api(st, stream, req); return; }
    if let Some(rest) = req.path.strip_prefix("/s/") {
        let (name, rel) = match rest.split_once('/') {
            Some((n, r)) => (n.to_string(), format!("/{}", r)),
            None => (rest.to_string(), "/".to_string()),
        };
        let site = st.sites.lock().unwrap().iter().find(|s| s.name == name).cloned();
        match site {
            Some(s) => serve_site(st, stream, req, &s, &rel, &format!("/s/{}", name)),
            None => generic_404(stream),
        }
        return;
    }
    // Situs utama: domain yang cocok, atau yang ditandai utama,
    // atau WordPress bila terpasang.
    let host = req.headers.get("host").cloned().unwrap_or_default();
    let host = host.split(':').next().unwrap_or("").to_lowercase();
    let wp_site = st.wp.lock().unwrap().site.clone();
    let site = {
        let sites = st.sites.lock().unwrap();
        sites.iter().find(|s| !host.is_empty() && !s.domain.is_empty() && s.domain == host)
            .or_else(|| sites.iter().find(|s| s.primary))
            .or_else(|| sites.iter().find(|s| !wp_site.is_empty() && s.name == wp_site))
            .cloned()
    };
    match site {
        Some(s) => serve_site(st, stream, req, &s, &req.path, ""),
        None => {
            if req.path == "/" {
                respond(stream, 200, "text/html; charset=utf-8",
                    "<!doctype html><html lang=\"id\"><meta charset=utf-8><title>Belum ada situs</title><body style=\"font-family:sans-serif;background:#0f172a;color:#e2e8f0;display:grid;place-items:center;min-height:100vh;margin:0\"><div style=\"text-align:center\"><h1>Belum ada situs</h1><p>Situs utama belum dibuat.</p><p><a style=\"color:#60a5fa\" href=\"/admin\">Buka panel</a></p></div></body></html>".as_bytes(), "");
            } else {
                generic_404(stream);
            }
        }
    }
}
/// Pid panel lain yang exe-nya berkas yang sama dengan exe ini
/// (proses lama yang dihidupkan watchdog saat update; inode lama
/// terbaca sebagai "path (deleted)").
fn other_panel_pids() -> Vec<u32> {
    let exe = match std::env::current_exe() { Ok(e) => e, Err(_) => return Vec::new() };
    let self_pid = std::process::id();
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
            if pid == self_pid { continue; }
            if let Ok(link) = fs::read_link(e.path().join("exe")) {
                let path = link.to_string_lossy().trim_end_matches(" (deleted)").to_string();
                if Path::new(&path) == exe { out.push(pid); }
            }
        }
    }
    out
}
/// Versi panel yang sedang menjawab di port ini, bila ada.
/// Timeout longgar: panel lambat karena CPU jenuh bukan panel mati.
fn panel_version_at(port: u16) -> Option<String> {
    let addr = format!("127.0.0.1:{}", port).parse().ok()?;
    let mut c = TcpStream::connect_timeout(&addr, Duration::from_millis(200)).ok()?;
    let _ = c.set_read_timeout(Some(Duration::from_millis(700)));
    let _ = c.write_all(b"GET /api/version HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n");
    let mut buf = String::new();
    let _ = c.read_to_string(&mut buf);
    buf.split("\"version\":\"").nth(1)
        .and_then(|t| t.split('"').next()).map(|v| v.to_string())
}
fn bind_panel(st: &Arc<State>, port: u16) -> TcpListener {
    for attempt in 0..12 {
        match TcpListener::bind(("0.0.0.0", port)) {
            Ok(l) => return l,
            Err(e) => {
                let pids = if std::env::var("PANEL_NO_TAKEOVER").map(|v| v == "1").unwrap_or(false) {
                    Vec::new()
                } else { other_panel_pids() };
                if pids.is_empty() {
                    if attempt >= 4 {
                        elog(st, &format!("PERINGATAN panel v{} gagal bind port {}: {} (tidak ada panel lama se-exe untuk diambil alih)", VERSION, port, e));
                        eprintln!("gagal bind port panel {}: {}", port, e);
                        std::process::exit(1);
                    }
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                // v1.0.90: instance duplikat versi SAMA (watchdog ganda /
                // pgrep gagal cocok / curl timeout saat CPU jenuh) tidak
                // boleh membunuh panel sehat yang sedang melayani live:
                // itu jalur panel restart sendiri berulang. Duplikat
                // keluar diam; pengambilalihan hanya untuk versi beda
                // (update) atau panel lama benar-benar tidak menjawab.
                // v1.0.110: versi panel lama tidak terbaca bukan izin
                // membunuh. Coba baca ulang sampai ~10 detik; versi
                // sama ATAU tetap tidak terbaca selagi pid lama hidup
                // = instance ini keluar, live menang atas UI panel.
                // Ambil alih hanya bila versi terbukti BEDA (update).
                let mut versi_lama = panel_version_at(port);
                for _ in 0..10 {
                    if versi_lama.is_some() { break; }
                    if other_panel_pids().is_empty() { break; }
                    std::thread::sleep(Duration::from_millis(500));
                    versi_lama = panel_version_at(port);
                }
                match versi_lama {
                    Some(v) if v == VERSION => {
                        elog(st, &format!("instance panel duplikat v{} keluar: panel sehat pid {:?} tetap jalan, live tidak diputus", VERSION, pids));
                        std::process::exit(0);
                    }
                    Some(v) => {
                        elog(st, &format!("panel v{} mengambil alih port {} dari panel v{} pid {:?} (update)", VERSION, port, v, pids));
                    }
                    None => {
                        if other_panel_pids().is_empty() {
                            continue;
                        }
                        elog(st, &format!("instance panel v{} keluar: panel lama pid {:?} hidup tetapi HTTP lambat/tidak terbaca; tidak dibunuh supaya live tidak putus", VERSION, pids));
                        std::process::exit(0);
                    }
                }
                // Hanya pid panel lama yang dibunuh; anaknya (live
                // Warung Bakso/Hujan ASMR) TIDAK ikut mati dan
                // diadopsi panel baru (v1.0.110).
                for pid in &pids { kill_pid_only(*pid, "TERM"); }
                for _ in 0..20 { if other_panel_pids().is_empty() { break; } std::thread::sleep(Duration::from_millis(50)); }
                for pid in other_panel_pids() { kill_pid_only(pid, "KILL"); }
                for _ in 0..10 { if other_panel_pids().is_empty() { break; } std::thread::sleep(Duration::from_millis(50)); }
            }
        }
    }
    elog(st, &format!("PERINGATAN panel v{} gagal mengambil alih port {} setelah beberapa percobaan", VERSION, port));
    eprintln!("gagal bind port panel {}", port);
    std::process::exit(1);
}
fn main() {
    // v1.0.161 alokasi CPU: Bakso Live terbesar. Panel sendiri
    // nice +5 (dulu -5 dan panel terukur 0,14 core terbesar di
    // screenshot Kas 28 Des), Hujan/WP/MariaDB +15, backup/
    // update +19, Bakso python mencoba nice negatif sendiri.
    // Tugas auto panel: metric 10dtk cache RAM, supervisor
    // event/interval panjang, backup/update tunda saat live.
    let _ = Command::new("renice")
        .args(["-n", "5", "-p", &std::process::id().to_string()])
        .stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = panel_started();
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version" || a == "-V") { println!("hozin-panel v{}", VERSION); return; }
    let home = std::env::var("PANEL_HOME").map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/root/panel-data"));
    let _ = fs::create_dir_all(home.join("sites"));
    let _ = fs::create_dir_all(home.join("logs"));
    // v1.0.115: paket Python persisten di panel-data (lihat py_pkg_dir).
    py_pkg_env(&home);
    // Port: env PANEL_PORT > panel.conf tersimpan > 7681. Untuk --update,
    // port tersimpan menang supaya update manual tanpa env tidak pindah port.
    let conf = panel_conf(&home);
    let conf_port: Option<u16> = conf.get("port").and_then(|v| v.parse().ok()).filter(|p| *p != 0);
    let env_port: Option<u16> = std::env::var("PANEL_PORT").ok().and_then(|v| v.parse().ok()).filter(|p| *p != 0);
    let port: u16 = if args.iter().any(|a| a == "--update") {
        conf_port.or(env_port).unwrap_or(7681)
    } else {
        env_port.or(conf_port).unwrap_or(7681)
    };
    // password: PANEL_PASSWORD hanya dipakai saat pertama kali (belum ada password),
    // atau bila PANEL_PASSWORD_FORCE=1. Install ulang tidak menimpa password lama.
    let passfile = home.join("password.hash");
    let existing = fs::read_to_string(&passfile).unwrap_or_default().trim().to_string();
    let force = std::env::var("PANEL_PASSWORD_FORCE").map(|v| v == "1").unwrap_or(false);
    let pass_hash = if let Ok(p) = std::env::var("PANEL_PASSWORD") {
        if !p.is_empty() && (!existing.contains(':') || force) {
            let h = match make_pass_hash(&p) {
                Ok(h) => h,
                Err(e) => { eprintln!("Password panel tidak bisa dibuat aman: {}", e); std::process::exit(1); }
            };
            let _ = fs::write(&passfile, &h);
            #[cfg(unix)]
            { use std::os::unix::fs::PermissionsExt; let _ = fs::set_permissions(&passfile, fs::Permissions::from_mode(0o600)); }
            println!("Password panel memakai password pilihan kamu.");
            h
        } else {
            if !p.is_empty() && existing.contains(':') {
                println!("Password lama dipertahankan (PANEL_PASSWORD diabaikan). Paksa ganti: PANEL_PASSWORD_FORCE=1");
            }
            existing
        }
    } else { existing };
    let pass_hash = if pass_hash.contains(':') { pass_hash } else {
        let token = match rand_token() {
            Ok(t) => t,
            Err(e) => { eprintln!("Password panel acak tidak bisa dibuat aman: {}", e); std::process::exit(1); }
        };
        let p = &token[..12];
        println!("==================================================");
        println!("Password panel dibuat acak: {}", p);
        println!("Simpan baik-baik. Ganti lewat PANEL_PASSWORD=... saat menjalankan.");
        println!("==================================================");
        let h = match make_pass_hash(p) {
            Ok(h) => h,
            Err(e) => { eprintln!("Password panel tidak bisa dibuat aman: {}", e); std::process::exit(1); }
        };
        let _ = fs::write(&passfile, &h);
        h
    };
    let load_sites = |home: &Path| -> Vec<Site> {
        fs::read_to_string(home.join("sites.tsv")).unwrap_or_default().lines()
            .filter_map(|l| {
                let v: Vec<&str> = l.split('\t').collect();
                if v.len() >= 4 { Some(Site { name: v[0].into(), folder: v[1].into(), kind: v[2].into(),
                    port: v[3].parse().unwrap_or(8100), domain: v.get(4).copied().unwrap_or("").into(),
                    primary: v.get(5).copied().unwrap_or("") == "utama" }) } else { None }
            }).collect()
    };
    let load_apps = |home: &Path| -> Vec<App> {
        fs::read_to_string(home.join("apps.tsv")).unwrap_or_default().lines()
            .filter_map(|l| {
                let v: Vec<&str> = l.split('\t').collect();
                if v.len() >= 3 { Some(App { name: v[0].into(), command: v[1].into(), cwd: v[2].into(), autostart: v.get(3).copied().unwrap_or("") == "auto" }) } else { None }
            }).collect()
    };
    let st = Arc::new(State {
        sites: Mutex::new(load_sites(&home)),
        apps: Mutex::new(load_apps(&home)),
        net: Mutex::new(net_load(&home)),
        home: home.clone(), pass_hash: Mutex::new(pass_hash),
        sessions: Mutex::new(HashMap::new()),
        procs: Mutex::new(HashMap::new()),
        adopted: Mutex::new(HashMap::new()),
        proc_last_exit: Mutex::new(HashMap::new()),
        install_state: Mutex::new(HashMap::new()),
        install_lock: Mutex::new(()),
        login_fails: Mutex::new(HashMap::new()),
        telegram: Mutex::new(Telegram::default()),
        gpu: Mutex::new(Gpu::default()),
        agent: Mutex::new(Agent::default()),
        port,
        update: Mutex::new(UpdateInfo::default()),
        wp: Mutex::new(Wp::default()),
        wp_show_pass: Mutex::new(false),
        otp: Mutex::new(Otp::default()),
        otp_pending: Mutex::new(HashMap::new()),
        bakso: Mutex::new(Bakso::default()),
        rain_action: Mutex::new(RainActionState::default()),
        rain_health: Mutex::new(RainHealth::default()),
        bakso_uji_until: Mutex::new(0),
        preview_viewers: Mutex::new(0),
        web_viewers: Mutex::new(HashMap::new()),
        web_downloads: Mutex::new(0),
        stats_cache: Mutex::new(None),
        supervisor_off: Mutex::new(HashSet::new()),
        manual_off: Mutex::new(manual_off_load(&home)),
        github_webhook_last: Mutex::new(github_webhook_last_load(&home)),
        github_deliveries: Mutex::new(Vec::new()),
        last_updated: Mutex::new((String::new(), 0)),
    });
    agent_load(&st);
    tg_load(&st);
    gpu_load(&st);
    wp_load(&st);
    otp_load(&st);
    bakso_load(&st);
    saweria_resolve_qr_async(&st);
    sessions_load(&st);
    login_fails_load(&st);
    { let st3 = st.clone(); std::thread::spawn(move || backup_scheduler(st3)); }
    { let st_gpu = st.clone(); std::thread::spawn(move || gpu_telegram_poller(st_gpu)); }
    if args.iter().any(|a| a == "--reset-otp") {
        // jalan darurat lewat SSH/console: matikan OTP + hapus perangkat dikenal
        { let mut o = st.otp.lock().unwrap(); o.enabled = false; o.devices.clear(); }
        otp_save(&st);
        println!("OTP dimatikan dan perangkat dikenal dihapus. Restart panel bila masih jalan versi lama.");
        return;
    }
    if args.iter().any(|a| a == "--check-update") {
        match check_update(&st) {
            Ok(info) => {
                if info.available { println!("Update tersedia: v{} (sekarang v{})", info.latest, VERSION); }
                else { println!("Sudah versi terbaru (v{})", VERSION); }
            }
            Err(e) => { eprintln!("Cek update gagal: {}", e); std::process::exit(1); }
        }
        return;
    }
    if args.iter().any(|a| a == "--update") {
        match check_update(&st).and_then(|_| apply_update(&st)) {
            Ok(m) => { println!("{}", m); std::thread::sleep(Duration::from_millis(300)); return; }
            Err(e) => { eprintln!("Update gagal: {}", e); std::process::exit(1); }
        }
    }
    // Bind DULU sebelum scheduler/auto-start: instance duplikat (mis.
    // binary baru saat proses lama dihidupkan watchdog) mengambil alih
    // port dari panel lama dengan exe yang sama, bukan mati panic dan
    // membiarkan versi lama jalan (penyebab update harus 2x).
    let listener = bind_panel(&st, port);
    last_update_record(&st);
    {
        // Alasan panel mulai tercatat: heartbeat panel sebelumnya.
        let hb = fs::read_to_string(st.home.join(".panel-heartbeat")).unwrap_or_default();
        let mut it = hb.split_whitespace();
        let (old_pid, old_ver, old_at) = (it.next().unwrap_or(""), it.next().unwrap_or(""),
            it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0));
        let umur = now().saturating_sub(old_at);
        elog(&st, &format!("panel v{} mulai di port {} pid {}; panel sebelumnya pid {} v{} heartbeat {} detik lalu{}",
            VERSION, port, std::process::id(), old_pid, old_ver, umur,
            if old_at == 0 { " (tidak ada catatan: start pertama/container baru)" }
            else if umur < 30 { " (restart cepat: update/watchdog, lihat log di atas)" }
            else { " (panel lama berhenti tanpa heartbeat: container/sandbox restart atau proses dibunuh, penyebab di luar panel)" }));
        let st_hb = st.clone();
        std::thread::spawn(move || loop {
            let _ = fs::write(st_hb.home.join(".panel-heartbeat"),
                format!("{} {} {}", std::process::id(), VERSION, now()));
            std::thread::sleep(Duration::from_secs(30)); // v1.0.153 heartbeat 30 detik
        });
    }
    // HTTP menjawab SEGERA sesudah bind: adopsi proses/force bakso
    // bisa memindai /proc dan lama di sandbox jenuh; verifikasi
    // update (/api/version) tidak boleh menunggu itu (pemasangan
    // terasa lama padahal panel sudah hidup).
    {
        let st_http = st.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if let Ok(mut s) = stream {
                    let st2 = st_http.clone();
                    std::thread::spawn(move || {
                        if let Some(req) = read_req(&mut s) { handle(&st2, &mut s, &req); }
                    });
                }
            }
        });
    }
    adopt_procs(&st);
    force_bakso_on_panel_start(&st);
    // Warung Bakso langsung aktif di thread sendiri: HTTP panel
    // tidak menunggu WordPress/hook/watchdog, dan bakso tidak
    // menunggu HTTP. ensure idempotent: aktif = dipertahankan.
    { let st5 = st.clone(); std::thread::spawn(move || { ensure_bakso_active(&st5); autostart_all(st5); }); }
    { let st4 = st.clone(); std::thread::spawn(move || {
        let _ = sandbox_uptime(&st4.home);
        panel_conf_save(&st4.home, port);
        match install_autostart_hook(&st4.home) {
            Ok(true) => elog(&st4, "hook auto-start .sandbox/start.sh dipasang/diperbarui"),
            Ok(false) => {}
            Err(e) => elog(&st4, &format!("PERINGATAN hook auto-start gagal dipasang: {}", e)),
        }
        ensure_panel_watchdog(&st4);
        update_scheduler(st4);
    }); }
    { let st6 = st.clone(); std::thread::spawn(move || bakso_brutal_supervisor(st6)); }
    { let st10 = st.clone(); std::thread::spawn(move || rain_supervisor(st10)); }
    { let st8 = st.clone(); std::thread::spawn(move || autostart_supervisor(st8)); }
    // Perbaiki hook auto-start berkala: bila start.sh direset/ditimpa
    // saat panel masih hidup, hook dipasang lagi sebelum restart
    // berikutnya (idempotent, hanya menulis bila berubah).
    { let st9 = st.clone(); std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(300)); // v1.0.153 hook cek 5 menit
        if let Ok(true) = install_autostart_hook(&st9.home) {
            elog(&st9, "hook auto-start .sandbox/start.sh dipasang/diperbaiki lagi");
        }
    }); }
    { let st7 = st.clone(); std::thread::spawn(move || stats_sampler(st7)); }
    println!("Panel Server jalan di http://0.0.0.0:{} (data: {})", port, st.home.display());
    // Accept loop sudah jalan di thread sendiri (di atas); thread
    // utama parkir supaya proses panel tetap hidup.
    loop { std::thread::sleep(Duration::from_secs(3600)); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn penanda_login_ui_tunggal_dan_utuh() {
        // Regresi v1.0.127: /admin menyuntik status login ke penanda
        // di <head> supaya UI tidak menunggu /api/status. Penanda
        // harus ada tepat sekali; potongan sebelum/sesudahnya harus
        // menyambung kembali jadi UI utuh, dan nilai suntikan
        // ("1"/"0") harus muat menggantikan penanda.
        assert_eq!(UI.matches(UI_AUTH_MARKER).count(), 1);
        let (a, b) = ui_auth_split();
        assert_eq!(&UI[a..b], UI_AUTH_MARKER);
        assert!(UI[..a].contains("dataset.auth="));
        assert!(a < UI.len() / 10, "penanda harus di <head>, bukan di akhir berkas");
        assert!(!UI.contains("Mengecek sesi login tersimpan\\u2026"),
            "teks HTML tidak boleh menampilkan escape JS mentah");
    }

    #[test]
    fn sesi_chat_diterapkan_segera_tidak_ditunda_tanpa_batas() {
        // Regresi v1.0.136: SESSION_VERSION naik (supervisor chat
        // baru) tetapi penjaga live menunda penerapan selama
        // denyut segar tanpa batas, jadi perbaikan chat tidak
        // pernah aktif. Kode tertanam harus membawa penanda
        // penerapan segera dan panel harus menghormatinya.
        assert!(BAKSO_MAIN_PY.contains("SESSION_APPLY_SEGERA = 1"),
            "warung_bakso.py tertanam harus membawa penanda SESSION_APPLY_SEGERA");
        assert!(BAKSO_MAIN_PY.contains("_streams_cache"),
            "hasil /streams harus di-cache, throttle tidak boleh mengembalikan kosong");
        let src = include_str!("main.rs");
        assert!(src.contains("denyut_segar && !apply_segera"),
            "penundaan sesi harus dilewati bila penanda segera ada");
        assert!(BAKSO_MAIN_PY.contains("_maybe_handover_chat"),
            "supervisor chat harus bisa memperbarui diri tanpa restart live");
        assert!(src.contains("supervisor chat memperbarui diri tanpa restart"),
            "jalur penundaan sesi harus tetap menulis main.py untuk handover chat");
        // Gabungan v1.0.137: dua staging v1.0.136 sama-sama sesi
        // 37; pohon gabungan memakai sesi 38 supaya tidak tertukar
        // dengan salah satu pohon sumber, dan penanda segera tetap
        // ada supaya transisi dari sesi aktif v34 menerapkan chat +
        // kanvas/egress dalam SATU restart cepat terkendali.
        // Gabungan v1.0.142: level/bangunan v1.0.140 memakai sesi
        // 40 dan suara Hujan v1.0.141 memakai sesi 39 di atas delay
        // v1.0.139; pohon gabungan memakai sesi 41 supaya tidak
        // tertukar dengan salah satu pohon sumber.
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76"),
            "v1.0.150 kualitas gambar harus sesi 48 di atas egress v1.0.149 sesi 46");
        assert!(BAKSO_MAIN_PY.contains("setsar=1"),
            "setsar kanvas-egress harus ikut pohon gabungan");
        assert!(src.contains("BAKSO_BITRATE_KBPS"),
            "bitrate total egress harus diteruskan ke game");
    }

    #[test]
    fn kualitas_gambar_encoder_veryfast_aq2_fallback_cpu() {
        // Regresi v1.0.150 / Kas 27 Des 22:58 WIB: gambar burik
        // pecah-pecah. Benchmark 720x1280/20fps 1000k GOP/VBV
        // 1 detik: ultrafast/AQ0 SSIM 0,8938, veryfast/animation/
        // AQ2 SSIM 0,9486 pada bitrate sama. Delay tetap GOP/VBV
        // 1 detik, render tidak turun, fallback preset hanya dari
        // sinyal CPU dan papan menu diperbesar.
        for wajib in [
            "SESSION_VERSION = 76",
            "ENCODER_PRESETS = (\"veryfast\", \"superfast\", \"ultrafast\")",
            "aq-mode=2:aq-strength=0.8:psy-rd=0.6",
            "deblock=-1,-1",
            "encoder_preset=\"superfast\"",
            "cpu_buruk = (speed < 0.9 and slave_fails_60 == 0",
            "preset encoder turun ke {self.preset}",
            "img.paste(spr, (512, 600), spr)", // papan menu sprite v160
            "fit_font(d, nm + \" \" + pr, 17, 152)",
            "KEYFRAME_DETIK = 1",
            "VBV_DETIK = 0.6",
            "W, H, FPS = 720, 1280, 20",
        ] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "kualitas gambar v1.0.150 kehilangan {}", wajib);
        }
        assert!(!BAKSO_MAIN_PY.contains(
            "sync-lookahead=0:aq-mode=0"),
            "encoder utama tidak boleh kembali AQ0");
    }

    #[test]
    fn delay_maks_3_detik_profil_panel() {
        // Regresi v1.0.139 / Kas 27 Des 21:33-21:36 WIB:
        // latency player 10,93 detik dan pesanan terasa lama.
        // Jalur yang panel kendalikan tidak boleh kembali ke
        // GOP 2 detik, VBV 1,5 detik, fifo 90 paket, chat poll
        // 2 detik, backoff awal 5 detik, atau deteksi 5 detik.
        // Render tetap 720x1280/20fps; target total tetap
        // bergantung Ultra-low latency YouTube Studio.
        for wajib in [
            "DELAY_TARGET_DETIK = 3.0",
            "KEYFRAME_DETIK = 1",
            "VBV_DETIK = 0.6",
            "FIFO_QUEUE_PACKETS = 18",
            "RTMP_BUFFER_MS = 50",
            "CHAT_API_POLL_MAX_DETIK = 0.3",
            "CHAT_PAGE_POLL_MAX_DETIK = 0.5",
            "sync-lookahead=0",
            "recovery_wait_time=30",
            "return (1, 2, 5, 10, 20, 40)[min(fails, 5)]",
            "if now - last_detect >= 2",
            "event_age_max_ms",
            "Ultra-low latency + RTMP",
            "720x1280/{FPS}fps",
        ] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "profil delay v1.0.139 kehilangan {}", wajib);
        }
        for terlarang in [
            "queue_size=90",
            "rtmp_buffer=200",
            "recovery_wait_time=1:",
            "min(2.0,\n                                       int(d.get(\"timeoutMs\"",
        ] {
            assert!(!BAKSO_MAIN_PY.contains(terlarang),
                "profil delay lama masih ada: {}", terlarang);
        }
    }


    #[test]
    fn level_bangunan_auto_upgrade_5_penonton_stabil() {
        // Regresi v1.0.140 / Kas 27 Des 21:38-21:39 WIB: level
        // mentok 13 dan bangunan tidak berkembang. Level 14-25 +
        // prestise harus ada, asset per level digambar prosedural,
        // dan renovasi hanya mulai bila >=5 penonton platform
        // Bakso segar stabil 120 detik (NPC/uji/Hujan tidak ikut).
        // Di pohon v1.0.150 sesi game adalah 47.
        for wajib in [
            "SESSION_VERSION = 76",
            "\"Ruko Neon\", 14, 10_000_000",
            "\"Istana Bakso\", 25, 1_500_000_000",
            "UPGRADE_MIN_VIEWERS = 5",
            "UPGRADE_STABLE_S = 120",
            "UPGRADE_COOLDOWN_S = 900",
            "upgrade_progress_real",
            "upgrade_legacy_credit",
            "upgrade_last_completed_at",
            "def _ensure_upgrade_state",
            "def _building_assets",
            "Istana Bakso Prestise",
            "tunggu {UPGRADE_MIN_VIEWERS} penonton",
            "penonton stabil",
            "not c.get(\"owner\")",
        ] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "level/bangunan v1.0.140 kehilangan {}", wajib);
        }
    }

    #[test]
    fn menu_bakso_pedas_mercon_resmi() {
        // Regresi v1.0.143 / Kas 27 Des 21:49 WIB: komentar
        // 'bakso pedas' masih menjadi Bakso Biasa. Bakso Pedas
        // Rp15rb dan Bakso Mercon Rp18rb harus menu resmi di
        // katalog game + panel, parser, dan papan menu.
        for wajib in [
            "SESSION_VERSION = 76",
            "(\"bakso pedas\", \"Bakso Pedas\", 15000, \"pedas\")",
            "(\"bakso mercon\", \"Bakso Mercon\", 18000, \"mercon\")",
            "('bakso-pedas', 'Bakso Pedas', 15000)",
            "('bakso-mercon', 'Bakso Mercon', 18000)",
            "(\"Pedas\", \"Bakso Pedas\")",
            "(\"Mercon\", \"Bakso Mercon\")",
            "kind in (\"pedas\", \"mercon\")",
        ] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "menu Bakso Pedas/Mercon kehilangan {}", wajib);
        }
        assert!(BAKSO_MENU.contains(&("bakso-pedas", "Bakso Pedas", 15000)),
            "panel harus menampilkan harga Bakso Pedas");
        assert!(BAKSO_MENU.contains(&("bakso-mercon", "Bakso Mercon", 18000)),
            "panel harus menampilkan harga Bakso Mercon");
    }

    #[test]
    fn menu_bakso_beranak_jumbo_minimum_45rb() {
        // Regresi v1.0.146 / Kas 27 Des 21:50 WIB: Bakso
        // Beranak menu resmi di atas Jumbo, dan Bakso Jumbo
        // minimal Rp45rb termasuk migrasi harga lama.
        for wajib in [
            "SESSION_VERSION = 76",
            "(\"bakso beranak\", \"Bakso Beranak\", 50000, \"beranak\")",
            "(\"beranak\", \"Bakso Beranak\", 50000, \"beranak\")",
            "(\"bakso jumbo\", \"Bakso Jumbo\", 45000, \"jumbo\")",
            "('bakso-beranak', 'Bakso Beranak', 50000)",
            "('bakso-jumbo', 'Bakso Jumbo', 45000)",
            "\"bakso-jumbo\": 45000",
            "(\"Beranak\", \"Bakso Beranak\")",
            "Harga {lab} ditahan di {fmt_rb(minimum)}, batas minimum resmi",
            "keys = [\"bakso\", \"bakso\"]",
            "elif kind == \"beranak\":",
        ] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "menu Bakso Beranak/Jumbo kehilangan {}", wajib);
        }
        assert!(BAKSO_MENU.contains(&("bakso-beranak", "Bakso Beranak", 50000)),
            "panel harus menampilkan harga Bakso Beranak");
        assert!(BAKSO_MENU.contains(&("bakso-jumbo", "Bakso Jumbo", 45000)),
            "panel harus menampilkan harga Bakso Jumbo");
        assert_eq!(bakso_menu_price_clamp("bakso-jumbo", 20000), 45000);
        assert_eq!(bakso_menu_price_clamp("bakso-jumbo", 44000), 45000);
        assert_eq!(bakso_menu_price_clamp("bakso-jumbo", 46000), 46000);
        assert_eq!(bakso_menu_price_clamp("bakso-beranak", 50000), 50000);
        assert!(BAKSO_MENU.contains(&("bakso-bola", "Bakso Bola", 500000)));
        assert!(BAKSO_MENU.contains(&("bakso-sapi", "Bakso Sapi", 25000)));
        assert!(BAKSO_MENU.contains(&("bakso-bakar", "Bakso Bakar", 10000)));
        assert!(BAKSO_MENU.contains(&("mie-ayam-bakso-pangsit", "Mie Ayam Bakso Pangsit", 25000)));
        assert!(BAKSO_MENU.contains(&("mie-ayam-bakso-urat", "Mie Ayam Bakso Urat", 26000)));
        // Minuman v1.0.146: Es Teh lama tetap Rp5rb/tidak dobel,
        // Es Jeruk lama naik resmi Rp10rb, tiga minuman baru Rp10rb.
        assert!(BAKSO_MENU.contains(&("es-teh", "Es Teh", 5000)));
        assert!(BAKSO_MENU.contains(&("es-jeruk", "Es Jeruk", 10000)));
        assert!(BAKSO_MENU.contains(&("es-boba", "Es Boba", 10000)));
        assert!(BAKSO_MENU.contains(&("jus-buah-naga", "Jus Buah Naga", 10000)));
        assert!(BAKSO_MENU.contains(&("jus-mangga", "Jus Mangga", 10000)));
        assert_eq!(BAKSO_MENU.iter().filter(|(s, _, _)| *s == "es-teh").count(), 1);
        assert_eq!(BAKSO_MENU.iter().filter(|(s, _, _)| *s == "es-jeruk").count(), 1);
        assert_eq!(bakso_menu_price_clamp("bakso-bola", 18000), 500000);
        assert_eq!(bakso_menu_price_clamp("mie-ayam-bakso-pangsit", 17000), 25000);
        assert_eq!(bakso_menu_price_clamp("mie-ayam-bakso-urat", 17000), 26000);
        assert_eq!(bakso_bulk_price_slug("bakso-bola", 500000, Some(10.0), None), 550000);
        for wajib in [
            "(\"bakso bola\", \"Bakso Bola\", 500000, \"bola\")",
            "(\"bakso sapi\", \"Bakso Sapi\", 25000, \"sapi\")",
            "(\"bakso bakar\", \"Bakso Bakar\", 10000, \"bakar\")",
            "(\"mie ayam bakso pangsit\", \"Mie Ayam Bakso Pangsit\", 25000, \"miebaksopangsit\")",
            "(\"mie ayam bakso urat\", \"Mie Ayam Bakso Urat\", 26000, \"miebaksourat\")",
            "def _is_sapi_question",
            "def _sapi_order_tokens",
            "keys = [\"bakso\"] * 5",
            "(\"jus buah naga\", \"Jus Buah Naga\", 10000, \"jusnaga\")",
            "(\"jus mangga\", \"Jus Mangga\", 10000, \"jusmangga\")",
            "(\"es boba\", \"Es Boba\", 10000, \"esboba\")",
            "(\"es jeruk\", \"Es Jeruk\", 10000, \"esjeruk\")",
            "(\"es teh\", \"Es Teh\", 5000, \"esteh\")",
            "(\"JusNaga\", \"Jus Buah Naga\")",
            "(\"Bola\", \"Bakso Bola\")",
            "(\"Sapi\", \"Bakso Sapi\")",
        ] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "menu tambahan v1.0.146 kehilangan {}", wajib);
        }
    }

    #[test]
    fn update_saat_live_tidak_ganggu() {
        assert_eq!(update_download_limit_kbps(true), 128);
        assert!(session_apply_tunda(Some(9), 1.0, 50.0, 60));
        assert!(session_apply_tunda(Some(1), 0.7, 50.0, 60));
        assert!(!session_apply_tunda(Some(1), 1.0, 50.0, 60));
        assert!(!session_apply_tunda(Some(9), 0.7, 500.0, 1800));
    }
    #[test]
    fn retry_update_404_60_detik_checksum_10_menit() {
        // Regresi v1.0.138 / log Kas 27 Des 21:29 WIB: tag
        // v1.0.137 terlihat, binary 404 karena asset belum siap.
        // Itu harus dicoba lagi sekitar 60 detik, bukan kena
        // jeda attempt/rollback 10 menit. Checksum tidak cocok
        // dan binary versi lain tetap backoff aman 600 detik.
        assert_eq!(update_failure_retry_secs(
            "unduh binary gagal: curl: (22) The requested URL returned error: 404"), 60);
        assert_eq!(update_failure_retry_secs("unduh checksum gagal: HTTP 404"), 60);
        assert_eq!(update_failure_retry_secs(
            "checksum SHA-256 tidak cocok, binary baru dibuang"), 600);
        assert_eq!(update_failure_retry_secs(
            "binary terunduh mengaku 'hozin-panel v1.0.136', bukan v1.0.137; dibuang"), 600);
        assert_eq!(update_failure_retry_secs("rollback ke versi lama"), 600);

        let dir = std::env::temp_dir().join(format!("hozin-update-retry-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        update_retry_record(&dir, "1.0.137", 60, 1_000);
        assert_eq!(update_retry_wait_secs(&dir, "1.0.137", 1_000), 60);
        assert_eq!(update_retry_wait_secs(&dir, "1.0.137", 1_059), 1);
        assert_eq!(update_retry_wait_secs(&dir, "1.0.137", 1_060), 0);
        assert_eq!(update_retry_wait_secs(&dir, "1.0.138", 1_000), 0);
        // 404 tidak boleh menulis attempt 10 menit.
        assert!(!dir.join("update-attempt.conf").exists());
        assert_eq!(update_attempt_wait_secs(&dir, "1.0.137", 1_000), 0);
        update_retry_clear(&dir);
        assert_eq!(update_retry_wait_secs(&dir, "1.0.137", 1_000), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn keputusan_restart_hujan_eksplisit() {
        // Regresi v1.0.138: pid adopsi Hujan mati, supervisor
        // harus start lagi bila enabled dan bukan Stop manual;
        // bila tidak, alasannya harus bisa dicatat persis.
        assert_eq!(rain_restart_decision(true, false, false, &[]),
                   RainRestartDecision::Start);
        assert_eq!(rain_restart_decision(false, false, false, &[]),
                   RainRestartDecision::Blocked("rain_enabled=0"));
        assert_eq!(rain_restart_decision(true, true, false, &[]),
                   RainRestartDecision::Blocked("manual_off=1 (Stop manual)"));
        assert_eq!(rain_restart_decision(true, false, false, &[1443]),
                   RainRestartDecision::AdoptExisting(1443));
        assert_eq!(rain_restart_decision(true, false, true, &[1443]),
                   RainRestartDecision::Blocked("proses Hujan masih jalan"));
        let src = include_str!("main.rs");
        assert!(src.contains("supervisor Hujan ASMR: rain_enabled=1, manual_off=0, proses mati; restart otomatis sekarang"));
        assert!(src.contains("Hujan ASMR tidak direstart otomatis: {}"));
        assert!(src.contains("ffmpeg Hujan lama masih terdeteksi pid {}"));
    }

    #[test]
    fn rantai_audio_hujan_stereo_restart_sekali() {
        // Regresi v1.0.141: lapisan mono volume=0.08 tidak
        // terdengar dan proses adopsi lama melewati update.
        let f = rain_audio_chain_filter();
        assert!(f.contains("join=inputs=2:channel_layout=stereo"));
        assert!(f.contains("volume=0.30"));
        assert!(f.contains("tremolo=f=11") && f.contains("tremolo=f=13"));
        assert!(!f.contains("volume=0.08"));
        let cmd_baru = "ffmpeg -i hujan-loop.mp4 -f lavfi -i anoisesrc=seed=424242 -f lavfi -i anoisesrc=seed=478563 -f s16le -i tts-hujan.pcm -filter_complex join=inputs=2:channel_layout=stereo,volume=0.30,sidechaincompress";
        let cmd_lama = "ffmpeg -i hujan-loop.mp4 -f lavfi -i anoisesrc=seed=424242 -filter_complex volume=0.08,pan=stereo";
        assert!(rain_cmdline_audio_chain_current(cmd_baru));
        assert!(!rain_cmdline_audio_chain_current(cmd_lama));
        // Jalan + penanda lama + cmdline lama/tidak diketahui: restart.
        assert!(rain_audio_chain_restart_needed(true, false, true, 0, Some(false)));
        assert!(rain_audio_chain_restart_needed(true, false, true, 1, None));
        // Penanda sudah versi kode tetapi cmdline adopsi lama: restart.
        assert!(rain_audio_chain_restart_needed(true, false, true,
            RAIN_AUDIO_CHAIN_VERSION, Some(false)));
        // Sudah rantai sekarang: tidak restart lagi (sekali saja).
        assert!(!rain_audio_chain_restart_needed(true, false, true,
            RAIN_AUDIO_CHAIN_VERSION, Some(true)));
        assert!(!rain_audio_chain_restart_needed(true, false, true, 0, Some(true)));
        // Mati/manual_off/tidak jalan: supervisor tidak memaksa.
        assert!(!rain_audio_chain_restart_needed(false, false, true, 0, Some(false)));
        assert!(!rain_audio_chain_restart_needed(true, true, true, 0, Some(false)));
        assert!(!rain_audio_chain_restart_needed(true, false, false, 0, Some(false)));
        let src = include_str!("main.rs");
        assert!(src.contains("rain_audio_chain_applied"));
        assert!(src.contains("lapisan hujan stereo dua seed skala 0,30"));
        assert!(src.contains("seed=478563"));
    }

    #[test]
    fn aksi_hujan_async_satu_job_dan_request_tidak_blocking() {
        // Regresi screenshot Kas 27 Des 21:49 WIB: Start/Restart
        // hujan-asmr kena timeout UI 15 detik karena normalisasi
        // sumber/restart sinkron di request. Job kedua tidak boleh
        // mulai selama job pertama berjalan; handler Aplikasi dan
        // Stream Key wajib mengantre, bukan rain_start langsung.
        assert!(rain_action_can_start(""));
        assert!(rain_action_can_start("idle"));
        assert!(rain_action_can_start("done"));
        assert!(rain_action_can_start("error"));
        assert!(!rain_action_can_start("running"));
        let src = include_str!("main.rs");
        assert!(src.contains("rain_enqueue_start(st, \"menu Aplikasi\")"));
        assert!(src.contains("rain_enqueue_restart(st, \"menu Aplikasi\", false)"));
        assert!(src.contains("rain_enqueue_start(st, \"menu Stream Key\")"));
        assert!(src.contains("rain_enqueue_stop(st, false, \"menu Stream Key\")"));
        assert!(src.contains("if rain_action_running(&st) { continue; }"));
        assert!(!src.contains("\"restart\" => { rain_stop(st); rain_app_start(st) }"));
        let ui = include_str!("ui.html");
        assert!(ui.contains("action_state==='running'"));
        assert!(ui.contains("pending:r.action_state==='running'"));
    }

    #[test]
    fn restart_hujan_cepat_cache_timeout_crashloop() {
        // Regresi Kas 23:24 WIB: Restart Hujan lama menggantung
        // tanpa tahap, lalu log membuktikan crash-loop ~4 detik
        // kode keluar 0 karena pipeline penyensor menutupi ffmpeg.
        assert_eq!(rain_action_timeout_secs("restart"), 20);
        assert_eq!(rain_action_timeout_secs("start"), 20);
        assert_eq!(rain_action_timeout_secs("stop"), 20);
        assert_eq!(rain_action_timeout_secs("source-upload"), 1800);
        assert!(rain_action_timed_out("running", 100, 100));
        assert!(!rain_action_timed_out("running", 100, 99));
        assert!(!rain_action_timed_out("done", 100, 200));
        // Backoff circuit breaker naik, bukan restart tiap 4 detik.
        assert_eq!([1,2,3,4,5,6,20].map(rain_backoff_secs),
                   [10,20,40,80,160,300,300]);
        // Klasifikasi alasan, header FLV hanya gejala.
        assert!(rain_failure_reason("403 Forbidden", "kode keluar 1")
            .contains("menolak"));
        assert!(rain_failure_reason("Connection reset by peer", "kode keluar 1")
            .contains("putus"));
        assert!(rain_failure_reason("Invalid data found when processing input", "kode keluar 1")
            .contains("sumber Hujan rusak"));
        assert!(rain_failure_reason("Failed to update header duration", "kode keluar 0")
            .contains("gejala") || rain_failure_reason("Failed to update header duration", "kode keluar 0")
            .contains("penyebab RTMP tidak terbaca"));
        // Pipeline meneruskan status ffmpeg, bukan python penyensor.
        let cmd = rain_ffmpeg_command("-i sumber-live.mp4", "-f tee x");
        assert!(cmd.contains("__RAIN_FFMPEG_EXIT__:$?"));
        assert!(cmd.contains("sys.exit(code)"));
        assert!(cmd.contains("RAIN_STREAM_KEY"));
        // Planner: perintah lama copy/anullsrc/source-live 1300k
        // tidak lolos target 550k; perintah baru lolos.
        let lama = "ffmpeg -stream_loop -1 -re -i sumber-live.mp4 -f lavfi -i anullsrc -c:v libx264 -b:v 1300k";
        assert!(!rain_cmdline_planner_current(lama, 550));
        let baru = "ffmpeg -i daftar-sumber-hujan.txt -i anoisesrc=seed=424242 -i anoisesrc=seed=478563 -f s16le -i tts-hujan.pcm -filter_complex [0:v]scale=540:960[v];join=inputs=2:channel_layout=stereo,volume=0.30,sidechaincompress -b:v 550k";
        assert!(rain_cmdline_planner_current(baru, 550));
        // Duplikasi key Hujan/Bakso/Telegram ditolak tanpa key di pesan.
        let mut b = Bakso::default();
        b.rain_server = "rtmp://a.rtmp.youtube.com/live2".into();
        b.rain_key = "KEY-RAHASIA-UJI".into();
        b.destinations = vec![LiveDest { id: "youtube".into(), name: "YouTube".into(),
            server: "rtmp://b.rtmp.youtube.com/live2".into(),
            key: "KEY-RAHASIA-UJI".into(), enabled: true }];
        let e = rain_duplicate_reason(&b).expect("duplikasi YouTube a/b");
        assert!(!e.contains("KEY-RAHASIA-UJI"));
        b.destinations[0].key = "key-lain".into();
        b.destinations.push(LiveDest { id: "telegram".into(), name: "Telegram".into(),
            server: "rtmps://dc5-1.rtmp.t.me/s".into(),
            key: "KEY-RAHASIA-UJI".into(), enabled: true });
        // Server beda = ingest beda, bukan duplikasi koneksi.
        assert!(rain_duplicate_reason(&b).is_none());
        b.destinations[1].server = "rtmp://a.rtmp.youtube.com/live2".into();
        assert!(rain_duplicate_reason(&b).is_some());
        // Cache fingerprint: file sama valid, berubah tidak valid.
        let dir = std::env::temp_dir().join(format!("hozin-rain-cache-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let f = dir.join("sumber-1.mp4");
        fs::write(&f, vec![7u8; 4096]).unwrap();
        rain_cache_put(&f, "probe", "h264 720x1280");
        assert!(rain_source_cache_valid(&f));
        fs::write(&f, vec![8u8; 4096]).unwrap();
        assert!(!rain_source_cache_valid(&f));
        let _ = fs::remove_dir_all(&dir);
        let src = include_str!("main.rs");
        assert!(src.contains("restart biasa TIDAK migrasi/normalisasi/probe"));
        assert!(src.contains("rain_health_reset(st, \"Restart manual\")"));
        assert!(src.contains("circuit breaker Hujan"));
        assert!(!src.contains("rain_sources_suara_hujan(st);\n    let b = st.bakso"));
        let ui = include_str!("ui.html");
        assert!(ui.contains("action_stage"));
        assert!(ui.contains("health_next_attempt_in_secs"));
    }

    #[test]
    fn manual_off_persisten_hanya_app() {
        // Regresi v1.0.119: Stop manual harus terbaca lagi sesudah
        // panel restart; baris asing/php tidak ikut memblokir.
        let dir = std::env::temp_dir().join(format!("hozin-manual-off-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        fs::write(dir.join("manual-off.txt"), "app:warung-bakso\napp:bot-wa\nphp:laswate\n\n").unwrap();
        let set = manual_off_load(&dir);
        assert!(set.contains("app:warung-bakso"));
        assert!(set.contains("app:bot-wa"));
        assert!(!set.contains("php:laswate"));
        assert_eq!(set.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn kartu_hujan_di_aplikasi_selalu_tampil_tanpa_key() {
        // Regresi v1.0.123: Hujan tidak muncul di menu Aplikasi
        // karena hanya apps.tsv yang dibaca. Kartu bawaan harus
        // selalu ada, menyebut live kedua, auto-start mengikuti
        // rain_enabled, dan tidak memuat stream key.
        let j = rain_app_json_inner(true, true, 4242, false, "/root/hozin-panel/panel-data/apps/hujan-asmr");
        assert!(j.contains("\"name\":\"hujan-asmr\""));
        assert!(j.contains("Live kedua"));
        assert!(j.contains("\"running\":true"));
        assert!(j.contains("\"pid\":4242"));
        assert!(j.contains("\"autostart\":true"));
        assert!(j.contains("\"builtin\":true"));
        let mati = rain_app_json_inner(false, false, 0, true, "/x");
        assert!(mati.contains("\"running\":false"));
        assert!(mati.contains("\"autostart\":false"));
        assert!(mati.contains("\"manual_off\":true"));
    }

    #[test]
    fn bulk_persen_naik_benar_bukan_noop() {
        // 1% dari harga sekarang, dibulatkan ke atas kelipatan 500:
        // benar-benar naik, tidak kembali ke harga lama.
        assert_eq!(bakso_bulk_price(10000, Some(1.0), None), 10500);
        assert_eq!(bakso_bulk_price(5000, Some(1.0), None), 5500);
        assert_eq!(bakso_bulk_price(15000, Some(10.0), None), 16500);
        assert_eq!(bakso_bulk_price(12000, Some(2.5), None), 12500);
        assert_eq!(bakso_bulk_price(100000, Some(10.0), None), 100000);
    }

    #[test]
    fn bulk_tambah_rupiah_dari_harga_sekarang() {
        assert_eq!(bakso_bulk_price(10000, None, Some(1000)), 11000);
        assert_eq!(bakso_bulk_price(5000, None, Some(1000)), 6000);
        assert_eq!(bakso_bulk_price(99500, None, Some(1000)), 100000);
    }

    #[test]
    fn range_valid_dan_suffix() {
        assert_eq!(parse_http_range("bytes=0-99", 1000), Some(Some((0, 100))));
        assert_eq!(parse_http_range("bytes=900-", 1000), Some(Some((900, 1000))));
        assert_eq!(parse_http_range("bytes=999-999", 1000), Some(Some((999, 1000))));
        assert_eq!(parse_http_range("bytes=-100", 1000), Some(Some((900, 1000))));
        assert_eq!(parse_http_range("bytes=-1", 1000), Some(Some((999, 1000))));
        // Suffix lebih besar dari berkas = seluruh berkas.
        assert_eq!(parse_http_range("bytes=-1000", 1000), Some(Some((0, 1000))));
        assert_eq!(parse_http_range("bytes=-2000", 1000), Some(Some((0, 1000))));
        // Ujung dijepit ke len, termasuk usize::MAX dan overflow digit.
        assert_eq!(parse_http_range("bytes=0-999999", 1000), Some(Some((0, 1000))));
        assert_eq!(parse_http_range("bytes=0-18446744073709551615", 1000), Some(Some((0, 1000))));
        assert_eq!(parse_http_range("bytes=0-99999999999999999999999999", 1000), Some(Some((0, 1000))));
        assert_eq!(parse_http_range("bytes=-99999999999999999999999999", 1000), Some(Some((0, 1000))));
        assert_eq!(parse_http_range("Bytes=0-9", 1000), Some(Some((0, 10))));
    }

    #[test]
    fn range_tidak_valid_416() {
        for h in ["bytes=100-50", "bytes=1000-1000", "bytes=1000-", "bytes=-0",
                  "bytes=-", "bytes=", "bytes=abc-def", "bytes=1-2,4-5",
                  "bytes=5-9-11", "bytes=+5-9", "bytes=99999999999999999999999999-"] {
            assert_eq!(parse_http_range(h, 1000), Some(None), "header {}", h);
        }
        // Berkas kosong: semua range bytes tidak terpenuhi.
        for h in ["bytes=0-0", "bytes=0-", "bytes=-1", "bytes=-0"] {
            assert_eq!(parse_http_range(h, 0), Some(None), "header {}", h);
        }
        // Unit bukan bytes diabaikan (balas 200 utuh), bukan 416.
        assert_eq!(parse_http_range("items=0-5", 1000), None);
        assert_eq!(parse_http_range("garbage", 1000), None);
        assert_eq!(parse_http_range("", 1000), None);
    }

    #[test]
    fn range_invariant_start_end_len() {
        for len in [0usize, 1, 10, 1000] {
            for h in ["bytes=0-0", "bytes=0-", "bytes=-1", "bytes=5-3",
                      "bytes=0-18446744073709551615", "bytes=-18446744073709551615"] {
                if let Some(Some((s, e))) = parse_http_range(h, len) {
                    assert!(s < e && e <= len, "{} len {} -> {}..{}", h, len, s, e);
                }
            }
        }
    }

    #[test]
    fn truncate_utf8_tidak_membelah_karakter() {
        let mut s = String::from("hello");
        truncate_utf8(&mut s, 10);
        assert_eq!(s, "hello");
        truncate_utf8(&mut s, 3);
        assert_eq!(s, "hel");
        // é = 2 byte: batas di tengahnya mundur ke sebelum é.
        let mut s = String::from("a\u{e9}bc");
        truncate_utf8(&mut s, 2);
        assert_eq!(s, "a");
        let mut s = String::from("a\u{e9}bc");
        truncate_utf8(&mut s, 3);
        assert_eq!(s, "a\u{e9}");
        // Emoji 4 byte.
        let mut s = String::from("\u{1f600}\u{1f600}");
        truncate_utf8(&mut s, 5);
        assert_eq!(s, "\u{1f600}");
        let mut s = String::from("\u{1f600}");
        truncate_utf8(&mut s, 3);
        assert_eq!(s, "");
        let mut s = String::from("abc");
        truncate_utf8(&mut s, 0);
        assert_eq!(s, "");
    }

    #[test]
    fn v165_enkripsi_mask_backup_password() {
        // Enkripsi at-rest: roundtrip, ciphertext tidak memuat
        // plaintext, AAD/kunci salah dan tamper ditolak.
        let key = [7u8; 32];
        let enc = secret_encrypt_with(&key, "key", "abcd-stream-key-rahasia-wxyz").unwrap();
        assert!(enc.starts_with("enc:v2:!") && enc.contains('@') && enc.ends_with('#'));
        assert!(enc.is_ascii());
        assert!(!enc.contains("stream-key-rahasia"));
        assert_eq!(secret_decrypt_with(&key, "key", &enc).unwrap(),
                   ("abcd-stream-key-rahasia-wxyz".to_string(), true));
        assert!(secret_decrypt_with(&key, "rain_key", &enc).is_err());
        assert!(secret_decrypt_with(&[8u8; 32], "key", &enc).is_err());
        let mut tamper = enc.clone();
        let pos = tamper.len() - 2;
        tamper.replace_range(pos..pos+1, "A");
        if tamper == enc { tamper.replace_range(pos..pos+1, "B"); }
        assert!(secret_decrypt_with(&key, "key", &tamper).is_err());
        // Migrasi format lama: v2 simbol lama (§¶†) dan v1 hex dari
        // ciphertext yang sama tetap terbaca.
        let body = enc.strip_prefix("enc:v2:!").unwrap().strip_suffix('#').unwrap();
        let (n64, c64) = body.split_once('@').unwrap();
        let lama_simbol = format!("enc:v2:§{}¶{}†", n64, c64);
        assert_eq!(secret_decrypt_with(&key, "key", &lama_simbol).unwrap().0,
                   "abcd-stream-key-rahasia-wxyz");
        let lama_v1 = format!("enc:v1:{}:{}", hex(&unb64url(n64).unwrap()),
                              hex(&unb64url(c64).unwrap()));
        assert_eq!(secret_decrypt_with(&key, "key", &lama_v1).unwrap().0,
                   "abcd-stream-key-rahasia-wxyz");
        // Plaintext lama dikenali untuk migrasi.
        assert_eq!(secret_decrypt_with(&key, "key", "lama-plaintext").unwrap(),
                   ("lama-plaintext".to_string(), false));
        // Mask 4 depan + 4 ekor, key utuh tidak tampil di JSON.
        let mut b = Bakso::default();
        b.destinations.push(LiveDest { id: "youtube".into(), name: "YouTube".into(),
            server: "rtmp://a.rtmp.youtube.com/live2".into(),
            key: "abcd-stream-key-rahasia-wxyz".into(), enabled: true });
        b.rain_key = "hujan-key-12345678".into();
        let j = stream_keys_json_inner(&b, true, false);
        assert!(j.contains("\"masked\":\"abcd…wxyz\""), "{}", j);
        assert!(!j.contains("stream-key-rahasia"), "{}", j);
        assert!(!j.contains("hujan-key-12345678"), "{}", j);
        // Backup terikat password admin: password benar membuka,
        // salah/kosong ditolak (VPS lain tanpa password tidak bisa).
        let stored = make_pass_hash("password-admin-uji").unwrap();
        assert!(stored.starts_with("argon2id:"));
        assert!(check_pass_hash(&stored, "password-admin-uji"));
        assert!(!check_pass_hash(&stored, "salah"));
        let (alg, salt, m, t, p, material) = pass_material(&stored).unwrap();
        let kek = backup_kek(&material, "00112233445566778899aabbccddeeff");
        let enc_bakso = bakso_conf_text(&b, &|f, plain| secret_encrypt_with(&kek, f, plain)).unwrap();
        assert!(!enc_bakso.contains("stream-key-rahasia"));
        let tg = Telegram::default();
        let enc_tg = tg_conf_text(&tg, &|f, plain| secret_encrypt_with(&kek, f, plain)).unwrap();
        let export = format!("hozin-panel-secrets-v1\nalg={}\nadmin_salt={}\nadmin_m={}\nadmin_t={}\nadmin_p={}\nbackup_salt=00112233445566778899aabbccddeeff\n===bakso.conf===\n{}===telegram.conf===\n{}",
            alg, salt, m, t, p, enc_bakso, enc_tg);
        let (plain_bakso, _, _) = secrets_import_text(&export, "password-admin-uji").unwrap();
        assert!(plain_bakso.contains("abcd-stream-key-rahasia-wxyz"));
        assert!(secrets_import_text(&export, "password-salah").is_err());
        assert!(secrets_import_text(&export, "").is_err());
        // Hash legacy tetap terverifikasi untuk migrasi login.
        let legacy = format!("saltlama:1000:{}", hash_pass("saltlama", "pw-lama", 1000));
        assert!(check_pass_hash(&legacy, "pw-lama"));
        assert!(!check_pass_hash(&legacy, "salah"));
    }

    #[test]
    fn v165_anti_dorking_path() {
        for p in ["/.env", "/.env.local", "/.git/config", "/wp-config.php",
                  "/panel-data/bakso.conf", "/panel-secret.key",
                  "/backup-123.tar.gz", "/secrets.enc", "/password.hash",
                  "/app.log", "/dump.sql", "/x.conf", "/id_rsa"] {
            assert!(path_sensitif(p), "{}", p);
        }
        for p in ["/", "/index.html", "/gambar.jpg", "/css/style.css",
                  "/wp-content/uploads/foto.webp"] {
            assert!(!path_sensitif(p), "{}", p);
            assert!(file_publik_diizinkan(p), "{}", p);
        }
        for p in ["/script.php", "/arsip.zip", "/data.json", "/README.md", "/.env"] {
            assert!(!file_publik_diizinkan(p), "{}", p);
        }
        let src = include_str!("main.rs");
        assert!(src.contains("X-Robots-Tag: noindex, nofollow"));
        assert!(src.contains("sec-fetch-site"));
        assert!(src.contains("/api/secrets/rotate"));
    }

    #[test]
    fn mask_token_berbasis_karakter() {
        assert_eq!(mask_token(""), "");
        assert_eq!(mask_token("abc"), "…");
        assert_eq!(mask_token("12345678"), "…");
        assert_eq!(mask_token("123456789"), "1234…6789");
        // Multibyte tidak boleh panic (slice byte lama panic di sini).
        assert_eq!(mask_token("\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}"),
                   "\u{e9}\u{e9}\u{e9}\u{e9}…\u{e9}\u{e9}\u{e9}\u{e9}");
        assert_eq!(mask_token("\u{1f600}\u{1f600}\u{1f600}\u{1f600}\u{1f600}\u{1f600}\u{1f600}\u{1f600}\u{1f600}\u{1f600}"),
                   "\u{1f600}\u{1f600}\u{1f600}\u{1f600}…\u{1f600}\u{1f600}\u{1f600}\u{1f600}");
    }

    #[test]
    fn token_dan_otp_bentuk_benar() {
        let t = rand_token().expect("urandom tersedia di mesin uji");
        assert_eq!(t.len(), 48);
        assert!(t.bytes().all(|c| c.is_ascii_hexdigit()));
        let o = otp_code().expect("urandom tersedia di mesin uji");
        assert_eq!(o.len(), 6);
        assert!(o.bytes().all(|c| c.is_ascii_digit()));
    }

    #[cfg(unix)]
    #[test]
    fn run_timeout_output_besar_tidak_deadlock() {
        // >1 MB di stdout DAN stderr: pipe penuh tidak boleh menggantung.
        let out = run_timeout(
            r#"head -c 1500000 /dev/zero | tr '\0' 'a'; head -c 1500000 /dev/zero | tr '\0' 'b' >&2"#,
            "/tmp", 30);
        assert!(out.starts_with('a'), "awal output: {:.40}", out);
        assert!(out.contains("[output dipotong]"));
        assert!(out.len() <= 200_000 + "\n[output dipotong]".len());
    }

    #[cfg(unix)]
    #[test]
    fn run_timeout_bunuh_proses_lewat_batas() {
        let t0 = Instant::now();
        let out = run_timeout("sleep 5", "/tmp", 1);
        assert!(out.contains("dihentikan"), "output: {}", out);
        assert!(t0.elapsed() < Duration::from_secs(4), "elapsed {:?}", t0.elapsed());
    }

    #[cfg(unix)]
    #[test]
    fn run_timeout_stdout_dan_stderr() {
        let out = run_timeout("echo halo; echo galat >&2", "/tmp", 10);
        assert!(out.contains("halo"), "output: {}", out);
        assert!(out.contains("galat"), "output: {}", out);
    }

    #[test]
    fn progres_pasang_dari_penanda_terakhir() {
        // Label harus mengikuti log terakhir: pip dilewati tidak boleh
        // tampil "Memasang Pillow + pytchat" seperti label statis lama.
        let log = "[bakso 10%] Menyiapkan\n[bakso 55%] Paket Python sudah lengkap, pip dilewati.\n";
        assert_eq!(bakso_progress_from_log(log),
                   Some((55, "Paket Python sudah lengkap, pip dilewati.".into())));
        let log2 = "[bakso 55%] Memasang yang kurang saja: qrcode...\nnoise\n";
        assert_eq!(bakso_progress_from_log(log2).unwrap().1,
                   "Memasang yang kurang saja: qrcode...");
        assert_eq!(bakso_progress_from_log("tanpa penanda"), None);
    }
    #[test]
    fn start_telegram_berubah_hanya_bila_tujuan_beda() {
        // Regresi v1.0.120: Start Telegram tidak boleh me-restart live
        // yang sudah mengirim ke Telegram (tujuan sama + aktif), dan
        // wajib menerapkan ulang bila tujuan baru/dimatikan/berubah.
        let srv = "rtmps://dc5-1.rtmp.t.me/s";
        let aktif = Some(LiveDest { id: "telegram".into(), name: "Telegram".into(),
            server: srv.into(), key: "kunci-contoh".into(), enabled: true });
        assert!(!bakso_telegram_berubah(&aktif, srv, "kunci-contoh"));
        assert!(!bakso_telegram_berubah(&aktif, "rtmps://dc5-1.rtmp.t.me/s/", "kunci-contoh"));
        assert!(bakso_telegram_berubah(&None, srv, "kunci-contoh"));
        let mati = Some(LiveDest { enabled: false, ..aktif.clone().unwrap() });
        assert!(bakso_telegram_berubah(&mati, srv, "kunci-contoh"));
        assert!(bakso_telegram_berubah(&aktif, "rtmps://dc4-1.rtmp.t.me/s", "kunci-contoh"));
        assert!(bakso_telegram_berubah(&aktif, srv, "kunci-lain"));
    }

    #[test]
    fn sumber_telegram_utama_bawaan_hujan_dipilih() {
        // Regresi v1.0.121: sumber Telegram bisa dipilih dan yang
        // aktif ditampilkan; bawaan lama tetap live utama.
        let mut b = Bakso::default();
        b.active_live = "bakso".into();
        assert_eq!(bakso_telegram_source(&b), "utama");
        b.destinations.push(LiveDest { id: "youtube".into(), name: "YouTube".into(),
            server: "rtmp://a.rtmp.youtube.com/live2".into(),
            key: "key-yt".into(), enabled: true });
        b.destinations.push(LiveDest { id: "telegram".into(), name: "Telegram".into(),
            server: "rtmps://dc5-1.rtmp.t.me/s".into(),
            key: "key-tg".into(), enabled: true });
        // Sumber utama: Telegram ikut tee live utama.
        assert_eq!(bakso_active_destinations(&b).len(), 2);
        let j = telegram_sources_json_inner(&b, true, false);
        assert!(j.contains("\"id\":\"utama\"") && j.contains("\"active\":true"), "{}", j);
        assert!(j.contains("Warung Bakso"), "{}", j);
        // Sumber hujan: Telegram keluar dari tee utama (satu key satu
        // koneksi), aktifnya mengikuti proses hujan.
        b.telegram_source = "hujan".into();
        let aktif = bakso_active_destinations(&b);
        assert_eq!(aktif.len(), 1);
        assert_eq!(aktif[0].id, "youtube");
        assert!(bakso_telegram_ke_hujan(&b));
        let j = telegram_sources_json_inner(&b, true, true);
        assert!(j.contains("\"id\":\"hujan\"") && j.contains("Hujan ASMR"), "{}", j);
        // Hujan berhenti = tidak ada sumber aktif walau utama jalan.
        let j = telegram_sources_json_inner(&b, true, false);
        assert!(!j.contains("\"active\":true"), "{}", j);
        // Daftar stream key: Telegram dipakai hujan, bukan utama.
        let j = stream_keys_json_inner(&b, true, true);
        assert!(j.contains("Hujan ASMR \u{2192} Telegram"), "{}", j);
        // Hujan boleh jalan hanya untuk Telegram tanpa key kedua.
        b.rain_server = "rtmp://a.rtmp.youtube.com/live2".into();
        assert!(rain_validate(&b).is_ok());
        // Telegram dimatikan + tanpa key kedua = tidak ada keluaran.
        b.destinations[1].enabled = false;
        assert!(rain_validate(&b).is_err());
    }

    #[test]
    fn shell_pembungkus_bukan_ffmpeg_hujan() {
        // Regresi v1.0.128 Hujan mati terus: shell pembungkus
        // start_proc_env (sh -c "nice ffmpeg ... hujan-loop.mp4
        // ... -f tee ... | python3 sensor") cmdline-nya mengandung
        // ffmpeg + hujan-loop.mp4 + -f tee, jadi filter lama
        // menghitungnya sebagai ffmpeg Hujan kedua dan watchdog
        // duplikat membunuh ffmpeg asli tiap putaran supervisor.
        assert!(cmdline_is_ffmpeg(
            "ffmpeg -hide_banner -stream_loop -1 -re -i hujan-loop.mp4 -c copy -f tee [f=flv]rtmp://a.rtmp.youtube.com/live2/KEY"));
        assert!(cmdline_is_ffmpeg("/usr/bin/ffmpeg -i sumber-live.mp4 -f tee x"));
        assert!(!cmdline_is_ffmpeg(
            "sh -c nice -n 5 ffmpeg -stream_loop -1 -re -i hujan-loop.mp4 -c copy -f tee [f=flv]rtmp://a.rtmp.youtube.com/live2/$RAIN_STREAM_KEY | python3 -u -c sensor"));
        assert!(!cmdline_is_ffmpeg(
            "python3 -u -c import os,sys; sensor RAIN_STREAM_KEY"));
        assert!(!cmdline_is_ffmpeg("python3 main.py"));
        assert!(!cmdline_is_ffmpeg(""));
    }

    #[test]
    fn playlist_hujan_nonaktif_dilewati_berurutan() {
        // v1.0.131: 5 sumber, sumber 1 dan 3 dinonaktifkan,
        // yang diputar berurutan tinggal 2, 4, 5.
        let mut b = Bakso::default();
        for i in 1..=5u64 {
            b.rain_sources.push(RainSource { id: i,
                name: format!("hujan{}.mp4", i), info: String::new(),
                enabled: i != 1 && i != 3 });
        }
        let aktif: Vec<u64> = rain_sources_enabled(&b).iter().map(|r| r.id).collect();
        assert_eq!(aktif, vec![2, 4, 5]);
        // Semua nonaktif = daftar kosong (fallback loop bawaan).
        for r in &mut b.rain_sources { r.enabled = false; }
        assert!(rain_sources_enabled(&b).is_empty());
        // Sumber tunggal lama tampil sebagai sumber 1 aktif.
        let mut lama = Bakso::default();
        lama.rain_source_name = "lama.mp4".into();
        let view = rain_sources_view(&lama);
        assert_eq!(view.len(), 1);
        assert!(view[0].enabled && view[0].name == "lama.mp4");
        // Penanda cmdline playlist; normalisasi unggahan bukan live.
        assert!(rain_cmdline("ffmpeg -f concat -safe 0 -i daftar-sumber-hujan.txt -c copy -f tee x"));
        assert!(!rain_cmdline("ffmpeg -i .unggahan.tmp-1.mp4 .normalisasi-1.mp4"));
    }


    #[test]
    fn suara_hujan_sinkron_untuk_mp4_tanpa_audio() {
        // v1.0.132: MP4 tanpa audio diberi suara hujan stereo
        // sinkron, bukan sunyi; fade keluar tepat di ujung video.
        let f = rain_suara_hujan_filter(10.0);
        assert!(f.contains("join=inputs=2:channel_layout=stereo"), "{}", f);
        assert!(f.contains("afade=t=in:st=0:d=0.25"), "{}", f);
        assert!(f.contains("afade=t=out:st=9.750:d=0.25"), "{}", f);
        assert!(!f.contains("anullsrc"), "{}", f);
        // Durasi tidak terbaca: tanpa fade keluar, tetap jalan.
        assert!(!rain_suara_hujan_filter(0.0).contains("afade=t=out"));
        // Label info lama sunyi berubah, info lain tidak disentuh.
        assert_eq!(rain_info_suara_hujan("hevc 704x1248 \u{00b7} 10 detik \u{00b7} tanpa audio (diberi sunyi)"),
            "hevc 704x1248 \u{00b7} 10 detik \u{00b7} tanpa audio (suara hujan dibuat panel, sinkron)");
        assert_eq!(rain_info_suara_hujan("h264 720x1280 \u{00b7} 30 detik"),
            "h264 720x1280 \u{00b7} 30 detik");
        // Seed deterministik per berkas.
        assert_eq!(rain_suara_seed(Path::new("sumber-1.mp4")),
                   rain_suara_seed(Path::new("sumber-1.mp4")));
    }

    #[test]
    fn telegram_server_hanya_rtmp_t_me() {
        assert!(bakso_telegram_server_ok("rtmps://dc4-1.rtmp.t.me/s"));
        assert!(bakso_telegram_server_ok("rtmps://dc1-1.rtmp.t.me/s/"));
        assert!(!bakso_telegram_server_ok("rtmps://evil.example.com/s"));
        assert!(!bakso_telegram_server_ok("rtmps://dc4-1.rtmp.t.me.evil.com/s"));
        assert!(!bakso_telegram_server_ok("https://dc4-1.rtmp.t.me/s"));
        assert!(!bakso_telegram_server_ok("rtmps://dc4-1.rtmp.t.me/s?key=abc"));
        assert!(!bakso_telegram_server_ok(""));
    }

    #[test]
    fn rain_validate_key_kedua() {
        let mut b = Bakso::default();
        b.rain_server = "rtmp://a.rtmp.youtube.com/live2".into();
        // Key kosong ditolak dengan petunjuk buat live kedua.
        assert!(rain_validate(&b).is_err());
        b.rain_key = "key-hujan".into();
        assert!(rain_validate(&b).is_ok());
        // Key sama dengan tujuan utama YouTube (host b.rtmp pun
        // ingest yang sama) ditolak: dua live berebut key.
        b.destinations.push(LiveDest { id: "youtube".into(), name: "YouTube".into(),
            server: "rtmp://b.rtmp.youtube.com/live2".into(),
            key: "key-hujan".into(), enabled: true });
        assert!(rain_validate(&b).is_err());
        // Key berbeda lolos; server bukan RTMP ditolak.
        b.rain_key = "key-lain".into();
        assert!(rain_validate(&b).is_ok());
        b.rain_server = "https://contoh".into();
        assert!(rain_validate(&b).is_err());
    }

    #[test]
    fn stream_key_conflict_deteksi_pemakai() {
        let mut b = Bakso::default();
        b.active_live = "bakso".into();
        b.destinations.push(LiveDest { id: "youtube".into(), name: "YouTube".into(),
            server: "rtmp://a.rtmp.youtube.com/live2".into(),
            key: "key-utama".into(), enabled: true });
        b.destinations.push(LiveDest { id: "cadangan".into(), name: "Cadangan".into(),
            server: "rtmp://a.rtmp.youtube.com/live2".into(),
            key: "key-cadangan".into(), enabled: false });
        b.rain_server = "rtmp://b.rtmp.youtube.com/live2".into();
        b.rain_key = "key-hujan".into();
        // Host b.rtmp pun ingest YouTube yang sama.
        assert!(stream_key_conflict(&b, "rtmp://b.rtmp.youtube.com/live2", "key-utama", "")
            .unwrap().contains("Warung Bakso"));
        assert!(stream_key_conflict(&b, "rtmp://a.rtmp.youtube.com/live2", "key-hujan", "")
            .unwrap().contains("Hujan ASMR"));
        assert!(stream_key_conflict(&b, "rtmp://a.rtmp.youtube.com/live2", "key-cadangan", "")
            .unwrap().contains("cadangan"));
        assert!(stream_key_conflict(&b, "rtmp://a.rtmp.youtube.com/live2", "key-baru", "").is_none());
        // Mengubah tujuan sendiri bukan konflik dengan dirinya.
        assert!(stream_key_conflict(&b, "rtmp://a.rtmp.youtube.com/live2", "key-utama", "youtube").is_none());
        assert_eq!(key_fingerprint("key-utama").len(), 6);
        assert!(!key_fingerprint("key-utama").contains("utama"));
    }
    #[test]
    fn last_update_parse_catatan() {
        assert_eq!(last_update_parse("version=1.0.106\nat=1798370000\n"),
            ("1.0.106".to_string(), 1798370000));
        // Urutan bebas + spasi; baris asing diabaikan.
        assert_eq!(last_update_parse("at= 42 \nfoo=bar\nversion=1.0.99\n"),
            ("1.0.99".to_string(), 42));
        // Kosong/rusak = belum ada catatan (dicatat ulang saat start).
        assert_eq!(last_update_parse(""), (String::new(), 0));
        assert_eq!(last_update_parse("version=\nat=bukan-angka\n"),
            (String::new(), 0));
    }
    #[test]
    fn status_semua_key_semua_platform() {
        // Platform semua key dikenali, bukan hanya YouTube.
        assert_eq!(key_platform("youtube", "YouTube", "rtmp://a.rtmp.youtube.com/live2"), "YouTube");
        assert_eq!(key_platform("tiktok", "TikTok", "rtmp://contoh.tiktokcdn.com/live"), "TikTok");
        assert_eq!(key_platform("telegram", "Telegram", "rtmps://dc4-1.rtmp.t.me/s/"), "Telegram");
        assert_eq!(key_platform("fb", "Facebook", "rtmps://live-api-s.facebook.com/rtmp/"), "Facebook");
        assert!(key_platform("x", "Lain", "rtmp://server.contoh/live").starts_with("RTMP lain"));
        let mut b = Bakso::default();
        b.active_live = "bakso".into();
        b.destinations.push(LiveDest { id: "youtube".into(), name: "YouTube".into(),
            server: "rtmp://a.rtmp.youtube.com/live2".into(),
            key: "kunci-yt-rahasia".into(), enabled: true });
        b.destinations.push(LiveDest { id: "telegram".into(), name: "Telegram".into(),
            server: "rtmps://dc4-1.rtmp.t.me/s/".into(),
            key: "kunci-tg-rahasia".into(), enabled: true });
        b.destinations.push(LiveDest { id: "tiktok".into(), name: "TikTok".into(),
            server: "rtmp://contoh.tiktokcdn.com/live".into(),
            key: String::new(), enabled: true });
        // Hujan belum ada key: tetap tampil.
        let j = stream_keys_json_inner(&b, true, false);
        assert!(j.contains("\"platform\":\"Telegram\""), "{}", j);
        assert!(j.contains("\"platform\":\"TikTok\""), "{}", j);
        assert!(j.contains("\"status\":\"dipakai\""), "{}", j);
        assert!(j.contains("\"status\":\"belum-ada-key\""), "{}", j);
        assert!(j.contains("__rain__"), "{}", j);
        assert!(!j.contains("kunci-yt-rahasia") && !j.contains("kunci-tg-rahasia"), "{}", j);
        // Live berhenti: terpasang, bukan dipakai.
        let j2 = stream_keys_json_inner(&b, false, false);
        assert!(j2.contains("\"status\":\"terpasang\""), "{}", j2);
        assert!(!j2.contains("\"status\":\"dipakai\""), "{}", j2);
    }

    #[test]
    fn starttime_pidfile_identitas_proses() {
        // stat: pid (comm) state ppid ... starttime field 22.
        let stat = "123 (python3) S 1 123 123 0 -1 4194304 100 0 0 0 10 5 0 0 20 0 3 0 987654 1000000";
        assert_eq!(proc_starttime_from_stat(stat), "987654");
        assert_eq!(proc_starttime_from_stat("rusak"), "");
    }

    #[test]
    fn log_install_realtime_bersih_dan_ekor() {
        // Progress apt/pip memakai \r + ANSI: yang tampil harus baris
        // bersih terakhir = keadaan sekarang, bukan satu baris raksasa.
        let raw = "[bakso 55%] Memasang yang kurang saja: Pillow\n$ pip install Pillow\nCollecting Pillow\n\u{1b}[32mDownloading pillow.whl (6.9 MB)\u{1b}[0m\r  10%\r  90%\n\nInstalling collected packages: Pillow\n";
        let (tail, last) = log_tail_text(raw, 3);
        assert_eq!(last, "Installing collected packages: Pillow");
        assert_eq!(tail.lines().count(), 3);
        assert!(!tail.contains('\u{1b}') && !tail.contains('\r'), "{:?}", tail);
        assert!(tail.contains("90%"), "{:?}", tail);
        let (tail2, last2) = log_tail_text("", 40);
        assert!(tail2.is_empty() && last2.is_empty());
        assert_eq!(clean_log_line("  Get:3 http://deb.debian.org  "), "Get:3 http://deb.debian.org");
    }
    #[test]
    fn keluaran_hujan_selalu_tee_recovery() {
        // Regresi v1.0.124: status Hujan kedip jalan/berhenti
        // karena keluaran tunggal FLV langsung mati saat ingest
        // menolak/putus. Semua kombinasi keluaran wajib tee +
        // fifo recovery, tidak ada "-f flv" langsung lagi.
        for (hujan, tg, slaves) in [(true, false, 1), (false, true, 1), (true, true, 2)] {
            let k = rain_keluaran(hujan, tg);
            assert!(k.contains("-f tee"), "{}", k);
            assert!(k.contains("recover_any_error=1"), "{}", k);
            assert!(k.contains("max_recovery_attempts=1000"), "{}", k);
            assert!(k.contains("restart_with_keyframe=1"), "{}", k);
            assert_eq!(k.matches("[f=flv:flvflags=no_duration_filesize:onfail=ignore]").count(), slaves, "{}", k);
            assert!(!k.contains("-f flv"), "{}", k);
        }
    }
    #[test]
    fn sumber_mp4_tanpa_audio_tidak_map_ganda() {
        // v1.0.125: sumber MP4 tanpa audio sudah memetakan
        // 0:v + anullsrc 1:a di masukan; keluaran tee tidak boleh
        // menambah -map 0:a (trek tidak ada) lagi.
        let k = rain_keluaran_map(true, false, false);
        assert!(!k.contains("-map"), "{}", k);
        assert!(k.contains("-f tee") && k.contains("recover_any_error=1"), "{}", k);
        let k2 = rain_keluaran_map(true, false, true);
        assert!(k2.contains("-map 0:v -map 0:a"), "{}", k2);
    }
    #[test]
    fn kaki_sekunder_mati_tidak_restart_backup_dibatasi() {
        // v1.0.152 regresi Kas 28 Des: kaki 1/2 mati berjam-jam,
        // peringatan spam tiap menit, backup 51MB tanpa batas.
        let src = include_str!("main.rs");
        // Log dedupe: berubah + pengingat 30 menit, nama tujuan.
        assert!(src.contains("kaki mati: {}"));
        assert!(src.contains("Duration::from_secs(1800)"));
        assert!(src.contains("tujuan aktif; kaki mati: {}; live utama tidak direstart"));
        // Kaki mati lama berhenti dihitung/dikirim planner+env.
        assert!(src.contains("bakso_destinations_hidup"));
        assert!(src.contains("dest_mati_lama"));
        // Backup dibatasi bandwidth.
        assert!(src.contains("--limit-rate"));
        assert!(src.contains("200K"));
        // Alasan panel mulai tercatat dari heartbeat.
        assert!(src.contains(".panel-heartbeat"));
        assert!(src.contains("panel sebelumnya pid"));
        // Hujan adopsi beda planner saja tidak dibunuh.
        assert!(src.contains("beda bitrate planner saja BUKAN alasan"));
        // Game: kaki sekunder gagal tidak restart sesi, retry 30dtk.
        assert!(!BAKSO_MAIN_PY.contains("kaki RTMP tujuan gagal berulang (slave tee), restart sesi"));
        assert!(BAKSO_MAIN_PY.contains("recovery_wait_time=30"));
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76")); assert!(BAKSO_MAIN_PY.contains("_harga_tween")); assert!(BAKSO_MAIN_PY.contains("animate = False"));
    }
    #[test]
    fn metric_cpu_sandbox_vs_efektif_throttling_per_proses() {
        // Regresi Kas 28 Des 12:41: Altare 38,95% dari kuota 125%
        // (1,25 core) vs panel lama 0,35 core/102,7% (kuota level
        // sub-cgroup terkecil disebut kuota container).
        assert_eq!(cpu_max_parse("125000 100000"), Some(1.25));
        assert_eq!(cpu_max_parse("35000 100000"), Some(0.35));
        assert_eq!(cpu_max_parse("max 100000"), None);
        let (usage, nr, thr) = cpu_stat_parse(
            "usage_usec 490000000\nuser_usec 1\nnr_throttled 42\nthrottled_usec 123000\n");
        assert_eq!((usage, nr, thr), (490_000_000, 42, 123_000));
        let src = include_str!("main.rs");
        // Angka utama sandbox (Altare), efektif+throttling+per proses tampil.
        assert!(src.contains("cpu_quota_sandbox"));
        assert!(src.contains("cpu_quota_efektif"));
        assert!(src.contains("cpu_throttled_ms_per_s"));
        assert!(src.contains("cpu_procs"));
        assert!(src.contains("Hujan ASMR (ffmpeg)"));
        assert!(src.contains("Warung Bakso (render/chat/TTS)"));
        // Prioritas: Hujan/WP/MariaDB nice +15, backup nice +19,
        // backup terjadwal ditunda saat live maks 6 jam.
        assert!(src.contains("nice -n 15 ffmpeg"));
        assert!(src.contains("mode darurat CPU anti-lag: Hujan ASMR dipause"));
        assert!(src.contains("nice -n 15 php"));
        assert!(src.contains("backup Telegram terjadwal ditunda"));
        assert!(src.contains("6 * 3600"));
        // Preset tidak diturunkan berdasar metric panel; speed
        // parah sesi sendiri boleh menurunkan preset lebih awal.
        assert!(BAKSO_MAIN_PY.contains("v192 veryfast fallback"));
        assert!(BAKSO_MAIN_PY.contains("ENCODER_PRESETS = (\"veryfast\", \"superfast\", \"ultrafast\")"));
        // UI menampilkan kuota sandbox + throttling + per proses.
        assert!(UI.contains("cpu_quota_sandbox"));
        assert!(UI.contains("st-cpu-procs"));
        assert!(UI.contains("throttling CPU"));
    }
    #[test]
    fn cpu_dialihkan_ke_ram_v153() {
        // Kas 28 Des 13:18: kuota efektif 0,35 core 101,9%,
        // throttling 4851ms/dtk, Panel 0,13 core, RAM 666MB/4GB.
        let src = include_str!("main.rs");
        assert!(UI.contains("const POLL_MS=5000"));
        assert!(UI.contains("pollTick%15===1"));
        assert!(UI.contains("kuota efektif cgroup"));
        assert!(UI.contains("konsol Altare nominal 1,25 core"));
        assert!(src.contains("Duration::from_millis(5000)"));
        assert!(src.contains("static LABELS"));
        assert!(src.contains("fn tail_file"));
        assert!(src.contains("warnings_uncached"));
        assert!(src.contains("from_millis(1500)"));
        assert!(BAKSO_MAIN_PY.contains("CACHE_BUDGET = _cache_budget()"));
        assert!(BAKSO_MAIN_PY.contains("trim(0.90)"));
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76"));
    }
    #[test]
    fn bitrate_menghitung_total_egress_termasuk_hujan() {
        // v1.0.156: cadangan bawaan 350k, audio Bakso 96k,
        // Hujan berebut 250k+128k, bulat ke bawah, total
        // tidak pernah melewati anggaran. Render 720x1280@20.
        let p = egress_plan(0, 1, 0);
        assert_eq!((p.bakso_video_kbps, p.terencana_kbps), (2500, 2746));
        let p = egress_plan(0, 2, 0);
        assert_eq!((p.bakso_video_kbps, p.terencana_kbps), (1300, 2942));
        let p = egress_plan(0, 1, 1);
        assert_eq!((p.bakso_video_kbps, p.hujan_video_kbps, p.terencana_kbps), (1500, 150, 1960));
        let p = egress_plan(0, 2, 1);
        assert_eq!((p.bakso_video_kbps, p.hujan_video_kbps, p.terencana_kbps), (1200, 150, 2956));
        assert_eq!(p.cadangan_kbps, 150);
        // Target lantai 2600k persis prompt v1.0.156.
        assert_eq!(egress_plan(2600, 2, 1).bakso_video_kbps, 1000); // v192
        assert_eq!(egress_plan(2600, 1, 1).bakso_video_kbps, 1500);
        assert_eq!(egress_plan(2600, 2, 0).bakso_video_kbps, 1100); // v192
        // Semua kombinasi tujuan 0-4 x Hujan 0-2 di lantai.
        for b in 0..=4 { for h in 0..=2 {
            let p = egress_plan(2600, b, h);
            assert!(p.terencana_kbps <= 2600, "{}+{} {:?}", b, h, p);
        } }
        assert!(egress_plan(2600, 4, 2).alasan.contains("tujuan terlalu banyak"));
        assert!(p.terencana_kbps <= p.budget_kbps);
        // 3 Bakso + Hujan dan 2+2 tetap di dalam anggaran.
        for (b, h) in [(3, 1), (2, 2), (4, 1), (1, 2), (0, 1)] {
            let p = egress_plan(0, b, h);
            assert!(p.terencana_kbps <= p.budget_kbps, "{}+{} {:?}", b, h, p);
        }
        assert_eq!(hujan_keluaran_count(false, true, true), 0);
        assert_eq!(hujan_keluaran_count(true, true, true), 2);
        // Anggaran: buruk turun cepat, sehat lama naik pelan,
        // sehat sesaat tahan, lantai/langit dihormati.
        assert_eq!(egress_budget_berikutnya(3100, 0.7, 100.0, 18.0, 0, 0, 2800.0, 2934), 2900);
        assert_eq!(egress_budget_berikutnya(3100, 1.0, 300.0, 18.0, 0, 0, 2800.0, 2934), 3100); // v192 write saja tidak turun
        assert_eq!(egress_budget_berikutnya(3100, 1.0, 100.0, 10.0, 0, 0, 2800.0, 2934), 3100); // unik sendiri tidak cukup
        assert_eq!(egress_budget_berikutnya(3100, 1.0, 100.0, 18.0, 3, 0, 2800.0, 2934), 2900);
        assert_eq!(egress_budget_berikutnya(3100, 1.0, 100.0, 18.0, 0, 60, 2800.0, 2934), 3100);
        assert_eq!(egress_budget_berikutnya(3100, 1.0, 100.0, 18.0, 0, 180, 2800.0, 2934), 3300);
        assert_eq!(egress_budget_berikutnya(3400, 1.0, 100.0, 18.0, 0, 600, 2800.0, 2934), 3400);
        assert_eq!(egress_budget_berikutnya(2600, 0.5, 100.0, 18.0, 0, 0, 2800.0, 2934), 2600);
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76"));
        // Egress unik/detik: delta/dt nyata, sehat tidak turun,
        // lantai 700k, masa tenang 120 dtk, watchdog veto sehat.
        assert!(BAKSO_MAIN_PY.contains("/ (_now - _decision_unique_at[0])"));
        assert!(BAKSO_MAIN_PY.contains("MIN_IDX = 3"));
        assert!(BAKSO_MAIN_PY.contains("now - self.last_change >= 120"));
        assert_eq!(egress_budget_berikutnya(3100, 1.01, 55.0, 5.8, 0, 0, 0.0, 2934), 3100);
        assert_eq!(egress_budget_berikutnya(3100, 0.70, 400.0, 6.0, 0, 0, 0.0, 2934), 2900);
        let src = include_str!("main.rs");
        assert!(src.contains("egress game sehat"));
        assert!(src.contains("bakso-panel-start-guard"));
        assert!(BAKSO_MAIN_PY.contains("egress adaptif"));
    }
    #[test]
    fn satu_encode_frame_ram_v154() {
        // Kas 14:11 lag+burik sesudah v1.0.153: asumsi lama
        // polling/cache/preset cukup dibantah; kerja tersembunyi
        // encode HLS kedua + animasi latar tiap frame dipangkas.
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76"));
        assert!(BAKSO_MAIN_PY.contains("def _base_layer"));
        assert!(BAKSO_MAIN_PY.contains("BAKSO_BASE_CACHE"));
        assert!(BAKSO_MAIN_PY.contains("tee-copy, tanpa encode kedua"));
        assert!(!BAKSO_MAIN_PY.contains("split=2[mainv][webv]"));
        assert!(!BAKSO_MAIN_PY.contains("[webv]fps=6"));
        let src = include_str!("main.rs");
        assert!(src.contains("WEB_LIVE_MAX_VIEWERS: usize = 1"));
        assert!(src.contains("fps=10,setsar=1"));
    }
    #[test]
    fn perbaikan_live_v156() {
        // Tugas 1: kedip 1/2 <-> 2/2 tiap menit 1 jam maks 3
        // baris; cabang lain menyela tidak mereset kunci mati.
        let mut st = std::collections::HashMap::new();
        let mut baris = 0;
        for menit in 0..=60u64 {
            if menit % 2 == 0
                && rtmp_warn_due(&mut st, "mati:yt@a.rtmp.youtube.com:1935", menit * 60) {
                baris += 1;
            }
            let _ = rtmp_warn_due(&mut st, "veto:uji", menit * 60);
            let _ = rtmp_warn_due(&mut st, "nol:0/2", menit * 60);
        }
        assert!(baris <= 3, "baris peringatan {}", baris);
        // IP+port terbedakan walau port sama 1935.
        assert_eq!(parse_proc_remote("0100007F:0791"),
            Some(("127.0.0.1".into(), 1937)));
        assert_ne!(parse_proc_remote("0100007F:0791"),
            parse_proc_remote("0200007F:0791"));
        // Tugas 2: buruk-sehat bergantian 10 detik = nol aksi;
        // buruk menetap = tepat satu pause, sehat = satu lanjut.
        let mut h = RainHysteresis::default();
        for t in (0..600u64).step_by(10) {
            let health = if (t / 10) % 2 == 0 { (0.7, 300.0, 5.0) } else { (1.0, 50.0, 19.0) };
            assert_eq!(h.update(t, Some(health)), RainHystAction::None);
        }
        assert_eq!(h.update(600, None), RainHystAction::None);
        assert!(!h.paused);
        let mut pauses = 0;
        for t in (700..=1000u64).step_by(10) {
            if h.update(t, Some((0.7, 300.0, 5.0))) == RainHystAction::Pause { pauses += 1; }
        }
        assert_eq!(pauses, 1);
        assert_eq!(h.update(1010, None), RainHystAction::None);
        assert!(h.paused, "denyut hilang mempertahankan pause");
        let mut resumes = 0;
        for t in (1100..=1500u64).step_by(10) {
            if h.update(t, Some((1.0, 50.0, 19.0))) == RainHystAction::Resume { resumes += 1; }
        }
        assert_eq!(resumes, 1);
        // Unik rendah sendiri bukan buruk.
        assert_eq!(rain_health_class(1.0, 50.0, 5.0), 0);
        // Tugas 4/5 + sesi: penanda di sumber.
        let src = include_str!("main.rs");
        for wajib in ["menunggu aset rilis", "update_assets_ready",
                      "sebab: {}", "penerapan kode sesi v{} ditunda",
                      "egress_cadangan_kbps", "720x1280@20fps"] {
            assert!(src.contains(wajib), "kehilangan {}", wajib);
        }
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76"));
        assert!(BAKSO_MAIN_PY.contains("\"-b:a\", \"96k\""));
        assert!(BAKSO_MAIN_PY.contains("viewers_youtube"));
        // Es Teh Jumbo menu resmi Rp10.000: frasa persis Kas
        // 'bakso mercon esteh jumbo' = Mercon + Es Teh Jumbo
        // (bukan Bakso Jumbo); 'bakso jumbo' tetap Bakso Jumbo.
        assert!(BAKSO_MAIN_PY.contains("def _jumbo_order_tokens"));
        assert!(BAKSO_MAIN_PY.contains(
            "(\"es teh jumbo\", \"Es Teh Jumbo\", 15000, \"estehjumbo\")"));
        assert!(BAKSO_MENU.contains(&("es-teh-jumbo", "Es Teh Jumbo", 15000)));
        // v1.0.161 pre-render + Hujan RAM + anti black screen.
        assert_eq!(rain_ram_limit_bytes(4 * 1024 * 1024 * 1024), 512 * 1024 * 1024);
        assert_eq!(rain_ram_limit_bytes(512 * 1024 * 1024), 0);
        for wajib in ["rain_ram_input", "/dev/shm/hozin-panel-hujan",
                      "keepalive_start", "anti black screen",
                      "BAKSO_PRERENDER"] {
            assert!(src.contains(wajib), "kehilangan {}", wajib);
        }
        assert!(BAKSO_MAIN_PY.contains("ffmpeg_cmd_prerender"));
        assert!(BAKSO_MAIN_PY.contains("\"-c:v\", \"copy\""));
    }
    #[test]
    fn v162_semua_aplikasi_live() {
        // live-yt1 pengguna, hujan, scene katalog, bakso = live;
        // bot biasa bukan live. Prioritas: live aktif terbesar,
        // Hujan mengalah, non-live mengalah.
        assert!(app_is_live("live-yt1", "python live.py"));
        assert!(app_is_live("hujan-asmr", "ffmpeg -f tee x"));
        assert!(app_is_live("akuarium", "python3 live_scenes.py"));
        assert!(app_is_live("warung-bakso", "python3 main.py"));
        assert!(!app_is_live("bot-wa", "python3 bot.py"));
        assert_eq!(app_cpu_nice("live-yt1", "python live.py"), -5);
        assert_eq!(app_cpu_nice("hujan-asmr", "ffmpeg"), 15);
        assert_eq!(app_cpu_nice("bot-wa", "python3 bot.py"), 10);
        let src = include_str!("main.rs");
        for wajib in ["app_restart_generic", "app_media_ram_command",
                      "keepalive_start_scene", "app_apply_cpu_priority"] {
            assert!(src.contains(wajib), "kehilangan {}", wajib);
        }
    }
    #[test]
    fn v163_anti_black_screen_bawaan() {
        // Segmen tertanam ada dan bukan berkas kosong; keepalive
        // tidak lagi mensyaratkan manifest/segmen eksternal.
        assert!(KEEPALIVE_IDLE_TS.len() > 50_000);
        assert_eq!(&KEEPALIVE_IDLE_TS[0..1], &[0x47]); // MPEG-TS sync
        let src = include_str!("main.rs");
        for wajib in ["KEEPALIVE_IDLE_TS", "keepalive_segment_ram",
                      "keepalive_start_core", "keepalive_hujan_start",
                      "keepalive_hujan_stop", "poster tertanam RAM",
                      "/dev/shm/hozin-panel-keepalive"] {
            assert!(src.contains(wajib), "kehilangan {}", wajib);
        }
        assert!(!src.contains(concat!("Tanpa segmen pre-render ", "tidak ada keepalive")));
    }
    #[test]
    fn v176_portrait_full_kunci_total() {
        // Kas: full panjang portrait saja dan kunci total.
        // Output selalu 720x1280, game/scene full, dagu overlay;
        // sakelar/env/config/API/UI mode lama tidak ada lagi.
        let src = include_str!("main.rs");
        let ui = include_str!("ui.html");
        for wajib in ["portrait_full", "portrait full 720x1280 dikunci total"] {
            assert!(src.contains(wajib), "kehilangan {}", wajib);
        }
        for terlarang in [concat!("kanvas", "_persegi"), concat!("BAKSO_KANVAS", "_PERSEGI"),
                          concat!("/api/bakso/", "kanvas")] {
            assert!(!src.contains(terlarang), "mode lama kembali: {}", terlarang);
            assert!(!BAKSO_MAIN_PY.contains(terlarang), "mode lama Bakso: {}", terlarang);
            assert!(!LIVE_SCENES_PY.contains(terlarang), "mode lama scene: {}", terlarang);
            assert!(!ui.contains(terlarang), "mode lama UI: {}", terlarang);
        }
        for wajib in ["SESSION_VERSION = 76", "OUT_W, OUT_H = 720, 1280",
                      "PORTRAIT_FULL = True", "portrait_full_filter",
                      "_chin_overlay_update", "_chin_strips",
                      "portrait-full-720x1280", "_prerender = None",
                      "dagu dikomposit strip RAM"] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "portrait full Bakso kehilangan {}", wajib);
        }
        for wajib in ["PORTRAIT_FULL = True", "update_chin_overlay",
                      "_CHIN_STRIPS", "scale=720:1280",
                      "flags=fast_bilinear", "dagu dikomposit strip RAM"] {
            assert!(LIVE_SCENES_PY.contains(wajib),
                "portrait full scene kehilangan {}", wajib);
        }
        for terlarang in ["960x960", "576x1024", "pad=720:1280"] {
            assert!(!BAKSO_MAIN_PY.contains(terlarang), "dimensi lama Bakso {}", terlarang);
            assert!(!LIVE_SCENES_PY.contains(terlarang), "dimensi lama scene {}", terlarang);
        }
        assert!(ui.contains("Portrait full 720x1280 (terkunci)"));
        assert!(!ui.contains("kanvaspersegi"));
    }
    #[test]
    fn v170_transisi_panel_fade_slide() {
        // Halaman menu/info dagu berubah dianimasikan
        // fade-slide 0,8 dtk dari RAM cache oleh writer thread;
        // steady tetap 1fps, input panel wallclock supaya frame
        // transisi tampil saat tiba, bukan slot 1fps berikutnya.
        for wajib in ["SESSION_VERSION = 76",
                      "_chin_strips",
                      "_CHIN_STATE",
                      "dagu dikomposit strip RAM",
                      "use_wallclock_as_timestamps"] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "transisi panel v1.0.170 kehilangan {}", wajib);
        }
        // Angka terlayani/antre saja tidak memicu animasi:
        // pemicu hanya halaman/menu/harga/fans/level.
        assert!(BAKSO_MAIN_PY.contains("animate = False"));
        assert!(!BAKSO_MAIN_PY.contains("_CHIN_BYTES[0] = img.tobytes()"));
    }
    #[test]
    fn v172_game_full_lebar_portrait_full() {
        // Game native
        // 720x1280 full lebar tanpa scale/crop/stretch, dagu
        // atas-bawah tetap, RAM cache + transisi v170 tetap.
        for wajib in ["SESSION_VERSION = 76", "game full lebar",
                      "scale/pad/crop/stretch", "_chin_strips",
                      "flags=fast_bilinear"] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "game full lebar v1.0.172 kehilangan {}", wajib);
        }
        assert!(!BAKSO_MAIN_PY.contains("strip_putar"));
        assert!(!BAKSO_MAIN_PY.contains("456+264"));
    }
    #[test]
    fn qr_saweria_username_dari_respons() {
        // v1.0.129: username kreator dari respons Saweria; kata
        // cadangan dan nama donatur tidak boleh salah diambil.
        assert_eq!(saweria_username_from_text("{\"data\":{\"username\":\"hozinwate\"}}"), "hozinwate");
        assert_eq!(saweria_username_from_text("{\"creator_username\":\"laswate\"}"), "laswate");
        assert_eq!(saweria_username_from_text("{\"url\":\"https:\\/\\/saweria.co\\/hozinwate\"}"), "hozinwate");
        assert_eq!(saweria_username_from_text("https://saweria.co/widgets/alert"), "");
        assert_eq!(saweria_username_from_text("{\"username\":\"widgets\"}"), "");
        assert_eq!(saweria_username_from_text("{\"data\":[{\"donator_name\":\"Budi\"}]}"), "");
        // v1.0.148: kosong bermigrasi ke URL publik Kas, custom
        // pemilik tidak ditimpa, dan kartu hanya satu permanen
        // kanan atas (tidak ada kartu besar berkala yang menutup
        // menu/stok/chat/tombol YouTube).
        assert_eq!(bakso_saweria_qr_or_default(""), "hozinking");
        assert_eq!(bakso_saweria_qr_or_default("https://saweria.co/hozinking"), "hozinking");
        assert_eq!(bakso_saweria_qr_or_default("nama-custom"), "nama-custom");
        for wajib in [
            "SESSION_VERSION = 76",
            "SAWERIA_QR_DEFAULT_URL = \"https://saweria.co/hozinking\"",
            "_QR_X, _QR_Y = 512, 396",
            "DONASI SAWERIA",
            "saweria.co/hozinking",
        ] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "QR Saweria v1.0.148 kehilangan {}", wajib);
        }
        for terlarang in ["_QR_BESAR", "besar 15 detik", "kecil permanen kanan"] {
            assert!(!BAKSO_MAIN_PY.contains(terlarang),
                "kartu QR lama masih ada: {}", terlarang);
        }
    }
    #[test]
    fn v167_alert_login_telegram() {
        assert!(ip_publik("8.8.8.8"));
        assert!(!ip_publik("192.168.1.2"));
        assert_eq!(mask_email("tanya.contoh@gmail.com"), "ta*****@gmail.com");
        assert_eq!(mask_email(""), "tidak diatur");
        assert_eq!(waktu_wib(0), "1970-01-01 07:00:00 WIB");
        let m = security_alert_pesan("login",
            "[LOGIN FAILED] / [FORGOT REQUEST] Password login/reset salah",
            "tanya.contoh@gmail.com", "103.143.139.228",
            "Jambi, Jambi, Indonesia (ISP)", Some((2, 4)),
            "Mozilla/5.0 Chrome/15",
            "Sandi yang dimasukkan: sandi-penyerang", 0);
        for wajib in ["[SECURITY ALERT]", "Email: ta*****@gmail.com",
                      "IP: 103.143.139.228", "Attempt: 2/4",
                      "Time: ", "UA: Mozilla/5.0 Chrome/15",
                      "sandi-penyerang"] {
            assert!(m.contains(wajib), "alert kehilangan {}: {}", wajib, m);
        }
        assert!(!m.contains("tanya.contoh@gmail.com"));
        let banned = security_alert_pesan("password/OTP",
            "[FORGOT REQUEST] Kode OTP/token reset salah",
            "al.contoh@gmail.com", "103.143.139.228", "Jambi",
            Some((4, 4)), "Mozilla",
            "IP banned 5 menit. Token deleted.", 0);
        assert!(banned.contains("Attempt: 4/4")
            && banned.contains("IP banned")
            && banned.contains("Token deleted"));
        // Semua kategori sensitif terklasifikasi; chat GPU bukan config.
        let mk = |path: &str| Req { method: "POST".into(), path: path.into(),
            qs: String::new(), headers: HashMap::new(), body: Vec::new(),
            ip: "127.0.0.1".into() };
        let kosong = HashMap::new();
        for (path, kategori) in [
            ("/api/otp-settings", "password/OTP/config"),
            ("/api/agent-token", "token"),
            ("/api/bakso/stream-keys", "stream key/config"),
            ("/api/telegram/backup", "backup"),
            ("/api/telegram/restore-run", "restore/password"),
            ("/api/update/apply", "update"),
            ("/api/plugins/uninstall", "hapus/plugin"),
            ("/api/gpu", "GPU/password/token/config"),
            ("/api/delete", "hapus/config"),
            ("/api/telegram", "token/config"),
        ] {
            let (k, _, _) = sensitive_event(&mk(path), &kosong, &kosong)
                .unwrap_or_else(|| panic!("{} tidak terklasifikasi", path));
            assert_eq!(k, kategori, "{}", path);
        }
        assert!(sensitive_event(&mk("/api/gpu/chat"), &kosong, &kosong).is_none());
        // Anti-banjir tak terautentikasi: pertama boleh, kedua tertahan.
        assert!(security_alert_boleh("uji|event|203.0.113.99", false).is_some());
        assert!(security_alert_boleh("uji|event|203.0.113.99", false).is_none());
        assert!(security_alert_boleh("uji|event|203.0.113.99", true).is_some());
    }

    #[test]
    fn v174_verifikasi_update_lokal() {
        // Regresi log Kas 28 Des: auto-update v169/v170/v171 rollback
        // karena /api/version anti-dorking hanya {"ok":true} untuk
        // curl localhost script verifikasi. Loopback langsung harus
        // dikenali lokal; publik/proxy tidak boleh.
        let mk = |ip: &str, hdrs: &[(&str, &str)]| Req {
            method: "GET".into(), path: "/api/version".into(), qs: String::new(),
            headers: hdrs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            body: Vec::new(), ip: ip.into(),
        };
        assert!(req_lokal_langsung(&mk("127.0.0.1", &[])));
        assert!(req_lokal_langsung(&mk("::1", &[])));
        // Lewat proxy walau peer loopback: header forwarded = publik.
        assert!(!req_lokal_langsung(&mk("127.0.0.1", &[("x-forwarded-host", "laswate.go.altare.global")])));
        assert!(!req_lokal_langsung(&mk("127.0.0.1", &[("x-forwarded-for", "1.2.3.4")])));
        assert!(!req_lokal_langsung(&mk("127.0.0.1", &[("cf-connecting-ip", "1.2.3.4")])));
        assert!(!req_lokal_langsung(&mk("127.0.0.1", &[("x-real-ip", "1.2.3.4")])));
        assert!(!req_lokal_langsung(&mk("127.0.0.1", &[("forwarded", "for=1.2.3.4")])));
        // Peer bukan loopback tidak pernah lokal.
        assert!(!req_lokal_langsung(&mk("203.0.113.7", &[])));
        assert!(!req_lokal_langsung(&mk("192.168.1.2", &[])));
        assert!(!req_lokal_langsung(&mk("", &[])));
    }

    #[test]
    fn v177_delay_buffer_sandbox() {
        // Kas tetap sandbox, optimalkan sebisa mungkin.
        // Akar terukur: unik 7-9/dtk + write 300-1000ms =
        // pipe terblokir filter overlay dagu ffmpeg; adaptif
        // salah diagnosis write sebagai egress -> restart
        // bitrate + preset beruntun = celah ingest/buffering.
        for wajib in ["SESSION_VERSION = 76", "_chin_strips",
                      "flags=fast_bilinear",
                      "buruk = slave_fails_60 >= 3",
                      "cpu_bad_streak >= 5",
                      "KEEPALIVE = 0.25", "262144",
                      "\"bg\": \"bang\"", "\"jum\": \"jumbo\""] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "v177 Bakso kehilangan {}", wajib);
        }
        for terlarang in ["ChinOverlayWriter", "overlay=0:0:repeatlast=1",
                          "format=yuva420p,fade"] {
            assert!(!BAKSO_MAIN_PY.contains(terlarang),
                "jalur overlay lama kembali: {}", terlarang);
            assert!(!LIVE_SCENES_PY.contains(terlarang),
                "jalur overlay scene lama kembali: {}", terlarang);
        }
        assert!(LIVE_SCENES_PY.contains("_CHIN_STRIPS"));
        // Hujan yield lebih lama, tidak osilasi start/pause.
        let src = include_str!("main.rs");
        assert!(src.contains("sehat >=180 detik dan pause >=300 detik"));
        assert!(src.contains("nice -n 15 ffmpeg"));
        assert!(src.contains("nice -n 15 php"));
    }
    #[test]
    fn v175_sembunyi_status_upgrade_live() {
        // Kas 28 Des: kotak RUKO SENDIRI "Siap upgrade, tunggu 5
        // penonton aktif (1/5)" tidak usah dikasih tahu penonton.
        // Tampilan live memakai _upgrade_status_live netral;
        // logika/log internal tetap _upgrade_status utuh.
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76"));
        assert!(BAKSO_MAIN_PY.contains("def _upgrade_status_live(self, t):"));
        assert!(BAKSO_MAIN_PY.contains("Berikutnya: {nxt['name']}"));
        // HUD + banner memakai versi live, bukan status mentah.
        assert!(BAKSO_MAIN_PY.contains("status = self._upgrade_status_live(t)"));
        assert!(!BAKSO_MAIN_PY.contains("banner(f\"Warung Lv{self.level} {property_name(getattr(self, 'property_stage', 0))} \u{2022} {self._upgrade_status(t)}\")"));
        // Syarat penonton tetap ada di logika internal.
        assert!(BAKSO_MAIN_PY.contains("tunggu {UPGRADE_MIN_VIEWERS} penonton"));
        assert!(BAKSO_MAIN_PY.contains("if self._upgrade_viewers < UPGRADE_MIN_VIEWERS:"));
    }

    #[test]
    fn v178_banner_di_atas_dagu() {
        // Kas 28 Des screenshot: banner "Bereskan piring
        // kotor di meja" terpotong tertimpa dagu bawah.
        // Kotak banner lama y1146-1214, strip dagu bawah
        // ditempel terakhir mulai y1184. Banner sekarang
        // y1102-1170 (margin 14px di atas dagu), teks
        // y1116, sprite ditempel y1094+dy.
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76"));
        for wajib in ["rounded_rectangle([48, 1102, 640, 1170]",
                      "ellipse([64, 1117, 102, 1155]",
                      "int((1094 + dy) * S)",
                      "int((1116 + dy) * S)"] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "v178 banner kehilangan {}", wajib);
        }
        for terlarang in ["rounded_rectangle([48, 1146, 640, 1214]",
                          "int((1138 + dy) * S)",
                          "int((1160 + dy) * S)"] {
            assert!(!BAKSO_MAIN_PY.contains(terlarang),
                "koordinat banner lama kembali: {}", terlarang);
        }
        // Dagu bawah tetap mulai y1184, tidak digeser.
        assert!(BAKSO_MAIN_PY.contains("img.paste(strips[1], (0, 1184), strips[1])"));
    }

    #[test]
    fn v179_cta_target_judul() {
        // Saran Claude live interaktif, ditata rapi ke elemen
        // existing (Kas: jangan ramai/berantakan, jangan kotak
        // bertumpuk): pil CTA menggantikan pil petunjuk lama
        // di zona banner y1114-1170, target bareng di papan
        // ruko existing, saran judul satu baris di panel.
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76"));
        for wajib in ["Ketik 1 = Bakso Biasa",
                      "rounded_rectangle([80, 1114, 640, 1170]",
                      "Target bareng:",
                      "Target tercapai",
                      "steam_until = max(self.steam_until, t + 3)"] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "v179 kehilangan {}", wajib);
        }
        // Pil petunjuk lama di bawah dagu tidak kembali.
        assert!(!BAKSO_MAIN_PY.contains("rounded_rectangle([90, 1188, 630, 1244]"));
        // Syarat penonton tidak tampil di status live: gerbang
        // penonton diganti target bareng/tercapai.
        assert!(BAKSO_MAIN_PY.contains("tanpa menyebut syarat"));
        let ui = include_str!("ui.html");
        assert!(ui.contains("bk-judul-saran"));
        assert!(ui.contains("Ketik 1 di Chat, Baksomu Langsung Dimasakin!"));
    }

    #[test]
    fn v180_target_penonton_cadangan() {
        // Screenshot Kas 29 Des: label pembantu "Bawa piring
        // kotor" menimpa papan Ruko Sendiri; live sempat 5
        // penonton tetapi upgrade tidak jalan. Label digeser
        // ke y904 bila menabrak papan/LED; cadangan penonton
        // chat unik aktif hanya bila count platform basi,
        // syarat >=5 stabil 120 detik tetap, log sebab ada.
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76"));
        for wajib in ["ly = 904",
                      "(390, 768, 628, 852)",
                      "_chat_unique_active",
                      "_catat_komentar_aktif",
                      "_comment_active",
                      "_hook_viewers_detail",
                      "cadangan-chat",
                      "UPGRADE_DIP_GRACE_S = 20",
                      "_upgrade_stable_accum",
                      "chat_unik_aktif=",
                      "uji_ramai="] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "v180 kehilangan {}", wajib);
        }
        // Syarat tidak dilonggarkan diam-diam.
        assert!(BAKSO_MAIN_PY.contains("UPGRADE_MIN_VIEWERS = 5"));
        assert!(BAKSO_MAIN_PY.contains("UPGRADE_STABLE_S = 120"));
    }
    #[test]
    fn v182_tts_nama_tidak_berhenti() {
        // Kas: TTS lain masih bisa, hanya penyebutan nama
        // channel berhenti. Jalur nama diprioritaskan, cache
        // dicek walau cooldown, retry+fallback lokal khusus
        // nama/donasi, sapaan gagal antre tidak hangus.
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76"));
        for wajib in ["_TTS_PRIO", "PriorityQueue(maxsize=16)",
                      "kind=\"nama\"", "kind=\"donasi\"",
                      "_tts_disk_get", "_tts_disk_put",
                      "cooldown {jeda} detik",
                      "jeda = (20, 60, 180)",
                      "espeak-lokal", "retry {attempt + 1}/2",
                      "def ungreet", "sapaan tidak hangus"] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "v182 kehilangan {}", wajib);
        }
        assert!(!BAKSO_MAIN_PY.contains("jeda = (300, 900, 1800)"));
    }
    #[test]
    fn v181_event_bakso() {
        // Kas gas saran Claude + skill live interaktif: ronde
        // kilat 3 menit, VIP acak, menu misteri target bersama,
        // peringkat sesi, hujan pesanan saat sepi. Satu event
        // aktif, elemen existing, anti-spam hitung event.
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76"));
        for wajib in ["_ev_tick", "_ev_start", "_ev_end", "_ev_order",
                      "_ev_pill_text", "_sesi_add", "_sesi_top",
                      "RONDE KILAT 3 MENIT", "t + 180",
                      "PELANGGAN VIP DATANG", "MENU MISTERI TERBUKA",
                      "HUJAN PESANAN", "Peringkat Sesi",
                      "self._ev_next_at = t + 120",
                      "Pop Ice Strawberry Leci", "pop ice rasa",
                      "bantu angkat piring"] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "v181 kehilangan {}", wajib);
        }
    }

    #[test]
    fn v183_papan_di_belakang_karakter() {
        // Screenshot Kas 29 Des: papan Ruko Neon menutupi
        // karakter. Papan harus di belakang orang lewat:
        // gambar-ulang papan paling akhir v180 dihapus,
        // stock_property_hud hanya sekali sebelum pelanggan;
        // label digeser y904 bila menabrak papan/LED.
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76"));
        assert_eq!(BAKSO_MAIN_PY.matches("self.stock_property_hud(img, d, t)").count(), 1,
            "papan tidak boleh digambar ulang sesudah karakter");
        for wajib in ["v1.0.183 papan stok/ruko TIDAK digambar ulang",
                      "orang yang lewat di depannya yang menutupi papan",
                      "label pelanggan tidak menimpa papan",
                      "ly = 904"] {
            assert!(BAKSO_MAIN_PY.contains(wajib),
                "v183 kehilangan {}", wajib);
        }
        // Urutan: papan sebelum loop pelanggan.
        let papan = BAKSO_MAIN_PY.find("self.stock_property_hud(img, d, t)").unwrap();
        let pelanggan = BAKSO_MAIN_PY.find("for c in sorted(self.customers").unwrap();
        assert!(papan < pelanggan, "papan harus digambar sebelum pelanggan");
    }

    #[test]
    fn v184_gpu_sewaan_telegram_ai() {
        assert!(gpu_valid_host("gpu-node-01.example.com"));
        assert!(gpu_valid_host("203.0.113.7"));
        assert!(!gpu_valid_host("a; rm -rf /"));
        assert!(!gpu_valid_host("-oProxyCommand=evil"));
        assert!(!gpu_valid_host(""));
        assert!(gpu_valid_user("root"));
        assert!(!gpu_valid_user("root;id"));
        assert!(gpu_valid_model("qwen2.5-coder:7b"));
        assert!(gpu_valid_model("deepseek-coder-v2:16b"));
        assert!(!gpu_valid_model("x; curl evil"));
        assert!(!gpu_valid_model("../etc"));
        assert_eq!(gpu_b64(b"halo"), "aGFsbw==");
        assert_eq!(gpu_b64(b""), "");
        assert!(gpu_tg_owner_ok("12345", 12345, 12345, "private"));
        assert!(!gpu_tg_owner_ok("12345", 99999, 99999, "private"));
        assert!(!gpu_tg_owner_ok("12345", -100123, 12345, "supergroup"));
        assert!(!gpu_tg_owner_ok("", 12345, 12345, "private"));
        assert!(!gpu_tg_owner_ok("12345", 12345, 777, "private"));
        assert_eq!(gpu_tg_command("/gpu").0, "status");
        assert_eq!(gpu_tg_command("/model").0, "model");
        assert_eq!(gpu_tg_command("/ai buatkan fungsi"), ("chat", "buatkan fungsi".to_string()));
        assert_eq!(gpu_tg_command("halo model"), ("chat", "halo model".to_string()));
        let body = "{\"message\":{\"role\":\"assistant\",\"content\":\"halo\\n\\u00e9\"},\"done\":true}";
        assert_eq!(gpu_json_str(body, "content").unwrap(), "halo\n\u{e9}");
        let mut g = Gpu::default();
        g.host = "203.0.113.7".into(); g.port = 22022; g.password = "rahasia-uji".into();
        g.telegram_ai = true;
        let txt = gpu_conf_text(&g, &|field, plain| {
            assert!(["gpu_ssh_password", "gpu_ssh_private_key", "gpu_endpoint_key"].contains(&field));
            Ok(format!("enc:{}", plain.chars().rev().collect::<String>()))
        }).unwrap();
        assert!(txt.contains("host=203.0.113.7"));
        assert!(txt.contains("telegram_ai=1"));
        assert!(!txt.contains("password=rahasia-uji"));
        for wajib in ["GPU Sewaan", "gpuSave", "gpuTest", "gpuInstall", "gpuChat",
                      "gpulog", "telegram_ai", "qwen2.5-coder:7b"] {
            assert!(UI.contains(wajib), "UI v184 kehilangan {}", wajib);
        }
        // v1.0.185: kategori model nyata + label VRAM.
        for wajib in ["Coding (ngoding)", "Abliterated (tanpa penolakan)",
                      "Uncensored (tanpa sensor)", "Reasoning (berpikir)",
                      "Chat umum", "Vision (baca gambar)",
                      "huihui_ai/qwen2.5-coder-abliterate:14b",
                      "huihui_ai/qwen2.5-coder-abliterate:7b",
                      "huihui_ai/qwen3-abliterated:8b",
                      "huihui_ai/deepseek-r1-abliterated:14b",
                      "dolphin3:8b", "llama2-uncensored:7b",
                      "deepseek-r1:14b", "qwen3:14b", "qwen2.5vl:7b",
                      "llama3.2-vision:11b", "qwen3-coder:30b",
                      "devstral:24b", "muat 12 GB", "perlu 24 GB",
                      "hf.co/", "gpuModelInfo", "Kegunaan:", "Kelebihan:", "Kekurangan:", "gpumodelinfo"] {
            assert!(UI.contains(wajib), "UI v185 kehilangan {}", wajib);
        }
        assert!(gpu_valid_model("huihui_ai/qwen2.5-coder-abliterate:14b"));
        assert!(gpu_valid_model("hf.co/bartowski/Qwen2.5-Coder-14B-Instruct-abliterated-GGUF:Q4_K_M"));
        assert_eq!(Gpu::default().model, "qwen2.5-coder:14b");
    }

    #[test]
    fn v187_username_bot_telegram() {
        let body = "{\"ok\":true,\"result\":{\"id\":123,\"is_bot\":true,\"first_name\":\"Hozin Panel Bot\",\"username\":\"hozin_panel_bot\"}}";
        assert_eq!(tg_parse_get_me(body),
            Some(("hozin_panel_bot".to_string(), "Hozin Panel Bot".to_string())));
        assert!(tg_parse_get_me("{\"ok\":false,\"description\":\"Unauthorized\"}").is_none());
        assert!(tg_parse_get_me("{\"ok\":true,\"result\":{\"first_name\":\"Tanpa Username\"}}").is_none());
        assert!(tg_valid_username("hozin_panel_bot"));
        assert!(!tg_valid_username("a b"));
        assert!(!tg_valid_username("x\";evil"));
        assert!(!tg_valid_username("ab"));
        assert_eq!(gpu_tg_command("/newchat").0, "newchat");
        assert_eq!(gpu_tg_command("/start").0, "newchat");
        assert_eq!(gpu_tg_command("/start@bitvideo_00bot").0, "newchat");
        assert_eq!(gpu_tg_command("/ai halo"), ("chat", "halo".to_string()));
        assert_eq!(gpu_tg_command("/ai@bitvideo_00bot halo"),
            ("chat", "halo".to_string()));
        assert_eq!(gpu_tg_command("halo tanpa slash"),
            ("chat", "halo tanpa slash".to_string()));
        let sesi = gpu_tg_prompt_sesi(
            &[("halo".into(), "hai Kas".into())], "lanjut");
        assert!(sesi.contains("Kas: halo") && sesi.contains("Pertanyaan baru Kas: lanjut"));
        assert_eq!(gpu_tg_prompt_sesi(&[], "halo"), "halo");
        for wajib in ["bot_username", "bot_name", "bot_link", "t.me/",
                      "botTelegramInfo", "Chat ke bot ini", "/newchat"] {
            assert!(UI.contains(wajib), "UI v187 kehilangan {}", wajib);
        }
        let src = include_str!("main.rs");
        for wajib in ["tg_bot_identity", "getMe", "tg_parse_get_me",
                      "bot_username", "https://t.me/", "tg_history",
                      "Telegram AI tidak menjawab", "pesan diabaikan: bukan owner",
                      "balasan gagal terkirim"] {
            assert!(src.contains(wajib), "main.rs v187 kehilangan {}", wajib);
        }
    }

    #[test]
    fn v186_gpu_kunci_pem() {
        // PEM OPENSSH valid (badan base64 dummy cukup panjang).
        let badan = gpu_b64(&vec![7u8; 200]);
        let pem = format!("-----BEGIN OPENSSH PRIVATE KEY-----\n{}\n-----END OPENSSH PRIVATE KEY-----\n", badan);
        let norm = gpu_normalize_pem(&pem.replace('\n', "\r\n")).unwrap();
        assert!(norm.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----"));
        assert!(norm.ends_with("-----END OPENSSH PRIVATE KEY-----\n"));
        // PKCS8 tanpa jenis.
        let pem8 = format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----", badan);
        assert!(gpu_normalize_pem(&pem8).is_ok());
        // Tolak: bukan PEM, terpotong, berpassphrase, kosong.
        assert!(gpu_normalize_pem("halo dunia").is_err());
        assert!(gpu_normalize_pem("-----BEGIN OPENSSH PRIVATE KEY-----\nabc").is_err());
        assert!(gpu_normalize_pem(&format!(
            "-----BEGIN ENCRYPTED PRIVATE KEY-----\n{}\n-----END ENCRYPTED PRIVATE KEY-----", badan)).is_err());
        assert!(gpu_normalize_pem("").is_err());
        // Conf: auth=key, private_key terenkripsi satu baris,
        // badan PEM tidak bocor plaintext.
        let mut g = Gpu::default();
        g.host = "203.0.113.7".into(); g.port = 42504; g.auth = "key".into();
        g.private_key = norm.clone();
        let txt = gpu_conf_text(&g, &|field, plain| {
            assert!(["gpu_ssh_password", "gpu_ssh_private_key", "gpu_endpoint_key"].contains(&field));
            Ok(format!("enc:{}", plain.chars().rev().collect::<String>()))
        }).unwrap();
        assert!(txt.contains("auth=key"));
        assert!(txt.contains("private_key=enc:"));
        assert!(!txt.contains(&badan), "badan PEM bocor plaintext ke gpu.conf");
        assert!(!txt.contains("BEGIN OPENSSH"), "PEM bocor plaintext ke gpu.conf");
        // base64 bolak-balik untuk jalur restore backup.
        assert_eq!(gpu_unb64(&gpu_b64(norm.as_bytes())).unwrap(), norm.as_bytes());
        // UI: pilihan login, upload, tempel, hapus kunci.
        for wajib in ["gpuauth", "Kunci .pem (AyooTech)", "gpufile", "gpukey",
                      "gpuKeyFile", "gpuAuthInfo", "clear_private_key",
                      "has_private_key", "Hapus kunci .pem tersimpan"] {
            assert!(UI.contains(wajib), "UI v186 kehilangan {}", wajib);
        }
        // Endpoint AI OpenAI-compatible.
        assert_eq!(gpu_normalize_endpoint_url("https://mcp.ayootech.com/v1/").unwrap(),
                   "https://mcp.ayootech.com/v1");
        assert_eq!(gpu_normalize_endpoint_url(
            "https://mcp.ayootech.com/v1/chat/completions").unwrap(),
            "https://mcp.ayootech.com/v1");
        assert!(gpu_normalize_endpoint_url("http://mcp.ayootech.com/v1").is_err());
        assert!(gpu_normalize_endpoint_url("https://user:pass@contoh.com/v1").is_err());
        assert!(gpu_normalize_endpoint_url("https://contoh.com/v1?x=1").is_err());
        assert_eq!(gpu_endpoint_chat_url("https://mcp.ayootech.com/v1"),
                   "https://mcp.ayootech.com/v1/chat/completions");
        assert!(gpu_valid_model("gpu:GPU-261229-XXXX"));
        let mut ge = Gpu::default();
        ge.mode = "endpoint".into();
        ge.endpoint_url = "https://mcp.ayootech.com/v1".into();
        ge.endpoint_key = "kunci-api-rahasia-uji".into();
        ge.endpoint_model = "gpu:GPU-UJI".into();
        let txte = gpu_conf_text(&ge, &|field, plain| {
            assert!(["gpu_ssh_password", "gpu_ssh_private_key", "gpu_endpoint_key"]
                .contains(&field));
            Ok(format!("enc:{}", plain.chars().rev().collect::<String>()))
        }).unwrap();
        assert!(txte.contains("mode=endpoint"));
        assert!(txte.contains("endpoint_key=enc:"));
        assert!(!txte.contains("kunci-api-rahasia-uji"),
                "API key endpoint bocor plaintext ke gpu.conf");
        for wajib in ["gpumode", "Endpoint AI (OpenAI", "gpuendpointurl",
                      "gpuendpointkey", "gpuendpointmodel", "gpuModeInfo",
                      "has_endpoint_key", "clear_endpoint_key"] {
            assert!(UI.contains(wajib), "UI endpoint v186 kehilangan {}", wajib);
        }
        // SSH kunci: -i temp 600 + IdentitiesOnly + dihapus.
        let src = include_str!("main.rs");
        for wajib in ["IdentitiesOnly=yes", "BatchMode=yes", ".gpu-ssh-key-",
                      "gpu_ssh_private_key", "gpu_normalize_pem",
                      "gpu_endpoint_key", "gpu_endpoint_chat", ".gpu-endpoint-curl-"] {
            assert!(src.contains(wajib), "main.rs v186 kehilangan {}", wajib);
        }
    }
    #[test]
    fn v189_navigasi_log_chat_telegram() {
        let ui = include_str!("ui.html");
        // Navigasi: guard generasi + setMain owner semua tab.
        for wajib in ["tabSeq", "function tabGuard", "function setMain",
                      "dataset.tab", "setMain(html,'katalog')",
                      "setMain(`<div class=\"card\"><b>GPU Sewaan",
                      ",'gpu');", ",'plugin');", ",'sistem');",
                      "Gagal memuat:"] {
            assert!(ui.contains(wajib), "UI v189 kehilangan {}", wajib);
        }
        assert!(!ui.contains("$('main').innerHTML"),
            "masih ada penulisan #main tanpa owner");
        for tab in ["beranda","katalog","streamkey","file","terminal",
                    "pasang","situs","aplikasi","backup","gpu","plugin",
                    "agen","sistem","log"] {
            assert!(ui.contains(&format!("tabGuard('{}')", tab)),
                "tab {} tanpa guard", tab);
        }
        // Log rapi + salin semua section.
        for wajib in ["overflow-x:clip", "overflow-wrap:anywhere",
                      "overscroll-behavior:contain", "function cleanLogText",
                      "copyBtnFor('gpulog')", "copyBtnFor('pl-log')",
                      "copyBtnFor('gpuanswer')", "Log tersalin rapi"] {
            assert!(ui.contains(wajib), "log v189 kehilangan {}", wajib);
        }
        // Chat async job + polling, bukan menunggu POST.
        for wajib in ["gpuChatTunggu", "gpuTerapkanStatus",
                      "chat_state", "chat_elapsed_secs",
                      "Model di GPU sedang menjawab"] {
            assert!(ui.contains(wajib), "chat async v189 kehilangan {}", wajib);
        }
        let src = include_str!("main.rs");
        for wajib in ["gpu_chat_start", "gpu_chat_wait", "chat_job",
                      "tg_send_text_to", "sendMessage gagal sesudah retry",
                      "Telegram balasan terkirim ke owner chat",
                      "strip_ansi", "keep_alive", "num_predict"] {
            assert!(src.contains(wajib), "main.rs v189 kehilangan {}", wajib);
        }
        assert_eq!(strip_ansi("\u{1b}[?2026hpulling\r100%\u{1b}[K"),
                   "pulling\n100%");
        assert_eq!(gpu_tg_command("/newchat").0, "newchat");
        assert!(gpu_tg_owner_ok("-100999", TG_OWNER_ID, TG_OWNER_ID, "private"));
    }

    #[test]
    fn v190_telegram_ack_diedit_jawaban() {
        let src = include_str!("main.rs");
        for wajib in ["gpu_tg_send_ack", "gpu_tg_finish_ack",
                      "tg_edit_text_to", "editMessageText",
                      "tg_delete_message", "deleteMessage",
                      "Telegram ack diedit jadi jawaban",
                      "ack dihapus lalu jawaban dikirim baru",
                      "sendChatAction", "action=typing",
                      "gpu_tg_wait_typing", "timeout=25",
                      "allowed_updates", "2h"] {
            assert!(src.contains(wajib), "main.rs v190 kehilangan {}", wajib);
        }
        // Ack tidak lagi dikirim sebagai balasan lepas yang
        // tertinggal: jalur chat wajib lewat send_ack/finish_ack.
        assert!(!src.contains(
            "gpu_tg_reply(&st, chat_id,\n                                \"Model GPU sedang menjawab"),
            "ack masih dikirim lepas tanpa message_id");
    }


    #[test]
    fn v191_telegram_ganti_model() {
        // Parser: /models dan /model <arg> (termasuk @namabot).
        assert_eq!(gpu_tg_command("/models"), ("models", String::new()));
        assert_eq!(gpu_tg_command("/models abliterated"),
            ("models", "abliterated".to_string()));
        assert_eq!(gpu_tg_command("/model"), ("model", String::new()));
        assert_eq!(gpu_tg_command("/model 7"), ("model", "7".to_string()));
        assert_eq!(gpu_tg_command("/model@bitvideo_00bot dolphin3:8b"),
            ("model", "dolphin3:8b".to_string()));
        // Katalog 26 model unik, 6 kategori, semua nama valid.
        let flat = gpu_model_flat();
        assert_eq!(flat.len(), 26);
        assert_eq!(GPU_MODEL_CATALOG.len(), 6);
        let mut nama: Vec<&str> = flat.iter().map(|x| x.1).collect();
        nama.sort(); nama.dedup();
        assert_eq!(nama.len(), 26);
        for (_, model, _) in &flat { assert!(gpu_valid_model(model)); }
        // Resolve nomor/nama/potongan unik/khusus + tolak buruk.
        assert_eq!(gpu_model_resolve("1").unwrap(), "qwen2.5-coder:14b");
        assert_eq!(gpu_model_resolve("7").unwrap(),
            "huihui_ai/qwen2.5-coder-abliterate:14b");
        assert_eq!(gpu_model_resolve("26").unwrap(), "llava:7b");
        assert!(gpu_model_resolve("0").is_err());
        assert!(gpu_model_resolve("27").is_err());
        assert_eq!(gpu_model_resolve("Dolphin3:8B").unwrap(), "dolphin3:8b");
        assert_eq!(gpu_model_resolve("dolphin3").unwrap(), "dolphin3:8b");
        assert!(gpu_model_resolve("qwen").is_err(), "potongan ambigu harus ditolak");
        assert_eq!(gpu_model_resolve(
            "hf.co/pemilik/repo-GGUF:Q4_K_M").unwrap(),
            "hf.co/pemilik/repo-GGUF:Q4_K_M");
        assert!(gpu_model_resolve("x; rm -rf /").is_err());
        assert!(gpu_model_resolve("").is_err());
        // Daftar: kategori + nomor + tanda aktif + filter.
        let daftar = gpu_models_text("huihui_ai/qwen2.5-coder-abliterate:14b", "");
        for wajib in ["Coding (ngoding)", "Abliterated (tanpa penolakan)",
                      "Uncensored (tanpa sensor)", "Reasoning (berpikir)",
                      "Chat umum", "Vision (baca gambar)",
                      "1. qwen2.5-coder:14b", "26. llava:7b",
                      "✓ AKTIF", "/model <nomor>"] {
            assert!(daftar.contains(wajib), "daftar /models kehilangan {}", wajib);
        }
        let abli = gpu_models_text("qwen2.5-coder:14b", "abliterated");
        assert!(abli.contains("7. huihui_ai/qwen2.5-coder-abliterate:14b"));
        assert!(!abli.contains("13. dolphin3:8b"));
        assert!(gpu_models_text("x", "kategori-ngawur")
            .contains("tidak ada"));
        // Jalur ganti: install async + ack edit + owner-only tetap.
        let src = include_str!("main.rs");
        for wajib in ["gpu_tg_switch_model", "gpu_models_text",
                      "gpu_model_resolve", "GPU_MODEL_CATALOG",
                      "gpu_install_async(st)", "gpu_tg_send_ack_text",
                      "Model aktif sekarang", "dikembalikan ke",
                      "/models daftar model"] {
            assert!(src.contains(wajib), "main.rs v191 kehilangan {}", wajib);
        }
        assert!(gpu_tg_owner_ok("-100999", TG_OWNER_ID, TG_OWNER_ID, "private"));
        assert!(!gpu_tg_owner_ok("-100999", 99999, 99999, "private"));
        let ui = include_str!("ui.html");
        assert!(ui.contains("/models"), "UI kehilangan petunjuk /models");
    }

    #[test]
    fn v188_plugin_sistem() {
        let s = include_str!("main.rs");
        for k in ["/api/plugins/upload", "/api/plugins/toggle", "/api/plugins/uninstall",
                  "/api/plugins/rollback", "/api/plugins/run", "/api/plugins/ui",
                  "plugin_install_zip", "plugin_example_install", "timeout 15 python3"] {
            assert!(s.contains(k), "plugin hilang: {}", k);
        }
        let ui = include_str!("ui.html");
        assert!(ui.contains("['plugin','Plugin']") && ui.contains("async function plugin()"));
        assert!(gpu_tg_owner_ok("", 2043313429, 2043313429, "private"));
        assert!(!gpu_tg_owner_ok("", 99999, 99999, "private"));
        assert_eq!(TG_OWNER_USERNAME, "libownengine_so");
    }

    #[test]
    fn v194_hujan_sapa_tts_popup_ducking() {
        assert!(BAKSO_MAIN_PY.contains("SESSION_VERSION = 76"));
        assert_eq!(RAIN_AUDIO_CHAIN_VERSION, 3);
        // Ducking: sidechain TTS menurunkan hujan, TTS di atas.
        let d = rain_ducking_filter(3);
        assert!(d.contains("[3:a]") && d.contains("sidechaincompress")
            && d.contains("attack=120") && d.contains("release=900")
            && d.contains("[ducked][tts]amix"));
        // Cmdline lama tanpa ducking tidak lolos rantai sekarang.
        assert!(!rain_cmdline_audio_chain_current(
            "seed=478563 join=inputs=2:channel_layout=stereo volume=0.30"));
        assert!(rain_cmdline_audio_chain_current(
            "seed=478563 join=inputs=2:channel_layout=stereo volume=0.30 sidechaincompress tts-hujan.pcm"));
        // Pendamping tertanam: sapa baru, nama+komentar, popup
        // like/subscribe sekali per kunjungan (bukan selamanya).
        for k in ["Selamat datang", "berkata:", "VISIT_GAP",
                  "class VisitTracker", "class Popup",
                  "POPUP_SECONDS = 3.0", "claim_kind",
                  "detect_rain_vid", "sidechain"] {
            assert!(HUJAN_SAPA_PY.contains(k), "hujan_sapa hilang: {}", k);
        }
        let s = include_str!("main.rs");
        for k in ["rain_sapa_start", "rain_sapa_stop", "rain_sapa_pids",
                  "popup-hujan.txt", "drawtext", "reload=1"] {
            assert!(s.contains(k), "v194 hilang: {}", k);
        }
    }

}
