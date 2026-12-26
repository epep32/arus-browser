use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// Tinggi strip UI (tab + toolbar + bookmark bar) dalam piksel logis.
#[cfg(desktop)]
const UI_HEIGHT: f64 = 118.0;

/// Tab tidak aktif selama ini (detik) akan ditidurkan. Bisa diubah lewat
/// env ARUS_SLEEP_SECS, misal buat ngetes pakai 30.
#[cfg(desktop)]
fn sleep_after_secs() -> u64 {
    std::env::var("ARUS_SLEEP_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(300)
}

// ---------- bookmark & pengaturan: persisten ke JSON di app data dir ----------

#[derive(Clone, Serialize, Deserialize)]
struct Bookmark {
    title: String,
    url: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Settings {
    #[serde(default = "default_theme")]
    theme: String, // "dark" | "light"
    /// Warna aksen hex (#rrggbb); kosong = bawaan tema.
    #[serde(default)]
    accent: String,
    /// Latar halaman awal: "theme" | "color" | "image".
    #[serde(default = "default_backdrop_type")]
    backdrop_type: String,
    /// Nilai latar: hex warna atau URL gambar, sesuai backdrop_type.
    #[serde(default)]
    backdrop_value: String,
    /// Setup pertama kali sudah selesai/dilewati. Default false, jadi
    /// pengguna lama yang settings.json-nya belum punya field ini juga
    /// melihat setup sekali.
    #[serde(default)]
    setup_done: bool,
    /// Pemblokiran iklan/tracker level halaman (lihat AD_DOMAINS).
    /// Berlaku buat tab yang dibuat setelah diubah.
    #[serde(default = "default_true")]
    adblock: bool,
    /// Catat kunjungan tab non-privat ke history.json.
    #[serde(default = "default_true")]
    history_enabled: bool,
    /// Pulihkan tab non-privat dari sesi sebelumnya saat Arus dibuka.
    #[serde(default = "default_true")]
    restore_session: bool,
    /// DNS terenkripsi (DoH): "" (bawaan sistem) | "cloudflare" |
    /// "google" | "quad9" | "adguard". Berlaku setelah restart.
    #[serde(default)]
    dns_provider: String,
    /// Mode tab: "top" (tab strip atas, bawaan) | "sidebar" (vertikal
    /// ala Arc di kiri). Layout webview mengikuti ini (lihat geometry).
    #[serde(default = "default_tab_mode")]
    tab_mode: String,
    /// Lebar sidebar tab dalam piksel logis (160..=360).
    #[serde(default = "default_sidebar_width")]
    sidebar_width: u32,
    /// Sidebar disembunyikan (mode sidebar tetap aktif, lebar efektif 0;
    /// tombol sidebar di toolbar buat menampilkannya lagi).
    #[serde(default)]
    sidebar_hidden: bool,
    /// Tab yang di-pin/favorit: tampil terpisah di atas daftar tab
    /// sidebar. Klik = aktifkan tab dengan URL itu kalau ada, kalau
    /// tidak buka tab baru. Bukan tab hidup, jadi aman dari
    /// sleeping/session restore.
    #[serde(default)]
    pinned_tabs: Vec<Bookmark>,
    /// Tombol toolbar yang tampil: subset dari "bookmark", "history",
    /// "downloads", "translate", "extension", "private". Default semua;
    /// daftar kosong di file berarti semua disembunyikan (beda dari
    /// field belum ada).
    #[serde(default = "default_toolbar_buttons")]
    toolbar_buttons: Vec<String>,
}

fn default_tab_mode() -> String {
    "top".into()
}

fn default_sidebar_width() -> u32 {
    232
}

fn default_toolbar_buttons() -> Vec<String> {
    [
        "bookmark",
        "history",
        "downloads",
        "translate",
        "extension",
        "private",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn default_theme() -> String {
    "dark".into()
}

fn default_true() -> bool {
    true
}

fn default_backdrop_type() -> String {
    "theme".into()
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: default_theme(),
            accent: String::new(),
            backdrop_type: default_backdrop_type(),
            backdrop_value: String::new(),
            setup_done: false,
            adblock: true,
            history_enabled: true,
            restore_session: true,
            dns_provider: String::new(),
            tab_mode: default_tab_mode(),
            sidebar_width: default_sidebar_width(),
            sidebar_hidden: false,
            pinned_tabs: Vec::new(),
            toolbar_buttons: default_toolbar_buttons(),
        }
    }
}

fn valid_hex(v: &str) -> bool {
    v.len() == 7
        && v.starts_with('#')
        && v[1..].chars().all(|c| c.is_ascii_hexdigit())
}

fn sanitize_settings(mut s: Settings) -> Settings {
    if s.theme != "light" {
        s.theme = "dark".into();
    }
    if !valid_hex(&s.accent) {
        s.accent = String::new();
    }
    match s.backdrop_type.as_str() {
        "color" if valid_hex(&s.backdrop_value) => {}
        "image"
            if s.backdrop_value.starts_with("https://")
                || s.backdrop_value.starts_with("http://") => {}
        _ => {
            s.backdrop_type = "theme".into();
            s.backdrop_value = String::new();
        }
    }
    match s.dns_provider.as_str() {
        "" | "cloudflare" | "google" | "quad9" | "adguard" => {}
        _ => s.dns_provider = String::new(),
    }
    if s.tab_mode != "sidebar" {
        s.tab_mode = "top".into();
    }
    s.sidebar_width = s.sidebar_width.clamp(160, 360);
    // Pin cuma buat halaman web/halaman internal biasa; tab privat dan
    // halaman pilihan durasi tidak boleh masuk (privat tidak disimpan).
    let mut seen = std::collections::HashSet::new();
    s.pinned_tabs.retain(|p| {
        let ok = (p.url.starts_with("http://")
            || p.url.starts_with("https://")
            || (p.url.starts_with("arus://") && p.url != "arus://private"))
            && seen.insert(p.url.clone());
        ok
    });
    s.pinned_tabs.truncate(24);
    for p in s.pinned_tabs.iter_mut() {
        p.title = p.title.trim().chars().take(200).collect();
        if p.title.is_empty() {
            p.title = p.url.clone();
        }
    }
    let mut tombol = Vec::new();
    for b in s.toolbar_buttons.iter() {
        if matches!(
            b.as_str(),
            "bookmark" | "history" | "downloads" | "translate" | "extension" | "private"
        ) && !tombol.contains(b)
        {
            tombol.push(b.clone());
        }
    }
    s.toolbar_buttons = tombol;
    s
}

fn save_settings(app: &AppHandle, s: &Settings) {
    if let Some(p) = data_file(app, "settings.json") {
        if let Ok(text) = serde_json::to_string_pretty(s) {
            let _ = std::fs::write(p, text);
        }
    }
}

fn data_file(app: &AppHandle, name: &str) -> Option<std::path::PathBuf> {
    let dir = app.path().app_data_dir().ok()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join(name))
}

fn load_bookmarks(app: &AppHandle) -> Vec<Bookmark> {
    data_file(app, "bookmarks.json")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_bookmarks(app: &AppHandle, list: &[Bookmark]) {
    if let Some(p) = data_file(app, "bookmarks.json") {
        if let Ok(s) = serde_json::to_string_pretty(list) {
            let _ = std::fs::write(p, s);
        }
    }
}

fn load_settings(app: &AppHandle) -> Settings {
    data_file(app, "settings.json")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

#[tauri::command]
fn bookmark_list(app: AppHandle) -> Vec<Bookmark> {
    load_bookmarks(&app)
}

#[tauri::command]
fn bookmark_add(app: AppHandle, title: String, url: String) -> Vec<Bookmark> {
    let mut list = load_bookmarks(&app);
    if !list.iter().any(|b| b.url == url) {
        list.push(Bookmark { title, url });
        save_bookmarks(&app, &list);
        maybe_auto_sync(&app);
    }
    list
}

#[tauri::command]
fn bookmark_remove(app: AppHandle, url: String) -> Vec<Bookmark> {
    let mut list = load_bookmarks(&app);
    list.retain(|b| b.url != url);
    save_bookmarks(&app, &list);
    maybe_auto_sync(&app);
    list
}

#[tauri::command]
fn theme_get(app: AppHandle) -> String {
    load_settings(&app).theme
}

#[tauri::command]
fn theme_set(app: AppHandle, theme: String) -> String {
    // Pertahankan aksen/backdrop yang sudah tersimpan.
    let mut s = load_settings(&app);
    s.theme = if theme == "light" { "light" } else { "dark" }.to_string();
    save_settings(&app, &s);
    s.theme
}

#[tauri::command]
fn settings_get(app: AppHandle) -> Settings {
    sanitize_settings(load_settings(&app))
}

#[tauri::command]
fn settings_set(app: AppHandle, settings: Settings) -> Settings {
    let s = sanitize_settings(settings);
    save_settings(&app, &s);
    // Mode/lebar sidebar bisa berubah dari sini (strip UI atau halaman
    // pengaturan lewat jembatan localStorage): perbarui cache layout
    // lalu tata ulang webview biar langsung berlaku tanpa restart.
    #[cfg(desktop)]
    {
        if let Some(state) = app.try_state::<AppState>() {
            *state.layout.lock().unwrap() = LayoutCfg::from_settings(&s);
        }
        layout_tabs(&app);
    }
    s
}

/// Impor bookmark hasil ekspor Chrome (file .html): panel di start.html
/// mem-parse <a href>, strip meneruskan daftarnya ke sini. Dedupe lawan
/// bookmark yang sudah ada dan sesama daftar impor; cuma http/https.
/// Balikan: jumlah yang beneran masuk.
#[tauri::command]
fn bookmark_import(app: AppHandle, items: Vec<Bookmark>) -> usize {
    let _guard = FILE_LOCK.lock().unwrap();
    let mut list = load_bookmarks(&app);
    let mut masuk = 0usize;
    for item in items.into_iter().take(5000) {
        let url = item.url.trim().to_string();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            continue;
        }
        if list.iter().any(|b| b.url == url) {
            continue;
        }
        let title = item.title.trim();
        let title = if title.is_empty() {
            url.trim_start_matches("https://")
                .trim_start_matches("http://")
                .split('/')
                .next()
                .unwrap_or("bookmark")
                .trim_start_matches("www.")
                .to_string()
        } else {
            title.chars().take(200).collect()
        };
        list.push(Bookmark { title, url });
        masuk += 1;
    }
    if masuk > 0 {
        save_bookmarks(&app, &list);
        maybe_auto_sync(&app);
    }
    masuk
}

/// Format ekspor bookmark ekosistem Arus v1 (fondasi sinkron, lihat
/// docs/SINKRON.md): {"format":"arus-bookmarks","version":1,
/// "exported_at":"<iso8601 utc>","bookmarks":[{"title","url"}]}.
/// Impornya lewat bookmark_import di atas (dedupe, http/https saja),
/// jadi ekspor pun cuma menulis http/https biar bolak-baliknya utuh.
#[derive(Serialize)]
struct BookmarkExportResult {
    path: String,
    count: usize,
}

/// Detik unix -> ISO 8601 UTC ("2026-12-26T07:51:16Z") tanpa
/// dependency tanggal. Konversi hari-ke-tanggal sipil ala Howard
/// Hinnant, valid buat semua tanggal setelah epoch.
fn iso8601_utc(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let secs = unix_secs % 86_400;
    let (hh, mm, ss) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

/// Ekspor bookmark ke `arus-bookmarks.json` di folder Downloads user
/// (nama unik kalau bentrok, tercatat di daftar unduhan desktop).
/// Ditulis dari Rust, bukan unduhan blob dari webview: handler
/// on_download tidak bisa mengambil nama file dari URL blob, jadi
/// hasilnya bakal bernama "unduhan" tanpa ekstensi.
#[tauri::command]
fn bookmark_export(app: AppHandle) -> Result<BookmarkExportResult, String> {
    let bookmarks: Vec<Bookmark> = load_bookmarks(&app)
        .into_iter()
        .filter(|b| b.url.starts_with("http://") || b.url.starts_with("https://"))
        .collect();
    let count = bookmarks.len();
    let isi = serde_json::json!({
        "format": "arus-bookmarks",
        "version": 1,
        "exported_at": iso8601_utc(unix_now()),
        "bookmarks": bookmarks,
    });
    let text = serde_json::to_string_pretty(&isi)
        .map_err(|_| "gagal menyusun file ekspor bookmark".to_string())?;
    let dir = app
        .path()
        .download_dir()
        .map_err(|_| "folder unduhan tidak ketemu".to_string())?;
    let _ = std::fs::create_dir_all(&dir);
    let tujuan = unique_download_path(&dir, "arus-bookmarks.json");
    std::fs::write(&tujuan, text)
        .map_err(|e| format!("gagal menulis file ekspor bookmark: {e}"))?;
    #[cfg(desktop)]
    record_download(
        &app,
        DownloadEntry {
            name: tujuan
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "arus-bookmarks.json".into()),
            url: "arus://bookmarks-export".into(),
            path: tujuan.to_string_lossy().to_string(),
            status: "selesai".into(),
            ts: unix_now(),
        },
    );
    Ok(BookmarkExportResult {
        path: tujuan.to_string_lossy().to_string(),
        count,
    })
}

// ---------- update tersedia: cek rilis GitHub, unduh dari aplikasi ----------
// Rilis ditag v<versi>-<nomor build> oleh CI (mis. v0.2.0-32) dan
// berstatus prerelease, jadi /releases/latest tidak bisa dipakai;
// yang dicek daftar /releases lalu dipilih build tertinggi.
// Nomor build aplikasi ini ditanam CI lewat env GITHUB_RUN_NUMBER
// saat compile (option_env), jadi tidak ada file workflow yang perlu
// diubah. Build lokal tanpa env itu = build 0 (dianggap paling lama).
// Aturan: tidak pernah update diam-diam. Aplikasi cuma menampilkan
// "update tersedia" + versi + ukuran; unduh dan jalankan installer
// hanya sesudah pengguna mengklik. Gagal jaringan = diam saja.

const UPDATE_API: &str =
    "https://api.github.com/repos/epep32/arusin-browser/releases?per_page=10";
// Nama repo baru + lama (sebelum rename) sama-sama diterima, supaya
// update tetap jalan di masa transisi rename repo.
const UPDATE_ASSET_PREFIXES: [&str; 2] = [
    "https://github.com/epep32/arusin-browser/releases/download/",
    "https://github.com/epep32/arus-browser/releases/download/",
];

fn current_build() -> u64 {
    option_env!("GITHUB_RUN_NUMBER")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

/// "v0.2.0-32" -> ((0,2,0), 32). Tag tanpa -build = build 0.
fn parse_release_tag(tag: &str) -> Option<((u64, u64, u64), u64)> {
    let t = tag.trim().trim_start_matches('v');
    let (ver, build) = match t.rsplit_once('-') {
        Some((v, b)) => (v, b.parse::<u64>().ok()?),
        None => (t, 0),
    };
    let mut it = ver.split('.');
    let major: u64 = it.next()?.parse().ok()?;
    let minor: u64 = it.next().unwrap_or("0").parse().ok()?;
    let patch: u64 = it.next().unwrap_or("0").parse().ok()?;
    Some(((major, minor, patch), build))
}

fn current_version() -> ((u64, u64, u64), u64) {
    let (ver, _) = parse_release_tag(env!("CARGO_PKG_VERSION"))
        .unwrap_or(((0, 0, 0), 0));
    (ver, current_build())
}

/// Nama aset rilis buat platform ini. None = platform ini belum
/// punya aset rilis (mis. Linux desktop), jadi tidak ada banner.
fn update_asset_name() -> Option<&'static str> {
    #[cfg(target_os = "windows")]
    {
        Some("Arus-Browser-Setup.exe")
    }
    #[cfg(target_os = "android")]
    {
        Some("Arus-Browser.apk")
    }
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    {
        None
    }
}

#[derive(Serialize, Clone)]
struct UpdateInfo {
    version: String,
    build: u64,
    current_build: u64,
    asset_name: String,
    size: u64,
    url: String,
}

/// Pilih rilis tertinggi dari JSON daftar rilis GitHub dan aset
/// platform ini. Murni (tanpa jaringan) biar bisa diuji pakai data
/// rilis asli. None = sudah terbaru / tidak ada aset / data aneh.
fn pick_update(
    releases: &serde_json::Value,
    current: ((u64, u64, u64), u64),
    asset_name: &str,
) -> Option<UpdateInfo> {
    let list = releases.as_array()?;
    let mut best: Option<(((u64, u64, u64), u64), &serde_json::Value)> = None;
    for rel in list {
        if rel.get("draft").and_then(|v| v.as_bool()) == Some(true) {
            continue;
        }
        let tag = rel.get("tag_name")?.as_str()?;
        let parsed = parse_release_tag(tag)?;
        if best.map(|(b, _)| parsed > b).unwrap_or(true) {
            best = Some((parsed, rel));
        }
    }
    let ((ver, build), rel) = best?;
    if (ver, build) <= current {
        return None;
    }
    let asset = rel
        .get("assets")?
        .as_array()?
        .iter()
        .find(|a| a.get("name").and_then(|n| n.as_str()) == Some(asset_name))?;
    let url = asset.get("browser_download_url")?.as_str()?.to_string();
    if !UPDATE_ASSET_PREFIXES.iter().any(|p| url.starts_with(p)) {
        return None;
    }
    Some(UpdateInfo {
        version: format!("{}.{}.{}", ver.0, ver.1, ver.2),
        build,
        current_build: current.1,
        asset_name: asset_name.to_string(),
        size: asset.get("size").and_then(|s| s.as_u64()).unwrap_or(0),
        url,
    })
}

fn update_check_inner() -> Option<UpdateInfo> {
    let asset_name = update_asset_name()?;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(10))
        .timeout_read(std::time::Duration::from_secs(20))
        .user_agent("ArusBrowser-Update")
        .build();
    let text = agent
        .get(UPDATE_API)
        .set("Accept", "application/vnd.github+json")
        .call()
        .ok()?
        .into_string()
        .ok()?;
    let data: serde_json::Value = serde_json::from_str(&text).ok()?;
    pick_update(&data, current_version(), asset_name)
}

/// Cek update. Selalu Ok: gagal jaringan/rate-limit = None (diam),
/// bukan error yang mengganggu pengguna.
#[tauri::command]
fn update_check() -> Option<UpdateInfo> {
    update_check_inner()
}

static UPDATE_RUNNING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Unduh installer/apk rilis terbaru lalu jalankan (PC) — hanya
/// dipanggil sesudah pengguna mengklik tombol update. Kemajuan
/// dikirim sebagai event "arus-update" {status, done, total, pesan}.
/// URL tidak diterima dari frontend: dicek ulang di sini dan hanya
/// aset resmi repo arus-browser yang boleh diunduh.
#[tauri::command]
fn update_install(app: AppHandle) -> Result<(), String> {
    if UPDATE_RUNNING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return Err("update lagi diunduh, tunggu sebentar ya.".into());
    }
    std::thread::spawn(move || {
        use tauri::Emitter;
        let kirim = |status: &str, done: u64, total: u64, pesan: &str| {
            let _ = app.emit(
                "arus-update",
                serde_json::json!({
                    "status": status, "done": done,
                    "total": total, "pesan": pesan,
                }),
            );
        };
        let hasil = (|| -> Result<std::path::PathBuf, String> {
            let info = update_check_inner()
                .ok_or("tidak ada update yang bisa diunduh sekarang.")?;
            kirim("unduh", 0, info.size, "mengunduh update…");
            let dir = app
                .path()
                .download_dir()
                .map_err(|_| "folder unduhan tidak ketemu.".to_string())?;
            let tujuan = unique_download_path(&dir, &info.asset_name);
            let agent = ureq::AgentBuilder::new()
                .timeout_connect(std::time::Duration::from_secs(15))
                .user_agent("ArusBrowser-Update")
                .build();
            let resp = agent
                .get(&info.url)
                .call()
                .map_err(|e| format!("unduh update gagal ({e}). cek koneksi lalu coba lagi."))?;
            let mut reader = resp.into_reader();
            let mut file = std::fs::File::create(&tujuan)
                .map_err(|e| format!("tidak bisa menulis file update ({e})."))?;
            let mut buf = [0u8; 64 * 1024];
            let mut done: u64 = 0;
            loop {
                use std::io::{Read, Write};
                let n = reader
                    .read(&mut buf)
                    .map_err(|e| format!("unduh update terputus ({e})."))?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n])
                    .map_err(|e| format!("tidak bisa menulis file update ({e})."))?;
                done += n as u64;
                kirim("unduh", done, info.size, "mengunduh update…");
            }
            drop(file);
            if info.size > 0 && done != info.size {
                let _ = std::fs::remove_file(&tujuan);
                return Err(
                    "unduhan update tidak utuh, sudah dibuang. coba lagi ya.".into()
                );
            }
            Ok(tujuan)
        })();
        match hasil {
            Ok(path) => {
                // Jalankan installer (Windows) / buka apk (Android
                // lewat intent tidak tersedia di shell Tauri, jadi
                // file-nya di folder unduhan dan pengguna mengetuknya;
                // versi Capacitor yang membuka apk otomatis).
                #[cfg(target_os = "windows")]
                let jalan = std::process::Command::new(&path).spawn().is_ok();
                #[cfg(not(target_os = "windows"))]
                let jalan = false;
                if jalan {
                    kirim(
                        "jalan",
                        0,
                        0,
                        "installer update dibuka, ikuti langkahnya ya. arus boleh ditutup.",
                    );
                } else {
                    kirim(
                        "selesai",
                        0,
                        0,
                        &format!(
                            "update selesai diunduh ke {}. buka file itu buat memasang.",
                            path.display()
                        ),
                    );
                }
            }
            Err(pesan) => kirim("gagal", 0, 0, &pesan),
        }
        UPDATE_RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
    });
    Ok(())
}

#[cfg(test)]
mod update_tests {
    use super::*;

    // Bentuk data rilis asli repo epep32/arusin-browser (tag + aset
    // persis seperti rilis v0.2.0-32 dan sebelumnya).
    fn rilis_asli() -> serde_json::Value {
        serde_json::json!([
            {"tag_name":"v0.2.0-32","draft":false,"prerelease":true,"assets":[
                {"name":"Arus-Browser-Setup.exe","size":1740800,
                 "browser_download_url":"https://github.com/epep32/arusin-browser/releases/download/v0.2.0-32/Arus-Browser-Setup.exe"},
                {"name":"Arus-Browser.exe","size":4290560,
                 "browser_download_url":"https://github.com/epep32/arusin-browser/releases/download/v0.2.0-32/Arus-Browser.exe"},
                {"name":"Arus-Browser.apk","size":27607040,
                 "browser_download_url":"https://github.com/epep32/arusin-browser/releases/download/v0.2.0-32/Arus-Browser.apk"},
                {"name":"Arus-Browser-Capacitor.apk","size":3104768,
                 "browser_download_url":"https://github.com/epep32/arusin-browser/releases/download/v0.2.0-32/Arus-Browser-Capacitor.apk"}
            ]},
            {"tag_name":"v0.2.0-31","draft":false,"prerelease":true,"assets":[
                {"name":"Arus-Browser-Setup.exe","size":1658880,
                 "browser_download_url":"https://github.com/epep32/arusin-browser/releases/download/v0.2.0-31/Arus-Browser-Setup.exe"}
            ]},
            {"tag_name":"v0.2.0-28","draft":false,"prerelease":false,"assets":[
                {"name":"Arus-Browser-Setup.exe","size":1600000,
                 "browser_download_url":"https://github.com/epep32/arusin-browser/releases/download/v0.2.0-28/Arus-Browser-Setup.exe"}
            ]}
        ])
    }

    #[test]
    fn parse_tag_rilis() {
        assert_eq!(parse_release_tag("v0.2.0-32"), Some(((0, 2, 0), 32)));
        assert_eq!(parse_release_tag("v1.0.0"), Some(((1, 0, 0), 0)));
        assert_eq!(parse_release_tag("bukan-versi"), None);
    }

    #[test]
    fn pilih_update_terbaru_dan_aset_pc() {
        let info = pick_update(&rilis_asli(), ((0, 2, 0), 31), "Arus-Browser-Setup.exe")
            .expect("build 32 harus terdeteksi dari build 31");
        assert_eq!(info.build, 32);
        assert_eq!(info.version, "0.2.0");
        assert_eq!(info.size, 1740800);
        assert!(info.url.ends_with("/v0.2.0-32/Arus-Browser-Setup.exe"));
    }

    #[test]
    fn pilih_aset_capacitor_bukan_apk_tauri() {
        let info = pick_update(
            &rilis_asli(),
            ((0, 2, 0), 30),
            "Arus-Browser-Capacitor.apk",
        )
        .expect("aset capacitor harus ketemu");
        assert!(info.url.ends_with("Arus-Browser-Capacitor.apk"));
    }

    #[test]
    fn sudah_terbaru_tidak_ada_banner() {
        assert!(pick_update(&rilis_asli(), ((0, 2, 0), 32), "Arus-Browser-Setup.exe").is_none());
        assert!(pick_update(&rilis_asli(), ((0, 2, 0), 99), "Arus-Browser-Setup.exe").is_none());
    }

    #[test]
    fn aset_hilang_atau_url_asing_ditolak() {
        assert!(pick_update(&rilis_asli(), ((0, 2, 0), 1), "Arus-Linux.deb").is_none());
        let jahat = serde_json::json!([
            {"tag_name":"v9.9.9-999","draft":false,"assets":[
                {"name":"Arus-Browser-Setup.exe","size":1,
                 "browser_download_url":"https://contoh-jahat.example/Arus-Browser-Setup.exe"}
            ]}
        ]);
        assert!(pick_update(&jahat, ((0, 2, 0), 1), "Arus-Browser-Setup.exe").is_none());
    }
}

// ---------- sinkron bookmark: server Arus Sync (Cloudflare Workers) ----------
// Server: GET/PUT /bookmarks dengan header Authorization: Bearer <token>.
// Token = kunci akun; token yang sama di PC/HP/ArusinOS = data yang sama.
// Token cuma disimpan lokal di sync.json (app data dir), tidak pernah
// ikut ekspor, log, atau repo. Merge = gabungan dedupe per URL: sinkron
// tidak pernah menghapus bookmark lokal diam-diam. Konsekuensi jujurnya:
// penghapusan belum menyebar antar perangkat (belum ada tombstone),
// bookmark yang dihapus di satu mesin bisa balik dari server.

const SYNC_BASE: &str = "https://arus-sync.alvinor803.workers.dev";
const SYNC_URL: &str = "https://arus-sync.alvinor803.workers.dev/bookmarks";
const SYNC_MAX_BYTES: usize = 512 * 1024;

#[derive(Clone, Default, Serialize, Deserialize)]
struct SyncState {
    #[serde(default)]
    token: String,
    /// ISO 8601 UTC sinkron sukses terakhir; kosong = belum pernah.
    #[serde(default)]
    last_sync: String,
    #[serde(default)]
    last_count: usize,
    /// Email akun Google kalau masuk lewat login Google; kosong =
    /// token manual. Cuma buat ditampilkan di pengaturan.
    #[serde(default)]
    email: String,
}

#[derive(Clone, Serialize)]
struct SyncStatus {
    configured: bool,
    email: String,
    last_sync: String,
    count: usize,
    /// Bookmark baru yang masuk dari server pada sinkron ini.
    added: usize,
}

fn load_sync_state(app: &AppHandle) -> SyncState {
    data_file(app, "sync.json")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_sync_state(app: &AppHandle, st: &SyncState) {
    if let Some(p) = data_file(app, "sync.json") {
        if let Ok(s) = serde_json::to_string_pretty(st) {
            let _ = std::fs::write(p, s);
        }
    }
}

fn sync_status_of(app: &AppHandle, added: usize) -> SyncStatus {
    let st = load_sync_state(app);
    SyncStatus {
        configured: st.token.trim().len() >= 16,
        email: st.email.clone(),
        last_sync: st.last_sync,
        count: load_bookmarks(app).len(),
        added,
    }
}

/// Gabungan lokal + server, dedupe per URL persis. Lokal menang buat
/// judul; dari server cuma http/https yang diambil (judul dipotong).
/// Tidak ada yang dihapus.
fn merge_bookmarks(local: Vec<Bookmark>, remote: Vec<Bookmark>) -> (Vec<Bookmark>, usize) {
    let mut merged = local;
    let mut added = 0usize;
    for item in remote.into_iter().take(5000) {
        let url = item.url.trim().to_string();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            continue;
        }
        if merged.iter().any(|b| b.url == url) {
            continue;
        }
        let title = item.title.trim();
        let title = if title.is_empty() {
            url.trim_start_matches("https://")
                .trim_start_matches("http://")
                .split('/')
                .next()
                .unwrap_or("bookmark")
                .trim_start_matches("www.")
                .to_string()
        } else {
            title.chars().take(200).collect()
        };
        merged.push(Bookmark { title, url });
        added += 1;
    }
    (merged, added)
}

fn sync_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(10))
        .timeout_read(std::time::Duration::from_secs(20))
        .timeout_write(std::time::Duration::from_secs(15))
        .user_agent("ArusBrowser-Sync")
        .build()
}

fn sync_http_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(401, _) => {
            "token sinkron ditolak server. cek lagi tokennya, harus sama persis di semua perangkat."
                .into()
        }
        ureq::Error::Status(413, _) => {
            "bookmark kegedean buat server sinkron (maks 512 kb).".into()
        }
        ureq::Error::Status(code, _) => format!("server sinkron lagi bermasalah (HTTP {code})."),
        ureq::Error::Transport(t) => {
            format!("tidak bisa nyambung ke server sinkron ({t}). cek koneksi internet.")
        }
    }
}

/// Satu putaran sinkron: ambil dari server, merge dedupe ke lokal,
/// kirim hasil gabungan balik ke server. Blokir jaringan, jadi
/// panggil dari spawn_blocking / thread, bukan thread UI.
fn sync_run(app: &AppHandle) -> Result<SyncStatus, String> {
    let mut st = load_sync_state(app);
    let token = st.token.trim().to_string();
    if token.len() < 16 {
        return Err("token sinkron belum diisi. tempel tokennya dulu di pengaturan sinkron.".into());
    }
    let agent = sync_agent();
    let auth = format!("Bearer {token}");
    let resp = agent
        .get(SYNC_URL)
        .set("Authorization", &auth)
        .call()
        .map_err(sync_http_error)?;
    let text = resp
        .into_string()
        .map_err(|_| "jawaban server sinkron tidak kebaca.".to_string())?;
    let data: serde_json::Value = serde_json::from_str(&text)
        .map_err(|_| "jawaban server sinkron tidak kebaca.".to_string())?;
    let remote: Vec<Bookmark> = data
        .get("bookmarks")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();

    // Merge + simpan lokal di bawah kunci file biar tidak tabrakan
    // sama bookmark_add/remove yang jalan barengan.
    let (merged, added) = {
        let _guard = FILE_LOCK.lock().unwrap();
        let (merged, added) = merge_bookmarks(load_bookmarks(app), remote);
        save_bookmarks(app, &merged);
        (merged, added)
    };

    let payload: Vec<Bookmark> = merged
        .iter()
        .filter(|b| b.url.starts_with("http://") || b.url.starts_with("https://"))
        .cloned()
        .collect();
    let body = serde_json::json!({ "bookmarks": payload });
    let text = serde_json::to_string(&body)
        .map_err(|_| "gagal menyusun data sinkron.".to_string())?;
    if text.len() > SYNC_MAX_BYTES {
        return Err("bookmark kegedean buat server sinkron (maks 512 kb).".into());
    }
    agent
        .put(SYNC_URL)
        .set("Authorization", &auth)
        .set("Content-Type", "application/json")
        .send_string(&text)
        .map_err(sync_http_error)?;

    st.last_sync = iso8601_utc(unix_now());
    st.last_count = merged.len();
    save_sync_state(app, &st);
    // Strip UI segarkan bookmark bar tanpa restart.
    {
        use tauri::Emitter;
        let _ = app.emit("arus-bookmarks-changed", merged.len());
    }
    Ok(sync_status_of(app, added))
}

static SYNC_RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Auto-sinkron sesudah bookmark berubah, kalau token terisi.
/// Diam-diam di latar; gagal (offline dsb.) tidak mengganggu browsing,
/// status terakhir tetap kelihatan di pengaturan.
fn maybe_auto_sync(app: &AppHandle) {
    if load_sync_state(app).token.trim().len() < 16 {
        return;
    }
    if SYNC_RUNNING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        // Jeda sebentar biar perubahan beruntun (impor banyak) jadi
        // satu putaran, bukan satu request per bookmark.
        std::thread::sleep(std::time::Duration::from_secs(2));
        let _ = sync_run(&app);
        SYNC_RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

#[cfg(test)]
mod sync_tests {
    use super::*;

    fn bm(title: &str, url: &str) -> Bookmark {
        Bookmark {
            title: title.into(),
            url: url.into(),
        }
    }

    #[test]
    fn merge_gabungan_dedupe_tidak_menghapus() {
        let lokal = vec![
            bm("tes a", "https://example.com/a"),
            bm("sama lokal", "https://example.com/sama"),
        ];
        let server = vec![
            bm("sama server", "https://example.com/sama"),
            bm("tes b", "https://example.com/b"),
            bm("jahat", "javascript:alert(1)"),
        ];
        let (hasil, added) = merge_bookmarks(lokal, server);
        assert_eq!(added, 1);
        assert_eq!(hasil.len(), 3);
        // Judul lokal menang, tidak ada yang terhapus.
        assert_eq!(hasil[1].title, "sama lokal");
        assert!(hasil.iter().all(|b| b.url.starts_with("https://")));
    }
}

#[tauri::command]
fn sync_status(app: AppHandle) -> SyncStatus {
    sync_status_of(&app, 0)
}

/// Simpan token lokal lalu langsung sinkron sekali buat membuktikan
/// tokennya diterima server. Token salah = tidak disimpan.
#[tauri::command]
async fn sync_connect(app: AppHandle, token: String) -> Result<SyncStatus, String> {
    let token = token.trim().to_string();
    if token.len() < 16 {
        return Err("token sinkron kependekan (min 16 karakter). tempel token lengkapnya.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let mut st = load_sync_state(&app);
        let lama = st.token.clone();
        let lama_email = st.email.clone();
        st.token = token;
        st.email = String::new();
        save_sync_state(&app, &st);
        match sync_run(&app) {
            Ok(status) => Ok(status),
            Err(e) => {
                // Token ditolak server = tempelan salah, kembalikan
                // token lama biar sinkron yang sudah jalan tidak rusak.
                // Gagal jaringan bukan salah token, token baru tetap
                // disimpan dan auto-sinkron nyoba lagi nanti.
                if e.contains("ditolak server") {
                    let mut st = load_sync_state(&app);
                    st.token = lama;
                    st.email = lama_email;
                    save_sync_state(&app, &st);
                }
                Err(e)
            }
        }
    })
    .await
    .map_err(|_| "sinkron gagal jalan.".to_string())?
}

#[tauri::command]
async fn sync_now(app: AppHandle) -> Result<SyncStatus, String> {
    tauri::async_runtime::spawn_blocking(move || sync_run(&app))
        .await
        .map_err(|_| "sinkron gagal jalan.".to_string())?
}

/// Putuskan sinkron di perangkat ini saja: token lokal dihapus,
/// data di server dan bookmark lokal tidak disentuh.
#[tauri::command]
fn sync_disconnect(app: AppHandle) -> SyncStatus {
    let mut st = load_sync_state(&app);
    st.token = String::new();
    st.email = String::new();
    save_sync_state(&app, &st);
    sync_status_of(&app, 0)
}

/// Baris perintah `cmd /C start` buat Windows, URL-nya dikutip utuh.
/// Tanpa kutip, cmd.exe memotong URL di `&` pertama (pemisah perintah),
/// jadi query login Google kehilangan response_type dan parameter
/// sesudahnya -> Error 400 invalid_request dari Google.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn perintah_start_windows(url: &str) -> String {
    format!("/C start \"\" \"{}\"", url.replace('"', "%22"))
}

/// Buka URL di browser sistem (bukan tab Arus): halaman login Google
/// memang harus di browser sistem, bukan webview aplikasi.
fn open_system_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let hasil = {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd")
            .raw_arg(perintah_start_windows(url))
            .spawn()
    };
    #[cfg(target_os = "macos")]
    let hasil = std::process::Command::new("open").arg(url).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let hasil = std::process::Command::new("xdg-open").arg(url).spawn();
    hasil
        .map(|_| ())
        .map_err(|_| "tidak bisa membuka browser sistem buat login google.".to_string())
}

/// Masuk dengan Google: minta sesi login ke worker Arus Sync, buka
/// halaman Google di browser sistem, lalu polling sampai worker
/// menerbitkan token sesi (identitas akun Google = kunci bookmark).
/// Token manual lama tetap bisa dipakai lewat sync_connect.
#[tauri::command]
async fn sync_google_login(app: AppHandle) -> Result<SyncStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let agent = sync_agent();
        let resp = agent
            .post(&format!("{SYNC_BASE}/auth/google/start"))
            .set("Content-Type", "application/json")
            .send_string("{}");
        let resp = match resp {
            Ok(r) => r,
            Err(ureq::Error::Status(503, _)) => {
                return Err(
                    "login google belum diaktifkan di server arus sync.                      client id/secret google belum diisi; pakai token manual dulu."
                        .into(),
                )
            }
            Err(e) => return Err(sync_http_error(e)),
        };
        let data: serde_json::Value = resp
            .into_string()
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .ok_or("jawaban server sinkron tidak kebaca.")?;
        let auth_url = data
            .get("auth_url")
            .and_then(|v| v.as_str())
            .ok_or("server tidak memberi alamat login google.")?
            .to_string();
        let poll_token = data
            .get("poll_token")
            .and_then(|v| v.as_str())
            .ok_or("server tidak memberi token polling login.")?
            .to_string();
        open_system_browser(&auth_url)?;
        // Polling maks 5 menit; login di browser sistem bisa lama
        // kalau pengguna ganti akun / verifikasi dua langkah.
        for _ in 0..150 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let body = serde_json::json!({ "poll_token": poll_token }).to_string();
            let resp = agent
                .post(&format!("{SYNC_BASE}/auth/google/poll"))
                .set("Content-Type", "application/json")
                .send_string(&body);
            let resp = match resp {
                Ok(r) => r,
                Err(_) => continue, // jaringan sesaat, coba lagi
            };
            let data: serde_json::Value = match resp
                .into_string()
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
            {
                Some(v) => v,
                None => continue,
            };
            if data.get("status").and_then(|v| v.as_str()) == Some("done") {
                let token = data
                    .get("token")
                    .and_then(|v| v.as_str())
                    .ok_or("server tidak memberi token sesi google.")?
                    .to_string();
                let email = data
                    .get("email")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let mut st = load_sync_state(&app);
                st.token = token;
                st.email = email;
                save_sync_state(&app, &st);
                return sync_run(&app);
            }
        }
        Err("login google belum selesai dalam 5 menit. coba lagi, selesaikan loginnya di browser yang terbuka.".into())
    })
    .await
    .map_err(|_| "login google gagal jalan.".to_string())?
}

// ---------- riwayat & unduhan: JSON di app data dir ----------
// Watchdog dan callback unduhan bisa nulis file yang sama barengan;
// kunci ini bikin baca-ubah-tulisnya tidak saling timpa.

static FILE_LOCK: Mutex<()> = Mutex::new(());

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Clone, Serialize, Deserialize)]
struct HistoryEntry {
    url: String,
    title: String,
    ts: u64,
}

fn load_history(app: &AppHandle) -> Vec<HistoryEntry> {
    data_file(app, "history.json")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_history(app: &AppHandle, list: &[HistoryEntry]) {
    if let Some(p) = data_file(app, "history.json") {
        if let Ok(s) = serde_json::to_string_pretty(list) {
            let _ = std::fs::write(p, s);
        }
    }
}

/// Catat kunjungan http/https. Daftar terbaru di depan, dedupe berurutan
/// (URL sama persis dengan entri teratas cuma memperbarui waktunya),
/// maksimal 1000 entri. Tab privat tidak pernah sampai sini.
#[cfg(desktop)]
fn record_history(app: &AppHandle, url: &str) {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return;
    }
    if !load_settings(app).history_enabled {
        return;
    }
    let _guard = FILE_LOCK.lock().unwrap();
    let mut list = load_history(app);
    if let Some(first) = list.first_mut() {
        if first.url == url {
            first.ts = unix_now();
            save_history(app, &list);
            return;
        }
    }
    list.insert(
        0,
        HistoryEntry {
            url: url.to_string(),
            title: title_from_url(url),
            ts: unix_now(),
        },
    );
    list.truncate(1000);
    save_history(app, &list);
}

#[tauri::command]
fn history_list(app: AppHandle) -> Vec<HistoryEntry> {
    load_history(&app)
}

#[tauri::command]
fn history_clear(app: AppHandle) {
    let _guard = FILE_LOCK.lock().unwrap();
    save_history(&app, &[]);
}

#[derive(Clone, Serialize, Deserialize)]
struct DownloadEntry {
    name: String,
    url: String,
    path: String,
    /// "jalan" | "selesai" | "gagal"
    status: String,
    ts: u64,
}

fn load_downloads(app: &AppHandle) -> Vec<DownloadEntry> {
    data_file(app, "downloads.json")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_downloads(app: &AppHandle, list: &[DownloadEntry]) {
    if let Some(p) = data_file(app, "downloads.json") {
        if let Ok(s) = serde_json::to_string_pretty(list) {
            let _ = std::fs::write(p, s);
        }
    }
}

#[cfg(desktop)]
fn record_download(app: &AppHandle, entry: DownloadEntry) {
    let _guard = FILE_LOCK.lock().unwrap();
    let mut list = load_downloads(app);
    list.insert(0, entry);
    list.truncate(100);
    save_downloads(app, &list);
}

/// Tandai unduhan selesai/gagal. Dicocokkan dari path tujuan (unik),
/// cadangan dari URL yang statusnya masih jalan.
#[cfg(desktop)]
fn finish_download(app: &AppHandle, url: &str, path: Option<&std::path::Path>, success: bool) {
    let _guard = FILE_LOCK.lock().unwrap();
    let mut list = load_downloads(app);
    let path_str = path.map(|p| p.to_string_lossy().to_string());
    let mut ketemu = false;
    for e in list.iter_mut() {
        if e.status != "jalan" {
            continue;
        }
        let cocok = match &path_str {
            Some(p) => &e.path == p,
            None => e.url == url,
        };
        if cocok {
            e.status = if success { "selesai" } else { "gagal" }.into();
            e.ts = unix_now();
            ketemu = true;
            break;
        }
    }
    if !ketemu {
        // Unduhan yang tidak sempat tercatat pas mulai (misal callback
        // Requested ditolak engine): tetap catat hasil akhirnya.
        let name = path
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "unduhan".into());
        list.insert(
            0,
            DownloadEntry {
                name,
                url: url.to_string(),
                path: path_str.unwrap_or_default(),
                status: if success { "selesai" } else { "gagal" }.into(),
                ts: unix_now(),
            },
        );
        list.truncate(100);
    }
    save_downloads(app, &list);
}

#[tauri::command]
fn downloads_list(app: AppHandle) -> Vec<DownloadEntry> {
    load_downloads(&app)
}

#[tauri::command]
fn downloads_open_folder(app: AppHandle) -> Result<String, String> {
    let dir = app
        .path()
        .download_dir()
        .map_err(|_| "folder unduhan tidak ketemu".to_string())?;
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(&dir).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
    Ok(dir.to_string_lossy().to_string())
}

// ---------- pemblokiran iklan/tracker (level halaman) ----------
// Bukan pemblokir jaringan penuh: script ini disuntikkan ke tab eksternal
// dan menolak fetch/XHR/beacon ke domain di daftar, membuang elemen
// iframe/img/script/link dari domain itu, dan menyembunyikan wadah iklan
// umum lewat CSS. Iklan yang disajikan dari domain situs itu sendiri
// (misal iklan YouTube) tidak terblokir. Domain fungsional umum
// (google.com, youtube.com, gstatic.com, googleapis.com) sengaja tidak
// masuk daftar biar situs tidak rusak.

#[cfg(desktop)]
const AD_DOMAINS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "adservice.google.com",
    "google-analytics.com",
    "analytics.google.com",
    "googletagmanager.com",
    "adnxs.com",
    "taboola.com",
    "outbrain.com",
    "criteo.com",
    "criteo.net",
    "amazon-adsystem.com",
    "connect.facebook.net",
    "hotjar.com",
    "hotjar.io",
    "mixpanel.com",
    "segment.com",
    "segment.io",
    "amplitude.com",
    "fullstory.com",
    "clarity.ms",
    "scorecardresearch.com",
    "quantserve.com",
    "quantcount.com",
    "adsrvr.org",
    "pubmatic.com",
    "rubiconproject.com",
    "openx.net",
    "smartadserver.com",
    "yieldmo.com",
    "sharethrough.com",
    "teads.tv",
    "mgid.com",
    "revcontent.com",
    "adroll.com",
    "bidswitch.net",
    "casalemedia.com",
    "lijit.com",
    "33across.com",
    "gumgum.com",
    "indexexchange.com",
    "media.net",
    "propellerads.com",
    "popads.net",
    "exoclick.com",
    "juicyads.com",
    "adsterra.com",
    "hilltopads.com",
    "clickadu.com",
    "pushground.com",
    "onesignal.com",
    "onesignalcdn.com",
    "pushwoosh.com",
    "moengage.com",
    "clevertap.com",
    "appsflyer.com",
    "adjust.com",
    "branch.io",
    "kochava.com",
    "singular.net",
    "tapjoy.com",
    "unityads.unity3d.com",
    "applovin.com",
    "chartboost.com",
    "vungle.com",
    "inmobi.com",
    "smaato.net",
    "mopub.com",
    "flurry.com",
    "settings.crashlytics.com",
    "firebase-settings.crashlytics.com",
    "adsafeprotected.com",
    "moatads.com",
    "doubleverify.com",
    "serving-sys.com",
    "adform.net",
    "spotxchange.com",
    "connatix.com",
];

#[cfg(desktop)]
fn adblock_script() -> String {
    let domains = serde_json::to_string(AD_DOMAINS).unwrap_or_else(|_| "[]".into());
    // __ARUS_AD_DOMAINS__ diganti daftar JSON di atas.
    r##"
(function () {
  if (window.__arusAdblock) return;
  window.__arusAdblock = true;
  var DOMAINS = __ARUS_AD_DOMAINS__;
  function hostBlocked(host) {
    if (!host) return false;
    host = String(host).toLowerCase();
    for (var i = 0; i < DOMAINS.length; i++) {
      var d = DOMAINS[i];
      if (host === d || host.slice(-(d.length + 1)) === "." + d) return true;
    }
    return false;
  }
  function urlBlocked(u) {
    try {
      var parsed = new URL(u, location.href);
      if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return false;
      return hostBlocked(parsed.hostname);
    } catch (e) { return false; }
  }
  // fetch: jawab 204 kosong, situs mengira permintaan selesai.
  if (window.fetch) {
    var origFetch = window.fetch;
    window.fetch = function (input, init) {
      var u = typeof input === "string" ? input : (input && input.url);
      if (u && urlBlocked(u)) {
        return Promise.resolve(new Response(null, { status: 204, statusText: "diblokir arus" }));
      }
      return origFetch.apply(this, arguments);
    };
  }
  // XMLHttpRequest: alihkan ke data kosong.
  if (window.XMLHttpRequest) {
    var origOpen = XMLHttpRequest.prototype.open;
    XMLHttpRequest.prototype.open = function (method, url) {
      if (url && urlBlocked(url)) {
        arguments[1] = "data:text/plain;base64,";
      }
      return origOpen.apply(this, arguments);
    };
  }
  // sendBeacon: pura-pura terkirim.
  if (navigator.sendBeacon) {
    var origBeacon = navigator.sendBeacon.bind(navigator);
    navigator.sendBeacon = function (url, data) {
      if (url && urlBlocked(url)) return true;
      return origBeacon(url, data);
    };
  }
  // CSS: sembunyikan wadah iklan umum.
  var css = [
    "ins.adsbygoogle", ".adsbygoogle",
    "div[id^='google_ads']", "iframe[id^='google_ads']",
    "[class~='advertisement']", "[id~='advertisement']",
    "[class*='ad-container']", "[id*='ad-container']",
    "[class*='ads-container']", "[id*='ads-container']",
    "[id^='taboola-']", ".taboola", "[id^='outbrain']", ".outbrain",
    ".mgid", "[data-ad-slot]", "div[data-ad]"
  ].join(",") + "{display:none !important}";
  function pasangCss() {
    if (!document.documentElement) return false;
    var style = document.createElement("style");
    style.textContent = css;
    document.documentElement.appendChild(style);
    return true;
  }
  if (!pasangCss()) document.addEventListener("DOMContentLoaded", pasangCss);
  // Buang elemen dari domain terblokir, termasuk yang muncul belakangan.
  var TAGS = { IFRAME: 1, IMG: 1, SCRIPT: 1, LINK: 1, EMBED: 1, OBJECT: 1, VIDEO: 1, SOURCE: 1 };
  function periksa(el) {
    if (!el || el.nodeType !== 1 || !TAGS[el.tagName]) return;
    var u = el.getAttribute("src") || el.getAttribute("href") || el.getAttribute("data");
    if (u && urlBlocked(u) && el.parentNode) el.parentNode.removeChild(el);
  }
  function pindai(root) {
    if (!root || root.nodeType !== 1) return;
    periksa(root);
    if (root.querySelectorAll) {
      var els = root.querySelectorAll("iframe,img,script,link,embed,object,video,source");
      for (var i = 0; i < els.length; i++) periksa(els[i]);
    }
  }
  function mulaiPantau() {
    if (!document.documentElement) return;
    pindai(document.documentElement);
    new MutationObserver(function (mutations) {
      for (var i = 0; i < mutations.length; i++) {
        var m = mutations[i];
        if (m.type === "attributes") { periksa(m.target); continue; }
        for (var j = 0; j < m.addedNodes.length; j++) pindai(m.addedNodes[j]);
      }
    }).observe(document.documentElement, {
      childList: true, subtree: true,
      attributes: true, attributeFilter: ["src", "href", "data"]
    });
  }
  if (document.documentElement) mulaiPantau();
  else document.addEventListener("DOMContentLoaded", mulaiPantau);
})();
"##
    .replace("__ARUS_AD_DOMAINS__", &domains)
}

// ---------- extension Chrome (Windows/WebView2) ----------
// WebView2 bisa menjalankan extension Chromium unpacked. Foldernya di app
// data: extensions/<nama>/manifest.json. Dimuat saat webview dibuat, jadi
// extension baru aktif setelah Arus direstart. Install dari Chrome Web Store:
// panel extension menerima link/ID, Rust mengunduh .crx dari endpoint resmi
// Google (clients2.google.com) lalu mengekstraknya ke folder ini.

#[derive(Clone, Serialize)]
struct ExtensionInfo {
    name: String,
    version: String,
    folder: String,
}

fn extensions_dir(app: &AppHandle) -> Option<std::path::PathBuf> {
    let dir = app.path().app_data_dir().ok()?.join("extensions");
    let _ = std::fs::create_dir_all(&dir);
    let readme = dir.join("CARA-PASANG.txt");
    let isi = concat!(
        "Cara pasang extension Chrome di Arus (Windows):\n\n",
        "CARA UTAMA — langsung dari Chrome Web Store:\n",
        "1. Buka Chrome Web Store, cari extension-nya, salin link halamannya.\n",
        "2. Di Arus klik tombol puzzle, tempel link (atau ID extension) di\n",
        "   kolom extension chrome, klik pasang.\n",
        "3. Arus mengunduh .crx resmi dari Google dan memasangnya ke folder ini.\n",
        "4. Tutup dan buka lagi Arus. Extension aktif di semua tab.\n\n",
        "CARA MANUAL (kalau cara utama gagal):\n",
        "1. Unduh file .crx, ekstrak isinya (.crx itu arsip zip).\n",
        "   Atau salin folder extension dari Chrome yang sudah terpasang:\n",
        "   %LOCALAPPDATA%\\Google\\Chrome\\User Data\\Default\\Extensions\\<id>\\<versi>\n",
        "2. Taruh hasil ekstrak sebagai subfolder di folder ini, pastikan\n",
        "   manifest.json ada langsung di dalam subfolder itu:\n",
        "   extensions\\nama-extension\\manifest.json\n",
        "3. Tutup dan buka lagi Arus.\n\n",
        "Hapus extension: hapus subfolder-nya, lalu restart Arus.\n",
        "Update extension: pasang ulang dari panel, folder lama diganti.\n",
        "Catatan: tidak semua extension jalan; yang butuh API khusus\n",
        "Chrome (misal sinkronisasi akun, tab group) bisa gagal sebagian.\n",
        "Extension berbayar/terbatas wilayah/akun mungkin tidak bisa diunduh.\n",
    );
    if std::fs::read_to_string(&readme).ok().as_deref() != Some(isi) {
        let _ = std::fs::write(&readme, isi);
    }
    Some(dir)
}

fn list_extensions(app: &AppHandle) -> Vec<ExtensionInfo> {
    let Some(dir) = extensions_dir(app) else { return vec![] };
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let path = e.path();
            if !path.is_dir() { continue; }
            let folder = e.file_name().to_string_lossy().to_string();
            let manifest = std::fs::read_to_string(path.join("manifest.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
            let (mut name, mut version) = (folder.clone(), String::new());
            if let Some(m) = manifest {
                if let Some(n) = m.get("name").and_then(|v| v.as_str()) {
                    // Nama i18n __MSG_xxx__ tidak diterjemahkan; pakai folder.
                    if !n.starts_with("__MSG_") { name = n.to_string(); }
                }
                if let Some(v) = m.get("version").and_then(|v| v.as_str()) {
                    version = v.to_string();
                }
            }
            out.push(ExtensionInfo { name, version, folder });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

#[tauri::command]
fn extensions_list(app: AppHandle) -> Vec<ExtensionInfo> {
    list_extensions(&app)
}


// ---------- install extension dari Chrome Web Store ----------

fn extract_extension_id(input: &str) -> Option<String> {
    // ID extension Chrome: 32 huruf a-p. Di link store dia segmen terakhir;
    // user juga boleh tempel ID-nya langsung.
    let lower = input.trim().to_lowercase();
    for token in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() == 32 && token.chars().all(|c| ('a'..='p').contains(&c)) {
            return Some(token.to_string());
        }
    }
    None
}

// === unduh-tahan-putus: mulai (diextract buat tes lokal) ===
// Unduhan .crx yang tahan koneksi putus-putus:
// - TIDAK ada timeout total (dulu 60 detik total, wifi lambat = putus di
//   tengah terus). Yang dibatasi cuma: connect 15 dtk, dan diam tanpa data
//   30 dtk per bacaan.
// - Gagal jaringan/5xx/429 diulang sampai 4 kali dengan jeda, dan kalau
//   sebagian file sudah keunduh, lanjut pakai Range (resume), bukan dari nol.
// - Progress dilaporkan lewat callback biar UI bisa nampilin persen/MB.
const CRX_MAKS: u64 = 64 * 1024 * 1024;
const CRX_PERCOBAAN: u32 = 4;

fn unduh_dengan_retry(
    url: &str,
    jeda: &[std::time::Duration],
    mut progress: impl FnMut(u64, Option<u64>, u32),
) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(15))
        .timeout_read(std::time::Duration::from_secs(30))
        .timeout_write(std::time::Duration::from_secs(15))
        .redirects(10)
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
             (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        )
        .build();
    let mut buf: Vec<u8> = Vec::new();
    let mut total_diketahui: Option<u64> = None;
    let mut error_terakhir = String::new();
    for percobaan in 1..=CRX_PERCOBAAN {
        if percobaan > 1 {
            let j = jeda
                .get((percobaan - 2) as usize)
                .copied()
                .unwrap_or(std::time::Duration::from_secs(10));
            std::thread::sleep(j);
            progress(buf.len() as u64, total_diketahui, percobaan);
        }
        let mut req = agent.get(url);
        if !buf.is_empty() {
            req = req.set("Range", &format!("bytes={}-", buf.len()));
        }
        let resp = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(404, _)) | Err(ureq::Error::Status(204, _)) => {
                return Err(
                    "extension tidak ditemukan di Chrome Web Store. cek lagi link/ID-nya."
                        .into(),
                );
            }
            Err(ureq::Error::Status(403, _)) => {
                return Err("Google menolak unduhan ini (HTTP 403). extension-nya mungkin \
                            berbayar, terbatas wilayah, atau butuh akun. coba cara manual \
                            di popup puzzle."
                    .into());
            }
            Err(ureq::Error::Status(code, _)) => {
                error_terakhir = format!("server Google lagi bermasalah (HTTP {code})");
                continue;
            }
            Err(e) => {
                error_terakhir = format!("koneksi ke Google putus ({e})");
                continue;
            }
        };
        if resp.status() == 204 {
            return Err(
                "extension tidak ditemukan di Chrome Web Store. cek lagi link/ID-nya.".into(),
            );
        }
        // 206 = resume diterima; 200 = server ngirim dari awal, buang parsial.
        let mulai_dari = if resp.status() == 206 { buf.len() as u64 } else { 0 };
        if mulai_dari == 0 {
            buf.clear();
        }
        let sisa_dijanjikan: Option<u64> = resp
            .header("Content-Length")
            .and_then(|v| v.trim().parse().ok());
        if let Some(sisa) = sisa_dijanjikan {
            total_diketahui = Some(mulai_dari + sisa);
            if mulai_dari + sisa > CRX_MAKS {
                return Err("extension-nya kegedean (di atas 64 MB), tidak dipasang.".into());
            }
        }
        let mut reader = resp.into_reader();
        let mut potong = [0u8; 64 * 1024];
        let mut terakhir_lapor = std::time::Instant::now();
        let hasil_baca = loop {
            match reader.read(&mut potong) {
                Ok(0) => break Ok(()),
                Ok(n) => {
                    buf.extend_from_slice(&potong[..n]);
                    if buf.len() as u64 > CRX_MAKS {
                        return Err(
                            "extension-nya kegedean (di atas 64 MB), tidak dipasang.".into()
                        );
                    }
                    if terakhir_lapor.elapsed() >= std::time::Duration::from_millis(250) {
                        terakhir_lapor = std::time::Instant::now();
                        progress(buf.len() as u64, total_diketahui, percobaan);
                    }
                }
                Err(e) => break Err(e),
            }
        };
        progress(buf.len() as u64, total_diketahui, percobaan);
        match hasil_baca {
            Ok(()) => {
                if let Some(total) = total_diketahui {
                    if (buf.len() as u64) < total {
                        // Server nutup koneksi sebelum file lengkap.
                        error_terakhir = format!(
                            "file belum lengkap ({:.1} dari {:.1} MB)",
                            buf.len() as f64 / 1048576.0,
                            total as f64 / 1048576.0
                        );
                        continue;
                    }
                }
                if buf.len() < 100 {
                    return Err("extension tidak ditemukan di Chrome Web Store. \
                                cek lagi link/ID-nya."
                        .into());
                }
                return Ok(buf);
            }
            Err(e) => {
                error_terakhir = format!(
                    "unduhan terputus di {:.1} MB ({e})",
                    buf.len() as f64 / 1048576.0
                );
                continue;
            }
        }
    }
    Err(format!(
        "unduhan gagal setelah {CRX_PERCOBAAN} kali coba: {error_terakhir}. \
         cek koneksi/wifi lu, terus coba lagi. kalau tetap gagal, pakai cara \
         manual di popup puzzle."
    ))
}
// === unduh-tahan-putus: selesai ===

#[derive(Clone, Serialize)]
struct ExtProgress {
    downloaded: u64,
    total: Option<u64>,
    attempt: u32,
}

fn download_crx(app: &AppHandle, id: &str) -> Result<Vec<u8>, String> {
    use tauri::Emitter;
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=131.0.0.0&acceptformat=crx2,crx3&x=id%3D{id}%26installsource%3Dondemand%26uc"
    );
    let app = app.clone();
    unduh_dengan_retry(
        &url,
        &[
            std::time::Duration::from_secs(2),
            std::time::Duration::from_secs(5),
            std::time::Duration::from_secs(10),
        ],
        move |downloaded, total, attempt| {
            let _ = app.emit(
                "arus-ext-progress",
                ExtProgress { downloaded, total, attempt },
            );
        },
    )
}

fn crx_zip_offset(data: &[u8]) -> Result<usize, String> {
    // CRX3: "Cr24" + versi u32le(3) + panjang header u32le + header protobuf,
    // sesudah itu zip biasa. CRX2: versi 2 + panjang public key + panjang
    // signature, lalu zip.
    if data.len() > 16 && &data[0..4] == b"Cr24" {
        let u32le = |i: usize| u32::from_le_bytes([data[i], data[i+1], data[i+2], data[i+3]]) as usize;
        let offset = match u32le(4) {
            3 => 12usize.checked_add(u32le(8)),
            2 => 16usize.checked_add(u32le(8)).and_then(|v| v.checked_add(u32le(12))),
            _ => None,
        };
        if let Some(off) = offset {
            if off + 4 <= data.len() && &data[off..off+4] == b"PK\x03\x04" {
                return Ok(off);
            }
        }
    }
    // Cadangan: cari awal zip pertama.
    data.windows(4)
        .position(|w| w == b"PK\x03\x04")
        .ok_or_else(|| "file dari Google bukan extension yang valid.".to_string())
}

fn install_extension_blocking(app: &AppHandle, input: &str) -> Result<ExtensionInfo, String> {
    let id = extract_extension_id(input).ok_or(
        "link/ID tidak dikenali. tempel link Chrome Web Store atau ID extension (32 huruf).",
    )?;
    let dir = extensions_dir(app).ok_or("folder extensions tidak ketemu")?;
    let data = download_crx(app, &id)?;
    let offset = crx_zip_offset(&data)?;
    let mut arsip = zip::ZipArchive::new(std::io::Cursor::new(&data[offset..]))
        .map_err(|_| "isi extension tidak bisa dibaca (arsip rusak).".to_string())?;

    let tmp = dir.join(format!(".tmp-{id}"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| format!("gagal bikin folder sementara: {e}"))?;
    let hasil = (|| -> Result<ExtensionInfo, String> {
        const MAKS_TOTAL: u64 = 256 * 1024 * 1024;
        let mut total: u64 = 0;
        for i in 0..arsip.len() {
            let mut file = arsip.by_index(i)
                .map_err(|_| "isi extension tidak bisa dibaca (arsip rusak).".to_string())?;
            // enclosed_name menolak path traversal (zip slip).
            let Some(rel) = file.enclosed_name() else { continue };
            let tujuan = tmp.join(rel);
            if file.is_dir() {
                let _ = std::fs::create_dir_all(&tujuan);
                continue;
            }
            total += file.size();
            if total > MAKS_TOTAL {
                return Err("isi extension kegedean, tidak dipasang.".into());
            }
            if let Some(parent) = tujuan.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("gagal menulis file extension: {e}"))?;
            }
            let mut out = std::fs::File::create(&tujuan)
                .map_err(|e| format!("gagal menulis file extension: {e}"))?;
            std::io::copy(&mut file, &mut out)
                .map_err(|e| format!("gagal menulis file extension: {e}"))?;
        }
        let manifest_teks = std::fs::read_to_string(tmp.join("manifest.json"))
            .map_err(|_| "extension tidak valid: manifest.json tidak ada.".to_string())?;
        let manifest: serde_json::Value = serde_json::from_str(&manifest_teks)
            .map_err(|_| "extension tidak valid: manifest.json rusak.".to_string())?;
        let mut name = id.clone();
        if let Some(n) = manifest.get("name").and_then(|v| v.as_str()) {
            if !n.starts_with("__MSG_") { name = n.to_string(); }
        }
        let version = manifest.get("version").and_then(|v| v.as_str())
            .unwrap_or("").to_string();
        // Ganti folder lama (update) dengan yang baru.
        let tujuan_akhir = dir.join(&id);
        let _ = std::fs::remove_dir_all(&tujuan_akhir);
        std::fs::rename(&tmp, &tujuan_akhir)
            .map_err(|e| format!("gagal memasang extension: {e}"))?;
        Ok(ExtensionInfo { name, version, folder: id.clone() })
    })();
    if hasil.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    hasil
}

#[tauri::command]
async fn extensions_install(app: AppHandle, input: String) -> Result<ExtensionInfo, String> {
    // Satu pemasangan dalam satu waktu. Klik berulang pas unduhan lambat
    // dulu bikin dua proses nulis folder .tmp yang sama dan saling
    // menghapus — kelihatannya kayak unduhan putus terus.
    static SEDANG_PASANG: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    if SEDANG_PASANG
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        )
        .is_err()
    {
        return Err("lagi memasang extension lain, tunggu sampai selesai dulu.".into());
    }
    let hasil = tauri::async_runtime::spawn_blocking(move || {
        install_extension_blocking(&app, &input)
    })
    .await
    .map_err(|_| "proses pemasangan gagal, coba lagi.".to_string())
    .and_then(|r| r);
    SEDANG_PASANG.store(false, std::sync::atomic::Ordering::SeqCst);
    hasil
}

#[tauri::command]
fn extensions_open_folder(app: AppHandle) -> Result<String, String> {
    let dir = extensions_dir(&app).ok_or("folder extensions tidak ketemu")?;
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(&dir).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
    Ok(dir.to_string_lossy().to_string())
}

// ---------- normalisasi alamat: URL atau kata kunci pencarian ----------

/// Halaman internal arus:// yang dirender start.html di webview tab.
fn is_internal_url(url: &str) -> bool {
    matches!(
        url,
        "arus://home"
            | "arus://customize"
            | "arus://extensions"
            | "arus://history"
            | "arus://downloads"
            | "arus://private"
            | "arus://settings"
    )
}

fn normalize_input(input: &str) -> String {
    let teks = input.trim();
    if teks.is_empty() || teks == "arus://home" {
        return "arus://home".into();
    }
    if is_internal_url(teks) {
        return teks.into();
    }
    if teks.starts_with("http://") || teks.starts_with("https://") {
        return teks.into();
    }
    if !teks.contains(char::is_whitespace) && teks.contains('.') {
        return format!("https://{teks}");
    }
    format!("https://www.google.com/search?q={}", urlencoding(teks))
}

fn urlencoding(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// ---------- state tab (desktop: multi-webview) ----------

#[derive(Clone, Serialize)]
struct TabInfo {
    id: u64,
    title: String,
    url: String,
    active: bool,
    sleeping: bool,
    /// Tab privat/ember (incognito, berumur terbatas).
    private: bool,
    /// Sisa umur tab privat dalam detik; 0 buat tab biasa.
    private_left_secs: u64,
}

#[cfg(desktop)]
struct Tab {
    id: u64,
    url: String,
    title: String,
    sleeping: bool,
    last_active: std::time::Instant,
    private: bool,
    /// Kapan tab privat menutup sendiri; None buat tab biasa.
    private_until: Option<std::time::Instant>,
}

#[cfg(desktop)]
#[derive(Default)]
struct Tabs {
    list: Vec<Tab>,
    active: u64,
    next_id: u64,
}

/// Konfigurasi layout yang dipakai geometry(): dicache di AppState biar
/// resize jendela tidak baca settings.json tiap event. Diperbarui
/// settings_set dan saat startup.
#[cfg(desktop)]
#[derive(Clone, Copy)]
struct LayoutCfg {
    sidebar: bool,
    sidebar_width: f64,
    sidebar_hidden: bool,
}

#[cfg(desktop)]
impl LayoutCfg {
    fn from_settings(s: &Settings) -> Self {
        LayoutCfg {
            sidebar: s.tab_mode == "sidebar",
            sidebar_width: s.sidebar_width.clamp(160, 360) as f64,
            sidebar_hidden: s.sidebar_hidden,
        }
    }
}

#[cfg(desktop)]
impl Default for LayoutCfg {
    fn default() -> Self {
        LayoutCfg {
            sidebar: false,
            sidebar_width: 232.0,
            sidebar_hidden: false,
        }
    }
}

#[cfg(desktop)]
struct AppState {
    tabs: Mutex<Tabs>,
    layout: Mutex<LayoutCfg>,
}

/// Geometri webview untuk ukuran jendela logis (w, h).
/// Balikan: (x tab, lebar tab, lebar strip UI, tinggi strip UI).
/// Tab selalu mulai di y=UI_HEIGHT: di mode sidebar baris atas strip
/// (drag + tombol jendela) + toolbar + bookmark bar tetap 118px di atas
/// area konten, sidebar menempati kolom kiri setinggi jendela.
/// Mode atas persis seperti sebelum ada sidebar: strip full-width
/// setinggi UI_HEIGHT, tab di bawahnya full-width.
/// Mode sidebar: strip UI sebesar jendela penuh (bentuk L yang terlihat:
/// sidebar kiri + bar atas), webview tab digeser x selebar sidebar dan
/// menutupi sisanya. Sidebar sembunyi = lebar efektif 0.
#[cfg(desktop)]
fn geometry(app: &AppHandle, w: f64, h: f64) -> (f64, f64, f64, f64) {
    let cfg = app
        .try_state::<AppState>()
        .map(|state| *state.layout.lock().unwrap())
        .unwrap_or_default();
    if cfg.sidebar {
        let x = if cfg.sidebar_hidden {
            0.0
        } else {
            cfg.sidebar_width
        };
        (x, (w - x).max(50.0), w, h)
    } else {
        (0.0, w, w, UI_HEIGHT)
    }
}

#[cfg(desktop)]
fn snapshot(tabs: &Tabs) -> Vec<TabInfo> {
    tabs.list
        .iter()
        .map(|t| TabInfo {
            id: t.id,
            title: t.title.clone(),
            url: t.url.clone(),
            active: t.id == tabs.active,
            sleeping: t.sleeping,
            private: t.private,
            private_left_secs: t
                .private_until
                .map(|until| {
                    until
                        .saturating_duration_since(std::time::Instant::now())
                        .as_secs()
                })
                .unwrap_or(0),
        })
        .collect()
}

#[cfg(desktop)]
fn emit_state(app: &AppHandle) {
    use tauri::Emitter;
    if let Some(state) = app.try_state::<AppState>() {
        let tabs = state.tabs.lock().unwrap();
        let _ = app.emit("arus-state", snapshot(&tabs));
    }
}

#[cfg(desktop)]
fn tab_label(id: u64) -> String {
    format!("tab-{id}")
}

#[cfg(desktop)]
fn title_from_url(url: &str) -> String {
    match url {
        "arus://extensions" => return "extension".into(),
        "arus://history" => return "riwayat".into(),
        "arus://downloads" => return "unduhan".into(),
        "arus://private" => return "tab privat".into(),
        "arus://settings" => return "pengaturan".into(),
        "arus://home" | "arus://customize" => return "tab baru".into(),
        _ => {}
    }
    let host = url
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or(url)
        .trim_start_matches("www.");
    if host.is_empty() {
        "tab".into()
    } else {
        host.to_string()
    }
}

// ---------- session restore ----------
// URL tab non-privat disimpan ke session.json tiap berubah. Tab privat
// dan halaman pilihan durasi (arus://private) tidak pernah masuk sesi.

#[cfg(desktop)]
#[derive(Default, Serialize, Deserialize)]
struct Session {
    #[serde(default)]
    urls: Vec<String>,
    #[serde(default)]
    active: usize,
}

#[cfg(desktop)]
fn save_session(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let session = {
        let tabs = state.tabs.lock().unwrap();
        let mut urls = Vec::new();
        let mut active = 0usize;
        for t in tabs.list.iter() {
            if t.private || t.url == "arus://private" {
                continue;
            }
            if t.id == tabs.active {
                active = urls.len();
            }
            urls.push(t.url.clone());
        }
        if urls.is_empty() {
            return;
        }
        if active >= urls.len() {
            active = urls.len() - 1;
        }
        Session { urls, active }
    };
    if let Some(p) = data_file(app, "session.json") {
        if let Ok(text) = serde_json::to_string_pretty(&session) {
            let _ = std::fs::write(p, text);
        }
    }
}

#[cfg(desktop)]
fn load_session(app: &AppHandle) -> Option<Session> {
    let mut session: Session = data_file(app, "session.json")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())?;
    session.urls.retain(|u| {
        u != "arus://private"
            && (is_internal_url(u) || u.starts_with("http://") || u.starts_with("https://"))
    });
    session.urls.truncate(50);
    if session.urls.is_empty() {
        return None;
    }
    if session.active >= session.urls.len() {
        session.active = session.urls.len() - 1;
    }
    Some(session)
}

/// Nama file unduhan yang aman + unik di folder tujuan: kalau bentrok,
/// ditambah " (1)", " (2)", dan seterusnya sebelum ekstensi. Dipakai
/// download manager (desktop) dan ekspor bookmark (semua platform).
fn unique_download_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let bersih: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if (c as u32) < 32 => '_',
            c => c,
        })
        .collect();
    let bersih = bersih.trim().trim_matches('.');
    let bersih = if bersih.is_empty() { "unduhan" } else { bersih };
    let kandidat = dir.join(bersih);
    if !kandidat.exists() {
        return kandidat;
    }
    let (stem, ext) = match bersih.rfind('.') {
        Some(i) if i > 0 => (&bersih[..i], &bersih[i..]),
        _ => (bersih, ""),
    };
    for n in 1..1000 {
        let kandidat = dir.join(format!("{stem} ({n}){ext}"));
        if !kandidat.exists() {
            return kandidat;
        }
    }
    dir.join(format!("{stem}-{}{ext}", unix_now()))
}

/// Folder profil terpisah per tab privat. WAJIB terpisah: webview tab
/// biasa dibuat dengan browser_extensions_enabled (opsi environment
/// WebView2), sedangkan tab privat tanpa extension. Environment
/// WebView2 yang sama (folder data sama) tapi opsi berbeda ditolak
/// WebView2 -> pembuatan webview gagal / layar putih. Profil terpisah
/// = environment sendiri, incognito jalan, cookie/storage benar-benar
/// tidak nyampur dengan tab biasa.
#[cfg(desktop)]
fn private_profile_dir(app: &AppHandle, id: u64) -> Option<std::path::PathBuf> {
    let dir = app
        .path()
        .app_data_dir()
        .ok()?
        .join(format!("private-profile-{id}"));
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

/// Hapus folder profil tab privat setelah webview-nya tutup (file
/// masih dikunci WebView2 sesaat, jadi tunggu di thread latar).
#[cfg(desktop)]
fn cleanup_private_profile(app: &AppHandle, id: u64) {
    if let Ok(base) = app.path().app_data_dir() {
        let dir = base.join(format!("private-profile-{id}"));
        std::thread::spawn(move || {
            for _ in 0..10 {
                std::thread::sleep(std::time::Duration::from_millis(700));
                if std::fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
                    break;
                }
            }
        });
    }
}

/// Ubah error mentah Tauri/WebView2 ("runtime error: WebView2 error:
/// ...") jadi pesan Indonesia yang jelas, detail aslinya tetap
/// disertakan singkat biar bisa difoto/dilaporkan.
#[cfg(desktop)]
fn ramah_webview_error(e: &str) -> String {
    let detail = e
        .trim()
        .strip_prefix("runtime error:")
        .map(|d| d.trim())
        .unwrap_or(e.trim());
    let rendah = detail.to_lowercase();
    let sebab = if rendah.contains("webview2") {
        "mesin webview2 menolak membuat tab ini"
    } else if rendah.contains("already exists") {
        "tab dengan nama yang sama masih ada"
    } else {
        "tab gagal dibuat"
    };
    format!("{sebab} (detail: {detail})")
}

#[cfg(desktop)]
fn tab_is_private(app: &AppHandle, id: u64) -> bool {
    app.try_state::<AppState>()
        .map(|state| {
            state
                .tabs
                .lock()
                .unwrap()
                .list
                .iter()
                .any(|t| t.id == id && t.private)
        })
        .unwrap_or(false)
}

/// Bikin child webview buat satu tab. Tab privat dicoba incognito
/// dulu; kalau WebView2 menolak (environment bentrok), dicoba ulang
/// sekali dengan profil terpisah tanpa incognito: cookie/storage
/// tetap tidak nyampur tab biasa dan folder profil tetap dihapus
/// saat tab tutup, jadi tab ember tetap jalan, bukan error.
#[cfg(desktop)]
fn spawn_tab_webview(app: &AppHandle, id: u64, url: &str) -> Result<(), String> {
    match spawn_tab_webview_mode(app, id, url, true) {
        Ok(()) => Ok(()),
        Err(e) if tab_is_private(app, id) => {
            spawn_tab_webview_mode(app, id, url, false).map_err(|_| e)
        }
        Err(e) => Err(e),
    }
}

/// Bikin child webview buat satu tab di bawah strip UI.
/// `pakai_incognito` hanya berpengaruh di tab privat.
#[cfg(desktop)]
fn spawn_tab_webview_mode(
    app: &AppHandle,
    id: u64,
    url: &str,
    pakai_incognito: bool,
) -> Result<(), String> {
    use tauri::{LogicalPosition, LogicalSize, WebviewBuilder, WebviewUrl};
    let window = app.get_window("main").ok_or("jendela utama tidak ada")?;
    let size = window.inner_size().map_err(|e| e.to_string())?;
    let scale = window.scale_factor().unwrap_or(1.0);
    let win_w = size.width as f64 / scale;
    let win_h = size.height as f64 / scale;
    let (tab_x, w, _, _) = geometry(app, win_w, win_h);
    let h = (win_h - UI_HEIGHT).max(50.0);
    // Tab privat/ember: webview incognito (WebView2 InPrivate).
    let private = app
        .try_state::<AppState>()
        .map(|state| {
            state
                .tabs
                .lock()
                .unwrap()
                .list
                .iter()
                .any(|t| t.id == id && t.private)
        })
        .unwrap_or(false);
    let is_internal = is_internal_url(url);
    let target = match url {
        "arus://extensions" => WebviewUrl::App("start.html?extensions=1".into()),
        "arus://customize" => WebviewUrl::App("start.html?customize=1".into()),
        "arus://history" => WebviewUrl::App("start.html?history=1".into()),
        "arus://downloads" => WebviewUrl::App("start.html?downloads=1".into()),
        "arus://private" => WebviewUrl::App("start.html?private=1".into()),
        "arus://settings" => WebviewUrl::App("start.html?settings=1".into()),
        "arus://home" => WebviewUrl::App("start.html".into()),
        _ => WebviewUrl::External(url.parse().map_err(|_| "url tidak valid".to_string())?),
    };
    let mut builder = WebviewBuilder::new(tab_label(id), target);
    if private {
        if pakai_incognito {
            builder = builder.incognito(true);
        }
        if let Some(dir) = private_profile_dir(app, id) {
            builder = builder.data_directory(dir);
        }
    } else if let Some(dir) = extensions_dir(app) {
        // Extension Chrome unpacked dari folder extensions di app data.
        // Semua webview non-privat harus konsisten, environment
        // WebView2-nya sama. Di tab privat extension sengaja mati,
        // kayak mode incognito Chrome pada umumnya.
        builder = builder
            .browser_extensions_enabled(true)
            .extensions_path(dir);
    }
    // Download manager: semua unduhan tab masuk folder Downloads user,
    // nama unik kalau bentrok, dicatat ke downloads.json, dan strip UI
    // dikabari lewat event buat toast selesai/gagal.
    {
        let app_dl = app.clone();
        builder = builder.on_download(move |_webview, event| {
            use tauri::webview::DownloadEvent;
            use tauri::Emitter;
            match event {
                DownloadEvent::Requested { url, destination } => {
                    let dir = match app_dl.path().download_dir() {
                        Ok(d) => d,
                        Err(_) => return false,
                    };
                    let _ = std::fs::create_dir_all(&dir);
                    let nama_awal = destination
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .filter(|n| !n.trim().is_empty())
                        .or_else(|| {
                            url.path_segments()
                                .and_then(|mut s| s.next_back())
                                .filter(|s| !s.is_empty())
                                .map(|s| s.to_string())
                        })
                        .unwrap_or_else(|| "unduhan".into());
                    let tujuan = unique_download_path(&dir, &nama_awal);
                    let name = tujuan
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| nama_awal.clone());
                    record_download(
                        &app_dl,
                        DownloadEntry {
                            name,
                            url: url.to_string(),
                            path: tujuan.to_string_lossy().to_string(),
                            status: "jalan".into(),
                            ts: unix_now(),
                        },
                    );
                    *destination = tujuan;
                    true
                }
                DownloadEvent::Finished { url, path, success } => {
                    let name = path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "unduhan".into());
                    finish_download(&app_dl, &url.to_string(), path.as_deref(), success);
                    let _ = app_dl.emit(
                        "arus-download",
                        serde_json::json!({
                            "name": name,
                            "status": if success { "selesai" } else { "gagal" },
                        }),
                    );
                    true
                }
                // DownloadEvent #[non_exhaustive]: varian masa depan
                // dibiarkan jalan.
                _ => true,
            }
        });
    }
    if is_internal {
        // Halaman awal tidak punya akses IPC; pengaturan disuntikkan di sini,
        // perubahan dari panelnya lewat localStorage origin yang sama.
        // Riwayat/unduhan cuma disuntikkan ke halamannya masing-masing.
        let json = serde_json::to_string(&sanitize_settings(load_settings(app)))
            .unwrap_or_else(|_| "{}".into())
            .replace("</", "<\\/");
        let ext_json = if private {
            "[]".to_string()
        } else {
            serde_json::to_string(&list_extensions(app))
                .unwrap_or_else(|_| "[]".into())
                .replace("</", "<\\/")
        };
        let mut script =
            format!("window.__ARUS_SETTINGS__ = {json}; window.__ARUS_EXTENSIONS__ = {ext_json};");
        if url == "arus://history" {
            let history_json = serde_json::to_string(&load_history(app))
                .unwrap_or_else(|_| "[]".into())
                .replace("</", "<\\/");
            script.push_str(&format!(" window.__ARUS_HISTORY__ = {history_json};"));
        }
        if url == "arus://downloads" {
            let downloads_json = serde_json::to_string(&load_downloads(app))
                .unwrap_or_else(|_| "[]".into())
                .replace("</", "<\\/");
            script.push_str(&format!(" window.__ARUS_DOWNLOADS__ = {downloads_json};"));
        }
        builder = builder.initialization_script(script);
    } else if load_settings(app).adblock {
        // Pemblokiran iklan/tracker level halaman; berlaku tab baru
        // (tab yang sudah jalan mempertahankan script saat dibuat).
        builder = builder.initialization_script(adblock_script());
    }
    window
        .add_child(
            builder,
            LogicalPosition::new(tab_x, UI_HEIGHT),
            LogicalSize::new(w, h),
        )
        .map_err(|e| ramah_webview_error(&e.to_string()))?;
    Ok(())
}

/// Tampilkan tab aktif saja, sembunyikan sisanya, sesuaikan ukuran.
#[cfg(desktop)]
fn layout_tabs(app: &AppHandle) {
    use tauri::{LogicalPosition, LogicalSize};
    let Some(window) = app.get_window("main") else { return };
    let Ok(size) = window.inner_size() else { return };
    let scale = window.scale_factor().unwrap_or(1.0);
    let win_w = size.width as f64 / scale;
    let win_h = size.height as f64 / scale;
    let (tab_x, w, ui_w, ui_h) = geometry(app, win_w, win_h);
    let h = (win_h - UI_HEIGHT).max(50.0);
    let Some(state) = app.try_state::<AppState>() else { return };
    let tabs = state.tabs.lock().unwrap();
    for t in &tabs.list {
        if let Some(wv) = app.get_webview(&tab_label(t.id)) {
            let _ = wv.set_position(LogicalPosition::new(tab_x, UI_HEIGHT));
            let _ = wv.set_size(LogicalSize::new(w, h));
            if t.id == tabs.active {
                let _ = wv.show();
            } else {
                let _ = wv.hide();
            }
        }
    }
    if let Some(ui) = app.get_webview("ui") {
        let _ = ui.set_position(LogicalPosition::new(0.0, 0.0));
        let _ = ui.set_size(LogicalSize::new(ui_w, ui_h));
    }
}

#[cfg(desktop)]
fn current_snapshot(app: &AppHandle) -> Vec<TabInfo> {
    let state = app.state::<AppState>();
    let tabs = state.tabs.lock().unwrap();
    snapshot(&tabs)
}

/// Bikin tab baru dan jadikan aktif. Tab privat berumur `private_minutes`
/// menit lalu menutup sendiri (watchdog), tidak masuk riwayat/sesi, dan
/// tidak ditidurkan tab-sleeping.
#[cfg(desktop)]
fn create_tab(
    app: &AppHandle,
    url: &str,
    private: bool,
    private_minutes: Option<u64>,
) -> Result<u64, String> {
    let id = {
        let state = app.state::<AppState>();
        let mut tabs = state.tabs.lock().unwrap();
        tabs.next_id += 1;
        let id = tabs.next_id;
        tabs.list.push(Tab {
            id,
            title: title_from_url(url),
            url: url.to_string(),
            sleeping: false,
            last_active: std::time::Instant::now(),
            private,
            private_until: private_minutes.map(|m| {
                std::time::Instant::now() + std::time::Duration::from_secs(m * 60)
            }),
        });
        tabs.active = id;
        id
    };
    if let Err(e) = spawn_tab_webview(app, id, url) {
        // Gagal bikin webview: jangan tinggalkan tab hantu layar putih.
        let state = app.state::<AppState>();
        let mut tabs = state.tabs.lock().unwrap();
        tabs.list.retain(|t| t.id != id);
        if tabs.active == id {
            tabs.active = tabs.list.last().map(|t| t.id).unwrap_or(0);
        }
        drop(tabs);
        if private {
            cleanup_private_profile(app, id);
        }
        layout_tabs(app);
        emit_state(app);
        return Err(if private {
            format!("tab privat gagal dibuat ({e}). coba lagi, atau tutup tab privat lain dulu")
        } else {
            e
        });
    }
    layout_tabs(app);
    emit_state(app);
    save_session(app);
    Ok(id)
}

/// Tutup tab; kalau habis, buka tab awal baru biar jendela tidak kosong.
#[cfg(desktop)]
fn close_tab_internal(app: &AppHandle, id: u64) {
    let was_private = app
        .try_state::<AppState>()
        .map(|state| {
            state
                .tabs
                .lock()
                .unwrap()
                .list
                .iter()
                .any(|t| t.id == id && t.private)
        })
        .unwrap_or(false);
    if let Some(wv) = app.get_webview(&tab_label(id)) {
        let _ = wv.close();
    }
    if was_private {
        cleanup_private_profile(app, id);
    }
    let empty = {
        let state = app.state::<AppState>();
        let mut tabs = state.tabs.lock().unwrap();
        tabs.list.retain(|t| t.id != id);
        if tabs.active == id {
            tabs.active = tabs.list.last().map(|t| t.id).unwrap_or(0);
        }
        tabs.list.is_empty()
    };
    if empty {
        let _ = create_tab(app, "arus://home", false, None);
        return;
    }
    layout_tabs(app);
    emit_state(app);
    save_session(app);
}

#[cfg(desktop)]
#[tauri::command]
async fn tab_new(app: AppHandle, input: Option<String>) -> Result<Vec<TabInfo>, String> {
    let url = normalize_input(input.as_deref().unwrap_or(""));
    create_tab(&app, &url, false, None)?;
    record_history(&app, &url);
    Ok(current_snapshot(&app))
}

/// Tab privat/ember: durasi pilihan 5/15/30/60 menit dari halaman
/// arus://private. Di luar pilihan itu dianggap 15 menit.
#[cfg(desktop)]
#[tauri::command]
async fn tab_new_private(app: AppHandle, minutes: u64) -> Result<Vec<TabInfo>, String> {
    let minutes = match minutes {
        5 | 15 | 30 | 60 => minutes,
        _ => 15,
    };
    create_tab(&app, "arus://home", true, Some(minutes))?;
    Ok(current_snapshot(&app))
}

#[cfg(desktop)]
#[tauri::command]
async fn tab_activate(app: AppHandle, id: u64) -> Result<Vec<TabInfo>, String> {
    let wake_url = {
        let state = app.state::<AppState>();
        let mut tabs = state.tabs.lock().unwrap();
        let mut wake = None;
        for t in tabs.list.iter_mut() {
            if t.id == id {
                t.last_active = std::time::Instant::now();
                if t.sleeping {
                    t.sleeping = false;
                    wake = Some(t.url.clone());
                }
            }
        }
        tabs.active = id;
        wake
    };
    if let Some(url) = wake_url {
        // Tab tidur dibangunkan: webview dibuat ulang dari URL tersimpan.
        spawn_tab_webview(&app, id, &url)?;
    }
    layout_tabs(&app);
    emit_state(&app);
    save_session(&app);
    Ok(current_snapshot(&app))
}

#[cfg(desktop)]
#[tauri::command]
async fn tab_close(app: AppHandle, id: u64) -> Result<Vec<TabInfo>, String> {
    close_tab_internal(&app, id);
    Ok(current_snapshot(&app))
}

#[cfg(desktop)]
#[tauri::command]
async fn tab_navigate(app: AppHandle, input: String) -> Result<Vec<TabInfo>, String> {
    let url = normalize_input(&input);
    let (id, private) = {
        let state = app.state::<AppState>();
        let mut tabs = state.tabs.lock().unwrap();
        let active = tabs.active;
        let mut private = false;
        for t in tabs.list.iter_mut() {
            if t.id == active {
                t.url = url.clone();
                t.title = title_from_url(&url);
                t.sleeping = false;
                t.last_active = std::time::Instant::now();
                private = t.private;
            }
        }
        (active, private)
    };
    if is_internal_url(&url) {
        if let Some(wv) = app.get_webview(&tab_label(id)) {
            let _ = wv.close();
        }
        spawn_tab_webview(&app, id, &url)?;
    } else if let Some(wv) = app.get_webview(&tab_label(id)) {
        let parsed: tauri::Url = url.parse().map_err(|_| "url tidak valid".to_string())?;
        wv.navigate(parsed).map_err(|e| e.to_string())?;
    } else {
        spawn_tab_webview(&app, id, &url)?;
    }
    layout_tabs(&app);
    emit_state(&app);
    save_session(&app);
    if !private {
        record_history(&app, &url);
    }
    Ok(current_snapshot(&app))
}

#[cfg(desktop)]
fn eval_active(app: &AppHandle, script: &str) {
    let state = app.state::<AppState>();
    let active = state.tabs.lock().unwrap().active;
    if let Some(wv) = app.get_webview(&tab_label(active)) {
        let _ = wv.eval(script);
    }
}

#[cfg(desktop)]
#[tauri::command]
fn tab_back(app: AppHandle) {
    eval_active(&app, "history.back()");
}

#[cfg(desktop)]
#[tauri::command]
fn tab_forward(app: AppHandle) {
    eval_active(&app, "history.forward()");
}

#[cfg(desktop)]
#[tauri::command]
fn tab_reload(app: AppHandle) {
    eval_active(&app, "location.reload()");
}

#[cfg(desktop)]
#[tauri::command]
fn tab_list(app: AppHandle) -> Vec<TabInfo> {
    current_snapshot(&app)
}

/// Thread latar: sinkronkan URL tab dari webview-nya, dan tidurkan tab
/// tidak aktif yang sudah lama diam (webview ditutup, URL tetap disimpan).
#[cfg(desktop)]
fn start_watchdog(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(700));
        let mut changed = false;
        let mut session_dirty = false;
        let mut to_sleep: Vec<u64> = Vec::new();
        let mut expired: Vec<u64> = Vec::new();
        let mut visited: Vec<String> = Vec::new();
        let mut ada_privat = false;
        {
            let Some(state) = app.try_state::<AppState>() else { continue };
            let mut tabs = state.tabs.lock().unwrap();
            let active = tabs.active;
            for t in tabs.list.iter_mut() {
                if t.private {
                    ada_privat = true;
                    if let Some(until) = t.private_until {
                        if until <= std::time::Instant::now() {
                            expired.push(t.id);
                            continue;
                        }
                    }
                }
                if t.sleeping {
                    continue;
                }
                if let Some(wv) = app.get_webview(&tab_label(t.id)) {
                    if let Ok(current) = wv.url() {
                        let s = current.to_string();
                        // Halaman internal lokal dilaporkan sebagai
                        // route arus://-nya, dibedakan dari query start.html.
                        let shown = if s.contains("start.html") {
                            if s.contains("extensions=1") {
                                "arus://extensions".to_string()
                            } else if s.contains("customize=1") {
                                "arus://customize".to_string()
                            } else if s.contains("history=1") {
                                "arus://history".to_string()
                            } else if s.contains("downloads=1") {
                                "arus://downloads".to_string()
                            } else if s.contains("private=1") {
                                "arus://private".to_string()
                            } else if s.contains("settings=1") {
                                "arus://settings".to_string()
                            } else {
                                "arus://home".to_string()
                            }
                        } else {
                            s
                        };
                        if shown != t.url {
                            t.url = shown;
                            t.title = title_from_url(&t.url);
                            changed = true;
                            if !t.private {
                                session_dirty = true;
                                visited.push(t.url.clone());
                            }
                        }
                    }
                }
                // Tab privat tidak ditidurkan: umurnya terbatas dan
                // webview incognito-nya harus tetap hidup sampai habis.
                if !t.private
                    && t.id != active
                    && t.last_active.elapsed().as_secs() >= sleep_after_secs()
                {
                    t.sleeping = true;
                    to_sleep.push(t.id);
                    changed = true;
                }
            }
        }
        for id in to_sleep {
            if let Some(wv) = app.get_webview(&tab_label(id)) {
                let _ = wv.close(); // unload: RAM webview dibebaskan
            }
        }
        // Tab privat yang umurnya habis menutup sendiri.
        for id in expired {
            close_tab_internal(&app, id);
            changed = true;
        }
        for url in visited {
            record_history(&app, &url);
        }
        if session_dirty {
            save_session(&app);
        }
        // Ada tab privat: kirim state tiap putaran biar hitung mundur
        // mm:ss di tab strip jalan.
        if changed || ada_privat {
            emit_state(&app);
        }
    });
}

// ---------- versi mobile: satu webview (multi-webview belum didukung) ----------

#[cfg(mobile)]
#[tauri::command]
async fn tab_new(_app: AppHandle, _input: Option<String>) -> Result<Vec<TabInfo>, String> {
    Ok(vec![])
}
#[cfg(mobile)]
#[tauri::command]
async fn tab_new_private(_app: AppHandle, _minutes: u64) -> Result<Vec<TabInfo>, String> {
    Ok(vec![])
}
#[cfg(mobile)]
#[tauri::command]
async fn tab_activate(_app: AppHandle, _id: u64) -> Result<Vec<TabInfo>, String> {
    Ok(vec![])
}
#[cfg(mobile)]
#[tauri::command]
async fn tab_close(_app: AppHandle, _id: u64) -> Result<Vec<TabInfo>, String> {
    Ok(vec![])
}
#[cfg(mobile)]
#[tauri::command]
async fn tab_navigate(_app: AppHandle, _input: String) -> Result<Vec<TabInfo>, String> {
    Ok(vec![])
}
#[cfg(mobile)]
#[tauri::command]
fn tab_back(_app: AppHandle) {}
#[cfg(mobile)]
#[tauri::command]
fn tab_forward(_app: AppHandle) {}
#[cfg(mobile)]
#[tauri::command]
fn tab_reload(_app: AppHandle) {}
#[cfg(mobile)]
#[tauri::command]
fn tab_list(_app: AppHandle) -> Vec<TabInfo> {
    vec![]
}

// ---------- argumen WebView2 hemat memori (Windows) ----------

/// Template DoH dari settings.json, dibaca langsung dari file karena
/// fungsi ini jalan sebelum ada AppHandle. Folder data Tauri di Windows:
/// %APPDATA%\<identifier>\settings.json (identifier dari tauri.conf.json).
#[cfg(target_os = "windows")]
fn dns_template_from_settings_file() -> Option<&'static str> {
    let appdata = std::env::var_os("APPDATA")?;
    let path = std::path::PathBuf::from(appdata)
        .join("id.epep32.arus")
        .join("settings.json");
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    match value.get("dns_provider").and_then(|v| v.as_str()) {
        Some("cloudflare") => Some("https://cloudflare-dns.com/dns-query"),
        Some("google") => Some("https://dns.google/dns-query"),
        Some("quad9") => Some("https://dns.quad9.net/dns-query"),
        Some("adguard") => Some("https://dns.adguard-dns.com/dns-query"),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
fn apply_webview2_args() {
    // Hanya set kalau user belum mengatur sendiri lewat env. Kalau env
    // sudah diset user, jangan utak-atik sama sekali (termasuk DoH).
    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        let mut args = concat!(
            "--disable-background-networking ",
            "--disable-sync ",
            "--disable-component-update ",
            "--disable-domain-reliability ",
            "--disable-features=Translate,MediaRouter,OptimizationHints,",
            "AutofillServerCommunication,CertificateTransparencyComponentUpdater ",
            "--no-first-run ",
            "--disk-cache-size=67108864 ",
            "--media-cache-size=33554432 ",
            "--renderer-process-limit=4 ",
            "--js-flags=--max-old-space-size=512"
        )
        .to_string();
        // DNS terenkripsi (DoH) pilihan user di panel sesuaikan.
        // Berlaku sejak Arus dibuka, makanya ganti pilihan butuh restart.
        if let Some(template) = dns_template_from_settings_file() {
            args.push_str(&format!(
                " --dns-over-https-mode=secure --dns-over-https-templates={template}"
            ));
        }
        std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", args);
    }
}

// ---------- buka URL dari luar: argumen CLI (desktop) ----------
// Jembatan buat aplikasi lain (misal KursorinAI) dan terminal:
//   arus https://contoh.com
//   arus --open https://contoh.com   (juga --open=https://...)
// Cuma http/https berhost valid yang dibuka; argumen lain diabaikan
// diam-diam biar pemanggil yang ngasih flag asing tidak bikin Arus
// gagal jalan. Android tidak pakai argumen proses, jadi desktop saja.
//
// Jujur soal batasnya: belum ada single-instance. Kalau Arus sudah
// jalan lalu dipanggil lagi, yang kebuka proses/jendela baru (tab
// sesi ikut terpulihkan di jendela itu), bukan tab baru di jendela
// lama. Single-instance butuh plugin/IPC antarproses; sengaja tidak
// ditambah sekarang biar tidak ada dependency baru yang berisiko.

/// URL dari luar yang aman dibuka: skema http/https (huruf besar/kecil
/// bebas), host tidak kosong dan masuk akal, tanpa spasi/kontrol.
#[cfg(desktop)]
fn valid_cli_url(teks: &str) -> bool {
    if teks.is_empty()
        || teks.len() > 8192
        || teks.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let lower = teks.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        &teks[teks.len() - r.len()..]
    } else if let Some(r) = lower.strip_prefix("http://") {
        &teks[teks.len() - r.len()..]
    } else {
        return false;
    };
    // Host = sebelum / ? # pertama; buang userinfo dan port buat dicek.
    let hostport = rest.split(['/', '?', '#']).next().unwrap_or("");
    let hostport = hostport.rsplit('@').next().unwrap_or("");
    let host = if let Some(akhir) = hostport.strip_prefix('[') {
        // IPv6 literal: [::1] atau [::1]:8080.
        match akhir.split(']').next() {
            Some(h) if akhir[h.len()..].starts_with(']') => h,
            _ => return false,
        }
    } else {
        hostport.split(':').next().unwrap_or("")
    };
    !host.is_empty()
        && host.chars().any(|c| c.is_ascii_alphanumeric())
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'))
        && !host.starts_with(['.', '-'])
        && !host.ends_with(['.', '-'])
}

/// Ambil URL yang diminta dibuka dari argumen proses (tanpa nama
/// program). Bentuk yang diterima: URL polos, `--open <url>`,
/// `--open=<url>`, dan URL setelah `--`. Sisanya diabaikan. Maksimal
/// 20 URL biar pemanggil iseng tidak membanjiri tab.
#[cfg(desktop)]
fn parse_cli_urls<I: Iterator<Item = String>>(args: I) -> Vec<String> {
    let mut urls = Vec::new();
    let mut iter = args.peekable();
    let mut setelah_strip = false;
    while let Some(arg) = iter.next() {
        if urls.len() >= 20 {
            break;
        }
        if setelah_strip {
            if valid_cli_url(&arg) {
                urls.push(arg);
            }
            continue;
        }
        match arg.as_str() {
            "--" => setelah_strip = true,
            "--open" => {
                if let Some(url) = iter.next() {
                    if valid_cli_url(&url) {
                        urls.push(url);
                    }
                }
            }
            _ => {
                if let Some(url) = arg.strip_prefix("--open=") {
                    if valid_cli_url(url) {
                        urls.push(url.to_string());
                    }
                } else if valid_cli_url(&arg) {
                    urls.push(arg);
                }
                // Argumen lain (flag asing, file lokal, skema selain
                // http/https) sengaja diabaikan dengan aman.
            }
        }
    }
    urls
}

#[cfg(desktop)]
fn cli_open_urls() -> Vec<String> {
    parse_cli_urls(std::env::args().skip(1))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "windows")]
    apply_webview2_args();

    let builder = tauri::Builder::default().invoke_handler(tauri::generate_handler![
        tab_new,
        tab_new_private,
        tab_activate,
        tab_close,
        tab_navigate,
        tab_back,
        tab_forward,
        tab_reload,
        tab_list,
        bookmark_list,
        bookmark_add,
        bookmark_remove,
        bookmark_import,
        bookmark_export,
        sync_status,
        sync_connect,
        sync_now,
        sync_disconnect,
        sync_google_login,
        update_check,
        update_install,
        theme_get,
        theme_set,
        settings_get,
        settings_set,
        extensions_list,
        extensions_install,
        extensions_open_folder,
        history_list,
        history_clear,
        downloads_list,
        downloads_open_folder
    ]);

    #[cfg(desktop)]
    let builder = builder
        .manage(AppState {
            tabs: Mutex::new(Tabs::default()),
            layout: Mutex::new(LayoutCfg::default()),
        })
        .setup(|app| {
            // Sinkron bookmark sekali pas mulai (kalau token terisi),
            // biar bookmark dari perangkat lain langsung masuk.
            maybe_auto_sync(app.handle());
            use tauri::{LogicalPosition, LogicalSize, WebviewBuilder, WebviewUrl, WindowBuilder};
            let window = WindowBuilder::new(app, "main")
                .title("Arus")
                .inner_size(1280.0, 820.0)
                .min_inner_size(480.0, 520.0)
                // Ala Chrome: tanpa title bar bawaan OS. Tab strip di strip
                // UI jadi bar paling atas, menyatu dengan tombol
                // minimize/maximize/close bikinan sendiri di index.html
                // (area kosongnya data-tauri-drag-region buat geser jendela).
                .decorations(false)
                .shadow(true)
                .build()?;
            // Strip UI di atas: tab, toolbar, bookmark bar.
            let mut ui_builder = WebviewBuilder::new("ui", WebviewUrl::App("index.html".into()));
            if let Some(dir) = extensions_dir(app.handle()) {
                ui_builder = ui_builder
                    .browser_extensions_enabled(true)
                    .extensions_path(dir);
            }
            window.add_child(
                ui_builder,
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(1280.0, UI_HEIGHT),
            )?;
            let handle = app.handle().clone();
            // Bersihkan profil tab privat sisa sesi/crash sebelumnya.
            if let Ok(base) = handle.path().app_data_dir() {
                if let Ok(entries) = std::fs::read_dir(&base) {
                    for e in entries.flatten() {
                        if e.file_name()
                            .to_string_lossy()
                            .starts_with("private-profile-")
                        {
                            let _ = std::fs::remove_dir_all(e.path());
                        }
                    }
                }
            }
            // Layout awal dari settings.json (mode sidebar dll) sebelum
            // tab pertama dibuat, biar geometrinya langsung benar.
            if let Some(state) = handle.try_state::<AppState>() {
                *state.layout.lock().unwrap() =
                    LayoutCfg::from_settings(&sanitize_settings(load_settings(&handle)));
            }
            // Session restore: pulihkan tab non-privat sesi sebelumnya.
            // Cuma tab aktif yang webview-nya dibuat; sisanya tidur
            // (sleeping) biar hemat RAM, dibangunkan pas diklik.
            // URL dari argumen CLI (arus https://... / --open) dibuka
            // sebagai tab tambahan setelah sesi pulih; tanpa sesi, URL
            // pertama langsung jadi tab pertama (setup pertama tetap
            // muncul nanti pas halaman awal dibuka).
            let mut cli_urls = cli_open_urls().into_iter();
            let mut first_dari_cli = false;
            let restored = if load_settings(&handle).restore_session {
                load_session(&handle)
            } else {
                None
            };
            let (first_id, first_url) = match restored {
                Some(session) => {
                    let state = handle.state::<AppState>();
                    let mut tabs = state.tabs.lock().unwrap();
                    let mut active_id = 1u64;
                    let mut active_url = "arus://home".to_string();
                    for (i, url) in session.urls.iter().enumerate() {
                        let id = (i + 1) as u64;
                        let is_active = i == session.active;
                        if is_active {
                            active_id = id;
                            active_url = url.clone();
                        }
                        tabs.list.push(Tab {
                            id,
                            title: title_from_url(url),
                            url: url.clone(),
                            sleeping: !is_active,
                            last_active: std::time::Instant::now(),
                            private: false,
                            private_until: None,
                        });
                    }
                    tabs.next_id = session.urls.len() as u64;
                    tabs.active = active_id;
                    (active_id, active_url)
                }
                None => {
                    // Tab pertama: URL CLI pertama kalau ada, selain
                    // itu halaman awal seperti biasa.
                    let first_url = match cli_urls.next() {
                        Some(url) => {
                            first_dari_cli = true;
                            url
                        }
                        None => "arus://home".to_string(),
                    };
                    let state = handle.state::<AppState>();
                    let mut tabs = state.tabs.lock().unwrap();
                    tabs.next_id = 1;
                    tabs.active = 1;
                    tabs.list.push(Tab {
                        id: 1,
                        title: title_from_url(&first_url),
                        url: first_url.clone(),
                        sleeping: false,
                        last_active: std::time::Instant::now(),
                        private: false,
                        private_until: None,
                    });
                    (1, first_url)
                }
            };
            spawn_tab_webview(&handle, first_id, &first_url)
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            if first_dari_cli {
                record_history(&handle, &first_url);
            }
            // Sisa URL CLI (atau semuanya, kalau sesi tadi terpulihkan)
            // jadi tab baru; yang terakhir yang aktif. Gagal bikin satu
            // tab tidak menggagalkan start.
            for url in cli_urls {
                if create_tab(&handle, &url, false, None).is_ok() {
                    record_history(&handle, &url);
                }
            }
            layout_tabs(&handle);
            // Resize jendela -> semua child webview ikut menyesuaikan.
            let handle2 = handle.clone();
            window.on_window_event(move |event| {
                if let tauri::WindowEvent::Resized(_) = event {
                    layout_tabs(&handle2);
                }
            });
            start_watchdog(handle);
            Ok(())
        });

    #[cfg(mobile)]
    let builder = builder.setup(|app| {
        use tauri::{WebviewUrl, WebviewWindowBuilder};
        // Satu webview: address bar disuntikkan sebagai overlay ke setiap
        // halaman (lihat mobile_bar.js). Pengaturan ikut disuntikkan biar
        // tema/aksen bar konsisten walau lagi di situs luar.
        let json = serde_json::to_string(&sanitize_settings(load_settings(app.handle())))
            .unwrap_or_else(|_| "{}".into())
            .replace("</", "<\\/");
        let script = format!(
            "window.__ARUS_SETTINGS__ = {json};\n{}",
            include_str!("mobile_bar.js")
        );
        WebviewWindowBuilder::new(app, "main", WebviewUrl::App("start.html".into()))
            // Skema https biar origin start.html https://tauri.localhost
            // (tombol home di mobile_bar.js nunjuk ke situ). Di tauri.conf.json
            // useHttpsScheme cuma valid di app.windows[], bukan di app.
            .use_https_scheme(true)
            .initialization_script(script)
            .build()?;
        Ok(())
    });

    builder
        .run(tauri::generate_context!())
        .expect("gagal menjalankan Arusin Browser");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso8601_utc_benar() {
        assert_eq!(iso8601_utc(0), "1970-01-01T00:00:00Z");
        // 2026-12-26T07:04:36Z
        assert_eq!(iso8601_utc(1_798_268_676), "2026-12-26T07:04:36Z");
        // Tahun kabisat: 2024-02-29T23:59:59Z, lalu 2024-03-01T00:00:00Z.
        assert_eq!(iso8601_utc(1_709_251_199), "2024-02-29T23:59:59Z");
        assert_eq!(iso8601_utc(1_709_251_200), "2024-03-01T00:00:00Z");
    }

    #[test]
    fn url_login_google_dikutip_utuh_buat_cmd_windows() {
        // Regresi Error 400 "response_type missing": & di query tidak
        // boleh jadi pemisah perintah cmd.exe.
        let url = "https://accounts.google.com/o/oauth2/v2/auth?client_id=x&redirect_uri=y&response_type=code&scope=openid+email+profile&state=z";
        assert_eq!(
            perintah_start_windows(url),
            format!("/C start \"\" \"{url}\"")
        );
    }

    #[cfg(desktop)]
    #[test]
    fn cli_url_polos_dan_open() {
        let urls = parse_cli_urls(
            [
                "https://contoh.com/artikel?x=1".to_string(),
                "--open".to_string(),
                "http://localhost:8080/".to_string(),
                "--open=https://epep32.github.io/ArusinOS/".to_string(),
            ]
            .into_iter(),
        );
        assert_eq!(
            urls,
            vec![
                "https://contoh.com/artikel?x=1",
                "http://localhost:8080/",
                "https://epep32.github.io/ArusinOS/",
            ]
        );
    }

    #[cfg(desktop)]
    #[test]
    fn cli_argumen_asing_diabaikan() {
        let urls = parse_cli_urls(
            [
                "--flag-asing".to_string(),
                "file:///etc/passwd".to_string(),
                "javascript:alert(1)".to_string(),
                "arus://settings".to_string(),
                "--open".to_string(),
                "bukan-url".to_string(),
                "--open".to_string(), // tanpa nilai di akhir: aman
            ]
            .into_iter(),
        );
        assert!(urls.is_empty());
    }

    #[cfg(desktop)]
    #[test]
    fn cli_url_tidak_valid_ditolak() {
        for jelek in [
            "https://",
            "https:///path",
            "https://exa mple.com",
            "https://.contoh.com",
            "https://contoh.com.",
            "ftp://contoh.com",
            "//contoh.com",
            "contoh.com",
        ] {
            assert!(!valid_cli_url(jelek), "harusnya ditolak: {jelek}");
        }
        for bagus in [
            "https://contoh.com",
            "HTTP://Contoh.COM/path",
            "http://127.0.0.1:3000/x",
            "http://[::1]:8080/",
            "https://sub.domain.co.id/a?b=c#d",
        ] {
            assert!(valid_cli_url(bagus), "harusnya diterima: {bagus}");
        }
    }
}
