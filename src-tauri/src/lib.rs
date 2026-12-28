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

// ---------- sinkron bookmark: Firebase (utama) + Cloudflare (cadangan) ----------
// Jalur utama sekarang Firebase: login Google (OAuth desktop loopback,
// hybrid "code id_token" + PKCE S256; yang dipakai cuma id_token-nya,
// code-nya diabaikan karena tukar code butuh client_secret yang memang
// tidak ada) ditukar jadi sesi Firebase Auth, bookmark disimpan di
// Firestore users/{uid}/sync/bookmarks. Server lama Arus Sync
// (Cloudflare Workers, GET/PUT /bookmarks Bearer token manual) TIDAK
// dimatikan: token manual tetap jadi cadangan — sesudah sinkron Firebase
// sukses, salinan hasil gabungan juga ditulis ke Cloudflare (dual-write,
// GET dulu lalu merge biar tidak menimpa bookmark dari perangkat lama),
// dan kalau Firebase gagal sinkron jatuh ke jalur Cloudflare lama.
// Token/sesi cuma disimpan lokal di sync.json (app data dir), tidak
// pernah ikut ekspor, log, atau repo. Merge = gabungan dedupe per URL:
// sinkron tidak pernah menghapus bookmark lokal diam-diam. Konsekuensi
// jujurnya: penghapusan belum menyebar antar perangkat (belum ada
// tombstone), bookmark yang dihapus di satu mesin bisa balik dari server.

const SYNC_URL: &str = "https://arus-sync.alvinor803.workers.dev/bookmarks";
const SYNC_MAX_BYTES: usize = 512 * 1024;

// Konfigurasi publik Firebase project arusin-sync (apiKey/appId memang
// publik, keamanan dijaga Firestore rules users/{uid}/** punya uid itu).
const FIREBASE_API_KEY: &str = "AIzaSyBAZ9XgdWnRRRgtb5ytS6k7a58_Y9EP5Xs";
const FIREBASE_PROJECT_ID: &str = "arusin-sync";
// OAuth client tipe Desktop; tidak ada client secret dan tidak dicari.
const GOOGLE_DESKTOP_CLIENT_ID: &str =
    "813448864664-pauutpbahqn2rpio7cmlt5omi34ntit4.apps.googleusercontent.com";

#[derive(Clone, Default, Serialize, Deserialize)]
struct SyncState {
    /// Token manual Cloudflare lama (cadangan/dual-write). Field lama,
    /// jangan ditimpa sesi Firebase biar migrasi & fallback tetap jalan.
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
    /// Refresh token Firebase Auth; kosong = belum login Firebase.
    #[serde(default)]
    firebase_refresh_token: String,
    /// uid Firebase (localId), kunci dokumen Firestore.
    #[serde(default)]
    firebase_uid: String,
    /// ID token Firebase terakhir + kedaluwarsanya (unix detik), biar
    /// tidak refresh tiap sinkron. Boleh basi, di-refresh otomatis.
    #[serde(default)]
    firebase_id_token: String,
    #[serde(default)]
    firebase_id_token_expires_at: u64,
    /// ISO 8601 UTC migrasi Cloudflare -> Firebase beres + terverifikasi.
    #[serde(default)]
    migrated_at: String,
    /// Sesi Firebase ditolak server (refresh 400): pengguna harus masuk
    /// lagi dengan Google. Data lokal & token cadangan tidak disentuh.
    #[serde(default)]
    firebase_needs_relogin: bool,
}

impl SyncState {
    fn has_firebase(&self) -> bool {
        !self.firebase_refresh_token.trim().is_empty() && !self.firebase_uid.trim().is_empty()
    }
    fn has_manual_token(&self) -> bool {
        self.token.trim().len() >= 16
    }
}

#[derive(Clone, Serialize)]
struct SyncStatus {
    configured: bool,
    email: String,
    last_sync: String,
    count: usize,
    /// Bookmark baru yang masuk dari server pada sinkron ini.
    added: usize,
    /// Catatan buat UI: fallback, dual-write gagal, migrasi, dsb.
    note: String,
    /// Sesi Google kedaluwarsa, pengguna perlu masuk lagi.
    needs_relogin: bool,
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
    let note = if st.firebase_needs_relogin && st.has_manual_token() {
        "sesi google kedaluwarsa, masuk lagi dengan google. sementara sinkron jalan lewat token cadangan cloudflare.".to_string()
    } else if st.firebase_needs_relogin {
        "sesi google kedaluwarsa, masuk lagi dengan google.".to_string()
    } else {
        String::new()
    };
    SyncStatus {
        configured: st.has_firebase() || st.has_manual_token(),
        email: st.email.clone(),
        last_sync: st.last_sync.clone(),
        count: load_bookmarks(app).len(),
        added,
        note,
        needs_relogin: st.firebase_needs_relogin,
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

/// Merge remote ke bookmark lokal + simpan, di bawah kunci file biar
/// tidak tabrakan sama bookmark_add/remove yang jalan barengan.
fn merge_into_local(app: &AppHandle, remote: Vec<Bookmark>) -> (Vec<Bookmark>, usize) {
    let _guard = FILE_LOCK.lock().unwrap();
    let (merged, added) = merge_bookmarks(load_bookmarks(app), remote);
    save_bookmarks(app, &merged);
    (merged, added)
}

/// Payload sinkron persis format lama: JSON array [{title,url}] cuma
/// http/https. Cap 512 KB tetap, pesan jelas kalau kegedean.
fn sync_payload(merged: &[Bookmark]) -> Result<String, String> {
    let payload: Vec<Bookmark> = merged
        .iter()
        .filter(|b| b.url.starts_with("http://") || b.url.starts_with("https://"))
        .cloned()
        .collect();
    let text =
        serde_json::to_string(&payload).map_err(|_| "gagal menyusun data sinkron.".to_string())?;
    if text.len() > SYNC_MAX_BYTES {
        return Err(
            "bookmark kegedean buat disinkron (maks 512 kb). kurangi bookmark dulu.".into(),
        );
    }
    Ok(text)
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

// ---------- util kecil: percent-encoding, base64url, SHA-256, acak ----------
// Semua manual biar tidak nambah dependency (tidak ada crate sha2/rand).

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parameter "a=1&b=2" (fragment OAuth / form) -> pasangan ter-decode.
fn parse_params(s: &str) -> Vec<(String, String)> {
    s.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (percent_decode(k), percent_decode(v)),
            None => (percent_decode(p), String::new()),
        })
        .collect()
}

fn param<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

const B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0] as u32,
            *chunk.get(1).unwrap_or(&0) as u32,
            *chunk.get(2).unwrap_or(&0) as u32,
        ];
        let n = (b[0] << 16) | (b[1] << 8) | b[2];
        out.push(B64URL[(n >> 18) as usize & 63] as char);
        out.push(B64URL[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(B64URL[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(B64URL[n as usize & 63] as char);
        }
    }
    out
}

fn base64url_decode(s: &str) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for c in s.bytes() {
        if c == b'=' {
            break;
        }
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return Err("base64url tidak valid.".into()),
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

/// SHA-256 (FIPS 180-4) implementasi kecil buat code_challenge PKCE
/// S256; tidak ada crate sha2 dan tidak nambah dependency buat ini.
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (hi, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *hi = hi.wrapping_add(v);
        }
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

#[cfg(windows)]
#[link(name = "bcrypt")]
extern "system" {
    fn BCryptGenRandom(
        h_algorithm: *mut std::ffi::c_void,
        pb_buffer: *mut u8,
        cb_buffer: u32,
        dw_flags: u32,
    ) -> i32;
}

/// Byte acak dari OS (/dev/urandom, BCryptGenRandom di Windows) buat
/// nonce/state/code_verifier. Fallback xorshift cuma kalau sumber OS
/// gagal total, biar login tidak mati gara-gara itu.
fn random_bytes(n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    #[cfg(unix)]
    {
        use std::io::Read;
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            if f.read_exact(&mut buf).is_ok() {
                return buf;
            }
        }
    }
    #[cfg(windows)]
    unsafe {
        // BCRYPT_USE_SYSTEM_PREFERRED_RNG = 0x00000002, algoritma null.
        let status = BCryptGenRandom(
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            0x0000_0002,
        );
        if status == 0 {
            return buf;
        }
    }
    let mut seed = (unix_now() as u64)
        ^ ((std::process::id() as u64) << 32)
        ^ (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64)
            .unwrap_or(0)
            << 16)
        | 1;
    for b in buf.iter_mut() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        *b = (seed >> 32) as u8;
    }
    buf
}

fn random_hex(nbytes: usize) -> String {
    random_bytes(nbytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// ---------- login Google: OAuth desktop loopback ----------
// response_type=id_token murni ditolak desktop client Google
// (unsupported_response_type, terverifikasi tes nyata), jadi hybrid
// "code id_token" + PKCE S256: fragment berisi code+id_token+state,
// yang dipakai cuma id_token. Code sengaja diabaikan — menukarnya
// butuh client_secret ("client_secret is missing", terverifikasi),
// dan id_token sudah cukup buat Firebase signInWithIdp yang sekaligus
// memverifikasi tanda tangan JWT-nya di server Google/Firebase.

/// Validasi klaim id_token Google: nonce harus punya kita, aud =
/// client ID desktop, iss Google, exp belum lewat (toleransi 60 detik
/// buat jam perangkat yang meleset dikit). Tanda tangan tidak dicek
/// lokal: token datang lewat redirect loopback dari accounts.google.com
/// dan Firebase memverifikasinya pas signInWithIdp.
fn validate_google_id_token(
    token: &str,
    expected_nonce: &str,
    now: u64,
) -> Result<serde_json::Value, String> {
    let mut parts = token.split('.');
    let (_header, payload, _sig) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(h), Some(p), Some(s), None) if !h.is_empty() && !p.is_empty() && !s.is_empty() => {
            (h, p, s)
        }
        _ => return Err("id_token google tidak berbentuk JWT.".into()),
    };
    let raw =
        base64url_decode(payload).map_err(|_| "isi id_token google tidak kebaca.".to_string())?;
    let claims: serde_json::Value = serde_json::from_slice(&raw)
        .map_err(|_| "isi id_token google tidak kebaca.".to_string())?;
    let iss = claims.get("iss").and_then(|v| v.as_str()).unwrap_or("");
    if iss != "accounts.google.com" && iss != "https://accounts.google.com" {
        return Err("id_token bukan dari google, login dibatalkan.".into());
    }
    let aud_ok = match claims.get("aud") {
        Some(serde_json::Value::String(a)) => a == GOOGLE_DESKTOP_CLIENT_ID,
        Some(serde_json::Value::Array(list)) => list
            .iter()
            .any(|a| a.as_str() == Some(GOOGLE_DESKTOP_CLIENT_ID)),
        _ => false,
    };
    if !aud_ok {
        return Err("id_token google bukan buat aplikasi ini, login dibatalkan.".into());
    }
    if claims.get("nonce").and_then(|v| v.as_str()) != Some(expected_nonce) {
        return Err("nonce login google tidak cocok, login dibatalkan. coba lagi.".into());
    }
    let exp = claims.get("exp").and_then(|v| v.as_u64()).unwrap_or(0);
    if exp + 60 <= now {
        return Err("id_token google sudah kedaluwarsa, coba masuk lagi.".into());
    }
    Ok(claims)
}

/// Halaman kecil yang disajikan listener loopback di GET /: fragment
/// (#code=...&id_token=...) tidak pernah terkirim ke server, jadi JS
/// halaman ini yang membacanya lalu POST ke /callback di listener yang
/// sama. Query (?error=...) ikut diteruskan buat jaga-jaga.
const LOOPBACK_PAGE: &str = r#"<!doctype html>
<html lang="id"><head><meta charset="utf-8"><title>masuk arus</title></head>
<body style="font-family:sans-serif;background:#0f1417;color:#e8f0f2;display:grid;place-items:center;height:100vh;margin:0">
<div id="msg">menyelesaikan login google...</div>
<script>
var frag = location.hash ? location.hash.slice(1) : location.search.slice(1);
history.replaceState(null, "", "/");
fetch("/callback", {method: "POST", headers: {"Content-Type": "application/x-www-form-urlencoded"}, body: frag})
  .then(function (r) { return r.text(); })
  .then(function (t) { document.getElementById("msg").textContent = t; })
  .catch(function () { document.getElementById("msg").textContent = "gagal mengirim hasil login ke arus. coba lagi dari arus."; });
</script></body></html>"#;

fn loopback_respond(stream: &mut std::net::TcpStream, status: &str, ctype: &str, body: &str) {
    use std::io::Write;
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Baca satu request HTTP kecil dari listener loopback.
/// Balik (method, path, body) atau None kalau tidak kebaca/kegedean.
fn read_loopback_request(stream: &mut std::net::TcpStream) -> Option<(String, String, String)> {
    use std::io::Read;
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..pos]).into_owned();
            let content_len = head
                .lines()
                .skip(1)
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    if k.trim().eq_ignore_ascii_case("content-length") {
                        v.trim().parse::<usize>().ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            if buf.len() >= pos + 4 + content_len {
                let mut first = head.lines().next()?.split_whitespace();
                let method = first.next()?.to_string();
                let path = first.next()?.to_string();
                let body =
                    String::from_utf8_lossy(&buf[pos + 4..pos + 4 + content_len]).into_owned();
                return Some((method, path, body));
            }
        }
        if buf.len() > 128 * 1024 {
            return None;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => return None,
        }
    }
}

/// Pesan jelas buat error OAuth dari Google (error=... di fragment).
fn google_oauth_error(params: &[(String, String)]) -> String {
    let error = param(params, "error").unwrap_or("tidak_diketahui");
    let desc = param(params, "error_description").unwrap_or("");
    match error {
        "access_denied" => "login google dibatalkan di browser. coba lagi kalau mau masuk.".into(),
        _ if desc.is_empty() => format!("login google gagal ({error}). coba lagi."),
        _ => format!("login google gagal ({error}: {desc}). coba lagi."),
    }
}

/// Buka login Google di browser sistem, tunggu redirect loopback,
/// balik id_token yang sudah tervalidasi. Timeout 5 menit.
fn google_login_via_loopback() -> Result<String, String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|_| "tidak bisa membuka port lokal buat login google.".to_string())?;
    let port = listener
        .local_addr()
        .map_err(|_| "tidak bisa membuka port lokal buat login google.".to_string())?
        .port();
    let nonce = random_hex(32);
    let state = random_hex(32);
    // PKCE S256: verifier acak 48 byte -> 64 karakter base64url,
    // challenge = base64url(sha256(verifier)).
    let verifier = base64url_encode(&random_bytes(48));
    let challenge = base64url_encode(&sha256(verifier.as_bytes()));
    let redirect_uri = format!("http://127.0.0.1:{port}/");
    let auth_url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type={}&scope={}&nonce={}&state={}&code_challenge={}&code_challenge_method=S256&prompt=select_account",
        percent_encode(GOOGLE_DESKTOP_CLIENT_ID),
        percent_encode(&redirect_uri),
        percent_encode("code id_token"),
        percent_encode("openid email profile"),
        percent_encode(&nonce),
        percent_encode(&state),
        percent_encode(&challenge),
    );
    open_system_browser(&auth_url)?;
    listener
        .set_nonblocking(true)
        .map_err(|_| "listener login google gagal jalan.".to_string())?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
    loop {
        if std::time::Instant::now() >= deadline {
            return Err("login google belum selesai dalam 5 menit. coba lagi, selesaikan loginnya di browser yang terbuka.".into());
        }
        let (mut stream, _) = match listener.accept() {
            Ok(pair) => pair,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(100));
                continue;
            }
            Err(_) => return Err("listener login google gagal jalan.".into()),
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(5)));
        let (method, path, body) = match read_loopback_request(&mut stream) {
            Some(req) => req,
            None => continue,
        };
        let path_only = path.split('?').next().unwrap_or("");
        if method == "GET" && path_only == "/" {
            loopback_respond(&mut stream, "200 OK", "text/html", LOOPBACK_PAGE);
            continue;
        }
        if method == "POST" && path_only == "/callback" {
            let params = parse_params(&body);
            if param(&params, "error").is_some() {
                let msg = google_oauth_error(&params);
                loopback_respond(
                    &mut stream,
                    "200 OK",
                    "text/plain",
                    "login google gagal, balik ke arus buat lihat alasannya.",
                );
                return Err(msg);
            }
            let Some(id_token) = param(&params, "id_token") else {
                // POST nyasar tanpa hasil login: abaikan, tetap menunggu.
                loopback_respond(
                    &mut stream,
                    "400 Bad Request",
                    "text/plain",
                    "tidak ada hasil login.",
                );
                continue;
            };
            if param(&params, "state") != Some(state.as_str()) {
                loopback_respond(
                    &mut stream,
                    "200 OK",
                    "text/plain",
                    "login google ditolak, balik ke arus.",
                );
                return Err(
                    "state login google tidak cocok, login dibatalkan demi keamanan. coba lagi."
                        .into(),
                );
            }
            let id_token = id_token.to_string();
            match validate_google_id_token(&id_token, &nonce, unix_now()) {
                Ok(_) => {
                    loopback_respond(
                        &mut stream,
                        "200 OK",
                        "text/plain",
                        "login google beres, tab ini boleh ditutup. balik ke arus ya.",
                    );
                    return Ok(id_token);
                }
                Err(e) => {
                    loopback_respond(
                        &mut stream,
                        "200 OK",
                        "text/plain",
                        "login google ditolak, balik ke arus buat lihat alasannya.",
                    );
                    return Err(e);
                }
            }
        }
        loopback_respond(&mut stream, "404 Not Found", "text/plain", "tidak ada.");
    }
}

// ---------- Firebase Auth REST ----------

struct FirebaseSession {
    id_token: String,
    refresh_token: String,
    uid: String,
    email: String,
    expires_in: u64,
}

/// Pesan error dari badan jawaban Google/Firebase, dua bentuk:
/// {"error":{"message":"..."}} dan {"error":"...","error_description":"..."}.
fn api_error_message(data: &serde_json::Value) -> Option<String> {
    match data.get("error") {
        Some(serde_json::Value::Object(o)) => o
            .get("message")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        Some(serde_json::Value::String(s)) => {
            let desc = data
                .get("error_description")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            Some(if desc.is_empty() {
                s.clone()
            } else {
                format!("{s}: {desc}")
            })
        }
        _ => None,
    }
}

fn json_u64(data: &serde_json::Value, key: &str) -> u64 {
    match data.get(key) {
        Some(serde_json::Value::String(s)) => s.parse().unwrap_or(0),
        Some(v) => v.as_u64().unwrap_or(0),
        None => 0,
    }
}

fn parse_signin_response(data: &serde_json::Value) -> Result<FirebaseSession, String> {
    if let Some(msg) = api_error_message(data) {
        return Err(format!("firebase menolak login google: {msg}"));
    }
    let get = |k: &str| {
        data.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let session = FirebaseSession {
        id_token: get("idToken"),
        refresh_token: get("refreshToken"),
        uid: get("localId"),
        email: get("email"),
        expires_in: json_u64(data, "expiresIn"),
    };
    if session.id_token.is_empty() || session.refresh_token.is_empty() || session.uid.is_empty() {
        return Err("jawaban firebase tidak lengkap, coba masuk lagi.".into());
    }
    Ok(session)
}

fn parse_refresh_response(data: &serde_json::Value) -> Result<FirebaseSession, String> {
    if let Some(msg) = api_error_message(data) {
        return Err(msg);
    }
    let get = |k: &str| {
        data.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let session = FirebaseSession {
        id_token: get("id_token"),
        refresh_token: get("refresh_token"),
        uid: get("user_id"),
        email: String::new(),
        expires_in: json_u64(data, "expires_in"),
    };
    if session.id_token.is_empty() || session.refresh_token.is_empty() {
        return Err("jawaban refresh firebase tidak lengkap.".into());
    }
    Ok(session)
}

/// Kirim request JSON/form ke API Google/Firebase, balik JSON-nya.
/// Error HTTP membawa pesan dari badan jawaban kalau ada.
fn firebase_call(
    req: ureq::Request,
    content_type: &str,
    body: &str,
    konteks: &str,
) -> Result<serde_json::Value, (u16, String)> {
    match req.set("Content-Type", content_type).send_string(body) {
        Ok(resp) => resp
            .into_string()
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .ok_or((0, format!("jawaban {konteks} tidak kebaca."))),
        Err(ureq::Error::Status(code, resp)) => {
            let text = resp.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| api_error_message(&v))
                .unwrap_or_else(|| format!("HTTP {code}"));
            Err((code, format!("{konteks} gagal: {msg}")))
        }
        Err(e) => Err((0, sync_http_error(e))),
    }
}

/// Tukar id_token Google jadi sesi Firebase Auth.
fn firebase_sign_in(agent: &ureq::Agent, google_id_token: &str) -> Result<FirebaseSession, String> {
    let body = serde_json::json!({
        "postBody": format!(
            "id_token={}&providerId=google.com",
            percent_encode(google_id_token)
        ),
        "requestUri": "http://localhost",
        "returnSecureToken": true,
        "returnIdpCredential": true,
    })
    .to_string();
    let url = format!(
        "https://identitytoolkit.googleapis.com/v1/accounts:signInWithIdp?key={FIREBASE_API_KEY}"
    );
    let data = firebase_call(
        agent.post(&url),
        "application/json",
        &body,
        "login firebase",
    )
    .map_err(|(_, msg)| msg)?;
    parse_signin_response(&data)
}

/// ID token Firebase yang masih berlaku: pakai cache sync.json kalau
/// belum kedaluwarsa, kalau tidak refresh. Refresh ditolak (400) =
/// sesi mati: tandai perlu masuk lagi, hapus refresh/id token, data
/// lokal dan token cadangan aman.
fn firebase_id_token(app: &AppHandle, agent: &ureq::Agent) -> Result<String, String> {
    let st = load_sync_state(app);
    if !st.firebase_id_token.is_empty() && st.firebase_id_token_expires_at > unix_now() + 60 {
        return Ok(st.firebase_id_token.clone());
    }
    if st.firebase_refresh_token.trim().is_empty() {
        return Err("belum masuk dengan google. masuk dulu di pengaturan sinkron.".into());
    }
    let body = format!(
        "grant_type=refresh_token&refresh_token={}",
        percent_encode(st.firebase_refresh_token.trim())
    );
    let url = format!("https://securetoken.googleapis.com/v1/token?key={FIREBASE_API_KEY}");
    let data = match firebase_call(
        agent.post(&url),
        "application/x-www-form-urlencoded",
        &body,
        "refresh sesi firebase",
    ) {
        Ok(data) => data,
        Err((400, _)) => {
            let mut st = load_sync_state(app);
            st.firebase_refresh_token = String::new();
            st.firebase_id_token = String::new();
            st.firebase_id_token_expires_at = 0;
            st.firebase_needs_relogin = true;
            save_sync_state(app, &st);
            return Err(
                "sesi google kedaluwarsa atau dicabut, masuk lagi dengan google di pengaturan sinkron."
                    .into(),
            );
        }
        Err((_, msg)) => return Err(msg),
    };
    let session = parse_refresh_response(&data)
        .map_err(|msg| format!("refresh sesi firebase gagal: {msg}"))?;
    let mut st = load_sync_state(app);
    st.firebase_refresh_token = session.refresh_token;
    st.firebase_id_token = session.id_token.clone();
    st.firebase_id_token_expires_at = unix_now() + session.expires_in.max(60);
    if !session.uid.is_empty() {
        st.firebase_uid = session.uid;
    }
    st.firebase_needs_relogin = false;
    save_sync_state(app, &st);
    Ok(session.id_token)
}

// ---------- Firestore REST ----------

fn firestore_doc_url(uid: &str) -> String {
    format!(
        "https://firestore.googleapis.com/v1/projects/{FIREBASE_PROJECT_ID}/databases/(default)/documents/users/{uid}/sync/bookmarks"
    )
}

/// Dokumen Firestore -> daftar bookmark. payload = stringValue berisi
/// JSON array [{title,url}] persis format lama. Dokumen kosong/tanpa
/// payload = daftar kosong.
fn parse_firestore_doc(data: &serde_json::Value) -> Result<Vec<Bookmark>, String> {
    let Some(payload) = data
        .get("fields")
        .and_then(|f| f.get("payload"))
        .and_then(|p| p.get("stringValue"))
        .and_then(|v| v.as_str())
    else {
        return Ok(Vec::new());
    };
    if payload.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(payload).map_err(|_| "data bookmark di firebase tidak kebaca.".to_string())
}

fn firestore_get(agent: &ureq::Agent, uid: &str, id_token: &str) -> Result<Vec<Bookmark>, String> {
    let auth = format!("Bearer {id_token}");
    match agent
        .get(&firestore_doc_url(uid))
        .set("Authorization", &auth)
        .call()
    {
        Ok(resp) => {
            let text = resp
                .into_string()
                .map_err(|_| "jawaban firebase tidak kebaca.".to_string())?;
            let data: serde_json::Value = serde_json::from_str(&text)
                .map_err(|_| "jawaban firebase tidak kebaca.".to_string())?;
            parse_firestore_doc(&data)
        }
        // Belum pernah sinkron = dokumen belum ada = kosong, bukan error.
        Err(ureq::Error::Status(404, _)) => Ok(Vec::new()),
        Err(ureq::Error::Status(code, resp)) => {
            let text = resp.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| api_error_message(&v))
                .unwrap_or_else(|| format!("HTTP {code}"));
            Err(format!("ambil bookmark dari firebase gagal: {msg}"))
        }
        Err(e) => Err(sync_http_error(e)),
    }
}

fn firestore_patch(
    agent: &ureq::Agent,
    uid: &str,
    id_token: &str,
    payload: &str,
    updated_at: &str,
) -> Result<(), String> {
    let url = format!(
        "{}?updateMask.fieldPaths=payload&updateMask.fieldPaths=updated_at",
        firestore_doc_url(uid)
    );
    let body = serde_json::json!({
        "fields": {
            "payload": { "stringValue": payload },
            "updated_at": { "stringValue": updated_at },
        }
    })
    .to_string();
    let auth = format!("Bearer {id_token}");
    match agent
        .patch(&url)
        .set("Authorization", &auth)
        .set("Content-Type", "application/json")
        .send_string(&body)
    {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(code, resp)) => {
            let text = resp.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| api_error_message(&v))
                .unwrap_or_else(|| format!("HTTP {code}"));
            Err(format!("simpan bookmark ke firebase gagal: {msg}"))
        }
        Err(e) => Err(sync_http_error(e)),
    }
}

// ---------- Cloudflare lama (cadangan / dual-write) ----------

fn cloudflare_get(agent: &ureq::Agent, token: &str) -> Result<Vec<Bookmark>, String> {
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
    Ok(data
        .get("bookmarks")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default())
}

fn cloudflare_put(agent: &ureq::Agent, token: &str, merged: &[Bookmark]) -> Result<(), String> {
    let payload = sync_payload(merged)?;
    let body = format!("{{\"bookmarks\":{payload}}}");
    if body.len() > SYNC_MAX_BYTES {
        return Err(
            "bookmark kegedean buat disinkron (maks 512 kb). kurangi bookmark dulu.".into(),
        );
    }
    let auth = format!("Bearer {token}");
    agent
        .put(SYNC_URL)
        .set("Authorization", &auth)
        .set("Content-Type", "application/json")
        .send_string(&body)
        .map_err(sync_http_error)?;
    Ok(())
}

// ---------- satu putaran sinkron ----------

/// Jalur Firebase: GET Firestore, merge lokal, PATCH Firestore, lalu
/// dual-write ke Cloudflare kalau token cadangan ada. Dual-write =
/// GET Cloudflare dulu, merge (bookmark dari perangkat lama yang belum
/// migrasi ikut masuk lokal + Firestore), baru PUT salinan gabungan.
/// Kegagalan dual-write tidak menggagalkan sinkron, cuma dicatat.
fn sync_run_firebase(
    app: &AppHandle,
    agent: &ureq::Agent,
) -> Result<(usize, usize, String), String> {
    let st = load_sync_state(app);
    let uid = st.firebase_uid.trim().to_string();
    let id_token = firebase_id_token(app, agent)?;
    let remote = firestore_get(agent, &uid, &id_token)?;
    let (mut merged, mut added) = merge_into_local(app, remote);
    let payload = sync_payload(&merged)?;
    firestore_patch(agent, &uid, &id_token, &payload, &iso8601_utc(unix_now()))?;

    let mut note = String::new();
    let st = load_sync_state(app);
    if st.has_manual_token() {
        let token = st.token.trim().to_string();
        match cloudflare_get(agent, &token) {
            Ok(remote_cf) => {
                let (merged2, added_cf) = merge_into_local(app, remote_cf);
                merged = merged2;
                if added_cf > 0 {
                    added += added_cf;
                    // Yang baru dari Cloudflare sekalian naik ke Firestore.
                    if let Err(e) = sync_payload(&merged).and_then(|p| {
                        firestore_patch(agent, &uid, &id_token, &p, &iso8601_utc(unix_now()))
                    }) {
                        note = format!(
                            "bookmark dari cadangan cloudflare masuk lokal, tapi naik ke firebase gagal ({e}); dicoba lagi sinkron berikutnya."
                        );
                    }
                }
                if note.is_empty() {
                    if let Err(e) = cloudflare_put(agent, &token, &merged) {
                        note = format!(
                            "sinkron firebase beres, tapi salinan cadangan cloudflare gagal ditulis ({e})."
                        );
                    }
                }
            }
            Err(e) => {
                note = format!(
                    "sinkron firebase beres, tapi cadangan cloudflare tidak kebaca ({e}); salinan cadangan tidak ditimpa."
                );
            }
        }
    }
    Ok((merged.len(), added, note))
}

/// Jalur lama persis: GET Cloudflare, merge, PUT Cloudflare.
fn sync_run_cloudflare(
    app: &AppHandle,
    agent: &ureq::Agent,
    token: &str,
) -> Result<(usize, usize), String> {
    let remote = cloudflare_get(agent, token)?;
    let (merged, added) = merge_into_local(app, remote);
    cloudflare_put(agent, token, &merged)?;
    Ok((merged.len(), added))
}

fn finish_sync(app: &AppHandle, total: usize, added: usize, note: String) -> SyncStatus {
    let mut st = load_sync_state(app);
    st.last_sync = iso8601_utc(unix_now());
    st.last_count = total;
    save_sync_state(app, &st);
    // Strip UI segarkan bookmark bar tanpa restart.
    {
        use tauri::Emitter;
        let _ = app.emit("arus-bookmarks-changed", total);
    }
    let mut status = sync_status_of(app, added);
    if !note.is_empty() {
        status.note = note;
    }
    status
}

/// Satu putaran sinkron. Login Firebase ada -> jalur Firebase (dengan
/// dual-write); Firebase gagal + token cadangan ada -> fallback jalur
/// Cloudflare lama dan status menyebut fallback-nya; cuma token manual
/// -> perilaku lama persis. Blokir jaringan, panggil dari
/// spawn_blocking / thread, bukan thread UI.
fn sync_run(app: &AppHandle) -> Result<SyncStatus, String> {
    let st = load_sync_state(app);
    let agent = sync_agent();
    if st.has_firebase() {
        return match sync_run_firebase(app, &agent) {
            Ok((total, added, note)) => Ok(finish_sync(app, total, added, note)),
            Err(e) => {
                let st = load_sync_state(app);
                if st.has_manual_token() {
                    let token = st.token.trim().to_string();
                    match sync_run_cloudflare(app, &agent, &token) {
                        Ok((total, added)) => Ok(finish_sync(
                            app,
                            total,
                            added,
                            format!(
                                "firebase gagal ({e}); sinkron jalan lewat cadangan cloudflare."
                            ),
                        )),
                        Err(e2) => Err(format!("{e} cadangan cloudflare juga gagal: {e2}")),
                    }
                } else {
                    Err(e)
                }
            }
        };
    }
    if st.has_manual_token() {
        let token = st.token.trim().to_string();
        let (total, added) = sync_run_cloudflare(app, &agent, &token)?;
        return Ok(finish_sync(app, total, added, String::new()));
    }
    if st.firebase_needs_relogin {
        return Err(
            "sesi google kedaluwarsa, masuk lagi dengan google di pengaturan sinkron.".into(),
        );
    }
    Err("sinkron belum aktif. masuk dengan google, atau tempel token cadangan cloudflare di pengaturan sinkron.".into())
}

/// Migrasi pertama sesudah login Firebase (token lama ada, belum
/// migrated): GET Cloudflare, merge lokal, tulis Firestore, GET
/// verifikasi semua URL gabungan sudah ada di Firestore, baru tandai
/// migrated_at. Token lama tetap disimpan buat dual-write/fallback.
fn migrate_from_cloudflare(app: &AppHandle, agent: &ureq::Agent) -> Result<usize, String> {
    let st = load_sync_state(app);
    let token = st.token.trim().to_string();
    let uid = st.firebase_uid.trim().to_string();
    let id_token = firebase_id_token(app, agent)?;
    let remote_cf = cloudflare_get(agent, &token)?;
    let (merged, added) = merge_into_local(app, remote_cf);
    let payload = sync_payload(&merged)?;
    firestore_patch(agent, &uid, &id_token, &payload, &iso8601_utc(unix_now()))?;
    let verify = firestore_get(agent, &uid, &id_token)?;
    let missing = merged
        .iter()
        .filter(|b| b.url.starts_with("http://") || b.url.starts_with("https://"))
        .filter(|b| !verify.iter().any(|v| v.url == b.url))
        .count();
    if missing > 0 {
        return Err(format!(
            "verifikasi migrasi gagal: {missing} bookmark belum ada di firebase."
        ));
    }
    let mut st = load_sync_state(app);
    st.migrated_at = iso8601_utc(unix_now());
    save_sync_state(app, &st);
    Ok(added)
}

static SYNC_RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Auto-sinkron sesudah bookmark berubah, kalau login Firebase atau
/// token cadangan terisi. Diam-diam di latar; gagal (offline dsb.)
/// tidak mengganggu browsing, status terakhir tetap kelihatan di
/// pengaturan.
fn maybe_auto_sync(app: &AppHandle) {
    let st = load_sync_state(app);
    if !st.has_firebase() && !st.has_manual_token() {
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

#[tauri::command]
fn sync_status(app: AppHandle) -> SyncStatus {
    sync_status_of(&app, 0)
}

/// Simpan token cadangan Cloudflare lalu langsung sinkron sekali buat
/// membuktikan tokennya diterima. Token salah = tidak disimpan.
/// Sesi Firebase (kalau ada) tidak disentuh; email cuma dikosongkan
/// kalau tidak ada sesi Firebase, sesuai semantik lama.
#[tauri::command]
async fn sync_connect(app: AppHandle, token: String) -> Result<SyncStatus, String> {
    let token = token.trim().to_string();
    if token.len() < 16 {
        return Err("token sinkron kependekan (min 16 karakter). tempel token lengkapnya.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        // Kalau Firebase aktif, sinkron utama tidak menyentuh token ini
        // kecuali dual-write, jadi buktikan dulu tokennya diterima
        // Cloudflare. Cuma penolakan server yang membatalkan; gagal
        // jaringan bukan salah token, token tetap disimpan.
        if load_sync_state(&app).has_firebase() {
            let agent = sync_agent();
            if let Err(e) = cloudflare_get(&agent, &token) {
                if e.contains("ditolak server") {
                    return Err(
                        "token cadangan ditolak server cloudflare. cek lagi tokennya, harus sama persis di semua perangkat."
                            .into(),
                    );
                }
            }
        }
        let mut st = load_sync_state(&app);
        let lama = st.token.clone();
        let lama_email = st.email.clone();
        st.token = token;
        if !st.has_firebase() {
            st.email = String::new();
        }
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

/// Putuskan sinkron di perangkat ini saja: sesi Firebase DAN token
/// cadangan lokal dihapus (semantik lama: putuskan = tidak sinkron
/// lagi dari perangkat ini). Data di Firebase/Cloudflare dan bookmark
/// lokal tidak disentuh; masuk lagi kapan pun bisa.
#[tauri::command]
fn sync_disconnect(app: AppHandle) -> SyncStatus {
    let mut st = load_sync_state(&app);
    st.token = String::new();
    st.email = String::new();
    st.firebase_refresh_token = String::new();
    st.firebase_uid = String::new();
    st.firebase_id_token = String::new();
    st.firebase_id_token_expires_at = 0;
    st.migrated_at = String::new();
    st.firebase_needs_relogin = false;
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

/// Masuk dengan Google lewat Firebase: OAuth desktop loopback di
/// browser sistem, id_token ditukar jadi sesi Firebase Auth, lalu
/// migrasi dari Cloudflare (kalau ada token lama dan belum migrasi)
/// dan satu putaran sinkron. Token manual lama tetap disimpan buat
/// dual-write/fallback, tidak ditimpa sesi Firebase.
#[tauri::command]
async fn sync_google_login(app: AppHandle) -> Result<SyncStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let google_id_token = google_login_via_loopback()?;
        let agent = sync_agent();
        let session = firebase_sign_in(&agent, &google_id_token)?;
        {
            let mut st = load_sync_state(&app);
            st.firebase_refresh_token = session.refresh_token;
            st.firebase_uid = session.uid;
            st.firebase_id_token = session.id_token;
            st.firebase_id_token_expires_at = unix_now() + session.expires_in.max(60);
            st.firebase_needs_relogin = false;
            if !session.email.is_empty() {
                st.email = session.email;
            }
            save_sync_state(&app, &st);
        }
        let mut notes: Vec<String> = Vec::new();
        let mut migration_added = 0usize;
        let st = load_sync_state(&app);
        if st.has_manual_token() && st.migrated_at.is_empty() {
            match migrate_from_cloudflare(&app, &agent) {
                Ok(added) => {
                    migration_added = added;
                    notes.push(
                        "bookmark lama dari cloudflare sudah dimigrasi ke firebase.".into(),
                    );
                }
                Err(e) => notes.push(format!(
                    "migrasi dari cloudflare belum beres ({e}); token cadangan tetap disimpan, migrasi dicoba lagi pas masuk google berikutnya."
                )),
            }
        }
        match sync_run(&app) {
            Ok(mut status) => {
                status.added += migration_added;
                if !notes.is_empty() {
                    status.note = if status.note.is_empty() {
                        notes.join(" ")
                    } else {
                        format!("{} {}", notes.join(" "), status.note)
                    };
                }
                Ok(status)
            }
            Err(e) => Err(format!(
                "login google beres dan sesi tersimpan, tapi sinkron pertama gagal: {e}"
            )),
        }
    })
    .await
    .map_err(|_| "login google gagal jalan.".to_string())?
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

    #[test]
    fn sync_state_lama_terbaca_dengan_default() {
        // sync.json format lama (sebelum Firebase) harus tetap kebaca.
        let lama = r#"{"token":"tokenmanualpanjang123","last_sync":"2026-12-26T00:00:00Z","last_count":3,"email":""}"#;
        let st: SyncState = serde_json::from_str(lama).unwrap();
        assert!(st.has_manual_token());
        assert!(!st.has_firebase());
        assert!(st.migrated_at.is_empty());
        assert!(!st.firebase_needs_relogin);
    }

    #[test]
    fn sha256_vektor_standar() {
        let hex = |b: [u8; 32]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(
            hex(sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // Vektor PKCE RFC 7636 appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            base64url_encode(&sha256(verifier.as_bytes())),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn base64url_decode_dan_encode() {
        assert_eq!(base64url_decode("aGVsbG8").unwrap(), b"hello");
        assert_eq!(base64url_decode("aGVsbG8=").unwrap(), b"hello");
        // Karakter url-safe - dan _ (0xfb 0xff -> "-_8").
        assert_eq!(base64url_decode("-_8").unwrap(), vec![0xfb, 0xff]);
        assert_eq!(base64url_encode(&[0xfb, 0xff]), "-_8");
        assert!(base64url_decode("bukan base64!").is_err());
        let data = random_bytes(48);
        assert_eq!(base64url_decode(&base64url_encode(&data)).unwrap(), data);
    }

    fn jwt_contoh(claims: serde_json::Value) -> String {
        format!(
            "{}.{}.{}",
            base64url_encode(br#"{"alg":"RS256","typ":"JWT"}"#),
            base64url_encode(claims.to_string().as_bytes()),
            base64url_encode(b"tanda-tangan-contoh")
        )
    }

    #[test]
    fn validasi_klaim_jwt_google() {
        let now = 1_800_000_000u64;
        let bagus = jwt_contoh(serde_json::json!({
            "iss": "https://accounts.google.com",
            "aud": GOOGLE_DESKTOP_CLIENT_ID,
            "nonce": "nonce-kita",
            "exp": now + 3600,
            "email": "contoh@example.com"
        }));
        assert!(validate_google_id_token(&bagus, "nonce-kita", now).is_ok());

        let nonce_salah = jwt_contoh(serde_json::json!({
            "iss": "accounts.google.com",
            "aud": GOOGLE_DESKTOP_CLIENT_ID,
            "nonce": "nonce-orang",
            "exp": now + 3600
        }));
        assert!(validate_google_id_token(&nonce_salah, "nonce-kita", now)
            .unwrap_err()
            .contains("nonce"));

        let aud_salah = jwt_contoh(serde_json::json!({
            "iss": "accounts.google.com",
            "aud": "client-lain.apps.googleusercontent.com",
            "nonce": "nonce-kita",
            "exp": now + 3600
        }));
        assert!(validate_google_id_token(&aud_salah, "nonce-kita", now)
            .unwrap_err()
            .contains("bukan buat aplikasi ini"));

        let kedaluwarsa = jwt_contoh(serde_json::json!({
            "iss": "accounts.google.com",
            "aud": GOOGLE_DESKTOP_CLIENT_ID,
            "nonce": "nonce-kita",
            "exp": now - 3600
        }));
        assert!(validate_google_id_token(&kedaluwarsa, "nonce-kita", now)
            .unwrap_err()
            .contains("kedaluwarsa"));

        let iss_salah = jwt_contoh(serde_json::json!({
            "iss": "https://jahat.example",
            "aud": GOOGLE_DESKTOP_CLIENT_ID,
            "nonce": "nonce-kita",
            "exp": now + 3600
        }));
        assert!(validate_google_id_token(&iss_salah, "nonce-kita", now).is_err());
        assert!(validate_google_id_token("bukan-jwt", "nonce-kita", now).is_err());
    }

    #[test]
    fn parse_dokumen_firestore() {
        let doc = serde_json::json!({
            "name": "projects/arusin-sync/databases/(default)/documents/users/uid1/sync/bookmarks",
            "fields": {
                "payload": { "stringValue": "[{\"title\":\"a\",\"url\":\"https://example.com/a\"},{\"title\":\"b\",\"url\":\"https://example.com/b\"}]" },
                "updated_at": { "stringValue": "2026-12-28T00:00:00Z" }
            }
        });
        let hasil = parse_firestore_doc(&doc).unwrap();
        assert_eq!(hasil.len(), 2);
        assert_eq!(hasil[0].title, "a");
        // Dokumen kosong / tanpa payload = kosong, bukan error.
        assert!(parse_firestore_doc(&serde_json::json!({}))
            .unwrap()
            .is_empty());
        assert!(parse_firestore_doc(&serde_json::json!({"fields": {}}))
            .unwrap()
            .is_empty());
        // Payload rusak = error jelas.
        let rusak = serde_json::json!({"fields": {"payload": {"stringValue": "bukan json"}}});
        assert!(parse_firestore_doc(&rusak).is_err());
    }

    #[test]
    fn parse_respons_signin_dan_refresh() {
        let signin = serde_json::json!({
            "idToken": "id-token-firebase",
            "refreshToken": "refresh-token-firebase",
            "localId": "uid123",
            "email": "contoh@example.com",
            "expiresIn": "3600"
        });
        let s = parse_signin_response(&signin).unwrap();
        assert_eq!(s.uid, "uid123");
        assert_eq!(s.email, "contoh@example.com");
        assert_eq!(s.expires_in, 3600);

        let signin_error = serde_json::json!({
            "error": { "code": 400, "message": "INVALID_IDP_RESPONSE" }
        });
        assert!(parse_signin_response(&signin_error)
            .err()
            .unwrap()
            .contains("INVALID_IDP_RESPONSE"));

        let refresh = serde_json::json!({
            "id_token": "id-token-baru",
            "refresh_token": "refresh-token-baru",
            "expires_in": "3600",
            "user_id": "uid123",
            "token_type": "Bearer"
        });
        let r = parse_refresh_response(&refresh).unwrap();
        assert_eq!(r.id_token, "id-token-baru");
        assert_eq!(r.uid, "uid123");
        assert_eq!(r.expires_in, 3600);

        // Bentuk error securetoken: error string + error_description.
        let refresh_error = serde_json::json!({
            "error": "invalid_grant",
            "error_description": "Bad Request"
        });
        assert!(parse_refresh_response(&refresh_error)
            .err()
            .unwrap()
            .contains("invalid_grant"));
    }

    #[test]
    fn parse_fragment_callback_dan_error_oauth() {
        let params =
            parse_params("code=4%2F0abc&id_token=aaa.bbb.ccc&state=xyz&scope=openid+email");
        assert_eq!(param(&params, "code"), Some("4/0abc"));
        assert_eq!(param(&params, "id_token"), Some("aaa.bbb.ccc"));
        assert_eq!(param(&params, "state"), Some("xyz"));
        assert_eq!(param(&params, "scope"), Some("openid email"));

        let ditolak = parse_params("error=access_denied&state=xyz");
        assert!(google_oauth_error(&ditolak).contains("dibatalkan"));
        let lain = parse_params("error=unsupported_response_type&error_description=bad%20request");
        let msg = google_oauth_error(&lain);
        assert!(msg.contains("unsupported_response_type"));
        assert!(msg.contains("bad request"));
    }

    #[test]
    fn payload_sinkron_format_lama_dan_cap() {
        let merged = vec![bm("a", "https://example.com/a"), bm("lokal", "about:blank")];
        let payload = sync_payload(&merged).unwrap();
        assert_eq!(payload, r#"[{"title":"a","url":"https://example.com/a"}]"#);
        let gede: Vec<Bookmark> = (0..6000)
            .map(|i| bm(&"x".repeat(100), &format!("https://example.com/{i}")))
            .collect();
        assert!(sync_payload(&gede).unwrap_err().contains("512 kb"));
    }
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
