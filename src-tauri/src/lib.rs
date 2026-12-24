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
}

fn default_theme() -> String {
    "dark".into()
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
    }
    list
}

#[tauri::command]
fn bookmark_remove(app: AppHandle, url: String) -> Vec<Bookmark> {
    let mut list = load_bookmarks(&app);
    list.retain(|b| b.url != url);
    save_bookmarks(&app, &list);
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
    s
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

fn download_crx(id: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=131.0.0.0&acceptformat=crx2,crx3&x=id%3D{id}%26uc"
    );
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(60))
        .build();
    let resp = agent.get(&url).call().map_err(|e| match e {
        ureq::Error::Status(404, _) | ureq::Error::Status(204, _) => {
            "extension tidak ditemukan di Chrome Web Store. cek lagi link/ID-nya.".to_string()
        }
        ureq::Error::Status(code, _) => {
            format!("unduhan dari Google gagal (HTTP {code}). coba lagi nanti.")
        }
        _ => "gagal menghubungi Google, cek koneksi internet lu.".to_string(),
    })?;
    if resp.status() == 204 {
        return Err("extension tidak ditemukan di Chrome Web Store. cek lagi link/ID-nya.".into());
    }
    const MAKS: u64 = 64 * 1024 * 1024;
    let mut buf = Vec::new();
    resp.into_reader()
        .take(MAKS + 1)
        .read_to_end(&mut buf)
        .map_err(|_| "unduhan terputus di tengah jalan, coba lagi.".to_string())?;
    if buf.len() as u64 > MAKS {
        return Err("extension-nya kegedean (di atas 64 MB), tidak dipasang.".into());
    }
    if buf.len() < 100 {
        return Err("extension tidak ditemukan di Chrome Web Store. cek lagi link/ID-nya.".into());
    }
    Ok(buf)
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
    let data = download_crx(&id)?;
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
    tauri::async_runtime::spawn_blocking(move || install_extension_blocking(&app, &input))
        .await
        .map_err(|_| "proses pemasangan gagal, coba lagi.".to_string())?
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

fn normalize_input(input: &str) -> String {
    let teks = input.trim();
    if teks.is_empty() || teks == "arus://home" {
        return "arus://home".into();
    }
    if teks == "arus://customize" || teks == "arus://extensions" {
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
}

#[cfg(desktop)]
struct Tab {
    id: u64,
    url: String,
    title: String,
    sleeping: bool,
    last_active: std::time::Instant,
}

#[cfg(desktop)]
#[derive(Default)]
struct Tabs {
    list: Vec<Tab>,
    active: u64,
    next_id: u64,
}

#[cfg(desktop)]
struct AppState {
    tabs: Mutex<Tabs>,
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
    if url == "arus://extensions" {
        return "extension".into();
    }
    if url == "arus://home" || url == "arus://customize" {
        return "tab baru".into();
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

/// Bikin child webview buat satu tab di bawah strip UI.
#[cfg(desktop)]
fn spawn_tab_webview(app: &AppHandle, id: u64, url: &str) -> Result<(), String> {
    use tauri::{LogicalPosition, LogicalSize, WebviewBuilder, WebviewUrl};
    let window = app.get_window("main").ok_or("jendela utama tidak ada")?;
    let size = window.inner_size().map_err(|e| e.to_string())?;
    let scale = window.scale_factor().unwrap_or(1.0);
    let w = size.width as f64 / scale;
    let h = (size.height as f64 / scale - UI_HEIGHT).max(50.0);
    let is_home = url == "arus://home" || url == "arus://customize" || url == "arus://extensions";
    let target = if url == "arus://extensions" {
        WebviewUrl::App("start.html?extensions=1".into())
    } else if url == "arus://customize" {
        WebviewUrl::App("start.html?customize=1".into())
    } else if is_home {
        WebviewUrl::App("start.html".into())
    } else {
        WebviewUrl::External(url.parse().map_err(|_| "url tidak valid".to_string())?)
    };
    let mut builder = WebviewBuilder::new(tab_label(id), target);
    // Extension Chrome unpacked dari folder extensions di app data.
    // Semua webview harus konsisten, environment WebView2-nya sama.
    if let Some(dir) = extensions_dir(app) {
        builder = builder
            .browser_extensions_enabled(true)
            .extensions_path(dir);
    }
    if is_home {
        // Halaman awal tidak punya akses IPC; pengaturan disuntikkan di sini,
        // perubahan dari panelnya lewat localStorage origin yang sama.
        let json = serde_json::to_string(&sanitize_settings(load_settings(app)))
            .unwrap_or_else(|_| "{}".into())
            .replace("</", "<\\/");
        let ext_json = serde_json::to_string(&list_extensions(app))
            .unwrap_or_else(|_| "[]".into())
            .replace("</", "<\\/");
        builder = builder.initialization_script(format!(
            "window.__ARUS_SETTINGS__ = {json}; window.__ARUS_EXTENSIONS__ = {ext_json};"
        ));
    }
    window
        .add_child(
            builder,
            LogicalPosition::new(0.0, UI_HEIGHT),
            LogicalSize::new(w, h),
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Tampilkan tab aktif saja, sembunyikan sisanya, sesuaikan ukuran.
#[cfg(desktop)]
fn layout_tabs(app: &AppHandle) {
    use tauri::{LogicalPosition, LogicalSize};
    let Some(window) = app.get_window("main") else { return };
    let Ok(size) = window.inner_size() else { return };
    let scale = window.scale_factor().unwrap_or(1.0);
    let w = size.width as f64 / scale;
    let h = (size.height as f64 / scale - UI_HEIGHT).max(50.0);
    let Some(state) = app.try_state::<AppState>() else { return };
    let tabs = state.tabs.lock().unwrap();
    for t in &tabs.list {
        if let Some(wv) = app.get_webview(&tab_label(t.id)) {
            let _ = wv.set_position(LogicalPosition::new(0.0, UI_HEIGHT));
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
        let _ = ui.set_size(LogicalSize::new(w, UI_HEIGHT));
    }
}

#[cfg(desktop)]
fn current_snapshot(app: &AppHandle) -> Vec<TabInfo> {
    let state = app.state::<AppState>();
    let tabs = state.tabs.lock().unwrap();
    snapshot(&tabs)
}

#[cfg(desktop)]
#[tauri::command]
async fn tab_new(app: AppHandle, input: Option<String>) -> Result<Vec<TabInfo>, String> {
    let url = normalize_input(input.as_deref().unwrap_or(""));
    let id = {
        let state = app.state::<AppState>();
        let mut tabs = state.tabs.lock().unwrap();
        tabs.next_id += 1;
        let id = tabs.next_id;
        tabs.list.push(Tab {
            id,
            title: title_from_url(&url),
            url: url.clone(),
            sleeping: false,
            last_active: std::time::Instant::now(),
        });
        tabs.active = id;
        id
    };
    spawn_tab_webview(&app, id, &url)?;
    layout_tabs(&app);
    emit_state(&app);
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
    Ok(current_snapshot(&app))
}

#[cfg(desktop)]
#[tauri::command]
async fn tab_close(app: AppHandle, id: u64) -> Result<Vec<TabInfo>, String> {
    if let Some(wv) = app.get_webview(&tab_label(id)) {
        let _ = wv.close();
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
        return tab_new(app, None).await;
    }
    layout_tabs(&app);
    emit_state(&app);
    Ok(current_snapshot(&app))
}

#[cfg(desktop)]
#[tauri::command]
async fn tab_navigate(app: AppHandle, input: String) -> Result<Vec<TabInfo>, String> {
    let url = normalize_input(&input);
    let id = {
        let state = app.state::<AppState>();
        let mut tabs = state.tabs.lock().unwrap();
        let active = tabs.active;
        for t in tabs.list.iter_mut() {
            if t.id == active {
                t.url = url.clone();
                t.title = title_from_url(&url);
                t.sleeping = false;
                t.last_active = std::time::Instant::now();
            }
        }
        active
    };
    if url == "arus://home" || url == "arus://customize" || url == "arus://extensions" {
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
        let mut to_sleep: Vec<u64> = Vec::new();
        {
            let Some(state) = app.try_state::<AppState>() else { continue };
            let mut tabs = state.tabs.lock().unwrap();
            let active = tabs.active;
            for t in tabs.list.iter_mut() {
                if t.sleeping {
                    continue;
                }
                if let Some(wv) = app.get_webview(&tab_label(t.id)) {
                    if let Ok(current) = wv.url() {
                        let s = current.to_string();
                        // Halaman awal lokal dilaporkan sebagai arus://home.
                        let shown = if s.contains("start.html") {
                            "arus://home".to_string()
                        } else {
                            s
                        };
                        if shown != t.url {
                            t.url = shown;
                            t.title = title_from_url(&t.url);
                            changed = true;
                        }
                    }
                }
                if t.id != active && t.last_active.elapsed().as_secs() >= sleep_after_secs() {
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
        if changed {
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

#[cfg(target_os = "windows")]
fn apply_webview2_args() {
    // Hanya set kalau user belum mengatur sendiri lewat env.
    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            concat!(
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
            ),
        );
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "windows")]
    apply_webview2_args();

    let builder = tauri::Builder::default().invoke_handler(tauri::generate_handler![
        tab_new,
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
        theme_get,
        theme_set,
        settings_get,
        settings_set,
        extensions_list,
        extensions_install,
        extensions_open_folder
    ]);

    #[cfg(desktop)]
    let builder = builder
        .manage(AppState {
            tabs: Mutex::new(Tabs::default()),
        })
        .setup(|app| {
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
            // Tab pertama.
            {
                let state = handle.state::<AppState>();
                let mut tabs = state.tabs.lock().unwrap();
                tabs.next_id = 1;
                tabs.active = 1;
                tabs.list.push(Tab {
                    id: 1,
                    url: "arus://home".into(),
                    title: "tab baru".into(),
                    sleeping: false,
                    last_active: std::time::Instant::now(),
                });
            }
            spawn_tab_webview(&handle, 1, "arus://home")
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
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
        .expect("gagal menjalankan Arus Browser");
}
